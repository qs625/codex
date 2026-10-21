use std::sync::Arc;

use codex_file_system::CreateDirectoryOptions;
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_image::PromptImageMode;
use codex_utils_image::decode_base64_image_bytes;
use codex_utils_image::load_for_prompt_bytes;
use codex_utils_string::truncate_middle_chars;
use protocol::models::DEFAULT_IMAGE_DETAIL;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ResponseInputItem;
use protocol::models::image_open_tag_text_with_attachment_id;
use protocol::models::new_image_attachment_id;
use protocol::protocol::EventMsg;
use protocol::protocol::ImageGenerationBeginEvent;
use protocol::protocol::ImageGenerationEndEvent;
use serde::Deserialize;
use serde_json::json;
use tokio_util::sync::CancellationToken;
use tool_service_api::AnyToolResult;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::FunctionCallError;
use tool_service_api::ResponsesApiNamespace;
use tool_service_api::ResponsesApiNamespaceTool;
use tool_service_api::ResponsesApiTool;
use tool_service_api::ToolCall;
use tool_service_api::ToolName;
use tool_service_api::ToolOutput;
use tool_service_api::ToolPayload;
use tool_service_api::ToolSpec;

use crate::context::TypedToolSpecRequest;

const NAMESPACE: &str = "image_gen";
const TOOL_NAME: &str = "imagegen";
const MAX_EDIT_IMAGES: usize = 5;
const MAX_REFERENCED_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_GENERATED_IMAGE_BYTES: usize = 32 * 1024 * 1024;
const MAX_GENERATED_IMAGE_BASE64_BYTES: usize = MAX_GENERATED_IMAGE_BYTES.div_ceil(3) * 4;
const MAX_DISPLAY_ERROR_CHARS: usize = 2_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImagegenArgs {
    prompt: String,
    #[serde(default)]
    referenced_image_paths: Option<Vec<AbsolutePathBuf>>,
    #[serde(default)]
    num_last_images_to_include: Option<usize>,
}

pub(crate) fn specs(request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    if !request.config.image_gen_tool {
        return Vec::new();
    }
    let parameters = tool_service_api::parse_tool_input_schema(&json!({
        "type": "object",
        "properties": {
            "prompt": {
                "type": "string",
                "description": "A complete description of the image to generate or the edit to apply."
            },
            "referenced_image_paths": {
                "type": "array",
                "items": { "type": "string" },
                "maxItems": MAX_EDIT_IMAGES,
                "description": "Absolute paths of local images to edit."
            },
            "num_last_images_to_include": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_EDIT_IMAGES,
                "description": "Edit the most recent N model-visible images."
            }
        },
        "required": ["prompt"],
        "additionalProperties": false
    }))
    .expect("imagegen schema is valid");
    vec![ToolSpec::Namespace(ResponsesApiNamespace {
        name: NAMESPACE.to_string(),
        description: tool_service_api::default_namespace_description(NAMESPACE),
        tools: vec![ResponsesApiNamespaceTool::Function(ResponsesApiTool {
            name: TOOL_NAME.to_string(),
            description: "Generate a new image or edit model-visible images.".to_string(),
            strict: false,
            defer_loading: None,
            parameters,
            output_schema: None,
        })],
    })]
}

pub(crate) fn owns_tool_name(
    request: &TypedToolSpecRequest<'_>,
    tool_name: &ToolName,
) -> bool {
    request.config.image_gen_tool
        && tool_name.namespace.as_deref() == Some(NAMESPACE)
        && tool_name.name == TOOL_NAME
}

pub(crate) fn create_diff_consumer(
    _request: &TypedToolSpecRequest<'_>,
    _tool_name: &ToolName,
) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
    None
}

pub(crate) fn supports_parallel(
    _request: &TypedToolSpecRequest<'_>,
    _call: &ToolCall,
) -> bool {
    false
}

pub(crate) async fn dispatch(
    turn: Arc<dyn thread_service_api::ThreadRuntimeCapability>,
    attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    cancellation_token: CancellationToken,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    let raw_arguments = call.function_arguments()?;
    let arguments = image_generation_display_arguments(raw_arguments);
    turn.emit_event(EventMsg::ImageGenerationBegin(
        ImageGenerationBeginEvent {
            call_id: call.call_id.clone(),
            turn_id: turn.runtime_turn_id(),
            arguments: arguments.clone(),
        },
    ))
    .await;
    let args: ImagegenArgs = match serde_json::from_str(raw_arguments) {
        Ok(args) => args,
        Err(error) => {
            let error = FunctionCallError::RespondToModel(error.to_string());
            emit_image_generation_failure(turn.as_ref(), &call.call_id, &arguments, &error).await;
            return Err(error);
        }
    };
    if args.prompt.trim().is_empty() {
        let error = FunctionCallError::RespondToModel(
            "`prompt` must not be empty".to_string(),
        );
        emit_image_generation_failure(turn.as_ref(), &call.call_id, &arguments, &error).await;
        return Err(error);
    }
    let image_urls =
        match select_images(&args, attempt_context.visible_images(), turn.as_ref()).await {
            Ok(image_urls) => image_urls,
            Err(error) => {
                emit_image_generation_failure(turn.as_ref(), &call.call_id, &arguments, &error)
                    .await;
                return Err(error);
            }
        };
    let request = if image_urls.is_empty() {
        model_service_api::ImageGenerationRequest::Generate {
            prompt: args.prompt,
        }
    } else {
        model_service_api::ImageGenerationRequest::Edit {
            prompt: args.prompt,
            image_urls,
        }
    };
    let generated = async {
        let result = tokio::select! {
            _ = cancellation_token.cancelled() => {
                return Err(FunctionCallError::RespondToModel(
                    "image generation was cancelled".to_string(),
                ));
            }
            result = attempt_context.generate_image(
                request,
                turn.runtime_turn_id_str().to_string(),
            ) => {
                result.map_err(|error| FunctionCallError::RespondToModel(error.to_string()))?
            }
        };

        let saved_path = save_generated_image(
            turn.as_ref(),
            &call.call_id,
            &result.base64,
        )
        .await;
        Ok::<_, FunctionCallError>(GeneratedImageOutput {
            base64: result.base64,
            output_format: result.output_format,
            attachment_id: new_image_attachment_id(),
            saved_path,
        })
    }.await;
    let output = match generated {
        Ok(output) => output,
        Err(error) => {
            emit_image_generation_failure(turn.as_ref(), &call.call_id, &arguments, &error).await;
            return Err(error);
        }
    };
    turn.emit_event(EventMsg::ImageGenerationEnd(
        ImageGenerationEndEvent {
            call_id: call.call_id.clone(),
            status: "completed".to_string(),
            arguments,
            revised_prompt: None,
            result: format!(
                "Generated image attachment_id={}{}",
                output.attachment_id,
                output
                    .saved_path
                    .as_ref()
                    .map(|path| format!(" saved_path={}", path.display()))
                    .unwrap_or_default()
            ),
            saved_path: output.saved_path.clone(),
            image_url: Some(output.image_url()),
        },
    ))
    .await;
    Ok(AnyToolResult {
        call_id: call.call_id,
        payload: call.payload,
        result: Box::new(output),
        post_tool_use_payload: None,
    })
}

fn image_generation_display_arguments(raw_arguments: &str) -> serde_json::Value {
    let Ok(serde_json::Value::Object(arguments)) = serde_json::from_str(raw_arguments) else {
        return json!({"malformed": true});
    };
    let mut display_arguments = serde_json::Map::new();
    if let Some(prompt) = arguments.get("prompt") {
        display_arguments.insert(
            "prompt".to_string(),
            match prompt {
                serde_json::Value::String(prompt) => {
                    serde_json::Value::String(redact_inline_payload(prompt))
                }
                _ => serde_json::Value::String("<invalid: expected string>".to_string()),
            },
        );
    }
    if let Some(paths) = arguments.get("referenced_image_paths") {
        display_arguments.insert(
            "referenced_image_paths".to_string(),
            match paths {
                serde_json::Value::Array(paths) => serde_json::Value::Array(
                    paths
                        .iter()
                        .map(|path| match path {
                            serde_json::Value::String(path) => {
                                serde_json::Value::String(redact_inline_payload(path))
                            }
                            _ => serde_json::Value::String(
                                "<invalid: expected path string>".to_string(),
                            ),
                        })
                        .collect(),
                ),
                _ => serde_json::Value::String("<invalid: expected array>".to_string()),
            },
        );
    }
    if let Some(count) = arguments.get("num_last_images_to_include") {
        display_arguments.insert(
            "num_last_images_to_include".to_string(),
            if count.is_u64() {
                count.clone()
            } else {
                serde_json::Value::String("<invalid: expected integer>".to_string())
            },
        );
    }
    serde_json::Value::Object(display_arguments)
}

fn redact_inline_payload(value: &str) -> String {
    let lowercase = value.to_ascii_lowercase();
    if lowercase.contains("data:image/")
        || lowercase.contains(";base64,")
        || lowercase.starts_with("blob:")
    {
        "[redacted inline image payload]".to_string()
    } else {
        codex_secrets::redact_secrets(value.to_string())
    }
}

fn bounded_image_generation_error(error: &FunctionCallError) -> String {
    let redacted = redact_inline_payload(&error.to_string());
    truncate_middle_chars(&redacted, MAX_DISPLAY_ERROR_CHARS)
}

async fn emit_image_generation_failure(
    turn: &dyn thread_service_api::ThreadRuntimeCapability,
    call_id: &str,
    arguments: &serde_json::Value,
    error: &FunctionCallError,
) {
    turn.emit_event(EventMsg::ImageGenerationEnd(
        ImageGenerationEndEvent {
            call_id: call_id.to_string(),
            status: "failed".to_string(),
            arguments: arguments.clone(),
            revised_prompt: None,
            result: bounded_image_generation_error(error),
            saved_path: None,
            image_url: None,
        },
    ))
    .await;
}

async fn select_images(
    args: &ImagegenArgs,
    index: &model_service_api::ModelVisibleImageIndex,
    turn: &dyn thread_service_api::ThreadRuntimeCapability,
) -> Result<Vec<String>, FunctionCallError> {
    let paths = args.referenced_image_paths.as_deref().unwrap_or_default();
    if paths.len() > MAX_EDIT_IMAGES {
        return Err(FunctionCallError::RespondToModel(format!(
            "`referenced_image_paths` must contain at most {MAX_EDIT_IMAGES} paths"
        )));
    }
    match (paths, args.num_last_images_to_include) {
        ([], None) => Ok(Vec::new()),
        (paths, None) => load_referenced_images(paths, turn).await,
        ([], Some(count)) => select_recent_images(index, count),
        (_, Some(_)) => Err(FunctionCallError::RespondToModel(
            "provide only one of `referenced_image_paths` or `num_last_images_to_include`"
                .to_string(),
        )),
    }
}

fn select_recent_images(
    index: &model_service_api::ModelVisibleImageIndex,
    count: usize,
) -> Result<Vec<String>, FunctionCallError> {
    if !(1..=MAX_EDIT_IMAGES).contains(&count) {
        return Err(FunctionCallError::RespondToModel(format!(
            "`num_last_images_to_include` must be between 1 and {MAX_EDIT_IMAGES}"
        )));
    }
    if index.images().len() < count {
        return Err(FunctionCallError::RespondToModel(format!(
            "requested the last {count} conversation images, but only {} were available",
            index.images().len()
        )));
    }
    index.images()[index.images().len() - count..]
        .iter()
        .map(|image| {
            image.image_url.clone().ok_or_else(|| {
                FunctionCallError::RespondToModel(format!(
                    "requested the last {count} conversation images, but that window includes a file-backed image that cannot be used for editing"
                ))
            })
        })
        .collect()
}

async fn load_referenced_images(
    paths: &[AbsolutePathBuf],
    turn: &dyn thread_service_api::ThreadRuntimeCapability,
) -> Result<Vec<String>, FunctionCallError> {
    let Some(turn_environment) = turn.resolve_environment(None)? else {
        return Err(FunctionCallError::RespondToModel(
            "referenced image paths are unavailable in this session".to_string(),
        ));
    };
    let sandbox = turn.file_system_sandbox_context(None, &turn_environment.cwd);
    let file_system = turn_environment.environment.filesystem();
    let mut images = Vec::with_capacity(paths.len());
    for path in paths {
        let metadata = file_system
            .get_metadata(path, Some(&sandbox))
            .await
            .map_err(|error| {
                FunctionCallError::RespondToModel(format!(
                    "unable to locate referenced image at `{}`: {error}",
                    path.display()
                ))
            })?;
        if !metadata.is_file {
            return Err(FunctionCallError::RespondToModel(format!(
                "referenced image path `{}` is not a file",
                path.display()
            )));
        }
        let bytes = file_system
            .read_file(path, Some(&sandbox))
            .await
            .map_err(|error| {
                FunctionCallError::RespondToModel(format!(
                    "unable to read referenced image at `{}`: {error}",
                    path.display()
                ))
            })?;
        validate_referenced_image_size(path, bytes.len())?;
        let image =
            load_for_prompt_bytes(path.as_path(), bytes, PromptImageMode::Original).map_err(
                |error| {
                    FunctionCallError::RespondToModel(format!(
                        "unable to process referenced image at `{}`: {error}",
                        path.display()
                    ))
                },
            )?;
        images.push(image.into_data_url());
    }
    Ok(images)
}

fn validate_referenced_image_size(
    path: &AbsolutePathBuf,
    size: usize,
) -> Result<(), FunctionCallError> {
    if size > MAX_REFERENCED_IMAGE_BYTES {
        return Err(FunctionCallError::RespondToModel(format!(
            "referenced image at `{}` exceeds the {} MiB limit",
            path.display(),
            MAX_REFERENCED_IMAGE_BYTES / (1024 * 1024)
        )));
    }
    Ok(())
}

fn image_generation_artifact_path(
    root: &AbsolutePathBuf,
    thread_id: &str,
    call_id: &str,
) -> AbsolutePathBuf {
    fn sanitize(value: &str) -> String {
        let sanitized: String = value
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        if sanitized.is_empty() {
            "generated_image".to_string()
        } else {
            sanitized
        }
    }

    root.join("generated_images")
        .join(sanitize(thread_id))
        .join(format!("{}.png", sanitize(call_id)))
}

async fn save_generated_image(
    turn: &dyn thread_service_api::ThreadRuntimeCapability,
    call_id: &str,
    base64: &str,
) -> Option<AbsolutePathBuf> {
    let turn_environment = match turn.resolve_environment(None) {
        Ok(Some(environment)) => environment,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(call_id, "unable to resolve image artifact environment: {error}");
            return None;
        }
    };
    let path = image_generation_artifact_path(
        &turn_environment.cwd,
        &turn.thread_id().to_string(),
        call_id,
    );
    let save_result = async {
        let base64 = base64.trim();
        if base64.len() > MAX_GENERATED_IMAGE_BASE64_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "generated image exceeds the file size limit",
            ));
        }
        let bytes = decode_base64_image_bytes(base64.as_bytes())
            .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
        if bytes.len() > MAX_GENERATED_IMAGE_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "generated image exceeds the file size limit",
            ));
        }
        let sandbox = turn.file_system_sandbox_context(None, &turn_environment.cwd);
        let file_system = turn_environment.environment.filesystem();
        let generated_images_dir = turn_environment.cwd.join("generated_images");
        ensure_real_directory(
            file_system.as_ref(),
            &generated_images_dir,
            &sandbox,
        )
        .await?;
        let thread_dir = path.parent().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "generated image path has no parent",
            )
        })?;
        ensure_real_directory(file_system.as_ref(), &thread_dir, &sandbox).await?;
        let canonical_cwd = file_system
            .canonicalize_identity(&turn_environment.cwd, Some(&sandbox))
            .await?;
        let canonical_thread_dir = file_system
            .canonicalize_identity(&thread_dir, Some(&sandbox))
            .await?;
        if !canonical_thread_dir.as_path().starts_with(canonical_cwd.as_path()) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "generated image directory resolves outside the environment cwd",
            ));
        }
        match file_system.get_metadata(&path, Some(&sandbox)).await {
            Ok(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "generated image destination already exists",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        file_system.write_file(&path, bytes, Some(&sandbox)).await?;
        Ok::<(), std::io::Error>(())
    }
    .await;
    match save_result {
        Ok(()) => Some(path),
        Err(error) => {
            tracing::warn!(
                call_id,
                output_path = %path.display(),
                "failed to save generated image: {error}"
            );
            None
        }
    }
}

async fn ensure_real_directory(
    file_system: &dyn codex_file_system::ExecutorFileSystem,
    path: &AbsolutePathBuf,
    sandbox: &codex_file_system::FileSystemSandboxContext,
) -> std::io::Result<()> {
    match file_system.get_metadata(path, Some(sandbox)).await {
        Ok(metadata) => {
            if metadata.is_symlink || !metadata.is_directory {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("`{}` is not a real directory", path.display()),
                ));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            file_system
                .create_directory(
                    path,
                    CreateDirectoryOptions { recursive: false },
                    Some(sandbox),
                )
                .await?;
            let metadata = file_system.get_metadata(path, Some(sandbox)).await?;
            if metadata.is_symlink || !metadata.is_directory {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    format!("`{}` is not a real directory", path.display()),
                ));
            }
        }
        Err(error) => return Err(error),
    }
    Ok(())
}

struct GeneratedImageOutput {
    base64: String,
    output_format: String,
    attachment_id: String,
    saved_path: Option<AbsolutePathBuf>,
}

impl GeneratedImageOutput {
    fn image_url(&self) -> String {
        format!(
            "data:image/{};base64,{}",
            self.output_format, self.base64
        )
    }
}

impl ToolOutput for GeneratedImageOutput {
    fn log_preview(&self) -> String {
        "[generated image]".to_string()
    }

    fn success_for_logging(&self) -> bool {
        true
    }

    fn to_response_item(&self, call_id: &str, _payload: &ToolPayload) -> ResponseInputItem {
        let image_url = self.image_url();
        ResponseInputItem::FunctionCallOutput {
            call_id: call_id.to_string(),
            output: FunctionCallOutputPayload {
                body: FunctionCallOutputBody::ContentItems(vec![
                    FunctionCallOutputContentItem::InputText {
                        text: image_open_tag_text_with_attachment_id(&self.attachment_id),
                    },
                    FunctionCallOutputContentItem::InputImage {
                        image_url,
                        detail: Some(DEFAULT_IMAGE_DETAIL),
                    },
                    FunctionCallOutputContentItem::InputText {
                        text: match &self.saved_path {
                            Some(path) => format!(
                                "Generated image attachment_id={}. Saved to {}.",
                                self.attachment_id,
                                path.display()
                            ),
                            None => format!(
                                "Generated image attachment_id={}.",
                                self.attachment_id
                            ),
                        },
                    },
                ]),
                success: Some(true),
            },
        }
    }

    fn code_mode_result(&self, _payload: &ToolPayload) -> serde_json::Value {
        json!({
            "image_url": self.image_url(),
            "attachment_id": self.attachment_id,
            "saved_path": self.saved_path.as_ref().map(|path| path.display().to_string()),
        })
    }
}

#[cfg(test)]
mod tests {
    use model_service_api::ModelVisibleImage;
    use model_service_api::ModelVisibleImageIndex;

    use super::*;

    #[test]
    fn generated_image_output_exposes_a_typed_inline_data_url() {
        let output = GeneratedImageOutput {
            base64: "cG5n".to_string(),
            output_format: "png".to_string(),
            attachment_id: "image-1".to_string(),
            saved_path: None,
        };

        assert_eq!(output.image_url(), "data:image/png;base64,cG5n");
    }

    #[test]
    fn schema_args_reject_unknown_fields_and_accept_official_selectors() {
        let args: ImagegenArgs = serde_json::from_value(json!({
            "prompt": "edit",
            "referenced_image_paths": ["/tmp/one.png"],
        }))
        .expect("official path selector should parse");
        assert_eq!(args.referenced_image_paths.unwrap().len(), 1);

        serde_json::from_value::<ImagegenArgs>(json!({
            "prompt": "edit",
            "image_attachment_ids": ["legacy"],
        }))
        .expect_err("non-official attachment selector must be rejected");
    }

    #[test]
    fn display_arguments_allowlist_invocation_fields_and_drop_inline_data() {
        let arguments = image_generation_display_arguments(
            r#"{
                "prompt":"edit the reference",
                "referenced_image_paths":["/tmp/one.png"],
                "num_last_images_to_include":2,
                "image_url":"data:image/png;base64,c2VjcmV0",
                "private_extension":"secret"
            }"#,
        );

        assert_eq!(
            arguments,
            json!({
                "prompt": "edit the reference",
                "referenced_image_paths": ["/tmp/one.png"],
                "num_last_images_to_include": 2,
            })
        );
        assert!(!arguments.to_string().contains("base64"));
        assert!(!arguments.to_string().contains("secret"));
        assert_eq!(
            image_generation_display_arguments("{"),
            json!({"malformed": true})
        );
        assert_eq!(
            image_generation_display_arguments(
                r#"{
                    "prompt":{"nested":"data:image/png;base64,c2VjcmV0"},
                    "referenced_image_paths":[
                        "data:image/png;base64,c2VjcmV0",
                        {"private":"secret"}
                    ],
                    "num_last_images_to_include":"two"
                }"#,
            ),
            json!({
                "prompt": "<invalid: expected string>",
                "referenced_image_paths": [
                    "[redacted inline image payload]",
                    "<invalid: expected path string>",
                ],
                "num_last_images_to_include": "<invalid: expected integer>",
            })
        );
    }

    #[test]
    fn display_error_is_bounded_and_redacts_secrets_and_inline_payloads() {
        let long_error = FunctionCallError::RespondToModel(format!(
            "token=super-secret {}",
            "provider failure ".repeat(500)
        ));
        let bounded = bounded_image_generation_error(&long_error);
        assert!(bounded.len() < long_error.to_string().len());
        assert!(bounded.len() <= MAX_DISPLAY_ERROR_CHARS + 128);
        assert!(!bounded.contains("super-secret"));

        let inline_error = FunctionCallError::RespondToModel(
            "provider returned data:image/png;base64,c2VjcmV0".to_string(),
        );
        assert_eq!(
            bounded_image_generation_error(&inline_error),
            "[redacted inline image payload]"
        );
    }

    #[test]
    fn recent_selection_preserves_order_and_rejects_file_backed_window() {
        let index = ModelVisibleImageIndex::new(vec![
            ModelVisibleImage {
                attachment_id: Some("one".to_string()),
                image_url: Some("data:image/png;base64,one".to_string()),
            },
            ModelVisibleImage {
                attachment_id: Some("file".to_string()),
                image_url: None,
            },
            ModelVisibleImage {
                attachment_id: Some("three".to_string()),
                image_url: Some("data:image/png;base64,three".to_string()),
            },
        ]);

        assert_eq!(
            select_recent_images(&index, 1)
                .expect("the most recent inline image should be reusable"),
            vec!["data:image/png;base64,three".to_string()]
        );
        let error = select_recent_images(&index, 2)
            .expect_err("a file-backed image in the exact window must fail");
        assert!(error.to_string().contains("file-backed"));
    }

    #[test]
    fn artifact_path_uses_official_sanitization() {
        let root = AbsolutePathBuf::current_dir().expect("cwd is absolute");
        assert_eq!(
            image_generation_artifact_path(&root, "../thread", "../call"),
            root.join("generated_images")
                .join("___thread")
                .join("___call.png")
        );
    }

    #[test]
    fn referenced_image_size_limit_is_inclusive() {
        let path = AbsolutePathBuf::current_dir()
            .expect("cwd is absolute")
            .join("reference.png");

        validate_referenced_image_size(&path, MAX_REFERENCED_IMAGE_BYTES)
            .expect("the exact limit should be accepted");
        let error = validate_referenced_image_size(&path, MAX_REFERENCED_IMAGE_BYTES + 1)
            .expect_err("bytes above the limit should be rejected");
        assert!(error.to_string().contains("32 MiB"));
    }
}

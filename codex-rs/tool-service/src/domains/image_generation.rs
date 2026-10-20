use std::sync::Arc;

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
const MAX_EDIT_IMAGES: usize = 16;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ImagegenArgs {
    prompt: String,
    #[serde(default)]
    image_attachment_ids: Option<Vec<String>>,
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
            "image_attachment_ids": {
                "type": "array",
                "items": { "type": "string" },
                "maxItems": MAX_EDIT_IMAGES,
                "description": "Opaque attachment IDs of model-visible images to edit."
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
    let args: ImagegenArgs = serde_json::from_str(call.function_arguments()?)
        .map_err(|error| FunctionCallError::RespondToModel(error.to_string()))?;
    if args.prompt.trim().is_empty() {
        return Err(FunctionCallError::RespondToModel(
            "`prompt` must not be empty".to_string(),
        ));
    }
    let image_urls = select_images(&args, attempt_context.visible_images())?;
    turn.emit_event(EventMsg::ImageGenerationBegin(
        ImageGenerationBeginEvent {
            call_id: call.call_id.clone(),
            turn_id: turn.runtime_turn_id(),
        },
    ))
    .await;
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

        Ok::<_, FunctionCallError>(GeneratedImageOutput {
            base64: result.base64,
            output_format: result.output_format,
            attachment_id: new_image_attachment_id(),
        })
    }.await;
    let output = match generated {
        Ok(output) => output,
        Err(error) => {
            if cancellation_token.is_cancelled() {
                return Err(error);
            }
            turn.emit_event(EventMsg::ImageGenerationEnd(
                ImageGenerationEndEvent {
                    call_id: call.call_id.clone(),
                    status: "failed".to_string(),
                    revised_prompt: None,
                    result: error.to_string(),
                    saved_path: None,
                },
            ))
            .await;
            return Err(error);
        }
    };
    turn.emit_event(EventMsg::ImageGenerationEnd(
        ImageGenerationEndEvent {
            call_id: call.call_id.clone(),
            status: "completed".to_string(),
            revised_prompt: None,
            result: format!(
                "Generated image attachment_id={}",
                output.attachment_id
            ),
            saved_path: None,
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

fn select_images(
    args: &ImagegenArgs,
    index: &model_service_api::ModelVisibleImageIndex,
) -> Result<Vec<String>, FunctionCallError> {
    match (
        args.image_attachment_ids.as_deref().unwrap_or_default(),
        args.num_last_images_to_include,
    ) {
        ([], None) => Ok(Vec::new()),
        (ids, None) => {
            if ids.len() > MAX_EDIT_IMAGES {
                return Err(FunctionCallError::RespondToModel(format!(
                    "`image_attachment_ids` must contain at most {MAX_EDIT_IMAGES} ids"
                )));
            }
            ids.iter()
                .map(|id| {
                    let image = index.unique_by_attachment_id(id).ok_or_else(|| {
                        FunctionCallError::RespondToModel(format!(
                            "image attachment id `{id}` is unavailable or ambiguous"
                        ))
                    })?;
                    image.image_url.clone().ok_or_else(|| {
                        FunctionCallError::RespondToModel(format!(
                            "image attachment id `{id}` is file-backed and cannot be used for editing"
                        ))
                    })
                })
                .collect()
        }
        ([], Some(count)) if (1..=MAX_EDIT_IMAGES).contains(&count) => {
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
        ([], Some(_)) => Err(FunctionCallError::RespondToModel(format!(
            "`num_last_images_to_include` must be between 1 and {MAX_EDIT_IMAGES}"
        ))),
        (_, Some(_)) => Err(FunctionCallError::RespondToModel(
            "provide only one of `image_attachment_ids` or `num_last_images_to_include`"
                .to_string(),
        )),
    }
}

struct GeneratedImageOutput {
    base64: String,
    output_format: String,
    attachment_id: String,
}

impl ToolOutput for GeneratedImageOutput {
    fn log_preview(&self) -> String {
        "[generated image]".to_string()
    }

    fn success_for_logging(&self) -> bool {
        true
    }

    fn to_response_item(&self, call_id: &str, _payload: &ToolPayload) -> ResponseInputItem {
        let image_url = format!(
            "data:image/{};base64,{}",
            self.output_format, self.base64
        );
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
                        text: format!("Generated image attachment_id={}.", self.attachment_id),
                    },
                ]),
                success: Some(true),
            },
        }
    }

    fn code_mode_result(&self, _payload: &ToolPayload) -> serde_json::Value {
        json!({
            "image_url": format!("data:image/{};base64,{}", self.output_format, self.base64),
            "attachment_id": self.attachment_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use model_service_api::ModelVisibleImage;
    use model_service_api::ModelVisibleImageIndex;

    use super::*;

    fn args(
        image_attachment_ids: Option<Vec<&str>>,
        num_last_images_to_include: Option<usize>,
    ) -> ImagegenArgs {
        ImagegenArgs {
            prompt: "edit".to_string(),
            image_attachment_ids: image_attachment_ids.map(|ids| {
                ids.into_iter().map(str::to_string).collect()
            }),
            num_last_images_to_include,
        }
    }

    #[test]
    fn attachment_id_selection_rejects_duplicate_ids() {
        let index = ModelVisibleImageIndex::new(vec![
            ModelVisibleImage {
                attachment_id: Some("duplicate".to_string()),
                image_url: Some("data:image/png;base64,first".to_string()),
            },
            ModelVisibleImage {
                attachment_id: Some("duplicate".to_string()),
                image_url: Some("data:image/png;base64,second".to_string()),
            },
        ]);

        let error = select_images(&args(Some(vec!["duplicate"]), None), &index)
            .expect_err("duplicate attachment ids must be ambiguous");
        assert!(error.to_string().contains("unavailable or ambiguous"));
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
            select_images(&args(None, Some(1)), &index)
                .expect("the most recent inline image should be reusable"),
            vec!["data:image/png;base64,three".to_string()]
        );
        let error = select_images(&args(None, Some(2)), &index)
            .expect_err("a file-backed image in the exact window must fail");
        assert!(error.to_string().contains("file-backed"));
    }

    #[test]
    fn selectors_are_mutually_exclusive() {
        let error = select_images(
            &args(Some(vec!["one"]), Some(1)),
            &ModelVisibleImageIndex::default(),
        )
        .expect_err("both selectors must not be accepted");
        assert!(error.to_string().contains("only one"));
    }
}

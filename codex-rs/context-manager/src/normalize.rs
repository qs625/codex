use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ResponseItem;
use protocol::openai_models::InputModality;
use std::collections::HashSet;

use crate::error_or_panic;
use tracing::info;
use utils_image::compress_inline_image_data_url;
use utils_image::inline_image_target_bytes;

const IMAGE_CONTENT_OMITTED_PLACEHOLDER: &str =
    "image content omitted because you do not support image input";

pub fn ensure_call_outputs_present(items: &mut Vec<ResponseItem>) {
    // Collect synthetic outputs to insert immediately after their calls.
    // Store the insertion position (index of call) alongside the item so
    // we can insert in reverse order and avoid index shifting.
    let mut missing_outputs_to_insert: Vec<(usize, ResponseItem)> = Vec::new();

    for (idx, item) in items.iter().enumerate() {
        match item {
            ResponseItem::FunctionCall { call_id, .. } => {
                let has_output = items.iter().any(|i| match i {
                    ResponseItem::FunctionCallOutput {
                        call_id: existing, ..
                    } => existing == call_id,
                    _ => false,
                });

                if !has_output {
                    info!("Function call output is missing for call id: {call_id}");
                    missing_outputs_to_insert.push((
                        idx,
                        ResponseItem::FunctionCallOutput {
                            call_id: call_id.clone(),
                            output: FunctionCallOutputPayload::from_text("aborted".to_string()),
                        },
                    ));
                }
            }
            ResponseItem::ToolSearchCall {
                call_id: Some(call_id),
                ..
            } => {
                let has_output = items.iter().any(|i| match i {
                    ResponseItem::ToolSearchOutput {
                        call_id: Some(existing),
                        ..
                    } => existing == call_id,
                    _ => false,
                });

                if !has_output {
                    info!("Tool search output is missing for call id: {call_id}");
                    missing_outputs_to_insert.push((
                        idx,
                        ResponseItem::ToolSearchOutput {
                            call_id: Some(call_id.clone()),
                            status: "completed".to_string(),
                            execution: "client".to_string(),
                            tools: Vec::new(),
                        },
                    ));
                }
            }
            ResponseItem::CustomToolCall { call_id, .. } => {
                let has_output = items.iter().any(|i| match i {
                    ResponseItem::CustomToolCallOutput {
                        call_id: existing, ..
                    } => existing == call_id,
                    _ => false,
                });

                if !has_output {
                    error_or_panic(format!(
                        "Custom tool call output is missing for call id: {call_id}"
                    ));
                    missing_outputs_to_insert.push((
                        idx,
                        ResponseItem::CustomToolCallOutput {
                            call_id: call_id.clone(),
                            name: None,
                            output: FunctionCallOutputPayload::from_text("aborted".to_string()),
                        },
                    ));
                }
            }
            // LocalShellCall is represented in upstream streams by a FunctionCallOutput
            ResponseItem::LocalShellCall { call_id, .. } => {
                if let Some(call_id) = call_id.as_ref() {
                    let has_output = items.iter().any(|i| match i {
                        ResponseItem::FunctionCallOutput {
                            call_id: existing, ..
                        } => existing == call_id,
                        _ => false,
                    });

                    if !has_output {
                        error_or_panic(format!(
                            "Local shell call output is missing for call id: {call_id}"
                        ));
                        missing_outputs_to_insert.push((
                            idx,
                            ResponseItem::FunctionCallOutput {
                                call_id: call_id.clone(),
                                output: FunctionCallOutputPayload::from_text("aborted".to_string()),
                            },
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    // Insert synthetic outputs in reverse index order to avoid re-indexing.
    for (idx, output_item) in missing_outputs_to_insert.into_iter().rev() {
        items.insert(idx + 1, output_item);
    }
}

/// Remove tool outputs that have no matching call, returning a description of
/// each removed orphan.
///
/// Reporting is left to the caller: the prompt-projection path reports on the
/// throwaway clone, while the source-history prune reports once before the item
/// is permanently removed. Returning the descriptions (instead of reporting
/// inline) also lets tests observe the removal without tripping the
/// debug-build panic in `error_or_panic`.
pub fn take_orphan_outputs(items: &mut Vec<ResponseItem>) -> Vec<String> {
    take_orphan_outputs_with_positions(items).0
}

/// Like [`take_orphan_outputs`], but also returns the original indices of the
/// removed orphans.
///
/// Callers that keep a positional cursor into the same item list (for example
/// the session's `compact_window_start`) need the removed positions, not just
/// the count, to shift that cursor by the right amount.
pub fn take_orphan_outputs_with_positions(
    items: &mut Vec<ResponseItem>,
) -> (Vec<String>, Vec<usize>) {
    let function_call_ids: HashSet<String> = items
        .iter()
        .filter_map(|i| match i {
            ResponseItem::FunctionCall { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect();

    let tool_search_call_ids: HashSet<String> = items
        .iter()
        .filter_map(|i| match i {
            ResponseItem::ToolSearchCall {
                call_id: Some(call_id),
                ..
            } => Some(call_id.clone()),
            _ => None,
        })
        .collect();

    let local_shell_call_ids: HashSet<String> = items
        .iter()
        .filter_map(|i| match i {
            ResponseItem::LocalShellCall {
                call_id: Some(call_id),
                ..
            } => Some(call_id.clone()),
            _ => None,
        })
        .collect();

    let custom_tool_call_ids: HashSet<String> = items
        .iter()
        .filter_map(|i| match i {
            ResponseItem::CustomToolCall { call_id, .. } => Some(call_id.clone()),
            _ => None,
        })
        .collect();

    let mut removed = Vec::new();
    let mut removed_positions = Vec::new();
    let mut index = 0usize;
    items.retain(|item| {
        let keep = match item {
            ResponseItem::FunctionCallOutput { call_id, .. } => {
                let has_match =
                    function_call_ids.contains(call_id) || local_shell_call_ids.contains(call_id);
                if !has_match {
                    removed.push(format!(
                        "Orphan function call output for call id: {call_id}"
                    ));
                }
                has_match
            }
            ResponseItem::CustomToolCallOutput { call_id, .. } => {
                let has_match = custom_tool_call_ids.contains(call_id);
                if !has_match {
                    removed.push(format!(
                        "Orphan custom tool call output for call id: {call_id}"
                    ));
                }
                has_match
            }
            ResponseItem::ToolSearchOutput { execution, .. } if execution == "server" => true,
            ResponseItem::ToolSearchOutput {
                call_id: Some(call_id),
                ..
            } => {
                let has_match = tool_search_call_ids.contains(call_id);
                if !has_match {
                    removed.push(format!("Orphan tool search output for call id: {call_id}"));
                }
                has_match
            }
            ResponseItem::ToolSearchOutput { call_id: None, .. } => true,
            _ => true,
        };
        if !keep {
            removed_positions.push(index);
        }
        index += 1;
        keep
    });
    (removed, removed_positions)
}

pub fn remove_corresponding_for(items: &mut Vec<ResponseItem>, item: &ResponseItem) {
    match item {
        ResponseItem::FunctionCall { call_id, .. } => {
            remove_first_matching(items, |i| {
                matches!(
                    i,
                    ResponseItem::FunctionCallOutput {
                        call_id: existing, ..
                    } if existing == call_id
                )
            });
        }
        ResponseItem::FunctionCallOutput { call_id, .. } => {
            if let Some(pos) = items.iter().position(|i| {
                matches!(i, ResponseItem::FunctionCall { call_id: existing, .. } if existing == call_id)
            }) {
                items.remove(pos);
            } else if let Some(pos) = items.iter().position(|i| {
                matches!(i, ResponseItem::LocalShellCall { call_id: Some(existing), .. } if existing == call_id)
            }) {
                items.remove(pos);
            }
        }
        ResponseItem::ToolSearchCall {
            call_id: Some(call_id),
            ..
        } => {
            remove_first_matching(items, |i| {
                matches!(
                    i,
                    ResponseItem::ToolSearchOutput {
                        call_id: Some(existing),
                        ..
                    } if existing == call_id
                )
            });
        }
        ResponseItem::ToolSearchOutput {
            call_id: Some(call_id),
            ..
        } => {
            remove_first_matching(
                items,
                |i| {
                    matches!(
                        i,
                        ResponseItem::ToolSearchCall {
                            call_id: Some(existing),
                            ..
                        } if existing == call_id
                    )
                },
            );
        }
        ResponseItem::CustomToolCall { call_id, .. } => {
            remove_first_matching(items, |i| {
                matches!(
                    i,
                    ResponseItem::CustomToolCallOutput {
                        call_id: existing, ..
                    } if existing == call_id
                )
            });
        }
        ResponseItem::CustomToolCallOutput { call_id, .. } => {
            remove_first_matching(
                items,
                |i| matches!(i, ResponseItem::CustomToolCall { call_id: existing, .. } if existing == call_id),
            );
        }
        ResponseItem::LocalShellCall {
            call_id: Some(call_id),
            ..
        } => {
            remove_first_matching(items, |i| {
                matches!(
                    i,
                    ResponseItem::FunctionCallOutput {
                        call_id: existing, ..
                    } if existing == call_id
                )
            });
        }
        _ => {}
    }
}

fn remove_first_matching<F>(items: &mut Vec<ResponseItem>, predicate: F)
where
    F: Fn(&ResponseItem) -> bool,
{
    if let Some(pos) = items.iter().position(predicate) {
        items.remove(pos);
    }
}

/// Strip image content from messages and tool outputs when the model does not support images.
/// When `input_modalities` contains `InputModality::Image`, no stripping is performed.
pub fn strip_images_when_unsupported(
    input_modalities: &[InputModality],
    items: &mut [ResponseItem],
) {
    let supports_images = input_modalities.contains(&InputModality::Image);
    if supports_images {
        return;
    }

    for item in items.iter_mut() {
        match item {
            ResponseItem::Message { content, .. }
            | ResponseItem::CodeModeCellNotification { content, .. } => {
                let mut normalized_content = Vec::with_capacity(content.len());
                for content_item in content.iter() {
                    match content_item {
                        ContentItem::InputImage { .. } => {
                            normalized_content.push(ContentItem::InputText {
                                text: IMAGE_CONTENT_OMITTED_PLACEHOLDER.to_string(),
                            });
                        }
                        _ => normalized_content.push(content_item.clone()),
                    }
                }
                *content = normalized_content;
            }
            ResponseItem::FunctionCallOutput { output, .. }
            | ResponseItem::CustomToolCallOutput { output, .. } => {
                if let Some(content_items) = output.content_items_mut() {
                    let mut normalized_content_items = Vec::with_capacity(content_items.len());
                    for content_item in content_items.iter() {
                        match content_item {
                            FunctionCallOutputContentItem::InputImage { .. } => {
                                normalized_content_items.push(
                                    FunctionCallOutputContentItem::InputText {
                                        text: IMAGE_CONTENT_OMITTED_PLACEHOLDER.to_string(),
                                    },
                                );
                            }
                            _ => normalized_content_items.push(content_item.clone()),
                        }
                    }
                    *content_items = normalized_content_items;
                }
            }
            ResponseItem::ImageGenerationCall { result, .. } => {
                result.clear();
            }
            _ => {}
        }
    }
}

/// Compress every inline image in the projection so history replay (including
/// images produced by tools) fits the request-body budget.
///
/// This runs inside `normalize_history`, so every prompt projection sees the
/// compressed form. The wire-size estimates used for recovery trimming operate
/// on the same compressed items.
pub fn compress_inline_images(items: &mut [ResponseItem]) {
    let image_count = items.iter().map(count_inline_images).sum::<usize>();
    if image_count == 0 {
        return;
    }
    let target_bytes = inline_image_target_bytes(image_count);
    for item in items.iter_mut() {
        match item {
            ResponseItem::Message { content, .. }
            | ResponseItem::CodeModeCellNotification { content, .. } => {
                for content_item in content.iter_mut() {
                    if let ContentItem::InputImage { image_url, .. } = content_item {
                        *image_url = compress_inline_image_data_url(image_url, target_bytes);
                    }
                }
            }
            ResponseItem::FunctionCallOutput { output, .. }
            | ResponseItem::CustomToolCallOutput { output, .. } => {
                if let Some(content_items) = output.content_items_mut() {
                    for content_item in content_items.iter_mut() {
                        if let FunctionCallOutputContentItem::InputImage { image_url, .. } =
                            content_item
                        {
                            *image_url = compress_inline_image_data_url(image_url, target_bytes);
                        }
                    }
                }
            }
            // MCP attachments only become `InputImage` items at wire time, so
            // compress the stored data URLs here or they bypass this budget.
            ResponseItem::McpInput { input, .. } => {
                for attachment in input.attachments.iter_mut() {
                    if attachment.kind.as_deref() != Some("image") {
                        continue;
                    }
                    if let Some(data_url) = attachment.data_url.as_mut() {
                        *data_url = compress_inline_image_data_url(data_url, target_bytes);
                    }
                }
            }
            // `ImageGenerationCall.result` is raw base64 (no `data:` prefix)
            // that the client wraps as `data:image/png;base64,...`. The
            // PNG-only compressor keeps that declared MIME type honest.
            ResponseItem::ImageGenerationCall { result, .. } if !result.is_empty() => {
                let data_url = format!("data:image/png;base64,{result}");
                let compressed = utils_image::compress_inline_png_data_url(&data_url, target_bytes);
                if let Some(payload) = compressed.strip_prefix("data:image/png;base64,") {
                    *result = payload.to_string();
                }
            }
            _ => {}
        }
    }
}

fn count_inline_images(item: &ResponseItem) -> usize {
    match item {
        ResponseItem::Message { content, .. }
        | ResponseItem::CodeModeCellNotification { content, .. } => content
            .iter()
            .filter(|content_item| matches!(content_item, ContentItem::InputImage { .. }))
            .count(),
        ResponseItem::FunctionCallOutput { output, .. }
        | ResponseItem::CustomToolCallOutput { output, .. } => output
            .content_items()
            .map(|content_items| {
                content_items
                    .iter()
                    .filter(|content_item| {
                        matches!(
                            content_item,
                            FunctionCallOutputContentItem::InputImage { .. }
                        )
                    })
                    .count()
            })
            .unwrap_or(0),
        ResponseItem::McpInput { input, .. } => input
            .attachments
            .iter()
            .filter(|attachment| {
                attachment.kind.as_deref() == Some("image") && attachment.data_url.is_some()
            })
            .count(),
        ResponseItem::ImageGenerationCall { result, .. } => usize::from(!result.is_empty()),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
    use image::ImageBuffer;
    use image::Rgba;
    use protocol::mcp_input::McpAttachment;
    use protocol::mcp_input::McpInput;
    use protocol::mcp_input::McpInputKind;

    fn detail_rich_png(width: u32, height: u32) -> Vec<u8> {
        let mut image = ImageBuffer::from_pixel(width, height, Rgba([250u8, 250, 250, 255]));
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            *pixel = if (x / 3 + y / 3) % 2 == 0 {
                Rgba([16, 16, 16, 255])
            } else {
                Rgba([
                    (x % 251) as u8,
                    (y % 241) as u8,
                    ((x ^ y) % 233) as u8,
                    255,
                ])
            };
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("encode png");
        bytes.into_inner()
    }

    fn png_data_url() -> String {
        format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(detail_rich_png(2048, 1286))
        )
    }

    fn assert_compressed(item: &ResponseItem, original_url: &str) {
        let ResponseItem::Message { content, .. } = item else {
            panic!("expected message");
        };
        let [ContentItem::InputImage { image_url, .. }] = content.as_slice() else {
            panic!("expected one image");
        };
        assert!(image_url.starts_with("data:image/"));
        assert!(image_url.len() < original_url.len());
    }

    #[test]
    fn compresses_message_images() {
        let url = png_data_url();
        let mut items = vec![ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputImage {
                image_url: url.clone(),
                detail: None,
            }],
            phase: None,
        }];
        compress_inline_images(&mut items);
        assert_compressed(&items[0], &url);
    }

    #[test]
    fn compresses_function_call_output_images() {
        let url = png_data_url();
        let mut items = vec![ResponseItem::FunctionCallOutput {
            call_id: "call-1".to_string(),
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputImage {
                    image_url: url.clone(),
                    detail: None,
                },
            ]),
        }];
        compress_inline_images(&mut items);
        let ResponseItem::FunctionCallOutput { output, .. } = &items[0] else {
            panic!("expected function call output");
        };
        let [FunctionCallOutputContentItem::InputImage { image_url, .. }] =
            output.content_items().expect("content items")
        else {
            panic!("expected one image");
        };
        assert!(image_url.len() < url.len());
    }

    #[test]
    fn compresses_custom_tool_output_images() {
        let url = png_data_url();
        let mut items = vec![ResponseItem::CustomToolCallOutput {
            call_id: "tool-1".to_string(),
            name: None,
            output: FunctionCallOutputPayload::from_content_items(vec![
                FunctionCallOutputContentItem::InputImage {
                    image_url: url.clone(),
                    detail: None,
                },
            ]),
        }];
        compress_inline_images(&mut items);
        let ResponseItem::CustomToolCallOutput { output, .. } = &items[0] else {
            panic!("expected custom tool output");
        };
        let [FunctionCallOutputContentItem::InputImage { image_url, .. }] =
            output.content_items().expect("content items")
        else {
            panic!("expected one image");
        };
        assert!(image_url.len() < url.len());
    }

    #[test]
    fn compresses_code_mode_cell_notification_images() {
        let url = png_data_url();
        let mut items = vec![ResponseItem::CodeModeCellNotification {
            id: Some("cell".to_string()),
            origin_turn_id: "turn".to_string(),
            origin_call_id: "call".to_string(),
            cell_id: "cell".to_string(),
            status: protocol::models::CodeModeCellStatus::Completed,
            content: vec![ContentItem::InputImage {
                image_url: url.clone(),
                detail: None,
            }],
        }];
        compress_inline_images(&mut items);
        let ResponseItem::CodeModeCellNotification { content, .. } = &items[0] else {
            panic!("expected code mode notification");
        };
        let [ContentItem::InputImage { image_url, .. }] = content.as_slice() else {
            panic!("expected one image");
        };
        assert!(image_url.len() < url.len());
    }

    #[test]
    fn compresses_mcp_image_attachments_only() {
        let url = png_data_url();
        let mut items = vec![ResponseItem::McpInput {
            id: None,
            input: McpInput {
                kind: McpInputKind::McpServer,
                server_name: "server".to_string(),
                input_id: "input".to_string(),
                text: None,
                attachments: vec![
                    McpAttachment {
                        kind: Some("image".to_string()),
                        mime: Some("image/png".to_string()),
                        name: Some("shot.png".to_string()),
                        path: None,
                        data_url: Some(url.clone()),
                        size: None,
                    },
                    McpAttachment {
                        kind: Some("file".to_string()),
                        mime: None,
                        name: Some("notes.txt".to_string()),
                        path: Some("/tmp/notes.txt".to_string()),
                        data_url: None,
                        size: None,
                    },
                ],
                content: serde_json::Value::Null,
                source: None,
                created_at_ms: None,
            },
        }];
        compress_inline_images(&mut items);
        let ResponseItem::McpInput { input, .. } = &items[0] else {
            panic!("expected mcp input");
        };
        let compressed = input.attachments[0].data_url.as_ref().expect("data url");
        assert!(compressed.len() < url.len());
        assert_eq!(
            input.attachments[1].path.as_deref(),
            Some("/tmp/notes.txt")
        );
    }

    #[test]
    fn compresses_image_generation_result() {
        let raw = detail_rich_png(2048, 1286);
        let original_result = BASE64_STANDARD.encode(&raw);
        let mut items = vec![ResponseItem::ImageGenerationCall {
            id: "ig".to_string(),
            status: "completed".to_string(),
            revised_prompt: None,
            result: original_result.clone(),
        }];
        compress_inline_images(&mut items);
        let ResponseItem::ImageGenerationCall { result, .. } = &items[0] else {
            panic!("expected image generation call");
        };
        assert!(result.len() < original_result.len());
        let decoded = BASE64_STANDARD.decode(result).expect("valid base64");
        assert!(decoded.len() < raw.len());
    }

    #[test]
    fn non_data_urls_are_returned_unchanged() {
        let mut items = vec![ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputImage {
                image_url: "https://example.com/image.png".to_string(),
                detail: None,
            }],
            phase: None,
        }];
        compress_inline_images(&mut items);
        let ResponseItem::Message { content, .. } = &items[0] else {
            panic!("expected message");
        };
        let [ContentItem::InputImage { image_url, .. }] = content.as_slice() else {
            panic!("expected one image");
        };
        assert_eq!(image_url, "https://example.com/image.png");
    }
}

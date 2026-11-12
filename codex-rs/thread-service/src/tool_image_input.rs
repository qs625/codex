//! Admission of newly completed tool images, never a history projection.
use base64::Engine;
use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::ResponseItem;

pub(crate) fn admit_tool_images(item: &mut ResponseItem) {
    if let ResponseItem::CodeModeCellNotification { content, .. } = item {
        for (index, item) in content.iter_mut().enumerate() {
            if let ContentItem::InputImage { image_url, .. } = item
                && let Some(reason) = invalid_inline_image(image_url)
            {
                *item = ContentItem::InputText { text: unavailable_notice(index, reason) };
            }
        }
        return;
    }
    let output = match item {
        ResponseItem::FunctionCallOutput { output, .. }
        | ResponseItem::CustomToolCallOutput { output, .. } => output,
        _ => return,
    };
    let Some(items) = output.content_items_mut() else {
        return;
    };
    for (index, item) in items.iter_mut().enumerate() {
        let FunctionCallOutputContentItem::InputImage { image_url, .. } = item else {
            continue;
        };
        if let Some(reason) = invalid_inline_image(image_url) {
            // The enclosing tool result retains the original call ID. Never
            // interpolate image data, URLs, provider errors or credentials.
            *item = FunctionCallOutputContentItem::InputText {
                text: unavailable_notice(index, reason),
            };
        }
    }
}

fn unavailable_notice(index: usize, reason: &str) -> String {
    format!("[Image unavailable: omitted tool result content[{index}]: {reason}. Other tool content is unchanged.]")
}

fn invalid_inline_image(url: &str) -> Option<&'static str> {
    if url.is_empty() {
        return Some("empty image source");
    }
    // Remote images are not downloaded or judged by their URL here.
    if !url.get(..5).is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:")) {
        return None;
    }
    let Some((header, payload)) = url.split_once(',') else {
        return Some("malformed image data URL");
    };
    let mut metadata = header[5..].split(';');
    let mime = metadata.next().unwrap_or_default();
    if !mime.get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case("image/"))
        || mime.len() == 6
    {
        return Some("image data URL has no image MIME type");
    }
    if !metadata.any(|part| part.eq_ignore_ascii_case("base64")) {
        return Some("image data URL is not base64 encoded");
    }
    if payload.is_empty() {
        return Some("empty image data");
    }
    // Validate borrowed payload in aligned chunks with constant scratch space.
    // No decoded image, full base64 copy or format sniffing is required.
    let chunks = payload.as_bytes().chunks(4096);
    let count = chunks.len();
    let mut scratch = [0u8; 3072];
    for (index, chunk) in chunks.enumerate() {
        if (index + 1 < count && chunk.contains(&b'='))
            || base64::engine::general_purpose::STANDARD
                .decode_slice(chunk, &mut scratch)
                .is_err()
        {
            return Some("invalid base64 image data");
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::models::FunctionCallOutputPayload;
    use protocol::models::ResponseInputItem;

    fn image(url: &str) -> FunctionCallOutputContentItem {
        FunctionCallOutputContentItem::InputImage { image_url: url.into(), detail: None }
    }

    #[test]
    fn admission_is_local_bounded_and_does_not_guess_remote_image_validity() {
        for url in [
            "", "data:image/png;base64,", "data:image/png;base64,AA",
            "data:image/png;base64,%%%secret", "data:image/png,AAAA",
            "data:;base64,AAAA", "data:text/plain;base64,AAAA",
            "data:image/png;base64",
        ] {
            assert!(invalid_inline_image(url).is_some(), "{url}");
        }
        for url in [
            "https://example.test/image.png", "http://localhost/image",
            "data:image/png;base64,iVBORw0KGgo=",
            "data:image/jpeg;base64,/9j/2Q==",
            "data:image/webp;base64,UklGRg==",
            "data:image/gif;base64,R0lGODlh",
        ] {
            assert_eq!(invalid_inline_image(url), None);
        }
        let valid = format!("data:image/png;base64,{}AA==", "AAAA".repeat(2048));
        assert_eq!(invalid_inline_image(&valid), None);
        let padding_inside = format!("data:image/png;base64,{}AAAA", "AA==".repeat(1024));
        assert!(invalid_inline_image(&padding_inside).is_some());
    }

    #[test]
    fn new_custom_and_mcp_results_preserve_raw_audit_and_other_content() {
        let raw = protocol::mcp::CallToolResult {
            content: vec![
                serde_json::json!({"type":"text","text":"keep text"}),
                serde_json::json!({"type":"image","mimeType":"image/png","data":"%%%private"}),
                serde_json::json!({"type":"image","mimeType":"image/jpeg","data":"/9j/2Q=="}),
            ],
            structured_content: None,
            is_error: None,
            meta: None,
        };
        let audit = serde_json::to_vec(&raw).unwrap();
        let converted: ResponseItem = ResponseInputItem::McpToolCallOutput {
            call_id: "mcp-call".into(), output: raw.clone(),
        }.into();
        for mut item in [
            converted,
            ResponseItem::CustomToolCallOutput {
                call_id: "exec-call".into(), name: None,
                output: FunctionCallOutputPayload::from_content_items(vec![
                    FunctionCallOutputContentItem::InputText { text: "keep text".into() },
                    image("data:image/png;base64,%%%private"),
                    image("https://example.test/image.png"),
                ]),
            },
        ] {
            let success = match &item {
                ResponseItem::FunctionCallOutput { output, .. }
                | ResponseItem::CustomToolCallOutput { output, .. } => output.success,
                _ => unreachable!(),
            };
            admit_tool_images(&mut item);
            let output = match &item {
                ResponseItem::FunctionCallOutput { output, .. }
                | ResponseItem::CustomToolCallOutput { output, .. } => output,
                _ => unreachable!(),
            };
            assert_eq!(output.success, success);
            let parts = output.content_items().unwrap();
            assert!(matches!(&parts[0], FunctionCallOutputContentItem::InputText { text } if text == "keep text"));
            assert!(matches!(&parts[1], FunctionCallOutputContentItem::InputText { text }
                if text.contains("content[1]") && !text.contains("private")));
            assert!(matches!(&parts[2], FunctionCallOutputContentItem::InputImage { .. }));
            let durable = serde_json::to_vec(&item).unwrap();
            let mut reloaded: ResponseItem = serde_json::from_slice(&durable).unwrap();
            admit_tool_images(&mut reloaded);
            assert_eq!(serde_json::to_vec(&reloaded).unwrap(), durable);
        }
        assert_eq!(serde_json::to_vec(&raw).unwrap(), audit);
    }
}

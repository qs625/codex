use std::path::Path;

use utils_image::ImageProcessingError;
use utils_image::PromptImageMode;
use utils_image::compress_inline_image_data_url;
use utils_image::inline_image_target_bytes;
use utils_image::load_for_prompt_bytes;
use protocol::items::ModelInputProvenance;
use protocol::items::ModelInputProvenanceSegment;
use protocol::models::ContentItem;
use protocol::models::DEFAULT_IMAGE_DETAIL;
use protocol::models::ResponseInputItem;
use protocol::models::image_close_tag_text;
use protocol::models::image_open_tag_text_with_attachment_id;
use protocol::models::local_image_open_tag_text_with_attachment_id;
use protocol::models::new_image_attachment_id;
use protocol::user_input::UserInput;

pub fn ensure_image_attachment_ids(items: &mut [UserInput]) {
    for item in items {
        match item {
            UserInput::Image { attachment_id, .. }
            | UserInput::LocalImage { attachment_id, .. } => {
                attachment_id.get_or_insert_with(new_image_attachment_id);
            }
            _ => {}
        }
    }
}

#[derive(Clone)]
pub struct ProjectedUserInput {
    pub response_input_item: ResponseInputItem,
    pub model_input_provenance: ModelInputProvenance,
}

pub fn project_user_input(items: Vec<UserInput>) -> ProjectedUserInput {
    let image_count = items
        .iter()
        .filter(|item| matches!(item, UserInput::Image { .. } | UserInput::LocalImage { .. }))
        .count();
    let image_target_bytes = inline_image_target_bytes(image_count);
    let mut image_index = 0;
    let mut content = Vec::new();
    let mut segments = Vec::new();
    for (source_input_index, item) in items.into_iter().enumerate() {
        let is_annotation = matches!(item, UserInput::ConversationAnnotation { .. });
        let item_content = match item {
            UserInput::Text { text, .. } => vec![ContentItem::InputText { text }],
            UserInput::Image {
                image_url,
                attachment_id,
            } => {
                image_index += 1;
                let attachment_id = attachment_id.unwrap_or_else(new_image_attachment_id);
                image_content_items(
                    compress_inline_image_data_url(&image_url, image_target_bytes),
                    &attachment_id,
                )
            }
            UserInput::LocalImage {
                path,
                attachment_id,
            } => {
                image_index += 1;
                let attachment_id = attachment_id.unwrap_or_else(new_image_attachment_id);
                match std::fs::read(&path) {
                    Ok(file_bytes) => {
                        let mut content = local_image_content_items_with_label_number(
                            &path,
                            file_bytes,
                            Some(image_index),
                            Some(attachment_id),
                            PromptImageMode::ResizeToFit,
                        );
                        for item in &mut content {
                            if let ContentItem::InputImage { image_url, .. } = item {
                                *image_url =
                                    compress_inline_image_data_url(image_url, image_target_bytes);
                            }
                        }
                        content
                    }
                    Err(err) => vec![local_image_error_placeholder(&path, err)],
                }
            }
            UserInput::ConversationAnnotation {
                id,
                destination_thread_id,
                source,
                comment,
                selections,
            } => vec![ContentItem::InputText {
                text: protocol::user_input::ConversationAnnotationInput {
                    id,
                    destination_thread_id,
                    source,
                    comment,
                    selections,
                }
                .prompt_text(),
            }],
            UserInput::Skill { .. } | UserInput::Mention { .. } => Vec::new(),
            _ => Vec::new(),
        };
        if is_annotation {
            segments.push(ModelInputProvenanceSegment {
                source_input_index,
                content: item_content.clone(),
            });
        }
        content.extend(item_content);
    }
    ProjectedUserInput {
        response_input_item: ResponseInputItem::Message {
            role: "user".to_string(),
            content,
            phase: None,
        },
        model_input_provenance: ModelInputProvenance { segments },
    }
}

pub fn response_input_item_from_user_input(items: Vec<UserInput>) -> ResponseInputItem {
    project_user_input(items).response_input_item
}

pub fn local_image_content_items_with_label_number(
    path: &Path,
    file_bytes: Vec<u8>,
    label_number: Option<usize>,
    attachment_id: Option<String>,
    mode: PromptImageMode,
) -> Vec<ContentItem> {
    match load_for_prompt_bytes(path, file_bytes, mode) {
        Ok(image) => {
            let mut items = Vec::with_capacity(3);
            if let Some(label_number) = label_number {
                items.push(ContentItem::InputText {
                    text: match attachment_id.as_deref() {
                        Some(attachment_id) => local_image_open_tag_text_with_attachment_id(
                            label_number,
                            attachment_id,
                        ),
                        None => protocol::models::local_image_open_tag_text(label_number),
                    },
                });
            }
            items.push(ContentItem::InputImage {
                image_url: image.into_data_url(),
                detail: Some(DEFAULT_IMAGE_DETAIL),
            });
            if label_number.is_some() {
                items.push(ContentItem::InputText {
                    text: image_close_tag_text(),
                });
            }
            items
        }
        Err(err) => match &err {
            ImageProcessingError::Encode { .. } => {
                vec![local_image_error_placeholder(path, &err)]
            }
            ImageProcessingError::Decode { .. } | ImageProcessingError::DecodeMemory { .. }
                if err.is_invalid_image() =>
            {
                vec![invalid_image_error_placeholder(path, &err)]
            }
            ImageProcessingError::Decode { .. } | ImageProcessingError::DecodeMemory { .. } => {
                vec![local_image_error_placeholder(path, &err)]
            }
            ImageProcessingError::UnsupportedImageFormat { mime } => {
                vec![unsupported_image_error_placeholder(path, mime)]
            }
        },
    }
}

fn image_content_items(image_url: String, attachment_id: &str) -> Vec<ContentItem> {
    vec![
        ContentItem::InputText {
            text: image_open_tag_text_with_attachment_id(attachment_id),
        },
        ContentItem::InputImage {
            image_url,
            detail: Some(DEFAULT_IMAGE_DETAIL),
        },
        ContentItem::InputText {
            text: image_close_tag_text(),
        },
    ]
}

fn local_image_error_placeholder(path: &Path, error: impl std::fmt::Display) -> ContentItem {
    ContentItem::InputText {
        text: format!(
            "Codex could not read the local image at `{}`: {}",
            path.display(),
            error
        ),
    }
}

fn invalid_image_error_placeholder(path: &Path, error: impl std::fmt::Display) -> ContentItem {
    ContentItem::InputText {
        text: format!(
            "Image located at `{}` is invalid: {}",
            path.display(),
            error
        ),
    }
}

fn unsupported_image_error_placeholder(path: &Path, mime: &str) -> ContentItem {
    ContentItem::InputText {
        text: format!(
            "Codex cannot attach image at `{}`: unsupported image `{}`.",
            path.display(),
            mime
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;
    use pretty_assertions::assert_eq;
    use protocol::models::ContentItem;
    use protocol::models::DEFAULT_IMAGE_DETAIL;
    use protocol::models::ResponseInputItem;
    use protocol::models::ResponseItem;
    use protocol::models::image_close_tag_text;
    use protocol::models::image_open_tag_text_with_attachment_id;
    use protocol::models::local_image_open_tag_text_with_attachment_id;
    use protocol::user_input::UserInput;
    use tempfile::tempdir;

    #[test]
    fn assigns_missing_attachment_ids_once() {
        let mut items = vec![
            UserInput::Image {
                image_url: "data:image/png;base64,abc".to_string(),
                attachment_id: None,
            },
            UserInput::LocalImage {
                path: Path::new("/tmp/example.png").to_path_buf(),
                attachment_id: Some("img-existing".to_string()),
            },
        ];

        ensure_image_attachment_ids(&mut items);
        let assigned = match &items[0] {
            UserInput::Image {
                attachment_id: Some(attachment_id),
                ..
            } => attachment_id.clone(),
            other => panic!("expected assigned image attachment id, got {other:?}"),
        };
        assert!(assigned.starts_with("img-"));
        assert_eq!(assigned.len(), 36);

        ensure_image_attachment_ids(&mut items);
        assert!(matches!(
            &items[0],
            UserInput::Image {
                attachment_id: Some(attachment_id),
                ..
            } if attachment_id == &assigned
        ));
        assert!(matches!(
            &items[1],
            UserInput::LocalImage {
                attachment_id: Some(attachment_id),
                ..
            } if attachment_id == "img-existing"
        ));
    }

    #[test]
    fn wraps_image_user_input_with_tags() -> Result<()> {
        let image_url = "data:image/png;base64,abc".to_string();

        let item = response_input_item_from_user_input(vec![UserInput::Image {
            image_url: image_url.clone(),
            attachment_id: Some("img-test".to_string()),
        }]);

        match item {
            ResponseInputItem::Message { content, .. } => {
                let expected = vec![
                    ContentItem::InputText {
                        text: image_open_tag_text_with_attachment_id("img-test"),
                    },
                    ContentItem::InputImage {
                        image_url,
                        detail: Some(DEFAULT_IMAGE_DETAIL),
                    },
                    ContentItem::InputText {
                        text: image_close_tag_text(),
                    },
                ];
                assert_eq!(content, expected);
            }
            other => panic!("expected message response but got {other:?}"),
        }

        Ok(())
    }

    fn detail_rich_png(width: u32, height: u32) -> Vec<u8> {
        use image::ImageBuffer;
        use image::Rgba;
        let mut buffer = ImageBuffer::from_pixel(width, height, Rgba([250u8, 250, 250, 255]));
        for (x, y, pixel) in buffer.enumerate_pixels_mut() {
            *pixel = if (x / 3 + y / 3) % 2 == 0 {
                Rgba([16, 16, 16, 255])
            } else {
                Rgba([(x % 251) as u8, (y % 241) as u8, ((x ^ y) % 233) as u8, 255])
            };
        }
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(buffer)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .expect("encode png");
        bytes.into_inner()
    }

    fn png_data_url(bytes: &[u8]) -> String {
        use base64::Engine;
        format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        )
    }

    #[test]
    fn large_inline_image_is_compressed_before_entering_the_request() -> Result<()> {
        let original = detail_rich_png(2048, 1286);
        let url = png_data_url(&original);
        let item = response_input_item_from_user_input(vec![UserInput::Image {
            image_url: url.clone(),
            attachment_id: Some("img-large".to_string()),
        }]);
        let ResponseInputItem::Message { content, .. } = item else {
            panic!("expected message");
        };
        let ContentItem::InputImage { image_url, .. } = &content[1] else {
            panic!("expected image");
        };
        assert!(image_url.starts_with("data:image/"));
        assert!(image_url.len() < url.len());
        use base64::Engine;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(image_url.split_once(',').expect("data url comma").1)
            .expect("decode");
        assert!(bytes.len() <= utils_image::INLINE_IMAGE_TARGET_BYTES);
        assert!(image_url.len() < 900 * 1024);
        Ok(())
    }

    #[test]
    fn serialized_request_shrinks_for_compressed_image() -> Result<()> {
        let original = detail_rich_png(2048, 1286);
        let url = png_data_url(&original);
        let compressed =
            compress_inline_image_data_url(&url, utils_image::INLINE_IMAGE_TARGET_BYTES);
        let uncompressed_item = ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputImage {
                image_url: url,
                detail: Some(DEFAULT_IMAGE_DETAIL),
            }],
            phase: None,
        };
        let compressed_item: ResponseItem =
            response_input_item_from_user_input(vec![UserInput::Image {
                image_url: compressed,
                attachment_id: Some("img-a".to_string()),
            }])
            .into();
        let uncompressed_bytes = serde_json::to_string(&uncompressed_item)
            .expect("serialize")
            .len();
        let compressed_bytes = serde_json::to_string(&compressed_item)
            .expect("serialize")
            .len();
        assert!(compressed_bytes * 2 < uncompressed_bytes);
        Ok(())
    }

    #[test]
    fn mixed_remote_and_local_images_share_label_sequence() -> Result<()> {
        let image_url = "data:image/png;base64,abc".to_string();
        let dir = tempdir()?;
        let local_path = dir.path().join("local.png");
        // A tiny valid PNG (1x1) so this test doesn't depend on cross-crate file paths, which
        // break under sandboxed test runners.
        const TINY_PNG_BYTES: &[u8] = &[
            137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1,
            8, 6, 0, 0, 0, 31, 21, 196, 137, 0, 0, 0, 11, 73, 68, 65, 84, 120, 156, 99, 96, 0, 2,
            0, 0, 5, 0, 1, 122, 94, 171, 63, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
        ];
        std::fs::write(&local_path, TINY_PNG_BYTES)?;

        let item = response_input_item_from_user_input(vec![
            UserInput::Image {
                image_url: image_url.clone(),
                attachment_id: Some("img-remote".to_string()),
            },
            UserInput::LocalImage {
                path: local_path,
                attachment_id: Some("img-local".to_string()),
            },
        ]);

        match item {
            ResponseInputItem::Message { content, .. } => {
                assert_eq!(
                    content.first(),
                    Some(&ContentItem::InputText {
                        text: image_open_tag_text_with_attachment_id("img-remote"),
                    })
                );
                assert_eq!(
                    content.get(1),
                    Some(&ContentItem::InputImage {
                        image_url,
                        detail: Some(DEFAULT_IMAGE_DETAIL),
                    })
                );
                assert_eq!(
                    content.get(2),
                    Some(&ContentItem::InputText {
                        text: image_close_tag_text(),
                    })
                );
                assert_eq!(
                    content.get(3),
                    Some(&ContentItem::InputText {
                        text: local_image_open_tag_text_with_attachment_id(
                            /*label_number*/ 2,
                            "img-local"
                        ),
                    })
                );
                assert!(matches!(
                    content.get(4),
                    Some(ContentItem::InputImage { .. })
                ));
                assert_eq!(
                    content.get(5),
                    Some(&ContentItem::InputText {
                        text: image_close_tag_text(),
                    })
                );
            }
            other => panic!("expected message response but got {other:?}"),
        }

        Ok(())
    }

    #[test]
    fn local_image_read_error_adds_placeholder() -> Result<()> {
        let dir = tempdir()?;
        let missing_path = dir.path().join("missing-image.png");

        let item = response_input_item_from_user_input(vec![UserInput::LocalImage {
            path: missing_path.clone(),
            attachment_id: None,
        }]);

        match item {
            ResponseInputItem::Message { content, .. } => {
                assert_eq!(content.len(), 1);
                match &content[0] {
                    ContentItem::InputText { text } => {
                        let display_path = missing_path.display().to_string();
                        assert!(
                            text.contains(&display_path),
                            "placeholder should mention missing path: {text}"
                        );
                        assert!(
                            text.contains("could not read"),
                            "placeholder should mention read issue: {text}"
                        );
                    }
                    other => panic!("expected placeholder text but found {other:?}"),
                }
            }
            other => panic!("expected message response but got {other:?}"),
        }

        Ok(())
    }

    #[test]
    fn local_image_non_image_adds_placeholder() -> Result<()> {
        let dir = tempdir()?;
        let json_path = dir.path().join("example.json");
        std::fs::write(&json_path, br#"{"hello":"world"}"#)?;

        let item = response_input_item_from_user_input(vec![UserInput::LocalImage {
            path: json_path.clone(),
            attachment_id: None,
        }]);

        match item {
            ResponseInputItem::Message { content, .. } => {
                assert_eq!(content.len(), 1);
                match &content[0] {
                    ContentItem::InputText { text } => {
                        assert!(
                            text.contains("unsupported image `application/json`"),
                            "placeholder should mention unsupported image MIME: {text}"
                        );
                        assert!(
                            text.contains(&json_path.display().to_string()),
                            "placeholder should mention path: {text}"
                        );
                    }
                    other => panic!("expected placeholder text but found {other:?}"),
                }
            }
            other => panic!("expected message response but got {other:?}"),
        }

        Ok(())
    }

    #[test]
    fn local_image_unsupported_image_format_adds_placeholder() -> Result<()> {
        let dir = tempdir()?;
        let svg_path = dir.path().join("example.svg");
        std::fs::write(
            &svg_path,
            br#"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"></svg>"#,
        )?;

        let item = response_input_item_from_user_input(vec![UserInput::LocalImage {
            path: svg_path.clone(),
            attachment_id: None,
        }]);

        match item {
            ResponseInputItem::Message { content, .. } => {
                assert_eq!(content.len(), 1);
                let expected = format!(
                    "Codex cannot attach image at `{}`: unsupported image `image/svg+xml`.",
                    svg_path.display()
                );
                match &content[0] {
                    ContentItem::InputText { text } => assert_eq!(text, &expected),
                    other => panic!("expected placeholder text but found {other:?}"),
                }
            }
            other => panic!("expected message response but got {other:?}"),
        }

        Ok(())
    }

    #[test]
    fn browser_annotation_uses_the_canonical_provider_text() {
        let input = protocol::user_input::ConversationAnnotationInput {
            id: "annotation-1".to_string(),
            destination_thread_id: "thread-1".to_string(),
            source: protocol::user_input::ConversationAnnotationSource::BrowserDom {
                annotation_session_id: "session-1".to_string(),
                browser_tab_id: "tab-1".to_string(),
                page_url: "https://example.com/dashboard".to_string(),
                page_title: "Dashboard".to_string(),
            },
            comment: "Make the range configurable.".to_string(),
            selections: vec![
                protocol::user_input::ConversationAnnotationSelection::BrowserDom {
                    id: "selection-1".to_string(),
                    summary: "Conversion chart".to_string(),
                    selector_hint: "section#conversion.chart".to_string(),
                    role: Some("region".to_string()),
                },
            ],
        };
        let expected = input.prompt_text();
        let item = response_input_item_from_user_input(vec![UserInput::ConversationAnnotation {
            id: input.id,
            destination_thread_id: input.destination_thread_id,
            source: input.source,
            comment: input.comment,
            selections: input.selections,
        }]);

        assert!(matches!(
            item,
            ResponseInputItem::Message { content, .. }
                if matches!(content.as_slice(), [ContentItem::InputText { text }] if text == &expected)
        ));
    }

    #[test]
    fn app_dom_annotation_is_typed_history_and_model_visible_text() {
        let annotation = UserInput::ConversationAnnotation {
            id: "annotation-1".to_string(),
            destination_thread_id: "thread-1".to_string(),
            source: protocol::user_input::ConversationAnnotationSource::AppDom {
                surface: "morpheus_app".to_string(),
            },
            selections: vec![
                protocol::user_input::ConversationAnnotationSelection::AppDom {
                    id: "selection-1".to_string(),
                    ordinal: 3,
                    summary: "Assistant response".to_string(),
                    comment: "Increase the spacing.".to_string(),
                    descriptor: protocol::user_input::AppDomAnnotationDescriptor {
                        surface: "morpheus_app".to_string(),
                        region: "conversation".to_string(),
                        tag: "article".to_string(),
                        role: Some("article".to_string()),
                        label: Some("Assistant response".to_string()),
                        text_excerpt: None,
                        ancestry_hints: vec!["main[role=main".to_string()],
                    },
                },
            ],
            comment: "Increase the spacing.".to_string(),
        };
        let item = response_input_item_from_user_input(vec![annotation.clone()]);

        assert!(matches!(
            item,
            ResponseInputItem::Message { content, .. }
                if matches!(content.as_slice(), [ContentItem::InputText { text }]
                    if text.contains("App DOM")
                        && text.contains("3. Assistant response")
                        && text.contains("comment=Increase the spacing."))
        ));

        let provenance = project_user_input(vec![
            UserInput::Text {
                text: "before".to_string(),
                text_elements: Vec::new(),
            },
            annotation,
        ])
        .model_input_provenance;
        assert_eq!(provenance.segments.len(), 1);
        assert!(
            matches!(
                provenance.segments[0].content.as_slice(),
                [ContentItem::InputText { text }]
                    if text.contains("App DOM") && text.contains("3. Assistant response")
            ),
            "provenance should preserve the exact annotation model-input text"
        );
    }
}

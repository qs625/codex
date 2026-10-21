use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
use codex_utils_image::PromptImageMode;
use codex_utils_image::load_for_prompt_bytes;
use http::HeaderMap;
use http::HeaderValue;
use http::Method;
use http::header::CONTENT_TYPE;
use model_service_api::ApiError;
use model_service_api::ImageGenerationRequest;
use model_service_api::ImageGenerationResult;
use model_service_api::Provider;
use model_service_api::SharedAuthProvider;
use serde::Deserialize;
use serde_json::json;
use std::path::Path;
use transport_client::HttpTransport;
use transport_client::RequestBody;

use crate::endpoint_session::EndpointSession;

const IMAGE_MODEL: &str = "gpt-image-2";
const IMAGE_TURN_ID_HEADER: &str = "x-codex-image-turn-id";
pub(crate) struct ImageGenerationClient<T: HttpTransport> {
    session: EndpointSession<T>,
}

#[derive(Deserialize)]
struct ImagesResponse {
    data: Vec<ImageData>,
    #[serde(default)]
    output_format: Option<String>,
}

#[derive(Deserialize)]
struct ImageData {
    b64_json: String,
}

impl<T: HttpTransport> ImageGenerationClient<T> {
    pub(crate) fn new(transport: T, provider: Provider, auth: SharedAuthProvider) -> Self {
        Self {
            session: EndpointSession::new(transport, provider, auth),
        }
    }

    pub(crate) async fn generate(
        &self,
        request: ImageGenerationRequest,
        turn_id: String,
    ) -> Result<ImageGenerationResult, ApiError> {
        let mut headers = HeaderMap::new();
        headers.extend(transport_client_identity::default_identity_headers());
        if let Ok(value) = HeaderValue::from_str(&turn_id) {
            headers.insert(IMAGE_TURN_ID_HEADER, value);
        }
        let response = match request {
            ImageGenerationRequest::Generate { prompt } => {
                self.session
                    .execute(
                        Method::POST,
                        "images/generations",
                        headers,
                        Some(json!({
                            "model": IMAGE_MODEL,
                            "prompt": prompt,
                            "background": "auto",
                            "quality": "auto",
                            "size": "auto",
                            "output_format": "png"
                        })),
                    )
                    .await?
            }
            ImageGenerationRequest::Edit { prompt, image_urls } => {
                let boundary = format!("morpheus-image-{}", uuid::Uuid::new_v4().simple());
                let body = edit_multipart_body(&prompt, &image_urls, &boundary)?;
                self.session
                    .execute_with(
                        Method::POST,
                        "images/edits",
                        headers,
                        None,
                        |request| {
                            let content_type =
                                format!("multipart/form-data; boundary={boundary}");
                            if let Ok(value) = HeaderValue::from_str(&content_type) {
                                request.headers.insert(CONTENT_TYPE, value);
                            }
                            request.body = Some(RequestBody::Raw(Bytes::from(body.clone())));
                        },
                    )
                    .await?
            }
        };
        let response: ImagesResponse = serde_json::from_slice(&response.body).map_err(|error| {
            ApiError::Stream(format!("failed to decode image generation response: {error}"))
        })?;
        let image = response.data.into_iter().next().ok_or_else(|| {
            ApiError::Stream("image generation response contained no images".to_string())
        })?;
        Ok(ImageGenerationResult {
            base64: image.b64_json,
            output_format: response.output_format.unwrap_or_else(|| "png".to_string()),
        })
    }
}

fn edit_multipart_body(
    prompt: &str,
    image_urls: &[String],
    boundary: &str,
) -> Result<Vec<u8>, ApiError> {
    if image_urls.is_empty() {
        return Err(ApiError::InvalidRequest {
            message: "image edit requires at least one input image".to_string(),
        });
    }
    let mut body = Vec::new();
    push_text_part(&mut body, boundary, "model", IMAGE_MODEL);
    push_text_part(&mut body, boundary, "prompt", prompt);
    push_text_part(&mut body, boundary, "background", "auto");
    push_text_part(&mut body, boundary, "quality", "auto");
    push_text_part(&mut body, boundary, "size", "auto");
    push_text_part(&mut body, boundary, "output_format", "png");
    let image_field = if image_urls.len() == 1 {
        "image"
    } else {
        "image[]"
    };
    for (index, image_url) in image_urls.iter().enumerate() {
        let (content_type, encoded) = image_url
            .strip_prefix("data:")
            .and_then(|value| value.split_once(";base64,"))
            .ok_or_else(|| {
                ApiError::InvalidRequest {
                    message: "image edit inputs must be base64 data URLs".to_string(),
                }
            })?;
        let bytes = STANDARD.decode(encoded).map_err(|error| ApiError::InvalidRequest {
            message: format!("invalid base64 image edit input: {error}"),
        })?;
        let image = load_for_prompt_bytes(Path::new("image"), bytes, PromptImageMode::Original)
            .map_err(|error| ApiError::InvalidRequest {
                message: format!("invalid image edit input: {error}"),
            })?;
        if image.mime != content_type {
            return Err(ApiError::InvalidRequest {
                message: format!(
                    "image edit media type `{content_type}` does not match decoded `{}` image",
                    image.mime
                ),
            });
        }
        let extension = match image.mime.as_str() {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            _ => {
                return Err(ApiError::InvalidRequest {
                    message: format!(
                        "unsupported image edit media type `{content_type}`"
                    ),
                });
            }
        };
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{image_field}\"; filename=\"image-{index}.{extension}\"\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
        body.extend_from_slice(&image.bytes);
        body.extend_from_slice(b"\r\n");
    }
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    Ok(body)
}

fn push_text_part(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n").as_bytes(),
    );
    body.extend_from_slice(value.as_bytes());
    body.extend_from_slice(b"\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image_data_url(content_type: &str, format: image::ImageFormat) -> (String, Vec<u8>) {
        let image = image::DynamicImage::new_rgba8(1, 1);
        let mut bytes = std::io::Cursor::new(Vec::new());
        image
            .write_to(&mut bytes, format)
            .expect("encode test image");
        let bytes = bytes.into_inner();
        (
            format!(
                "data:{content_type};base64,{}",
                STANDARD.encode(&bytes)
            ),
            bytes,
        )
    }

    fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    }

    fn assert_file_part_payload(body: &[u8], header: &str, expected: &[u8]) {
        let header_start = find_bytes(body, header.as_bytes()).expect("file part header");
        let payload_start = header_start + header.len();
        assert!(body[payload_start..].starts_with(expected));
        assert!(body[payload_start + expected.len()..].starts_with(b"\r\n"));
    }

    #[test]
    fn edit_multipart_uses_bare_image_field_for_one_image() {
        let (image_url, image_bytes) = image_data_url("image/png", image::ImageFormat::Png);
        let body = edit_multipart_body("edit this", &[image_url], "test-boundary")
        .expect("png data URL should be accepted");

        assert!(find_bytes(&body, b"--test-boundary\r\n").is_some());
        assert!(find_bytes(&body, b"name=\"image\"; filename=\"image-0.png\"").is_some());
        assert!(find_bytes(&body, b"name=\"image[]\"").is_none());
        assert_file_part_payload(&body, "Content-Type: image/png\r\n\r\n", &image_bytes);
        assert!(body.ends_with(b"--test-boundary--\r\n"));
    }

    #[test]
    fn edit_multipart_uses_ordered_array_fields_for_multiple_images() {
        let (jpeg_url, jpeg_bytes) = image_data_url("image/jpeg", image::ImageFormat::Jpeg);
        let (webp_url, webp_bytes) = image_data_url("image/webp", image::ImageFormat::WebP);
        let body = edit_multipart_body("edit these", &[jpeg_url, webp_url], "test-boundary")
            .expect("supported image data URLs should be accepted");

        let first = find_bytes(&body, b"name=\"image[]\"; filename=\"image-0.jpg\"")
            .expect("first image field");
        let second = find_bytes(&body, b"name=\"image[]\"; filename=\"image-1.webp\"")
            .expect("second image field");
        assert!(first < second);
        assert_eq!(
            body.windows(b"name=\"image[]\"".len())
                .filter(|window| *window == b"name=\"image[]\"")
                .count(),
            2
        );
        assert_file_part_payload(&body, "Content-Type: image/jpeg\r\n\r\n", &jpeg_bytes);
        assert_file_part_payload(&body, "Content-Type: image/webp\r\n\r\n", &webp_bytes);
    }

    #[test]
    fn edit_multipart_rejects_invalid_unsupported_and_mismatched_images() {
        for image_url in [
            "data:text/plain;base64,aGVsbG8=".to_string(),
            "data:image/gif;base64,aGVsbG8=".to_string(),
            "data:image/png\r\nX-Injected: yes;base64,aGVsbG8=".to_string(),
            image_data_url("image/jpeg", image::ImageFormat::Png).0,
        ] {
            let error = edit_multipart_body(
                "edit this",
                &[image_url],
                "test-boundary",
            )
            .expect_err("unsafe media type should be rejected");
            assert!(matches!(error, ApiError::InvalidRequest { .. }));
        }
    }

    #[test]
    fn edit_multipart_rejects_empty_image_list() {
        let error = edit_multipart_body("edit this", &[], "test-boundary")
            .expect_err("an image edit must contain at least one image");
        assert!(matches!(error, ApiError::InvalidRequest { .. }));
    }
}

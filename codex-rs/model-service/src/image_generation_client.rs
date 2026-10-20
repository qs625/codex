use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use bytes::Bytes;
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
    let mut body = Vec::new();
    push_text_part(&mut body, boundary, "model", IMAGE_MODEL);
    push_text_part(&mut body, boundary, "prompt", prompt);
    push_text_part(&mut body, boundary, "background", "auto");
    push_text_part(&mut body, boundary, "quality", "auto");
    push_text_part(&mut body, boundary, "size", "auto");
    push_text_part(&mut body, boundary, "output_format", "png");
    for (index, image_url) in image_urls.iter().enumerate() {
        let (content_type, encoded) = image_url
            .strip_prefix("data:")
            .and_then(|value| value.split_once(";base64,"))
            .ok_or_else(|| {
                ApiError::InvalidRequest {
                    message: "image edit inputs must be base64 data URLs".to_string(),
                }
            })?;
        let extension = match content_type {
            "image/png" => "png",
            "image/jpeg" => "jpg",
            "image/webp" => "webp",
            "image/gif" => "gif",
            _ => {
                return Err(ApiError::InvalidRequest {
                    message: format!(
                        "unsupported image edit media type `{content_type}`"
                    ),
                });
            }
        };
        let bytes = STANDARD.decode(encoded).map_err(|error| ApiError::InvalidRequest {
            message: format!("invalid base64 image edit input: {error}"),
        })?;
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"image[]\"; filename=\"image-{index}.{extension}\"\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
        body.extend_from_slice(&bytes);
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

    #[test]
    fn edit_multipart_accepts_known_image_media_types() {
        let body = edit_multipart_body(
            "edit this",
            &["data:image/png;base64,aGVsbG8=".to_string()],
            "test-boundary",
        )
        .expect("png data URL should be accepted");
        let body = String::from_utf8(body).expect("test body is utf8");

        assert!(body.contains("--test-boundary\r\n"));
        assert!(body.contains("Content-Type: image/png\r\n"));
        assert!(body.contains("filename=\"image-0.png\""));
        assert!(body.ends_with("--test-boundary--\r\n"));
    }

    #[test]
    fn edit_multipart_rejects_non_image_and_header_injection_media_types() {
        for image_url in [
            "data:text/plain;base64,aGVsbG8=",
            "data:image/png\r\nX-Injected: yes;base64,aGVsbG8=",
        ] {
            let error = edit_multipart_body(
                "edit this",
                &[image_url.to_string()],
                "test-boundary",
            )
            .expect_err("unsafe media type should be rejected");
            assert!(matches!(error, ApiError::InvalidRequest { .. }));
        }
    }
}

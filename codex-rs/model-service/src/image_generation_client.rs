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
use model_service_api::CHATGPT_CODEX_BASE_URL;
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
                if self.session.provider().base_url.trim_end_matches('/')
                    == CHATGPT_CODEX_BASE_URL
                {
                    self.session
                        .execute(
                            Method::POST,
                            "images/edits",
                            headers,
                            Some(edit_json_body(&prompt, &image_urls)?),
                        )
                        .await?
                } else {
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

struct ValidatedEditImage<'a> {
    data_url: &'a str,
    content_type: String,
    extension: &'static str,
    bytes: Vec<u8>,
}

fn validate_edit_images(image_urls: &[String]) -> Result<Vec<ValidatedEditImage<'_>>, ApiError> {
    if image_urls.is_empty() {
        return Err(ApiError::InvalidRequest {
            message: "image edit requires at least one input image".to_string(),
        });
    }
    image_urls
        .iter()
        .map(|image_url| {
            let (content_type, encoded) = image_url
                .strip_prefix("data:")
                .and_then(|value| value.split_once(";base64,"))
                .ok_or_else(|| ApiError::InvalidRequest {
                    message: "image edit inputs must be base64 data URLs".to_string(),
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
                        message: format!("unsupported image edit media type `{content_type}`"),
                    });
                }
            };
            Ok(ValidatedEditImage {
                data_url: image_url.as_str(),
                content_type: image.mime,
                extension,
                bytes: image.bytes,
            })
        })
        .collect()
}

fn edit_json_body(prompt: &str, image_urls: &[String]) -> Result<serde_json::Value, ApiError> {
    let images = validate_edit_images(image_urls)?
        .into_iter()
        .map(|image| json!({ "image_url": image.data_url }))
        .collect::<Vec<_>>();
    Ok(json!({
        "images": images,
        "prompt": prompt,
        "background": "auto",
        "model": IMAGE_MODEL,
        "quality": "auto",
        "size": "auto"
    }))
}

fn edit_multipart_body(
    prompt: &str,
    image_urls: &[String],
    boundary: &str,
) -> Result<Vec<u8>, ApiError> {
    let images = validate_edit_images(image_urls)?;
    let mut body = Vec::new();
    push_text_part(&mut body, boundary, "model", IMAGE_MODEL);
    push_text_part(&mut body, boundary, "prompt", prompt);
    push_text_part(&mut body, boundary, "background", "auto");
    push_text_part(&mut body, boundary, "quality", "auto");
    push_text_part(&mut body, boundary, "size", "auto");
    push_text_part(&mut body, boundary, "output_format", "png");
    let image_field = if images.len() == 1 {
        "image"
    } else {
        "image[]"
    };
    for (index, image) in images.iter().enumerate() {
        body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
        body.extend_from_slice(
            format!(
                "Content-Disposition: form-data; name=\"{image_field}\"; filename=\"image-{index}.{}\"\r\n",
                image.extension
            )
            .as_bytes(),
        );
        body.extend_from_slice(format!("Content-Type: {}\r\n\r\n", image.content_type).as_bytes());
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
    use async_trait::async_trait;
    use http::StatusCode;
    use model_service_api::RetryConfig;
    use model_service_api::unauthenticated_auth_provider;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::time::Duration;
    use transport_client::Request;
    use transport_client::Response;
    use transport_client::StreamResponse;
    use transport_client::TransportError;

    #[derive(Clone)]
    struct ImageFixtureTransport {
        requests: Arc<Mutex<Vec<Request>>>,
        reject_multipart: bool,
    }

    impl ImageFixtureTransport {
        fn accepting() -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                reject_multipart: false,
            }
        }

        fn chatgpt_backend() -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                reject_multipart: true,
            }
        }

        fn take_requests(&self) -> Vec<Request> {
            std::mem::take(&mut *self.requests.lock().expect("lock requests"))
        }
    }

    #[async_trait]
    impl HttpTransport for ImageFixtureTransport {
        async fn execute(&self, request: Request) -> Result<Response, TransportError> {
            let is_multipart = matches!(request.body.as_ref(), Some(RequestBody::Raw(_)));
            self.requests
                .lock()
                .expect("lock requests")
                .push(request.clone());
            if self.reject_multipart && is_multipart {
                return Err(TransportError::Http {
                    status: StatusCode::UNSUPPORTED_MEDIA_TYPE,
                    url: Some(request.url),
                    headers: Some(HeaderMap::new()),
                    body: Some(r#"{"detail":"Unsupported content type"}"#.to_string()),
                });
            }
            Ok(Response {
                status: StatusCode::OK,
                headers: HeaderMap::new(),
                body: Bytes::from_static(br#"{"data":[{"b64_json":"result"}]}"#),
                final_url: Some(request.url),
            })
        }

        async fn stream(&self, _request: Request) -> Result<StreamResponse, TransportError> {
            unreachable!("image generation uses non-streaming requests")
        }
    }

    fn provider(base_url: &str) -> Provider {
        Provider {
            name: "test".to_string(),
            base_url: base_url.to_string(),
            query_params: None,
            headers: HeaderMap::new(),
            retry: RetryConfig {
                max_attempts: Some(1),
                base_delay: Duration::from_millis(1),
                max_delay: None,
                retry_429: false,
                retry_5xx: false,
                retry_transport: false,
            },
            stream_idle_timeout: Duration::from_secs(30),
        }
    }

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

    #[tokio::test]
    async fn chatgpt_backend_edit_uses_ordered_data_url_json() {
        let transport = ImageFixtureTransport::chatgpt_backend();
        let requests = transport.clone();
        let client = ImageGenerationClient::new(
            transport,
            provider(&format!("{CHATGPT_CODEX_BASE_URL}/")),
            unauthenticated_auth_provider(),
        );
        let first = image_data_url("image/png", image::ImageFormat::Png).0;
        let second = image_data_url("image/webp", image::ImageFormat::WebP).0;

        let result = client
            .generate(
                ImageGenerationRequest::Edit {
                    prompt: "edit these".to_string(),
                    image_urls: vec![first.clone(), second.clone()],
                },
                "turn-json".to_string(),
            )
            .await
            .expect("ChatGPT backend accepts JSON image edits");

        assert_eq!(result.base64, "result");
        let requests = requests.take_requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(
            request.url,
            "https://chatgpt.com/backend-api/codex/images/edits"
        );
        assert_eq!(
            request.headers.get(IMAGE_TURN_ID_HEADER),
            Some(&HeaderValue::from_static("turn-json"))
        );
        let Some(RequestBody::Json(body)) = request.body.as_ref() else {
            panic!("ChatGPT backend image edits must use JSON");
        };
        assert_eq!(
            body,
            &json!({
                "images": [
                    {"image_url": first},
                    {"image_url": second}
                ],
                "prompt": "edit these",
                "background": "auto",
                "model": IMAGE_MODEL,
                "quality": "auto",
                "size": "auto"
            })
        );
        assert!(body.get("output_format").is_none());
    }

    #[tokio::test]
    async fn custom_provider_edit_keeps_multipart_contract() {
        let transport = ImageFixtureTransport::accepting();
        let requests = transport.clone();
        let client = ImageGenerationClient::new(
            transport,
            provider("https://example.test/v1"),
            unauthenticated_auth_provider(),
        );
        let image_url = image_data_url("image/png", image::ImageFormat::Png).0;

        client
            .generate(
                ImageGenerationRequest::Edit {
                    prompt: "edit this".to_string(),
                    image_urls: vec![image_url],
                },
                "turn-multipart".to_string(),
            )
            .await
            .expect("custom provider accepts multipart image edits");

        let requests = requests.take_requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request.url, "https://example.test/v1/images/edits");
        let content_type = request
            .headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .expect("multipart content type");
        assert!(content_type.starts_with("multipart/form-data; boundary=morpheus-image-"));
        assert!(matches!(
            request.body.as_ref(),
            Some(RequestBody::Raw(_))
        ));
    }

    #[tokio::test]
    async fn prompt_only_generation_keeps_json_contract() {
        let transport = ImageFixtureTransport::accepting();
        let requests = transport.clone();
        let client = ImageGenerationClient::new(
            transport,
            provider(CHATGPT_CODEX_BASE_URL),
            unauthenticated_auth_provider(),
        );

        client
            .generate(
                ImageGenerationRequest::Generate {
                    prompt: "draw this".to_string(),
                },
                "turn-generate".to_string(),
            )
            .await
            .expect("prompt-only generation succeeds");

        let requests = requests.take_requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(
            request.url,
            "https://chatgpt.com/backend-api/codex/images/generations"
        );
        let Some(RequestBody::Json(body)) = request.body.as_ref() else {
            panic!("prompt-only generation must use JSON");
        };
        assert_eq!(
            body,
            &json!({
                "model": IMAGE_MODEL,
                "prompt": "draw this",
                "background": "auto",
                "quality": "auto",
                "size": "auto",
                "output_format": "png"
            })
        );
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

    #[test]
    fn edit_bodies_preserve_first_validation_error() {
        let valid = image_data_url("image/png", image::ImageFormat::Png).0;
        let mismatched = image_data_url("image/jpeg", image::ImageFormat::Png).0;
        let malformed = "not-a-data-url".to_string();
        let prefix_error = "image edit inputs must be base64 data URLs";
        let mime_error =
            "image edit media type `image/jpeg` does not match decoded `image/png` image";
        for (images, expected_message) in [
            (vec![], "image edit requires at least one input image"),
            (vec![malformed.clone(), mismatched.clone()], prefix_error),
            (
                vec![valid.clone(), mismatched.clone(), malformed.clone()],
                mime_error,
            ),
            (
                vec![valid.clone(), malformed.clone(), mismatched.clone()],
                prefix_error,
            ),
            (vec![mismatched, valid], mime_error),
        ] {
            for result in [
                edit_json_body("edit", &images).map(|_| ()),
                edit_multipart_body("edit", &images, "test-boundary").map(|_| ()),
            ] {
                match result {
                    Err(ApiError::InvalidRequest { message }) => {
                        assert_eq!(message, expected_message);
                    }
                    _ => panic!("expected invalid request: {expected_message}"),
                }
            }
        }
    }
}

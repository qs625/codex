use crate::default_client::TransportHttpClient;
use crate::default_client::TransportRequestBuilder;
use async_trait::async_trait;
use bytes::Bytes;
use futures::StreamExt;
use futures::stream::BoxStream;
use http::HeaderMap;
use http::Method;
use http::StatusCode;
use tracing::Level;
use tracing::enabled;
use tracing::trace;
use transport_client_types::Request;
use transport_client_types::RequestBody;
use transport_client_types::Response;
use transport_client_types::TransportError;

pub type ByteStream = BoxStream<'static, Result<Bytes, TransportError>>;

pub struct StreamResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub bytes: ByteStream,
}

#[async_trait]
pub trait HttpTransport: Send + Sync {
    async fn execute(&self, req: Request) -> Result<Response, TransportError>;
    async fn stream(&self, req: Request) -> Result<StreamResponse, TransportError>;
}

#[derive(Clone, Debug)]
pub struct ReqwestTransport {
    client: TransportHttpClient,
}

impl ReqwestTransport {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client: TransportHttpClient::new(client),
        }
    }

    fn build(
        &self,
        req: Request,
        observe_json: impl FnOnce(&[u8]),
    ) -> Result<TransportRequestBuilder, TransportError> {
        let prepared = req
            .prepare_body_for_send_observing_json(observe_json)
            .map_err(TransportError::Build)?;

        let Request {
            method,
            url,
            headers: _,
            body: _,
            compression: _,
            timeout,
            body_size_probe: _,
        } = req;

        let mut builder = self.client.request(
            Method::from_bytes(method.as_str().as_bytes()).unwrap_or(Method::GET),
            &url,
        );

        if let Some(timeout) = timeout {
            builder = builder.timeout(timeout);
        }

        builder = builder.headers(prepared.headers);
        if let Some(body) = prepared.body {
            builder = builder.body(body);
        }
        Ok(builder)
    }

    fn map_error(err: reqwest::Error) -> TransportError {
        if err.is_timeout() {
            TransportError::Timeout
        } else {
            TransportError::Network(err.to_string())
        }
    }

    async fn dispatch(&self, req: Request) -> Result<(reqwest::Response, String), TransportError> {
        let trace_enabled = enabled!(Level::TRACE);
        trace_non_json_request(&req, trace_enabled);
        let trace_context = trace_enabled.then(|| (req.method.clone(), req.url.clone()));
        let url = req.url.clone();
        let builder = self.build(req, |json| {
            if let Some((method, url)) = trace_context {
                let body = std::str::from_utf8(json).expect("serialized JSON is valid UTF-8");
                trace!("{} to {}: {}", method, url, body);
            }
        })?;
        let response = builder.send().await.map_err(Self::map_error)?;
        Ok((response, url))
    }
}

fn trace_non_json_request(req: &Request, trace_enabled: bool) {
    if !trace_enabled {
        return;
    }
    match req.body.as_ref() {
        Some(RequestBody::Json(_)) => {}
        Some(RequestBody::Raw(body)) => {
            trace!(
                "{} to {}: <raw body: {} bytes>",
                req.method,
                req.url,
                body.len()
            );
        }
        None => {
            trace!("{} to {}: ", req.method, req.url);
        }
    }
}

#[async_trait]
impl HttpTransport for ReqwestTransport {
    async fn execute(&self, req: Request) -> Result<Response, TransportError> {
        let (resp, url) = self.dispatch(req).await?;
        let status = resp.status();
        let headers = resp.headers().clone();
        let final_url = resp.url().to_string();
        let bytes = resp.bytes().await.map_err(Self::map_error)?;
        if !status.is_success() {
            let body = String::from_utf8(bytes.to_vec()).ok();
            return Err(TransportError::Http {
                status,
                url: Some(url),
                headers: Some(headers),
                body,
            });
        }
        Ok(Response {
            status,
            headers,
            body: bytes,
            final_url: Some(final_url),
        })
    }

    async fn stream(&self, req: Request) -> Result<StreamResponse, TransportError> {
        let (resp, url) = self.dispatch(req).await?;
        let status = resp.status();
        let headers = resp.headers().clone();
        if !status.is_success() {
            let body = resp.text().await.ok();
            return Err(TransportError::Http {
                status,
                url: Some(url),
                headers: Some(headers),
                body,
            });
        }
        let stream = resp
            .bytes_stream()
            .map(|result| result.map_err(Self::map_error));
        Ok(StreamResponse {
            status,
            headers,
            bytes: Box::pin(stream),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;
    use serde_json::json;
    use std::time::Duration;
    use wiremock::Mock;
    use wiremock::MockServer;
    use wiremock::ResponseTemplate;
    use wiremock::matchers::method;
    use wiremock::matchers::path;

    async fn collect_stream_body(response: StreamResponse) -> Result<Vec<u8>, TransportError> {
        let chunks = response.bytes.collect::<Vec<_>>().await;
        let mut body = Vec::new();
        for chunk in chunks {
            body.extend_from_slice(&chunk?);
        }
        Ok(body)
    }

    async fn expect_stream_error(
        transport: &ReqwestTransport,
        request: Request,
        message: &str,
    ) -> TransportError {
        match transport.stream(request).await {
            Ok(_) => panic!("{message}"),
            Err(error) => error,
        }
    }

    fn body_requests(url: &str) -> Vec<(Request, Vec<u8>)> {
        let mut json_request = Request::new(Method::POST, url.to_string());
        json_request.body = Some(RequestBody::Json(json!({"kind": "json"})));

        vec![
            (json_request, br#"{"kind":"json"}"#.to_vec()),
            (
                Request::new(Method::POST, url.to_string()).with_raw_body("raw-body"),
                b"raw-body".to_vec(),
            ),
            (Request::new(Method::POST, url.to_string()), Vec::new()),
        ]
    }

    #[tokio::test]
    async fn execute_and_stream_share_request_dispatch_and_response_metadata() {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/dispatch"))
            .respond_with(
                ResponseTemplate::new(201)
                    .insert_header("x-dispatch", "shared")
                    .set_body_bytes("response-body"),
            )
            .mount(&server)
            .await;
        let url = format!("{}/dispatch", server.uri());
        let transport = ReqwestTransport::new(reqwest::Client::new());

        for (request, _) in body_requests(&url) {
            let response = transport
                .execute(request)
                .await
                .expect("execute request should succeed");
            assert_eq!(response.status, StatusCode::CREATED);
            assert_eq!(
                response.headers.get("x-dispatch"),
                Some(&HeaderValue::from_static("shared"))
            );
            assert_eq!(response.body, Bytes::from_static(b"response-body"));
            assert_eq!(response.final_url.as_deref(), Some(url.as_str()));
        }

        for (request, _) in body_requests(&url) {
            let response = transport
                .stream(request)
                .await
                .expect("stream request should succeed");
            assert_eq!(response.status, StatusCode::CREATED);
            assert_eq!(
                response.headers.get("x-dispatch"),
                Some(&HeaderValue::from_static("shared"))
            );
            assert_eq!(
                collect_stream_body(response)
                    .await
                    .expect("stream body should remain readable"),
                b"response-body"
            );
        }

        let requests = server
            .received_requests()
            .await
            .expect("received requests should be available");
        let expected_bodies = body_requests(&url)
            .into_iter()
            .map(|(_, body)| body)
            .chain(body_requests(&url).into_iter().map(|(_, body)| body))
            .collect::<Vec<_>>();
        assert_eq!(
            requests
                .into_iter()
                .map(|request| request.body)
                .collect::<Vec<_>>(),
            expected_bodies
        );
    }

    #[tokio::test]
    async fn execute_and_stream_preserve_redirect_and_http_error_differences() {
        let server = MockServer::start().await;
        let final_url = format!("{}/final", server.uri());
        Mock::given(method("GET"))
            .and(path("/redirect"))
            .respond_with(ResponseTemplate::new(302).insert_header("location", final_url.as_str()))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/final"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes("redirected"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/valid-error"))
            .respond_with(ResponseTemplate::new(502).set_body_bytes("valid error"))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/invalid-error"))
            .respond_with(ResponseTemplate::new(502).set_body_bytes([b'i', 0xff]))
            .mount(&server)
            .await;

        let transport = ReqwestTransport::new(reqwest::Client::new());
        let redirect_url = format!("{}/redirect", server.uri());
        let response = transport
            .execute(Request::new(Method::GET, redirect_url))
            .await
            .expect("redirected execute request should succeed");
        assert_eq!(response.final_url.as_deref(), Some(final_url.as_str()));

        for use_stream in [false, true] {
            let valid_url = format!("{}/valid-error", server.uri());
            let error = if use_stream {
                expect_stream_error(
                    &transport,
                    Request::new(Method::GET, valid_url.clone()),
                    "stream request should preserve HTTP error",
                )
                .await
            } else {
                transport
                    .execute(Request::new(Method::GET, valid_url.clone()))
                    .await
                    .expect_err("execute request should preserve HTTP error")
            };
            let TransportError::Http {
                status, url, body, ..
            } = error
            else {
                panic!("expected HTTP error");
            };
            assert_eq!(status, StatusCode::BAD_GATEWAY);
            assert_eq!(url.as_deref(), Some(valid_url.as_str()));
            assert_eq!(body.as_deref(), Some("valid error"));
        }

        let invalid_url = format!("{}/invalid-error", server.uri());
        let execute_error = transport
            .execute(Request::new(Method::GET, invalid_url.clone()))
            .await
            .expect_err("execute request should reject invalid UTF-8 error body");
        let stream_error = expect_stream_error(
            &transport,
            Request::new(Method::GET, invalid_url),
            "stream request should decode invalid UTF-8 error body",
        )
        .await;
        assert!(matches!(
            execute_error,
            TransportError::Http { body: None, .. }
        ));
        assert!(matches!(
            stream_error,
            TransportError::Http {
                body: Some(ref body),
                ..
            } if body == "i�"
        ));
    }

    #[tokio::test]
    async fn stream_returns_before_chunked_body_finishes_and_preserves_order() {
        use std::io::Read;
        use std::io::Write;
        use std::sync::mpsc;

        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind test server");
        let address = listener.local_addr().expect("test server address");
        let (first_chunk_tx, first_chunk_rx) = mpsc::channel();
        let (finish_tx, finish_rx) = mpsc::channel();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().expect("accept request");
            let mut request = [0_u8; 1024];
            let _ = socket.read(&mut request).expect("read request");
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nfirst\r\n")
                .expect("write first chunk");
            socket.flush().expect("flush first chunk");
            first_chunk_tx.send(()).expect("signal first chunk");
            finish_rx.recv().expect("wait to finish response");
            socket
                .write_all(b"7\r\n-second\r\n0\r\n\r\n")
                .expect("write final chunk");
        });

        let transport = ReqwestTransport::new(reqwest::Client::new());
        let response = match tokio::time::timeout(
            Duration::from_secs(2),
            transport.stream(Request::new(Method::GET, format!("http://{address}"))),
        )
        .await
        {
            Ok(response) => response.expect("stream request should succeed"),
            Err(_) => {
                finish_tx.send(()).expect("finish timed out response");
                server.join().expect("test server should exit");
                panic!("stream buffered the unfinished response body");
            }
        };
        first_chunk_rx.recv().expect("first chunk should be sent");
        finish_tx.send(()).expect("finish response");
        assert_eq!(
            collect_stream_body(response)
                .await
                .expect("stream body should remain readable"),
            b"first-second"
        );
        server.join().expect("test server should exit");
    }
}

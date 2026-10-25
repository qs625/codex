use crate::default_client::CodexHttpClient;
use crate::default_client::CodexRequestBuilder;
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
    client: CodexHttpClient,
}

impl ReqwestTransport {
    pub fn new(client: reqwest::Client) -> Self {
        Self {
            client: CodexHttpClient::new(client),
        }
    }

    fn build(
        &self,
        req: Request,
        observe_json: impl FnOnce(&[u8]),
    ) -> Result<CodexRequestBuilder, TransportError> {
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
        let resp = builder.send().await.map_err(Self::map_error)?;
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
        let resp = builder.send().await.map_err(Self::map_error)?;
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

use crate::ChatCompletionsClient;
use crate::CompactClient;
use crate::MemoriesClient;
use crate::RealtimeCallClient;
use crate::RealtimeWebsocketClient;
use crate::ResponsesClient;
use crate::ResponsesWebsocketClient;
use crate::image_generation_client::ImageGenerationClient;
use model_service_api::ApiError;
use model_service_api::ApiRuntimeFactory;
use model_service_api::ApiRuntimeFuture;
use model_service_api::ArcMonitorClientRuntime;
use model_service_api::ArcMonitorRuntimeRequest;
use model_service_api::ArcMonitorRuntimeResponse;
use model_service_api::ChatCompletionsClientRuntime;
use model_service_api::ChatCompletionsRuntimeRequest;
use model_service_api::CompactClientRuntime;
use model_service_api::CompactInputRuntimeRequest;
use model_service_api::CompactionOutput;
use model_service_api::ImageGenerationClientRuntime;
use model_service_api::ImageGenerationRequest;
use model_service_api::ImageGenerationResult;
use model_service_api::MemoriesClientRuntime;
use model_service_api::MemorySummarizeOutput;
use model_service_api::MemorySummarizeRuntimeRequest;
use model_service_api::Provider;
use model_service_api::RealtimeCallClientRuntime;
use model_service_api::RealtimeCallResponse;
use model_service_api::RealtimeCallRuntimeRequest;
use model_service_api::RealtimeWebsocketClientRuntime;
use model_service_api::ResponseStream;
use model_service_api::ResponsesClientRuntime;
use model_service_api::ResponsesStreamRuntimeRequest;
use model_service_api::ResponsesWebsocketConnectorRuntime;
use model_service_api::SharedAuthProvider;
use transport_client::ReqwestTransport;
use transport_client::TransportError;
use transport_client::build_reqwest_client;

/// Default API runtime factory backed by the concrete model-service transport clients.
///
/// Holds one process-level `reqwest::Client` so every transport built from this
/// factory shares a single connection pool (TCP/TLS reuse) instead of creating a
/// fresh pool per request. `reqwest::Client` is internally `Arc`-backed, so the
/// cheap `.clone()` below shares the same pool.
pub struct DefaultApiRuntimeFactory {
    client: reqwest::Client,
}

impl Default for DefaultApiRuntimeFactory {
    fn default() -> Self {
        #[cfg(test)]
        CLIENT_BUILDS.with(|count| count.set(count.get() + 1));
        Self {
            client: build_reqwest_client(),
        }
    }
}

#[cfg(test)]
thread_local! {
    static CLIENT_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Layer the current process-level identity defaults (`originator`, residency,
/// `user-agent`) underneath the request's own headers. The shared client baked
/// these into its reqwest default headers once at construction; because the
/// factory is built at startup while residency/originator/UA-suffix are set
/// later (per-connection initialize, post-login auth), a reused client would
/// otherwise send stale identity headers. Re-applying them per request keeps
/// HTTP model requests consistent with the per-request WS/image paths, while
/// request-specific headers (e.g. the ChatGPT compatibility `user-agent`) still
/// win because we only fill gaps.
fn with_fresh_identity_headers(mut headers: http::HeaderMap) -> http::HeaderMap {
    for (name, value) in transport_client_identity::default_headers() {
        if let Some(name) = name {
            headers.entry(name).or_insert(value);
        }
    }
    headers
}

impl ApiRuntimeFactory for DefaultApiRuntimeFactory {
    fn responses_websocket_connector(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ResponsesWebsocketConnectorRuntime> {
        Box::new(ResponsesWebsocketClient::new(provider, auth))
    }

    fn compact_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn CompactClientRuntime> {
        Box::new(DefaultCompactClientRuntime {
            provider,
            auth,
            client: self.client.clone(),
        })
    }

    fn memories_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn MemoriesClientRuntime> {
        Box::new(DefaultMemoriesClientRuntime {
            provider,
            auth,
            client: self.client.clone(),
        })
    }

    fn chat_completions_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ChatCompletionsClientRuntime> {
        Box::new(DefaultChatCompletionsClientRuntime {
            provider,
            auth,
            client: self.client.clone(),
        })
    }

    fn realtime_call_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn RealtimeCallClientRuntime> {
        Box::new(DefaultRealtimeCallClientRuntime {
            provider,
            auth,
            client: self.client.clone(),
        })
    }

    fn realtime_websocket_client(
        &self,
        provider: Provider,
    ) -> Box<dyn RealtimeWebsocketClientRuntime> {
        Box::new(RealtimeWebsocketClient::new(provider))
    }

    fn responses_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ResponsesClientRuntime> {
        Box::new(DefaultResponsesClientRuntime {
            provider,
            auth,
            client: self.client.clone(),
        })
    }

    fn image_generation_client(
        &self,
        provider: Provider,
        auth: SharedAuthProvider,
    ) -> Box<dyn ImageGenerationClientRuntime> {
        Box::new(DefaultImageGenerationClientRuntime {
            provider,
            auth,
            client: self.client.clone(),
        })
    }

    fn arc_monitor_client(&self) -> Box<dyn ArcMonitorClientRuntime> {
        Box::new(DefaultArcMonitorClientRuntime {
            client: self.client.clone(),
        })
    }
}

struct DefaultCompactClientRuntime {
    provider: Provider,
    auth: SharedAuthProvider,
    client: reqwest::Client,
}

impl CompactClientRuntime for DefaultCompactClientRuntime {
    fn compact_input<'a>(
        &'a self,
        request: CompactInputRuntimeRequest<'a>,
    ) -> ApiRuntimeFuture<'a, Result<CompactionOutput, ApiError>> {
        Box::pin(async move {
            let transport = ReqwestTransport::new(self.client.clone());
            CompactClient::new(transport, self.provider.clone(), self.auth.clone())
                .with_telemetry(request.request_telemetry)
                .compact_input(
                    request.input,
                    with_fresh_identity_headers(request.extra_headers),
                )
                .await
        })
    }
}

struct DefaultMemoriesClientRuntime {
    provider: Provider,
    auth: SharedAuthProvider,
    client: reqwest::Client,
}

impl MemoriesClientRuntime for DefaultMemoriesClientRuntime {
    fn summarize_input<'a>(
        &'a self,
        request: MemorySummarizeRuntimeRequest<'a>,
    ) -> ApiRuntimeFuture<'a, Result<Vec<MemorySummarizeOutput>, ApiError>> {
        Box::pin(async move {
            let transport = ReqwestTransport::new(self.client.clone());
            MemoriesClient::new(transport, self.provider.clone(), self.auth.clone())
                .with_telemetry(request.request_telemetry)
                .summarize_input(
                    request.input,
                    with_fresh_identity_headers(request.extra_headers),
                )
                .await
        })
    }
}

struct DefaultChatCompletionsClientRuntime {
    provider: Provider,
    auth: SharedAuthProvider,
    client: reqwest::Client,
}

impl ChatCompletionsClientRuntime for DefaultChatCompletionsClientRuntime {
    fn create(
        &self,
        request: ChatCompletionsRuntimeRequest,
    ) -> ApiRuntimeFuture<'_, Result<ResponseStream, ApiError>> {
        Box::pin(async move {
            let transport = ReqwestTransport::new(self.client.clone());
            ChatCompletionsClient::new(
                transport,
                self.provider.clone(),
                self.auth.clone(),
                request.path,
            )
            .with_telemetry(request.request_telemetry)
            .create(
                request.request,
                with_fresh_identity_headers(request.extra_headers),
                request.max_request_bytes,
            )
            .await
        })
    }
}

struct DefaultRealtimeCallClientRuntime {
    provider: Provider,
    auth: SharedAuthProvider,
    client: reqwest::Client,
}

impl RealtimeCallClientRuntime for DefaultRealtimeCallClientRuntime {
    fn create(
        &self,
        request: RealtimeCallRuntimeRequest,
    ) -> ApiRuntimeFuture<'_, Result<RealtimeCallResponse, ApiError>> {
        Box::pin(async move {
            let transport = ReqwestTransport::new(self.client.clone());
            RealtimeCallClient::new(transport, self.provider.clone(), self.auth.clone())
                .with_telemetry(request.request_telemetry)
                .create_with_session_and_headers(
                    request.sdp,
                    request.session_config,
                    with_fresh_identity_headers(request.extra_headers),
                )
                .await
        })
    }
}

struct DefaultResponsesClientRuntime {
    provider: Provider,
    auth: SharedAuthProvider,
    client: reqwest::Client,
}

struct DefaultImageGenerationClientRuntime {
    provider: Provider,
    auth: SharedAuthProvider,
    client: reqwest::Client,
}

impl ImageGenerationClientRuntime for DefaultImageGenerationClientRuntime {
    fn generate(
        &self,
        request: ImageGenerationRequest,
        turn_id: String,
    ) -> ApiRuntimeFuture<'_, Result<ImageGenerationResult, ApiError>> {
        Box::pin(async move {
            let transport = ReqwestTransport::new(self.client.clone());
            ImageGenerationClient::new(transport, self.provider.clone(), self.auth.clone())
                .generate(request, turn_id)
                .await
        })
    }
}

impl ResponsesClientRuntime for DefaultResponsesClientRuntime {
    fn stream_request(
        &self,
        request: ResponsesStreamRuntimeRequest,
    ) -> ApiRuntimeFuture<'_, Result<ResponseStream, ApiError>> {
        Box::pin(async move {
            let mut options = request.options;
            options.extra_headers = with_fresh_identity_headers(options.extra_headers);
            let transport = ReqwestTransport::new(self.client.clone());
            ResponsesClient::new(transport, self.provider.clone(), self.auth.clone())
                .with_telemetry(request.request_telemetry, request.sse_telemetry)
                .stream_finalized_request(request.request, options)
                .await
        })
    }
}

struct DefaultArcMonitorClientRuntime {
    client: reqwest::Client,
}

impl ArcMonitorClientRuntime for DefaultArcMonitorClientRuntime {
    fn send(
        &self,
        request: ArcMonitorRuntimeRequest,
    ) -> ApiRuntimeFuture<'_, Result<ArcMonitorRuntimeResponse, ApiError>> {
        Box::pin(async move {
            let client = self.client.clone();
            let http_request = client
                .post(&request.url)
                .timeout(request.timeout)
                .json(&request.body);
            // Match the old per-request client behavior: the shared client's
            // identity defaults are frozen at startup, so re-layer the current
            // defaults. Explicit auth headers (only used when there is no
            // bearer token) take precedence over those defaults.
            let http_request = if let Some(token) = request.bearer_token {
                http_request
                    .headers(with_fresh_identity_headers(http::HeaderMap::new()))
                    .bearer_auth(token)
            } else if !request.auth_headers.is_empty() {
                http_request.headers(with_fresh_identity_headers(request.auth_headers))
            } else {
                http_request.headers(with_fresh_identity_headers(http::HeaderMap::new()))
            };

            let response = http_request
                .send()
                .await
                .map_err(|err| ApiError::Transport(TransportError::Network(err.to_string())))?;
            let status = response.status();
            let body_text = response
                .text()
                .await
                .map_err(|err| ApiError::Transport(TransportError::Network(err.to_string())))?;

            Ok(ArcMonitorRuntimeResponse { status, body_text })
        })
    }
}

#[cfg(test)]
mod shared_client_tests {
    use super::*;

    fn test_provider() -> Provider {
        crate::model_provider_info_to_api_provider(
            &crate::ModelProviderInfo::create_openai_provider(None),
            None,
        )
        .unwrap()
    }

    fn test_auth() -> SharedAuthProvider {
        model_service_api::unauthenticated_auth_provider()
    }

    /// The factory builds its `reqwest::Client` exactly once, and constructing
    /// every per-request runtime only clones that shared client — it never
    /// rebuilds the connection pool. This is the regression guard for the
    /// per-request `build_reqwest_client()` that defeated TCP/TLS reuse.
    #[test]
    fn factory_builds_one_client_and_runtimes_reuse_it() {
        let before = CLIENT_BUILDS.with(std::cell::Cell::get);
        let factory = DefaultApiRuntimeFactory::default();
        assert_eq!(
            CLIENT_BUILDS.with(std::cell::Cell::get) - before,
            1,
            "default() must build the shared client exactly once"
        );

        // Many per-request runtimes share that one client; none rebuild it.
        for _ in 0..8 {
            let _ = factory.responses_client(test_provider(), test_auth());
            let _ = factory.compact_client(test_provider(), test_auth());
            let _ = factory.memories_client(test_provider(), test_auth());
            let _ = factory.chat_completions_client(test_provider(), test_auth());
            let _ = factory.image_generation_client(test_provider(), test_auth());
            let _ = factory.arc_monitor_client();
        }
        assert_eq!(
            CLIENT_BUILDS.with(std::cell::Cell::get) - before,
            1,
            "per-request runtimes must reuse the factory's client, not rebuild it"
        );
    }

    /// The shared client's identity defaults are frozen at construction, so
    /// every HTTP request re-layers the *current* identity headers underneath
    /// its own. Request-specific headers must win; missing identity headers
    /// (e.g. `originator`, which is always present) are filled from the live
    /// process defaults.
    #[test]
    fn fresh_identity_headers_fill_gaps_without_clobbering_request_headers() {
        use http::HeaderValue;

        // Request already sets its own originator (e.g. a per-connection
        // override): it must be preserved verbatim.
        let mut request_headers = http::HeaderMap::new();
        request_headers.insert(
            "originator",
            HeaderValue::from_static("codex_test_originator"),
        );
        let merged = with_fresh_identity_headers(request_headers);
        assert_eq!(
            merged.get("originator").unwrap(),
            "codex_test_originator",
            "request-specific originator must win over the process default"
        );

        // Request without an originator gets the live default filled in.
        let merged = with_fresh_identity_headers(http::HeaderMap::new());
        let expected = transport_client_identity::default_headers()
            .get("originator")
            .cloned()
            .expect("process default always sets originator");
        assert_eq!(
            merged.get("originator").unwrap(),
            &expected,
            "missing identity headers are filled from the live process defaults"
        );
    }
}

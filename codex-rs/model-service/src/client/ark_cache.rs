//! A disposable optimization hint, never an authority for conversation history.
use super::*;
use super::stream::LastResponse;
use super::websocket::{incremental_input_start, responses_requests_match_for_incremental};
use std::time::{SystemTime, UNIX_EPOCH};

const ARK_CACHE_TTL_SECONDS: u64 = 3_600;

pub(super) struct ArkResponseHint {
    request: FinalizedResponsesApiRequest,
    identity: ProviderTransportIdentity,
    window: String,
    // Earliest declared expiry of every response referenced by this chain.
    // A server may evict earlier; that remains an ordinary explicit error.
    expires_at: u64,
    completed: oneshot::Receiver<(LastResponse, tokio::time::Instant)>,
}

impl std::fmt::Debug for ArkResponseHint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ArkResponseHint")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

pub(super) struct PreparedArkRequest {
    pub(super) request: FinalizedResponsesApiRequest,
    pub(super) hint: ArkResponseHint,
    pub(super) accepted: oneshot::Sender<(LastResponse, tokio::time::Instant)>,
}

impl PreparedArkRequest {
    /// Only the observed Ark HTTP opening rejection is recoverable. Stream
    /// errors after opening never enter this path.
    pub(super) fn rejects_missing_predecessor(&self, error: &ApiError) -> bool {
        let Some(id) = self.request.ark_previous_response_id() else {
            return false;
        };
        let ApiError::Transport(TransportError::Http {
            status, body: Some(body), ..
        }) = error else {
            return false;
        };
        if *status != HttpStatusCode::BAD_REQUEST {
            return false;
        }
        let Ok(outer) = serde_json::from_str::<serde_json::Value>(body) else {
            return false;
        };
        let outer = &outer["error"];
        if outer["code"] != "InvalidParameter"
            || outer["type"] != "BadRequest"
            || outer["param"] != ""
        {
            return false;
        }
        let Some(message) = outer["message"].as_str() else {
            return false;
        };
        let Ok(inner) = serde_json::from_str::<serde_json::Value>(message) else {
            return false;
        };
        let inner = &inner["error"];
        inner["code"] == "not_found"
            && inner["type"] == "not_found"
            && inner.get("param") == Some(&serde_json::Value::Null)
            && inner["message"].as_str()
                == Some(format!("previous_response_id '{id}' not found").as_str())
    }
}

/// Only the existing caller stream polling Completed may accept this hint.
/// Dropping an unconsumed stream drops this sender, even if the mapper finished.
pub(super) struct ArkCompletionReceipt {
    completed: oneshot::Receiver<LastResponse>,
    accepted: oneshot::Sender<(LastResponse, tokio::time::Instant)>,
}

impl ArkCompletionReceipt {
    pub(super) fn new(
        completed: oneshot::Receiver<LastResponse>,
        accepted: oneshot::Sender<(LastResponse, tokio::time::Instant)>,
    ) -> Self {
        Self { completed, accepted }
    }

    pub(super) fn delivered(mut self) {
        if let Ok(response) = self.completed.try_recv() {
            let _ = self.accepted.send((response, tokio::time::Instant::now()));
        }
    }
}

fn trusted_ark_http(provider: &ApiProvider) -> bool {
    let Ok(uri) = provider.base_url.parse::<http::Uri>() else {
        return false;
    };
    uri.scheme_str() == Some("https")
        && uri.authority().is_some_and(|authority| {
            authority.as_str().eq_ignore_ascii_case("ark-cn-beijing.bytedance.net")
                || authority.as_str().eq_ignore_ascii_case("ark-cn-beijing.bytedance.net:443")
        })
        && uri.path().trim_end_matches('/') == "/api/v3"
}

impl ModelClientSession {
    pub(super) async fn prepare_ark_http_request(
        &mut self,
        full: &FinalizedResponsesApiRequest,
        provider: &ApiProvider,
    ) -> Option<PreparedArkRequest> {
        let previous = self.ark_response.take();
        if !trusted_ark_http(provider)
            || full.requires_full_history()
            || full.as_request().text.as_ref().is_some_and(|text| text.format.is_some())
        {
            return None;
        }
        let identity = self.request_transport_binding.as_ref()?.identity.clone();
        let window = self.client.current_window_id();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let mut expire_at = now.checked_add(ARK_CACHE_TTL_SECONDS)?;
        let mut previous_id = None;
        let mut start = 0;
        let mut chain_expiry = expire_at;
        let mut not_before = None;
        if let Some(mut previous) = previous
            && previous.identity == identity
            && previous.window == window
            && previous.expires_at > now
            && responses_requests_match_for_incremental(previous.request.as_request(), full.as_request())
            && let Ok((response, accepted_at)) = previous.completed.try_recv()
            && !response.response_id.is_empty()
            && let Some(suffix) = incremental_input_start(
                full.as_request(), previous.request.input(), &response.items_added,
                false, false,
            )
        {
            start = suffix;
            previous_id = Some(response.response_id);
            chain_expiry = chain_expiry.min(previous.expires_at);
            not_before = Some(accepted_at + Duration::from_millis(100));
        }
        // Official Ark Session guidance recommends ~100ms between rounds.
        // Wait only for the unelapsed portion, within this cancellable future.
        if let Some(not_before) = not_before {
            tokio::time::sleep_until(not_before).await;
            let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
            expire_at = now.checked_add(ARK_CACHE_TTL_SECONDS)?;
            if chain_expiry <= now {
                previous_id = None;
                start = 0;
                chain_expiry = expire_at;
            }
        }
        let request = full.clone().with_ark_session_cache(previous_id, start, expire_at)?;
        let (accepted, completed) = oneshot::channel();
        Some(PreparedArkRequest {
            request,
            hint: ArkResponseHint {
                request: full.clone(), identity, window, expires_at: chain_expiry, completed,
            },
            accepted,
        })
    }
}

#[cfg(test)]
#[path = "ark_cache_tests.rs"]
mod tests;

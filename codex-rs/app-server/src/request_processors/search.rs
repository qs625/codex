use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;

use crate::error_code::internal_error;
use crate::error_code::invalid_request;
use crate::fuzzy_file_search::FuzzyFileSearchSession;
use crate::fuzzy_file_search::run_fuzzy_file_search;
use crate::fuzzy_file_search::start_fuzzy_file_search_session;
use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::OutgoingMessageSender;
use app_server_protocol::FuzzyFileSearchParams;
use app_server_protocol::FuzzyFileSearchResponse;
use app_server_protocol::FuzzyFileSearchSessionStartParams;
use app_server_protocol::FuzzyFileSearchSessionStartResponse;
use app_server_protocol::FuzzyFileSearchSessionStopParams;
use app_server_protocol::FuzzyFileSearchSessionStopResponse;
use app_server_protocol::FuzzyFileSearchSessionUpdateParams;
use app_server_protocol::FuzzyFileSearchSessionUpdateResponse;
use app_server_protocol::JSONRPCErrorError;
use tokio::sync::Mutex;

struct OneShotFuzzyFileSearch {
    query: String,
    roots: Vec<String>,
    cancellation_token: Option<String>,
}

struct PreparedOneShotFuzzyFileSearch {
    connection_id: ConnectionId,
    query: String,
    roots: Vec<String>,
    cancellation_token: Option<String>,
    cancel_flag: Arc<AtomicBool>,
}

struct FuzzyFileSearchSessionStart {
    session_id: String,
    roots: Vec<String>,
}

struct FuzzyFileSearchSessionUpdate {
    session_id: String,
    query: String,
}

struct FuzzyFileSearchSessionStop {
    session_id: String,
}

#[derive(Clone)]
pub(crate) struct SearchRequestProcessor {
    outgoing: Arc<OutgoingMessageSender>,
    pending_fuzzy_searches: Arc<Mutex<HashMap<(ConnectionId, String), Arc<AtomicBool>>>>,
    fuzzy_search_sessions: Arc<Mutex<HashMap<(ConnectionId, String), FuzzyFileSearchSession>>>,
}

impl SearchRequestProcessor {
    pub(crate) fn new(outgoing: Arc<OutgoingMessageSender>) -> Self {
        Self {
            outgoing,
            pending_fuzzy_searches: Arc::new(Mutex::new(HashMap::new())),
            fuzzy_search_sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(crate) async fn fuzzy_file_search(
        &self,
        connection_id: ConnectionId,
        params: FuzzyFileSearchParams,
    ) -> Result<FuzzyFileSearchResponse, JSONRPCErrorError> {
        let search = OneShotFuzzyFileSearch::from(params);
        let prepared = self
            .prepare_one_shot_fuzzy_file_search(connection_id, search)
            .await;
        let results = self.run_one_shot_fuzzy_file_search(&prepared).await;
        self.cleanup_one_shot_fuzzy_file_search(prepared).await;

        Ok(FuzzyFileSearchResponse { files: results })
    }

    pub(crate) async fn fuzzy_file_search_session_start_response(
        &self,
        connection_id: ConnectionId,
        params: FuzzyFileSearchSessionStartParams,
    ) -> Result<FuzzyFileSearchSessionStartResponse, JSONRPCErrorError> {
        let start = FuzzyFileSearchSessionStart::try_from(params)?;
        let session = self.start_fuzzy_file_search_session(&start)?;
        self.fuzzy_search_sessions
            .lock()
            .await
            .insert((connection_id, start.session_id), session);
        Ok(FuzzyFileSearchSessionStartResponse {})
    }

    pub(crate) async fn fuzzy_file_search_session_update_response(
        &self,
        connection_id: ConnectionId,
        params: FuzzyFileSearchSessionUpdateParams,
    ) -> Result<FuzzyFileSearchSessionUpdateResponse, JSONRPCErrorError> {
        let update = FuzzyFileSearchSessionUpdate::from(params);
        if !self
            .apply_fuzzy_file_search_session_update(connection_id, &update)
            .await
        {
            return Err(invalid_request(format!(
                "fuzzy file search session not found: {}",
                update.session_id
            )));
        }

        Ok(FuzzyFileSearchSessionUpdateResponse {})
    }

    pub(crate) async fn fuzzy_file_search_session_stop(
        &self,
        connection_id: ConnectionId,
        params: FuzzyFileSearchSessionStopParams,
    ) -> Result<FuzzyFileSearchSessionStopResponse, JSONRPCErrorError> {
        let stop = FuzzyFileSearchSessionStop::from(params);
        self.stop_fuzzy_file_search_session(connection_id, stop)
            .await;

        Ok(FuzzyFileSearchSessionStopResponse {})
    }

    /// Drop everything a closed connection created: streaming search sessions
    /// (each owns worker threads) and pending one-shot cancellation flags.
    /// Without this a client that disconnects without stopping leaks them for
    /// the lifetime of the process.
    pub(crate) async fn connection_closed(&self, connection_id: ConnectionId) {
        self.fuzzy_search_sessions
            .lock()
            .await
            .retain(|(owner, _), _| *owner != connection_id);
        self.pending_fuzzy_searches
            .lock()
            .await
            .retain(|(owner, _), _| *owner != connection_id);
    }

    #[cfg(test)]
    pub(crate) async fn has_session_for_connection_for_tests(
        &self,
        connection_id: ConnectionId,
    ) -> bool {
        self
            .fuzzy_search_sessions
            .lock()
            .await
            .keys()
            .any(|(owner, _)| *owner == connection_id)
    }

    #[cfg(test)]
    pub(crate) async fn has_pending_for_connection_for_tests(
        &self,
        connection_id: ConnectionId,
    ) -> bool {
        self
            .pending_fuzzy_searches
            .lock()
            .await
            .keys()
            .any(|(owner, _)| *owner == connection_id)
    }

    #[cfg(test)]
    pub(crate) async fn insert_pending_search_for_tests(
        &self,
        connection_id: ConnectionId,
        token: &str,
    ) {
        self.pending_fuzzy_searches.lock().await.insert(
            (connection_id, token.to_string()),
            Arc::new(AtomicBool::new(false)),
        );
    }

    async fn prepare_one_shot_fuzzy_file_search(
        &self,
        connection_id: ConnectionId,
        search: OneShotFuzzyFileSearch,
    ) -> PreparedOneShotFuzzyFileSearch {
        let cancel_flag = match search.cancellation_token.clone() {
            Some(token) => {
                let mut pending_fuzzy_searches = self.pending_fuzzy_searches.lock().await;
                let key = (connection_id, token.clone());
                if let Some(existing) = pending_fuzzy_searches.get(&key) {
                    existing.store(true, Ordering::Relaxed);
                }
                let flag = Arc::new(AtomicBool::new(false));
                pending_fuzzy_searches.insert(key, flag.clone());
                flag
            }
            None => Arc::new(AtomicBool::new(false)),
        };

        PreparedOneShotFuzzyFileSearch {
            connection_id,
            query: search.query,
            roots: search.roots,
            cancellation_token: search.cancellation_token,
            cancel_flag,
        }
    }

    async fn run_one_shot_fuzzy_file_search(
        &self,
        search: &PreparedOneShotFuzzyFileSearch,
    ) -> Vec<app_server_protocol::FuzzyFileSearchResult> {
        match search.query.as_str() {
            "" => Vec::new(),
            _ => {
                run_fuzzy_file_search(
                    search.query.clone(),
                    search.roots.clone(),
                    search.cancel_flag.clone(),
                )
                .await
            }
        }
    }

    async fn cleanup_one_shot_fuzzy_file_search(&self, search: PreparedOneShotFuzzyFileSearch) {
        if let Some(token) = search.cancellation_token {
            let mut pending_fuzzy_searches = self.pending_fuzzy_searches.lock().await;
            let key = (search.connection_id, token);
            if let Some(current_flag) = pending_fuzzy_searches.get(&key)
                && Arc::ptr_eq(current_flag, &search.cancel_flag)
            {
                pending_fuzzy_searches.remove(&key);
            }
        }
    }

    fn start_fuzzy_file_search_session(
        &self,
        start: &FuzzyFileSearchSessionStart,
    ) -> Result<FuzzyFileSearchSession, JSONRPCErrorError> {
        start_fuzzy_file_search_session(
            start.session_id.clone(),
            start.roots.clone(),
            self.outgoing.clone(),
        )
        .map_err(|err| internal_error(format!("failed to start fuzzy file search session: {err}")))
    }

    async fn apply_fuzzy_file_search_session_update(
        &self,
        connection_id: ConnectionId,
        update: &FuzzyFileSearchSessionUpdate,
    ) -> bool {
        let sessions = self.fuzzy_search_sessions.lock().await;
        if let Some(session) = sessions.get(&(connection_id, update.session_id.clone())) {
            session.update_query(update.query.clone());
            true
        } else {
            false
        }
    }

    async fn stop_fuzzy_file_search_session(
        &self,
        connection_id: ConnectionId,
        stop: FuzzyFileSearchSessionStop,
    ) {
        self.fuzzy_search_sessions
            .lock()
            .await
            .remove(&(connection_id, stop.session_id));
    }
}

impl From<FuzzyFileSearchParams> for OneShotFuzzyFileSearch {
    fn from(params: FuzzyFileSearchParams) -> Self {
        let FuzzyFileSearchParams {
            query,
            roots,
            cancellation_token,
        } = params;
        Self {
            query,
            roots,
            cancellation_token,
        }
    }
}

impl TryFrom<FuzzyFileSearchSessionStartParams> for FuzzyFileSearchSessionStart {
    type Error = JSONRPCErrorError;

    fn try_from(params: FuzzyFileSearchSessionStartParams) -> Result<Self, Self::Error> {
        let FuzzyFileSearchSessionStartParams { session_id, roots } = params;
        if session_id.is_empty() {
            return Err(invalid_request("sessionId must not be empty"));
        }
        Ok(Self { session_id, roots })
    }
}

impl From<FuzzyFileSearchSessionUpdateParams> for FuzzyFileSearchSessionUpdate {
    fn from(params: FuzzyFileSearchSessionUpdateParams) -> Self {
        let FuzzyFileSearchSessionUpdateParams { session_id, query } = params;
        Self { session_id, query }
    }
}

impl From<FuzzyFileSearchSessionStopParams> for FuzzyFileSearchSessionStop {
    fn from(params: FuzzyFileSearchSessionStopParams) -> Self {
        let FuzzyFileSearchSessionStopParams { session_id } = params;
        Self { session_id }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outgoing_message::OutgoingEnvelope;
    use tokio::sync::mpsc;

    fn processor() -> SearchRequestProcessor {
        let (tx, _rx) = mpsc::channel::<OutgoingEnvelope>(8);
        SearchRequestProcessor::new(Arc::new(OutgoingMessageSender::new(
            tx,
            analytics::AnalyticsEventsClient::disabled(),
        )))
    }

    fn roots(dir: &tempfile::TempDir) -> Vec<String> {
        vec![dir.path().to_string_lossy().to_string()]
    }

    #[tokio::test]
    async fn fuzzy_search_sessions_are_scoped_per_connection() {
        let processor = processor();
        let dir = tempfile::TempDir::new().expect("temp dir");
        let params = |session_id: &str| FuzzyFileSearchSessionStartParams {
            session_id: session_id.to_string(),
            roots: roots(&dir),
        };

        processor
            .fuzzy_file_search_session_start_response(ConnectionId(1), params("shared"))
            .await
            .expect("start on connection 1");
        processor
            .fuzzy_file_search_session_start_response(ConnectionId(2), params("shared"))
            .await
            .expect("start on connection 2");
        assert_eq!(processor.fuzzy_search_sessions.lock().await.len(), 2);

        // Stopping connection 1's session must not remove connection 2's.
        processor
            .fuzzy_file_search_session_stop(
                ConnectionId(1),
                FuzzyFileSearchSessionStopParams {
                    session_id: "shared".to_string(),
                },
            )
            .await
            .expect("stop on connection 1");
        assert_eq!(processor.fuzzy_search_sessions.lock().await.len(), 1);
        processor
            .fuzzy_file_search_session_update_response(
                ConnectionId(2),
                FuzzyFileSearchSessionUpdateParams {
                    session_id: "shared".to_string(),
                    query: "abc".to_string(),
                },
            )
            .await
            .expect("connection 2 session must survive connection 1's stop");
        // Connection 1 can no longer touch connection 2's session.
        assert!(
            processor
                .fuzzy_file_search_session_update_response(
                    ConnectionId(1),
                    FuzzyFileSearchSessionUpdateParams {
                        session_id: "shared".to_string(),
                        query: "abc".to_string(),
                    },
                )
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn connection_closed_drops_search_sessions_and_pending_flags() {
        let processor = processor();
        let dir = tempfile::TempDir::new().expect("temp dir");
        processor
            .fuzzy_file_search_session_start_response(
                ConnectionId(1),
                FuzzyFileSearchSessionStartParams {
                    session_id: "s1".to_string(),
                    roots: roots(&dir),
                },
            )
            .await
            .expect("start");
        processor
            .pending_fuzzy_searches
            .lock()
            .await
            .insert((ConnectionId(1), "token".to_string()), Arc::new(AtomicBool::new(false)));
        processor
            .pending_fuzzy_searches
            .lock()
            .await
            .insert((ConnectionId(2), "token".to_string()), Arc::new(AtomicBool::new(false)));

        processor.connection_closed(ConnectionId(1)).await;

        assert!(processor.fuzzy_search_sessions.lock().await.is_empty());
        assert_eq!(processor.pending_fuzzy_searches.lock().await.len(), 1);
        assert!(
            processor
                .fuzzy_file_search_session_update_response(
                    ConnectionId(1),
                    FuzzyFileSearchSessionUpdateParams {
                        session_id: "s1".to_string(),
                        query: "abc".to_string(),
                    },
                )
                .await
                .is_err()
        );
    }
}

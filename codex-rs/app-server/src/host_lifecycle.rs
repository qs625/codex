use std::sync::Arc;

use app_server_protocol::ClientRelaunchRequestParams;
use app_server_protocol::ClientRelaunchRequestResponse;
use app_server_protocol::ServerRequestPayload;
use codex_tool_service::HostLifecycleToolRuntime;
use codex_tool_service::HostRelaunchRequest;
use codex_tool_service::HostRelaunchResult;
use codex_tool_service::HostRelaunchStatus;
use tool_service_api::ToolServiceFuture;

use crate::outgoing_message::OutgoingMessageSender;
use crate::thread_state::ThreadStateManager;

const RESUME_STRATEGY: &str = "expected_restart_intent";
const MAX_REQUEST_ID_BYTES: usize = 256;

pub(crate) struct AppServerHostLifecycleToolRuntime {
    outgoing: Arc<OutgoingMessageSender>,
    thread_state_manager: ThreadStateManager,
}

impl AppServerHostLifecycleToolRuntime {
    pub(crate) fn new(
        outgoing: Arc<OutgoingMessageSender>,
        thread_state_manager: ThreadStateManager,
    ) -> Self {
        Self {
            outgoing,
            thread_state_manager,
        }
    }
}

impl HostLifecycleToolRuntime for AppServerHostLifecycleToolRuntime {
    fn request_client_relaunch<'a>(
        &'a self,
        request: HostRelaunchRequest,
    ) -> ToolServiceFuture<'a, HostRelaunchResult> {
        Box::pin(async move {
            if request.request_id.is_empty() || request.request_id.len() > MAX_REQUEST_ID_BYTES {
                return host_relaunch_result(
                    &request,
                    HostRelaunchStatus::Failed,
                    false,
                    "Invalid Runtime Capsule restart request identifier.".to_string(),
                    Some(format!(
                        "requestId must contain between 1 and {MAX_REQUEST_ID_BYTES} UTF-8 bytes"
                    )),
                );
            }
            let Some(connection_id) = self.thread_state_manager.host_lifecycle_connection().await
            else {
                return host_relaunch_result(
                    &request,
                    HostRelaunchStatus::Unsupported,
                    false,
                    "No registered Host lifecycle consumer is connected.".to_string(),
                    request.reason.clone(),
                );
            };

            let (_request_id, response) = self
                .outgoing
                .send_request_to_connections(
                    Some(&[connection_id]),
                    ServerRequestPayload::ClientRelaunchRequest(ClientRelaunchRequestParams {
                        request_id: request.request_id.clone(),
                        reason: request.reason.clone(),
                        requested_by_thread_id: request.requested_by_thread_id.clone(),
                        resume_strategy: RESUME_STRATEGY.to_string(),
                    }),
                    None,
                )
                .await;
            let response = match response.await {
                Ok(Ok(response)) => {
                    match serde_json::from_value::<ClientRelaunchRequestResponse>(response) {
                        Ok(response) => response,
                        Err(error) => {
                            return host_relaunch_result(
                                &request,
                                HostRelaunchStatus::Failed,
                                false,
                                "Registered Host returned an invalid Runtime Capsule restart handoff response."
                                    .to_string(),
                                Some(error.to_string()),
                            );
                        }
                    }
                }
                Ok(Err(error)) => {
                    return host_relaunch_result(
                        &request,
                        HostRelaunchStatus::Failed,
                        false,
                        "Registered Host rejected the Runtime Capsule restart handoff.".to_string(),
                        Some(error.message),
                    );
                }
                Err(error) => {
                    return host_relaunch_result(
                        &request,
                        HostRelaunchStatus::Failed,
                        false,
                        "Registered Host disconnected before durably accepting the Runtime Capsule restart."
                            .to_string(),
                        Some(error.to_string()),
                    );
                }
            };

            if !response.accepted || !response.restarting {
                let status = if response.unsupported {
                    HostRelaunchStatus::Unsupported
                } else {
                    HostRelaunchStatus::Failed
                };
                let message = if response.accepted {
                    "Registered Host accepted the request without owning a supervised Runtime Capsule restart."
                        .to_string()
                } else {
                    response.message
                };
                return host_relaunch_result(
                    &request,
                    status,
                    false,
                    message,
                    request.reason.clone(),
                );
            }

            let mut result = host_relaunch_result(
                &request,
                HostRelaunchStatus::Accepted,
                true,
                response.message,
                request.reason.clone(),
            );
            result.restarting = response.restarting;
            result
        })
    }
}

fn host_relaunch_result(
    request: &HostRelaunchRequest,
    status: HostRelaunchStatus,
    accepted: bool,
    message: String,
    reason: Option<String>,
) -> HostRelaunchResult {
    HostRelaunchResult {
        request_id: request.request_id.clone(),
        status,
        accepted,
        restarting: false,
        message,
        reason,
        resume_strategy: RESUME_STRATEGY.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::outgoing_message::OutgoingEnvelope;
    use crate::outgoing_message::OutgoingMessage;
    use crate::thread_state::ConnectionCapabilities;
    use codex_analytics::AnalyticsEventsClient;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn request_client_relaunch_is_unsupported_without_registered_host() {
        let (tx, _rx) = mpsc::channel::<OutgoingEnvelope>(1);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            AnalyticsEventsClient::disabled(),
        ));
        let runtime = AppServerHostLifecycleToolRuntime::new(outgoing, ThreadStateManager::new());

        let result = runtime.request_client_relaunch(host_request()).await;

        assert_eq!(result.status, HostRelaunchStatus::Unsupported);
        assert!(!result.accepted);
    }

    #[tokio::test]
    async fn request_client_relaunch_accepts_only_after_host_durable_handoff() {
        let (tx, mut rx) = mpsc::channel::<OutgoingEnvelope>(1);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            AnalyticsEventsClient::disabled(),
        ));
        let manager = ThreadStateManager::new();
        let connection_id = crate::outgoing_message::ConnectionId(7);
        manager
            .connection_initialized(
                connection_id,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .register_host_lifecycle_connection(connection_id)
            .await
            .expect("register Host");
        let runtime = Arc::new(AppServerHostLifecycleToolRuntime::new(
            outgoing.clone(),
            manager,
        ));
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.request_client_relaunch(host_request()).await }
        });

        let envelope = rx.recv().await.expect("targeted request");
        let OutgoingEnvelope::ToConnection {
            connection_id: actual_connection_id,
            message:
                OutgoingMessage::Request(app_server_protocol::ServerRequest::ClientRelaunchRequest {
                    request_id,
                    params,
                }),
            write_complete_tx: None,
        } = envelope
        else {
            panic!("expected targeted client relaunch request");
        };
        assert_eq!(actual_connection_id, connection_id);
        assert_eq!(params.request_id, "restart-call");
        assert_eq!(params.requested_by_thread_id.as_deref(), Some("thread-1"));
        assert_eq!(params.resume_strategy, RESUME_STRATEGY);
        outgoing
            .notify_client_response(
                request_id,
                serde_json::to_value(ClientRelaunchRequestResponse {
                    accepted: true,
                    restarting: true,
                    unsupported: false,
                    message: "durable handoff accepted".to_string(),
                })
                .expect("serialize response"),
            )
            .await;

        let result = pending.await.expect("request task");
        assert_eq!(result.status, HostRelaunchStatus::Accepted);
        assert!(result.accepted);
        assert!(result.restarting);
    }

    #[tokio::test]
    async fn request_client_relaunch_reports_targeted_enqueue_failure() {
        let (tx, rx) = mpsc::channel::<OutgoingEnvelope>(1);
        drop(rx);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            AnalyticsEventsClient::disabled(),
        ));
        let manager = ThreadStateManager::new();
        let connection_id = crate::outgoing_message::ConnectionId(7);
        manager
            .connection_initialized(
                connection_id,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .register_host_lifecycle_connection(connection_id)
            .await
            .expect("register Host");
        let runtime = AppServerHostLifecycleToolRuntime::new(outgoing, manager);

        let result = runtime.request_client_relaunch(host_request()).await;

        assert_eq!(result.status, HostRelaunchStatus::Failed);
        assert!(!result.accepted);
    }

    #[tokio::test]
    async fn request_client_relaunch_preserves_host_unsupported_response() {
        let (runtime, outgoing, mut rx) = registered_runtime().await;
        let pending =
            tokio::spawn(async move { runtime.request_client_relaunch(host_request()).await });
        let request_id = request_id_from_envelope(rx.recv().await.expect("targeted request"));
        outgoing
            .notify_client_response(
                request_id,
                serde_json::to_value(ClientRelaunchRequestResponse {
                    accepted: false,
                    restarting: false,
                    unsupported: true,
                    message: "source workspace unavailable".to_string(),
                })
                .expect("serialize response"),
            )
            .await;

        let result = pending.await.expect("request task");
        assert_eq!(result.status, HostRelaunchStatus::Unsupported);
        assert!(!result.accepted);
        assert!(!result.restarting);
        assert_eq!(result.message, "source workspace unavailable");
    }

    #[tokio::test]
    async fn request_client_relaunch_rejects_acceptance_without_restart_owner() {
        let (runtime, outgoing, mut rx) = registered_runtime().await;
        let pending =
            tokio::spawn(async move { runtime.request_client_relaunch(host_request()).await });
        let request_id = request_id_from_envelope(rx.recv().await.expect("targeted request"));
        outgoing
            .notify_client_response(
                request_id,
                serde_json::to_value(ClientRelaunchRequestResponse {
                    accepted: true,
                    restarting: false,
                    unsupported: false,
                    message: "accepted without executor".to_string(),
                })
                .expect("serialize response"),
            )
            .await;

        let result = pending.await.expect("request task");
        assert_eq!(result.status, HostRelaunchStatus::Failed);
        assert!(!result.accepted);
        assert!(!result.restarting);
        assert!(result.message.contains("without owning"));
    }

    #[tokio::test]
    async fn request_client_relaunch_rejects_invalid_host_response() {
        let (runtime, outgoing, mut rx) = registered_runtime().await;
        let pending =
            tokio::spawn(async move { runtime.request_client_relaunch(host_request()).await });
        let request_id = request_id_from_envelope(rx.recv().await.expect("targeted request"));
        outgoing
            .notify_client_response(request_id, serde_json::json!({ "accepted": true }))
            .await;

        let result = pending.await.expect("request task");
        assert_eq!(result.status, HostRelaunchStatus::Failed);
        assert!(!result.accepted);
        assert!(result.message.contains("invalid"));
    }

    #[tokio::test]
    async fn request_client_relaunch_fails_when_host_disconnects_before_ack() {
        let (runtime, outgoing, mut rx) = registered_runtime().await;
        let pending =
            tokio::spawn(async move { runtime.request_client_relaunch(host_request()).await });
        rx.recv().await.expect("targeted request");
        outgoing.cancel_all_requests(None).await;

        let result = pending.await.expect("request task");
        assert_eq!(result.status, HostRelaunchStatus::Failed);
        assert!(!result.accepted);
        assert!(result.message.contains("disconnected"));
    }

    #[tokio::test]
    async fn request_client_relaunch_enforces_utf8_byte_request_id_limit() {
        let (tx, mut rx) = mpsc::channel::<OutgoingEnvelope>(1);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            AnalyticsEventsClient::disabled(),
        ));
        let manager = ThreadStateManager::new();
        let connection_id = crate::outgoing_message::ConnectionId(7);
        manager
            .connection_initialized(
                connection_id,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .register_host_lifecycle_connection(connection_id)
            .await
            .expect("register Host");
        let runtime = Arc::new(AppServerHostLifecycleToolRuntime::new(
            outgoing.clone(),
            manager,
        ));
        let mut boundary_request = host_request();
        boundary_request.request_id = "é".repeat(MAX_REQUEST_ID_BYTES / 2);
        let pending = tokio::spawn({
            let runtime = runtime.clone();
            async move { runtime.request_client_relaunch(boundary_request).await }
        });
        let OutgoingEnvelope::ToConnection {
            message:
                OutgoingMessage::Request(app_server_protocol::ServerRequest::ClientRelaunchRequest {
                    request_id,
                    ..
                }),
            ..
        } = rx.recv().await.expect("boundary request")
        else {
            panic!("expected boundary relaunch request");
        };
        outgoing
            .notify_client_response(
                request_id,
                serde_json::to_value(ClientRelaunchRequestResponse {
                    accepted: true,
                    restarting: true,
                    unsupported: false,
                    message: "durable handoff accepted".to_string(),
                })
                .expect("serialize response"),
            )
            .await;
        let boundary_result = pending.await.expect("boundary request task");
        assert_eq!(boundary_result.status, HostRelaunchStatus::Accepted);
        assert!(boundary_result.accepted);

        let mut oversized_request = host_request();
        oversized_request.request_id = "é".repeat(MAX_REQUEST_ID_BYTES / 2 + 1);
        let result = runtime.request_client_relaunch(oversized_request).await;

        assert_eq!(result.status, HostRelaunchStatus::Failed);
        assert!(!result.accepted);
        assert!(rx.try_recv().is_err());
    }

    fn host_request() -> HostRelaunchRequest {
        HostRelaunchRequest {
            request_id: "restart-call".to_string(),
            reason: Some("runtime update".to_string()),
            requested_by_thread_id: Some("thread-1".to_string()),
        }
    }

    async fn registered_runtime() -> (
        AppServerHostLifecycleToolRuntime,
        Arc<OutgoingMessageSender>,
        mpsc::Receiver<OutgoingEnvelope>,
    ) {
        let (tx, rx) = mpsc::channel::<OutgoingEnvelope>(1);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            AnalyticsEventsClient::disabled(),
        ));
        let manager = ThreadStateManager::new();
        let connection_id = crate::outgoing_message::ConnectionId(7);
        manager
            .connection_initialized(
                connection_id,
                ConnectionCapabilities {
                    host_lifecycle_eligible: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .register_host_lifecycle_connection(connection_id)
            .await
            .expect("register Host");
        (
            AppServerHostLifecycleToolRuntime::new(outgoing.clone(), manager),
            outgoing,
            rx,
        )
    }

    fn request_id_from_envelope(envelope: OutgoingEnvelope) -> app_server_protocol::RequestId {
        let OutgoingEnvelope::ToConnection {
            message:
                OutgoingMessage::Request(app_server_protocol::ServerRequest::ClientRelaunchRequest {
                    request_id,
                    ..
                }),
            ..
        } = envelope
        else {
            panic!("expected targeted client relaunch request");
        };
        request_id
    }
}

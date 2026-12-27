use crate::message_processor::ConnectionSessionState;
use crate::outgoing_message::OutgoingEnvelope;
use app_server_protocol::ExperimentalApi;
use app_server_protocol::ServerRequest;
use app_server_protocol::server_notification_requires_delivery;
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::warn;

const STDIO_BACKPRESSURE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

fn is_best_effort_notification(message: &OutgoingMessage) -> bool {
    matches!(
        message,
        OutgoingMessage::AppServerNotification(notification)
            if !server_notification_requires_delivery(notification)
    )
}

pub use app_server_transport::AppServerTransport;
pub(crate) use app_server_transport::CHANNEL_CAPACITY;
pub(crate) use app_server_transport::ConnectionId;
pub(crate) use app_server_transport::ConnectionOrigin;
pub(crate) use app_server_transport::OutgoingMessage;
pub(crate) use app_server_transport::QueuedOutgoingMessage;
pub(crate) use app_server_transport::RemoteControlHandle;
pub(crate) use app_server_transport::RemoteControlStartConfig;
pub(crate) use app_server_transport::RemoteControlUnavailable;
pub(crate) use app_server_transport::TransportEvent;
pub use app_server_transport::app_server_control_socket_path;
pub use app_server_transport::auth;
pub(crate) use app_server_transport::start_control_socket_acceptor;
pub(crate) use app_server_transport::start_remote_control;
pub(crate) use app_server_transport::start_stdio_connection;
pub(crate) use app_server_transport::start_websocket_acceptor;

pub(crate) struct ConnectionState {
    pub(crate) origin: ConnectionOrigin,
    pub(crate) outbound_initialized: Arc<AtomicBool>,
    pub(crate) outbound_experimental_api_enabled: Arc<AtomicBool>,
    pub(crate) outbound_opted_out_notification_methods: Arc<RwLock<HashSet<String>>>,
    pub(crate) session: Arc<ConnectionSessionState>,
}

impl ConnectionState {
    pub(crate) fn new(
        origin: ConnectionOrigin,
        outbound_initialized: Arc<AtomicBool>,
        outbound_experimental_api_enabled: Arc<AtomicBool>,
        outbound_opted_out_notification_methods: Arc<RwLock<HashSet<String>>>,
    ) -> Self {
        Self {
            origin,
            outbound_initialized,
            outbound_experimental_api_enabled,
            outbound_opted_out_notification_methods,
            session: Arc::new(ConnectionSessionState::new()),
        }
    }
}

pub(crate) struct OutboundConnectionState {
    pub(crate) initialized: Arc<AtomicBool>,
    pub(crate) experimental_api_enabled: Arc<AtomicBool>,
    pub(crate) opted_out_notification_methods: Arc<RwLock<HashSet<String>>>,
    pub(crate) writer: mpsc::Sender<QueuedOutgoingMessage>,
    disconnect_sender: Option<CancellationToken>,
    origin: Option<ConnectionOrigin>,
    dropped_best_effort: u64,
    stdio_backpressure_warned: bool,
}

impl OutboundConnectionState {
    pub(crate) fn new(
        writer: mpsc::Sender<QueuedOutgoingMessage>,
        initialized: Arc<AtomicBool>,
        experimental_api_enabled: Arc<AtomicBool>,
        opted_out_notification_methods: Arc<RwLock<HashSet<String>>>,
        disconnect_sender: Option<CancellationToken>,
        origin: Option<ConnectionOrigin>,
    ) -> Self {
        Self {
            initialized,
            experimental_api_enabled,
            opted_out_notification_methods,
            writer,
            disconnect_sender,
            origin,
            dropped_best_effort: 0,
            stdio_backpressure_warned: false,
        }
    }

    fn can_disconnect(&self) -> bool {
        // The local stdio client is the single owner of the app-server
        // process. A temporary stdout burst must apply backpressure instead of
        // tearing down that connection: removing it leaves a live app-server
        // with no client (zombie in multi-transport mode, silent timeouts).
        self.disconnect_sender.is_some() && self.origin != Some(ConnectionOrigin::Stdio)
    }

    fn is_stdio(&self) -> bool {
        self.origin == Some(ConnectionOrigin::Stdio)
    }

    fn note_dropped_best_effort(&mut self, connection_id: ConnectionId, method: &str) {
        self.dropped_best_effort += 1;
        if self.dropped_best_effort == 1 || self.dropped_best_effort.is_multiple_of(100) {
            warn!(
                "dropping best-effort notification for slow connection after outbound queue filled (method={method}, dropped={}): {connection_id:?}",
                self.dropped_best_effort
            );
        }
    }

    fn note_stdio_backpressure(&mut self, connection_id: ConnectionId) {
        if !self.stdio_backpressure_warned {
            self.stdio_backpressure_warned = true;
            warn!(
                "stdio outbound queue transiently full; applying backpressure instead of disconnecting: {connection_id:?}"
            );
        }
    }

    pub(crate) fn request_disconnect(&self) {
        if let Some(disconnect_sender) = &self.disconnect_sender {
            disconnect_sender.cancel();
        }
    }
}

fn should_skip_notification_for_connection(
    connection_state: &OutboundConnectionState,
    message: &OutgoingMessage,
) -> bool {
    let Ok(opted_out_notification_methods) = connection_state.opted_out_notification_methods.read()
    else {
        warn!("failed to read outbound opted-out notifications");
        return false;
    };
    match message {
        OutgoingMessage::AppServerNotification(notification) => {
            if notification.experimental_reason().is_some()
                && !connection_state
                    .experimental_api_enabled
                    .load(Ordering::Acquire)
            {
                return true;
            }
            let method = notification.to_string();
            opted_out_notification_methods.contains(method.as_str())
        }
        _ => false,
    }
}

fn disconnect_connection(
    connections: &mut HashMap<ConnectionId, OutboundConnectionState>,
    connection_id: ConnectionId,
) -> bool {
    if let Some(connection_state) = connections.remove(&connection_id) {
        connection_state.request_disconnect();
        return true;
    }
    false
}

async fn send_message_to_connection(
    connections: &mut HashMap<ConnectionId, OutboundConnectionState>,
    connection_id: ConnectionId,
    message: OutgoingMessage,
    write_complete_tx: Option<tokio::sync::oneshot::Sender<()>>,
) -> bool {
    let Some(connection_state) = connections.get_mut(&connection_id) else {
        warn!("dropping message for disconnected connection: {connection_id:?}");
        return false;
    };
    let message = filter_outgoing_message_for_connection(connection_state, message);
    if should_skip_notification_for_connection(connection_state, &message) {
        return false;
    }

    let is_best_effort = is_best_effort_notification(&message);

    let writer = connection_state.writer.clone();
    let can_disconnect = connection_state.can_disconnect();
    let is_stdio = connection_state.is_stdio();
    let queued_message = QueuedOutgoingMessage {
        message,
        write_complete_tx,
    };
    let mut should_disconnect = false;
    if can_disconnect {
        match writer.try_send(queued_message) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(queued_message)) => {
                if is_best_effort {
                    connection_state.note_dropped_best_effort(
                        connection_id,
                        &notification_method(&queued_message.message),
                    );
                } else {
                    warn!(
                        "disconnecting slow connection after outbound queue filled: {connection_id:?}"
                    );
                    should_disconnect = true;
                }
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                should_disconnect = true;
            }
        }
    } else if is_stdio {
        match writer.try_send(queued_message) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(queued_message)) => {
                if is_best_effort {
                    connection_state
                        .note_dropped_best_effort(
                            connection_id,
                            &notification_method(&queued_message.message),
                        );
                } else {
                    // Lossless notifications, responses, errors and server
                    // requests must reach the local client. Wait for the
                    // bounded queue to drain, then give up only on sustained
                    // backpressure so the Host supervisor can restart the
                    // process tree instead of leaving a live zombie backend.
                    connection_state.note_stdio_backpressure(connection_id);
                    match tokio::time::timeout(
                        STDIO_BACKPRESSURE_TIMEOUT,
                        writer.send(queued_message),
                    )
                    .await
                    {
                        Ok(Ok(())) => {}
                        Ok(Err(_)) => should_disconnect = true,
                        Err(_) => {
                            warn!(
                                "stdio outbound backpressure persisted for {:?}; disconnecting: {connection_id:?}",
                                STDIO_BACKPRESSURE_TIMEOUT
                            );
                            should_disconnect = true;
                        }
                    }
                }
            }
            Err(mpsc::error::TrySendError::Closed(_)) => {
                should_disconnect = true;
            }
        }
    } else if writer.send(queued_message).await.is_err() {
        should_disconnect = true;
    }
    if should_disconnect {
        disconnect_connection(connections, connection_id)
    } else {
        false
    }
}

fn notification_method(message: &OutgoingMessage) -> String {
    match message {
        OutgoingMessage::AppServerNotification(notification) => notification.to_string(),
        _ => String::new(),
    }
}

fn filter_outgoing_message_for_connection(
    connection_state: &OutboundConnectionState,
    message: OutgoingMessage,
) -> OutgoingMessage {
    let experimental_api_enabled = connection_state
        .experimental_api_enabled
        .load(Ordering::Acquire);
    match message {
        OutgoingMessage::Request(ServerRequest::CommandExecutionRequestApproval {
            request_id,
            mut params,
        }) => {
            if !experimental_api_enabled {
                params.strip_experimental_fields();
            }
            OutgoingMessage::Request(ServerRequest::CommandExecutionRequestApproval {
                request_id,
                params,
            })
        }
        _ => message,
    }
}

pub(crate) async fn route_outgoing_envelope(
    connections: &mut HashMap<ConnectionId, OutboundConnectionState>,
    envelope: OutgoingEnvelope,
) {
    match envelope {
        OutgoingEnvelope::ToConnection {
            connection_id,
            message,
            write_complete_tx,
        } => {
            let _ =
                send_message_to_connection(connections, connection_id, message, write_complete_tx)
                    .await;
        }
        OutgoingEnvelope::Broadcast { message } => {
            let target_connections: Vec<ConnectionId> = connections
                .iter()
                .filter_map(|(connection_id, connection_state)| {
                    if connection_state.initialized.load(Ordering::Acquire)
                        && !should_skip_notification_for_connection(connection_state, &message)
                    {
                        Some(*connection_id)
                    } else {
                        None
                    }
                })
                .collect();

            for connection_id in target_connections {
                let _ = send_message_to_connection(
                    connections,
                    connection_id,
                    message.clone(),
                    /*write_complete_tx*/ None,
                )
                .await;
            }
        }
    }
}

#[cfg(test)]
#[path = "transport_tests.rs"]
mod tests;

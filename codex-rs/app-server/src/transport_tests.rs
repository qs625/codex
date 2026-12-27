use super::*;
use app_server_protocol::ConfigWarningNotification;
use app_server_protocol::RequestId;
use app_server_protocol::ServerNotification;
use app_server_protocol::ThreadGoal;
use app_server_protocol::ThreadGoalStatus;
use app_server_protocol::ThreadGoalUpdatedNotification;
use utils_absolute_path::AbsolutePathBuf;
use pretty_assertions::assert_eq;
use serde_json::json;
use tokio::time::Duration;
use tokio::time::timeout;

fn absolute_path(path: &str) -> AbsolutePathBuf {
    AbsolutePathBuf::from_absolute_path(path).expect("absolute path")
}

fn thread_goal_updated_notification() -> ServerNotification {
    ServerNotification::ThreadGoalUpdated(ThreadGoalUpdatedNotification {
        thread_id: "thread-1".to_string(),
        turn_id: None,
        goal: ThreadGoal {
            thread_id: "thread-1".to_string(),
            objective: "ship goal mode".to_string(),
            status: ThreadGoalStatus::Active,
            token_budget: None,
            tokens_used: 0,
            time_used_seconds: 0,
            created_at: 1,
            updated_at: 1,
        },
    })
}

fn config_warning_message(summary: &str) -> OutgoingMessage {
    OutgoingMessage::AppServerNotification(ServerNotification::ConfigWarning(
        ConfigWarningNotification {
            summary: summary.to_string(),
            details: None,
            path: None,
            range: None,
        },
    ))
}

fn agent_message_delta_notification(text: &str) -> OutgoingMessage {
    OutgoingMessage::AppServerNotification(ServerNotification::AgentMessageDelta(
        app_server_protocol::AgentMessageDeltaNotification {
            thread_id: "thread-1".to_string(),
            turn_id: "turn-1".to_string(),
            item_id: "item-1".to_string(),
            delta: text.to_string(),
        },
    ))
}

fn command_execution_request_approval_message() -> OutgoingMessage {
    OutgoingMessage::Request(ServerRequest::CommandExecutionRequestApproval {
        request_id: RequestId::Integer(1),
        params: app_server_protocol::CommandExecutionRequestApprovalParams {
            thread_id: "thr_123".to_string(),
            turn_id: "turn_123".to_string(),
            item_id: "call_123".to_string(),
            started_at_ms: 0,
            approval_id: None,
            reason: Some("Need extra read access".to_string()),
            network_approval_context: None,
            command: Some("cat file".to_string()),
            cwd: Some(absolute_path("/tmp")),
            command_actions: None,
            additional_permissions: Some(app_server_protocol::AdditionalPermissionProfile {
                network: None,
                file_system: Some(app_server_protocol::AdditionalFileSystemPermissions {
                    read: Some(vec![absolute_path("/tmp/allowed")]),
                    write: None,
                    glob_scan_max_depth: None,
                    entries: None,
                }),
            }),
            proposed_execpolicy_amendment: None,
            proposed_network_policy_amendments: None,
            available_decisions: None,
        },
    })
}

fn connection_state(
    writer_tx: mpsc::Sender<QueuedOutgoingMessage>,
    initialized: bool,
    experimental_capable: bool,
    opted_out_notification_methods: HashSet<String>,
    disconnect_sender: Option<CancellationToken>,
) -> OutboundConnectionState {
    connection_state_with_origin(
        writer_tx,
        initialized,
        experimental_capable,
        opted_out_notification_methods,
        disconnect_sender,
        /*origin*/ None,
    )
}

fn connection_state_with_origin(
    writer_tx: mpsc::Sender<QueuedOutgoingMessage>,
    initialized: bool,
    experimental_capable: bool,
    opted_out_notification_methods: HashSet<String>,
    disconnect_sender: Option<CancellationToken>,
    origin: Option<ConnectionOrigin>,
) -> OutboundConnectionState {
    OutboundConnectionState::new(
        writer_tx,
        Arc::new(AtomicBool::new(initialized)),
        Arc::new(AtomicBool::new(experimental_capable)),
        Arc::new(RwLock::new(opted_out_notification_methods)),
        disconnect_sender,
        origin,
    )
}

fn initialized_connection_state(
    writer_tx: mpsc::Sender<QueuedOutgoingMessage>,
    experimental_capable: bool,
    opted_out_notification_methods: HashSet<String>,
) -> OutboundConnectionState {
    connection_state(
        writer_tx,
        /*initialized*/ true,
        experimental_capable,
        opted_out_notification_methods,
        /*disconnect_sender*/ None,
    )
}

async fn route_to_connection(
    connections: &mut HashMap<ConnectionId, OutboundConnectionState>,
    connection_id: ConnectionId,
    message: OutgoingMessage,
) {
    route_outgoing_envelope(
        connections,
        OutgoingEnvelope::ToConnection {
            connection_id,
            message,
            write_complete_tx: None,
        },
    )
    .await;
}

#[tokio::test]
async fn broadcast_notifications_reach_initialized_connections_only() {
    let initialized_connection_id = ConnectionId(1);
    let uninitialized_connection_id = ConnectionId(2);
    let (initialized_tx, mut initialized_rx) = mpsc::channel(1);
    let (uninitialized_tx, mut uninitialized_rx) = mpsc::channel(1);

    let mut connections = HashMap::new();
    connections.insert(
        initialized_connection_id,
        connection_state(
            initialized_tx,
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            /*disconnect_sender*/ None,
        ),
    );
    connections.insert(
        uninitialized_connection_id,
        connection_state(
            uninitialized_tx,
            /*initialized*/ false,
            /*experimental_capable*/ true,
            HashSet::new(),
            /*disconnect_sender*/ None,
        ),
    );

    route_outgoing_envelope(
        &mut connections,
        OutgoingEnvelope::Broadcast {
            message: OutgoingMessage::AppServerNotification(thread_goal_updated_notification()),
        },
    )
    .await;

    let message = initialized_rx
        .recv()
        .await
        .expect("initialized connection should receive broadcast notification");
    assert!(matches!(
        message.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ThreadGoalUpdated(_))
    ));
    assert!(
        uninitialized_rx.try_recv().is_err(),
        "uninitialized connection should not receive broadcast notification"
    );
}

#[tokio::test]
async fn to_connection_notification_respects_opt_out_filters() {
    let connection_id = ConnectionId(7);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);
    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ true,
            HashSet::from(["configWarning".to_string()]),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        config_warning_message("task_started"),
    )
    .await;

    assert!(
        writer_rx.try_recv().is_err(),
        "opted-out notification should be dropped"
    );
}

#[tokio::test]
async fn to_connection_notifications_are_dropped_for_opted_out_clients() {
    let connection_id = ConnectionId(10);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ true,
            HashSet::from(["configWarning".to_string()]),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        config_warning_message("task_started"),
    )
    .await;

    assert!(
        writer_rx.try_recv().is_err(),
        "opted-out notifications should not reach clients"
    );
}

#[tokio::test]
async fn to_connection_notifications_are_preserved_for_non_opted_out_clients() {
    let connection_id = ConnectionId(11);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ true,
            HashSet::new(),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        config_warning_message("task_started"),
    )
    .await;

    let message = writer_rx
        .recv()
        .await
        .expect("notification should reach non-opted-out clients");
    assert!(matches!(
        message.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ConfigWarning(
            ConfigWarningNotification { summary, .. }
        )) if summary == "task_started"
    ));
}

#[tokio::test]
async fn experimental_notifications_are_dropped_without_capability() {
    let connection_id = ConnectionId(12);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ false,
            HashSet::new(),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        OutgoingMessage::AppServerNotification(thread_goal_updated_notification()),
    )
    .await;

    assert!(
        writer_rx.try_recv().is_err(),
        "experimental notifications should not reach clients without capability"
    );
}

#[tokio::test]
async fn experimental_notifications_are_preserved_with_capability() {
    let connection_id = ConnectionId(13);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ true,
            HashSet::new(),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        OutgoingMessage::AppServerNotification(thread_goal_updated_notification()),
    )
    .await;

    let message = writer_rx
        .recv()
        .await
        .expect("experimental notification should reach opted-in client");
    assert!(matches!(
        message.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ThreadGoalUpdated(_))
    ));
}

#[tokio::test]
async fn command_execution_request_approval_strips_additional_permissions_without_capability() {
    let connection_id = ConnectionId(8);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ false,
            HashSet::new(),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        command_execution_request_approval_message(),
    )
    .await;

    let message = writer_rx
        .recv()
        .await
        .expect("request should be delivered to the connection");
    let json = serde_json::to_value(message.message).expect("request should serialize");
    assert_eq!(json["params"].get("additionalPermissions"), None);
}

#[tokio::test]
async fn command_execution_request_approval_keeps_additional_permissions_with_capability() {
    let connection_id = ConnectionId(9);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ true,
            HashSet::new(),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        command_execution_request_approval_message(),
    )
    .await;

    let message = writer_rx
        .recv()
        .await
        .expect("request should be delivered to the connection");
    let json = serde_json::to_value(message.message).expect("request should serialize");
    let allowed_path = absolute_path("/tmp/allowed").to_string_lossy().into_owned();
    assert_eq!(
        json["params"]["additionalPermissions"],
        json!({
            "network": null,
            "fileSystem": {
                "read": [allowed_path],
            "write": null,
            },
        })
    );
}

#[tokio::test]
async fn broadcast_does_not_block_on_slow_connection() {
    let fast_connection_id = ConnectionId(1);
    let slow_connection_id = ConnectionId(2);

    let (fast_writer_tx, mut fast_writer_rx) = mpsc::channel(1);
    let (slow_writer_tx, mut slow_writer_rx) = mpsc::channel(1);
    let fast_disconnect_token = CancellationToken::new();
    let slow_disconnect_token = CancellationToken::new();

    let mut connections = HashMap::new();
    connections.insert(
        fast_connection_id,
        connection_state(
            fast_writer_tx,
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            Some(fast_disconnect_token.clone()),
        ),
    );
    connections.insert(
        slow_connection_id,
        connection_state(
            slow_writer_tx.clone(),
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            Some(slow_disconnect_token.clone()),
        ),
    );

    let queued_message = agent_message_delta_notification("already-buffered");
    slow_writer_tx
        .try_send(QueuedOutgoingMessage::new(queued_message))
        .expect("channel should have room");

    let broadcast_message = agent_message_delta_notification("test");
    timeout(
        Duration::from_millis(100),
        route_outgoing_envelope(
            &mut connections,
            OutgoingEnvelope::Broadcast {
                message: broadcast_message,
            },
        ),
    )
    .await
    .expect("broadcast should return even when one connection is slow");
    assert!(!connections.contains_key(&slow_connection_id));
    assert!(slow_disconnect_token.is_cancelled());
    assert!(!fast_disconnect_token.is_cancelled());
    let fast_message = fast_writer_rx
        .try_recv()
        .expect("fast connection should receive the broadcast notification");
    assert!(matches!(
        fast_message.message,
        OutgoingMessage::AppServerNotification(ServerNotification::AgentMessageDelta(
            app_server_protocol::AgentMessageDeltaNotification { delta, .. }
        )) if delta == "test"
    ));

    let slow_message = slow_writer_rx
        .try_recv()
        .expect("slow connection should retain its original buffered message");
    assert!(matches!(
        slow_message.message,
        OutgoingMessage::AppServerNotification(ServerNotification::AgentMessageDelta(
            app_server_protocol::AgentMessageDeltaNotification { delta, .. }
        )) if delta == "already-buffered"
    ));
}

#[tokio::test]
async fn to_connection_without_disconnect_waits_when_writer_queue_is_full() {
    let connection_id = ConnectionId(3);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);
    writer_tx
        .send(QueuedOutgoingMessage::new(config_warning_message("queued")))
        .await
        .expect("channel should accept the first queued message");

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        initialized_connection_state(
            writer_tx,
            /*experimental_capable*/ true,
            HashSet::new(),
        ),
    );

    let route_task = tokio::spawn(async move {
        route_outgoing_envelope(
            &mut connections,
            OutgoingEnvelope::ToConnection {
                connection_id,
                message: config_warning_message("second"),
                write_complete_tx: None,
            },
        )
        .await
    });

    let first = timeout(Duration::from_millis(100), writer_rx.recv())
        .await
        .expect("first queued message should be readable")
        .expect("first queued message should exist");
    timeout(Duration::from_millis(100), route_task)
        .await
        .expect("routing should finish after the first queued message is drained")
        .expect("routing task should succeed");

    assert!(matches!(
        first.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ConfigWarning(
            ConfigWarningNotification { summary, .. }
        )) if summary == "queued"
    ));
    let second = writer_rx
        .try_recv()
        .expect("second notification should be delivered once the queue has room");
    assert!(matches!(
        second.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ConfigWarning(
            ConfigWarningNotification { summary, .. }
        )) if summary == "second"
    ));
}

#[tokio::test]
async fn to_connection_disconnects_when_disconnectable_writer_queue_is_full_for_lossless_message() {
    let connection_id = ConnectionId(4);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);
    writer_tx
        .send(QueuedOutgoingMessage::new(agent_message_delta_notification("queued")))
        .await
        .expect("channel should accept the first queued message");
    let disconnect_token = CancellationToken::new();

    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        connection_state(
            writer_tx,
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            Some(disconnect_token.clone()),
        ),
    );

    timeout(
        Duration::from_millis(100),
        route_to_connection(
            &mut connections,
            connection_id,
            agent_message_delta_notification("second"),
        ),
    )
    .await
    .expect("routing should not block when a disconnectable writer queue is full");

    assert!(disconnect_token.is_cancelled());
    assert!(!connections.contains_key(&connection_id));
    let queued = writer_rx
        .try_recv()
        .expect("the previously queued message should remain buffered");
    assert!(matches!(
        queued.message,
        OutgoingMessage::AppServerNotification(ServerNotification::AgentMessageDelta(
            app_server_protocol::AgentMessageDeltaNotification { delta, .. }
        )) if delta == "queued"
    ));
}

#[tokio::test]
async fn to_connection_drops_best_effort_notification_when_disconnectable_writer_queue_is_full() {
    let connection_id = ConnectionId(5);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);
    writer_tx
        .send(QueuedOutgoingMessage::new(config_warning_message("queued")))
        .await
        .expect("channel should accept the first queued message");
    let disconnect_token = CancellationToken::new();
    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        connection_state(
            writer_tx,
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            Some(disconnect_token.clone()),
        ),
    );

    timeout(
        Duration::from_millis(100),
        route_to_connection(
            &mut connections,
            connection_id,
            config_warning_message("dropped"),
        ),
    )
    .await
    .expect("dropping a best-effort notification must not block on a slow writer");

    assert!(connections.contains_key(&connection_id));
    assert!(!disconnect_token.is_cancelled());
    let queued = writer_rx.try_recv().expect("queued message");
    assert!(matches!(
        queued.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ConfigWarning(
            ConfigWarningNotification { summary, .. }
        )) if summary == "queued"
    ));
    assert!(writer_rx.try_recv().is_err());
}

#[tokio::test]
async fn stdio_drops_best_effort_notification_when_writer_queue_is_full() {
    let connection_id = ConnectionId(20);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);
    writer_tx
        .send(QueuedOutgoingMessage::new(config_warning_message("queued")))
        .await
        .expect("channel should accept the first queued message");
    let disconnect_token = CancellationToken::new();
    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        connection_state_with_origin(
            writer_tx,
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            Some(disconnect_token.clone()),
            Some(ConnectionOrigin::Stdio),
        ),
    );

    timeout(
        Duration::from_millis(100),
        route_to_connection(
            &mut connections,
            connection_id,
            config_warning_message("dropped"),
        ),
    )
    .await
    .expect("dropping a best-effort notification must not block on a slow stdio writer");

    assert!(connections.contains_key(&connection_id));
    assert!(!disconnect_token.is_cancelled());
    let queued = writer_rx.try_recv().expect("queued message");
    assert!(matches!(
        queued.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ConfigWarning(
            ConfigWarningNotification { summary, .. }
        )) if summary == "queued"
    ));
    assert!(writer_rx.try_recv().is_err(), "best-effort message should be dropped");
}

#[tokio::test]
async fn stdio_waits_for_a_lossless_notification_instead_of_disconnecting() {
    let connection_id = ConnectionId(21);
    let (writer_tx, mut writer_rx) = mpsc::channel(1);
    writer_tx
        .send(QueuedOutgoingMessage::new(config_warning_message("queued")))
        .await
        .expect("channel should accept the first queued message");
    let disconnect_token = CancellationToken::new();
    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        connection_state_with_origin(
            writer_tx,
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            Some(disconnect_token.clone()),
            Some(ConnectionOrigin::Stdio),
        ),
    );

    let route_disconnect_token = disconnect_token.clone();
    let route_task = tokio::spawn(async move {
        route_to_connection(
            &mut connections,
            connection_id,
            agent_message_delta_notification("hello"),
        )
        .await;
        connections
    });
    let first = timeout(Duration::from_millis(100), writer_rx.recv())
        .await
        .expect("first queued message should be readable")
        .expect("first queued message should exist");
    let connections = timeout(Duration::from_millis(100), route_task)
        .await
        .expect("routing should finish after the writer drains")
        .expect("routing task should succeed");
    assert!(connections.contains_key(&connection_id));
    assert!(!route_disconnect_token.is_cancelled());
    assert!(matches!(
        first.message,
        OutgoingMessage::AppServerNotification(ServerNotification::ConfigWarning(
            ConfigWarningNotification { summary, .. }
        )) if summary == "queued"
    ));
    let second = writer_rx
        .try_recv()
        .expect("lossless notification should be delivered once the queue has room");
    assert!(matches!(
        second.message,
        OutgoingMessage::AppServerNotification(ServerNotification::AgentMessageDelta(
            app_server_protocol::AgentMessageDeltaNotification { delta, .. }
        )) if delta == "hello"
    ));
}

#[tokio::test(start_paused = true)]
async fn stdio_disconnects_after_sustained_lossless_backpressure() {
    let connection_id = ConnectionId(22);
    let (writer_tx, _writer_rx) = mpsc::channel(1);
    writer_tx
        .send(QueuedOutgoingMessage::new(config_warning_message("queued")))
        .await
        .expect("channel should accept the first queued message");
    let disconnect_token = CancellationToken::new();
    let mut connections = HashMap::new();
    connections.insert(
        connection_id,
        connection_state_with_origin(
            writer_tx,
            /*initialized*/ true,
            /*experimental_capable*/ true,
            HashSet::new(),
            Some(disconnect_token.clone()),
            Some(ConnectionOrigin::Stdio),
        ),
    );

    route_to_connection(
        &mut connections,
        connection_id,
        agent_message_delta_notification("stalled"),
    )
    .await;

    assert!(disconnect_token.is_cancelled());
    assert!(!connections.contains_key(&connection_id));
}

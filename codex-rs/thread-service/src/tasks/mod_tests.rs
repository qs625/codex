use super::emit_turn_memory_metric;
use super::emit_turn_network_proxy_metric;
use crate::session::tests::make_session_and_context_with_rx;
use crate::session::turn_context::TurnContext;
use crate::tasks::SessionTask;
use crate::tasks::SessionTaskContext;
use crate::tasks::TaskKind;
use protocol::user_input::UserInput;
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;
use otel::MetricsClient;
use otel::MetricsConfig;
use otel::SessionTelemetry;
use metrics_api::TURN_MEMORY_METRIC;
use metrics_api::TURN_NETWORK_PROXY_METRIC;
use opentelemetry::KeyValue;
use opentelemetry_sdk::metrics::InMemoryMetricExporter;
use opentelemetry_sdk::metrics::data::AggregatedMetrics;
use opentelemetry_sdk::metrics::data::Metric;
use opentelemetry_sdk::metrics::data::MetricData;
use opentelemetry_sdk::metrics::data::ResourceMetrics;
use pretty_assertions::assert_eq;
use protocol::ThreadId;
use protocol::protocol::SessionSource;
use std::collections::BTreeMap;

fn test_session_telemetry() -> SessionTelemetry {
    let exporter = InMemoryMetricExporter::default();
    let metrics = MetricsClient::new(
        MetricsConfig::in_memory("test", "codex-core", env!("CARGO_PKG_VERSION"), exporter)
            .with_runtime_reader(),
    )
    .expect("in-memory metrics client");
    SessionTelemetry::new(
        ThreadId::new(),
        "gpt-5.4",
        "gpt-5.4",
        /*account_id*/ None,
        /*account_email*/ None,
        /*auth_mode*/ None,
        "test_originator".to_string(),
        /*log_user_prompts*/ false,
        "tty".to_string(),
        SessionSource::Cli,
    )
    .with_metrics_without_metadata_tags(metrics)
}

fn find_metric<'a>(resource_metrics: &'a ResourceMetrics, name: &str) -> &'a Metric {
    for scope_metrics in resource_metrics.scope_metrics() {
        for metric in scope_metrics.metrics() {
            if metric.name() == name {
                return metric;
            }
        }
    }
    panic!("metric {name} missing");
}

fn attributes_to_map<'a>(
    attributes: impl Iterator<Item = &'a KeyValue>,
) -> BTreeMap<String, String> {
    attributes
        .map(|kv| (kv.key.as_str().to_string(), kv.value.as_str().to_string()))
        .collect()
}

fn metric_point(resource_metrics: &ResourceMetrics, name: &str) -> (BTreeMap<String, String>, u64) {
    let metric = find_metric(resource_metrics, name);
    match metric.data() {
        AggregatedMetrics::U64(data) => match data {
            MetricData::Sum(sum) => {
                let points: Vec<_> = sum.data_points().collect();
                assert_eq!(points.len(), 1);
                let point = points[0];
                (attributes_to_map(point.attributes()), point.value())
            }
            _ => panic!("unexpected counter aggregation"),
        },
        _ => panic!("unexpected counter data type"),
    }
}

#[test]
fn emit_turn_network_proxy_metric_records_active_turn() {
    let session_telemetry = test_session_telemetry();

    emit_turn_network_proxy_metric(
        &session_telemetry,
        /*network_proxy_active*/ true,
        ("tmp_mem_enabled", "true"),
    );

    let snapshot = session_telemetry
        .snapshot_metrics()
        .expect("runtime metrics snapshot");
    let (attrs, value) = metric_point(&snapshot, TURN_NETWORK_PROXY_METRIC);

    assert_eq!(value, 1);
    assert_eq!(
        attrs,
        BTreeMap::from([
            ("active".to_string(), "true".to_string()),
            ("tmp_mem_enabled".to_string(), "true".to_string()),
        ])
    );
}

#[test]
fn emit_turn_network_proxy_metric_records_inactive_turn() {
    let session_telemetry = test_session_telemetry();

    emit_turn_network_proxy_metric(
        &session_telemetry,
        /*network_proxy_active*/ false,
        ("tmp_mem_enabled", "false"),
    );

    let snapshot = session_telemetry
        .snapshot_metrics()
        .expect("runtime metrics snapshot");
    let (attrs, value) = metric_point(&snapshot, TURN_NETWORK_PROXY_METRIC);

    assert_eq!(value, 1);
    assert_eq!(
        attrs,
        BTreeMap::from([
            ("active".to_string(), "false".to_string()),
            ("tmp_mem_enabled".to_string(), "false".to_string()),
        ])
    );
}

#[test]
fn emit_turn_memory_metric_records_read_allowed_with_citations() {
    let session_telemetry = test_session_telemetry();

    emit_turn_memory_metric(
        &session_telemetry,
        /*feature_enabled*/ true,
        /*config_enabled*/ true,
        /*has_citations*/ true,
    );

    let snapshot = session_telemetry
        .snapshot_metrics()
        .expect("runtime metrics snapshot");
    let (attrs, value) = metric_point(&snapshot, TURN_MEMORY_METRIC);

    assert_eq!(value, 1);
    assert_eq!(
        attrs,
        BTreeMap::from([
            ("config_use_memories".to_string(), "true".to_string()),
            ("feature_enabled".to_string(), "true".to_string()),
            ("has_citations".to_string(), "true".to_string()),
            ("read_allowed".to_string(), "true".to_string()),
        ])
    );
}

#[test]
fn emit_turn_memory_metric_records_config_disabled_without_citations() {
    let session_telemetry = test_session_telemetry();

    emit_turn_memory_metric(
        &session_telemetry,
        /*feature_enabled*/ true,
        /*config_enabled*/ false,
        /*has_citations*/ false,
    );

    let snapshot = session_telemetry
        .snapshot_metrics()
        .expect("runtime metrics snapshot");
    let (attrs, value) = metric_point(&snapshot, TURN_MEMORY_METRIC);

    assert_eq!(value, 1);
    assert_eq!(
        attrs,
        BTreeMap::from([
            ("config_use_memories".to_string(), "false".to_string()),
            ("feature_enabled".to_string(), "true".to_string()),
            ("has_citations".to_string(), "false".to_string()),
            ("read_allowed".to_string(), "false".to_string()),
        ])
    );
}

/// The completion signal must be stateful: once the task body finished, an
/// abort that starts waiting afterwards resolves immediately instead of
/// sleeping the full grace period. A bare `Notify` loses this wakeup (it keeps
/// no permit), which is what produced the spurious "didn't complete gracefully
/// after 100ms" warning on the restart path.
#[tokio::test]
async fn completion_signal_retains_fact_for_late_abort() {
    let (done_tx, mut done_rx) = tokio::sync::oneshot::channel::<()>();
    done_tx.send(()).unwrap();
    // The send happened before anyone awaited the receiver; a `Notify` here
    // would stay pending. The stateful signal resolves immediately.
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut done_rx)
            .await
            .is_ok(),
        "completion must be observable after the fact, not only when awaited concurrently"
    );
}

struct InstantFinishTask;
impl SessionTask for InstantFinishTask {
    fn kind(&self) -> TaskKind {
        TaskKind::Regular
    }
    fn span_name(&self) -> &'static str {
        "test.instant_finish"
    }
    async fn run(
        self: Arc<Self>,
        _session: Arc<SessionTaskContext>,
        _ctx: Arc<TurnContext>,
        _input: Vec<UserInput>,
        _token: CancellationToken,
    ) -> Option<String> {
        Some("done".to_string())
    }
}

/// `handle_task_abort` must observe a completion that already fired before it
/// starts waiting, instead of sleeping the full grace period. This is the exact
/// restart-path race: the task body sends completion (it skips
/// `on_task_finished` when cancelled) while the abort is still setting up its
/// wait. With a `Notify` the wakeup is lost and the abort warns after 100ms.
#[tokio::test]
async fn handle_task_abort_observes_already_fired_completion() {
    let (session, context, _rx) = make_session_and_context_with_rx().await;
    // Build a running task whose completion signal already fired.
    let (done_tx, done_rx) = tokio::sync::oneshot::channel::<()>();
    done_tx.send(()).unwrap();
    let (handle, _abort_guard) = {
        let handle = tokio::spawn(async {});
        (tokio_util::task::AbortOnDropHandle::new(handle), ())
    };
    let task = crate::state::RunningTask {
        code_mode_admission: Arc::new(Default::default()),
        code_mode_tracker: None,
        done: done_rx,
        kind: TaskKind::Regular,
        records_turn_token_usage_on_span: false,
        task: Arc::new(InstantFinishTask),
        cancellation_token: CancellationToken::new(),
        handle,
        shutdown_settlement: crate::tasks::ShutdownTaskSettlement::Execution,
        turn_context: context,
        turn_extension_data: Arc::new(extension_api::ExtensionData::new("test")),
        _timer: None,
    };
    let started = std::time::Instant::now();
    session
        .handle_task_abort(task, protocol::protocol::TurnAbortReason::Interrupted)
        .await;
    assert!(
        started.elapsed() < Duration::from_millis(90),
        "an already-fired completion must resolve immediately, not wait the 100ms grace: {:?}",
        started.elapsed()
    );
}

/// A concurrent abort must not interleave between `start_task` draining
/// pending input and installing the task: it must wait for the scheduler lock
/// held across that install, so the pending input is admitted into the turn
/// and the abort observes the task instead of silently dropping the input.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn abort_waits_for_task_install_and_does_not_drop_drained_pending_input() {
    use crate::session::session::UnlockedTurnBuildHook;
    use crate::session::tests::NeverEndingTask;
    use protocol::protocol::EventMsg;
    use protocol::protocol::TurnAbortReason;

    let (session, turn_context, rx) = make_session_and_context_with_rx().await;
    let pending = crate::PendingInputItem::from(crate::session::tests::user_message(
        "queued before start",
    ));
    session
        .idle_pending_input
        .lock()
        .await
        .push(pending.clone());
    let entered = Arc::new(tokio::sync::Semaphore::new(0));
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    *session.start_task_after_lock_hook.lock().await = Some(Arc::new(UnlockedTurnBuildHook {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    }));

    let start_session = Arc::clone(&session);
    let start_turn = Arc::clone(&turn_context);
    let start = tokio::spawn(async move {
        start_session
            .start_task(
                start_turn,
                Vec::new(),
                NeverEndingTask {
                    kind: TaskKind::Regular,
                    listen_to_cancellation_token: true,
                },
            )
            .await;
    });
    entered
        .acquire()
        .await
        .expect("start_task should reach the after-lock hook")
        .forget();

    let abort_session = Arc::clone(&session);
    let mut abort = tokio::spawn(async move {
        abort_session.abort_all_tasks(TurnAbortReason::Cancelled).await;
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(50), &mut abort)
            .await
            .is_err(),
        "an abort must wait for the scheduler lock held by the in-flight task install"
    );
    release.add_permits(1);
    start.await.expect("start task");
    abort.await.expect("abort task");

    let mut aborted_turn = None;
    while let Ok(event) = rx.try_recv() {
        if let EventMsg::TurnAborted(event) = event.msg {
            aborted_turn = event.turn_id;
        }
    }
    assert_eq!(
        aborted_turn.as_deref(),
        Some(turn_context.sub_id.as_str()),
        "the abort must observe the installed task rather than an empty ActiveTurn"
    );
    assert!(session.active_turn.lock().await.is_none());
    assert!(
        session.idle_pending_input.lock().await.is_empty(),
        "the drained pending input must not be left behind in the idle queue"
    );
}

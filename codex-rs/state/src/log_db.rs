//! Tracing log export into the local SQLite log database.
//!
//! This module provides a `tracing_subscriber::Layer` that captures events,
//! formats each one into a `LogEntry`, and sends entries to a bounded background
//! queue. The background task inserts into the dedicated `logs` SQLite database
//! in batches to keep logging overhead low.
//!
//! ## Usage
//!
//! ```no_run
//! use state::log_db;
//! use tracing_subscriber::prelude::*;
//!
//! # async fn example(state_db: state_api::SharedStateDbRuntime) {
//! let layer = log_db::start(state_db);
//! let _ = tracing_subscriber::registry()
//!     .with(layer)
//!     .try_init();
//! # }
//! ```

use std::sync::OnceLock;
use std::sync::atomic::AtomicI64;
use std::sync::atomic::Ordering;
use std::time::Duration;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tracing::Event;
use tracing::field::Field;
use tracing::field::Visit;
use tracing::span::Attributes;
use tracing::span::Id;
use tracing::span::Record;
use tracing_subscriber::Layer;
use tracing_subscriber::field::RecordFields;
use tracing_subscriber::fmt::FormatFields;
use tracing_subscriber::fmt::FormattedFields;
use tracing_subscriber::fmt::format::DefaultFields;
use tracing_subscriber::registry::LookupSpan;
use uuid::Uuid;

use state_api::LogEntry;
use state_api::SharedStateDbRuntime;

const LOG_QUEUE_CAPACITY: usize = 512;
const LOG_BATCH_SIZE: usize = 128;
const LOG_FLUSH_INTERVAL: Duration = Duration::from_secs(2);
/// The failure warning itself is captured by the same log layer, so throttle it
/// to avoid a fail → warn → fail loop flooding the log.
const LOG_INSERT_WARN_INTERVAL_SECS: i64 = 60;
static LAST_LOG_INSERT_WARN_EPOCH_SECS: AtomicI64 = AtomicI64::new(i64::MIN);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct LogSinkQueueConfig {
    pub queue_capacity: usize,
    pub batch_size: usize,
    pub flush_interval: Duration,
}

impl Default for LogSinkQueueConfig {
    fn default() -> Self {
        Self {
            queue_capacity: LOG_QUEUE_CAPACITY,
            batch_size: LOG_BATCH_SIZE,
            flush_interval: LOG_FLUSH_INTERVAL,
        }
    }
}

impl LogSinkQueueConfig {
    fn normalized(self) -> Self {
        Self {
            queue_capacity: self.queue_capacity.max(1),
            batch_size: self.batch_size.max(1),
            flush_interval: if self.flush_interval.is_zero() {
                LOG_FLUSH_INTERVAL
            } else {
                self.flush_interval
            },
        }
    }
}

pub struct LogDbLayer {
    sender: mpsc::Sender<LogDbCommand>,
    process_uuid: String,
}

pub fn start(state_db: SharedStateDbRuntime) -> LogDbLayer {
    LogDbLayer::start(state_db)
}

impl Clone for LogDbLayer {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            process_uuid: self.process_uuid.clone(),
        }
    }
}

impl LogDbLayer {
    pub fn start(state_db: SharedStateDbRuntime) -> Self {
        Self::start_with_config(state_db, LogSinkQueueConfig::default())
    }

    pub(crate) fn start_with_config(
        state_db: SharedStateDbRuntime,
        config: LogSinkQueueConfig,
    ) -> Self {
        let config = config.normalized();
        let (sender, receiver) = mpsc::channel(config.queue_capacity);
        tokio::spawn(run_inserter(state_db, receiver, config));
        Self {
            sender,
            process_uuid: current_process_log_uuid().to_string(),
        }
    }

    pub async fn flush(&self) {
        let (tx, rx) = oneshot::channel();
        if self.sender.send(LogDbCommand::Flush(tx)).await.is_ok() {
            let _ = rx.await;
        }
    }

    fn try_send(&self, entry: LogEntry) {
        let _ = self.sender.try_send(LogDbCommand::Entry(Box::new(entry)));
    }
}

impl<S> Layer<S> for LogDbLayer
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_new_span(
        &self,
        attrs: &Attributes<'_>,
        id: &Id,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut visitor = SpanFieldVisitor::default();
        attrs.record(&mut visitor);

        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanLogContext {
                name: span.metadata().name().to_string(),
                formatted_fields: format_fields(attrs),
                thread_id: visitor.thread_id,
            });
        }
    }

    fn on_record(
        &self,
        id: &Id,
        values: &Record<'_>,
        ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut visitor = SpanFieldVisitor::default();
        values.record(&mut visitor);

        if let Some(span) = ctx.span(id) {
            let mut extensions = span.extensions_mut();
            if let Some(log_context) = extensions.get_mut::<SpanLogContext>() {
                if let Some(thread_id) = visitor.thread_id {
                    log_context.thread_id = Some(thread_id);
                }
                append_fields(&mut log_context.formatted_fields, values);
            } else {
                extensions.insert(SpanLogContext {
                    name: span.metadata().name().to_string(),
                    formatted_fields: format_fields(values),
                    thread_id: visitor.thread_id,
                });
            }
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: tracing_subscriber::layer::Context<'_, S>) {
        let metadata = event.metadata();
        let mut visitor = MessageVisitor::default();
        event.record(&mut visitor);
        let thread_id = visitor
            .thread_id
            .clone()
            .or_else(|| event_thread_id(event, &ctx));
        let feedback_log_body = format_feedback_log_body(event, &ctx);

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_else(|_| Duration::from_secs(0));
        let entry = LogEntry {
            ts: now.as_secs() as i64,
            ts_nanos: now.subsec_nanos() as i64,
            level: metadata.level().as_str().to_string(),
            target: metadata.target().to_string(),
            message: visitor.message,
            feedback_log_body: Some(feedback_log_body),
            thread_id,
            process_uuid: Some(self.process_uuid.clone()),
            module_path: metadata.module_path().map(ToString::to_string),
            file: metadata.file().map(ToString::to_string),
            line: metadata.line().map(|line| line as i64),
        };

        self.try_send(entry);
    }
}

enum LogDbCommand {
    Entry(Box<LogEntry>),
    Flush(oneshot::Sender<()>),
    #[cfg(test)]
    Barrier(oneshot::Sender<()>),
}

#[derive(Debug)]
struct SpanLogContext {
    name: String,
    formatted_fields: String,
    thread_id: Option<String>,
}

macro_rules! forward_visit_to_record_field {
    () => {
        fn record_i64(&mut self, field: &Field, value: i64) {
            self.record_field(field, || value.to_string());
        }

        fn record_u64(&mut self, field: &Field, value: u64) {
            self.record_field(field, || value.to_string());
        }

        fn record_bool(&mut self, field: &Field, value: bool) {
            self.record_field(field, || value.to_string());
        }

        fn record_f64(&mut self, field: &Field, value: f64) {
            self.record_field(field, || value.to_string());
        }

        fn record_str(&mut self, field: &Field, value: &str) {
            self.record_field(field, || value.to_string());
        }

        fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
            self.record_field(field, || value.to_string());
        }

        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            self.record_field(field, || format!("{value:?}"));
        }
    };
}

#[derive(Default)]
struct SpanFieldVisitor {
    thread_id: Option<String>,
}

impl SpanFieldVisitor {
    fn record_field(&mut self, field: &Field, value: impl FnOnce() -> String) {
        if field.name() == "thread_id" && self.thread_id.is_none() {
            self.thread_id = Some(value());
        }
    }
}

impl Visit for SpanFieldVisitor {
    forward_visit_to_record_field!();
}

fn event_thread_id<S>(
    event: &Event<'_>,
    ctx: &tracing_subscriber::layer::Context<'_, S>,
) -> Option<String>
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    let mut thread_id = None;
    if let Some(scope) = ctx.event_scope(event) {
        for span in scope.from_root() {
            let extensions = span.extensions();
            if let Some(log_context) = extensions.get::<SpanLogContext>()
                && log_context.thread_id.is_some()
            {
                thread_id = log_context.thread_id.clone();
            }
        }
    }
    thread_id
}

fn format_feedback_log_body<S>(
    event: &Event<'_>,
    ctx: &tracing_subscriber::layer::Context<'_, S>,
) -> String
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    let mut feedback_log_body = String::new();
    if let Some(scope) = ctx.event_scope(event) {
        for span in scope.from_root() {
            let extensions = span.extensions();
            if let Some(log_context) = extensions.get::<SpanLogContext>() {
                feedback_log_body.push_str(&log_context.name);
                if !log_context.formatted_fields.is_empty() {
                    feedback_log_body.push('{');
                    feedback_log_body.push_str(&log_context.formatted_fields);
                    feedback_log_body.push('}');
                }
            } else {
                feedback_log_body.push_str(span.metadata().name());
            }
            feedback_log_body.push(':');
        }
        if !feedback_log_body.is_empty() {
            feedback_log_body.push(' ');
        }
    }
    feedback_log_body.push_str(&format_fields(event));
    feedback_log_body
}

fn format_fields<R>(fields: R) -> String
where
    R: RecordFields,
{
    let formatter = DefaultFields::default();
    let mut formatted = FormattedFields::<DefaultFields>::new(String::new());
    let _ = formatter.format_fields(formatted.as_writer(), fields);
    formatted.fields
}

fn append_fields(fields: &mut String, values: &Record<'_>) {
    let formatter = DefaultFields::default();
    let mut formatted = FormattedFields::<DefaultFields>::new(std::mem::take(fields));
    let _ = formatter.add_fields(&mut formatted, values);
    *fields = formatted.fields;
}

fn current_process_log_uuid() -> &'static str {
    static PROCESS_LOG_UUID: OnceLock<String> = OnceLock::new();
    PROCESS_LOG_UUID.get_or_init(|| {
        let pid = std::process::id();
        let process_uuid = Uuid::new_v4();
        format!("pid:{pid}:{process_uuid}")
    })
}

async fn run_inserter(
    state_db: SharedStateDbRuntime,
    mut receiver: mpsc::Receiver<LogDbCommand>,
    config: LogSinkQueueConfig,
) {
    let mut buffer = Vec::with_capacity(config.batch_size);
    let mut ticker = tokio::time::interval(config.flush_interval);
    // Consume the immediate startup tick so entries flush after the interval.
    ticker.tick().await;
    loop {
        tokio::select! {
            maybe_command = receiver.recv() => {
                match maybe_command {
                    Some(LogDbCommand::Entry(entry)) => {
                        push_entry(state_db.as_ref(), &mut buffer, config, *entry).await;
                    }
                    Some(LogDbCommand::Flush(reply)) => {
                        flush(state_db.as_ref(), &mut buffer).await;
                        let _ = reply.send(());
                    }
                    #[cfg(test)]
                    Some(LogDbCommand::Barrier(reply)) => {
                        let _ = reply.send(());
                    }
                    None => {
                        flush(state_db.as_ref(), &mut buffer).await;
                        break;
                    }
                }
            }
            _ = ticker.tick() => {
                flush(state_db.as_ref(), &mut buffer).await;
            }
        }
    }
}

/// Buffer one entry and flush as soon as the configured batch size is reached.
///
/// Kept separate from the background loop so the batch trigger can be tested
/// deterministically without timers or a running runtime.
async fn push_entry<D>(
    state_db: &D,
    buffer: &mut Vec<LogEntry>,
    config: LogSinkQueueConfig,
    entry: LogEntry,
) where
    D: state_api::LogStateRuntime + ?Sized,
{
    buffer.push(entry);
    if buffer.len() >= config.batch_size {
        flush(state_db, buffer).await;
    }
}

async fn flush<D>(state_db: &D, buffer: &mut Vec<LogEntry>)
where
    D: state_api::LogStateRuntime + ?Sized,
{
    if buffer.is_empty() {
        return;
    }
    let entries = buffer.split_off(0);
    if let Err(err) = state_db.insert_logs(entries.as_slice()).await {
        // The log DB is best-effort: never fail the process over it, but keep
        // the failure visible instead of dropping logs silently.
        if log_insert_warn_due(current_epoch_secs()) {
            tracing::warn!(
                count = entries.len(),
                "failed to persist log entries: {err}"
            );
        }
    }
}

fn current_epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

/// Rate-limit the insert failure warning: the warning itself is captured by
/// this same layer, so an unthrottled warn would feed itself in a loop.
fn log_insert_warn_due(now_secs: i64) -> bool {
    let last = LAST_LOG_INSERT_WARN_EPOCH_SECS.load(Ordering::Relaxed);
    now_secs.saturating_sub(last) >= LOG_INSERT_WARN_INTERVAL_SECS
        && LAST_LOG_INSERT_WARN_EPOCH_SECS
            .compare_exchange(last, now_secs, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
}

#[derive(Default)]
struct MessageVisitor {
    message: Option<String>,
    thread_id: Option<String>,
}

impl MessageVisitor {
    fn record_field(&mut self, field: &Field, value: impl FnOnce() -> String) {
        match field.name() {
            "message" if self.message.is_none() => self.message = Some(value()),
            "thread_id" if self.thread_id.is_none() => self.thread_id = Some(value()),
            _ => {}
        }
    }
}

impl Visit for MessageVisitor {
    forward_visit_to_record_field!();
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Arc;
    use std::sync::Mutex;

    use crate::StateRuntime;
    use pretty_assertions::assert_eq;
    use tracing_subscriber::filter::Targets;
    use tracing_subscriber::fmt::writer::MakeWriter;
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    use super::*;

    #[test]
    fn log_insert_failure_warning_is_throttled() {
        LAST_LOG_INSERT_WARN_EPOCH_SECS.store(i64::MIN, Ordering::Relaxed);
        assert!(log_insert_warn_due(1_000));
        assert!(!log_insert_warn_due(1_001));
        assert!(!log_insert_warn_due(1_059));
        assert!(log_insert_warn_due(1_060));
    }

    #[derive(Default)]
    struct RecordingLogRuntime {
        inserted: Mutex<Vec<Vec<String>>>,
    }

    impl state_api::LogStateRuntime for RecordingLogRuntime {
        fn insert_logs<'a>(&'a self, entries: &'a [LogEntry]) -> state_api::StateApiFuture<'a, ()> {
            let batch = entries
                .iter()
                .map(|entry| entry.message.clone().unwrap_or_default())
                .collect::<Vec<_>>();
            self.inserted
                .lock()
                .expect("recording mutex poisoned")
                .push(batch);
            Box::pin(async { Ok(()) })
        }
    }

    #[tokio::test]
    async fn batch_size_triggers_flush_without_timers() {
        let runtime = RecordingLogRuntime::default();
        let config = LogSinkQueueConfig {
            queue_capacity: 8,
            batch_size: 2,
            flush_interval: std::time::Duration::from_secs(60),
        };
        let mut buffer = Vec::with_capacity(config.batch_size);

        push_entry(&runtime, &mut buffer, config, test_entry("first-batch-log")).await;
        assert_eq!(buffer.len(), 1);
        assert!(
            runtime
                .inserted
                .lock()
                .expect("recording mutex poisoned")
                .is_empty()
        );

        push_entry(
            &runtime,
            &mut buffer,
            config,
            test_entry("second-batch-log"),
        )
        .await;
        assert!(buffer.is_empty());
        assert_eq!(
            *runtime.inserted.lock().expect("recording mutex poisoned"),
            vec![vec![
                "first-batch-log".to_string(),
                "second-batch-log".to_string()
            ]]
        );
    }

    #[test]
    fn visitors_only_format_unrecorded_supported_fields() {
        struct Probe(std::cell::Cell<usize>);
        impl std::fmt::Debug for Probe {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.set(self.0.get() + 1);
                f.write_str("formatted")
            }
        }
        impl std::fmt::Display for Probe {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                std::fmt::Debug::fmt(self, f)
            }
        }
        impl std::error::Error for Probe {}

        let _guard = tracing_subscriber::registry().set_default();
        let span = tracing::info_span!(
            "visitor-test",
            message = tracing::field::Empty,
            thread_id = tracing::field::Empty,
            ignored = tracing::field::Empty,
        );
        let fields = span.metadata().expect("enabled span").fields();
        let message = fields.field("message").unwrap();
        let thread_id = fields.field("thread_id").unwrap();
        let ignored = fields.field("ignored").unwrap();
        let probe = Probe(std::cell::Cell::new(0));

        let mut visitor = MessageVisitor::default();
        visitor.record_debug(&ignored, &probe);
        visitor.record_error(&ignored, &probe);
        assert_eq!(probe.0.get(), 0);
        visitor.record_debug(&message, &probe);
        visitor.record_debug(&message, &probe);
        visitor.record_error(&message, &probe);
        visitor.record_u64(&thread_id, 42);
        visitor.record_debug(&thread_id, &probe);
        assert_eq!(probe.0.get(), 1);
        assert_eq!(visitor.message.as_deref(), Some("formatted"));
        assert_eq!(visitor.thread_id.as_deref(), Some("42"));

        let mut visitor = SpanFieldVisitor::default();
        visitor.record_debug(&message, &probe);
        visitor.record_error(&ignored, &probe);
        assert_eq!(probe.0.get(), 1);
        visitor.record_error(&thread_id, &probe);
        visitor.record_debug(&thread_id, &probe);
        visitor.record_str(&thread_id, "later");
        assert_eq!(probe.0.get(), 2);
        assert_eq!(visitor.thread_id.as_deref(), Some("formatted"));

        let mut visitor = MessageVisitor::default();
        visitor.record_str(&message, "literal");
        visitor.record_i64(&message, -1);
        visitor.record_bool(&thread_id, true);
        visitor.record_f64(&thread_id, 2.5);
        assert_eq!(visitor.message.as_deref(), Some("literal"));
        assert_eq!(visitor.thread_id.as_deref(), Some("true"));
    }

    fn temp_codex_home() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("codex-state-log-db-{}", Uuid::new_v4()))
    }

    async fn wait_for_log_count(runtime: &StateRuntime, expected: usize) -> Vec<crate::LogRow> {
        // Generous upper bound only to fail fast on a real hang; progress is
        // observed by polling, so this is not a timing assumption.
        let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            let rows = runtime
                .query_logs(&crate::LogQuery::default())
                .await
                .expect("query logs");
            if rows.len() == expected {
                return rows;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "timed out waiting for {expected} logs; saw {}",
                rows.len()
            );
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    fn test_entry(message: &str) -> LogEntry {
        LogEntry {
            ts: 1,
            ts_nanos: 2,
            level: "INFO".to_string(),
            target: "test".to_string(),
            message: Some(message.to_string()),
            feedback_log_body: Some(message.to_string()),
            thread_id: Some("thread-1".to_string()),
            process_uuid: Some("process-1".to_string()),
            module_path: Some("module".to_string()),
            file: Some("file.rs".to_string()),
            line: Some(7),
        }
    }

    /// Wait until the background inserter has processed every command queued
    /// before this call, including any batch flush those entries triggered.
    async fn wait_until_idle(layer: &LogDbLayer) {
        let (tx, rx) = oneshot::channel();
        let sent = tokio::time::timeout(
            std::time::Duration::from_secs(30),
            layer.sender.send(LogDbCommand::Barrier(tx)),
        )
        .await
        .expect("timed out queueing inserter barrier");
        if sent.is_ok() {
            tokio::time::timeout(std::time::Duration::from_secs(30), rx)
                .await
                .expect("timed out waiting for inserter barrier")
                .ok();
        }
    }

    #[derive(Clone, Default)]
    struct SharedWriter {
        bytes: Arc<Mutex<Vec<u8>>>,
    }

    impl SharedWriter {
        fn snapshot(&self) -> String {
            String::from_utf8(self.bytes.lock().expect("writer mutex poisoned").clone())
                .expect("valid utf-8")
        }
    }

    struct SharedWriterGuard {
        bytes: Arc<Mutex<Vec<u8>>>,
    }

    impl<'a> MakeWriter<'a> for SharedWriter {
        type Writer = SharedWriterGuard;

        fn make_writer(&'a self) -> Self::Writer {
            SharedWriterGuard {
                bytes: Arc::clone(&self.bytes),
            }
        }
    }

    impl io::Write for SharedWriterGuard {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.bytes
                .lock()
                .expect("writer mutex poisoned")
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn sqlite_feedback_logs_match_feedback_formatter_shape() {
        let codex_home = temp_codex_home();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("initialize runtime");
        let writer = SharedWriter::default();
        let layer = start(runtime.clone());

        let subscriber = tracing_subscriber::registry()
            .with(
                tracing_subscriber::fmt::layer()
                    .with_writer(writer.clone())
                    .with_ansi(false)
                    .with_target(false)
                    .with_filter(Targets::new().with_default(tracing::Level::TRACE)),
            )
            .with(
                layer
                    .clone()
                    .with_filter(Targets::new().with_default(tracing::Level::TRACE)),
            );
        let guard = subscriber.set_default();

        tracing::trace!("threadless-before");
        tracing::info_span!("feedback-thread", thread_id = "thread-1", turn = 1).in_scope(|| {
            tracing::info!(foo = 2, "thread-scoped");
        });
        tracing::debug!("threadless-after");

        layer.flush().await;
        drop(guard);

        let feedback_logs = writer.snapshot();
        let without_timestamps = |logs: &str| {
            logs.lines()
                .map(|line| match line.split_once(' ') {
                    Some((_, rest)) => rest,
                    None => line,
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let sqlite_logs = String::from_utf8(
            runtime
                .query_feedback_logs("thread-1")
                .await
                .expect("query feedback logs"),
        )
        .expect("valid utf-8");
        assert_eq!(
            without_timestamps(&sqlite_logs),
            without_timestamps(&feedback_logs)
        );

        let _ = tokio::fs::remove_dir_all(codex_home).await;
    }

    #[tokio::test]
    async fn flush_persists_logs_for_query() {
        let codex_home = temp_codex_home();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("initialize runtime");
        let layer = start(runtime.clone());

        let guard = tracing_subscriber::registry()
            .with(
                layer
                    .clone()
                    .with_filter(Targets::new().with_default(tracing::Level::TRACE)),
            )
            .set_default();

        tracing::info!("buffered-log");

        layer.flush().await;
        drop(guard);

        let after_flush = runtime
            .query_logs(&crate::LogQuery::default())
            .await
            .expect("query logs after flush");
        assert_eq!(after_flush.len(), 1);
        assert_eq!(after_flush[0].message.as_deref(), Some("buffered-log"));

        let _ = tokio::fs::remove_dir_all(codex_home).await;
    }

    #[tokio::test]
    async fn configured_batch_size_flushes_without_explicit_flush() {
        let codex_home = temp_codex_home();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("initialize runtime");
        let layer = LogDbLayer::start_with_config(
            runtime.clone(),
            LogSinkQueueConfig {
                queue_capacity: 8,
                batch_size: 2,
                flush_interval: std::time::Duration::from_secs(60),
            },
        );

        let guard = tracing_subscriber::registry()
            .with(
                layer
                    .clone()
                    .with_filter(Targets::new().with_default(tracing::Level::TRACE)),
            )
            .set_default();

        tracing::info!("first-batch-log");
        wait_until_idle(&layer).await;
        assert_eq!(
            runtime
                .query_logs(&crate::LogQuery::default())
                .await
                .expect("query logs before batch fills")
                .len(),
            0
        );

        tracing::info!("second-batch-log");
        wait_until_idle(&layer).await;
        let after_batch = runtime
            .query_logs(&crate::LogQuery::default())
            .await
            .expect("query logs after batch fills");
        drop(guard);

        assert_eq!(after_batch.len(), 2);
        assert_eq!(
            after_batch
                .iter()
                .map(|row| row.message.as_deref())
                .collect::<Vec<_>>(),
            vec![Some("first-batch-log"), Some("second-batch-log")]
        );

        let _ = tokio::fs::remove_dir_all(codex_home).await;
    }

    #[tokio::test]
    async fn configured_flush_interval_persists_buffered_logs() {
        let codex_home = temp_codex_home();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("initialize runtime");
        let layer = LogDbLayer::start_with_config(
            runtime.clone(),
            LogSinkQueueConfig {
                queue_capacity: 8,
                batch_size: 128,
                flush_interval: std::time::Duration::from_millis(10),
            },
        );
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;

        let guard = tracing_subscriber::registry()
            .with(
                layer
                    .clone()
                    .with_filter(Targets::new().with_default(tracing::Level::TRACE)),
            )
            .set_default();

        tracing::info!("interval-log");
        let after_interval = wait_for_log_count(&runtime, /*expected*/ 1).await;
        drop(guard);

        assert_eq!(after_interval[0].message.as_deref(), Some("interval-log"));

        let _ = tokio::fs::remove_dir_all(codex_home).await;
    }

    #[tokio::test]
    async fn event_queue_drops_new_entries_when_full() {
        let (sender, mut receiver) = mpsc::channel(1);
        let layer = LogDbLayer {
            sender,
            process_uuid: "process-1".to_string(),
        };

        layer.try_send(test_entry("first-queued-log"));
        layer.try_send(test_entry("dropped-log"));

        match receiver.try_recv().expect("first entry queued") {
            LogDbCommand::Entry(entry) => {
                assert_eq!(entry.message.as_deref(), Some("first-queued-log"));
            }
            LogDbCommand::Flush(_) | LogDbCommand::Barrier(_) => {
                panic!("expected queued entry")
            }
        }
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn flush_waits_for_queue_capacity_and_receiver_processing() {
        let (sender, mut receiver) = mpsc::channel(1);
        let layer = LogDbLayer {
            sender,
            process_uuid: "process-1".to_string(),
        };

        layer.try_send(test_entry("queued-before-flush"));
        let mut flush_task = tokio::spawn({
            let layer = layer.clone();
            async move {
                layer.flush().await;
            }
        });

        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        assert!(!flush_task.is_finished());

        match receiver.recv().await.expect("queued entry") {
            LogDbCommand::Entry(entry) => {
                assert_eq!(entry.message.as_deref(), Some("queued-before-flush"));
            }
            LogDbCommand::Flush(_) | LogDbCommand::Barrier(_) => {
                panic!("expected queued entry")
            }
        }

        match receiver.recv().await.expect("flush command") {
            LogDbCommand::Flush(reply) => {
                assert!(!flush_task.is_finished());
                let _ = reply.send(());
            }
            LogDbCommand::Entry(_) | LogDbCommand::Barrier(_) => {
                panic!("expected flush command")
            }
        }

        tokio::time::timeout(std::time::Duration::from_secs(1), &mut flush_task)
            .await
            .expect("flush task completes")
            .expect("flush task succeeds");
    }
}

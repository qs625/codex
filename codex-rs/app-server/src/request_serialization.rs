use std::collections::HashMap;
use std::collections::VecDeque;
use std::collections::hash_map::Entry;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use app_server_protocol::ClientRequestSerializationScope;
use futures::future::join_all;
use tokio::sync::Mutex;
use tokio::sync::Notify;
use tracing::Instrument;

use crate::connection_rpc_gate::ConnectionRpcGate;
use crate::outgoing_message::ConnectionId;

type BoxFutureUnit = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

/// T69-61: a serialized request must not wait forever behind an Exclusive
/// holder that never finishes (one stuck `thread/input` used to block every
/// later `thread/read`/`thread/input` on the same thread). A request that
/// waited longer than this is dropped from the queue and answers with a typed
/// timeout error instead of running.
pub(crate) const SERIALIZATION_QUEUE_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
/// Any queue wait at or above this is logged as a WARN so a wedged queue is
/// visible before it times out.
pub(crate) const SERIALIZATION_QUEUE_SLOW_WARN: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) enum RequestSerializationQueueKey {
    Global(&'static str),
    Thread {
        thread_id: String,
    },
    ThreadPath {
        path: PathBuf,
    },
    CommandExecProcess {
        connection_id: ConnectionId,
        process_id: String,
    },
    Process {
        connection_id: ConnectionId,
        process_handle: String,
    },
    FuzzyFileSearchSession {
        session_id: String,
    },
    FsWatch {
        connection_id: ConnectionId,
        watch_id: String,
    },
    McpOauth {
        server_name: String,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RequestSerializationAccess {
    Exclusive,
    SharedRead,
}

impl RequestSerializationQueueKey {
    pub(crate) fn from_scope(
        connection_id: ConnectionId,
        scope: ClientRequestSerializationScope,
    ) -> (Self, RequestSerializationAccess) {
        match scope {
            ClientRequestSerializationScope::Global(name) => {
                (Self::Global(name), RequestSerializationAccess::Exclusive)
            }
            ClientRequestSerializationScope::GlobalSharedRead(name) => {
                (Self::Global(name), RequestSerializationAccess::SharedRead)
            }
            ClientRequestSerializationScope::Thread { thread_id } => (
                Self::Thread { thread_id },
                RequestSerializationAccess::Exclusive,
            ),
            ClientRequestSerializationScope::ThreadPath { path } => (
                Self::ThreadPath { path },
                RequestSerializationAccess::Exclusive,
            ),
            ClientRequestSerializationScope::CommandExecProcess { process_id } => (
                Self::CommandExecProcess {
                    connection_id,
                    process_id,
                },
                RequestSerializationAccess::Exclusive,
            ),
            ClientRequestSerializationScope::Process { process_handle } => (
                Self::Process {
                    connection_id,
                    process_handle,
                },
                RequestSerializationAccess::Exclusive,
            ),
            ClientRequestSerializationScope::FuzzyFileSearchSession { session_id } => (
                Self::FuzzyFileSearchSession { session_id },
                RequestSerializationAccess::Exclusive,
            ),
            ClientRequestSerializationScope::FsWatch { watch_id } => (
                Self::FsWatch {
                    connection_id,
                    watch_id,
                },
                RequestSerializationAccess::Exclusive,
            ),
            ClientRequestSerializationScope::McpOauth { server_name } => (
                Self::McpOauth { server_name },
                RequestSerializationAccess::Exclusive,
            ),
        }
    }
}

pub(crate) struct QueuedInitializedRequest {
    gate: Arc<ConnectionRpcGate>,
    future: BoxFutureUnit,
    timeout: Option<QueuedRequestTimeout>,
}

/// Answer sent to the caller when its request waited longer than the queue
/// timeout. Running it is gated like the request itself so a shutting-down
/// connection is still skipped.
struct QueuedRequestTimeout {
    after: Duration,
    on_timeout: BoxFutureUnit,
}

impl QueuedInitializedRequest {
    pub(crate) fn new(
        gate: Arc<ConnectionRpcGate>,
        future: impl Future<Output = ()> + Send + 'static,
    ) -> Self {
        Self {
            gate,
            future: Box::pin(future),
            timeout: None,
        }
    }

    /// Bound how long this request may sit in the serialization queue before it
    /// runs. When the wait exceeds `after`, the queue runs `on_timeout` instead
    /// of the request (the request never runs, so it has no side effects).
    pub(crate) fn with_timeout(
        mut self,
        after: Duration,
        on_timeout: impl Future<Output = ()> + Send + 'static,
    ) -> Self {
        self.timeout = Some(QueuedRequestTimeout {
            after,
            on_timeout: Box::pin(on_timeout),
        });
        self
    }

    pub(crate) async fn run(self, queued_at: Instant) {
        let Self {
            gate,
            future,
            timeout,
        } = self;
        match timeout {
            Some(timeout) if queued_at.elapsed() >= timeout.after => {
                gate.run(timeout.on_timeout).await;
            }
            _ => {
                gate.run(future).await;
            }
        }
    }

    /// Answer a request that expired while still queued. The request future is
    /// dropped without being polled; only the timeout answer runs (through the
    /// same connection gate as the request itself).
    async fn run_timeout(self) {
        let Self {
            gate,
            future: _,
            timeout,
        } = self;
        let timeout = timeout.expect("run_timeout requires a timeout");
        gate.run(timeout.on_timeout).await;
    }
}

struct QueuedSerializedRequest {
    access: RequestSerializationAccess,
    request: QueuedInitializedRequest,
    queued_at: Instant,
}

impl QueuedSerializedRequest {
    fn deadline(&self) -> Option<Instant> {
        self.request
            .timeout
            .as_ref()
            .and_then(|timeout| self.queued_at.checked_add(timeout.after))
    }

    fn is_expired(&self, now: Instant) -> bool {
        self.request.timeout.as_ref().is_some_and(|timeout| {
            now.saturating_duration_since(self.queued_at) >= timeout.after
        })
    }
}

struct SerializedRequestBatch {
    requests: Vec<QueuedSerializedRequest>,
}

impl SerializedRequestBatch {
    async fn run(self, key: &RequestSerializationQueueKey) {
        let wait = self
            .requests
            .first()
            .map(|request| request.queued_at.elapsed())
            .unwrap_or_default();
        if wait >= SERIALIZATION_QUEUE_SLOW_WARN {
            tracing::warn!(
                target: "app_server.performance",
                event = "serialized_request_queue_slow",
                queue = ?key,
                wait_ms = wait.as_secs_f64() * 1000.0,
                batch_len = self.requests.len(),
                "serialized request waited in queue"
            );
        }
        join_all(
            self.requests
                .into_iter()
                .map(|request| request.request.run(request.queued_at)),
        )
        .await;
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.requests.len()
    }

    #[cfg(test)]
    fn access_kind(&self) -> RequestSerializationAccess {
        self.requests
            .first()
            .expect("batch should contain at least one request")
            .access
    }
}

struct SerializedRequestQueue {
    requests: VecDeque<QueuedSerializedRequest>,
    /// Wakes the queue drain when a new request is appended while an earlier
    /// batch is still running, so the new request's deadline is observed.
    notify: Arc<Notify>,
}

impl SerializedRequestQueue {
    fn from_first_request(request: QueuedSerializedRequest) -> Self {
        let mut requests = VecDeque::new();
        requests.push_back(request);
        Self {
            requests,
            notify: Arc::new(Notify::new()),
        }
    }

    fn push_back(&mut self, request: QueuedSerializedRequest) {
        self.requests.push_back(request);
    }

    fn next_batch(&mut self) -> Option<SerializedRequestBatch> {
        let request = self.requests.pop_front()?;
        let access = request.access;
        let mut requests = vec![request];
        if access == RequestSerializationAccess::SharedRead {
            while self
                .requests
                .front()
                .is_some_and(|request| request.access == RequestSerializationAccess::SharedRead)
            {
                let Some(request) = self.requests.pop_front() else {
                    break;
                };
                requests.push(request);
            }
        }
        Some(SerializedRequestBatch { requests })
    }

    fn next_deadline(&self) -> Option<Instant> {
        self.requests
            .iter()
            .filter_map(QueuedSerializedRequest::deadline)
            .min()
    }

    fn take_expired(&mut self, now: Instant) -> Vec<QueuedInitializedRequest> {
        let mut expired = Vec::new();
        let mut kept = VecDeque::with_capacity(self.requests.len());
        while let Some(request) = self.requests.pop_front() {
            if request.is_expired(now) {
                expired.push(request.request);
            } else {
                kept.push_back(request);
            }
        }
        self.requests = kept;
        expired
    }
}

#[derive(Clone, Default)]
pub(crate) struct RequestSerializationQueues {
    inner: Arc<Mutex<HashMap<RequestSerializationQueueKey, SerializedRequestQueue>>>,
}

impl RequestSerializationQueues {
    pub(crate) async fn enqueue(
        &self,
        key: RequestSerializationQueueKey,
        access: RequestSerializationAccess,
        request: QueuedInitializedRequest,
    ) {
        let request = QueuedSerializedRequest {
            access,
            request,
            queued_at: Instant::now(),
        };
        let should_spawn = {
            let mut queues = self.inner.lock().await;
            match queues.entry(key.clone()) {
                Entry::Occupied(mut entry) => {
                    let queue = entry.get_mut();
                    queue.push_back(request);
                    queue.notify.notify_one();
                    false
                }
                Entry::Vacant(entry) => {
                    entry.insert(SerializedRequestQueue::from_first_request(request));
                    true
                }
            }
        };

        if should_spawn {
            let queues = self.clone();
            let span = tracing::debug_span!("app_server.serialized_request_queue", ?key);
            tokio::spawn(async move { queues.drain(key).await }.instrument(span));
        }
    }

    async fn take_expired(
        &self,
        key: &RequestSerializationQueueKey,
    ) -> Vec<QueuedInitializedRequest> {
        let now = Instant::now();
        let mut queues = self.inner.lock().await;
        queues
            .get_mut(key)
            .map(|queue| queue.take_expired(now))
            .unwrap_or_default()
    }

    async fn next_deadline(&self, key: &RequestSerializationQueueKey) -> Option<Instant> {
        let queues = self.inner.lock().await;
        queues
            .get(key)
            .and_then(SerializedRequestQueue::next_deadline)
    }

    async fn reap_expired(&self, key: &RequestSerializationQueueKey) {
        for request in self.take_expired(key).await {
            // Answer expired requests off the drain task: the timeout answer is
            // independent of the running batch and must not delay reaping the
            // next deadline.
            tokio::spawn(async move {
                request.run_timeout().await;
            });
        }
    }

    async fn drain(self, key: RequestSerializationQueueKey) {
        loop {
            // Reap requests whose queue-wait budget expired while an earlier
            // batch was running. Without this, a batch blocked on a request
            // that never finishes would keep later requests queued forever and
            // their `queued_at.elapsed()` check would never run.
            self.reap_expired(&key).await;

            let (batch, notify) = {
                let mut queues = self.inner.lock().await;
                let Some(queue) = queues.get_mut(&key) else {
                    return;
                };
                let notify = Arc::clone(&queue.notify);
                match queue.next_batch() {
                    Some(batch) => (batch, notify),
                    None => {
                        queues.remove(&key);
                        return;
                    }
                }
            };

            let mut batch = Box::pin(batch.run(&key));
            loop {
                let notified = notify.notified();
                match self.next_deadline(&key).await {
                    Some(deadline) => {
                        let sleep = tokio::time::sleep(
                            deadline.saturating_duration_since(Instant::now()),
                        );
                        tokio::select! {
                            _ = &mut batch => break,
                            _ = notified => {}
                            _ = sleep => {
                                self.reap_expired(&key).await;
                            }
                        }
                    }
                    None => {
                        tokio::select! {
                            _ = &mut batch => break,
                            _ = notified => {}
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use std::sync::Arc;
    use tokio::sync::broadcast;
    use tokio::sync::mpsc;
    use tokio::sync::oneshot;
    use tokio::time::Duration;
    use tokio::time::timeout;

    const FIRST_REQUEST_VALUE: i32 = 1;
    const SECOND_REQUEST_VALUE: i32 = 2;
    const THIRD_REQUEST_VALUE: i32 = 3;

    fn gate() -> Arc<ConnectionRpcGate> {
        Arc::new(ConnectionRpcGate::new())
    }

    fn queue_drain_timeout() -> Duration {
        Duration::from_secs(/*secs*/ 1)
    }

    fn shutdown_wait_timeout() -> Duration {
        Duration::from_millis(/*millis*/ 50)
    }

    fn queued_request(access: RequestSerializationAccess) -> QueuedSerializedRequest {
        QueuedSerializedRequest {
            access,
            request: QueuedInitializedRequest::new(gate(), async {}),
            queued_at: Instant::now(),
        }
    }

    #[test]
    fn serialization_scope_projects_to_queue_key_and_access() {
        let connection_id = ConnectionId(7);

        assert_eq!(
            RequestSerializationQueueKey::from_scope(
                connection_id,
                ClientRequestSerializationScope::Global("config"),
            ),
            (
                RequestSerializationQueueKey::Global("config"),
                RequestSerializationAccess::Exclusive,
            )
        );
        assert_eq!(
            RequestSerializationQueueKey::from_scope(
                connection_id,
                ClientRequestSerializationScope::GlobalSharedRead("config"),
            ),
            (
                RequestSerializationQueueKey::Global("config"),
                RequestSerializationAccess::SharedRead,
            )
        );
        assert_eq!(
            RequestSerializationQueueKey::from_scope(
                connection_id,
                ClientRequestSerializationScope::CommandExecProcess {
                    process_id: "process-1".to_string(),
                },
            ),
            (
                RequestSerializationQueueKey::CommandExecProcess {
                    connection_id,
                    process_id: "process-1".to_string(),
                },
                RequestSerializationAccess::Exclusive,
            )
        );
        assert_eq!(
            RequestSerializationQueueKey::from_scope(
                connection_id,
                ClientRequestSerializationScope::FsWatch {
                    watch_id: "watch-1".to_string(),
                },
            ),
            (
                RequestSerializationQueueKey::FsWatch {
                    connection_id,
                    watch_id: "watch-1".to_string(),
                },
                RequestSerializationAccess::Exclusive,
            )
        );
    }

    #[test]
    fn serialized_request_queue_batches_adjacent_shared_reads_without_crossing_writes() {
        let mut queue = SerializedRequestQueue::from_first_request(queued_request(
            RequestSerializationAccess::SharedRead,
        ));
        queue.push_back(queued_request(RequestSerializationAccess::SharedRead));
        queue.push_back(queued_request(RequestSerializationAccess::Exclusive));
        queue.push_back(queued_request(RequestSerializationAccess::SharedRead));

        let batch = queue.next_batch().expect("shared read batch should exist");
        assert_eq!(batch.access_kind(), RequestSerializationAccess::SharedRead);
        assert_eq!(batch.len(), 2);

        let batch = queue.next_batch().expect("exclusive batch should exist");
        assert_eq!(batch.access_kind(), RequestSerializationAccess::Exclusive);
        assert_eq!(batch.len(), 1);

        let batch = queue
            .next_batch()
            .expect("later shared read batch should exist");
        assert_eq!(batch.access_kind(), RequestSerializationAccess::SharedRead);
        assert_eq!(batch.len(), 1);

        assert!(queue.next_batch().is_none());
    }

    #[tokio::test]
    async fn same_key_requests_run_fifo() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let gate = gate();
        let (tx, mut rx) = mpsc::unbounded_channel();

        for value in [
            FIRST_REQUEST_VALUE,
            SECOND_REQUEST_VALUE,
            THIRD_REQUEST_VALUE,
        ] {
            let tx = tx.clone();
            queues
                .enqueue(
                    key.clone(),
                    RequestSerializationAccess::Exclusive,
                    QueuedInitializedRequest::new(Arc::clone(&gate), async move {
                        tx.send(value).expect("receiver should be open");
                    }),
                )
                .await;
        }
        drop(tx);

        let mut values = Vec::new();
        while let Some(value) = timeout(queue_drain_timeout(), rx.recv())
            .await
            .expect("timed out waiting for queued request")
        {
            values.push(value);
        }

        assert_eq!(
            values,
            vec![
                FIRST_REQUEST_VALUE,
                SECOND_REQUEST_VALUE,
                THIRD_REQUEST_VALUE
            ]
        );
    }

    #[tokio::test]
    async fn different_keys_run_concurrently() {
        let queues = RequestSerializationQueues::default();
        let (blocked_tx, blocked_rx) = oneshot::channel::<()>();
        let (ran_tx, ran_rx) = oneshot::channel::<()>();

        queues
            .enqueue(
                RequestSerializationQueueKey::Global("blocked"),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    let _ = blocked_rx.await;
                }),
            )
            .await;
        queues
            .enqueue(
                RequestSerializationQueueKey::Global("other"),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    ran_tx.send(()).expect("receiver should be open");
                }),
            )
            .await;

        timeout(queue_drain_timeout(), ran_rx)
            .await
            .expect("other key should not be blocked")
            .expect("sender should be open");
        blocked_tx
            .send(())
            .expect("blocked request should be waiting");
    }

    #[tokio::test]
    async fn closed_gate_request_is_skipped_and_following_requests_continue() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let live_gate = gate();
        let closed_gate = gate();
        closed_gate.shutdown().await;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (blocked_tx, blocked_rx) = oneshot::channel::<()>();

        {
            let tx = tx.clone();
            queues
                .enqueue(
                    key.clone(),
                    RequestSerializationAccess::Exclusive,
                    QueuedInitializedRequest::new(Arc::clone(&live_gate), async move {
                        tx.send(FIRST_REQUEST_VALUE)
                            .expect("receiver should be open");
                        let _ = blocked_rx.await;
                    }),
                )
                .await;
        }
        {
            let tx = tx.clone();
            queues
                .enqueue(
                    key.clone(),
                    RequestSerializationAccess::Exclusive,
                    QueuedInitializedRequest::new(closed_gate, async move {
                        tx.send(SECOND_REQUEST_VALUE)
                            .expect("receiver should be open");
                    }),
                )
                .await;
        }
        {
            let tx = tx.clone();
            queues
                .enqueue(
                    key,
                    RequestSerializationAccess::Exclusive,
                    QueuedInitializedRequest::new(live_gate, async move {
                        tx.send(THIRD_REQUEST_VALUE)
                            .expect("receiver should be open");
                    }),
                )
                .await;
        }
        drop(tx);

        assert_eq!(
            timeout(queue_drain_timeout(), rx.recv())
                .await
                .expect("timed out waiting for first request"),
            Some(FIRST_REQUEST_VALUE)
        );
        blocked_tx
            .send(())
            .expect("blocked request should be waiting");

        let mut values = Vec::new();
        while let Some(value) = timeout(queue_drain_timeout(), rx.recv())
            .await
            .expect("timed out waiting for queue to drain")
        {
            values.push(value);
        }

        assert_eq!(values, vec![THIRD_REQUEST_VALUE]);
    }

    #[tokio::test]
    async fn shutdown_of_live_gate_skips_already_queued_requests() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let live_gate = gate();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let (blocked_tx, blocked_rx) = oneshot::channel::<()>();

        {
            let tx = tx.clone();
            queues
                .enqueue(
                    key.clone(),
                    RequestSerializationAccess::Exclusive,
                    QueuedInitializedRequest::new(Arc::clone(&live_gate), async move {
                        tx.send(FIRST_REQUEST_VALUE)
                            .expect("receiver should be open");
                        let _ = blocked_rx.await;
                    }),
                )
                .await;
        }
        {
            let tx = tx.clone();
            queues
                .enqueue(
                    key,
                    RequestSerializationAccess::Exclusive,
                    QueuedInitializedRequest::new(live_gate.clone(), async move {
                        tx.send(SECOND_REQUEST_VALUE)
                            .expect("receiver should be open");
                    }),
                )
                .await;
        }
        drop(tx);

        assert_eq!(
            timeout(queue_drain_timeout(), rx.recv())
                .await
                .expect("timed out waiting for first request"),
            Some(FIRST_REQUEST_VALUE)
        );

        let gate_for_shutdown = Arc::clone(&live_gate);
        let shutdown_task = tokio::spawn(async move {
            gate_for_shutdown.shutdown().await;
        });

        timeout(shutdown_wait_timeout(), shutdown_task)
            .await
            .expect_err("shutdown should wait for the running request");

        blocked_tx
            .send(())
            .expect("blocked request should still be waiting");

        assert_eq!(
            timeout(queue_drain_timeout(), rx.recv())
                .await
                .expect("timed out waiting for queue to drain"),
            None
        );
    }

    #[tokio::test]
    async fn same_key_shared_reads_run_concurrently() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let (blocker_started_tx, blocker_started_rx) = oneshot::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = oneshot::channel::<()>();
        let (started_tx, mut started_rx) = mpsc::unbounded_channel();
        let (release_tx, _) = broadcast::channel::<()>(/*capacity*/ 1);

        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    blocker_started_tx
                        .send(())
                        .expect("receiver should be open");
                    let _ = blocker_release_rx.await;
                }),
            )
            .await;
        timeout(queue_drain_timeout(), blocker_started_rx)
            .await
            .expect("blocker should start")
            .expect("sender should be open");

        for value in [FIRST_REQUEST_VALUE, SECOND_REQUEST_VALUE] {
            let started_tx = started_tx.clone();
            let mut release_rx = release_tx.subscribe();
            queues
                .enqueue(
                    key.clone(),
                    RequestSerializationAccess::SharedRead,
                    QueuedInitializedRequest::new(gate(), async move {
                        started_tx.send(value).expect("receiver should be open");
                        let _ = release_rx.recv().await;
                    }),
                )
                .await;
        }
        drop(started_tx);
        blocker_release_tx
            .send(())
            .expect("blocker should still be waiting");

        let mut started = Vec::new();
        for _ in 0..2 {
            started.push(
                timeout(queue_drain_timeout(), started_rx.recv())
                    .await
                    .expect("timed out waiting for shared read")
                    .expect("sender should be open"),
            );
        }
        assert_eq!(started, vec![FIRST_REQUEST_VALUE, SECOND_REQUEST_VALUE]);

        release_tx
            .send(())
            .expect("shared reads should still be waiting");
    }

    #[tokio::test]
    async fn exclusive_write_waits_for_running_shared_reads() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let (blocker_started_tx, blocker_started_rx) = oneshot::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = oneshot::channel::<()>();
        let (read_started_tx, mut read_started_rx) = mpsc::unbounded_channel();
        let (read_release_tx, _) = broadcast::channel::<()>(/*capacity*/ 1);
        let (write_started_tx, write_started_rx) = oneshot::channel::<()>();

        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    blocker_started_tx
                        .send(())
                        .expect("receiver should be open");
                    let _ = blocker_release_rx.await;
                }),
            )
            .await;
        timeout(queue_drain_timeout(), blocker_started_rx)
            .await
            .expect("blocker should start")
            .expect("sender should be open");

        for value in [FIRST_REQUEST_VALUE, SECOND_REQUEST_VALUE] {
            let read_started_tx = read_started_tx.clone();
            let mut read_release_rx = read_release_tx.subscribe();
            queues
                .enqueue(
                    key.clone(),
                    RequestSerializationAccess::SharedRead,
                    QueuedInitializedRequest::new(gate(), async move {
                        read_started_tx
                            .send(value)
                            .expect("receiver should be open");
                        let _ = read_release_rx.recv().await;
                    }),
                )
                .await;
        }
        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    write_started_tx.send(()).expect("receiver should be open");
                }),
            )
            .await;
        drop(read_started_tx);
        blocker_release_tx
            .send(())
            .expect("blocker should still be waiting");

        for _ in 0..2 {
            timeout(queue_drain_timeout(), read_started_rx.recv())
                .await
                .expect("timed out waiting for shared read")
                .expect("sender should be open");
        }
        let mut write_started_rx = Box::pin(write_started_rx);
        timeout(shutdown_wait_timeout(), &mut write_started_rx)
            .await
            .expect_err("write should wait for running shared reads");

        read_release_tx
            .send(())
            .expect("shared reads should still be waiting");
        timeout(queue_drain_timeout(), &mut write_started_rx)
            .await
            .expect("write should start after shared reads finish")
            .expect("sender should be open");
    }

    #[tokio::test]
    async fn later_shared_reads_do_not_jump_ahead_of_queued_write() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let (blocker_started_tx, blocker_started_rx) = oneshot::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = oneshot::channel::<()>();
        let (first_read_started_tx, first_read_started_rx) = oneshot::channel::<()>();
        let (first_read_release_tx, first_read_release_rx) = oneshot::channel::<()>();
        let (write_started_tx, write_started_rx) = oneshot::channel::<()>();
        let (write_release_tx, write_release_rx) = oneshot::channel::<()>();
        let (later_read_started_tx, later_read_started_rx) = oneshot::channel::<()>();

        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    blocker_started_tx
                        .send(())
                        .expect("receiver should be open");
                    let _ = blocker_release_rx.await;
                }),
            )
            .await;
        timeout(queue_drain_timeout(), blocker_started_rx)
            .await
            .expect("blocker should start")
            .expect("sender should be open");

        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::SharedRead,
                QueuedInitializedRequest::new(gate(), async move {
                    first_read_started_tx
                        .send(())
                        .expect("receiver should be open");
                    let _ = first_read_release_rx.await;
                }),
            )
            .await;
        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    write_started_tx.send(()).expect("receiver should be open");
                    let _ = write_release_rx.await;
                }),
            )
            .await;
        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::SharedRead,
                QueuedInitializedRequest::new(gate(), async move {
                    later_read_started_tx
                        .send(())
                        .expect("receiver should be open");
                }),
            )
            .await;
        blocker_release_tx
            .send(())
            .expect("blocker should still be waiting");

        timeout(queue_drain_timeout(), first_read_started_rx)
            .await
            .expect("first read should start")
            .expect("sender should be open");
        let mut write_started_rx = Box::pin(write_started_rx);
        timeout(shutdown_wait_timeout(), &mut write_started_rx)
            .await
            .expect_err("write should wait for the first read");
        let mut later_read_started_rx = Box::pin(later_read_started_rx);
        timeout(shutdown_wait_timeout(), &mut later_read_started_rx)
            .await
            .expect_err("later read should wait behind the queued write");

        first_read_release_tx
            .send(())
            .expect("first read should still be waiting");
        timeout(queue_drain_timeout(), &mut write_started_rx)
            .await
            .expect("write should start after the first read")
            .expect("sender should be open");
        timeout(shutdown_wait_timeout(), &mut later_read_started_rx)
            .await
            .expect_err("later read should still wait while the write is running");

        write_release_tx
            .send(())
            .expect("write should still be waiting");
        timeout(queue_drain_timeout(), &mut later_read_started_rx)
            .await
            .expect("later read should start after the write")
            .expect("sender should be open");
    }

    #[tokio::test]
    async fn request_that_waited_past_its_timeout_runs_only_the_timeout_answer() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let (blocker_started_tx, blocker_started_rx) = oneshot::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = oneshot::channel::<()>();
        let (tx, mut rx) = mpsc::unbounded_channel();

        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    let _ = blocker_started_tx.send(());
                    let _ = blocker_release_rx.await;
                }),
            )
            .await;
        timeout(queue_drain_timeout(), blocker_started_rx)
            .await
            .expect("blocker should start")
            .expect("sender should be open");

        let request_tx = tx.clone();
        let timeout_tx = tx.clone();
        queues
            .enqueue(
                key,
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    request_tx.send("request").expect("receiver should be open");
                })
                .with_timeout(
                    std::time::Duration::from_millis(/*millis*/ 20),
                    async move {
                        timeout_tx.send("timeout").expect("receiver should be open");
                    },
                ),
            )
            .await;

        tokio::time::sleep(std::time::Duration::from_millis(/*millis*/ 50)).await;
        blocker_release_tx
            .send(())
            .expect("blocker should still be waiting");

        assert_eq!(
            timeout(queue_drain_timeout(), rx.recv())
                .await
                .expect("timed out waiting for the queue to drain")
                .expect("sender should be open"),
            "timeout"
        );
        // The timed-out request never runs, so nothing else is sent.
        assert!(
            timeout(shutdown_wait_timeout(), rx.recv()).await.is_err(),
            "a request that timed out must not run afterwards"
        );
    }

    #[tokio::test]
    async fn request_that_waited_within_its_timeout_still_runs() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let (blocker_started_tx, blocker_started_rx) = oneshot::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = oneshot::channel::<()>();
        let (tx, mut rx) = mpsc::unbounded_channel();

        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    let _ = blocker_started_tx.send(());
                    let _ = blocker_release_rx.await;
                }),
            )
            .await;
        timeout(queue_drain_timeout(), blocker_started_rx)
            .await
            .expect("blocker should start")
            .expect("sender should be open");

        let request_tx = tx.clone();
        let timeout_tx = tx.clone();
        queues
            .enqueue(
                key,
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    request_tx.send("request").expect("receiver should be open");
                })
                .with_timeout(queue_drain_timeout(), async move {
                    timeout_tx.send("timeout").expect("receiver should be open");
                }),
            )
            .await;
        blocker_release_tx
            .send(())
            .expect("blocker should still be waiting");

        assert_eq!(
            timeout(queue_drain_timeout(), rx.recv())
                .await
                .expect("timed out waiting for the queue to drain")
                .expect("sender should be open"),
            "request"
        );
        assert!(
            timeout(shutdown_wait_timeout(), rx.recv()).await.is_err(),
            "the timeout answer must not run when the request made the budget"
        );
    }

    #[tokio::test]
    async fn request_times_out_while_an_exclusive_blocker_never_finishes() {
        let queues = RequestSerializationQueues::default();
        let key = RequestSerializationQueueKey::Global("test");
        let (blocker_started_tx, blocker_started_rx) = oneshot::channel::<()>();
        let (blocker_release_tx, blocker_release_rx) = oneshot::channel::<()>();
        let (tx, mut rx) = mpsc::unbounded_channel();

        queues
            .enqueue(
                key.clone(),
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    let _ = blocker_started_tx.send(());
                    let _ = blocker_release_rx.await;
                }),
            )
            .await;
        timeout(queue_drain_timeout(), blocker_started_rx)
            .await
            .expect("blocker should start")
            .expect("sender should be open");

        let request_tx = tx.clone();
        let timeout_tx = tx.clone();
        queues
            .enqueue(
                key,
                RequestSerializationAccess::Exclusive,
                QueuedInitializedRequest::new(gate(), async move {
                    request_tx.send("request").expect("receiver should be open");
                })
                .with_timeout(
                    std::time::Duration::from_millis(/*millis*/ 20),
                    async move {
                        timeout_tx.send("timeout").expect("receiver should be open");
                    },
                ),
            )
            .await;

        // The blocker never finishes: the queued request must still answer
        // with its timeout instead of waiting forever behind the exclusive
        // holder.
        assert_eq!(
            timeout(queue_drain_timeout(), rx.recv())
                .await
                .expect("timed out waiting for the queued request's timeout")
                .expect("sender should be open"),
            "timeout"
        );
        assert!(
            timeout(shutdown_wait_timeout(), rx.recv()).await.is_err(),
            "a request that timed out behind a stuck blocker must not run"
        );

        // Release the blocker so the drain task can finish cleanly.
        drop(blocker_release_tx);
    }
}

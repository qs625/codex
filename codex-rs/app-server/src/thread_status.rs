#[cfg(test)]
use crate::outgoing_message::OutgoingEnvelope;
#[cfg(test)]
use crate::outgoing_message::OutgoingMessage;
use crate::outgoing_message::OutgoingMessageSender;
use app_server_protocol::ServerNotification;
use app_server_protocol::Thread;
use app_server_protocol::ThreadLifecycleActiveFlag;
use app_server_protocol::ThreadLifecycleFinalStatus;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadLifecycleWaitReason;
use app_server_protocol::ThreadStatusChangedNotification;
use protocol::ThreadId;
use std::collections::VecDeque;
use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Mutex as StdMutex;
use std::sync::Weak;
use tokio::sync::Mutex;
#[cfg(test)]
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tracing::warn;

type PersistThreadStatusFuture = Pin<Box<dyn Future<Output = ()> + Send>>;
type PersistThreadStatusFn =
    Arc<dyn Fn(ThreadId, ThreadLifecycleStatus) -> PersistThreadStatusFuture + Send + Sync>;

#[derive(Clone)]
pub(crate) struct ThreadWatchManager {
    state: Arc<Mutex<ThreadWatchState>>,
    /// `thread_id -> Weak<Mutex<()>>`. The map itself is a short-lived
    /// synchronous critical section so it can also be reached from the
    /// synchronous `ThreadWatchActiveGuard::drop` path.
    transition_locks: Arc<StdMutex<HashMap<String, Weak<Mutex<()>>>>>,
    outgoing: Option<Arc<OutgoingMessageSender>>,
    persist_status: Option<PersistThreadStatusFn>,
    running_turn_count_tx: watch::Sender<usize>,
    /// Per-thread FIFO publish queues. Notifications and persistence run here,
    /// outside the per-thread transition lock (see `mutate_and_publish`).
    publish_queues: Arc<StdMutex<HashMap<String, Arc<StdMutex<PublishQueue>>>>>,
}

pub(crate) struct ThreadWatchActiveGuard {
    manager: ThreadWatchManager,
    thread_id: String,
    handle: tokio::runtime::Handle,
}

impl ThreadWatchActiveGuard {
    fn new(manager: ThreadWatchManager, thread_id: String) -> Self {
        Self {
            manager,
            thread_id,
            handle: tokio::runtime::Handle::current(),
        }
    }
}

impl Drop for ThreadWatchActiveGuard {
    fn drop(&mut self) {
        // Apply the decrement synchronously when the per-thread locks are free.
        // A spawned task is dropped unrun when the runtime shuts down, which
        // would otherwise leave the thread stuck in `WaitingOnApproval`; the
        // spawned path is only the contended fallback.
        if self.manager.try_release_active_guard_now(&self.thread_id) {
            return;
        }
        let manager = self.manager.clone();
        let thread_id = self.thread_id.clone();
        self.handle.spawn(async move {
            manager.note_active_guard_released(thread_id).await;
        });
    }
}

/// One notification/persistence unit of work produced under the per-thread
/// transition lock and executed outside it.
struct PublishTask {
    thread_id: String,
    broadcast: Option<ThreadStatusChangedNotification>,
    persist: Option<(ThreadId, ThreadLifecycleStatus)>,
}

struct PublishJob {
    task: PublishTask,
    done: Option<oneshot::Sender<()>>,
}

#[derive(Default)]
struct PublishQueue {
    jobs: VecDeque<PublishJob>,
    worker_running: bool,
}

fn lock_std<T>(mutex: &StdMutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Default for ThreadWatchManager {
    fn default() -> Self {
        Self::new()
    }
}

impl ThreadWatchManager {
    pub(crate) fn new() -> Self {
        let (running_turn_count_tx, _running_turn_count_rx) = watch::channel(0);
        Self {
            state: Arc::new(Mutex::new(ThreadWatchState::default())),
            transition_locks: Arc::new(StdMutex::new(HashMap::new())),
            outgoing: None,
            persist_status: None,
            running_turn_count_tx,
            publish_queues: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    #[cfg(test)]
    pub(crate) fn new_with_outgoing(outgoing: Arc<OutgoingMessageSender>) -> Self {
        Self::new_with_outgoing_and_persist_status(outgoing, None)
    }

    pub(crate) fn new_with_outgoing_and_state_db(
        outgoing: Arc<OutgoingMessageSender>,
        state_db: Option<rollout::StateDbHandle>,
    ) -> Self {
        let persist_status = state_db.map(|state_db| {
            Arc::new(
                move |thread_id: ThreadId, lifecycle_status: ThreadLifecycleStatus| {
                    let state_db = state_db.clone();
                    Box::pin(async move {
                        if let Err(err) = state_db
                            .set_thread_status(thread_id, Some(&lifecycle_status))
                            .await
                        {
                            warn!("failed to persist thread status for thread {thread_id}: {err}");
                        }
                    }) as PersistThreadStatusFuture
                },
            ) as PersistThreadStatusFn
        });
        Self::new_with_outgoing_and_persist_status(outgoing, persist_status)
    }

    fn new_with_outgoing_and_persist_status(
        outgoing: Arc<OutgoingMessageSender>,
        persist_status: Option<PersistThreadStatusFn>,
    ) -> Self {
        let (running_turn_count_tx, _running_turn_count_rx) = watch::channel(0);
        Self {
            state: Arc::new(Mutex::new(ThreadWatchState::default())),
            transition_locks: Arc::new(StdMutex::new(HashMap::new())),
            outgoing: Some(outgoing),
            persist_status,
            running_turn_count_tx,
            publish_queues: Arc::new(StdMutex::new(HashMap::new())),
        }
    }

    pub(crate) async fn upsert_thread(&self, thread: Thread) {
        let thread_id = thread.id.clone();
        self.mutate_and_publish(thread_id, move |state| {
            state.upsert_thread(thread.id, /*emit_notification*/ true)
        })
        .await;
    }

    pub(crate) async fn upsert_thread_silently(&self, thread: Thread) {
        let thread_id = thread.id.clone();
        self.mutate_and_publish(thread_id, move |state| {
            state.upsert_thread(thread.id, /*emit_notification*/ false)
        })
        .await;
    }

    pub(crate) async fn upsert_thread_silently_with_lifecycle_status(
        &self,
        thread: Thread,
        lifecycle_status: Option<ThreadLifecycleStatus>,
    ) {
        let thread_id = thread.id.clone();
        self.mutate_and_publish(thread_id, move |state| {
            state.upsert_thread_with_lifecycle_status(
                thread.id,
                lifecycle_status,
                /*emit_notification*/ false,
            )
        })
        .await;
    }

    pub(crate) async fn remove_thread(&self, thread_id: &str) {
        let thread_id = thread_id.to_string();
        self.mutate_and_publish(thread_id.clone(), move |state| {
            state.remove_thread(&thread_id)
        })
        .await;
    }

    pub(crate) async fn loaded_status_for_thread(&self, thread_id: &str) -> ThreadLifecycleStatus {
        self.state.lock().await.loaded_status_for_thread(thread_id)
    }

    #[cfg(test)]
    pub(crate) async fn running_turn_count(&self) -> usize {
        self.state
            .lock()
            .await
            .runtime_by_thread_id
            .values()
            .filter(|runtime| runtime.running)
            .count()
    }

    pub(crate) fn subscribe_running_turn_count(&self) -> watch::Receiver<usize> {
        self.running_turn_count_tx.subscribe()
    }

    pub(crate) async fn note_turn_started(&self, thread_id: &str) {
        self.update_runtime_for_thread(thread_id, |runtime| {
            runtime.is_loaded = true;
            runtime.running = true;
            runtime.retrying = false;
            runtime.post_turn_wait_child = false;
            runtime.post_turn_wait_command = false;
            runtime.post_turn_wait_event_subscription = false;
            runtime.has_system_error = None;
            runtime.final_status = None;
        })
        .await;
    }

    /// Mark the running turn as parked on an automatic retry of a retryable
    /// upstream error. This is a live-only sub-state: it never persists, so it
    /// cannot strand a thread in "retrying" across a restart. It is a no-op
    /// unless a turn is actually running, so a late retry fact after the turn
    /// settled cannot resurrect a waiting projection.
    pub(crate) async fn note_retrying(&self, thread_id: &str) {
        self.update_runtime_for_thread(thread_id, |runtime| {
            if runtime.running {
                runtime.retrying = true;
            }
        })
        .await;
    }

    /// Clear the retrying sub-state once the turn makes real progress again
    /// (model output resumes, a tool runs, or the turn reaches a terminal
    /// state). Safe to call on every event, including high-frequency deltas: it
    /// takes a cheap read-only fast path and only mutates/publishes when a
    /// thread is actually mid-retry, so steady-state streaming pays no lock or
    /// broadcast cost.
    pub(crate) async fn clear_retrying(&self, thread_id: &str) {
        {
            let state = self.state.lock().await;
            let retrying = state
                .runtime_by_thread_id
                .get(thread_id)
                .is_some_and(|runtime| runtime.retrying);
            if !retrying {
                return;
            }
        }
        self.update_runtime_for_thread(thread_id, |runtime| {
            runtime.retrying = false;
        })
        .await;
    }

    pub(crate) async fn note_turn_completed(
        &self,
        thread_id: &str,
        last_agent_message: Option<String>,
        error_message: Option<String>,
        wait_child: bool,
        wait_command: bool,
        wait_event_subscription: bool,
    ) {
        self.update_runtime_for_thread(thread_id, move |runtime| {
            runtime.running = false;
            runtime.retrying = false;
            runtime.pending_permission_requests = 0;
            runtime.post_turn_wait_child = wait_child;
            runtime.post_turn_wait_command = wait_command;
            runtime.post_turn_wait_event_subscription = wait_event_subscription;
            runtime.has_system_error = None;
            runtime.final_status = if let Some(error_message) = error_message {
                Some(ThreadLifecycleStatus::errored(Some(error_message)))
            } else {
                Some(ThreadLifecycleStatus::completed(last_agent_message))
            };
        })
        .await;
    }

    pub(crate) async fn note_live_runtime_status(
        &self,
        thread_id: &str,
        active: bool,
        wait_child: bool,
        wait_command: bool,
        wait_event_subscription: bool,
    ) {
        self.update_runtime_for_thread(thread_id, move |runtime| {
            runtime.running = active;
            if !active {
                runtime.retrying = false;
            }
            runtime.post_turn_wait_child = wait_child;
            runtime.post_turn_wait_command = wait_command;
            runtime.post_turn_wait_event_subscription = wait_event_subscription;
        })
        .await;
    }

    pub(crate) async fn note_turn_interrupted(
        &self,
        thread_id: &str,
        result: ThreadLifecycleFinalStatus,
    ) {
        self.update_runtime_for_thread(thread_id, move |runtime| {
            runtime.clear_active_state();
            runtime.final_status = Some(ThreadLifecycleStatus::Final { result });
        })
        .await;
    }

    pub(crate) async fn note_thread_shutdown(
        &self,
        thread_id: &str,
        result: ThreadLifecycleFinalStatus,
    ) {
        self.update_runtime_for_thread(thread_id, move |runtime| {
            // Idle session cleanup must not replace an existing outcome or error.
            let preserve_outcome = matches!(result, ThreadLifecycleFinalStatus::Shutdown)
                && !runtime.running
                && (runtime.has_system_error.is_some()
                    || matches!(
                        runtime.final_status,
                        Some(ThreadLifecycleStatus::Final {
                            result: ThreadLifecycleFinalStatus::Completed { .. }
                                | ThreadLifecycleFinalStatus::Errored { .. }
                                | ThreadLifecycleFinalStatus::Interrupted,
                        })
                    ));
            runtime.clear_active_state();
            if !preserve_outcome {
                runtime.has_system_error = None;
                runtime.final_status = Some(ThreadLifecycleStatus::Final { result });
            }
        })
        .await;
    }

    pub(crate) async fn note_system_error(&self, thread_id: &str, message: Option<String>) {
        self.update_runtime_for_thread(thread_id, |runtime| {
            runtime.clear_active_state();
            runtime.has_system_error = Some(message);
        })
        .await;
    }

    #[cfg(test)]
    pub(crate) async fn note_active_event_subscriptions(
        &self,
        thread_id: &str,
        active_count: usize,
    ) {
        self.refresh_active_event_subscriptions(thread_id, move || active_count)
            .await;
    }

    pub(crate) async fn refresh_active_event_subscriptions<F>(
        &self,
        thread_id: &str,
        active_count: F,
    ) where
        F: FnOnce() -> usize + Send,
    {
        let thread_id = thread_id.to_string();
        self.mutate_and_publish(thread_id.clone(), move |state| {
            let active_count = active_count();
            state.update_runtime(&thread_id, move |runtime| {
                runtime.is_loaded = true;
                runtime.pending_event_subscription_count =
                    active_count.try_into().unwrap_or(u32::MAX);
                if active_count == 0 {
                    runtime.post_turn_wait_event_subscription = false;
                }
            })
        })
        .await;
    }

    pub(crate) async fn lock_status_transition(
        &self,
        thread_id: String,
    ) -> tokio::sync::OwnedMutexGuard<()> {
        self.transition_lock(thread_id).lock_owned().await
    }

    fn transition_lock(&self, thread_id: String) -> Arc<Mutex<()>> {
        const MAX_RETAINED_TRANSITION_LOCK_KEYS: usize = 1024;

        let mut transition_locks = lock_std(&self.transition_locks);
        if transition_locks.len() >= MAX_RETAINED_TRANSITION_LOCK_KEYS {
            transition_locks.retain(|_, transition_lock| transition_lock.strong_count() > 0);
        }
        if let Some(transition_lock) = transition_locks.get(&thread_id).and_then(Weak::upgrade) {
            return transition_lock;
        }
        let transition_lock = Arc::new(Mutex::new(()));
        transition_locks.insert(thread_id, Arc::downgrade(&transition_lock));
        transition_lock
    }

    #[cfg(test)]
    fn retained_transition_lock_key_count(&self) -> usize {
        lock_std(&self.transition_locks).len()
    }

    pub(crate) async fn note_permission_requested(
        &self,
        thread_id: &str,
    ) -> ThreadWatchActiveGuard {
        self.update_runtime_for_thread(thread_id, |runtime| {
            runtime.is_loaded = true;
            runtime.pending_permission_requests =
                runtime.pending_permission_requests.saturating_add(1);
        })
        .await;
        ThreadWatchActiveGuard::new(self.clone(), thread_id.to_string())
    }

    /// Apply a status mutation under the per-thread transition lock, then run
    /// the notification and persistence outside it.
    ///
    /// The transition lock only serializes the in-memory state snapshot and
    /// the enqueue order (so a newer transition can never publish ahead of an
    /// older one). The slow part — `send_server_notification` and the state-db
    /// write — runs on a per-thread FIFO queue after the lock is released, so a
    /// slow client or slow database can no longer block the next transition of
    /// the same thread (or a teardown waiting on `lock_status_transition`).
    /// This method still awaits its own publish job completing, so callers
    /// keep their previous "notification/persist done when I return" contract.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the per-thread transition guard is held only across the in-memory state snapshot and the enqueue; notification and persistence run on the per-thread publish queue after the lock is released"
    )]
    async fn mutate_and_publish<F>(&self, thread_id: String, mutate: F)
    where
        F: FnOnce(&mut ThreadWatchState) -> Option<ThreadStatusChangedNotification>,
    {
        // The enqueue happens while the transition lock is still held: that is
        // what fixes the publish order to the transition order. The lock is
        // released before any `.await` on the notification or the persistence
        // write, so slow I/O never blocks the next transition.
        let enqueued = {
            let transition_lock = self.transition_lock(thread_id.clone());
            let _transition_guard = transition_lock.lock().await;
            let (notification, running_turn_count) = {
                let mut state = self.state.lock().await;
                let notification = mutate(&mut state);
                let running_turn_count = state
                    .runtime_by_thread_id
                    .values()
                    .filter(|runtime| runtime.running)
                    .count();
                (notification, running_turn_count)
            };
            let _ = self.running_turn_count_tx.send(running_turn_count);

            // The transient `Waiting{Retrying}` status is live-only (not
            // persisted) but must still reach connected clients so the console
            // can show the retry. Persistable statuses keep their previous
            // broadcast+persist path.
            notification
                .and_then(|notification| self.publish_task_for(notification))
                .map(|task| self.push_publish_job(task))
        };
        let Some((queue, done_rx, became_worker)) = enqueued else {
            return;
        };
        if became_worker {
            self.drain_publish_queue(queue).await;
        }
        let _ = done_rx.await;
    }

    fn publish_queue(&self, thread_id: &str) -> Arc<StdMutex<PublishQueue>> {
        let mut queues = lock_std(&self.publish_queues);
        if let Some(queue) = queues.get(thread_id) {
            return queue.clone();
        }
        // Bound the map: drop queues whose worker is done and whose job list is
        // empty (nothing can enqueue into a queue we hold an Arc for, so a
        // queue observed idle here stays idle).
        if queues.len() >= 1024 {
            queues.retain(|_, queue| {
                let queue = lock_std(queue);
                queue.worker_running || !queue.jobs.is_empty()
            });
        }
        let queue = Arc::new(StdMutex::new(PublishQueue::default()));
        queues.insert(thread_id.to_string(), queue.clone());
        queue
    }

    /// Push one publish job onto the thread's FIFO queue without awaiting. The
    /// caller that observes an idle queue (`became_worker`) must drain it.
    fn push_publish_job(
        &self,
        task: PublishTask,
    ) -> (
        Arc<StdMutex<PublishQueue>>,
        oneshot::Receiver<()>,
        bool,
    ) {
        let queue = self.publish_queue(&task.thread_id);
        let (done_tx, done_rx) = oneshot::channel();
        let became_worker = {
            let mut queue = lock_std(&queue);
            queue.jobs.push_back(PublishJob {
                task,
                done: Some(done_tx),
            });
            let became_worker = !queue.worker_running;
            if became_worker {
                queue.worker_running = true;
            }
            became_worker
        };
        (queue, done_rx, became_worker)
    }

    async fn drain_publish_queue(&self, queue: Arc<StdMutex<PublishQueue>>) {
        struct WorkerGuard {
            manager: ThreadWatchManager,
            queue: Arc<StdMutex<PublishQueue>>,
            current: Option<PublishJob>,
            completed: bool,
        }
        impl Drop for WorkerGuard {
            fn drop(&mut self) {
                if self.completed {
                    return;
                }
                // The drain future was cancelled mid-job. Put the interrupted
                // job back at the head of the queue so its caller still gets
                // a publish. This guard is the current worker, so keep
                // `worker_running` set and spawn the replacement: clearing the
                // flag here would let a concurrent enqueue start a second
                // worker and break per-thread ordering.
                let has_pending = {
                    let mut queue = lock_std(&self.queue);
                    if let Some(job) = self.current.take() {
                        queue.jobs.push_front(job);
                    }
                    if queue.jobs.is_empty() {
                        queue.worker_running = false;
                        false
                    } else {
                        true
                    }
                };
                if has_pending {
                    let queue = self.queue.clone();
                    let manager = self.manager.clone();
                    if let Ok(handle) = tokio::runtime::Handle::try_current() {
                        handle.spawn(async move {
                            manager.drain_publish_queue(queue).await;
                        });
                    } else {
                        lock_std(&queue).worker_running = false;
                    }
                }
            }
        }
        let mut guard = WorkerGuard {
            manager: self.clone(),
            queue: queue.clone(),
            current: None,
            completed: false,
        };
        loop {
            let job = {
                let mut queue = lock_std(&queue);
                let job = queue.jobs.pop_front();
                if job.is_none() {
                    queue.worker_running = false;
                }
                job
            };
            let Some(job) = job else {
                guard.completed = true;
                return;
            };
            guard.current = Some(job);
            if let Some(job) = guard.current.as_ref() {
                self.run_publish_task(&job.task).await;
            }
            let finished = guard.current.take();
            if let Some(done) = finished.and_then(|mut job| job.done.take()) {
                let _ = done.send(());
            }
        }
    }

    async fn run_publish_task(&self, task: &PublishTask) {
        if let Some(outgoing) = &self.outgoing
            && let Some(notification) = &task.broadcast
        {
            outgoing
                .send_server_notification(ServerNotification::ThreadStatusChanged(
                    notification.clone(),
                ))
                .await;
        }
        if let Some(persist_status) = &self.persist_status
            && let Some((thread_id, lifecycle_status)) = &task.persist
        {
            persist_status(thread_id.clone(), lifecycle_status.clone()).await;
        }
    }

    pub(crate) async fn subscribe(
        &self,
        thread_id: ThreadId,
    ) -> Option<watch::Receiver<ThreadLifecycleStatus>> {
        Some(self.state.lock().await.subscribe(thread_id.to_string()))
    }

    async fn note_active_guard_released(&self, thread_id: String) {
        self.update_runtime_for_thread(&thread_id, move |runtime| {
            runtime.pending_permission_requests =
                runtime.pending_permission_requests.saturating_sub(1);
        })
        .await;
    }

    /// Synchronous release path used by `ThreadWatchActiveGuard::drop`.
    ///
    /// The in-memory decrement must happen even when the tokio runtime is
    /// shutting down (a spawned task would be dropped unrun). If the state lock
    /// is contended, return `false` so the caller can fall back to spawning.
    fn try_release_active_guard_now(&self, thread_id: &str) -> bool {
        let enqueued = {
            // Take the per-thread transition lock synchronously (both it and
            // the state lock are only held for in-memory work) so the guard's
            // decrement stays ordered with concurrent transitions.
            let transition_lock = self.transition_lock(thread_id.to_string());
            let Ok(_transition_guard) = transition_lock.try_lock() else {
                return false;
            };
            let Ok(mut state) = self.state.try_lock() else {
                return false;
            };
            let notification = state.release_permission_request(thread_id);
            let running_turn_count = state
                .runtime_by_thread_id
                .values()
                .filter(|runtime| runtime.running)
                .count();
            let _ = self.running_turn_count_tx.send(running_turn_count);
            drop(state);
            // Enqueue under the transition lock so publish order matches
            // transition order (same rule as `mutate_and_publish`).
            notification
                .and_then(|notification| self.publish_task_for(notification))
                .map(|task| self.push_publish_job(task))
        };
        if let Some((queue, _done_rx, became_worker)) = enqueued
            && became_worker
        {
            self.spawn_drain(queue);
        }
        true
    }

    /// Build the publish unit for `notification`, or `None` when neither a
    /// broadcast nor a persistence write applies (e.g. `NotLoaded`).
    fn publish_task_for(&self, notification: ThreadStatusChangedNotification) -> Option<PublishTask> {
        let thread_id = notification.thread_id.clone();
        let broadcastable = broadcastable_thread_lifecycle_status(&notification.lifecycle_status);
        let persistable =
            persistable_thread_lifecycle_status(&notification.lifecycle_status).cloned();
        if !broadcastable && persistable.is_none() {
            return None;
        }
        let broadcast = broadcastable.then_some(notification);
        let persist = persistable.and_then(|lifecycle_status| {
            match ThreadId::from_string(&thread_id) {
                Ok(thread_id) => Some((thread_id, lifecycle_status)),
                Err(err) => {
                    warn!(
                        "failed to persist thread status for invalid thread id {}: {err}",
                        thread_id
                    );
                    None
                }
            }
        });
        Some(PublishTask {
            thread_id,
            broadcast,
            persist,
        })
    }

    /// Spawn a drain worker for `queue` when no other task is draining it.
    /// Fire-and-forget: used from synchronous contexts (guard drop) that
    /// cannot await completion.
    fn spawn_drain(&self, queue: Arc<StdMutex<PublishQueue>>) {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            // No runtime to drive the drain: clear the worker flag so the queue
            // does not look permanently busy.
            lock_std(&queue).worker_running = false;
            return;
        };
        let manager = self.clone();
        handle.spawn(async move {
            manager.drain_publish_queue(queue).await;
        });
    }

    async fn update_runtime_for_thread<F>(&self, thread_id: &str, update: F)
    where
        F: FnOnce(&mut RuntimeFacts),
    {
        let thread_id = thread_id.to_string();
        self.mutate_and_publish(thread_id.clone(), move |state| {
            state.update_runtime(&thread_id, update)
        })
        .await;
    }
}

pub(crate) fn resolve_thread_status(
    status: ThreadLifecycleStatus,
    has_in_progress_turn: bool,
) -> ThreadLifecycleStatus {
    // Running-turn events can arrive before the watch runtime state is observed by
    // the listener loop. In that window we prefer to reflect a real active turn as
    // `Active` instead of `Idle`/`NotLoaded`.
    //
    // `Waiting{Retrying}` is the one exception: it is itself a live projection of
    // an in-progress turn, so an in-progress turn must not flatten it back to
    // `Active{Running}` — that would erase the retry distinction this status
    // exists to surface.
    let retrying = matches!(
        status,
        ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Retrying,
        }
    );
    if has_in_progress_turn
        && !retrying
        && matches!(
            status,
            ThreadLifecycleStatus::Waiting { .. }
                | ThreadLifecycleStatus::Final { .. }
                | ThreadLifecycleStatus::NotLoaded
        )
    {
        return ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        };
    }

    status
}

pub(crate) fn persistable_thread_lifecycle_status(
    lifecycle_status: &ThreadLifecycleStatus,
) -> Option<&ThreadLifecycleStatus> {
    match lifecycle_status {
        ThreadLifecycleStatus::NotLoaded | ThreadLifecycleStatus::Initializing => None,
        // A retry wait is a live, transient sub-state of a running turn. It must
        // never be persisted: a process that restarts mid-retry would otherwise
        // load a durable `Waiting{Retrying}` with no running turn behind it and
        // strand the thread reporting "retrying" forever.
        ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Retrying,
        } => None,
        status => Some(status),
    }
}

/// Whether a lifecycle status should be pushed to connected clients.
///
/// Identical to [`persistable_thread_lifecycle_status`] except the transient
/// `Waiting{Retrying}` sub-state, which is live-only: it is broadcast so the
/// console can show the retry, but never persisted (see above).
pub(crate) fn broadcastable_thread_lifecycle_status(
    lifecycle_status: &ThreadLifecycleStatus,
) -> bool {
    matches!(
        lifecycle_status,
        ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Retrying,
        }
    ) || persistable_thread_lifecycle_status(lifecycle_status).is_some()
}

#[derive(Default)]
struct ThreadWatchState {
    runtime_by_thread_id: HashMap<String, RuntimeFacts>,
    status_watcher_by_thread_id: HashMap<String, watch::Sender<ThreadLifecycleStatus>>,
}

impl ThreadWatchState {
    fn upsert_thread(
        &mut self,
        thread_id: String,
        emit_notification: bool,
    ) -> Option<ThreadStatusChangedNotification> {
        self.upsert_thread_with_lifecycle_status(thread_id, None, emit_notification)
    }

    fn upsert_thread_with_lifecycle_status(
        &mut self,
        thread_id: String,
        lifecycle_status: Option<ThreadLifecycleStatus>,
        emit_notification: bool,
    ) -> Option<ThreadStatusChangedNotification> {
        let previous_status = self.status_for(&thread_id);
        let runtime = self
            .runtime_by_thread_id
            .entry(thread_id.clone())
            .or_default();
        runtime.is_loaded = true;
        if let Some(lifecycle_status) = lifecycle_status.as_ref() {
            runtime.apply_lifecycle_status(lifecycle_status);
        }
        self.update_status_watcher_for_thread(&thread_id);
        if emit_notification {
            self.status_changed_notification(thread_id, previous_status)
        } else {
            None
        }
    }

    fn remove_thread(&mut self, thread_id: &str) -> Option<ThreadStatusChangedNotification> {
        let previous_status = self.status_for(thread_id);
        self.runtime_by_thread_id.remove(thread_id);
        self.update_status_watcher(thread_id, &ThreadLifecycleStatus::NotLoaded);
        // The thread is gone: drop its watcher entry unconditionally. Waiting
        // for `receiver_count() == 0` leaked the entry forever when a receiver
        // outlived `remove_thread` (the listener's `UnloadingState` can still
        // hold one), because a later receiver drop never re-enters this map.
        // Live receivers keep their own `watch::Receiver`; they just see the
        // final `NotLoaded` value and a closed channel once their last sibling
        // drops.
        self.status_watcher_by_thread_id.remove(thread_id);
        if previous_status.is_some() && previous_status != Some(ThreadLifecycleStatus::NotLoaded) {
            Some(ThreadStatusChangedNotification {
                thread_id: thread_id.to_string(),
                lifecycle_status: ThreadLifecycleStatus::NotLoaded,
            })
        } else {
            None
        }
    }

    fn update_runtime<F>(
        &mut self,
        thread_id: &str,
        mutate: F,
    ) -> Option<ThreadStatusChangedNotification>
    where
        F: FnOnce(&mut RuntimeFacts),
    {
        let previous_status = self.status_for(thread_id);
        let runtime = self
            .runtime_by_thread_id
            .entry(thread_id.to_string())
            .or_default();
        runtime.is_loaded = true;
        mutate(runtime);
        self.update_status_watcher_for_thread(thread_id);
        self.status_changed_notification(thread_id.to_string(), previous_status)
    }

    /// Decrement the pending-permission counter for `thread_id` without
    /// creating a state entry (the thread may already be gone; a stale guard
    /// must not resurrect it).
    fn release_permission_request(
        &mut self,
        thread_id: &str,
    ) -> Option<ThreadStatusChangedNotification> {
        let previous_status = self.status_for(thread_id);
        let runtime = self.runtime_by_thread_id.get_mut(thread_id)?;
        runtime.pending_permission_requests =
            runtime.pending_permission_requests.saturating_sub(1);
        self.update_status_watcher_for_thread(thread_id);
        self.status_changed_notification(thread_id.to_string(), previous_status)
    }

    fn status_for(&self, thread_id: &str) -> Option<ThreadLifecycleStatus> {
        self.runtime_by_thread_id
            .get(thread_id)
            .map(loaded_thread_status)
    }

    fn loaded_status_for_thread(&self, thread_id: &str) -> ThreadLifecycleStatus {
        self.status_for(thread_id)
            .unwrap_or(ThreadLifecycleStatus::NotLoaded)
    }

    fn subscribe(&mut self, thread_id: String) -> watch::Receiver<ThreadLifecycleStatus> {
        let status = self.loaded_status_for_thread(&thread_id);
        let sender = self
            .status_watcher_by_thread_id
            .entry(thread_id)
            .or_insert_with(|| watch::channel(status.clone()).0);
        sender.subscribe()
    }

    fn update_status_watcher_for_thread(&mut self, thread_id: &str) {
        let status = self.loaded_status_for_thread(thread_id);
        self.update_status_watcher(thread_id, &status);
    }

    fn update_status_watcher(&mut self, thread_id: &str, status: &ThreadLifecycleStatus) {
        let remove_watcher = if let Some(sender) = self.status_watcher_by_thread_id.get(thread_id) {
            let status = status.clone();
            let _ = sender.send_if_modified(|current| {
                if *current == status {
                    false
                } else {
                    *current = status;
                    true
                }
            });
            sender.receiver_count() == 0
        } else {
            false
        };
        if remove_watcher {
            self.status_watcher_by_thread_id.remove(thread_id);
        }
    }

    #[cfg(test)]
    fn watcher_count(&self) -> usize {
        self.status_watcher_by_thread_id.len()
    }

    fn status_changed_notification(
        &self,
        thread_id: String,
        previous_status: Option<ThreadLifecycleStatus>,
    ) -> Option<ThreadStatusChangedNotification> {
        let status = self.status_for(&thread_id)?;

        if previous_status.as_ref() == Some(&status) {
            return None;
        }

        Some(ThreadStatusChangedNotification {
            thread_id,
            lifecycle_status: status,
        })
    }
}

#[derive(Clone, Default)]
struct RuntimeFacts {
    is_loaded: bool,
    running: bool,
    /// The running turn is alive but currently parked on an automatic retry of
    /// a retryable upstream error. Only meaningful while `running` is true; it
    /// is cleared on the next real progress event or any terminal transition.
    retrying: bool,
    pending_permission_requests: u32,
    pending_event_subscription_count: u32,
    post_turn_wait_command: bool,
    post_turn_wait_child: bool,
    post_turn_wait_event_subscription: bool,
    has_system_error: Option<Option<String>>,
    final_status: Option<ThreadLifecycleStatus>,
}

impl RuntimeFacts {
    fn clear_active_state(&mut self) {
        self.running = false;
        self.retrying = false;
        self.pending_permission_requests = 0;
        self.pending_event_subscription_count = 0;
        self.post_turn_wait_child = false;
        self.post_turn_wait_command = false;
        self.post_turn_wait_event_subscription = false;
    }

    fn apply_lifecycle_status(&mut self, lifecycle_status: &ThreadLifecycleStatus) {
        *self = Self::default();
        match lifecycle_status {
            ThreadLifecycleStatus::NotLoaded => {}
            ThreadLifecycleStatus::Initializing => {
                self.is_loaded = true;
            }
            ThreadLifecycleStatus::Active { active_flags } => {
                self.is_loaded = true;
                self.running = active_flags.contains(&ThreadLifecycleActiveFlag::Running);
                self.pending_permission_requests =
                    if active_flags.contains(&ThreadLifecycleActiveFlag::WaitingOnApproval) {
                        1
                    } else {
                        0
                    };
            }
            ThreadLifecycleStatus::Waiting { reason } => {
                self.is_loaded = true;
                match reason {
                    ThreadLifecycleWaitReason::Child => self.post_turn_wait_child = true,
                    ThreadLifecycleWaitReason::Command => self.post_turn_wait_command = true,
                    ThreadLifecycleWaitReason::EventSubscription => {
                        self.post_turn_wait_event_subscription = true
                    }
                    // A retry wait is a live sub-state of a running turn; if a
                    // snapshot ever carries it, treat the turn as still running
                    // and waiting on a retry.
                    ThreadLifecycleWaitReason::Retrying => {
                        self.running = true;
                        self.retrying = true;
                    }
                }
            }
            ThreadLifecycleStatus::Final { .. } => {
                self.is_loaded = true;
                self.final_status = Some(lifecycle_status.clone());
            }
            ThreadLifecycleStatus::SystemError { message } => {
                self.is_loaded = true;
                self.has_system_error = Some(message.clone());
            }
        }
    }
}

fn loaded_thread_status(runtime: &RuntimeFacts) -> ThreadLifecycleStatus {
    if !runtime.is_loaded {
        return ThreadLifecycleStatus::NotLoaded;
    }

    // A running turn that is parked on an automatic retry is surfaced as
    // `Waiting{Retrying}` rather than the indistinguishable `Active{Running}`.
    // This takes precedence over the generic active/running projection so the
    // console can tell "retrying" apart from "generating". Pending approval or
    // user-input still wins below, since those are concrete blockers.
    if runtime.running
        && runtime.retrying
        && runtime.pending_permission_requests == 0
    {
        return ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Retrying,
        };
    }

    let mut active_flags = Vec::new();
    if runtime.running {
        active_flags.push(ThreadLifecycleActiveFlag::Running);
    }
    if runtime.pending_permission_requests > 0 {
        active_flags.push(ThreadLifecycleActiveFlag::WaitingOnApproval);
    }

    if runtime.running || !active_flags.is_empty() {
        return ThreadLifecycleStatus::Active { active_flags };
    }

    if let Some(message) = runtime.has_system_error.as_ref() {
        return ThreadLifecycleStatus::system_error(message.clone());
    }

    if runtime.post_turn_wait_child {
        return ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Child,
        };
    }
    if runtime.post_turn_wait_command {
        return ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Command,
        };
    }
    if let Some(
        status @ ThreadLifecycleStatus::Final {
            result:
                ThreadLifecycleFinalStatus::Cancelled | ThreadLifecycleFinalStatus::Interrupted,
        },
    ) = runtime.final_status.as_ref()
    {
        return status.clone();
    }
    if runtime.pending_event_subscription_count > 0 || runtime.post_turn_wait_event_subscription {
        return ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        };
    }

    if let Some(status) = runtime.final_status.as_ref() {
        return status.clone();
    }

    ThreadLifecycleStatus::Final {
        result: ThreadLifecycleFinalStatus::Completed {
            last_agent_message: None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use utils_absolute_path::test_support::PathBufExt;
    use utils_absolute_path::test_support::test_path_buf;
    use pretty_assertions::assert_eq;
    use tokio::time::Duration;
    use tokio::time::timeout;

    const INTERACTIVE_THREAD_ID: &str = "00000000-0000-0000-0000-000000000001";
    const NON_INTERACTIVE_THREAD_ID: &str = "00000000-0000-0000-0000-000000000002";

    #[tokio::test]
    async fn loaded_status_defaults_to_not_loaded_for_untracked_threads() {
        let manager = ThreadWatchManager::new();

        assert_eq!(
            manager
                .loaded_status_for_thread("00000000-0000-0000-0000-000000000003")
                .await,
            ThreadLifecycleStatus::NotLoaded,
        );
    }

    #[tokio::test]
    async fn tracks_non_interactive_thread_status() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                NON_INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::AppServer,
            ))
            .await;

        manager.note_turn_started(NON_INTERACTIVE_THREAD_ID).await;

        assert_eq!(
            manager
                .loaded_status_for_thread(NON_INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
    }

    #[tokio::test]
    async fn retrying_turn_projects_waiting_retrying_until_progress_clears_it() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );

        // A scheduled retry turns the same running turn into an observable
        // `Waiting{Retrying}` instead of the indistinguishable `Active{Running}`.
        manager.note_retrying(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Retrying,
            },
        );

        // The next real progress event clears it back to a running turn.
        manager.clear_retrying(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
    }

    #[tokio::test]
    async fn retrying_is_a_noop_when_no_turn_is_running() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done".to_string()),
                None,
                false,
                false,
                false,
            )
            .await;

        // A late retry fact after the turn settled must not resurrect a waiting
        // projection.
        manager.note_retrying(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string())),
        );
    }

    #[tokio::test]
    async fn terminal_transition_clears_retrying() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager.note_retrying(INTERACTIVE_THREAD_ID).await;
        manager
            .note_turn_interrupted(
                INTERACTIVE_THREAD_ID,
                ThreadLifecycleFinalStatus::Cancelled,
            )
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Cancelled,
            },
        );
    }

    #[tokio::test]
    async fn persisted_active_status_initializes_loaded_thread_as_active() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread_silently_with_lifecycle_status(
                test_thread(
                    INTERACTIVE_THREAD_ID,
                    app_server_protocol::SessionSource::Cli,
                ),
                Some(ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                }),
            )
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
        assert_eq!(manager.running_turn_count().await, 1);
    }

    #[tokio::test]
    async fn persisted_interrupted_status_survives_loaded_status_projection() {
        let manager = ThreadWatchManager::new();
        let interrupted = ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        };
        manager
            .upsert_thread_silently_with_lifecycle_status(
                test_thread(
                    INTERACTIVE_THREAD_ID,
                    app_server_protocol::SessionSource::Cli,
                ),
                Some(interrupted.clone()),
            )
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            interrupted,
        );
    }

    #[tokio::test]
    async fn turn_interrupted_projects_final_interrupted_until_continuation_starts() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_turn_interrupted(
                INTERACTIVE_THREAD_ID,
                ThreadLifecycleFinalStatus::Interrupted,
            )
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            },
        );

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
    }

    #[tokio::test]
    async fn status_updates_track_single_thread() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );

        let permission_guard = manager
            .note_permission_requested(INTERACTIVE_THREAD_ID)
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![
                    ThreadLifecycleActiveFlag::Running,
                    ThreadLifecycleActiveFlag::WaitingOnApproval,
                ],
            },
        );

        drop(permission_guard);
        wait_for_status(
            &manager,
            INTERACTIVE_THREAD_ID,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        )
        .await;

        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done".to_string()),
                None,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ false,
            )
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string())),
        );
    }

    #[tokio::test]
    async fn event_subscriptions_keep_thread_subscription_idle_after_turn_completion() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 2)
            .await;
        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done".to_string()),
                None,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ true,
            )
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription
            },
        );

        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 0)
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string())),
        );
    }

    #[tokio::test]
    async fn post_turn_command_wait_overrides_event_subscription_idle() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 1)
            .await;
        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                None,
                None,
                /*wait_child*/ false,
                /*wait_command*/ true,
                /*wait_event_subscription*/ true,
            )
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Command
            },
        );
    }

    #[tokio::test]
    async fn turn_completion_discards_stale_active_runtime_status() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done".to_string()),
                None,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ false,
            )
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string())),
        );

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
    }

    #[test]
    fn resolves_in_progress_turn_to_active_status() {
        let status = resolve_thread_status(
            ThreadLifecycleStatus::completed(None),
            /*has_in_progress_turn*/ true,
        );
        assert_eq!(
            status,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            }
        );

        let status = resolve_thread_status(
            ThreadLifecycleStatus::NotLoaded,
            /*has_in_progress_turn*/ true,
        );
        assert_eq!(
            status,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            }
        );
    }

    #[test]
    fn keeps_status_when_no_in_progress_turn() {
        assert_eq!(
            resolve_thread_status(
                ThreadLifecycleStatus::completed(None),
                /*has_in_progress_turn*/ false
            ),
            ThreadLifecycleStatus::completed(None)
        );
        assert_eq!(
            resolve_thread_status(
                ThreadLifecycleStatus::system_error(None),
                /*has_in_progress_turn*/ false
            ),
            ThreadLifecycleStatus::system_error(None)
        );
    }

    #[test]
    fn resolve_preserves_waiting_retrying_for_in_progress_turn() {
        let retrying = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Retrying,
        };
        // A live retry is itself an in-progress-turn projection; it must not be
        // flattened back to `Active{Running}` (that would hide the retry).
        assert_eq!(
            resolve_thread_status(retrying.clone(), /*has_in_progress_turn*/ true),
            retrying
        );
    }

    #[test]
    fn retrying_is_broadcastable_but_not_persistable() {
        let retrying = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Retrying,
        };
        assert!(broadcastable_thread_lifecycle_status(&retrying));
        assert_eq!(persistable_thread_lifecycle_status(&retrying), None);

        let waiting_event = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        };
        assert!(broadcastable_thread_lifecycle_status(&waiting_event));
        assert_eq!(
            persistable_thread_lifecycle_status(&waiting_event),
            Some(&waiting_event)
        );

        assert!(!broadcastable_thread_lifecycle_status(
            &ThreadLifecycleStatus::NotLoaded
        ));
    }

    #[tokio::test]
    async fn system_error_sets_idle_flag_until_next_turn() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_system_error(INTERACTIVE_THREAD_ID, Some("runtime failed".to_string()))
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::system_error(Some("runtime failed".to_string())),
        );

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
    }

    #[tokio::test]
    async fn system_error_overrides_active_event_subscription_wait() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 1)
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription
            },
        );

        manager
            .note_system_error(INTERACTIVE_THREAD_ID, Some("runtime failed".to_string()))
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::system_error(Some("runtime failed".to_string())),
        );
    }

    #[tokio::test]
    async fn shutdown_persists_terminal_shutdown_status() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_thread_shutdown(INTERACTIVE_THREAD_ID, ThreadLifecycleFinalStatus::Shutdown)
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Shutdown,
            },
        );
    }

    #[tokio::test]
    async fn shutdown_cleanup_preserves_interruption() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_turn_interrupted(
                INTERACTIVE_THREAD_ID,
                ThreadLifecycleFinalStatus::Interrupted,
            )
            .await;
        manager
            .note_thread_shutdown(INTERACTIVE_THREAD_ID, ThreadLifecycleFinalStatus::Shutdown)
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            },
        );
        assert_eq!(manager.running_turn_count().await, 0);
    }

    #[tokio::test]
    async fn shutdown_cleanup_preserves_completed_turn() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done".to_string()),
                None,
                false,
                false,
                false,
            )
            .await;
        manager
            .note_thread_shutdown(INTERACTIVE_THREAD_ID, ThreadLifecycleFinalStatus::Shutdown)
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string())),
        );
        assert_eq!(manager.running_turn_count().await, 0);
    }

    #[tokio::test]
    async fn shutdown_cleanup_preserves_errored_turn() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                None,
                Some("failed".to_string()),
                false,
                false,
                false,
            )
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::errored(Some("failed".to_string())),
        );
        manager
            .note_thread_shutdown(INTERACTIVE_THREAD_ID, ThreadLifecycleFinalStatus::Shutdown)
            .await;
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::errored(Some("failed".to_string())),
        );
    }

    #[tokio::test]
    async fn shutdown_cleanup_preserves_outcomes_in_both_sqlite_columns() {
        use sqlx::Connection;

        let home = tempfile::tempdir().expect("temporary state directory");
        let db = state::StateRuntime::init(home.path().to_path_buf(), "test".to_string())
            .await
            .expect("initialize real state database");
        let mut reader = sqlx::SqliteConnection::connect_with(
            &sqlx::sqlite::SqliteConnectOptions::new()
                .filename(state::state_db_path(home.path()))
                .read_only(true),
        )
        .await
        .expect("open independent SQLite reader");
        let outcomes = [
            ThreadLifecycleStatus::errored(Some(
                "tool execution outcome is ambiguous: checkpoint ENOSPC".to_string(),
            )),
            ThreadLifecycleStatus::errored(Some(String::new())),
            ThreadLifecycleStatus::errored(None),
            ThreadLifecycleStatus::system_error(Some("checkpoint failed".to_string())),
            ThreadLifecycleStatus::system_error(Some(String::new())),
            ThreadLifecycleStatus::system_error(None),
            ThreadLifecycleStatus::completed(Some("done".to_string())),
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            },
        ];
        let mut cases = Vec::new();
        for outcome in outcomes {
            for with_waits in [false, true] {
                cases.push((
                    outcome.clone(),
                    with_waits,
                    false,
                    ThreadLifecycleFinalStatus::Shutdown,
                    outcome.clone(),
                ));
            }
        }
        for result in [
            ThreadLifecycleFinalStatus::Shutdown,
            ThreadLifecycleFinalStatus::Interrupted,
        ] {
            cases.push((
                ThreadLifecycleStatus::system_error(Some("stale active error".to_string())),
                true,
                true,
                result.clone(),
                ThreadLifecycleStatus::Final { result },
            ));
        }
        // Idle rows cover unchanged cleanup and transitions from stale waits.
        // Active rows must replace stale errors with the actual shutdown result.
        for (outcome, with_waits, running, result, expected_outcome) in cases {
            let thread_id = ThreadId::new();
            let thread_key = thread_id.to_string();
            let metadata = state::ThreadMetadataBuilder::new(
                thread_id,
                home.path().join(format!("{thread_id}.jsonl")),
                chrono::Utc::now(),
                protocol::protocol::SessionSource::Cli,
            )
            .build("test");
            db.upsert_thread(&metadata).await.expect("insert thread");
            let (outgoing_tx, _outgoing_rx) = mpsc::channel(32);
            let manager = ThreadWatchManager::new_with_outgoing_and_state_db(
                Arc::new(OutgoingMessageSender::new(
                    outgoing_tx,
                    analytics::AnalyticsEventsClient::disabled(),
                )),
                Some(db.clone()),
            );
            manager
                .update_runtime_for_thread(&thread_key, |runtime| {
                    runtime.apply_lifecycle_status(&outcome);
                    // A system error can overlay an older completed outcome.
                    // Keep its higher-priority fact and message during cleanup.
                    if runtime.has_system_error.is_some() {
                        runtime.final_status = Some(ThreadLifecycleStatus::completed(Some(
                            "older completion".to_string(),
                        )));
                    }
                })
                .await;
            let original = serde_json::to_string(&outcome).expect("serialize outcome");
            let baseline: (String, String) = sqlx::query_as(
                "SELECT thread_status, last_run_status FROM threads WHERE id = ?",
            )
            .bind(&thread_key)
            .fetch_one(&mut reader)
            .await
            .expect("read original persisted outcome");
            assert_eq!(baseline, (original.clone(), original));
            manager
                .update_runtime_for_thread(&thread_key, |runtime| {
                    runtime.running = running;
                    runtime.pending_permission_requests = u32::from(with_waits);
                    runtime.pending_event_subscription_count = u32::from(with_waits);
                    runtime.post_turn_wait_child = with_waits;
                    runtime.post_turn_wait_command = with_waits;
                    runtime.post_turn_wait_event_subscription = with_waits;
                })
                .await;
            manager.note_thread_shutdown(&thread_key, result).await;
            assert_eq!(
                manager.loaded_status_for_thread(&thread_key).await,
                expected_outcome,
                "running={running}, with_waits={with_waits}"
            );
            let expected =
                serde_json::to_string(&expected_outcome).expect("serialize expected outcome");
            let columns: (String, String) = sqlx::query_as(
                "SELECT thread_status, last_run_status FROM threads WHERE id = ?",
            )
            .bind(&thread_key)
            .fetch_one(&mut reader)
            .await
            .expect("read both columns after real manager writeback");
            assert_eq!(
                columns,
                (expected.clone(), expected),
                "running={running}, with_waits={with_waits}"
            );
            let facts = manager.state.lock().await.runtime_by_thread_id[&thread_key].clone();
            if running {
                assert_eq!(facts.has_system_error, None);
            } else if let ThreadLifecycleStatus::SystemError { message } = &outcome {
                assert_eq!(facts.has_system_error, Some(message.clone()));
                assert_eq!(
                    facts.final_status,
                    Some(ThreadLifecycleStatus::completed(Some(
                        "older completion".to_string()
                    )))
                );
            } else {
                assert_eq!(facts.has_system_error, None);
                assert_eq!(facts.final_status, Some(outcome));
            }
            assert!(!facts.running);
            assert_eq!(facts.pending_permission_requests, 0);
            assert_eq!(facts.pending_event_subscription_count, 0);
            assert!(!facts.post_turn_wait_child);
            assert!(!facts.post_turn_wait_command);
            assert!(!facts.post_turn_wait_event_subscription);
        }
    }

    #[tokio::test]
    async fn has_running_turns_tracks_runtime_running_flag_only() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        assert_eq!(manager.running_turn_count().await, 0);

        let _permission_guard = manager
            .note_permission_requested(INTERACTIVE_THREAD_ID)
            .await;
        assert_eq!(manager.running_turn_count().await, 0);

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(manager.running_turn_count().await, 1);

        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                None,
                None,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ false,
            )
            .await;
        assert_eq!(manager.running_turn_count().await, 0);
    }

    #[tokio::test]
    async fn status_change_emits_notification() {
        let (outgoing_tx, mut outgoing_rx) = mpsc::channel(8);
        let manager = ThreadWatchManager::new_with_outgoing(Arc::new(OutgoingMessageSender::new(
            outgoing_tx,
            analytics::AnalyticsEventsClient::disabled(),
        )));

        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx).await,
            ThreadStatusChangedNotification {
                thread_id: INTERACTIVE_THREAD_ID.to_string(),
                lifecycle_status: ThreadLifecycleStatus::completed(None),
            },
        );

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx).await,
            ThreadStatusChangedNotification {
                thread_id: INTERACTIVE_THREAD_ID.to_string(),
                lifecycle_status: ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
            },
        );

        manager.remove_thread(INTERACTIVE_THREAD_ID).await;
        assert!(
            timeout(Duration::from_millis(100), outgoing_rx.recv())
                .await
                .is_err(),
            "loaded-cache NotLoaded should not be emitted as a client status notification"
        );
    }

    #[tokio::test]
    async fn transition_writeback_persists_activity_waits_outcomes_and_shutdown() {
        let (outgoing_tx, _outgoing_rx) = mpsc::channel(32);
        let (persisted_tx, mut persisted_rx) = mpsc::channel(32);
        let persist_status: PersistThreadStatusFn = Arc::new(
            move |thread_id: ThreadId, lifecycle_status: ThreadLifecycleStatus| {
                let persisted_tx = persisted_tx.clone();
                Box::pin(async move {
                    persisted_tx
                        .send((thread_id, lifecycle_status))
                        .await
                        .expect("persisted status receiver should stay open");
                })
            },
        );
        let manager = ThreadWatchManager::new_with_outgoing_and_persist_status(
            Arc::new(OutgoingMessageSender::new(
                outgoing_tx,
                analytics::AnalyticsEventsClient::disabled(),
            )),
            Some(persist_status),
        );

        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::completed(None),
            ),
        );

        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 1)
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::EventSubscription,
                },
            ),
        );

        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 0)
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::completed(None),
            ),
        );

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
            ),
        );

        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done".to_string()),
                None,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ false,
            )
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::completed(Some("done".to_string())),
            ),
        );

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
            ),
        );

        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done after command".to_string()),
                None,
                /*wait_child*/ false,
                /*wait_command*/ true,
                /*wait_event_subscription*/ false,
            )
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Command,
                },
            ),
        );

        manager
            .note_live_runtime_status(
                INTERACTIVE_THREAD_ID,
                /*active*/ false,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ false,
            )
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::completed(Some("done after command".to_string())),
            ),
        );

        manager
            .note_system_error(INTERACTIVE_THREAD_ID, Some("runtime failed".to_string()))
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(INTERACTIVE_THREAD_ID)
                    .expect("interactive thread id should parse"),
                ThreadLifecycleStatus::system_error(Some("runtime failed".to_string())),
            ),
        );

        manager
            .note_thread_shutdown(INTERACTIVE_THREAD_ID, ThreadLifecycleFinalStatus::Shutdown)
            .await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            ThreadLifecycleStatus::system_error(Some("runtime failed".to_string())),
        );
        assert!(
            timeout(Duration::from_millis(100), persisted_rx.recv())
                .await
                .is_err(),
            "unchanged error must not be rewritten by session cleanup"
        );

        manager.remove_thread(INTERACTIVE_THREAD_ID).await;
        assert!(
            timeout(Duration::from_millis(100), persisted_rx.recv())
                .await
                .is_err(),
            "loaded-cache NotLoaded should not be persisted as thread_status"
        );
    }

    #[tokio::test]
    async fn passive_subscription_restore_preserves_restart_until_new_turn() {
        let manager = ThreadWatchManager::new();
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        manager.note_turn_interrupted(
            INTERACTIVE_THREAD_ID,
            ThreadLifecycleFinalStatus::Interrupted,
        ).await;
        manager.note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 1).await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            },
        );
        manager.note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 0).await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            },
        );
        manager.note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 1).await;
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
        manager.note_turn_completed(
            INTERACTIVE_THREAD_ID, None, None, false, false, true,
        ).await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            },
        );
        manager.note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 0).await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            ThreadLifecycleStatus::completed(None),
        );
        manager.note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 1).await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            },
        );
    }

    #[tokio::test]
    async fn external_restart_projection_cannot_overtake_new_turn_persistence() {
        let (outgoing_tx, _outgoing_rx) = mpsc::channel(32);
        let (persisted_tx, mut persisted_rx) = mpsc::channel(32);
        let persist_status: PersistThreadStatusFn = Arc::new(move |thread_id, status| {
            let persisted_tx = persisted_tx.clone();
            Box::pin(async move {
                persisted_tx.send((thread_id, status)).await.unwrap();
            })
        });
        let manager = ThreadWatchManager::new_with_outgoing_and_persist_status(
            Arc::new(OutgoingMessageSender::new(
                outgoing_tx,
                analytics::AnalyticsEventsClient::disabled(),
            )),
            Some(persist_status.clone()),
        );
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        let _ = recv_persisted_status(&mut persisted_rx).await;
        manager
            .note_thread_shutdown(
                INTERACTIVE_THREAD_ID,
                ThreadLifecycleFinalStatus::Interrupted,
            )
            .await;
        let (_, restart) = recv_persisted_status(&mut persisted_rx).await;
        assert!(matches!(
            restart,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Interrupted,
            }
        ));

        // The ops projection owns this same guard from snapshot through write.
        let projection_guard = manager
            .lock_status_transition(INTERACTIVE_THREAD_ID.to_string())
            .await;
        let old_snapshot = manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await;
        let (waiting_tx, waiting_rx) = tokio::sync::oneshot::channel();
        let next_turn = {
            let manager = manager.clone();
            tokio::spawn(async move {
                let mut transition =
                    Box::pin(manager.note_turn_started(INTERACTIVE_THREAD_ID));
                std::future::poll_fn(|cx| {
                    assert!(std::future::Future::poll(transition.as_mut(), cx).is_pending());
                    std::task::Poll::Ready(())
                })
                .await;
                waiting_tx.send(()).unwrap();
                transition.await;
            })
        };
        waiting_rx.await.unwrap();
        assert!(
            persisted_rx.try_recv().is_err(),
            "new turn must not persist ahead of the old projection"
        );
        persist_status(
            ThreadId::from_string(INTERACTIVE_THREAD_ID).unwrap(),
            old_snapshot,
        )
        .await;
        assert_eq!(recv_persisted_status(&mut persisted_rx).await.1, restart);
        drop(projection_guard);
        next_turn.await.unwrap();
        let active = recv_persisted_status(&mut persisted_rx).await.1;
        assert_eq!(
            active,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );

        // A later projection starts from the new owner fact, never the old restart.
        let _projection_guard = manager
            .lock_status_transition(INTERACTIVE_THREAD_ID.to_string())
            .await;
        assert_eq!(
            manager.loaded_status_for_thread(INTERACTIVE_THREAD_ID).await,
            active,
        );
    }

    #[tokio::test]
    async fn completed_transition_after_active_persists_canonical_completed_status() {
        let (outgoing_tx, _outgoing_rx) = mpsc::channel(8);
        let (persisted_tx, mut persisted_rx) = mpsc::channel(8);
        let persist_status: PersistThreadStatusFn = Arc::new(
            move |thread_id: ThreadId, lifecycle_status: ThreadLifecycleStatus| {
                let persisted_tx = persisted_tx.clone();
                Box::pin(async move {
                    persisted_tx
                        .send((thread_id, lifecycle_status))
                        .await
                        .expect("persisted status receiver should stay open");
                })
            },
        );
        let manager = ThreadWatchManager::new_with_outgoing_and_persist_status(
            Arc::new(OutgoingMessageSender::new(
                outgoing_tx,
                analytics::AnalyticsEventsClient::disabled(),
            )),
            Some(persist_status),
        );
        let thread_id = ThreadId::from_string(INTERACTIVE_THREAD_ID)
            .expect("interactive thread id should parse");

        manager
            .mutate_and_publish(INTERACTIVE_THREAD_ID.to_string(), |state| {
                state.upsert_thread_with_lifecycle_status(
                    INTERACTIVE_THREAD_ID.to_string(),
                    Some(ThreadLifecycleStatus::Active {
                        active_flags: vec![ThreadLifecycleActiveFlag::Running],
                    }),
                    /*emit_notification*/ true,
                )
            })
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                thread_id.clone(),
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
            ),
        );

        manager
            .mutate_and_publish(INTERACTIVE_THREAD_ID.to_string(), |state| {
                state.upsert_thread_with_lifecycle_status(
                    INTERACTIVE_THREAD_ID.to_string(),
                    Some(ThreadLifecycleStatus::completed(Some("done".to_string()))),
                    /*emit_notification*/ true,
                )
            })
            .await;
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                thread_id.clone(),
                ThreadLifecycleStatus::completed(Some("done".to_string())),
            ),
        );
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
    }

    #[tokio::test]
    async fn concurrent_transitions_publish_in_same_thread_order() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::atomic::Ordering;
        use tokio::sync::Notify;

        let (outgoing_tx, mut outgoing_rx) = mpsc::channel(8);
        let persisted = Arc::new(Mutex::new(Vec::new()));
        let persist_call_count = Arc::new(AtomicUsize::new(0));
        let first_persist_started = Arc::new(Notify::new());
        let release_first_persist = Arc::new(Notify::new());
        let persist_status: PersistThreadStatusFn = Arc::new({
            let persisted = persisted.clone();
            let persist_call_count = persist_call_count.clone();
            let first_persist_started = first_persist_started.clone();
            let release_first_persist = release_first_persist.clone();
            move |_thread_id: ThreadId, lifecycle_status: ThreadLifecycleStatus| {
                let persisted = persisted.clone();
                let persist_call_count = persist_call_count.clone();
                let first_persist_started = first_persist_started.clone();
                let release_first_persist = release_first_persist.clone();
                Box::pin(async move {
                    if persist_call_count.fetch_add(1, Ordering::SeqCst) == 0 {
                        first_persist_started.notify_one();
                        release_first_persist.notified().await;
                    }
                    persisted.lock().await.push(lifecycle_status);
                })
            }
        });
        let manager = ThreadWatchManager::new_with_outgoing_and_persist_status(
            Arc::new(OutgoingMessageSender::new(
                outgoing_tx,
                analytics::AnalyticsEventsClient::disabled(),
            )),
            Some(persist_status),
        );
        manager
            .upsert_thread_silently(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        let waiting_transition = {
            let manager = manager.clone();
            tokio::spawn(async move {
                manager
                    .note_turn_completed(
                        INTERACTIVE_THREAD_ID,
                        Some("done".to_string()),
                        None,
                        /*wait_child*/ false,
                        /*wait_command*/ true,
                        /*wait_event_subscription*/ false,
                    )
                    .await;
            })
        };
        first_persist_started.notified().await;
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx)
                .await
                .lifecycle_status,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Command,
            },
            "live status notification must not wait for persisted baseline writeback"
        );

        let completed_transition = {
            let manager = manager.clone();
            tokio::spawn(async move {
                manager
                    .note_live_runtime_status(
                        INTERACTIVE_THREAD_ID,
                        /*active*/ false,
                        /*wait_child*/ false,
                        /*wait_command*/ false,
                        /*wait_event_subscription*/ false,
                    )
                    .await;
            })
        };
        tokio::task::yield_now().await;
        assert!(
            !completed_transition.is_finished(),
            "newer same-thread transition must wait for the earlier publish chain"
        );
        assert!(
            persisted.lock().await.is_empty(),
            "the delayed first persistence should still be pending"
        );

        release_first_persist.notify_one();
        waiting_transition
            .await
            .expect("waiting transition should finish");
        completed_transition
            .await
            .expect("completed transition should finish");

        assert_eq!(
            *persisted.lock().await,
            vec![
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Command,
                },
                ThreadLifecycleStatus::completed(Some("done".to_string())),
            ]
        );
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx)
                .await
                .lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
    }

    #[tokio::test]
    async fn subscription_callbacks_read_latest_count_after_entering_transition_order() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::atomic::Ordering;

        let (outgoing_tx, mut outgoing_rx) = mpsc::channel(8);
        let (persisted_tx, mut persisted_rx) = mpsc::channel(8);
        let persist_status: PersistThreadStatusFn = Arc::new(
            move |thread_id: ThreadId, lifecycle_status: ThreadLifecycleStatus| {
                let persisted_tx = persisted_tx.clone();
                Box::pin(async move {
                    persisted_tx
                        .send((thread_id, lifecycle_status))
                        .await
                        .expect("persisted status receiver should stay open");
                })
            },
        );
        let manager = ThreadWatchManager::new_with_outgoing_and_persist_status(
            Arc::new(OutgoingMessageSender::new(
                outgoing_tx,
                analytics::AnalyticsEventsClient::disabled(),
            )),
            Some(persist_status),
        );
        manager
            .upsert_thread_silently(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager
            .note_turn_completed(
                INTERACTIVE_THREAD_ID,
                Some("done".to_string()),
                None,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ true,
            )
            .await;
        let _ = recv_persisted_status(&mut persisted_rx).await;
        let _ = recv_status_changed_notification(&mut outgoing_rx).await;

        let latest_active_count = Arc::new(AtomicUsize::new(0));
        for _ in 0..2 {
            let latest_active_count = latest_active_count.clone();
            manager
                .refresh_active_event_subscriptions(INTERACTIVE_THREAD_ID, move || {
                    latest_active_count.load(Ordering::SeqCst)
                })
                .await;
        }

        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await.1,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx)
                .await
                .lifecycle_status,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
        assert!(
            timeout(Duration::from_millis(100), persisted_rx.recv())
                .await
                .is_err(),
            "a stale callback must reread the latest zero count and stay a no-op"
        );
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(Some("done".to_string()))
        );
    }

    #[tokio::test]
    async fn blocked_persist_does_not_serialize_unrelated_threads() {
        use tokio::sync::Notify;

        let (outgoing_tx, _outgoing_rx) = mpsc::channel(8);
        let (persisted_tx, mut persisted_rx) = mpsc::channel(8);
        let blocked_persist_started = Arc::new(Notify::new());
        let release_blocked_persist = Arc::new(Notify::new());
        let blocked_thread_id =
            ThreadId::from_string(INTERACTIVE_THREAD_ID).expect("thread id should parse");
        let persist_status: PersistThreadStatusFn = Arc::new({
            let blocked_persist_started = blocked_persist_started.clone();
            let release_blocked_persist = release_blocked_persist.clone();
            move |thread_id: ThreadId, lifecycle_status: ThreadLifecycleStatus| {
                let persisted_tx = persisted_tx.clone();
                let blocked_persist_started = blocked_persist_started.clone();
                let release_blocked_persist = release_blocked_persist.clone();
                let blocked_thread_id = blocked_thread_id.clone();
                Box::pin(async move {
                    if thread_id == blocked_thread_id {
                        blocked_persist_started.notify_one();
                        release_blocked_persist.notified().await;
                    }
                    persisted_tx
                        .send((thread_id, lifecycle_status))
                        .await
                        .expect("persisted status receiver should stay open");
                })
            }
        });
        let manager = ThreadWatchManager::new_with_outgoing_and_persist_status(
            Arc::new(OutgoingMessageSender::new(
                outgoing_tx,
                analytics::AnalyticsEventsClient::disabled(),
            )),
            Some(persist_status),
        );
        manager
            .upsert_thread_silently(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager
            .upsert_thread_silently(test_thread(
                NON_INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        let blocked_transition = {
            let manager = manager.clone();
            tokio::spawn(async move {
                manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
            })
        };
        blocked_persist_started.notified().await;

        timeout(
            Duration::from_secs(1),
            manager.note_turn_started(NON_INTERACTIVE_THREAD_ID),
        )
        .await
        .expect("an unrelated thread transition should not wait for the blocked persist");
        assert_eq!(
            recv_persisted_status(&mut persisted_rx).await,
            (
                ThreadId::from_string(NON_INTERACTIVE_THREAD_ID).expect("thread id should parse"),
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
            )
        );

        release_blocked_persist.notify_one();
        blocked_transition
            .await
            .expect("blocked transition should finish after release");
    }

    #[tokio::test]
    async fn transition_lock_registry_prunes_inactive_keys() {
        let manager = ThreadWatchManager::new();

        for index in 0..=1024 {
            drop(manager.transition_lock(format!("thread-{index}")));
        }

        assert!(
            manager.retained_transition_lock_key_count() <= 2,
            "inactive weak lock entries should be pruned at the bounded threshold"
        );
    }

    #[tokio::test]
    async fn event_subscription_count_changes_emit_status_notifications() {
        let (outgoing_tx, mut outgoing_rx) = mpsc::channel(8);
        let manager = ThreadWatchManager::new_with_outgoing(Arc::new(OutgoingMessageSender::new(
            outgoing_tx,
            analytics::AnalyticsEventsClient::disabled(),
        )));

        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx).await,
            ThreadStatusChangedNotification {
                thread_id: INTERACTIVE_THREAD_ID.to_string(),
                lifecycle_status: ThreadLifecycleStatus::completed(None),
            },
        );

        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 1)
            .await;
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx).await,
            ThreadStatusChangedNotification {
                thread_id: INTERACTIVE_THREAD_ID.to_string(),
                lifecycle_status: ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::EventSubscription
                },
            },
        );

        manager
            .note_active_event_subscriptions(INTERACTIVE_THREAD_ID, 0)
            .await;
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx).await,
            ThreadStatusChangedNotification {
                thread_id: INTERACTIVE_THREAD_ID.to_string(),
                lifecycle_status: ThreadLifecycleStatus::completed(None),
            },
        );
    }

    #[tokio::test]
    async fn silent_upsert_skips_initial_notification() {
        let (outgoing_tx, mut outgoing_rx) = mpsc::channel(8);
        let manager = ThreadWatchManager::new_with_outgoing(Arc::new(OutgoingMessageSender::new(
            outgoing_tx,
            analytics::AnalyticsEventsClient::disabled(),
        )));

        manager
            .upsert_thread_silently(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::completed(None),
        );
        assert!(
            timeout(Duration::from_millis(100), outgoing_rx.recv())
                .await
                .is_err(),
            "silent upsert should not emit thread/status/changed"
        );

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            recv_status_changed_notification(&mut outgoing_rx).await,
            ThreadStatusChangedNotification {
                thread_id: INTERACTIVE_THREAD_ID.to_string(),
                lifecycle_status: ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
            },
        );
    }

    #[tokio::test]
    async fn status_watchers_receive_only_their_thread_updates() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager
            .upsert_thread(test_thread(
                NON_INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::AppServer,
            ))
            .await;
        let interactive_thread_id = ThreadId::from_string(INTERACTIVE_THREAD_ID)
            .expect("interactive thread id should parse");
        let non_interactive_thread_id = ThreadId::from_string(NON_INTERACTIVE_THREAD_ID)
            .expect("non-interactive thread id should parse");
        let mut interactive_rx = manager
            .subscribe(interactive_thread_id)
            .await
            .expect("interactive status watcher should subscribe");
        let mut non_interactive_rx = manager
            .subscribe(non_interactive_thread_id)
            .await
            .expect("non-interactive status watcher should subscribe");

        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;

        timeout(Duration::from_secs(1), interactive_rx.changed())
            .await
            .expect("timed out waiting for interactive status update")
            .expect("interactive status watcher should remain open");
        assert_eq!(
            *interactive_rx.borrow(),
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
        assert!(
            timeout(Duration::from_millis(100), non_interactive_rx.changed())
                .await
                .is_err(),
            "unrelated thread watcher should not receive an update"
        );
        assert_eq!(
            *non_interactive_rx.borrow(),
            ThreadLifecycleStatus::completed(None)
        );
    }

    #[tokio::test]
    async fn remove_thread_drops_watcher_even_when_receiver_outlives_it() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        let thread_id = ThreadId::from_string(INTERACTIVE_THREAD_ID)
            .expect("interactive thread id should parse");
        let mut rx = manager
            .subscribe(thread_id)
            .await
            .expect("watcher should subscribe");
        assert_eq!(manager.state.lock().await.watcher_count(), 1);

        // A receiver outliving remove_thread (the listener's UnloadingState can
        // still hold one) must not leak the watcher entry.
        manager.remove_thread(INTERACTIVE_THREAD_ID).await;
        assert_eq!(
            manager.state.lock().await.watcher_count(),
            0,
            "remove_thread must drop the watcher entry even with a live receiver"
        );

        // The receiver still observes the final NotLoaded value; dropping it
        // leaves nothing behind.
        let _ = rx.changed().await;
        assert_eq!(*rx.borrow(), ThreadLifecycleStatus::NotLoaded);
        drop(rx);
        assert_eq!(manager.state.lock().await.watcher_count(), 0);
    }

    #[tokio::test]
    async fn permission_guard_drop_applies_synchronously_without_yielding() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
        let guard = manager
            .note_permission_requested(INTERACTIVE_THREAD_ID)
            .await;
        assert_eq!(
            manager
                .state
                .lock()
                .await
                .runtime_by_thread_id[INTERACTIVE_THREAD_ID]
                .pending_permission_requests,
            1
        );

        // Drop must decrement in memory right now, not via a spawned task that
        // a shutting-down runtime would discard.
        drop(guard);
        {
            let state = manager
                .state
                .try_lock()
                .expect("state lock must be free right after drop");
            assert_eq!(
                state.runtime_by_thread_id[INTERACTIVE_THREAD_ID].pending_permission_requests,
                0
            );
        }
        assert_eq!(
            manager
                .loaded_status_for_thread(INTERACTIVE_THREAD_ID)
                .await,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );
    }

    #[tokio::test]
    async fn permission_guard_drop_after_remove_does_not_resurrect_thread() {
        let manager = ThreadWatchManager::new();
        manager
            .upsert_thread(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;
        let guard = manager
            .note_permission_requested(INTERACTIVE_THREAD_ID)
            .await;
        manager.remove_thread(INTERACTIVE_THREAD_ID).await;
        drop(guard);
        let state = manager.state.try_lock().expect("state lock free");
        assert!(
            !state.runtime_by_thread_id.contains_key(INTERACTIVE_THREAD_ID),
            "a stale guard must not recreate a removed thread's runtime facts"
        );
    }

    #[tokio::test]
    async fn blocked_persist_does_not_block_next_transition_or_transition_lock() {
        use std::sync::atomic::AtomicUsize;
        use std::sync::atomic::Ordering;
        use tokio::sync::Notify;

        let (outgoing_tx, _outgoing_rx) = mpsc::channel(8);
        let persisted = Arc::new(Mutex::new(Vec::new()));
        let persist_calls = Arc::new(AtomicUsize::new(0));
        let first_persist_started = Arc::new(Notify::new());
        let release_first_persist = Arc::new(Notify::new());
        let persist_status: PersistThreadStatusFn = Arc::new({
            let persisted = persisted.clone();
            let persist_calls = persist_calls.clone();
            let first_persist_started = first_persist_started.clone();
            let release_first_persist = release_first_persist.clone();
            move |_thread_id: ThreadId, lifecycle_status: ThreadLifecycleStatus| {
                let persisted = persisted.clone();
                let persist_calls = persist_calls.clone();
                let first_persist_started = first_persist_started.clone();
                let release_first_persist = release_first_persist.clone();
                Box::pin(async move {
                    if persist_calls.fetch_add(1, Ordering::SeqCst) == 0 {
                        first_persist_started.notify_one();
                        release_first_persist.notified().await;
                    }
                    persisted.lock().await.push(lifecycle_status);
                })
            }
        });
        let manager = ThreadWatchManager::new_with_outgoing_and_persist_status(
            Arc::new(OutgoingMessageSender::new(
                outgoing_tx,
                analytics::AnalyticsEventsClient::disabled(),
            )),
            Some(persist_status),
        );
        manager
            .upsert_thread_silently(test_thread(
                INTERACTIVE_THREAD_ID,
                app_server_protocol::SessionSource::Cli,
            ))
            .await;

        let first_transition = {
            let manager = manager.clone();
            tokio::spawn(async move {
                manager.note_turn_started(INTERACTIVE_THREAD_ID).await;
            })
        };
        first_persist_started.notified().await;

        let second_transition = {
            let manager = manager.clone();
            tokio::spawn(async move {
                manager
                    .note_turn_completed(
                        INTERACTIVE_THREAD_ID,
                        Some("done".to_string()),
                        None,
                        /*wait_child*/ false,
                        /*wait_command*/ false,
                        /*wait_event_subscription*/ false,
                    )
                    .await;
            })
        };

        // The in-memory state moves to the new status without waiting for the
        // blocked persistence write of the earlier transition.
        wait_for_status(
            &manager,
            INTERACTIVE_THREAD_ID,
            ThreadLifecycleStatus::completed(Some("done".to_string())),
        )
        .await;
        assert!(
            !second_transition.is_finished(),
            "the newer transition still waits for the earlier publish chain (order preserved)"
        );
        // The per-thread transition lock is no longer held across the persist.
        let guard = timeout(
            Duration::from_secs(1),
            manager.lock_status_transition(INTERACTIVE_THREAD_ID.to_string()),
        )
        .await
        .expect("transition lock must not be held while persistence is blocked");
        drop(guard);

        release_first_persist.notify_one();
        first_transition
            .await
            .expect("first transition should finish after release");
        second_transition
            .await
            .expect("second transition should finish after release");
        assert_eq!(
            *persisted.lock().await,
            vec![
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
                ThreadLifecycleStatus::completed(Some("done".to_string())),
            ],
            "persistence order must match transition order"
        );
    }

    async fn wait_for_status(
        manager: &ThreadWatchManager,
        thread_id: &str,
        expected_status: ThreadLifecycleStatus,
    ) {
        timeout(Duration::from_secs(1), async {
            loop {
                let status = manager.loaded_status_for_thread(thread_id).await;
                if status == expected_status {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("timed out waiting for status");
    }

    async fn recv_status_changed_notification(
        outgoing_rx: &mut mpsc::Receiver<OutgoingEnvelope>,
    ) -> ThreadStatusChangedNotification {
        let envelope = timeout(Duration::from_secs(1), outgoing_rx.recv())
            .await
            .expect("timed out waiting for outgoing notification")
            .expect("outgoing channel closed unexpectedly");
        let OutgoingEnvelope::Broadcast { message } = envelope else {
            panic!("expected broadcast notification");
        };
        let OutgoingMessage::AppServerNotification(ServerNotification::ThreadStatusChanged(
            notification,
        )) = message
        else {
            panic!("expected thread/status/changed notification");
        };
        notification
    }

    async fn recv_persisted_status(
        persisted_rx: &mut mpsc::Receiver<(ThreadId, ThreadLifecycleStatus)>,
    ) -> (ThreadId, ThreadLifecycleStatus) {
        timeout(Duration::from_secs(1), persisted_rx.recv())
            .await
            .expect("timed out waiting for persisted status")
            .expect("persisted status channel closed unexpectedly")
    }

    fn test_thread(thread_id: &str, source: app_server_protocol::SessionSource) -> Thread {
        Thread {
            id: thread_id.to_string(),
            session_id: thread_id.to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock-provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status: ThreadLifecycleStatus::NotLoaded,
            path: None,
            cwd: test_path_buf("/tmp").abs(),
            cli_version: "test".to_string(),
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            source,
            thread_source: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }
}

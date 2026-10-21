use super::*;
use protocol::SessionId;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadGoalRuntime;
use thread_service_api::LiveThreadHistoryRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadListenerHandle;
use thread_service_api::LiveThreadListenerRuntime;
use thread_service_api::LiveThreadSkillWatchRuntime;
use thread_service_api::LiveThreadUsageRuntime;
use thread_service_api::ThreadLifecycleRuntime;

pub(super) const THREAD_UNLOADING_DELAY: Duration = Duration::from_secs(30 * 60);
const THREAD_UNLOADING_DELAY_MS_ENV: &str = "CODEX_APP_SERVER_THREAD_UNLOADING_DELAY_MS";

fn thread_unloading_delay() -> Duration {
    std::env::var(THREAD_UNLOADING_DELAY_MS_ENV)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or(THREAD_UNLOADING_DELAY)
}

#[derive(Clone)]
pub(super) struct ListenerTaskContext {
    pub(super) live_thread_listener: Arc<dyn LiveThreadListenerRuntime>,
    pub(super) live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    pub(super) live_thread_history: Arc<dyn LiveThreadHistoryRuntime>,
    pub(super) live_thread_presentation:
        Arc<dyn thread_service_api::LiveThreadPresentationRuntime>,
    pub(super) thread_lifecycle_runtime: Arc<dyn ThreadLifecycleRuntime>,
    pub(super) live_thread_command: Arc<dyn LiveThreadCommandRuntime>,
    pub(super) live_thread_usage: Arc<dyn LiveThreadUsageRuntime>,
    pub(super) live_thread_goal: Arc<dyn LiveThreadGoalRuntime>,
    pub(super) live_thread_skill_watch: Arc<dyn LiveThreadSkillWatchRuntime>,
    pub(super) thread_state_manager: ThreadStateManager,
    pub(super) outgoing: Arc<OutgoingMessageSender>,
    pub(super) pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    pub(super) thread_watch_manager: ThreadWatchManager,
    pub(super) thread_list_state_permit: Arc<Semaphore>,
    pub(super) fallback_model_provider: String,
    pub(super) codex_home: PathBuf,
    pub(super) skills_watcher: Arc<SkillsWatcher>,
}

struct UnloadingState {
    delay: Duration,
    has_subscribers_rx: watch::Receiver<bool>,
    has_subscribers: (bool, Instant),
    thread_status_rx: watch::Receiver<ThreadLifecycleStatus>,
    is_active: (bool, Instant),
}

impl UnloadingState {
    async fn new(
        listener_task_context: &ListenerTaskContext,
        thread_id: ThreadId,
        delay: Duration,
    ) -> Option<Self> {
        let has_subscribers_rx = listener_task_context
            .thread_state_manager
            .subscribe_to_has_connections(thread_id)
            .await?;
        let thread_status_rx = listener_task_context
            .thread_watch_manager
            .subscribe(thread_id)
            .await?;
        let has_subscribers = (*has_subscribers_rx.borrow(), Instant::now());
        let is_active = (
            matches!(
                *thread_status_rx.borrow(),
                ThreadLifecycleStatus::Active { .. }
            ),
            Instant::now(),
        );
        Some(Self {
            delay,
            has_subscribers_rx,
            has_subscribers,
            thread_status_rx,
            is_active,
        })
    }

    fn unloading_target(&self) -> Option<Instant> {
        match (self.has_subscribers, self.is_active) {
            ((false, has_no_subscribers_since), (false, is_inactive_since)) => {
                Some(std::cmp::max(has_no_subscribers_since, is_inactive_since) + self.delay)
            }
            _ => None,
        }
    }

    fn sync_receiver_values(&mut self) {
        let has_subscribers = *self.has_subscribers_rx.borrow();
        if self.has_subscribers.0 != has_subscribers {
            self.has_subscribers = (has_subscribers, Instant::now());
        }

        let is_active = matches!(
            *self.thread_status_rx.borrow(),
            ThreadLifecycleStatus::Active { .. }
        );
        if self.is_active.0 != is_active {
            self.is_active = (is_active, Instant::now());
        }
    }

    fn should_unload_now(&mut self) -> bool {
        self.sync_receiver_values();
        self.unloading_target()
            .is_some_and(|target| target <= Instant::now())
    }

    fn note_thread_activity_observed(&mut self) {
        if !self.is_active.0 {
            self.is_active = (false, Instant::now());
        }
    }

    async fn wait_for_unloading_trigger(&mut self) -> bool {
        loop {
            self.sync_receiver_values();
            let unloading_target = self.unloading_target();
            if let Some(target) = unloading_target
                && target <= Instant::now()
            {
                return true;
            }
            let unloading_sleep = async {
                if let Some(target) = unloading_target {
                    tokio::time::sleep_until(target.into()).await;
                } else {
                    futures::future::pending::<()>().await;
                }
            };
            tokio::select! {
                _ = unloading_sleep => return true,
                changed = self.has_subscribers_rx.changed() => {
                    if changed.is_err() {
                        return false;
                    }
                    self.sync_receiver_values();
                },
                changed = self.thread_status_rx.changed() => {
                    if changed.is_err() {
                        return false;
                    }
                    self.sync_receiver_values();
                },
            }
        }
    }
}

pub(super) enum ThreadShutdownResult {
    Complete,
    SubmitFailed,
    TimedOut,
}

pub(super) enum EnsureConversationListenerResult {
    Attached,
    ConnectionClosed,
}

#[expect(
    clippy::await_holding_invalid_type,
    reason = "listener subscription must be serialized against pending unloads"
)]
pub(super) async fn ensure_conversation_listener(
    listener_task_context: ListenerTaskContext,
    conversation_id: ThreadId,
    connection_id: ConnectionId,
) -> Result<EnsureConversationListenerResult, JSONRPCErrorError> {
    {
        let pending_thread_unloads = listener_task_context.pending_thread_unloads.lock().await;
        if pending_thread_unloads.contains(&conversation_id) {
            return Err(invalid_request(format!(
                "thread {conversation_id} is closing; retry after the thread is closed"
            )));
        }
    }
    let session_id = match listener_task_context
        .live_thread_inspection
        .live_thread_info(conversation_id)
        .await
    {
        Ok(info) => info.session_id,
        Err(_) => {
            return Err(invalid_request(format!(
                "thread not found: {conversation_id}"
            )));
        }
    };
    if let Some(thread_state) = listener_task_context
        .thread_state_manager
        .existing_thread_state(conversation_id)
        .await
        && thread_state.lock().await.listener_matches(session_id)
    {
        let pending_thread_unloads = listener_task_context.pending_thread_unloads.lock().await;
        if pending_thread_unloads.contains(&conversation_id) {
            return Err(invalid_request(format!(
                "thread {conversation_id} is closing; retry after the thread is closed"
            )));
        }
        return match listener_task_context
            .thread_state_manager
            .try_ensure_connection_subscribed(conversation_id, connection_id)
            .await
        {
            Some(_) => Ok(EnsureConversationListenerResult::Attached),
            None => Ok(EnsureConversationListenerResult::ConnectionClosed),
        };
    }
    let conversation = match listener_task_context
        .live_thread_listener
        .live_thread_listener_handle(conversation_id)
        .await
    {
        Ok(Some(conversation)) => conversation,
        Ok(None) => return Ok(EnsureConversationListenerResult::Attached),
        Err(_) => {
            return Err(invalid_request(format!(
                "thread not found: {conversation_id}"
            )));
        }
    };
    let (thread_state, inserted_subscription) = {
        let pending_thread_unloads = listener_task_context.pending_thread_unloads.lock().await;
        if pending_thread_unloads.contains(&conversation_id) {
            return Err(invalid_request(format!(
                "thread {conversation_id} is closing; retry after the thread is closed"
            )));
        }
        let Some(subscription) = listener_task_context
            .thread_state_manager
            .try_ensure_connection_subscribed_with_outcome(conversation_id, connection_id)
            .await
        else {
            return Ok(EnsureConversationListenerResult::ConnectionClosed);
        };
        subscription
    };
    if let Err(error) = ensure_listener_task_running(
        listener_task_context.clone(),
        conversation_id,
        conversation,
        thread_state,
    )
    .await
    {
        if inserted_subscription {
            let _ = listener_task_context
                .thread_state_manager
                .unsubscribe_connection_from_thread(conversation_id, connection_id)
                .await;
        }
        return Err(error);
    }
    Ok(EnsureConversationListenerResult::Attached)
}

pub(super) fn log_listener_attach_result(
    result: Result<EnsureConversationListenerResult, JSONRPCErrorError>,
    thread_id: ThreadId,
    connection_id: ConnectionId,
    thread_kind: &'static str,
) {
    match result {
        Ok(EnsureConversationListenerResult::Attached) => {}
        Ok(EnsureConversationListenerResult::ConnectionClosed) => {
            tracing::debug!(
                thread_id = %thread_id,
                connection_id = ?connection_id,
                "skipping auto-attach for closed connection"
            );
        }
        Err(err) => {
            tracing::warn!(
                "failed to attach listener for {thread_kind} {thread_id}: {message}",
                message = err.message
            );
        }
    }
}

pub(super) async fn ensure_listener_task_running(
    listener_task_context: ListenerTaskContext,
    conversation_id: ThreadId,
    conversation: Arc<dyn LiveThreadListenerHandle>,
    thread_state: Arc<Mutex<ThreadState>>,
) -> Result<(), JSONRPCErrorError> {
    let (cancel_tx, mut cancel_rx) = oneshot::channel();
    let Some(mut unloading_state) = UnloadingState::new(
        &listener_task_context,
        conversation_id,
        thread_unloading_delay(),
    )
    .await
    else {
        return Err(invalid_request(format!(
            "thread {conversation_id} is closing; retry after the thread is closed"
        )));
    };
    let skill_watch_paths = match listener_task_context
        .live_thread_skill_watch
        .thread_skill_watch_paths(conversation_id)
        .await
    {
        Ok(paths) => paths,
        Err(err) => {
            tracing::warn!(
                thread_id = %conversation_id,
                "failed to resolve thread skill watch paths: {err}"
            );
            Vec::new()
        }
    };
    let watch_registration = listener_task_context
        .skills_watcher
        .register_thread_skill_watch_paths(skill_watch_paths);
    let session_id = listener_task_context
        .live_thread_inspection
        .live_thread_info(conversation_id)
        .await
        .map_err(|err| {
            internal_error(format!(
                "failed to read live thread info for listener {conversation_id}: {err}"
            ))
        })?
        .session_id;
    let projected_thread_name = match listener_task_context
        .live_thread_presentation
        .live_thread_name(conversation_id)
        .await
    {
        Ok(name) => Some(name),
        Err(err) => {
            tracing::warn!(
                thread_id = %conversation_id,
                "failed to initialize live thread name projection: {err}"
            );
            None
        }
    };
    let (mut listener_command_rx, listener_generation) = {
        let mut thread_state = thread_state.lock().await;
        if thread_state.listener_matches(session_id) {
            return Ok(());
        }
        if let Some(name) = projected_thread_name {
            thread_state.initialize_thread_name_projection(name);
        }
        thread_state.set_listener(cancel_tx, session_id, watch_registration)
    };
    let ListenerTaskContext {
        outgoing,
        live_thread_inspection,
        live_thread_history,
        live_thread_presentation,
        thread_lifecycle_runtime,
        live_thread_command,
        live_thread_usage,
        live_thread_goal,
        thread_state_manager,
        pending_thread_unloads,
        thread_watch_manager,
        thread_list_state_permit,
        fallback_model_provider,
        codex_home,
        ..
    } = listener_task_context;
    let outgoing_for_task = Arc::clone(&outgoing);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = &mut cancel_rx => {
                    // Listener was superseded or the thread is being torn down.
                    break;
                }
                listener_command = listener_command_rx.recv() => {
                    let Some(listener_command) = listener_command else {
                        break;
                    };
                    handle_thread_listener_command(
                        conversation_id,
                        codex_home.as_path(),
                        &thread_state_manager,
                        &thread_state,
                        &thread_watch_manager,
                        &outgoing_for_task,
                        &pending_thread_unloads,
                        &live_thread_inspection,
                        &thread_lifecycle_runtime,
                        &live_thread_usage,
                        &live_thread_goal,
                        listener_command,
                    )
                    .await;
                }
                event = conversation.next_event() => {
                    let event = match event {
                        Ok(event) => event,
                        Err(err) => {
                            tracing::warn!("thread.next_event() failed with: {err}");
                            break;
                        }
                    };

                    // Track the event before emitting typed translations so
                    // thread-local state stays synchronized with the conversation.
                    {
                        let mut thread_state = thread_state.lock().await;
                        thread_state.track_current_turn_event(&event.id, &event.msg);
                    }
                    let subscribed_connection_ids = thread_state_manager
                        .subscribed_connection_ids(conversation_id)
                        .await;
                    let thread_outgoing = ThreadScopedOutgoingMessageSender::new(
                        outgoing_for_task.clone(),
                        subscribed_connection_ids,
                        conversation_id,
                    );

                    apply_bespoke_event_handling(
                        event.clone(),
                        conversation_id,
                        live_thread_inspection.clone(),
                        live_thread_history.clone(),
                        live_thread_presentation.clone(),
                        thread_lifecycle_runtime.clone(),
                        live_thread_command.clone(),
                        live_thread_usage.clone(),
                        thread_outgoing,
                        thread_state.clone(),
                        thread_watch_manager.clone(),
                        thread_list_state_permit.clone(),
                        fallback_model_provider.clone(),
                    )
                    .await;
                }
                unloading_watchers_open = unloading_state.wait_for_unloading_trigger() => {
                    if !unloading_watchers_open {
                        break;
                    }
                    if !unloading_state.should_unload_now() {
                        continue;
                    }
                    match thread_lifecycle_runtime
                        .live_thread_agent_status(conversation_id)
                        .await
                    {
                        Ok(AgentStatus::Running) => {
                            unloading_state.note_thread_activity_observed();
                            continue;
                        }
                        Ok(_) => {}
                        Err(err) => {
                            tracing::warn!(
                                thread_id = %conversation_id,
                                "failed to read live thread agent status before idle unload: {err}"
                            );
                            unloading_state.note_thread_activity_observed();
                            continue;
                        }
                    }
                    {
                        let mut pending_thread_unloads = pending_thread_unloads.lock().await;
                        if pending_thread_unloads.contains(&conversation_id) {
                            continue;
                        }
                        if !unloading_state.should_unload_now() {
                            continue;
                        }
                        pending_thread_unloads.insert(conversation_id);
                    }
                    unload_thread_without_subscribers(
                        thread_lifecycle_runtime.clone(),
                        outgoing_for_task.clone(),
                        pending_thread_unloads.clone(),
                        thread_state_manager.clone(),
                        thread_watch_manager.clone(),
                        conversation_id,
                        /*notify_if_already_removed*/ false,
                    )
                    .await;
                    break;
                }
            }
        }

        let mut thread_state = thread_state.lock().await;
        if thread_state.listener_generation == listener_generation {
            thread_state.clear_listener();
        }
    });
    Ok(())
}

#[expect(
    clippy::await_holding_invalid_type,
    reason = "external listener subscription must be serialized against pending unloads"
)]
pub(super) async fn ensure_external_root_unload_watcher(
    listener_task_context: ListenerTaskContext,
    conversation_id: ThreadId,
    connection_id: ConnectionId,
) -> Result<EnsureConversationListenerResult, JSONRPCErrorError> {
    let session_id = SessionId::from(conversation_id);
    if let Some(thread_state) = listener_task_context
        .thread_state_manager
        .existing_thread_state(conversation_id)
        .await
        && thread_state.lock().await.listener_matches(session_id)
    {
        let pending_thread_unloads = listener_task_context.pending_thread_unloads.lock().await;
        if pending_thread_unloads.contains(&conversation_id) {
            return Err(invalid_request(format!(
                "thread {conversation_id} is closing; retry after the thread is closed"
            )));
        }
        return match listener_task_context
            .thread_state_manager
            .try_ensure_connection_subscribed(conversation_id, connection_id)
            .await
        {
            Some(_) => Ok(EnsureConversationListenerResult::Attached),
            None => Ok(EnsureConversationListenerResult::ConnectionClosed),
        };
    }

    let (thread_state, inserted_subscription) = {
        let pending_thread_unloads = listener_task_context.pending_thread_unloads.lock().await;
        if pending_thread_unloads.contains(&conversation_id) {
            return Err(invalid_request(format!(
                "thread {conversation_id} is closing; retry after the thread is closed"
            )));
        }
        let Some(subscription) = listener_task_context
            .thread_state_manager
            .try_ensure_connection_subscribed_with_outcome(conversation_id, connection_id)
            .await
        else {
            return Ok(EnsureConversationListenerResult::ConnectionClosed);
        };
        subscription
    };

    let Some(has_subscribers_rx) = listener_task_context
        .thread_state_manager
        .subscribe_to_has_connections(conversation_id)
        .await
    else {
        if inserted_subscription {
            let _ = listener_task_context
                .thread_state_manager
                .unsubscribe_connection_from_thread(conversation_id, connection_id)
                .await;
        }
        return Err(invalid_request(format!(
            "thread {conversation_id} is closing; retry after the thread is closed"
        )));
    };

    {
        let thread_state = thread_state.lock().await;
        if thread_state.listener_matches(session_id) {
            return Ok(EnsureConversationListenerResult::Attached);
        }
    }

    let (cancel_tx, cancel_rx) = oneshot::channel();
    let projected_thread_name = match listener_task_context
        .live_thread_presentation
        .live_thread_name(conversation_id)
        .await
    {
        Ok(name) => Some(name),
        Err(err) => {
            tracing::warn!(
                thread_id = %conversation_id,
                "failed to initialize external thread name projection: {err}"
            );
            None
        }
    };
    let listener_generation = {
        let mut thread_state = thread_state.lock().await;
        if thread_state.listener_matches(session_id) {
            return Ok(EnsureConversationListenerResult::Attached);
        }
        if let Some(name) = projected_thread_name {
            thread_state.initialize_thread_name_projection(name);
        }
        let (_listener_command_rx, listener_generation) =
            thread_state.set_listener(cancel_tx, session_id, Default::default());
        listener_generation
    };
    let delay = thread_unloading_delay();

    let ListenerTaskContext {
        outgoing,
        thread_lifecycle_runtime,
        thread_state_manager,
        pending_thread_unloads,
        thread_watch_manager,
        ..
    } = listener_task_context;
    let unload_attempt_has_subscribers_rx = has_subscribers_rx.clone();

    tokio::spawn(async move {
        run_external_idle_unload_watcher(
            has_subscribers_rx,
            cancel_rx,
            delay,
            move || {
                let thread_lifecycle_runtime = thread_lifecycle_runtime.clone();
                let pending_thread_unloads = pending_thread_unloads.clone();
                let unload_pending_thread_unloads = pending_thread_unloads.clone();
                let has_subscribers_rx = unload_attempt_has_subscribers_rx.clone();
                let outgoing = outgoing.clone();
                let thread_state_manager = thread_state_manager.clone();
                let thread_watch_manager = thread_watch_manager.clone();
                async move {
                    attempt_external_idle_unload(
                        &thread_lifecycle_runtime,
                        &pending_thread_unloads,
                        &has_subscribers_rx,
                        conversation_id,
                        || {
                            unload_thread_without_subscribers(
                                thread_lifecycle_runtime.clone(),
                                outgoing,
                                unload_pending_thread_unloads,
                                thread_state_manager,
                                thread_watch_manager,
                                conversation_id,
                                /*notify_if_already_removed*/ true,
                            )
                        },
                    )
                    .await
                }
            },
        )
        .await;

        let mut thread_state = thread_state.lock().await;
        if thread_state.listener_generation == listener_generation {
            thread_state.clear_listener();
        }
    });

    Ok(EnsureConversationListenerResult::Attached)
}

async fn run_external_idle_unload_watcher<Attempt, AttemptFuture>(
    mut has_subscribers_rx: watch::Receiver<bool>,
    mut cancel_rx: oneshot::Receiver<()>,
    delay: Duration,
    mut attempt_unload: Attempt,
) where
    Attempt: FnMut() -> AttemptFuture,
    AttemptFuture: std::future::Future<Output = bool>,
{
    let mut has_subscribers = (
        *has_subscribers_rx.borrow(),
        tokio::time::Instant::now(),
    );
    loop {
        let unload_at = (!has_subscribers.0).then_some(has_subscribers.1 + delay);
        match unload_at {
            Some(unload_at) => {
                tokio::select! {
                    _ = &mut cancel_rx => {
                        break;
                    }
                    changed = has_subscribers_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let current = *has_subscribers_rx.borrow();
                        if has_subscribers.0 != current {
                            has_subscribers = (current, tokio::time::Instant::now());
                        }
                    }
                    _ = tokio::time::sleep_until(unload_at) => {
                        if attempt_unload().await {
                            break;
                        }
                        has_subscribers = (
                            *has_subscribers_rx.borrow(),
                            tokio::time::Instant::now(),
                        );
                    }
                }
            }
            None => {
                tokio::select! {
                    _ = &mut cancel_rx => {
                        break;
                    }
                    changed = has_subscribers_rx.changed() => {
                        if changed.is_err() {
                            break;
                        }
                        let current = *has_subscribers_rx.borrow();
                        if has_subscribers.0 != current {
                            has_subscribers = (current, tokio::time::Instant::now());
                        }
                    }
                }
            }
        }
    }
}

async fn attempt_external_idle_unload<Unload, UnloadFuture>(
    thread_lifecycle_runtime: &Arc<dyn ThreadLifecycleRuntime>,
    pending_thread_unloads: &Arc<Mutex<HashSet<ThreadId>>>,
    has_subscribers_rx: &watch::Receiver<bool>,
    conversation_id: ThreadId,
    unload: Unload,
) -> bool
where
    Unload: FnOnce() -> UnloadFuture,
    UnloadFuture: std::future::Future<Output = ()>,
{
    if *has_subscribers_rx.borrow() {
        return false;
    }
    match thread_lifecycle_runtime
        .live_thread_agent_status(conversation_id)
        .await
    {
        Ok(AgentStatus::Running) => return false,
        Ok(_) => {}
        Err(err) => {
            tracing::warn!(
                thread_id = %conversation_id,
                "failed to read external live thread agent status before idle unload: {err}"
            );
            return false;
        }
    }
    {
        let mut pending_thread_unloads = pending_thread_unloads.lock().await;
        if pending_thread_unloads.contains(&conversation_id)
            || *has_subscribers_rx.borrow()
        {
            return false;
        }
        pending_thread_unloads.insert(conversation_id);
    }
    unload().await;
    true
}

pub(super) async fn wait_for_thread_shutdown(
    thread_lifecycle_runtime: &Arc<dyn ThreadLifecycleRuntime>,
    thread_id: ThreadId,
) -> ThreadShutdownResult {
    match tokio::time::timeout(
        Duration::from_secs(10),
        thread_lifecycle_runtime.shutdown_live_thread(thread_id),
    )
    .await
    {
        Ok(Ok(_)) => ThreadShutdownResult::Complete,
        Ok(Err(_)) => ThreadShutdownResult::SubmitFailed,
        Err(_) => ThreadShutdownResult::TimedOut,
    }
}

pub(super) async fn unload_thread_without_subscribers(
    thread_lifecycle_runtime: Arc<dyn ThreadLifecycleRuntime>,
    outgoing: Arc<OutgoingMessageSender>,
    pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    thread_state_manager: ThreadStateManager,
    thread_watch_manager: ThreadWatchManager,
    thread_id: ThreadId,
    notify_if_already_removed: bool,
) {
    info!("thread {thread_id} has no subscribers and is idle; shutting down");

    // Any pending app-server -> client requests for this thread can no longer be
    // answered; cancel their callbacks before shutdown/unload.
    outgoing
        .cancel_requests_for_thread(thread_id, /*error*/ None)
        .await;
    thread_state_manager.remove_thread_state(thread_id).await;

    tokio::spawn(async move {
        match wait_for_thread_shutdown(&thread_lifecycle_runtime, thread_id).await {
            ThreadShutdownResult::Complete => {
                if !thread_lifecycle_runtime.remove_live_thread(thread_id).await {
                    info!("thread {thread_id} was already removed before teardown finalized");
                    if notify_if_already_removed {
                        send_thread_closed_after_unload(
                            outgoing,
                            pending_thread_unloads,
                            thread_watch_manager,
                            thread_id,
                        )
                        .await;
                    } else {
                        thread_watch_manager
                            .remove_thread(&thread_id.to_string())
                            .await;
                        pending_thread_unloads.lock().await.remove(&thread_id);
                    }
                    return;
                }
                send_thread_closed_after_unload(
                    outgoing,
                    pending_thread_unloads,
                    thread_watch_manager,
                    thread_id,
                )
                .await;
            }
            ThreadShutdownResult::SubmitFailed => {
                pending_thread_unloads.lock().await.remove(&thread_id);
                warn!("failed to submit Shutdown to thread {thread_id}");
            }
            ThreadShutdownResult::TimedOut => {
                pending_thread_unloads.lock().await.remove(&thread_id);
                warn!("thread {thread_id} shutdown timed out; leaving thread loaded");
            }
        }
    });
}

async fn send_thread_closed_after_unload(
    outgoing: Arc<OutgoingMessageSender>,
    pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    thread_watch_manager: ThreadWatchManager,
    thread_id: ThreadId,
) {
    thread_watch_manager
        .remove_thread(&thread_id.to_string())
        .await;
    let notification = ThreadClosedNotification {
        thread_id: thread_id.to_string(),
    };
    outgoing
        .send_server_notification(ServerNotification::ThreadClosed(notification))
        .await;
    pending_thread_unloads.lock().await.remove(&thread_id);
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn handle_thread_listener_command(
    conversation_id: ThreadId,
    codex_home: &Path,
    thread_state_manager: &ThreadStateManager,
    thread_state: &Arc<Mutex<ThreadState>>,
    thread_watch_manager: &ThreadWatchManager,
    outgoing: &Arc<OutgoingMessageSender>,
    pending_thread_unloads: &Arc<Mutex<HashSet<ThreadId>>>,
    live_thread_inspection: &Arc<dyn LiveThreadInspectionRuntime>,
    thread_lifecycle_runtime: &Arc<dyn ThreadLifecycleRuntime>,
    live_thread_usage: &Arc<dyn LiveThreadUsageRuntime>,
    live_thread_goal: &Arc<dyn LiveThreadGoalRuntime>,
    listener_command: ThreadListenerCommand,
) {
    match listener_command {
        ThreadListenerCommand::SendThreadResumeResponse(resume_request) => {
            handle_pending_thread_resume_request(
                conversation_id,
                codex_home,
                thread_state_manager,
                thread_state,
                thread_watch_manager,
                outgoing,
                pending_thread_unloads,
                live_thread_inspection,
                thread_lifecycle_runtime,
                live_thread_usage,
                live_thread_goal,
                *resume_request,
            )
            .await;
        }
        ThreadListenerCommand::EmitThreadGoalUpdated { goal } => {
            outgoing
                .send_server_notification(ServerNotification::ThreadGoalUpdated(
                    ThreadGoalUpdatedNotification {
                        thread_id: conversation_id.to_string(),
                        turn_id: None,
                        goal,
                    },
                ))
                .await;
        }
        ThreadListenerCommand::EmitThreadGoalCleared => {
            outgoing
                .send_server_notification(ServerNotification::ThreadGoalCleared(
                    ThreadGoalClearedNotification {
                        thread_id: conversation_id.to_string(),
                    },
                ))
                .await;
        }
        ThreadListenerCommand::EmitThreadGoalSnapshot { state_db } => {
            send_thread_goal_snapshot_notification(outgoing, conversation_id, &state_db).await;
        }
        ThreadListenerCommand::ResolveServerRequest {
            request_id,
            completion_tx,
        } => {
            resolve_pending_server_request(
                conversation_id,
                thread_state_manager,
                outgoing,
                request_id,
            )
            .await;
            let _ = completion_tx.send(());
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[expect(
    clippy::await_holding_invalid_type,
    reason = "running-thread resume subscription must be serialized against pending unloads"
)]
pub(super) async fn handle_pending_thread_resume_request(
    conversation_id: ThreadId,
    _codex_home: &Path,
    thread_state_manager: &ThreadStateManager,
    thread_state: &Arc<Mutex<ThreadState>>,
    thread_watch_manager: &ThreadWatchManager,
    outgoing: &Arc<OutgoingMessageSender>,
    pending_thread_unloads: &Arc<Mutex<HashSet<ThreadId>>>,
    _live_thread_inspection: &Arc<dyn LiveThreadInspectionRuntime>,
    thread_lifecycle_runtime: &Arc<dyn ThreadLifecycleRuntime>,
    live_thread_usage: &Arc<dyn LiveThreadUsageRuntime>,
    live_thread_goal: &Arc<dyn LiveThreadGoalRuntime>,
    pending: crate::thread_state::PendingThreadResumeRequest,
) {
    let active_turn = {
        let state = thread_state.lock().await;
        state.active_in_progress_turn_snapshot()
    };
    tracing::debug!(
        thread_id = %conversation_id,
        request_id = ?pending.request_id,
        active_turn_present = active_turn.is_some(),
        active_turn_id = ?active_turn.as_ref().map(|turn| turn.id.as_str()),
        active_turn_status = ?active_turn.as_ref().map(|turn| &turn.status),
        "composing running thread resume response"
    );
    let live_agent_status = match thread_lifecycle_runtime
        .live_thread_agent_status(conversation_id)
        .await
    {
        Ok(status) => Some(status),
        Err(err) => {
            tracing::warn!(
                thread_id = %conversation_id,
                "failed to read live thread agent status while composing resume response: {err}"
            );
            None
        }
    };
    let status_facts = RunningThreadResumeStatusFacts::from_live_state(
        live_agent_status.as_ref(),
        active_turn.as_ref(),
    );

    let request_id = pending.request_id;
    let connection_id = request_id.connection_id;
    let usage_source = super::context_usage_replay::RuntimeThreadUsageSource::new(
        live_thread_usage.as_ref(),
        conversation_id,
    );
    let usage_snapshot = super::context_usage_replay::usage_snapshot_for_rollout(
        &usage_source,
        pending.history_items.as_slice(),
        thread_service_api::LiveThreadContextUsageMode::Include,
    )
    .await;
    let thread = project_running_thread_resume_content(
        pending.thread_summary,
        pending.history_items.as_slice(),
        active_turn.as_ref(),
        pending.include_turns,
        &usage_snapshot,
    );
    let thread_status = thread_watch_manager
        .loaded_status_for_thread(&thread.id)
        .await;
    let projection = finish_running_thread_resume_projection(
        thread,
        pending.include_turns,
        thread_status,
        status_facts.has_live_in_progress_turn,
    );
    let mut thread = projection.thread;
    let token_usage_thread = projection.token_usage_thread;
    if pending.redact_resume_payloads {
        redact_thread_resume_payloads(&mut thread);
    }

    {
        let pending_thread_unloads = pending_thread_unloads.lock().await;
        if pending_thread_unloads.contains(&conversation_id) {
            drop(pending_thread_unloads);
            outgoing
                .send_error(
                    request_id,
                    invalid_request(format!(
                        "thread {conversation_id} is closing; retry thread/resume after the thread is closed"
                    )),
                )
                .await;
            return;
        }
        if !thread_state_manager
            .try_add_connection_to_thread(conversation_id, connection_id)
            .await
        {
            tracing::debug!(
                thread_id = %conversation_id,
                connection_id = ?connection_id,
                "skipping running thread resume for closed connection"
            );
            return;
        }
    }

    if pending.emit_thread_goal_update
        && let Err(err) = live_thread_goal
            .apply_thread_goal_resume_runtime_effects(conversation_id)
            .await
    {
        tracing::warn!("failed to apply goal resume runtime effects: {err}");
    }

    let ThreadConfigSnapshot {
        model,
        model_provider_id,
        service_tier,
        approval_policy,
        approvals_reviewer,
        permission_profile,
        active_permission_profile,
        cwd,
        workspace_roots,
        reasoning_effort,
        ..
    } = pending.config_snapshot;
    let instruction_sources = pending.instruction_sources;
    let sandbox = thread_response_sandbox_policy(&permission_profile, cwd.as_path());
    let active_permission_profile =
        thread_response_active_permission_profile(active_permission_profile);
    thread.session_id = pending.session_id.to_string();

    let response = ThreadResumeResponse {
        thread,
        model,
        model_provider: model_provider_id,
        service_tier,
        cwd,
        runtime_workspace_roots: workspace_roots,
        instruction_sources,
        approval_policy: approval_policy.into(),
        approvals_reviewer: approvals_reviewer.into(),
        sandbox,
        permission_profile: Some(permission_profile.into()),
        active_permission_profile,
        reasoning_effort,
    };
    outgoing.send_response(request_id, response).await;
    // Match cold resume: metadata-only resume should attach the listener without
    // paying the cost of turn reconstruction for historical usage replay.
    if let Some(token_usage_thread) = token_usage_thread {
        let token_usage_turn_id = latest_token_usage_turn_id_from_rollout_items(
            &pending.history_items,
            token_usage_thread.turns.as_slice(),
        );
        // Rejoining a loaded thread has the same UI contract as a cold resume, but
        // uses the live conversation state instead of reconstructing a new session.
        send_thread_token_usage_update_to_connection(
            outgoing,
            connection_id,
            conversation_id,
            &token_usage_thread,
            &usage_snapshot,
            token_usage_turn_id,
        )
        .await;
        send_thread_context_usage_update_to_connection(
            outgoing,
            connection_id,
            conversation_id,
            &token_usage_thread,
            &usage_snapshot,
            pending.history_items.as_slice(),
        )
        .await;
    }
    if pending.emit_thread_goal_update {
        if let Some(state_db) = pending.thread_goal_state_db {
            send_thread_goal_snapshot_notification(outgoing, conversation_id, &state_db).await;
        } else {
            tracing::warn!(
                thread_id = %conversation_id,
                "state db unavailable when reading thread goal for running thread resume"
            );
        }
    }
    outgoing
        .replay_requests_to_connection_for_thread(connection_id, conversation_id)
        .await;
    // App-server owns resume response and snapshot ordering, so wait until
    // replay completes before letting core start goal continuation.
    if pending.emit_thread_goal_update
        && let Err(err) = live_thread_goal
            .continue_thread_active_goal_if_idle(conversation_id)
            .await
    {
        tracing::warn!("failed to continue active goal after running-thread resume: {err}");
    }
}

pub(super) async fn send_thread_goal_snapshot_notification(
    outgoing: &Arc<OutgoingMessageSender>,
    thread_id: ThreadId,
    state_db: &StateDbHandle,
) {
    match state_db.get_thread_goal(thread_id).await {
        Ok(Some(goal)) => {
            outgoing
                .send_server_notification(ServerNotification::ThreadGoalUpdated(
                    ThreadGoalUpdatedNotification {
                        thread_id: thread_id.to_string(),
                        turn_id: None,
                        goal: api_thread_goal_from_state(goal),
                    },
                ))
                .await;
        }
        Ok(None) => {
            outgoing
                .send_server_notification(ServerNotification::ThreadGoalCleared(
                    ThreadGoalClearedNotification {
                        thread_id: thread_id.to_string(),
                    },
                ))
                .await;
        }
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "failed to read thread goal for resume snapshot: {err}"
            );
        }
    }
}

pub(super) async fn resolve_pending_server_request(
    conversation_id: ThreadId,
    thread_state_manager: &ThreadStateManager,
    outgoing: &Arc<OutgoingMessageSender>,
    request_id: RequestId,
) {
    let thread_id = conversation_id.to_string();
    let subscribed_connection_ids = thread_state_manager
        .subscribed_connection_ids(conversation_id)
        .await;
    let outgoing = ThreadScopedOutgoingMessageSender::new(
        outgoing.clone(),
        subscribed_connection_ids,
        conversation_id,
    );
    outgoing
        .send_server_notification(ServerNotification::ServerRequestResolved(
            ServerRequestResolvedNotification {
                thread_id,
                request_id,
            },
        ))
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use protocol::protocol::Event;
    use thread_service_api::LiveThreadConfigRefreshSnapshot;
    use thread_service_api::LiveThreadDisplaySnapshot;
    use thread_service_api::LiveThreadInfo;
    use thread_service_api::LiveThreadSnapshot;
    use thread_service_api::LiveThreadUsageSnapshot;
    use thread_service_api::ThreadConfigSnapshot;
    use thread_store_api::StoredThread;
    use thread_store_api::StoredThreadHistory;

    #[test]
    fn listener_attach_uses_two_narrow_identity_fences() {
        let source = include_str!("thread_lifecycle.rs");
        let attach_start = source
            .find("pub(super) async fn ensure_conversation_listener(")
            .expect("listener attach function should exist");
        let attach_end = source[attach_start..]
            .find("\npub(super) fn log_listener_attach_result(")
            .map(|offset| attach_start + offset)
            .expect("listener attach function should have a stable boundary");
        let attach_source = &source[attach_start..attach_end];
        assert_eq!(attach_source.matches(".live_thread_info(").count(), 1);
        assert_eq!(attach_source.matches(".live_thread_snapshot(").count(), 0);

        let runner_start = source
            .find("pub(super) async fn ensure_listener_task_running(")
            .expect("listener task runner should exist");
        let runner_end = source[runner_start..]
            .find("\n#[expect(")
            .map(|offset| runner_start + offset)
            .expect("listener task runner should have a stable boundary");
        let runner_source = &source[runner_start..runner_end];
        assert_eq!(runner_source.matches(".live_thread_info(").count(), 1);
        assert_eq!(runner_source.matches(".live_thread_snapshot(").count(), 0);

        let handle_read = attach_source
            .find(".live_thread_listener_handle(")
            .expect("listener handle should be prepared before the second fence");
        let subscription = attach_source
            .find(".try_ensure_connection_subscribed_with_outcome(")
            .expect("subscription should be prepared before the second fence");
        let runner_call = attach_source
            .find("ensure_listener_task_running(")
            .expect("listener runner should be called after subscription");
        assert!(handle_read < subscription);
        assert!(subscription < runner_call);

        let skill_watch = runner_source
            .find(".thread_skill_watch_paths(")
            .expect("skill watch paths should be prepared before the second fence");
        let second_identity_fence = runner_source
            .find(".live_thread_info(")
            .expect("second listener identity fence should remain");
        assert!(skill_watch < second_identity_fence);
    }

    struct PendingListenerHandle;

    impl LiveThreadListenerHandle for PendingListenerHandle {
        fn next_event<'a>(
            &'a self,
        ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<Event>> {
            Box::pin(std::future::pending())
        }
    }

    struct FakeListenerRuntime {
        info_results: std::sync::Mutex<VecDeque<CodexResult<LiveThreadInfo>>>,
        info_calls: AtomicUsize,
        snapshot_calls: AtomicUsize,
        listener_handle_calls: AtomicUsize,
        listener_handle: Option<Arc<dyn LiveThreadListenerHandle>>,
        lifecycle: FakeThreadLifecycleRuntime,
    }

    impl FakeListenerRuntime {
        fn new(info_results: Vec<CodexResult<LiveThreadInfo>>) -> Self {
            Self {
                info_results: std::sync::Mutex::new(info_results.into()),
                info_calls: AtomicUsize::new(0),
                snapshot_calls: AtomicUsize::new(0),
                listener_handle_calls: AtomicUsize::new(0),
                listener_handle: Some(Arc::new(PendingListenerHandle)),
                lifecycle: FakeThreadLifecycleRuntime::new(AgentStatus::Running),
            }
        }

        fn with_no_listener_handle(mut self) -> Self {
            self.listener_handle = None;
            self
        }
    }

    impl LiveThreadInspectionRuntime for FakeListenerRuntime {
        fn list_live_thread_ids(
            &self,
        ) -> thread_service_api::ThreadServiceFuture<'_, Vec<ThreadId>> {
            Box::pin(async { Vec::new() })
        }

        fn is_live_thread_loaded(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, bool> {
            Box::pin(async { true })
        }

        fn live_thread_info(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<LiveThreadInfo>> {
            self.info_calls.fetch_add(1, Ordering::SeqCst);
            let result = self
                .info_results
                .lock()
                .expect("info results lock")
                .pop_front()
                .expect("unexpected live thread info read");
            Box::pin(async move { result })
        }

        fn live_thread_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<LiveThreadSnapshot>> {
            self.snapshot_calls.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { panic!("listener attach must not materialize a live snapshot") })
        }

        fn live_thread_config_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<ThreadConfigSnapshot>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn live_thread_config_refresh_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            CodexResult<LiveThreadConfigRefreshSnapshot>,
        > {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn live_thread_feature_enabled(
            &self,
            _thread_id: ThreadId,
            _feature: codex_features::Feature,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<bool>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }
    }

    impl LiveThreadListenerRuntime for FakeListenerRuntime {
        fn live_thread_listener_handle(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            CodexResult<Option<Arc<dyn LiveThreadListenerHandle>>>,
        > {
            self.listener_handle_calls.fetch_add(1, Ordering::SeqCst);
            let listener_handle = self.listener_handle.clone();
            Box::pin(async move { Ok(listener_handle) })
        }
    }

    impl LiveThreadSkillWatchRuntime for FakeListenerRuntime {
        fn thread_skill_watch_paths(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            CodexResult<Vec<skill_service_api::SkillWatchPath>>,
        > {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    impl thread_service_api::LiveThreadPresentationRuntime for FakeListenerRuntime {
        fn live_thread_name(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<Option<String>>> {
            Box::pin(async { Ok(None) })
        }
    }

    impl LiveThreadHistoryRuntime for FakeListenerRuntime {
        fn live_thread_display_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<LiveThreadDisplaySnapshot>>
        {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn live_thread_history(
            &self,
            _thread_id: ThreadId,
            _include_archived: bool,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            thread_store_api::ThreadStoreResult<StoredThreadHistory>,
        > {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn read_live_thread(
            &self,
            _thread_id: ThreadId,
            _include_archived: bool,
            _include_history: bool,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            thread_store_api::ThreadStoreResult<StoredThread>,
        >
        {
            Box::pin(async { panic!("not used by listener attach tests") })
        }
    }

    impl LiveThreadCommandRuntime for FakeListenerRuntime {
        fn submit_live_thread_op(
            &self,
            _thread_id: ThreadId,
            _op: Op,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<String>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn submit_live_thread_op_with_trace(
            &self,
            _thread_id: ThreadId,
            _op: Op,
            _trace: Option<protocol::protocol::W3cTraceContext>,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<String>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn set_live_thread_app_server_client_info(
            &self,
            _thread_id: ThreadId,
            _info: thread_service_api::AppServerClientInfo,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }
    }

    impl LiveThreadUsageRuntime for FakeListenerRuntime {
        fn thread_usage_snapshot(
            &self,
            _thread_id: ThreadId,
            _context_usage_mode: thread_service_api::LiveThreadContextUsageMode,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<LiveThreadUsageSnapshot>>
        {
            Box::pin(async { panic!("not used by listener attach tests") })
        }
    }

    impl LiveThreadGoalRuntime for FakeListenerRuntime {
        fn prepare_thread_external_goal_mutation(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn apply_thread_external_goal_set(
            &self,
            _thread_id: ThreadId,
            _external_set: state_api::ExternalGoalSet,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn apply_thread_external_goal_clear(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn apply_thread_goal_resume_runtime_effects(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }

        fn continue_thread_active_goal_if_idle(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<()>> {
            Box::pin(async { panic!("not used by listener attach tests") })
        }
    }

    impl ThreadLifecycleRuntime for FakeListenerRuntime {
        fn shutdown_all_threads_bounded(
            &self,
            timeout: Duration,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            thread_service_api::ThreadShutdownReport,
        > {
            self.lifecycle.shutdown_all_threads_bounded(timeout)
        }

        fn shutdown_all_threads_for_runtime_teardown_bounded(
            &self,
            timeout: Duration,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            thread_service_api::ThreadShutdownReport,
        > {
            self.lifecycle
                .shutdown_all_threads_for_runtime_teardown_bounded(timeout)
        }

        fn shutdown_live_thread(
            &self,
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<String>> {
            self.lifecycle.shutdown_live_thread(thread_id)
        }

        fn remove_live_thread(
            &self,
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, bool> {
            self.lifecycle.remove_live_thread(thread_id)
        }

        fn subscribe_thread_created(
            &self,
        ) -> tokio::sync::broadcast::Receiver<thread_service_api::ThreadCreatedEvent> {
            self.lifecycle.subscribe_thread_created()
        }

        fn live_thread_agent_status(
            &self,
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, CodexResult<AgentStatus>> {
            self.lifecycle.live_thread_agent_status(thread_id)
        }

        fn live_thread_runtime_status(
            &self,
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            CodexResult<thread_service_api::ThreadRuntimeStatus>,
        > {
            self.lifecycle.live_thread_runtime_status(thread_id)
        }

        fn subscribe_live_thread_status(
            &self,
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            CodexResult<watch::Receiver<AgentStatus>>,
        > {
            self.lifecycle.subscribe_live_thread_status(thread_id)
        }

        fn active_event_subscriptions(
            &self,
        ) -> Arc<thread_service_api::ActiveEventSubscriptionTracker> {
            self.lifecycle.active_event_subscriptions()
        }
    }

    fn live_info(session_id: SessionId) -> CodexResult<LiveThreadInfo> {
        Ok(LiveThreadInfo {
            session_id,
            rollout_path: None,
        })
    }

    async fn listener_test_context(
        runtime: Arc<FakeListenerRuntime>,
        thread_id: ThreadId,
        connection_id: ConnectionId,
    ) -> ListenerTaskContext {
        let thread_state_manager = ThreadStateManager::new();
        thread_state_manager
            .connection_initialized(connection_id, ConnectionCapabilities::default())
            .await;
        let thread_watch_manager = ThreadWatchManager::new();
        let mut thread =
            thread_with_lifecycle_status(ThreadLifecycleStatus::completed(None));
        thread.id = thread_id.to_string();
        thread.session_id = thread_id.to_string();
        thread_watch_manager
            .upsert_thread_silently(thread)
            .await;
        let (outgoing_tx, _outgoing_rx) = tokio::sync::mpsc::channel(8);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            outgoing_tx,
            codex_analytics::AnalyticsEventsClient::disabled(),
        ));
        ListenerTaskContext {
            live_thread_listener: runtime.clone(),
            live_thread_inspection: runtime.clone(),
            live_thread_history: runtime.clone(),
            live_thread_presentation: runtime.clone(),
            thread_lifecycle_runtime: runtime.clone(),
            live_thread_command: runtime.clone(),
            live_thread_usage: runtime.clone(),
            live_thread_goal: runtime.clone(),
            live_thread_skill_watch: runtime,
            thread_state_manager,
            outgoing,
            pending_thread_unloads: Arc::new(Mutex::new(HashSet::new())),
            thread_watch_manager,
            thread_list_state_permit: Arc::new(Semaphore::new(1)),
            fallback_model_provider: String::new(),
            codex_home: PathBuf::from("/tmp"),
            skills_watcher: SkillsWatcher::noop(),
        }
    }

    #[tokio::test]
    async fn listener_attach_fast_reuses_same_session_with_one_identity_read() {
        let thread_id = ThreadId::new();
        let session_id = SessionId::new();
        let connection_id = ConnectionId(11);
        let runtime = Arc::new(FakeListenerRuntime::new(vec![live_info(session_id)]));
        let context = listener_test_context(runtime.clone(), thread_id, connection_id).await;
        let thread_state = context.thread_state_manager.thread_state(thread_id).await;
        let (cancel_tx, _cancel_rx) = oneshot::channel();
        thread_state
            .lock()
            .await
            .set_listener(cancel_tx, session_id, Default::default());

        let result = ensure_conversation_listener(context, thread_id, connection_id).await;

        assert!(matches!(
            result,
            Ok(EnsureConversationListenerResult::Attached)
        ));
        assert_eq!(runtime.info_calls.load(Ordering::SeqCst), 1);
        assert_eq!(runtime.snapshot_calls.load(Ordering::SeqCst), 0);
        assert_eq!(runtime.listener_handle_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn listener_attach_second_fence_uses_replacement_session_generation() {
        let thread_id = ThreadId::new();
        let first_session_id = SessionId::new();
        let replacement_session_id = SessionId::new();
        let connection_id = ConnectionId(12);
        let runtime = Arc::new(FakeListenerRuntime::new(vec![
            live_info(first_session_id),
            live_info(replacement_session_id),
        ]));
        let context = listener_test_context(runtime.clone(), thread_id, connection_id).await;
        let thread_state = context.thread_state_manager.thread_state(thread_id).await;

        let result =
            ensure_conversation_listener(context.clone(), thread_id, connection_id).await;

        assert!(matches!(
            result,
            Ok(EnsureConversationListenerResult::Attached)
        ));
        let state = thread_state.lock().await;
        assert!(state.listener_matches(replacement_session_id));
        assert!(!state.listener_matches(first_session_id));
        assert_eq!(state.listener_generation, 1);
        drop(state);
        assert_eq!(runtime.info_calls.load(Ordering::SeqCst), 2);
        assert_eq!(runtime.snapshot_calls.load(Ordering::SeqCst), 0);
        assert_eq!(runtime.listener_handle_calls.load(Ordering::SeqCst), 1);
        context.thread_state_manager.clear_all_listeners().await;
    }

    #[tokio::test]
    async fn listener_attach_rejects_pending_unload_before_identity_read() {
        let thread_id = ThreadId::new();
        let connection_id = ConnectionId(13);
        let runtime = Arc::new(FakeListenerRuntime::new(Vec::new()));
        let context = listener_test_context(runtime.clone(), thread_id, connection_id).await;
        context.pending_thread_unloads.lock().await.insert(thread_id);

        let error = match ensure_conversation_listener(context, thread_id, connection_id).await {
            Ok(_) => panic!("pending unload should reject listener attach"),
            Err(error) => error,
        };

        assert!(error.message.contains("is closing"));
        assert_eq!(runtime.info_calls.load(Ordering::SeqCst), 0);
        assert_eq!(runtime.listener_handle_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn listener_attach_second_identity_failure_rolls_back_subscription() {
        let thread_id = ThreadId::new();
        let session_id = SessionId::new();
        let connection_id = ConnectionId(14);
        let runtime = Arc::new(FakeListenerRuntime::new(vec![
            live_info(session_id),
            Err(CodexErr::ThreadNotFound(thread_id)),
        ]));
        let context = listener_test_context(runtime.clone(), thread_id, connection_id).await;
        let thread_state_manager = context.thread_state_manager.clone();

        let error = match ensure_conversation_listener(context, thread_id, connection_id).await {
            Ok(_) => panic!("second identity failure should fail listener attach"),
            Err(error) => error,
        };

        assert!(error.message.contains("failed to read live thread info"));
        assert_eq!(
            thread_state_manager.subscribed_connection_ids(thread_id).await,
            Vec::<ConnectionId>::new()
        );
        assert_eq!(runtime.info_calls.load(Ordering::SeqCst), 2);
        assert_eq!(runtime.snapshot_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn listener_attach_accepts_external_runtime_without_listener_handle() {
        let thread_id = ThreadId::new();
        let session_id = SessionId::new();
        let connection_id = ConnectionId(15);
        let runtime =
            Arc::new(FakeListenerRuntime::new(vec![live_info(session_id)]).with_no_listener_handle());
        let context = listener_test_context(runtime.clone(), thread_id, connection_id).await;

        let result = ensure_conversation_listener(context, thread_id, connection_id).await;

        assert!(matches!(
            result,
            Ok(EnsureConversationListenerResult::Attached)
        ));
        assert_eq!(runtime.info_calls.load(Ordering::SeqCst), 1);
        assert_eq!(runtime.listener_handle_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn listener_attach_reports_connection_closed_before_subscription() {
        let thread_id = ThreadId::new();
        let session_id = SessionId::new();
        let connection_id = ConnectionId(16);
        let runtime = Arc::new(FakeListenerRuntime::new(vec![live_info(session_id)]));
        let context = listener_test_context(runtime.clone(), thread_id, connection_id).await;
        context
            .thread_state_manager
            .remove_connection(connection_id)
            .await;

        let result = ensure_conversation_listener(context, thread_id, connection_id).await;

        assert!(matches!(
            result,
            Ok(EnsureConversationListenerResult::ConnectionClosed)
        ));
        assert_eq!(runtime.info_calls.load(Ordering::SeqCst), 1);
        assert_eq!(runtime.listener_handle_calls.load(Ordering::SeqCst), 1);
    }

    struct FakeThreadLifecycleRuntime {
        status: std::sync::Mutex<AgentStatus>,
        status_read_started: tokio::sync::Mutex<Option<oneshot::Sender<()>>>,
        status_read_release: tokio::sync::Mutex<Option<oneshot::Receiver<()>>>,
        active_event_subscriptions: Arc<thread_service_api::ActiveEventSubscriptionTracker>,
    }

    impl FakeThreadLifecycleRuntime {
        fn new(status: AgentStatus) -> Self {
            Self {
                status: std::sync::Mutex::new(status),
                status_read_started: tokio::sync::Mutex::new(None),
                status_read_release: tokio::sync::Mutex::new(None),
                active_event_subscriptions: Arc::new(
                    thread_service_api::ActiveEventSubscriptionTracker::default(),
                ),
            }
        }

        fn with_blocked_status_read(
            status: AgentStatus,
            status_read_started: oneshot::Sender<()>,
            status_read_release: oneshot::Receiver<()>,
        ) -> Self {
            Self {
                status: std::sync::Mutex::new(status),
                status_read_started: tokio::sync::Mutex::new(Some(status_read_started)),
                status_read_release: tokio::sync::Mutex::new(Some(status_read_release)),
                active_event_subscriptions: Arc::new(
                    thread_service_api::ActiveEventSubscriptionTracker::default(),
                ),
            }
        }

        fn set_status(&self, status: AgentStatus) {
            *self.status.lock().expect("status lock") = status;
        }
    }

    impl ThreadLifecycleRuntime for FakeThreadLifecycleRuntime {
        fn shutdown_all_threads_bounded<'a>(
            &'a self,
            _timeout: Duration,
        ) -> thread_service_api::ThreadServiceFuture<
            'a,
            thread_service_api::ThreadShutdownReport,
        > {
            Box::pin(async { thread_service_api::ThreadShutdownReport::default() })
        }

        fn shutdown_all_threads_for_runtime_teardown_bounded<'a>(
            &'a self,
            _timeout: Duration,
        ) -> thread_service_api::ThreadServiceFuture<
            'a,
            thread_service_api::ThreadShutdownReport,
        > {
            Box::pin(async { thread_service_api::ThreadShutdownReport::default() })
        }

        fn shutdown_live_thread<'a>(
            &'a self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<String>> {
            Box::pin(async { Ok(String::new()) })
        }

        fn remove_live_thread<'a>(
            &'a self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'a, bool> {
            Box::pin(async { true })
        }

        fn subscribe_thread_created(
            &self,
        ) -> tokio::sync::broadcast::Receiver<thread_service_api::ThreadCreatedEvent> {
            tokio::sync::broadcast::channel(1).1
        }

        fn live_thread_agent_status<'a>(
            &'a self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'a, CodexResult<AgentStatus>> {
            Box::pin(async move {
                if let Some(started) = self.status_read_started.lock().await.take() {
                    let _ = started.send(());
                }
                if let Some(release) = self.status_read_release.lock().await.take() {
                    let _ = release.await;
                }
                Ok(self.status.lock().expect("status lock").clone())
            })
        }

        fn live_thread_runtime_status<'a>(
            &'a self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            'a,
            CodexResult<thread_service_api::ThreadRuntimeStatus>,
        > {
            Box::pin(async { Ok(thread_service_api::ThreadRuntimeStatus::Complete) })
        }

        fn subscribe_live_thread_status<'a>(
            &'a self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            'a,
            CodexResult<watch::Receiver<AgentStatus>>,
        > {
            let status = self.status.lock().expect("status lock").clone();
            Box::pin(async move { Ok(watch::channel(status).1) })
        }

        fn active_event_subscriptions(
            &self,
        ) -> Arc<thread_service_api::ActiveEventSubscriptionTracker> {
            Arc::clone(&self.active_event_subscriptions)
        }
    }

    fn thread_with_lifecycle_status(lifecycle_status: ThreadLifecycleStatus) -> Thread {
        Thread {
            id: "thread-id".to_string(),
            session_id: "thread-id".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status,
            path: None,
            cwd: AbsolutePathBuf::try_from(std::path::PathBuf::from("/tmp")).expect("absolute cwd"),
            cli_version: "0.0.0".to_string(),
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            source: protocol::protocol::SessionSource::Cli.into(),
            thread_source: Some(app_server_protocol::ThreadSource::User),
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
        }
    }

    #[test]
    fn live_non_not_loaded_status_overrides_persisted_status() {
        let mut thread = thread_with_lifecycle_status(ThreadLifecycleStatus::completed(Some(
            "done".to_string(),
        )));

        set_thread_status_and_interrupt_stale_turns(
            &mut thread,
            ThreadLifecycleStatus::Active {
                active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running],
            },
            false,
        );

        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Active {
                active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running],
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn external_idle_unload_watcher_retries_after_full_delay_then_unloads_once() {
        let thread_id = ThreadId::new();
        let runtime = Arc::new(FakeThreadLifecycleRuntime::new(AgentStatus::Running));
        let runtime_trait: Arc<dyn ThreadLifecycleRuntime> = runtime.clone();
        let pending_thread_unloads = Arc::new(Mutex::new(HashSet::new()));
        let (_has_subscribers_tx, has_subscribers_rx) = watch::channel(false);
        let attempt_has_subscribers_rx = has_subscribers_rx.clone();
        let (_cancel_tx, cancel_rx) = oneshot::channel();
        let delay = Duration::from_secs(60);
        let attempt_calls = Arc::new(AtomicUsize::new(0));
        let unload_calls = Arc::new(AtomicUsize::new(0));
        let (watcher_started_tx, watcher_started_rx) = oneshot::channel();

        let watcher = tokio::spawn({
            let runtime = Arc::clone(&runtime);
            let runtime_trait = Arc::clone(&runtime_trait);
            let pending_thread_unloads = Arc::clone(&pending_thread_unloads);
            let attempt_calls = Arc::clone(&attempt_calls);
            let unload_calls = Arc::clone(&unload_calls);
            async move {
                let watcher_future = run_external_idle_unload_watcher(
                    has_subscribers_rx,
                    cancel_rx,
                    delay,
                    move || {
                        let attempt_number = attempt_calls.fetch_add(1, Ordering::SeqCst) + 1;
                        if attempt_number == 2 {
                            runtime.set_status(AgentStatus::Shutdown);
                        }
                        let runtime_trait = Arc::clone(&runtime_trait);
                        let pending_thread_unloads = Arc::clone(&pending_thread_unloads);
                        let has_subscribers_rx = attempt_has_subscribers_rx.clone();
                        let unload_calls = Arc::clone(&unload_calls);
                        async move {
                            attempt_external_idle_unload(
                                &runtime_trait,
                                &pending_thread_unloads,
                                &has_subscribers_rx,
                                thread_id,
                                move || async move {
                                    unload_calls.fetch_add(1, Ordering::SeqCst);
                                },
                            )
                            .await
                        }
                    },
                );
                tokio::pin!(watcher_future);
                std::future::poll_fn(|cx| {
                    match std::future::Future::poll(watcher_future.as_mut(), cx) {
                        std::task::Poll::Pending => std::task::Poll::Ready(()),
                        std::task::Poll::Ready(()) => {
                            panic!("watcher should wait for its initial deadline")
                        }
                    }
                })
                .await;
                watcher_started_tx
                    .send(())
                    .expect("watcher startup receiver should remain open");
                watcher_future.await;
            }
        });
        tokio::time::timeout(Duration::from_secs(1), watcher_started_rx)
            .await
            .expect("watcher should start before timeout")
            .expect("watcher should start");

        tokio::time::advance(delay).await;
        for _ in 0..10 {
            if attempt_calls.load(Ordering::SeqCst) == 1 {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(attempt_calls.load(Ordering::SeqCst), 1);
        assert_eq!(unload_calls.load(Ordering::SeqCst), 0);
        assert!(!pending_thread_unloads.lock().await.contains(&thread_id));

        tokio::time::advance(delay - Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
        assert_eq!(attempt_calls.load(Ordering::SeqCst), 1);
        assert_eq!(unload_calls.load(Ordering::SeqCst), 0);

        tokio::time::advance(Duration::from_millis(1)).await;
        for _ in 0..10 {
            if attempt_calls.load(Ordering::SeqCst) == 2 {
                break;
            }
            tokio::task::yield_now().await;
        }
        assert_eq!(attempt_calls.load(Ordering::SeqCst), 2);
        assert_eq!(unload_calls.load(Ordering::SeqCst), 1);
        tokio::time::timeout(Duration::from_secs(1), watcher)
            .await
            .expect("watcher should finish after the second full delay")
            .expect("watcher task should not panic");
        assert!(pending_thread_unloads.lock().await.contains(&thread_id));
    }

    #[tokio::test]
    async fn external_idle_unload_pending_entry_prevents_duplicate_unload() {
        let thread_id = ThreadId::new();
        let runtime_trait: Arc<dyn ThreadLifecycleRuntime> =
            Arc::new(FakeThreadLifecycleRuntime::new(AgentStatus::Shutdown));
        let pending_thread_unloads = Arc::new(Mutex::new(HashSet::from([thread_id])));
        let (_has_subscribers_tx, has_subscribers_rx) = watch::channel(false);
        let unload_calls = Arc::new(AtomicUsize::new(0));

        let unloaded = attempt_external_idle_unload(
            &runtime_trait,
            &pending_thread_unloads,
            &has_subscribers_rx,
            thread_id,
            {
                let unload_calls = Arc::clone(&unload_calls);
                move || async move {
                    unload_calls.fetch_add(1, Ordering::SeqCst);
                }
            },
        )
        .await;
        assert!(!unloaded);
        assert_eq!(unload_calls.load(Ordering::SeqCst), 0);
        assert!(pending_thread_unloads.lock().await.contains(&thread_id));
    }

    #[tokio::test]
    async fn external_idle_unload_preserves_subscription_added_during_status_check() {
        let thread_id = ThreadId::new();
        let connection_a = ConnectionId(1);
        let connection_b = ConnectionId(2);
        let thread_state_manager = ThreadStateManager::new();
        thread_state_manager
            .connection_initialized(connection_a, ConnectionCapabilities::default())
            .await;
        thread_state_manager
            .connection_initialized(connection_b, ConnectionCapabilities::default())
            .await;
        thread_state_manager
            .try_ensure_connection_subscribed(thread_id, connection_a)
            .await
            .expect("first connection should subscribe");
        let has_subscribers_rx = thread_state_manager
            .subscribe_to_has_connections(thread_id)
            .await
            .expect("thread should expose subscription state");
        assert!(
            thread_state_manager
                .unsubscribe_connection_from_thread(thread_id, connection_a)
                .await
        );
        assert!(!*has_subscribers_rx.borrow());

        let (status_read_started_tx, status_read_started_rx) = oneshot::channel();
        let (status_read_release_tx, status_read_release_rx) = oneshot::channel();
        let runtime: Arc<dyn ThreadLifecycleRuntime> =
            Arc::new(FakeThreadLifecycleRuntime::with_blocked_status_read(
                AgentStatus::Shutdown,
                status_read_started_tx,
                status_read_release_rx,
            ));
        let pending_thread_unloads = Arc::new(Mutex::new(HashSet::new()));
        let unload_calls = Arc::new(AtomicUsize::new(0));
        let attempt = tokio::spawn({
            let runtime = Arc::clone(&runtime);
            let pending_thread_unloads = Arc::clone(&pending_thread_unloads);
            let unload_calls = Arc::clone(&unload_calls);
            async move {
                attempt_external_idle_unload(
                    &runtime,
                    &pending_thread_unloads,
                    &has_subscribers_rx,
                    thread_id,
                    move || async move {
                        unload_calls.fetch_add(1, Ordering::SeqCst);
                    },
                )
                .await
            }
        });

        tokio::time::timeout(Duration::from_secs(1), status_read_started_rx)
            .await
            .expect("status read should start before timeout")
            .expect("status read should start");
        assert!(
            thread_state_manager
                .try_add_connection_to_thread(thread_id, connection_b)
                .await
        );
        status_read_release_tx
            .send(())
            .expect("status read should still be waiting");

        assert!(
            !tokio::time::timeout(Duration::from_secs(1), attempt)
                .await
                .expect("unload attempt should complete before timeout")
                .expect("unload attempt should not panic")
        );
        assert_eq!(unload_calls.load(Ordering::SeqCst), 0);
        assert!(!pending_thread_unloads.lock().await.contains(&thread_id));
        assert_eq!(
            thread_state_manager.subscribed_connection_ids(thread_id).await,
            vec![connection_b]
        );
    }
}

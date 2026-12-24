use super::session::ThreadWaitSource;
use super::thread_wait::ThreadWaitOutcome;
use super::thread_wait::poll_event_result;
use super::thread_wait::poll_event_timeout_result;
use super::*;

impl Session {
    pub(crate) async fn sync_mailbox_pending_buffer(&self) {
        self.mailbox_rx.lock().await.drain_incoming_to_pending();
    }

    pub(crate) async fn has_thread_pending_work_locked(&self) -> bool {
        if !self.idle_pending_input.lock().await.is_empty() {
            return true;
        }
        self.mailbox_rx.lock().await.has_pending_trigger_turn()
    }

    pub(crate) async fn has_pending_turn_input_locked(&self) -> bool {
        if !self.idle_pending_input.lock().await.is_empty() {
            return true;
        }
        self.mailbox_rx.lock().await.has_pending()
    }

    /// Inject additional user input into the currently active turn.
    ///
    /// Returns the active turn id when accepted.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn steer_input(
        &self,
        input: Vec<UserInput>,
        expected_turn_id: Option<&str>,
        responsesapi_client_metadata: Option<HashMap<String, String>>,
    ) -> Result<String, SteerInputError> {
        let mut active = self.active_turn.lock().await;
        let Some(active_turn) = active.as_mut() else {
            return validate_steer_input(input, expected_turn_id, None)
                .map(|validated| validated.active_turn_id);
        };

        let Some((active_turn_id, active_task)) = active_turn.tasks.first() else {
            return validate_steer_input(input, expected_turn_id, None)
                .map(|validated| validated.active_turn_id);
        };

        let active_turn_id = active_turn_id.clone();
        let active_task_kind = active_task.kind;
        let active_turn_context = Arc::clone(&active_task.turn_context);
        let validated = validate_steer_input(
            input,
            expected_turn_id,
            Some(ActiveSteerTurn {
                turn_id: &active_turn_id,
                task_kind: steerable_task_kind(active_task_kind),
            }),
        )?;

        if let Some(responsesapi_client_metadata) = responsesapi_client_metadata {
            active_turn_context
                .turn_metadata_state
                .set_responsesapi_client_metadata(responsesapi_client_metadata);
        }

        let mut turn_state = active_turn.turn_state.lock().await;
        let projected = model_input::project_user_input(validated.input.clone());
        let response_item = projected.response_input_item.into();
        turn_state.push_pending_input(PendingInputItem::user_message(
            validated.input,
            response_item,
            projected.model_input_provenance,
        ));
        turn_state.accept_async_input_for_current_turn();
        self.note_thread_wait_event(ThreadWaitSource::UserInput);
        Ok(validated.active_turn_id)
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "finishing-turn checks and next-turn queueing must remain scheduler-atomic"
    )]
    pub(crate) async fn queue_user_input_for_next_turn_if_finishing(
        &self,
        input: Vec<UserInput>,
    ) -> Result<(), Vec<UserInput>> {
        let _scheduler = self.scheduler.lock().await;
        let active = self.active_turn.lock().await;
        let Some(active_turn) = active.as_ref() else {
            return Err(input);
        };
        if !active_turn.tasks.is_empty() {
            return Err(input);
        }
        if active_turn
            .turn_state
            .lock()
            .await
            .accepts_async_input_for_current_turn()
        {
            return Err(input);
        }
        let projected = model_input::project_user_input(input.clone());
        self.idle_pending_input
            .lock()
            .await
            .push(PendingInputItem::user_message(
                input,
                projected.response_input_item.into(),
                projected.model_input_provenance,
            ));
        self.note_thread_wait_event(ThreadWaitSource::UserInput);
        Ok(())
    }

    /// Queue user input for the next turn regardless of the current turn state.
    ///
    /// Used by the explicit "queue while the turn is retrying" path. Unlike
    /// `steer_input`, this never injects the input immediately. It stays visible
    /// as unconsumed until either the running turn admits it at its next
    /// sampling boundary (see `admit_idle_pending_input_for_active_turn`) or the
    /// next turn starts.
    pub async fn queue_user_input_for_next_turn(
        self: &Arc<Self>,
        input: Vec<UserInput>,
        expected_turn_id: Option<&str>,
    ) -> Result<String, SteerInputError> {
        if input.is_empty() {
            return Err(SteerInputError::EmptyInput);
        }
        let active_turn_id = self
            .active_turn
            .lock()
            .await
            .as_ref()
            .and_then(|active_turn| active_turn.tasks.first().map(|(id, _)| id.clone()));
        if let (Some(expected), Some(actual)) = (expected_turn_id, active_turn_id.as_deref())
            && expected != actual
        {
            return Err(SteerInputError::ExpectedTurnMismatch {
                expected: expected.to_string(),
                actual: actual.to_string(),
            });
        }
        let projected = model_input::project_user_input(input.clone());
        let item = PendingInputItem::queued_user_message(
            input,
            projected.response_input_item.into(),
            projected.model_input_provenance,
            uuid::Uuid::new_v4().to_string(),
            now_unix_timestamp_ms(),
        );
        {
            let _scheduler = self.scheduler.lock().await;
            self.idle_pending_input.lock().await.push(item);
        }
        self.note_thread_wait_event(ThreadWaitSource::QueuedInput);
        // Always ask the scheduler to admit pending work: it is a no-op while a
        // turn is active, and it closes the race where the current turn finished
        // between the enqueue and this call. With no active turn the queued
        // input starts a new turn before this call returns. The bounded retry
        // covers the window where the finishing turn has already decided not to
        // start pending work but has not yet cleared `active_turn`.
        for _ in 0..3 {
            self.maybe_start_turn_for_pending_work().await;
            let active = self.active_turn.lock().await.is_some();
            let queued = !self.idle_pending_input.lock().await.is_empty();
            if active || !queued {
                break;
            }
            tokio::task::yield_now().await;
        }
        // Report the turn that now owns the queued input: the pre-existing
        // active turn when the queue was appended behind a running turn, or the
        // turn that `maybe_start_turn_for_pending_work` just started when the
        // session was idle. The queued item itself stays unconsumed until that
        // turn reaches its next admission boundary, so this only exposes the
        // owning turn's id, never a claim that the input was already consumed.
        let owning_turn_id = self
            .active_turn
            .lock()
            .await
            .as_ref()
            .and_then(|active_turn| active_turn.tasks.first().map(|(id, _)| id.clone()));
        Ok(owning_turn_id.or(active_turn_id).unwrap_or_default())
    }

    /// Admit the idle next-turn queue into the active turn when that turn can
    /// still accept asynchronous input.
    ///
    /// This is the sampling-boundary drain: input queued with
    /// `queueForNextTurn` (the composer's "send while retrying" affordance) must
    /// not stay parked until the turn ends. Once the turn is about to build its
    /// next sampling request it can consume the queue the same way a steer
    /// would.
    ///
    /// Returns `false` when the queue was left untouched, either because there
    /// is no active turn, the turn has already deferred async input to the next
    /// turn, or the idle queue is empty. The defer guard means "this turn
    /// produced its final answer", not "this turn is no longer running": a turn
    /// that is still working always accepts.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "turn acceptance and pending-input admission must remain scheduler-atomic"
    )]
    pub(crate) async fn admit_idle_pending_input_for_active_turn(&self) -> bool {
        let _scheduler = self.scheduler.lock().await;
        let active = self.active_turn.lock().await;
        let Some(active_turn) = active.as_ref() else {
            return false;
        };
        let mut turn_state = active_turn.turn_state.lock().await;
        if !turn_state.accepts_async_input_for_current_turn() {
            return false;
        }
        let mut idle_pending_input = self.idle_pending_input.lock().await;
        if idle_pending_input.is_empty() {
            return false;
        }
        for item in idle_pending_input.drain(..) {
            turn_state.push_pending_input(item);
        }
        true
    }

    /// Ordered user messages still waiting for the next turn.
    ///
    /// Reads only the idle next-turn queue: input steered into the active turn
    /// is never reported. This is a live runtime projection, empty for cold or
    /// restarted threads.
    pub async fn queued_user_input_summaries(
        &self,
    ) -> Vec<thread_service_api::PendingInputSummary> {
        let idle_pending_input = self.idle_pending_input.lock().await;
        idle_pending_input
            .iter()
            .filter_map(|item| match item {
                PendingInputItem::UserMessage {
                    content,
                    queue_id,
                    queued_at_ms,
                    ..
                } => {
                    let queue_id = queue_id.as_ref()?;
                    let queued_at_ms = (*queued_at_ms)?;
                    Some(thread_service_api::PendingInputSummary {
                        id: queue_id.clone(),
                        preview: user_input_preview(content),
                        queued_at_ms,
                    })
                }
                _ => None,
            })
            .collect()
    }

    /// Returns the input if there was no task running to inject into.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn inject_hook_inspectable_items(
        &self,
        input: Vec<ResponseInputItem>,
    ) -> Result<(), Vec<ResponseInputItem>> {
        let mut active = self.active_turn.lock().await;
        match active.as_mut() {
            Some(at) => {
                let mut ts = at.turn_state.lock().await;
                if at.tasks.is_empty() || !ts.accepts_async_input_for_current_turn() {
                    return Err(input);
                }
                for item in input {
                    ts.push_pending_input(PendingInputItem::from(item));
                }
                self.note_thread_wait_event(ThreadWaitSource::AsyncInput);
                Ok(())
            }
            None => Err(input),
        }
    }

    pub(crate) async fn record_memory_citation_for_turn(&self, sub_id: &str) {
        let turn_state = self.turn_state_for_sub_id(sub_id).await;
        let Some(turn_state) = turn_state else {
            return;
        };
        turn_state.lock().await.has_memory_citation = true;
    }

    pub(crate) async fn defer_async_input_to_next_turn(&self, sub_id: &str) {
        let turn_state = self.turn_state_for_sub_id(sub_id).await;
        let Some(turn_state) = turn_state else {
            return;
        };
        turn_state.lock().await.defer_async_input_to_next_turn();
    }

    pub(crate) async fn accept_async_input_for_current_turn(&self, sub_id: &str) {
        let turn_state = self.turn_state_for_sub_id(sub_id).await;
        let Some(turn_state) = turn_state else {
            return;
        };
        turn_state
            .lock()
            .await
            .accept_async_input_for_current_turn();
    }

    async fn turn_state_for_sub_id(
        &self,
        sub_id: &str,
    ) -> Option<Arc<tokio::sync::Mutex<crate::state::TurnState>>> {
        let active = self.active_turn.lock().await;
        active.as_ref().and_then(|active_turn| {
            active_turn
                .tasks
                .contains_key(sub_id)
                .then(|| Arc::clone(&active_turn.turn_state))
        })
    }

    pub(crate) fn note_thread_wait_event(&self, source: ThreadWaitSource) {
        self.thread_wait.note_event(source);
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "pending input routing and active turn checks must remain atomic"
    )]
    async fn route_thread_pending_input(&self, input: PendingInputItem) -> bool {
        let _scheduler = self.scheduler.lock().await;
        let should_start_turn = input.trigger_turn();
        let mut active = self.active_turn.lock().await;
        if let Some(active_turn) = active.as_mut() {
            let mut turn_state = active_turn.turn_state.lock().await;
            if turn_state.accepts_async_input_for_current_turn() {
                turn_state.push_pending_input(input);
            } else {
                self.mailbox.send(input);
                drop(turn_state);
                drop(active);
                self.sync_mailbox_pending_buffer().await;
            }
            return false;
        }

        self.mailbox.send(input);
        drop(active);
        self.sync_mailbox_pending_buffer().await;
        should_start_turn
    }

    async fn thread_wait_current_window(
        &self,
        initial_timeout_ms: i64,
        hard_cap_timeout_ms: i64,
    ) -> Duration {
        self.thread_wait
            .current_window(initial_timeout_ms, hard_cap_timeout_ms)
            .await
    }

    pub(crate) async fn enqueue_mailbox_communication(
        &self,
        communication: InterAgentCommunication,
    ) -> bool {
        let source = thread_wait_source_for_communication(&communication);
        let should_start_turn = self
            .route_thread_pending_input(PendingInputItem::from(communication))
            .await;
        self.note_thread_wait_event(source);
        should_start_turn
    }

    pub(crate) async fn enqueue_async_input(&self, input: PendingInputItem) -> bool {
        let source = thread_wait_source_for_pending_input_item(&input);
        let should_start_turn = self.route_thread_pending_input(input).await;
        self.note_thread_wait_event(source);
        should_start_turn
    }

    #[cfg(test)]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
    pub(crate) async fn has_trigger_turn_mailbox_items(&self) -> bool {
        let _scheduler = self.scheduler.lock().await;
        self.sync_mailbox_pending_buffer().await;
        self.mailbox_rx.lock().await.has_pending_trigger_turn()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "mailbox pending checks must drain under the scheduler lock"
    )]
    pub(crate) async fn has_pending_mailbox_items(&self) -> bool {
        let _scheduler = self.scheduler.lock().await;
        self.sync_mailbox_pending_buffer().await;
        self.mailbox_rx.lock().await.has_pending()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state reads must remain atomic"
    )]
    #[cfg(test)]
    pub(crate) async fn find_pending_input<F, R>(&self, mut f: F) -> Option<R>
    where
        F: FnMut(&PendingInputItem) -> Option<R>,
    {
        let accepts_async_input_for_current_turn = {
            let active = self.active_turn.lock().await;
            if let Some(at) = active.as_ref() {
                let ts = at.turn_state.lock().await;
                if let Some(found) = ts.pending_input().iter().find_map(&mut f) {
                    return Some(found);
                }
                ts.accepts_async_input_for_current_turn()
            } else {
                true
            }
        };
        {
            let idle_pending_input = self.idle_pending_input.lock().await;
            if let Some(found) = idle_pending_input.iter().find_map(&mut f) {
                return Some(found);
            }
        }
        if !accepts_async_input_for_current_turn {
            return None;
        }
        let _scheduler = self.scheduler.lock().await;
        self.sync_mailbox_pending_buffer().await;
        let mut mailbox_rx = self.mailbox_rx.lock().await;
        mailbox_rx.pending().find_map(f)
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and pending input updates must remain atomic"
    )]
    #[cfg(test)]
    pub(crate) async fn clear_child_completion_pending_input(
        &self,
        child_thread_id: ThreadId,
    ) -> usize {
        let _scheduler = self.scheduler.lock().await;
        let mut removed = Vec::new();
        {
            let mut active = self.active_turn.lock().await;
            if let Some(at) = active.as_mut() {
                let mut ts = at.turn_state.lock().await;
                removed.extend(ts.extract_pending_input_matching(|item| {
                    matches_child_completion(item, child_thread_id)
                }));
            }
        }
        {
            let mut idle_pending_input = self.idle_pending_input.lock().await;
            let mut kept = Vec::with_capacity(idle_pending_input.len());
            for item in idle_pending_input.drain(..) {
                if matches_child_completion(&item, child_thread_id) {
                    removed.push(item);
                } else {
                    kept.push(item);
                }
            }
            *idle_pending_input = kept;
        }
        {
            let mut mailbox_rx = self.mailbox_rx.lock().await;
            mailbox_rx.drain_incoming_to_pending();
            removed.extend(
                mailbox_rx.extract_matching(|item| matches_child_completion(item, child_thread_id)),
            );
        }
        if removed.is_empty() {
            return 0;
        }
        removed.len()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn prepend_pending_input(&self, input: Vec<PendingInputItem>) -> Result<(), ()> {
        let mut active = self.active_turn.lock().await;
        match active.as_mut() {
            Some(at) => {
                let mut ts = at.turn_state.lock().await;
                ts.prepend_pending_input(input);
                Ok(())
            }
            None => Err(()),
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub async fn get_pending_input(&self) -> Vec<PendingInputItem> {
        let _scheduler = self.scheduler.lock().await;
        let (mut pending_input, accepts_async_input_for_current_turn) = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) => {
                    let mut ts = at.turn_state.lock().await;
                    (
                        ts.take_pending_input(),
                        ts.accepts_async_input_for_current_turn(),
                    )
                }
                None => (Vec::new(), true),
            }
        };
        if !accepts_async_input_for_current_turn {
            return pending_input;
        }
        let mailbox_items = {
            let mut mailbox_rx = self.mailbox_rx.lock().await;
            mailbox_rx.drain_incoming_to_pending();
            mailbox_rx.drain()
        };
        pending_input.extend(mailbox_items);
        pending_input
    }

    /// Queue response items to be injected into the next active turn created for this session.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "next-turn queueing must remain scheduler-atomic"
    )]
    pub(crate) async fn queue_response_items_for_next_turn(&self, items: Vec<PendingInputItem>) {
        if items.is_empty() {
            return;
        }

        {
            let _scheduler = self.scheduler.lock().await;
            self.idle_pending_input.lock().await.extend(items);
        }
        self.note_thread_wait_event(ThreadWaitSource::QueuedInput);
    }

    pub(crate) async fn take_queued_response_items_for_next_turn(&self) -> Vec<PendingInputItem> {
        std::mem::take(&mut *self.idle_pending_input.lock().await)
    }

    /// Drains mailbox items into the caller-owned pending input. Callers must
    /// already hold the scheduler and active-turn locks (for example the task
    /// install path that admits pending input atomically).
    pub(crate) async fn drain_mailbox_pending_input(&self) -> Vec<PendingInputItem> {
        let mut mailbox_rx = self.mailbox_rx.lock().await;
        mailbox_rx.drain_incoming_to_pending();
        mailbox_rx.drain()
    }

    #[cfg(test)]
    pub(crate) async fn has_queued_response_items_for_next_turn(&self) -> bool {
        !self.idle_pending_input.lock().await.is_empty()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state reads must remain atomic"
    )]
    pub async fn has_pending_input(&self) -> bool {
        let (has_turn_pending_input, accepts_async_input_for_current_turn) = {
            let active = self.active_turn.lock().await;
            match active.as_ref() {
                Some(at) => {
                    let ts = at.turn_state.lock().await;
                    (
                        ts.has_pending_input(),
                        ts.accepts_async_input_for_current_turn(),
                    )
                }
                None => (false, true),
            }
        };
        if has_turn_pending_input {
            return true;
        }
        if !accepts_async_input_for_current_turn {
            return false;
        }
        self.has_pending_mailbox_items().await
    }

    pub async fn interrupt_task(self: &Arc<Self>) {
        info!("interrupt received: abort current task, if any");
        let had_active_turn = self.active_turn.lock().await.is_some();
        // A user Stop/cancel is not a shutdown: record it as `Cancelled` so it is
        // never treated as a restart-recovery candidate. Even without an active
        // task, interrupt handling pauses any active goal.
        self.abort_all_tasks(TurnAbortReason::Cancelled).await;
        if !had_active_turn {
            self.services
                .mcp_service
                .cancel_startup(self.as_ref())
                .await;
        }
    }

    #[expect(clippy::await_holding_invalid_type, reason = "scheduler and active_turn locks are held in fixed order so pending-input counts are read atomically")]
    pub(crate) async fn pending_poll_event_counts(
        &self,
    ) -> std::collections::BTreeMap<String, usize> {
        let mut counts = std::collections::BTreeMap::new();
        let accepts_async_input_for_current_turn = {
            let active = self.active_turn.lock().await;
            if let Some(at) = active.as_ref() {
                let ts = at.turn_state.lock().await;
                for item in ts.pending_input() {
                    increment_pending_poll_event_count(&mut counts, item);
                }
                ts.accepts_async_input_for_current_turn()
            } else {
                true
            }
        };
        {
            let idle_pending_input = self.idle_pending_input.lock().await;
            for item in idle_pending_input.iter() {
                increment_pending_poll_event_count(&mut counts, item);
            }
        }
        if !accepts_async_input_for_current_turn {
            return counts;
        }
        let _scheduler = self.scheduler.lock().await;
        self.sync_mailbox_pending_buffer().await;
        let mut mailbox_rx = self.mailbox_rx.lock().await;
        for item in mailbox_rx.pending() {
            increment_pending_poll_event_count(&mut counts, item);
        }
        counts
    }

    #[expect(clippy::await_holding_invalid_type, reason = "scheduler and active_turn locks are held in fixed order so pending poll events are read atomically")]
    async fn pending_thread_poll_events(
        &self,
        wake_source: Option<ThreadWaitSource>,
    ) -> PendingThreadPollEvents {
        let mut events = PendingThreadPollEvents::new(wake_source);
        let accepts_async_input_for_current_turn = {
            let active = self.active_turn.lock().await;
            if let Some(at) = active.as_ref() {
                let ts = at.turn_state.lock().await;
                for item in ts.pending_input() {
                    events.push(item);
                }
                ts.accepts_async_input_for_current_turn()
            } else {
                true
            }
        };
        {
            let idle_pending_input = self.idle_pending_input.lock().await;
            for item in idle_pending_input.iter() {
                events.push(item);
            }
        }
        if !accepts_async_input_for_current_turn {
            return events;
        }
        let _scheduler = self.scheduler.lock().await;
        self.sync_mailbox_pending_buffer().await;
        let mut mailbox_rx = self.mailbox_rx.lock().await;
        for item in mailbox_rx.pending() {
            events.push(item);
        }
        events
    }

    pub(crate) async fn poll_event(
        &self,
        request: thread_service_api::ThreadPollEventRequest,
    ) -> Result<thread_service_api::ThreadPollEventResult, tool_service_api::FunctionCallError>
    {
        let metadata = self.poll_event_timeout_metadata(request).await?;
        let thread_wait = self.thread_wait.clone();
        let watcher = thread_wait.begin_wait();
        let pending_events = self.pending_thread_poll_events(None).await;
        if let Some(source) = pending_events.wake_source() {
            thread_wait.reset_after_event().await;
            let (event, events) = pending_events.into_payload();
            return Ok(poll_event_result(
                Some(thread_wait_source_hint(source)),
                Some(thread_wait_source_category(source)),
                event,
                events,
                0,
                metadata,
            ));
        }

        match thread_wait.wait(watcher, &metadata).await {
            ThreadWaitOutcome::Event {
                snapshot,
                waited_ms,
            } => {
                let source = snapshot.source;
                let source_hint = source.map(thread_wait_source_hint);
                let source_category = source.map(thread_wait_source_category);
                let (event, events) = self.pending_thread_poll_events(source).await.into_payload();
                Ok(poll_event_result(
                    source_hint,
                    source_category,
                    event,
                    events,
                    waited_ms,
                    metadata,
                ))
            }
            ThreadWaitOutcome::Timeout { waited_ms } => {
                Ok(poll_event_timeout_result(waited_ms, metadata))
            }
        }
    }

    pub(crate) async fn poll_event_timeout_metadata(
        &self,
        request: thread_service_api::ThreadPollEventRequest,
    ) -> Result<
        thread_service_api::ThreadPollEventTimeoutMetadata,
        tool_service_api::FunctionCallError,
    > {
        let initial_timeout_ms = request.initial_timeout_ms.ok_or_else(|| {
            tool_service_api::FunctionCallError::Fatal(
                "poll_event requires initial_timeout_ms to be resolved by the thread runtime"
                    .to_string(),
            )
        })?;
        let hard_cap_timeout_ms = request.hard_cap_timeout_ms.ok_or_else(|| {
            tool_service_api::FunctionCallError::Fatal(
                "poll_event requires hard_cap_timeout_ms to be resolved by the thread runtime"
                    .to_string(),
            )
        })?;
        let current_timeout = self
            .thread_wait_current_window(initial_timeout_ms, hard_cap_timeout_ms)
            .await;
        let current_timeout_ms = current_timeout.as_millis() as i64;
        Ok(thread_service_api::ThreadPollEventTimeoutMetadata {
            initial_timeout_ms,
            current_timeout_ms,
            hard_cap_timeout_ms,
        })
    }
}

#[cfg(test)]
fn matches_child_completion(item: &PendingInputItem, child_thread_id: ThreadId) -> bool {
    match item {
        PendingInputItem::InterAgentCommunication(communication)
        | PendingInputItem::ResponseItem(ResponseItem::InterAgentCommunication {
            communication,
            ..
        })
        | PendingInputItem::HookInspectable(ResponseItem::InterAgentCommunication {
            communication,
            ..
        }) => {
            communication.operation == InterAgentOperation::ChildCompletion
                && communication.sender_thread_id == Some(child_thread_id)
        }
        PendingInputItem::CodeModeNotification(_)
        | PendingInputItem::GoalContext(_)
        | PendingInputItem::UserMessage { .. }
        | PendingInputItem::ResponseItem(_)
        | PendingInputItem::HookInspectable(_) => false,
    }
}

/// Backend-owned preview of a queued user message: first non-empty line,
/// capped at 200 characters. The client renders it verbatim and never truncates
/// again, so the rule lives in exactly one place.
const QUEUED_INPUT_PREVIEW_MAX_CHARS: usize = 200;

fn user_input_preview(content: &[UserInput]) -> String {
    let text = content
        .iter()
        .filter_map(|item| match item {
            UserInput::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ");
    let first_line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("");
    first_line.chars().take(QUEUED_INPUT_PREVIEW_MAX_CHARS).collect()
}

fn thread_wait_source_hint(source: ThreadWaitSource) -> String {
    source.source_hint()
}

fn thread_wait_source_category(source: ThreadWaitSource) -> String {
    source.source_category()
}

fn thread_wait_source_for_communication(
    communication: &InterAgentCommunication,
) -> ThreadWaitSource {
    match communication.operation {
        InterAgentOperation::ChildCompletion => ThreadWaitSource::ChildCompletion,
        _ => ThreadWaitSource::InterAgent,
    }
}

fn thread_wait_source_for_pending_input_item(item: &PendingInputItem) -> ThreadWaitSource {
    match item {
        PendingInputItem::InterAgentCommunication(communication) => {
            thread_wait_source_for_communication(communication)
        }
        PendingInputItem::UserMessage { .. } => ThreadWaitSource::UserInput,
        PendingInputItem::ResponseItem(ResponseItem::Message { role, .. })
        | PendingInputItem::HookInspectable(ResponseItem::Message { role, .. })
        | PendingInputItem::GoalContext(ResponseItem::Message { role, .. })
            if role == "user" =>
        {
            ThreadWaitSource::UserInput
        }
        PendingInputItem::ResponseItem(ResponseItem::CommandExecutionNotification {
            kind: protocol::models::CommandExecutionNotificationKind::Output,
            ..
        })
        | PendingInputItem::HookInspectable(ResponseItem::CommandExecutionNotification {
            kind: protocol::models::CommandExecutionNotificationKind::Output,
            ..
        }) => ThreadWaitSource::CommandOutput,
        PendingInputItem::ResponseItem(ResponseItem::CommandExecutionNotification {
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            ..
        })
        | PendingInputItem::HookInspectable(ResponseItem::CommandExecutionNotification {
            kind: protocol::models::CommandExecutionNotificationKind::Exit,
            ..
        }) => ThreadWaitSource::CommandExit,
        PendingInputItem::CodeModeNotification(_) | PendingInputItem::GoalContext(_) | PendingInputItem::HookInspectable(_) | PendingInputItem::ResponseItem(_) => {
            ThreadWaitSource::AsyncInput
        }
    }
}

fn increment_pending_poll_event_count(
    counts: &mut std::collections::BTreeMap<String, usize>,
    item: &PendingInputItem,
) {
    *counts
        .entry(thread_wait_source_hint(
            thread_wait_source_for_pending_input_item(item),
        ))
        .or_default() += 1;
}

struct PendingThreadPollEvents {
    wake_source: Option<ThreadWaitSource>,
    first_wake_source_event_index: Option<usize>,
    first_event_index: Option<usize>,
    events: Vec<thread_service_api::ThreadPollEvent>,
}

impl PendingThreadPollEvents {
    fn new(wake_source: Option<ThreadWaitSource>) -> Self {
        Self {
            wake_source,
            first_wake_source_event_index: None,
            first_event_index: None,
            events: Vec::new(),
        }
    }

    fn push(&mut self, item: &PendingInputItem) {
        let source = thread_wait_source_for_pending_input_item(item);
        let wake_source = *self.wake_source.get_or_insert(source);
        let Some(event) = thread_poll_event_for_pending_input(item) else {
            return;
        };
        let event_index = self.events.len();
        self.first_event_index.get_or_insert(event_index);
        if source == wake_source {
            self.first_wake_source_event_index
                .get_or_insert(event_index);
        }
        self.events.push(event);
    }

    fn wake_source(&self) -> Option<ThreadWaitSource> {
        self.wake_source
    }

    fn into_payload(
        self,
    ) -> (
        Option<thread_service_api::ThreadPollEvent>,
        Vec<thread_service_api::ThreadPollEvent>,
    ) {
        let event_index = self
            .first_wake_source_event_index
            .or(self.first_event_index);
        let event = event_index.and_then(|index| self.events.get(index).cloned());
        (event, self.events)
    }
}

fn thread_poll_event_for_pending_input(
    item: &PendingInputItem,
) -> Option<thread_service_api::ThreadPollEvent> {
    match item {
        PendingInputItem::InterAgentCommunication(communication)
        | PendingInputItem::ResponseItem(ResponseItem::InterAgentCommunication {
            communication,
            ..
        })
        | PendingInputItem::HookInspectable(ResponseItem::InterAgentCommunication {
            communication,
            ..
        }) => Some(
            thread_service_api::ThreadPollEvent::InterAgentCommunication {
                communication: communication.clone(),
            },
        ),
        PendingInputItem::ResponseItem(ResponseItem::CommandExecutionNotification {
            command_item_id,
            kind,
            message,
            output,
            exit_code,
            created_at_ms,
            ..
        })
        | PendingInputItem::HookInspectable(ResponseItem::CommandExecutionNotification {
            command_item_id,
            kind,
            message,
            output,
            exit_code,
            created_at_ms,
            ..
        }) => Some(
            thread_service_api::ThreadPollEvent::CommandExecutionNotification {
                command_item_id: command_item_id.clone(),
                kind: *kind,
                message: message.clone(),
                output: output.clone(),
                exit_code: *exit_code,
                created_at_ms: *created_at_ms,
            },
        ),
        PendingInputItem::CodeModeNotification(_)
        | PendingInputItem::GoalContext(_)
        | PendingInputItem::UserMessage { .. }
        | PendingInputItem::ResponseItem(_)
        | PendingInputItem::HookInspectable(_) => None,
    }
}

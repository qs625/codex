use super::*;
use std::sync::Weak;
use thread_service_api::CodeModePendingNotification;
use thread_service_api::ThreadTurnCapability;

#[derive(Default)]
pub(crate) struct CodeModeCommitState {
    task: Option<tokio::task::JoinHandle<ProtocolResult<()>>>,
    // Retained after failure for diagnosis, never resubmitted.
    notification: Option<Arc<CodeModePendingNotification>>,
    initial: Option<Arc<CodeModeInitialOutput>>,
}

struct CodeModeInitialOutput {
    origin: Arc<TurnContext>,
    item: ResponseItem,
}

impl Session {
    #[expect(clippy::await_holding_invalid_type, reason = "the code-mode commit lock serializes initial-output commits so a concurrent shutdown cannot interleave a partial commit")]
    pub(crate) async fn commit_code_mode_initial_output(
        &self,
        origin: Arc<TurnContext>,
        item: ResponseItem,
    ) -> ProtocolResult<()> {
        let mut state = self.code_mode_output_commit.lock().await;
        self.settle_code_mode_commit_locked(&mut state).await?;
        if let Some(error) = self.code_mode_output_error.lock().await.as_ref() {
            return Err(ProtocolErr::DurableCheckpointFailed(error.clone()));
        }
        let operation = Arc::new(CodeModeInitialOutput { origin, item });
        state.initial = Some(Arc::clone(&operation));
        let session = self.self_weak.get().and_then(Weak::upgrade)
            .ok_or_else(|| ProtocolErr::DurableCheckpointFailed("exec Session is unavailable".into()))?;
        state.task = Some(tokio::spawn(async move {
            let result = super::turn::record_durable_tool_output(
                operation.item.clone(), session.as_ref(), operation.origin.as_ref(),
            ).await;
            if let Err(error) = &result {
                *session.code_mode_output_error.lock().await = Some(error.to_string());
            }
            result
        }));
        self.settle_code_mode_commit_locked(&mut state).await
    }

    #[cfg(test)]
    pub(super) async fn retained_code_mode_notification_for_test(
        &self,
    ) -> Option<Arc<CodeModePendingNotification>> {
        self.code_mode_output_commit.lock().await.notification.clone()
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the scheduler lock is held so requeued input is not raced by a concurrent turn start")]
    pub(crate) async fn requeue_code_mode_uninspected_input(&self, input: Vec<PendingInputItem>) {
        let _scheduler = self.scheduler.lock().await;
        // The failing consumer may be clearing its active TurnState. Keep
        // untouched input in Session-owned storage, without starting a turn.
        let mut idle = self.idle_pending_input.lock().await;
        let mut input = input;
        input.append(&mut *idle);
        *idle = input;
    }

    pub(crate) async fn enqueue_code_mode_notification(
        &self,
        notification: Arc<CodeModePendingNotification>,
    ) -> Result<(), String> {
        match notification.item() {
            ResponseItem::CodeModeCellNotification {
                status: protocol::models::CodeModeCellStatus::Output,
                content,
                ..
            } if content.is_empty() => return Ok(()),
            ResponseItem::CodeModeCellNotification { .. } => {}
            _ => return Err("expected a typed code-mode cell notification".into()),
        }
        if let Some(error) = self.code_mode_output_error.lock().await.as_ref() {
            return Err(error.clone());
        }
        let should_start = self.enqueue_async_input(
            PendingInputItem::CodeModeNotification(notification),
        ).await;
        if should_start && !self.code_mode_output_budget.is_closed() {
            let mut wake = self.code_mode_output_wake.lock().await;
            if !self.code_mode_output_wake_cancellation.is_cancelled()
                && !self.code_mode_output_budget.is_closed()
                && wake.as_ref().is_none_or(tokio::task::JoinHandle::is_finished)
                && let Some(session) = self.self_weak.get().cloned()
            {
                *wake = Some(tokio::spawn(async move {
                    if let Some(session) = session.upgrade()
                        && !session.code_mode_output_budget.is_closed()
                    {
                        session.maybe_start_turn_for_pending_work_with_cancellable_admission(
                            uuid::Uuid::new_v4().to_string(),
                            Some(session.code_mode_output_wake_cancellation.clone()),
                        ).await;
                    }
                }));
            }
        }
        Ok(())
    }

    /// Serializes cell commits and preserves an ambiguous append/flush failure.
    /// A failed operation is never requeued or retried by this helper.
    #[expect(clippy::await_holding_invalid_type, reason = "the code-mode commit lock is held across the commit so notifications and their error state update atomically")]
    pub(crate) async fn commit_code_mode_notification(
        &self,
        notification: Arc<CodeModePendingNotification>,
    ) -> ProtocolResult<()> {
        let mut state = self.code_mode_output_commit.lock().await;
        if state.task.is_some() {
            let same_operation = state.notification.as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &notification));
            if let Err(error) = self.settle_code_mode_commit_locked(&mut state).await {
                if !same_operation {
                    self.requeue_code_mode_uninspected_input(vec![
                        PendingInputItem::CodeModeNotification(notification),
                    ]).await;
                }
                return Err(error);
            }
            if same_operation {
                return Ok(());
            }
        }
        if let Some(error) = self.code_mode_output_error.lock().await.as_ref() {
            self.requeue_code_mode_uninspected_input(vec![
                PendingInputItem::CodeModeNotification(notification),
            ]).await;
            return Err(ProtocolErr::DurableCheckpointFailed(error.clone()));
        }
        state.notification = Some(Arc::clone(&notification));
        let Some(session) = self.self_weak.get().and_then(Weak::upgrade) else {
            let message = "code-mode Session is unavailable".to_string();
            *self.code_mode_output_error.lock().await = Some(message.clone());
            return Err(ProtocolErr::DurableCheckpointFailed(message));
        };
        state.task = Some(tokio::spawn(async move {
            session.commit_code_mode_notification_owned(notification).await
        }));
        self.settle_code_mode_commit_locked(&mut state).await
    }

    async fn settle_code_mode_commit_locked(&self, state: &mut CodeModeCommitState) -> ProtocolResult<()> {
        let Some(task) = state.task.as_mut() else { return Ok(()) };
        // Await by mutable reference: cancelling this waiter leaves the actual
        // commit and its owned notification in Session state.
        let result = match task.await {
            Ok(result) => result,
            Err(error) => Err(ProtocolErr::DurableCheckpointFailed(
                format!("code-mode commit owner failed: {error}"),
            )),
        };
        state.task = None;
        if result.is_ok() {
            state.notification = None;
            state.initial = None;
        } else if let Err(error) = &result {
            let mut failure = self.code_mode_output_error.lock().await;
            if failure.is_none() {
                *failure = Some(error.to_string());
            }
        }
        result
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the error lock is held while recording the failure so the terminal error is set exactly once")]
    async fn commit_code_mode_notification_owned(
        &self,
        notification: Arc<CodeModePendingNotification>,
    ) -> ProtocolResult<()> {
        let mut failure = self.code_mode_output_error.lock().await;
        if let Some(error) = failure.as_ref() {
            return Err(ProtocolErr::DurableCheckpointFailed(error.clone()));
        }
        let result = async {
            let origin = ThreadTurnCapability::as_any(notification.origin())
                .downcast_ref::<TurnContext>()
                .ok_or_else(|| ProtocolErr::DurableCheckpointFailed(
                    "code-mode notification has an invalid origin capability".into(),
                ))?;
            let belongs_to_session = self.self_weak.get()
                .is_some_and(|session| Weak::ptr_eq(session, &origin.session));
            let valid_item = matches!(
                notification.item(),
                ResponseItem::CodeModeCellNotification {
                    id: Some(_), origin_turn_id, ..
                } if origin_turn_id == &origin.sub_id
            );
            if !belongs_to_session || !valid_item {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "code-mode notification origin or identity mismatch".into(),
                ));
            }
            self.emit_code_mode_notification_durable(origin, notification.item()).await?;
            Ok(())
        }.await;
        if let Err(error) = &result {
            *failure = Some(error.to_string());
        }
        result
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the commit lock is held across the join so the commit completes exactly once")]
    pub(crate) async fn join_code_mode_output_commit(&self) -> ProtocolResult<()> {
        let mut state = self.code_mode_output_commit.lock().await;
        self.settle_code_mode_commit_locked(&mut state).await?;
        if let Some(error) = self.code_mode_output_error.lock().await.as_ref() {
            return Err(ProtocolErr::DurableCheckpointFailed(error.clone()));
        }
        Ok(())
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the wake lock is held across the join so the wake completes exactly once")]
    pub(crate) async fn join_code_mode_output_wake(&self) -> ProtocolResult<()> {
        // Cancellation only affects the wait for admission. A wake that has
        // acquired admission must finish reserve/start before this join returns.
        self.code_mode_output_wake_cancellation.cancel();
        let mut wake = self.code_mode_output_wake.lock().await;
        if let Some(task) = wake.as_mut() {
            // As with a durable commit, cancelling the shutdown waiter must
            // leave the actual operation and its handle owned by Session.
            let result = task.await;
            *wake = None;
            if let Err(error) = result {
                let message = format!("code-mode output wake failed: {error}");
                *self.code_mode_output_error.lock().await = Some(message.clone());
                return Err(ProtocolErr::DurableCheckpointFailed(message));
            }
        }
        Ok(())
    }

    /// Called after producers and normal pending consumers have settled.
    /// Other pending input remains in its original queue.
    #[expect(clippy::await_holding_invalid_type, reason = "commit/scheduler/active_turn/idle locks are held in fixed order during shutdown drain so notifications settle atomically")]
    pub(crate) async fn drain_code_mode_notifications_for_shutdown(&self) -> ProtocolResult<()> {
        self.join_code_mode_output_wake().await?;
        let mut state = self.code_mode_output_commit.lock().await;
        loop {
            self.settle_code_mode_commit_locked(&mut state).await?;
            if let Some(error) = self.code_mode_output_error.lock().await.as_ref() {
                return Err(ProtocolErr::DurableCheckpointFailed(error.clone()));
            }
            // Keep commit -> scheduler order (also used by failed commits).
            // Nothing leaves its Session-owned queue until all lock waits have
            // completed and the existing commit owner can take it synchronously.
            let _scheduler = self.scheduler.lock().await;
            let active = self.active_turn.lock().await;
            let mut turn_state = match active.as_ref() {
                Some(active) => Some(active.turn_state.lock().await),
                None => None,
            };
            let mut idle = self.idle_pending_input.lock().await;
            let mut mailbox = self.mailbox_rx.lock().await;
            mailbox.drain_incoming_to_pending();
            let is_notification = |item: &PendingInputItem| {
                matches!(item, PendingInputItem::CodeModeNotification(_))
            };
            if !turn_state.as_ref().is_some_and(|state| state.pending_input().iter().any(is_notification))
                && !idle.iter().any(is_notification)
                && !mailbox.pending().any(is_notification)
            {
                return Ok(());
            }
            let session = self.self_weak.get().and_then(Weak::upgrade)
                .ok_or_else(|| ProtocolErr::DurableCheckpointFailed("exec Session is unavailable".into()))?;
            let mut selected = false;
            let mut first_notification = |item: &PendingInputItem| {
                if !selected && matches!(item, PendingInputItem::CodeModeNotification(_)) {
                    selected = true;
                    true
                } else {
                    false
                }
            };
            let mut item = turn_state.as_mut().and_then(|state| {
                state.extract_pending_input_matching(&mut first_notification).into_iter().next()
            });
            if item.is_none()
                && let Some(index) = idle.iter().position(&mut first_notification)
            {
                item = Some(idle.remove(index));
            }
            if item.is_none() {
                item = mailbox.extract_matching(&mut first_notification).into_iter().next();
            }
            let Some(PendingInputItem::CodeModeNotification(notification)) = item else {
                return Ok(());
            };
            state.notification = Some(Arc::clone(&notification));
            state.task = Some(tokio::spawn(async move {
                session.commit_code_mode_notification_owned(notification).await
            }));
            drop(mailbox);
            drop(idle);
            drop(turn_state);
            drop(active);
            drop(_scheduler);
            // The next await is at the top of the loop. Cancellation now leaves
            // this operation in state, and every unselected item in its queue.
        }
    }
}

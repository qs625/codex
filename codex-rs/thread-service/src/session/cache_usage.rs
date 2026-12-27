use super::*;
use crate::cache_usage::CacheUsageGuard;
use model_service_api::ModelUsageObservation;
use protocol::protocol::CacheUsageCheckpoint;
use std::sync::atomic::Ordering;

impl Session {
    pub(crate) async fn begin_cache_turn(&self, turn_id: &str) {
        let _write = self.cache_usage_write.lock().await;
        self.cache_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pending(turn_id);
    }

    // Caller holds cache_usage_write from capture through publication.
    async fn write_cache_checkpoint(
        &self,
        turn_id: &str,
        checkpoint: CacheUsageCheckpoint,
    ) -> ProtocolResult<()> {
        let msg = EventMsg::TokenCount(TokenCountEvent {
            info: None,
            rate_limits: None,
            cache_usage: Some(checkpoint),
        });
        let items = [RolloutItem::EventMsg(msg.clone())];
        if let Some(live_thread) = self.live_thread() {
            live_thread.append_items(&items).await.map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!("failed to append cache checkpoint: {err}"))
            })?;
            live_thread.flush().await.map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!("failed to flush cache checkpoint: {err}"))
            })?;
        }
        self.append_display_rollout_items(&items).await;
        self.services.rollout_thread_trace.record_protocol_event(&msg);
        self.deliver_event_raw(Event { id: turn_id.to_string(), msg }).await;
        Ok(())
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the cache-usage write lock is held across the observation await so concurrent cache writes serialize")]
    pub(crate) async fn begin_cache_request(
        &self,
        turn_id: &str,
        observation: Box<dyn ModelUsageObservation>,
        cancellation_token: &CancellationToken,
    ) -> ProtocolResult<CacheUsageGuard> {
        let _write = tokio::select! {
            _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
            guard = self.cache_usage_write.lock() => guard,
        };
        let scope = self.cache_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pending(turn_id);
        if !scope.pending_durable.load(Ordering::SeqCst) {
            let checkpoint = {
                    let mut state = self.cache_usage
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    if self.live_thread().is_none() {
                        state.mark_unknown();
                    }
                    state.checkpoint()
            };
            super::events_history::retry_dispatch_durability(cancellation_token, || {
                self.write_cache_checkpoint(turn_id, checkpoint.clone())
            }).await?;
            scope.pending_durable.store(true, Ordering::SeqCst);
        }
        Ok(CacheUsageGuard::new(Arc::clone(&self.cache_usage), scope, observation))
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the cache-usage write lock is held across the seal so a racing seal cannot append a duplicate settled checkpoint")]
    pub(crate) async fn seal_cache_turn(&self, turn_id: &str) {
        let _write = self.cache_usage_write.lock().await;
        // Sealing twice is harmless only if the second write is skipped: a
        // shutdown that aborts a task on its grace boundary can race the
        // task's own seal, and a duplicate settled checkpoint would then be
        // appended after the first.
        if self
            .cache_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .checkpoint()
            .settled
        {
            return;
        }
        let checkpoint = self
            .cache_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .seal(turn_id);
        if let Some(checkpoint) = checkpoint
            && let Err(err) = self.write_cache_checkpoint(turn_id, checkpoint).await
        {
            self.deliver_cache_write_failure(turn_id).await;
            warn!("failed to persist cache turn close: {err}");
        }
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the cache-usage write lock is held across publishing so usage checkpoints are written in order")]
    pub(crate) async fn publish_cache_usage(&self, turn_id: &str) {
        let _write = self.cache_usage_write.lock().await;
        let checkpoint = self.cache_usage
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .checkpoint();
        if checkpoint.turn_id.as_deref() != Some(turn_id) || checkpoint.settled {
            return;
        }
        if let Err(err) = self.write_cache_checkpoint(turn_id, checkpoint).await {
            self.deliver_cache_write_failure(turn_id).await;
            warn!("failed to persist cache usage: {err}");
        }
    }

    // The caller still owns the write gate. This is a conservative live
    // replacement, never a claim that a durable settled record was written.
    async fn deliver_cache_write_failure(&self, turn_id: &str) {
        let mut checkpoint = {
            let mut state = self.cache_usage
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            state.mark_unknown();
            state.checkpoint()
        };
        checkpoint.settled = false;
        self.deliver_event_raw(Event {
            id: turn_id.to_string(),
            msg: EventMsg::TokenCount(TokenCountEvent {
                info: None,
                rate_limits: None,
                cache_usage: Some(checkpoint),
            }),
        }).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn retry_dispatch_durability_gives_up_after_bounded_attempts() {
        let token = CancellationToken::new();
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let attempts_in_closure = Arc::clone(&attempts);
        let result = super::super::events_history::retry_dispatch_durability(&token, || {
            attempts_in_closure.fetch_add(1, Ordering::SeqCst);
            std::future::ready(Err::<(), _>("flush failed"))
        })
        .await;
        let err = match result {
            Ok(()) => panic!("a permanently failing barrier must surface an error"),
            Err(err) => err,
        };
        assert!(
            err.to_string().contains("flush failed"),
            "error must keep the last failure: {err}"
        );
        assert!(
            matches!(&err, ProtocolErr::DurableCheckpointFailed(_)),
            "expected DurableCheckpointFailed, got {err:?}"
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 10);
    }

    #[tokio::test(start_paused = true)]
    async fn retry_dispatch_durability_returns_ok_after_transient_failures() {
        let token = CancellationToken::new();
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let attempts_in_closure = Arc::clone(&attempts);
        super::super::events_history::retry_dispatch_durability(&token, || {
            let attempt = attempts_in_closure.fetch_add(1, Ordering::SeqCst) + 1;
            let result = if attempt < 3 {
                Err("flush failed")
            } else {
                Ok(())
            };
            std::future::ready(result)
        })
        .await
        .expect("a transient failure must recover");
        assert_eq!(attempts.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn failed_pending_barrier_obeys_cancellation_without_dispatch() {
        let token = CancellationToken::new();
        let attempted = Arc::new(tokio::sync::Notify::new());
        let retry_token = token.clone();
        let retry_attempted = Arc::clone(&attempted);
        let worker = tokio::spawn(async move {
            super::super::events_history::retry_dispatch_durability(&retry_token, || {
                retry_attempted.notify_one();
                std::future::ready(Err::<(), _>("flush failed"))
            }).await
        });
        attempted.notified().await;
        token.cancel();
        let result = tokio::time::timeout(Duration::from_secs(1), worker).await
            .expect("cancel must not await another durability retry")
            .expect("retry task must not panic");
        assert!(matches!(result, Err(ProtocolErr::TurnAborted)));
    }

    #[tokio::test]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
    async fn cancelled_admission_does_not_capture_or_replace_a_scope_behind_write_gate() {
        let (session, _context) = crate::session::tests::make_session_and_context().await;
        session.begin_cache_turn("previous").await;
        let before = session.cache_usage.lock().unwrap().checkpoint();
        let first_write = session.cache_usage_write.lock().await;
        let token = CancellationToken::new();
        token.cancel();
        let result = session.begin_cache_request(
            "replacement",
            Box::new(model_service_api::UnknownModelUsageObservation),
            &token,
        ).await;
        assert!(matches!(result, Err(ProtocolErr::TurnAborted)));
        assert_eq!(session.cache_usage.lock().unwrap().checkpoint(), before);
        drop(first_write);
    }
}

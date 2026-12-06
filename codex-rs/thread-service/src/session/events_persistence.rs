use super::*;
use super::events_history::*;
use protocol::items::InjectedContextKind;
use protocol::items::InjectedContextSection;
use protocol::protocol::InitContextSnapshot;
use protocol::protocol::InitContextStructured;

fn completed_injected_context_id(item: &RolloutItem) -> Option<&str> {
    match item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            TurnItem::InjectedContext(context) => Some(context.id.as_str()),
            _ => None,
        },
        _ => None,
    }
}

impl Session {
    /// Atomically installs one canonical prepared-context fact in live display
    /// state, removing any same-ID variants left by an older runtime.
    #[expect(clippy::await_holding_invalid_type, reason = "the display-items lock is held across installing the prepared fact so display state stays consistent")]
    pub(super) async fn install_canonical_prepared_display_fact(
        &self,
        expected_id: &str,
        item: &RolloutItem,
        projection_turn_id: Option<&str>,
    ) -> bool {
        if completed_injected_context_id(item) != Some(expected_id) {
            return false;
        }
        let mut display_items = self.display_rollout_items.lock().await;
        let first_index = display_items
            .iter()
            .position(|existing| matches!(existing,
                super::display_history::DisplayItemRef::Stored(item)
                    if completed_injected_context_id(item) == Some(expected_id)));
        let canonical_item = first_index
            .and_then(|index| display_items.stored_at(index))
            .and_then(|existing| {
                let mut preserved = existing.clone();
                let (
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(preserved_event)),
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(replacement_event)),
                ) = (&mut preserved, item)
                else {
                    return None;
                };
                preserved_event.item = replacement_event.item.clone();
                Some(preserved)
            })
            .unwrap_or_else(|| item.clone());
        display_items.retain_for_canonical_install(item, projection_turn_id);
        if let Some(index) = first_index {
            let insert_index = index.min(display_items.len());
            display_items.insert(insert_index, canonical_item);
        } else {
            display_items.extend(vec![canonical_item]);
        }
        let mut presentation = self.display_presentation.lock().await;
        crate::live_thread_presentation::replace_live_fields_from_rollout_items(
            &mut presentation,
            display_items.stored_items(),
        );
        presentation.updated_at = Utc::now().timestamp();
        first_index.is_some()
    }

    pub(super) async fn emit_code_mode_notification_durable(
        &self,
        turn_context: &TurnContext,
        item: &ResponseItem,
    ) -> ProtocolResult<()> {
        let event = completed_display_event_from_model_item(
            self.conversation_id,
            turn_context.sub_id.clone(),
            item,
            now_unix_timestamp_ms(),
        ).ok_or_else(|| ProtocolErr::DurableCheckpointFailed(
            "code-mode notification has no typed display projection".into(),
        ))?;
        // Keep the original typed display audit while admitting only safe new
        // image slots into model history. This is not a replay transformation.
        let mut admitted = item.clone();
        crate::tool_image_input::admit_tool_images(&mut admitted);
        self.record_conversation_items_with_display_durable(
            turn_context,
            std::slice::from_ref(&admitted),
            true,
            Some(event),
        ).await
    }

    pub(crate) async fn persist_network_policy_amendment(
        &self,
        amendment: &NetworkPolicyAmendment,
        network_approval_context: &NetworkApprovalContext,
    ) -> anyhow::Result<()> {
        let _refresh_guard = self
            .managed_network_proxy_refresh_lock
            .acquire()
            .await
            .map_err(|_| anyhow::anyhow!("managed network proxy refresh semaphore closed"))?;
        let host = validate_network_policy_amendment_host(amendment, network_approval_context)
            .map_err(anyhow::Error::msg)?;
        let codex_home = self
            .state
            .lock()
            .await
            .session_configuration
            .codex_home()
            .clone();
        let execpolicy_amendment =
            execpolicy_network_rule_amendment(amendment, network_approval_context, &host);

        if let Some(started_network_proxy) = self.services.network_proxy.as_ref() {
            let proxy = started_network_proxy.proxy();
            match amendment.action {
                NetworkPolicyRuleAction::Allow => proxy
                    .add_allowed_domain(&host)
                    .await
                    .map_err(|err| anyhow::anyhow!("failed to update runtime allowlist: {err}"))?,
                NetworkPolicyRuleAction::Deny => proxy
                    .add_denied_domain(&host)
                    .await
                    .map_err(|err| anyhow::anyhow!("failed to update runtime denylist: {err}"))?,
            }
        }

        self.services
            .exec_policy
            .append_network_rule_and_update(
                &codex_home,
                &host,
                execpolicy_amendment.protocol,
                execpolicy_amendment.decision,
                Some(execpolicy_amendment.justification),
            )
            .await
            .map_err(|err| {
                anyhow::anyhow!("failed to persist network policy amendment to execpolicy: {err}")
            })?;

        Ok(())
    }

    pub(super) async fn emit_completed_model_item_display_events(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
    ) {
        for item in items {
            if !is_structured_display_response_item(item) {
                continue;
            }

            self.emit_completed_model_item_display_event(turn_context, item)
                .await;
        }
    }

    /// Records a model checkpoint only after the corresponding rollout items have crossed the
    /// durability barrier. Callers use this before dispatching side-effecting tools and before
    /// treating tool outputs as recovery proof.
    pub(crate) async fn record_conversation_items_durable(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
        require_persistence: bool,
    ) -> ProtocolResult<()> {
        self.record_conversation_items_with_display_durable(turn_context, items, require_persistence, None).await
    }

    async fn record_conversation_items_with_display_durable(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
        require_persistence: bool,
        display_event: Option<EventMsg>,
    ) -> ProtocolResult<()> {
        let mut rollout_items = items
            .iter()
            .cloned()
            .map(RolloutItem::ResponseItem)
            .collect::<Vec<_>>();
        if let Some(event) = &display_event {
            rollout_items.push(RolloutItem::EventMsg(event.clone()));
        }
        if let Some(live_thread) = self.live_thread() {
            live_thread
                .append_items(&rollout_items)
                .await
                .map_err(|err| {
                    ProtocolErr::DurableCheckpointFailed(format!(
                        "failed to append model checkpoint: {err}"
                    ))
                })?;
            live_thread.flush().await.map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to flush model checkpoint: {err}"
                ))
            })?;
        } else if require_persistence {
            return Err(ProtocolErr::DurableCheckpointFailed(
                "session has no persistence backend".to_string(),
            ));
        }
        self.append_display_rollout_items_owned(rollout_items).await;
        self.record_into_history(items, turn_context).await;
        self.send_thread_context_usage_event(turn_context).await;
        if let Some(msg) = display_event {
            self.services.rollout_thread_trace.record_codex_turn_event(&turn_context.sub_id, &msg);
            self.services.rollout_thread_trace.record_tool_call_event(turn_context.sub_id.clone(), &msg);
            self.services.rollout_thread_trace.record_protocol_event(&msg);
            self.deliver_event_raw(Event { id: turn_context.sub_id.clone(), msg }).await;
        }
        Ok(())
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the display-items lock is held across the display append so readers see a consistent snapshot")]
    pub(super) async fn append_display_rollout_items_owned(&self, items: Vec<RolloutItem>) {
        let mut display_items = self.display_rollout_items.lock().await;
        for item in &items {
            if let RolloutItem::EventMsg(EventMsg::ItemRetracted(retraction)) = item {
                display_items.retain_events(|existing| {
                    !rollout_item_contains_retracted_preview(existing, retraction)
                });
            }
        }
        let mut presentation = self.display_presentation.lock().await;
        crate::live_thread_presentation::apply_live_rollout_items_to_presentation(
            &mut presentation,
            &items,
        );
        presentation.updated_at = Utc::now().timestamp();
        display_items.extend(items);
    }

    pub(super) async fn emit_completed_model_item_display_event(
        &self,
        turn_context: &TurnContext,
        item: &ResponseItem,
    ) {
        let now = now_unix_timestamp_ms();
        let event = match completed_display_event_from_model_item(
            self.conversation_id,
            turn_context.sub_id.clone(),
            item,
            now,
        ) {
            Some(event) => event,
            None => EventMsg::ResponseItemCompleted(ResponseItemCompletedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: item.clone(),
                completed_at_ms: now,
            }),
        };
        self.send_event(turn_context, event).await;
    }

    pub(crate) async fn persist_rollout_items_without_display(&self, items: &[RolloutItem]) {
        if let Some(live_thread) = self.live_thread() {
            if let Err(e) = live_thread.append_items(items).await {
                error!("failed to record rollout items: {e:#}");
            } else {
                self.refresh_chat_thread_name_from_store(live_thread).await;
            }
        }
    }

    pub async fn emit_turn_item_completed(&self, turn_context: &TurnContext, item: TurnItem) {
        record_turn_ttfm_metric(turn_context, &item).await;
        self.send_event(
            turn_context,
            EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item,
                completed_at_ms: now_unix_timestamp_ms(),
            }),
        )
        .await;
    }

    pub(crate) async fn emit_model_item_started_display_event(
        &self,
        turn_context: &TurnContext,
        item: &ResponseItem,
    ) {
        let now = now_unix_timestamp_ms();
        let event = match started_display_event_from_model_item(
            self.conversation_id,
            turn_context.sub_id.clone(),
            item,
            now,
        ) {
            Some(event) => event,
            None => EventMsg::ResponseItemStarted(ResponseItemStartedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: item.clone(),
                started_at_ms: now,
            }),
        };
        self.send_event(turn_context, event).await;
    }

    pub(crate) async fn record_network_policy_amendment_message(
        &self,
        sub_id: &str,
        amendment: &NetworkPolicyAmendment,
    ) {
        let fragment = NetworkRuleSaved::new(amendment);
        let text = fragment.render();
        let message: ResponseItem = ContextualUserFragment::into(fragment);

        if let Some(turn_context) = self.turn_context_for_sub_id(sub_id).await {
            self.record_conversation_items(&turn_context, std::slice::from_ref(&message))
                .await;
            return;
        }

        if self
            .inject_hook_inspectable_items(vec![ResponseInputItem::Message {
                role: "developer".to_string(),
                content: vec![ContentItem::InputText { text }],
                phase: None,
            }])
            .await
            .is_err()
        {
            warn!("no active turn found to record network policy amendment message for {sub_id}");
        }
    }

    pub async fn emit_turn_item_started(&self, turn_context: &TurnContext, item: &TurnItem) {
        self.send_event(
            turn_context,
            EventMsg::ItemStarted(ItemStartedEvent {
                thread_id: self.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                item: item.clone(),
                started_at_ms: now_unix_timestamp_ms(),
            }),
        )
        .await;
    }

    pub(crate) async fn record_execpolicy_amendment_message(
        &self,
        sub_id: &str,
        amendment: &ExecPolicyAmendment,
    ) {
        let Some(prefixes) = format_allow_prefixes(vec![amendment.command.clone()]) else {
            warn!("execpolicy amendment for {sub_id} had no command prefix");
            return;
        };
        let fragment = ApprovedCommandPrefixSaved::new(prefixes);
        let text = fragment.render();
        let message: ResponseItem = ContextualUserFragment::into(fragment);

        if let Some(turn_context) = self.turn_context_for_sub_id(sub_id).await {
            self.record_conversation_items(&turn_context, std::slice::from_ref(&message))
                .await;
            return;
        }

        if self
            .inject_hook_inspectable_items(vec![ResponseInputItem::Message {
                role: "developer".to_string(),
                content: vec![ContentItem::InputText { text }],
                phase: None,
            }])
            .await
            .is_err()
        {
            warn!("no active turn found to record execpolicy amendment message for {sub_id}");
        }
    }

    pub(crate) async fn record_response_item_and_emit_turn_item(
        &self,
        turn_context: &TurnContext,
        response_item: ResponseItem,
    ) {
        // Add to conversation history and persist response item to rollout.
        self.record_conversation_items(turn_context, std::slice::from_ref(&response_item))
            .await;

        // Derive a turn item and emit lifecycle events if applicable.
        if let Some(item) = parse_turn_item(&response_item) {
            self.emit_turn_item_started(turn_context, &item).await;
            self.emit_turn_item_completed(turn_context, item).await;
        }
    }

    pub(super) async fn persist_rollout_response_items(&self, items: &[ResponseItem]) {
        let rollout_items: Vec<RolloutItem> = items
            .iter()
            .cloned()
            .map(RolloutItem::ResponseItem)
            .collect();
        self.persist_rollout_items(&rollout_items).await;
    }

    async fn update_last_system_error_from_event(&self, event: &EventMsg) {
        match event {
            EventMsg::Error(error) if error.affects_turn_status() => {
                *self.last_system_error_message.lock().await = Some(error.message.clone());
            }
            EventMsg::TurnStarted(_) | EventMsg::ShutdownComplete => {
                *self.last_system_error_message.lock().await = None;
            }
            _ => {}
        }
    }

    /// The exact `MCP Servers` developer-message text already recorded for this
    /// thread, if any. The tools audit reuses it verbatim for the display
    /// section so the model-visible message and the UI projection are
    /// byte-identical.
    async fn recorded_mcp_servers_section_text(&self) -> Option<String> {
        let state = self.state.lock().await;
        recorded_mcp_servers_text_in_history(state.history.raw_items())
    }

    pub(super) async fn prepared_display_fact(
        &self,
        expected_id: &str,
    ) -> ProtocolResult<Option<DisplayFact>> {
        let live_candidate = {
            let live_items = self.display_rollout_items.lock().await;
            prepared_display_fact(live_items.stored_items(), expected_id)
        };
        let Some(live_thread) = self.live_thread() else {
            return Ok(live_candidate.map(|item| DisplayFact { item }));
        };
        let rollout_path = match live_thread.local_rollout_path().await {
            Ok(Some(path)) => path,
            Ok(None) => {
                return Ok(live_candidate.map(|item| DisplayFact { item }));
            }
            Err(err) => {
                return Err(ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to locate complete rollout lineage for prepared-context recovery: {err}"
                )));
            }
        };
        let segment_paths = rollout::segment_paths_for_rollout(&rollout_path).map_err(|err| {
            ProtocolErr::DurableCheckpointFailed(format!(
                "failed to enumerate complete rollout lineage for prepared-context recovery: {err}"
            ))
        })?;
        let mut durable_candidate = None;
        for segment_path in segment_paths {
            let candidate =
                load_prepared_recovery_segment(&segment_path, None, |selected, item| {
                    fold_prepared_fact(selected, item, expected_id);
                })
                    .await
                    .map_err(|err| {
                        ProtocolErr::DurableCheckpointFailed(format!(
                            "failed to read complete rollout lineage segment {} for prepared-context recovery: {err}",
                            segment_path.display()
                        ))
                    })?;
            if let Some(item) = candidate {
                durable_candidate =
                    select_prepared_display_fact(durable_candidate, item, expected_id);
            }
        }
        Ok(durable_candidate
            .or(live_candidate)
            .map(|item| DisplayFact { item }))
    }

    pub(crate) async fn emit_model_verification(
        self: &Arc<Self>,
        turn_context: &Arc<TurnContext>,
        verifications: Vec<ModelVerification>,
    ) {
        self.send_event(
            turn_context,
            EventMsg::ModelVerification(ModelVerificationEvent { verifications }),
        )
        .await;
    }

    /// Append ResponseItems to the in-memory conversation history only.
    ///
    /// Item preparation (filtering and truncation) runs outside the session
    /// state lock so the critical section only extends the history. Prepared
    /// items depend only on the input slice and the turn's truncation policy,
    /// never on current history contents, so a concurrent rewrite (compaction
    /// or rollback) can only reorder relative to this append; it can never
    /// change which items are appended or their order.
    ///
    /// The split does widen that race window: a rewrite landing between
    /// preparation and the append keeps these items on the rewritten history,
    /// where the previous in-lock form would have discarded them with the old
    /// history. Both remain valid orderings of two concurrent events.
    pub(crate) async fn record_into_history(
        &self,
        items: &[ResponseItem],
        turn_context: &TurnContext,
    ) {
        let prepared = ContextManager::prepare_items(items.iter(), turn_context.truncation_policy);
        let mut state = self.state.lock().await;
        state.record_prepared(prepared);
    }

    async fn persist_compaction_tools_for_boundary(
        &self,
        turn_context: &TurnContext,
        item: TurnItem,
        cancellation_token: &CancellationToken,
    ) -> ProtocolResult<()> {
        let TurnItem::InjectedContext(expected_context) = &item else {
            unreachable!("compaction tools audit is always injected context");
        };
        let item_id = expected_context.id.clone();
        if let Some(display_fact) = self.prepared_display_fact(&item_id).await? {
            let persisted_context = match &display_fact.item {
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    item: TurnItem::InjectedContext(context),
                    ..
                })) => context,
                _ => {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching compact Tools fact is not an ItemCompleted event".to_string(),
                    ));
                }
            };
            let [persisted_tool_section] = persisted_context.sections.as_slice() else {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "matching compact Tools fact must contain exactly one Tools section"
                        .to_string(),
                ));
            };
            if persisted_context.kind != Some(InjectedContextKind::CompactionTools)
                || persisted_context.injection_reason.as_deref() != Some("compaction")
                || !canonical_tools_section_is_self_consistent(
                    &persisted_context.id,
                    0,
                    persisted_tool_section,
                    "compactionBoundary",
                )
            {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "matching compact Tools fact has invalid canonical audit data".to_string(),
                ));
            }
            let Some(live_thread) = self.live_thread() else {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "matching compact Tools fact has no live persistence backend to prove flush"
                        .to_string(),
                ));
            };
            loop {
                tokio::select! {
                    _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
                    result = live_thread.flush() => match result {
                        Ok(()) => break,
                        Err(err) => {
                            warn!(
                                item_id,
                                "failed to prove matching compact Tools fact durable; retrying flush: {err}"
                            );
                            tokio::time::sleep(Duration::from_millis(100)).await;
                        }
                    }
                }
            }
            let had_live_fact = self
                .install_canonical_prepared_display_fact(&item_id, &display_fact.item, Some(&turn_context.sub_id))
                .await;
            if !had_live_fact
                && let RolloutItem::EventMsg(completed @ EventMsg::ItemCompleted(_)) =
                    display_fact.item
            {
                self.deliver_event_raw(Event {
                    id: turn_context.sub_id.clone(),
                    msg: completed,
                })
                .await;
            }
            return Ok(());
        }

        let completed = EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: self.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item,
            completed_at_ms: now_unix_timestamp_ms(),
        });
        let rollout_item = RolloutItem::EventMsg(completed.clone());
        let Some(live_thread) = self.live_thread() else {
            return Err(ProtocolErr::DurableCheckpointFailed(
                "session has no persistence backend for compact Tools audit".to_string(),
            ));
        };
        live_thread
            .append_items(std::slice::from_ref(&rollout_item))
            .await
            .map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to append compact Tools audit before dispatch: {err}"
                ))
            })?;
        loop {
            tokio::select! {
                _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
                result = live_thread.flush() => match result {
                    Ok(()) => break,
                    Err(err) => {
                        warn!(
                            item_id,
                            "failed to flush compact Tools audit before dispatch; retrying without appending again: {err}"
                        );
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                }
            }
        }
        self.append_display_rollout_items(std::slice::from_ref(&rollout_item))
            .await;
        self.deliver_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg: completed,
        })
        .await;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn record_initial_context_and_set_reference_context_item(
        &self,
        turn_context: &TurnContext,
    ) {
        self.record_initial_context_and_set_reference_context_item_timed(turn_context, None)
            .await;
    }

    /// Whether an earlier record already owns the full sections for this
    /// prepared display identity.
    ///
    /// The display store intentionally slims every stored `TurnContext` payload
    /// (see `DisplayRolloutItems`), so it cannot answer this by scanning. Instead
    /// the store records the fact at append time, before slimming, and rebuilds
    /// it from the full replay on cold resume and rollback. The bootstrap turn
    /// (initialization, compaction, tools audit, or a legacy identity synthesized
    /// on resume) is the one that persists the full payload; every later turn
    /// sees it here and persists the identity only.
    async fn has_durable_full_prepared_display(
        &self,
        item: &protocol::protocol::TurnContextItem,
    ) -> bool {
        let Some(prepared_id) = item
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .map(|display| display.id.as_str())
        else {
            return false;
        };
        self.display_rollout_items
            .lock()
            .await
            .has_durable_full_prepared(prepared_id)
    }

    pub(super) async fn emit_model_observed_display_events(
        &self,
        turn_context: &TurnContext,
        items: &[ResponseItem],
    ) {
        let mut events = Vec::new();
        {
            let mut pending = self.model_observed_display_events.lock().await;
            for item in items {
                if let Some(item_id) = response_item_id(item)
                    && let Some(mut item_events) = pending.remove(item_id)
                {
                    events.append(&mut item_events);
                }
            }
        }
        for event in events {
            self.send_event(turn_context, event).await;
        }
    }

    /// Persist the exact provider-facing tools before the first ordinary
    /// sampling dispatch. Existing durable facts win on retry or reload.
    pub(crate) async fn persist_initial_tools_before_dispatch(
        &self,
        turn_context: &TurnContext,
        prepared_tools_json: &[serde_json::Value],
        cancellation_token: &CancellationToken,
    ) -> ProtocolResult<()> {
        // The tool audit is a durable record of the exact provider-facing tool
        // definitions. A session without a live persistence backend (for
        // example an ephemeral guardian-review session) has nowhere to write
        // that record, and the audit is not a precondition for dispatch:
        // failing here aborted every ordinary turn of such a session. Skip the
        // audit entirely, which is exactly the behavior before the audit was
        // introduced.
        if self.live_thread().is_none() {
            return Ok(());
        }
        let tools_json = serde_json::to_string_pretty(prepared_tools_json).map_err(|err| {
            ProtocolErr::Fatal(format!(
                "failed to serialize prepared-context tool audit: {err}"
            ))
        })?;
        let mut reference_context_item = {
            let state = self.state.lock().await;
            state.reference_context_item()
        };
        let prepared_display_id = reference_context_item
            .as_ref()
            .and_then(|item| item.init_context_snapshot.as_ref())
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .map(|context| context.id.clone());
        let (preloaded_prepared_fact, sibling_compaction_boundary_fact) =
            if let Some(initialization_id) = prepared_display_id.as_deref() {
                self.prepared_dispatch_display_facts(initialization_id).await?
            } else {
                (None, None)
            };
        let sibling_compaction_boundary =
            sibling_compaction_boundary_fact
                .as_ref()
                .and_then(|fact| match &fact.item {
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                        item: TurnItem::InjectedContext(context),
                        ..
                    })) => Some(context.clone()),
                    _ => None,
                });
        let mut existing_local_tool_section = None;
        let mut standalone_compaction_tools = None;
        let mut upgrade_tools_to_current = false;
        let mut item = if let Some(snapshot) = reference_context_item
            .as_mut()
            .and_then(|item| item.init_context_snapshot.as_mut())
        {
            // Rollouts written before structured initialization boundaries retain the exact
            // legacy section text but omit the typed display identity. Use the same deterministic
            // compatibility projection as live/cold thread reads so the later durable audit keeps
            // the identity already shown to clients.
            if snapshot.prepared_display_item.is_none() {
                crate::legacy_init_context::ensure_legacy_init_context_snapshot(snapshot);
            }
            let Some(mut context) = snapshot.prepared_display_item.clone() else {
                // The tool audit is a durable record, not a precondition for
                // dispatch. A persisted session restored from a rollout that
                // predates structured init-context identity (e.g. threads older
                // than the identity migration) has no auditable display item and
                // no way to synthesize one. Hard-failing here aborted every
                // ordinary turn of such a session, so skip the audit like the
                // no-live-thread path above. Never fabricate an identity: a
                // synthetic id would record a section the model/UI never saw.
                debug!(
                    thread_id = %self.conversation_id,
                    "skipping prepared-context tool audit: no stable display identity"
                );
                return Ok(());
            };
            if context.kind == Some(InjectedContextKind::CompactionBoundary)
                && context.injection_reason.as_deref() != Some("compaction")
            {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "prepared compaction boundary has invalid canonical audit metadata".to_string(),
                ));
            }
            // Attach the `MCP Servers` section (if this thread recorded one) to
            // the prepared initialization audit, so a single durable record
            // owns both. The section text is the exact model-visible message
            // recorded this turn, so model and UI share one render. An existing
            // section is left untouched (idempotent across retries and resume).
            if matches!(
                context.kind,
                Some(InjectedContextKind::Initialization | InjectedContextKind::CompactionBoundary)
            ) && !context
                .sections
                .iter()
                .any(|section| section.kind == "mcpServers")
                && let Some(text) = self.recorded_mcp_servers_section_text().await
            {
                append_mcp_servers_display_section(&mut context, text);
            }
            let tool_sections = context
                .sections
                .iter()
                .enumerate()
                .filter(|(_, section)| section.kind == "tools")
                .collect::<Vec<_>>();
            if tool_sections.len() > 1 {
                return Err(ProtocolErr::DurableCheckpointFailed(
                    "prepared-context audit contains duplicate Tools sections".to_string(),
                ));
            }
            if let Some((index, section)) = tool_sections.first() {
                let expected_order = *index as u32;
                if context.kind == Some(InjectedContextKind::CompactionBoundary)
                    && !canonical_tools_section_is_self_consistent(
                        &context.id,
                        *index,
                        section,
                        "compactionBoundary",
                    )
                {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "prepared compaction boundary has invalid canonical Tools audit data"
                            .to_string(),
                    ));
                }
                let Some(order) = section.order else {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "prepared-context Tools section is missing its stable order".to_string(),
                    ));
                };
                let expected_id = format!("{}:{expected_order}", context.id);
                if order != expected_order || section.id.as_deref() != Some(expected_id.as_str()) {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "prepared-context Tools section has a mismatched stable identity"
                            .to_string(),
                    ));
                }
                existing_local_tool_section = Some((**section).clone());
            } else if context.kind == Some(InjectedContextKind::CompactionBoundary) {
                standalone_compaction_tools = Some(
                    compaction_tools_display_item_for_boundary(&context.id, prepared_tools_json)
                        .map_err(|err| {
                            ProtocolErr::Fatal(format!(
                                "failed to serialize compact tool audit: {err}"
                            ))
                        })?,
                );
            } else if let Some(boundary) = sibling_compaction_boundary.as_ref() {
                if boundary.kind != Some(InjectedContextKind::CompactionBoundary)
                    || boundary.injection_reason.as_deref() != Some("compaction")
                {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "latest compaction boundary has invalid canonical audit metadata"
                            .to_string(),
                    ));
                }
                let boundary_tool_sections = boundary
                    .sections
                    .iter()
                    .enumerate()
                    .filter(|(_, section)| section.kind == "tools")
                    .collect::<Vec<_>>();
                match boundary_tool_sections.as_slice() {
                    [] => {
                        standalone_compaction_tools = Some(
                            compaction_tools_display_item_for_boundary(
                                &boundary.id,
                                prepared_tools_json,
                            )
                            .map_err(|err| {
                                ProtocolErr::Fatal(format!(
                                    "failed to serialize compact tool audit: {err}"
                                ))
                            })?,
                        );
                    }
                    [(index, section)] => {
                        if !canonical_tools_section_is_self_consistent(
                            &boundary.id,
                            *index,
                            section,
                            "compactionBoundary",
                        ) {
                            return Err(ProtocolErr::DurableCheckpointFailed(
                                "latest compaction boundary has invalid canonical Tools audit data"
                                    .to_string(),
                            ));
                        }
                    }
                    _ => {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "latest compaction boundary contains duplicate Tools sections"
                                .to_string(),
                        ));
                    }
                }
            } else {
                let order = context.sections.len() as u32;
                let tool_section = InjectedContextSection {
                    id: Some(format!("{}:{order}", context.id)),
                    kind: "tools".to_string(),
                    channel: Some("developer".to_string()),
                    placement: Some("initialContext".to_string()),
                    order: Some(order),
                    label: "Tools".to_string(),
                    text: tools_json.clone(),
                    structured: Some(InitContextStructured::Tools {
                        tools: tool_facts(prepared_tools_json),
                    }),
                };
                context.sections.push(tool_section);
                context.preview = format!(
                    "{} context sections and {} tool specifications captured at initialization",
                    context.sections.len().saturating_sub(1),
                    prepared_tools_json.len()
                );
            }
            snapshot.prepared_display_item = Some(context.clone());
            if let Some(assembly) = snapshot.assembly.as_mut() {
                assembly.injection_reason = context.injection_reason.clone();
                // The prepared display item owns the sections; the envelope keeps
                // identity only so the payload is not persisted twice.
                assembly.sections = Vec::new();
            }
            TurnItem::InjectedContext(context)
        } else {
            // No reference init-context snapshot at all (e.g. a resumed legacy
            // thread whose last TurnContext carried none). The audit is not a
            // dispatch precondition, so skip it rather than abort the turn.
            debug!(
                thread_id = %self.conversation_id,
                "skipping prepared-context tool audit: no init-context snapshot"
            );
            return Ok(());
        };
        let item_id = match &item {
            TurnItem::InjectedContext(context) => context.id.clone(),
            _ => unreachable!("prepared-context audit is always injected context"),
        };
        let mut preserved_display_turn_id = None;
        // Legacy snapshots acquire an identity only during normalization above,
        // so they still need their first read here. Never reuse for another ID.
        let prepared_fact = if prepared_display_id.as_deref() == Some(item_id.as_str()) {
            preloaded_prepared_fact
        } else {
            self.prepared_display_fact(&item_id).await?
        };
        if let Some(display_fact) = prepared_fact {
            let persisted_context = match &display_fact.item {
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    item: TurnItem::InjectedContext(context),
                    ..
                })) => context.clone(),
                _ => {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching prepared-context display fact is not an ItemCompleted event"
                            .to_string(),
                    ));
                }
            };
            let persisted_tool_sections = persisted_context
                .sections
                .iter()
                .enumerate()
                .filter(|(_, section)| section.kind == "tools")
                .collect::<Vec<_>>();
            let persisted_fact_requires_tools_upgrade = match persisted_tool_sections.as_slice() {
                [(persisted_index, persisted_tool_section)] => {
                    let expected_order = *persisted_index as u32;
                    let Some(order) = persisted_tool_section.order else {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "persisted prepared-context Tools section is missing its stable order"
                                .to_string(),
                        ));
                    };
                    let expected_id = format!("{}:{expected_order}", persisted_context.id);
                    if order != expected_order
                        || persisted_tool_section.id.as_deref() != Some(expected_id.as_str())
                    {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "persisted prepared-context Tools section has a mismatched stable identity"
                                .to_string(),
                        ));
                    }
                    if existing_local_tool_section
                        .as_ref()
                        .is_some_and(|section| section != *persisted_tool_section)
                    {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "matching prepared-context fact has different canonical Tools audit data"
                                .to_string(),
                        ));
                    }
                    // A durable record from before the `MCP Servers` section
                    // existed has the Tools audit but no MCP section. If this
                    // thread has since recorded one, upgrade instead of
                    // installing the older fact and dropping the section from
                    // the display projection.
                    let expected_has_mcp_section = matches!(
                        &item,
                        TurnItem::InjectedContext(context)
                            if context
                                .sections
                                .iter()
                                .any(|section| section.kind == "mcpServers")
                    );
                    let persisted_has_mcp_section = persisted_context
                        .sections
                        .iter()
                        .any(|section| section.kind == "mcpServers");
                    if expected_has_mcp_section && !persisted_has_mcp_section {
                        // The durable fact predates the `MCP Servers` section.
                        // Rewrite its Tools audit from this dispatch's current
                        // tool set so the upgrade can never persist a stale
                        // catalog captured by an earlier attempt.
                        upgrade_tools_to_current = true;
                        standalone_compaction_tools = None;
                        true
                    } else {
                        standalone_compaction_tools = None;
                        false
                    }
                }
                [] if standalone_compaction_tools.is_some()
                    || sibling_compaction_boundary.is_some() =>
                {
                    false
                }
                [] if persisted_context.kind == Some(InjectedContextKind::Initialization) => {
                    let TurnItem::InjectedContext(expected_context) = &item else {
                        unreachable!("prepared-context audit is always injected context");
                    };
                    let mut expected_baseline = expected_context.clone();
                    // The `MCP Servers` section is added after the initial
                    // context is recorded (once the turn's tool listing has
                    // settled MCP startup), so the durable pre-Tools baseline
                    // legitimately predates it. Strip it here for the same
                    // reason the Tools audit itself is stripped: it is not part
                    // of the baseline being compared.
                    expected_baseline
                        .sections
                        .retain(|section| section.kind != "tools" && section.kind != "mcpServers");
                    let mut preview_labels = Vec::new();
                    for section in &expected_baseline.sections {
                        if !preview_labels.contains(&section.label) {
                            preview_labels.push(section.label.clone());
                        }
                        if preview_labels.len() == 3 {
                            break;
                        }
                    }
                    expected_baseline.preview = preview_labels.join(" • ");
                    if persisted_context != expected_baseline {
                        return Err(ProtocolErr::DurableCheckpointFailed(
                            "matching initialization fact conflicts with its canonical pre-Tools baseline"
                                .to_string(),
                        ));
                    }
                    true
                }
                _ => {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching prepared-context fact must contain exactly one Tools section"
                            .to_string(),
                    ));
                }
            };
            if !persisted_fact_requires_tools_upgrade {
                if let Some(snapshot) = reference_context_item
                    .as_mut()
                    .and_then(|item| item.init_context_snapshot.as_mut())
                {
                    snapshot.prepared_display_item = Some(persisted_context.clone());
                    if let Some(assembly) = snapshot.assembly.as_mut() {
                        assembly.injection_reason = persisted_context.injection_reason.clone();
                        // The prepared display item owns the sections; the envelope
                        // keeps identity only so the payload is not persisted twice.
                        assembly.sections = Vec::new();
                    }
                }
                let Some(live_thread) = self.live_thread() else {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "matching prepared-context fact has no live persistence backend to prove flush"
                            .to_string(),
                    ));
                };
                retry_dispatch_durability(cancellation_token, || live_thread.flush()).await?;
                if let Some(reference_context_item) = reference_context_item.clone() {
                    let mut state = self.state.lock().await;
                    state.set_reference_context_item(Some(reference_context_item));
                }
                let had_live_fact = self
                    .install_canonical_prepared_display_fact(&item_id, &display_fact.item, Some(&turn_context.sub_id))
                    .await;
                if !had_live_fact
                    && let RolloutItem::EventMsg(completed @ EventMsg::ItemCompleted(_)) =
                        display_fact.item
                {
                    let EventMsg::ItemCompleted(completed_event) = &completed else {
                        unreachable!("guarded by ItemCompleted pattern");
                    };
                    self.deliver_event_raw(Event {
                        id: completed_event.turn_id.clone(),
                        msg: completed,
                    })
                    .await;
                }
                if let Some(boundary_fact) = sibling_compaction_boundary_fact {
                    let boundary_id = completed_injected_context_id(&boundary_fact.item)
                        .expect("sibling compaction fact is injected context")
                        .to_string();
                    let had_live_boundary = self
                        .install_canonical_prepared_display_fact(&boundary_id, &boundary_fact.item, Some(&turn_context.sub_id))
                        .await;
                    if !had_live_boundary
                        && let RolloutItem::EventMsg(completed @ EventMsg::ItemCompleted(_)) =
                            boundary_fact.item
                    {
                        let EventMsg::ItemCompleted(completed_event) = &completed else {
                            unreachable!("guarded by ItemCompleted pattern");
                        };
                        self.deliver_event_raw(Event {
                            id: completed_event.turn_id.clone(),
                            msg: completed,
                        })
                        .await;
                    }
                }
                if let Some(compaction_tools) = standalone_compaction_tools {
                    self.persist_compaction_tools_for_boundary(
                        turn_context,
                        compaction_tools,
                        cancellation_token,
                    )
                    .await?;
                }
                return Ok(());
            }
            preserved_display_turn_id = match &display_fact.item {
                RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => {
                    Some(event.turn_id.clone())
                }
                _ => None,
            };
        }
        if let Some(existing_tool_section) = existing_local_tool_section.as_ref() {
            let expected_structured = InitContextStructured::Tools {
                tools: tool_facts(prepared_tools_json),
            };
            let differs = existing_tool_section.text != tools_json
                || existing_tool_section.structured.as_ref() != Some(&expected_structured);
            if differs {
                // On the `MCP Servers` upgrade path the in-memory Tools audit
                // may have been captured by an earlier attempt, so a legitimate
                // tool-catalog change is expected. Rewrite the Tools section
                // from this dispatch's current tool set instead of rejecting
                // it. Outside that path a mismatch is still a real conflict.
                if !upgrade_tools_to_current {
                    return Err(ProtocolErr::DurableCheckpointFailed(
                        "unpersisted prepared-context Tools section has different audit data"
                            .to_string(),
                    ));
                }
                if let TurnItem::InjectedContext(context) = &mut item
                    && let Some(section) = context
                        .sections
                        .iter_mut()
                        .find(|section| section.kind == "tools")
                {
                    section.text = tools_json.clone();
                    section.structured = Some(expected_structured);
                    // The durable `TurnContext` and the in-memory reference
                    // carry their own clone of this prepared display item. Keep
                    // them in lockstep with the rewritten `ItemCompleted`,
                    // otherwise the next turn's audit compares the stale Tools
                    // section and hard-fails.
                    if let Some(snapshot) = reference_context_item
                        .as_mut()
                        .and_then(|item| item.init_context_snapshot.as_mut())
                    {
                        snapshot.prepared_display_item = Some(context.clone());
                    }
                }
            }
        }
        let completed = EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: self.conversation_id,
            turn_id: preserved_display_turn_id.unwrap_or_else(|| turn_context.sub_id.clone()),
            item,
            completed_at_ms: now_unix_timestamp_ms(),
        });
        let rollout_item = RolloutItem::EventMsg(completed.clone());
        let Some(live_thread) = self.live_thread() else {
            return Err(ProtocolErr::DurableCheckpointFailed(
                "session has no persistence backend for prepared-context tool audit".to_string(),
            ));
        };
        let mut durable_items = Vec::with_capacity(2);
        if let Some(reference_context_item) = reference_context_item.clone() {
            durable_items.push(RolloutItem::TurnContext(reference_context_item));
        }
        durable_items.push(rollout_item.clone());
        live_thread
            .append_items(&durable_items)
            .await
            .map_err(|err| {
                ProtocolErr::DurableCheckpointFailed(format!(
                    "failed to append prepared-context tool audit before dispatch: {err}"
                ))
            })?;
        retry_dispatch_durability(cancellation_token, || live_thread.flush()).await?;
        self.install_canonical_prepared_display_fact(&item_id, &rollout_item, Some(&turn_context.sub_id))
            .await;
        if let Some(reference_context_item) = reference_context_item {
            let mut state = self.state.lock().await;
            state.set_reference_context_item(Some(reference_context_item));
        }
        self.deliver_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg: completed,
        })
        .await;
        if let Some(compaction_tools) = standalone_compaction_tools {
            self.persist_compaction_tools_for_boundary(
                turn_context,
                compaction_tools,
                cancellation_token,
            )
            .await?;
        }
        Ok(())
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the state lock is held across the display update so the thread name refresh is atomic")]
    async fn refresh_chat_thread_name_from_store(
        &self,
        live_thread: &dyn thread_store_api::LiveThreadHandle,
    ) {
        if self.display_presentation.lock().await.name.is_some() {
            return;
        }
        let is_chat = matches!(
            self.state
                .lock()
                .await
                .session_configuration
                .root_thread_mode,
            Some(protocol::protocol::RootThreadMode::Chat)
        );
        if !is_chat {
            return;
        }
        let stored_thread = match live_thread
            .read_thread(
                /*include_archived*/ false, /*include_history*/ false,
            )
            .await
        {
            Ok(stored_thread) => stored_thread,
            Err(err) => {
                warn!(
                    "failed to refresh live Chat presentation for {}: {err}",
                    self.conversation_id
                );
                return;
            }
        };
        let Some(name) = stored_thread.name else {
            return;
        };

        let mut state = self.state.lock().await;
        let mut presentation = self.display_presentation.lock().await;
        if presentation.name.is_none() {
            // `thread_name` is presentation-only and never reaches TurnContext,
            // so it deliberately does not advance the settings revisions: doing
            // so would make in-flight turn builds retry for no reason.
            state.session_configuration.thread_name = Some(name.clone());
            presentation.name = Some(name);
            presentation.updated_at = stored_thread.updated_at.timestamp();
        }
    }

    /// Persist the latest turn context snapshot for the first real user turn and for
    /// steady-state turns that emit model-visible context updates.
    ///
    /// This is the normal runtime path for ordinary turns. Missing in-memory
    /// reference state is recovered by constructing a current durable baseline
    /// and emitting only deterministic diff items; it is not authorization to
    /// reinject full initial context. True new-thread startup and compaction
    /// call explicit full-context paths.
    pub(crate) async fn record_context_updates_and_set_reference_context_item(
        &self,
        turn_context: &TurnContext,
    ) {
        // Read a *slim* clone of the previous reference: same identity fields
        // and the same developer/contextual sections, but without the multi-MB
        // `prepared_display_item.sections` / `assembly.sections` payload. The
        // settings-diff helpers only read narrow fields, so this keeps their
        // output byte-identical while avoiding a ~2.6ms deep copy every turn.
        let slim_reference = {
            let state = self.state.lock().await;
            state.reference_context_item_slim()
        };
        if slim_reference.is_none() {
            warn!(
                "ordinary context update missing reference context baseline; installing diagnostic baseline without full init context reinjection"
            );
        }
        let mut turn_context_item = self.reference_context_item_for_turn(turn_context).await;
        // Inherit the previous reference's prepared-display *identity* (and
        // envelope identity) into this turn's item. Only the identity travels
        // here; the multi-MB section payload is moved onto the in-memory
        // reference atomically at the end (see the preserving setter below), so
        // no turn ever deep-copies it. The settings-diff helpers never read the
        // prepared payload, so carrying identity only here changes no output.
        if let Some(slim) = slim_reference.as_ref()
            && let Some(slim_snapshot) = slim.init_context_snapshot.as_ref()
        {
            let prepared_identity = slim_snapshot.prepared_display_item.clone();
            let assembly_identity = slim_snapshot.assembly.clone();
            match turn_context_item.init_context_snapshot.as_mut() {
                Some(snapshot) => {
                    snapshot.prepared_display_item = prepared_identity;
                    snapshot.assembly = assembly_identity;
                }
                None => {
                    turn_context_item.init_context_snapshot = Some(InitContextSnapshot {
                        prepared_display_item: prepared_identity,
                        assembly: assembly_identity,
                        ..Default::default()
                    });
                }
            }
        }
        let context_items = self
            .build_settings_update_items(
                slim_reference.as_ref(),
                turn_context_item.init_context_snapshot.as_ref(),
                turn_context,
            )
            .await;
        if !context_items.is_empty() {
            self.record_conversation_items(turn_context, &context_items)
                .await;
        }
        // Persist one `TurnContextItem` per real user turn so resume/lazy replay can recover the
        // latest durable baseline even when this turn emitted no model-visible context diffs.
        //
        // The prepared display payload is inherited verbatim from the previous reference, so this
        // ordinary turn never changes it. When an earlier durable record for this id already owns
        // the full sections, persist the identity only and keep the full copy in memory; readers
        // resolve an identity-only record backwards to that earlier record.
        //
        // If no such record exists yet (for example a legacy snapshot whose display identity was
        // synthesized in memory on resume), this turn must bootstrap it by persisting the full
        // sections, otherwise a later resume reading only this segment would find no payload.
        let has_durable_full_record = self
            .has_durable_full_prepared_display(&turn_context_item)
            .await;
        let durable_item = if has_durable_full_record {
            durable_turn_context_item(&turn_context_item)
        } else {
            // Bootstrap: no earlier durable record owns the full sections yet,
            // so this turn must persist them. Pull the full prepared payload
            // from the still-intact live reference (rare first-turn-after-resume
            // path; the steady path above never reaches here).
            let mut full = turn_context_item.clone();
            let full_prepared = {
                let state = self.state.lock().await;
                state
                    .reference_context_item()
                    .and_then(|item| item.init_context_snapshot)
                    .and_then(|snapshot| snapshot.prepared_display_item)
            };
            match full.init_context_snapshot.as_mut() {
                Some(snapshot) => snapshot.prepared_display_item = full_prepared,
                None => {
                    if let Some(prepared) = full_prepared {
                        full.init_context_snapshot =
                            Some(InitContextSnapshot {
                                prepared_display_item: Some(prepared),
                                ..Default::default()
                            });
                    }
                }
            }
            full
        };
        self.persist_rollout_items(&[RolloutItem::TurnContext(durable_item)])
            .await;

        // Advance the in-memory diff baseline even when this turn emitted no model-visible
        // context items. This keeps later runtime diffing aligned with the current turn state.
        //
        // The full prepared payload is *moved* from the live reference into the
        // new item under this single lock, so the in-memory reference stays
        // complete (invariant) without any deep copy, and there is no window in
        // which the reference is observable as `None`.
        let mut state = self.state.lock().await;
        state.set_reference_context_item_preserving_prepared(turn_context_item);
    }

    pub(crate) async fn persist_rollout_items(&self, items: &[RolloutItem]) {
        if let Err(error) = self.persist_rollout_items_checked(items).await
            && self.live_thread().is_some()
        {
            error!("failed to record rollout items: {error}");
        }
    }

    pub(crate) async fn send_event(&self, turn_context: &TurnContext, msg: EventMsg) {
        let legacy_source = msg.clone();
        self.services
            .rollout_thread_trace
            .record_codex_turn_event(&turn_context.sub_id, &legacy_source);
        self.services
            .rollout_thread_trace
            .record_tool_call_event(turn_context.sub_id.clone(), &legacy_source);
        let event = Event {
            id: turn_context.sub_id.clone(),
            msg,
        };
        self.send_event_raw(event).await;

        let show_raw_agent_reasoning = self.show_raw_agent_reasoning();
        for legacy in legacy_source.as_legacy_events(show_raw_agent_reasoning) {
            let legacy_event = Event {
                id: turn_context.sub_id.clone(),
                msg: legacy,
            };
            if matches!(&legacy_event.msg, EventMsg::AgentMessage(_)) {
                // The typed AgentMessage completion owns durable and
                // live-display history. Its legacy alias is kept only as a
                // client compatibility notification.
                self.deliver_event_raw(legacy_event).await;
            } else {
                self.send_event_raw(legacy_event).await;
            }
        }
    }

    pub(crate) async fn record_rate_limits_info(&self, new_rate_limits: RateLimitSnapshot) {
        {
            let mut state = self.state.lock().await;
            state.set_rate_limits(new_rate_limits);
        }
    }

    pub(crate) async fn record_token_usage_info(
        &self,
        turn_context: &TurnContext,
        token_usage: Option<&TokenUsage>,
        reasoning_included: Option<bool>,
    ) {
        if let Some(token_usage) = token_usage {
            let token_info = {
                let mut state = self.state.lock().await;
                state
                    .update_token_info_from_usage(token_usage, turn_context.model_context_window());
                // Bind even unknown coverage to this successful usage; a failed
                // attempt or completion without usage must not replace it.
                state.set_server_reasoning_coverage(reasoning_included);
                state.token_info()
            };
            if let Some(token_info) = token_info.as_ref() {
                for contributor in self.services.extensions.token_usage_contributors() {
                    contributor.on_token_usage(
                        &self.services.session_extension_data,
                        &self.services.thread_extension_data,
                        turn_context.extension_data.as_ref(),
                        token_info,
                    );
                }
            }
        }
    }

    async fn persist_rollout_items_checked(&self, items: &[RolloutItem]) -> Result<(), String> {
        let mut result = Err("session has no persistence backend".to_string());
        if let Some(live_thread) = self.live_thread() {
            if let Err(e) = live_thread.append_items(items).await {
                result = Err(format!("{e:#}"));
            } else {
                self.refresh_chat_thread_name_from_store(live_thread).await;
                result = Ok(());
            }
        }
        // The display mirror intentionally advances even when the durable append
        // above failed: the writer buffers unwritten items and a later flush
        // converges disk. So "present in the mirror" never means "durable". Any
        // reader that needs durable proof must re-append and flush itself, as
        // `persist_initial_tools_before_dispatch` does.
        self.append_display_rollout_items(items).await;
        result
    }

    pub(crate) async fn deliver_event_raw(&self, event: Event) {
        self.update_last_system_error_from_event(&event.msg).await;
        // Record the last known agent status.
        if let Some(status) = agent_status_from_event(&event.msg) {
            self.agent_status.send_replace(status);
        }
        if let Err(e) = self.tx_event.send(event).await {
            debug!("dropping event because channel is closed: {e}");
        }
    }

    /// Adds an execpolicy amendment to both the in-memory and on-disk policies so future
    /// commands can use the newly approved prefix.
    pub(crate) async fn persist_execpolicy_amendment(
        &self,
        amendment: &ExecPolicyAmendment,
    ) -> Result<(), ExecPolicyUpdateError> {
        let codex_home = self
            .state
            .lock()
            .await
            .session_configuration
            .codex_home()
            .clone();

        self.services
            .exec_policy
            .append_amendment_and_update(&codex_home, amendment)
            .await?;

        Ok(())
    }

    /// Same as the untimed variant, but reports the init-context build and the
    /// surrounding call separately. `timings` is `None` on every ordinary path,
    /// so no clock is read there.
    pub(crate) async fn record_initial_context_and_set_reference_context_item_timed(
        &self,
        turn_context: &TurnContext,
        mut timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
    ) {
        let total_started = timings.as_ref().map(|_| std::time::Instant::now());
        let build_started = timings.as_ref().map(|_| std::time::Instant::now());
        let assembled = self
            .build_initial_context_with_overrides(turn_context, None, None)
            .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), build_started) {
            timings.initial_context_build = Some(started.elapsed());
        }
        // The six laps below are contiguous: each starts where the previous one
        // ended, and the last ends right before `initial_context` is recorded.
        // Together with `initial_context_build` they tile the whole call, so
        // their sum reconstructs `initial_context`. Every clock is read only
        // when the sink is present (tracing on).
        let display_clone_started = timings.as_ref().map(|_| std::time::Instant::now());
        let initialization_event = EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: self.conversation_id,
            turn_id: turn_context.sub_id.clone(),
            item: TurnItem::InjectedContext(assembled.display_item.clone()),
            completed_at_ms: now_unix_timestamp_ms(),
        });
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), display_clone_started) {
            timings.initial_context_display_clone = Some(started.elapsed());
        }
        let turn_item_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut turn_context_item = turn_context.to_turn_context_item();
        turn_context_item.user_instructions = assembled.user_instructions.combined();
        if let Some(role) = assembled.agent_role_instructions.as_ref()
            && !developer_instructions_contains_section(
                turn_context_item.developer_instructions.as_deref(),
                &role.instructions,
            )
        {
            append_developer_instructions_section(
                &mut turn_context_item.developer_instructions,
                role.instructions.clone(),
            );
        }
        turn_context_item.init_context_snapshot = Some(assembled.snapshot);
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), turn_item_started) {
            timings.initial_context_turn_item = Some(started.elapsed());
        }
        let context_items = assembled.response_items;
        let record_items_started = timings.as_ref().map(|_| std::time::Instant::now());
        if !context_items.is_empty() {
            self.record_conversation_items(turn_context, &context_items)
                .await;
        }
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), record_items_started) {
            timings.initial_context_record_items = Some(started.elapsed());
        }
        let persist_started = timings.as_ref().map(|_| std::time::Instant::now());
        self.persist_rollout_items(&[
            RolloutItem::TurnContext(turn_context_item.clone()),
            RolloutItem::EventMsg(initialization_event.clone()),
        ])
        .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), persist_started) {
            timings.initial_context_persist = Some(started.elapsed());
        }
        let deliver_started = timings.as_ref().map(|_| std::time::Instant::now());
        self.deliver_event_raw(Event {
            id: turn_context.sub_id.clone(),
            msg: initialization_event,
        })
        .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), deliver_started) {
            timings.initial_context_deliver = Some(started.elapsed());
        }

        let set_reference_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut state = self.state.lock().await;
        state.set_reference_context_item(Some(turn_context_item));
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), set_reference_started) {
            timings.initial_context_set_reference = Some(started.elapsed());
        }
        if let (Some(timings), Some(started)) = (timings, total_started) {
            timings.initial_context = Some(started.elapsed());
        }
    }

    #[cfg(test)]
    pub(crate) async fn emit_compaction_tools_if_missing(
        &self,
        turn_context: &TurnContext,
        tool_specs: &[tool_service_api::ToolSpec],
    ) {
        if self.canonical_tools_display_fact().await.is_some() {
            return;
        }
        match compaction_tools_display_item(tool_specs) {
            Ok(item) => self.emit_turn_item_completed(turn_context, item).await,
            Err(err) => warn!("failed to serialize Compact-time tool snapshot: {err}"),
        }
    }

    pub(crate) async fn record_mcp_dependency_prompted<I>(&self, names: I)
    where
        I: IntoIterator<Item = String>,
    {
        let mut state = self.state.lock().await;
        state.record_mcp_dependency_prompted(names);
    }

    pub(crate) async fn send_event_raw(&self, event: Event) {
        // Persist the event into rollout storage (the store filters as needed).
        let rollout_items = vec![RolloutItem::EventMsg(event.msg.clone())];
        self.persist_rollout_items(&rollout_items).await;
        tool_service_api::tool_display_observation::event_sent(
            self.conversation_id, &event.id, &event.msg,
        );
        self.services
            .rollout_thread_trace
            .record_protocol_event(&event.msg);
        self.deliver_event_raw(event).await;
    }

    pub(crate) async fn record_granted_request_permissions_for_turn(
        &self,
        response: &RequestPermissionsResponse,
        originating_turn_state: Option<&Arc<Mutex<crate::state::TurnState>>>,
    ) {
        if response.permissions.is_empty() {
            return;
        }
        match response.scope {
            PermissionGrantScope::Turn => {
                if let Some(turn_state) = originating_turn_state {
                    let mut ts = turn_state.lock().await;
                    let permissions: AdditionalPermissionProfile =
                        response.permissions.clone().into();
                    ts.record_granted_permissions(permissions);
                    if response.strict_auto_review {
                        ts.enable_strict_auto_review();
                    }
                }
            }
            PermissionGrantScope::Session => {
                let mut state = self.state.lock().await;
                state.record_granted_permissions(response.permissions.clone().into());
            }
        }
    }
}

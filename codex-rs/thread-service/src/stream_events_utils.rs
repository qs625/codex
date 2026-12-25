use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use extension_api::ExtensionData;
use turn_items::FinalizedTurnItemFacts;
use turn_items::completed_item_defers_mailbox_delivery_to_next_turn;
use turn_items::finalize_agent_message_content;
use turn_items::finalized_turn_item_facts;
use turn_items::raw_assistant_output_text_from_item;
use turn_items::response_item_may_include_external_context;
use utils_stream_parser::strip_citations;
use protocol::config_types::ModeKind;
use protocol::items::TurnItem;
use tokio_util::sync::CancellationToken;

use crate::SharedTurnDiffTracker;
use crate::parse_turn_item;
use crate::session::session::Session;
use crate::session::turn_context::TurnContext;
use crate::state_db_bridge as state_db;
use context_manager::ContextualUserFragment;
use context_manager::ImageGenerationInstructions;
use utils_absolute_path::AbsolutePathBuf;
use utils_image::decode_base64_image_bytes;
use futures::Future;
use memory_service_api::citations::parse_memory_citation;
use memory_service_api::citations::thread_ids_from_memory_citation;
use protocol::error::ProtocolErr;
use protocol::error::ModelContextQuarantineReference;
use protocol::error::ModelInputItemKind;
use protocol::error::ProtocolResult as Result;
use protocol::memory_citation::MemoryCitation;
use protocol::models::ResponseItem;
use protocol::models::model_context_item_fingerprint;
use protocol::protocol::EventMsg;
use protocol::protocol::WarningEvent;
use tokio_util::task::AbortOnDropHandle;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tracing::debug;
use tracing::instrument;
use tracing::warn;

const GENERATED_IMAGE_ARTIFACTS_DIR: &str = "generated_images";

pub(crate) fn image_generation_artifact_path(
    codex_home: &AbsolutePathBuf,
    session_id: &str,
    call_id: &str,
) -> AbsolutePathBuf {
    let sanitize = |value: &str| {
        let mut sanitized: String = value
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                    ch
                } else {
                    '_'
                }
            })
            .collect();
        if sanitized.is_empty() {
            sanitized = "generated_image".to_string();
        }
        sanitized
    };

    codex_home
        .join(GENERATED_IMAGE_ARTIFACTS_DIR)
        .join(sanitize(session_id))
        .join(format!("{}.png", sanitize(call_id)))
}

async fn save_image_generation_result(
    codex_home: &AbsolutePathBuf,
    session_id: &str,
    call_id: &str,
    result: &str,
) -> Result<AbsolutePathBuf> {
    let bytes = decode_base64_image_bytes(result.trim().as_bytes()).map_err(|err| {
        ProtocolErr::InvalidRequest(format!("invalid image generation payload: {err}"))
    })?;
    let path = image_generation_artifact_path(codex_home, session_id, call_id);
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&path, bytes).await?;
    Ok(path)
}

/// Persist a completed model response item and record any cited memory usage.
pub(crate) async fn record_completed_response_item(
    sess: &Session,
    turn_context: &TurnContext,
    item: &ResponseItem,
    require_persistence: bool,
) -> Result<()> {
    record_completed_response_item_with_finalized_facts(
        sess,
        turn_context,
        item,
        /*finalized_facts*/ None,
        require_persistence,
    )
    .await
}

pub(crate) async fn record_completed_response_item_with_finalized_facts(
    sess: &Session,
    turn_context: &TurnContext,
    item: &ResponseItem,
    finalized_facts: Option<&FinalizedTurnItemFacts>,
    require_persistence: bool,
) -> Result<()> {
    sess.record_conversation_items_durable(
        turn_context,
        std::slice::from_ref(item),
        require_persistence,
    )
    .await?;
    let defers_async_input = finalized_facts.map_or_else(
        || {
            completed_item_defers_mailbox_delivery_to_next_turn(
                item,
                turn_context.collaboration_mode.mode == ModeKind::Plan,
            )
        },
        |facts| facts.defers_mailbox_delivery_to_next_turn,
    );
    if defers_async_input {
        sess.defer_async_input_to_next_turn(&turn_context.sub_id)
            .await;
    }
    mark_thread_memory_mode_polluted_if_external_context(sess, turn_context, item).await;
    let has_memory_citation = if let Some(memory_citation) =
        finalized_facts.and_then(|facts| facts.memory_citation.as_ref())
    {
        record_stage1_output_usage_for_memory_citation(
            sess.services.state_db.as_ref(),
            memory_citation,
        )
        .await
    } else {
        record_stage1_output_usage_and_detect_memory_citation(sess.services.state_db.as_ref(), item)
            .await
    };
    if has_memory_citation {
        sess.record_memory_citation_for_turn(&turn_context.sub_id)
            .await;
    }
    Ok(())
}

pub(crate) async fn mark_thread_memory_mode_polluted_if_external_context(
    sess: &Session,
    turn_context: &TurnContext,
    item: &ResponseItem,
) {
    if !turn_context.config.memories.disable_on_external_context
        || !response_item_may_include_external_context(item)
    {
        return;
    }
    rollout::state_db::mark_thread_memory_mode_polluted(
        sess.services.state_db.as_deref(),
        sess.conversation_id,
        "record_completed_response_item",
    )
    .await;
}

async fn record_stage1_output_usage_and_detect_memory_citation(
    state_db_ctx: Option<&state_db::StateDbHandle>,
    item: &ResponseItem,
) -> bool {
    let Some(raw_text) = raw_assistant_output_text_from_item(item) else {
        return false;
    };

    let (_, citations) = strip_citations(&raw_text);
    let Some(memory_citation) = parse_memory_citation(citations) else {
        return false;
    };
    record_stage1_output_usage_for_memory_citation(state_db_ctx, &memory_citation).await
}

async fn record_stage1_output_usage_for_memory_citation(
    state_db_ctx: Option<&state_db::StateDbHandle>,
    memory_citation: &MemoryCitation,
) -> bool {
    let thread_ids = thread_ids_from_memory_citation(memory_citation);
    if thread_ids.is_empty() {
        return true;
    }

    state_db::record_stage1_output_usage(
        state_db_ctx.map(std::sync::Arc::as_ref),
        &thread_ids,
        "memory_citation",
    )
    .await;
    true
}

/// Handle a completed output item from the model stream, recording it and
/// queuing any tool execution futures. This records items immediately so
/// history and rollout stay in sync even if the turn is later cancelled.
pub(crate) enum InFlightToolResult {
    ExecInitialOutput(ResponseItem),
    ReturnToModel(ResponseItem),
}

pub(crate) type InFlightFuture<'f> =
    Pin<Box<dyn Future<Output = Result<InFlightToolResult>> + Send + 'f>>;

#[derive(Default)]
pub(crate) struct OutputItemResult {
    pub last_agent_message: Option<String>,
    pub needs_follow_up: bool,
    pub model_context_rewritten: bool,
    pub tool_future: Option<InFlightFuture<'static>>,
}

pub(crate) struct HandleOutputCtx {
    pub sess: Arc<Session>,
    pub turn_context: Arc<TurnContext>,
    pub turn_store: Arc<ExtensionData>,
    pub tool_inputs: Arc<crate::session::turn::TurnToolInputs>,
    pub turn_diff_tracker: SharedTurnDiffTracker,
    pub cancellation_token: CancellationToken,
    pub sampling_attempt_id: String,
    pub assistant_message_display_id: Option<String>,
    pub suppress_assistant_message_display: bool,
    pub compact_summary_display_usable: bool,
    pub attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    pub tool_parallel_gate: Arc<crate::tool_parallel::ToolParallelGate>,
}

pub(crate) fn project_assistant_message_display_id(
    turn_item: &mut TurnItem,
    display_id: Option<&str>,
) {
    if let (TurnItem::AgentMessage(message), Some(display_id)) = (turn_item, display_id) {
        message.id = display_id.to_string();
    }
}

pub(crate) fn project_model_stream_item_display_id(
    turn_item: &mut TurnItem,
    sampling_attempt_id: &str,
) {
    let display_id = scoped_model_stream_item_id(sampling_attempt_id, &turn_item.id());
    match turn_item {
        TurnItem::UserMessage(item) => item.id = display_id,
        TurnItem::HookPrompt(item) => item.id = display_id,
        TurnItem::InjectedContext(item) => item.id = display_id,
        TurnItem::AgentMessage(item) => item.id = display_id,
        TurnItem::EventDrivenTool(item) => item.id = display_id,
        TurnItem::EventCommandEvent(item) => item.id = display_id,
        TurnItem::CollabAgentMessage(item) => item.id = display_id,
        TurnItem::Plan(item) => item.id = display_id,
        TurnItem::Reasoning(item) => item.id = display_id,
        TurnItem::WebSearch(item) => item.id = display_id,
        TurnItem::ImageView(item) => item.id = display_id,
        TurnItem::ImageGeneration(item) => item.id = display_id,
        TurnItem::FileChange(item) => item.id = display_id,
        TurnItem::McpToolCall(item) => item.id = display_id,
        TurnItem::McpInput(item) => item.id = display_id,
        TurnItem::ContextCompaction(item) => item.id = display_id,
        // Retired/unmodeled items have no id to rewrite.
        TurnItem::Skipped => {}
    }
}

/// Gives UI/history projections an attempt-local identity without changing the provider-owned
/// `ResponseItem` ID used for durable model context. This prevents a later retry that reuses a
/// provider item/call ID from retracting or replacing an earlier attempt's committed projection.
pub(crate) fn scoped_model_stream_item_id(
    sampling_attempt_id: &str,
    provider_item_id: &str,
) -> String {
    format!("{provider_item_id}-attempt-{sampling_attempt_id}")
}

async fn apply_turn_item_contributors(
    sess: &Session,
    turn_store: &ExtensionData,
    item: &mut TurnItem,
) {
    let contributors = sess.services.extensions.turn_item_contributors().to_vec();
    for contributor in contributors {
        if let Err(err) = contributor
            .contribute(&sess.services.thread_extension_data, turn_store, item)
            .await
        {
            warn!("turn item contributor failed: {err}");
        }
    }
}

pub(crate) enum TurnItemContributorPolicy<'a> {
    Skip,
    Run(&'a ExtensionData),
}

#[cfg(test)]
pub(crate) struct FinalizedTurnItem {
    pub(crate) turn_item: TurnItem,
    pub(crate) facts: FinalizedTurnItemFacts,
}

pub(crate) struct FinalizedTurnItems {
    pub(crate) turn_items: Vec<TurnItem>,
    pub(crate) facts: FinalizedTurnItemFacts,
}

#[cfg(test)]
pub(crate) async fn finalize_non_tool_response_item(
    sess: &Session,
    turn_context: &TurnContext,
    contributor_policy: TurnItemContributorPolicy<'_>,
    item: &ResponseItem,
    plan_mode: bool,
) -> Option<FinalizedTurnItem> {
    let turn_item =
        handle_non_tool_response_item(sess, turn_context, contributor_policy, item)
            .await?;
    let mut turn_item = turn_item;
    if let TurnItem::AgentMessage(agent_message) = &mut turn_item {
        finalize_agent_message_content(agent_message, plan_mode);
    }
    let facts = finalized_turn_item_facts(&turn_item);
    Some(FinalizedTurnItem { turn_item, facts })
}

pub(crate) async fn finalize_non_tool_response_items(
    sess: &Session,
    turn_context: &TurnContext,
    contributor_policy: TurnItemContributorPolicy<'_>,
    item: &ResponseItem,
    plan_mode: bool,
) -> Option<FinalizedTurnItems> {
    let turn_item =
        handle_non_tool_response_item(sess, turn_context, contributor_policy, item)
            .await?;
    let mut turn_items = vec![turn_item];
    let mut facts = FinalizedTurnItemFacts::default();
    for turn_item in &mut turn_items {
        if let TurnItem::AgentMessage(agent_message) = turn_item {
            finalize_agent_message_content(agent_message, plan_mode);
        }
        facts.merge(finalized_turn_item_facts(turn_item));
    }
    Some(FinalizedTurnItems { turn_items, facts })
}

#[instrument(level = "trace", skip_all)]
#[cfg(test)]
pub(crate) async fn handle_output_item_done(
    ctx: &mut HandleOutputCtx,
    item: ResponseItem,
    previously_active_item: Option<TurnItem>,
) -> Result<OutputItemResult> {
    handle_output_item_done_observed(ctx, item, previously_active_item, &mut true).await
}

#[instrument(level = "trace", skip_all)]
pub(crate) async fn handle_output_item_done_observed(
    ctx: &mut HandleOutputCtx,
    item: ResponseItem,
    previously_active_item: Option<TurnItem>,
    first_visible_text: &mut bool,
) -> Result<OutputItemResult> {
    let mut output = OutputItemResult::default();
    let plan_mode = ctx.turn_context.collaboration_mode.mode == ModeKind::Plan;

    match ToolCall::from_response_item(&item) {
        // The model emitted a tool call; log it, persist the item immediately, and queue the tool execution.
        Ok(Some(call)) => {
            ctx.sess
                .accept_async_input_for_current_turn(&ctx.turn_context.sub_id)
                .await;

            let payload_preview = call.payload.log_payload();
            tracing::info!(
                thread_id = %ctx.sess.conversation_id,
                "ToolCall: {} {}",
                call.tool_name,
                payload_preview
            );

            record_completed_response_item(
                ctx.sess.as_ref(),
                ctx.turn_context.as_ref(),
                &item,
                /*require_persistence*/ true,
            )
            .await?;

            let cancellation_token = ctx.cancellation_token.child_token();
            let ambiguous_call_id = call.call_id.clone();
            let display_item_id =
                scoped_model_stream_item_id(&ctx.sampling_attempt_id, &call.call_id);
            let tool_service = Arc::clone(&ctx.sess.services.tool_service);
            let sess = Arc::clone(&ctx.sess);
            let turn_context = Arc::clone(&ctx.turn_context);
            let tool_inputs = Arc::clone(&ctx.tool_inputs);
            let turn_diff_tracker = Arc::clone(&ctx.turn_diff_tracker);
            let attempt_context = Arc::clone(&ctx.attempt_context);
            let supports_parallel = {
                let tool_request = crate::session::turn::tool_service_request(
                    &sess,
                    &turn_context,
                    &tool_inputs,
                );
                tool_service.tool_supports_parallel(tool_service_api::ToolParallelRequest {
                    tool: tool_request,
                    call: &call,
                })
            };
            let gate = Arc::clone(&ctx.tool_parallel_gate);
            let tool_cancellation = cancellation_token.clone();
            let dispatch_call = call.clone();
            let abort_call = call;
            let task = tokio::spawn(async move {
                let _guard = gate.acquire(supports_parallel).await;
                crate::session::turn::handle_tool_call(
                    tool_service,
                    sess,
                    turn_context,
                    tool_inputs,
                    turn_diff_tracker,
                    dispatch_call,
                    display_item_id,
                    attempt_context,
                    tool_cancellation,
                )
                .await
            });
            let handle = AbortOnDropHandle::new(task);
            let started = Instant::now();
            let tool_future: InFlightFuture<'static> = Box::pin(async move {
                let mut handle = handle;
                let completed = tokio::select! {
                    result = &mut handle => Some(result),
                    _ = cancellation_token.cancelled() => None,
                };
                let result = match completed {
                    Some(result) => result,
                    None if handle.is_finished() => handle.await,
                    None => {
                        handle.abort();
                        return Ok(crate::stream_events_utils::InFlightToolResult::ReturnToModel(
                            crate::tool_parallel::aborted_response_item(
                                &abort_call,
                                started.elapsed().as_secs_f32().max(0.1),
                            ),
                        ));
                    }
                };
                match result {
                    Ok(result) => result.map_err(|err| ProtocolErr::AmbiguousToolExecution {
                        call_id: ambiguous_call_id,
                        reason: err.to_string(),
                    }),
                    Err(err) => Err(ProtocolErr::AmbiguousToolExecution {
                        call_id: ambiguous_call_id,
                        reason: format!("tool task failed to receive: {err:?}"),
                    }),
                }
            });

            output.needs_follow_up = true;
            output.tool_future = Some(tool_future);
        }
        // No tool call: convert messages/reasoning into turn items and mark them as complete.
        Ok(None) => {
            let finalized_turn_items = finalize_non_tool_response_items(
                ctx.sess.as_ref(),
                ctx.turn_context.as_ref(),
                TurnItemContributorPolicy::Run(ctx.turn_store.as_ref()),
                &item,
                plan_mode,
            )
            .await;
            let finalized_facts = finalized_turn_items
                .as_ref()
                .map(|finalized| finalized.facts.clone());
            record_completed_response_item_with_finalized_facts(
                ctx.sess.as_ref(),
                ctx.turn_context.as_ref(),
                &item,
                finalized_facts.as_ref(),
                /*require_persistence*/ false,
            )
            .await?;
            if let Some(finalized_turn_items) = finalized_turn_items {
                for (index, mut turn_item) in
                    finalized_turn_items.turn_items.into_iter().enumerate()
                {
                    if ctx.suppress_assistant_message_display
                        && matches!(turn_item, TurnItem::AgentMessage(_))
                    {
                        continue;
                    }
                    if !ctx.compact_summary_display_usable
                        && matches!(turn_item, TurnItem::AgentMessage(_))
                    {
                        replace_compact_summary_display_text(&mut turn_item);
                    }
                    project_model_stream_item_display_id(&mut turn_item, &ctx.sampling_attempt_id);
                    project_assistant_message_display_id(
                        &mut turn_item,
                        ctx.assistant_message_display_id.as_deref(),
                    );
                    let should_emit_started = if index > 0 {
                        true
                    } else {
                        match previously_active_item.as_ref() {
                            Some(active) => !same_turn_item_display_slot(active, &turn_item),
                            None => true,
                        }
                    };
                    if should_emit_started {
                        let mut started_item = turn_item.clone();
                        if !ctx.compact_summary_display_usable
                            && let TurnItem::AgentMessage(message) = &mut started_item
                        {
                            message.content.clear();
                        }
                        if let TurnItem::ImageGeneration(item) = &mut started_item {
                            item.status = "in_progress".to_string();
                            item.revised_prompt = None;
                            item.result.clear();
                            item.saved_path = None;
                        }
                        model_service::trace_first_visible_item(
                            &ctx.sess.conversation_id, &ctx.turn_context.sub_id,
                            &started_item, first_visible_text,
                        );
                        ctx.sess
                            .emit_turn_item_started(&ctx.turn_context, &started_item)
                            .await;
                    }

                    model_service::trace_first_visible_item(
                        &ctx.sess.conversation_id, &ctx.turn_context.sub_id,
                        &turn_item, first_visible_text,
                    );
                    ctx.sess
                        .emit_turn_item_completed(&ctx.turn_context, turn_item)
                        .await;
                }
            }
            output.last_agent_message = finalized_facts.and_then(|facts| facts.last_agent_message);
        }
        // The tool request should be answered directly (or was denied); push that response into the transcript.
        Err(FunctionCallError::RespondToModel(_message)) => {
            record_completed_response_item(
                ctx.sess.as_ref(),
                ctx.turn_context.as_ref(),
                &item,
                /*require_persistence*/ false,
            )
            .await?;
            let Some(target) =
                local_model_context_quarantine_reference(ctx.sess.as_ref(), &item).await
            else {
                return Err(ProtocolErr::InvalidRequest(
                    "Morpheus could not uniquely isolate a malformed structured tool call"
                        .to_string(),
                ));
            };
            let quarantine = ResponseItem::ModelContextQuarantine {
                target,
                reason: "model-emitted structured tool call could not be parsed locally"
                    .to_string(),
                error_code: Some("local_tool_call_parse_failed".to_string()),
                error_param: None,
            };
            ctx.sess
                .record_conversation_items(&ctx.turn_context, std::slice::from_ref(&quarantine))
                .await;
            ctx.sess.recompute_token_usage(&ctx.turn_context).await;
            output.model_context_rewritten = true;
            ctx.sess
                .send_event(
                    &ctx.turn_context,
                    EventMsg::Warning(WarningEvent {
                        message: "A structured tool call was not executed because its arguments were invalid."
                            .to_string(),
                    }),
                )
                .await;

            output.needs_follow_up = true;
        }
        // A fatal error occurred; surface it back into history.
        Err(FunctionCallError::Fatal(message)) => {
            return Err(ProtocolErr::Fatal(message));
        }
        Err(FunctionCallError::AmbiguousToolExecution(reason)) => {
            let call_id = match &item {
                ResponseItem::FunctionCall { call_id, .. }
                | ResponseItem::CustomToolCall { call_id, .. } => call_id.clone(),
                _ => {
                    return Err(ProtocolErr::Fatal(format!(
                        "ambiguous tool execution without tool call identity: {reason}"
                    )));
                }
            };
            return Err(ProtocolErr::AmbiguousToolExecution { call_id, reason });
        }
    }

    Ok(output)
}

async fn local_model_context_quarantine_reference(
    sess: &Session,
    item: &ResponseItem,
) -> Option<ModelContextQuarantineReference> {
    let (kind, call_id) = match item {
        ResponseItem::FunctionCall { call_id, .. } => {
            (ModelInputItemKind::FunctionCall, Some(call_id.as_str()))
        }
        ResponseItem::ToolSearchCall { call_id, .. } => {
            (ModelInputItemKind::ToolSearchCall, call_id.as_deref())
        }
        ResponseItem::CustomToolCall { call_id, .. } => {
            (ModelInputItemKind::CustomToolCall, Some(call_id.as_str()))
        }
        ResponseItem::LocalShellCall {
            call_id: Some(call_id),
            ..
        } => (ModelInputItemKind::LocalShellCall, Some(call_id.as_str())),
        _ => return None,
    };
    let fingerprint = model_context_item_fingerprint(item)?;
    let history = sess.clone_history().await;
    let matching_fingerprints = history
        .raw_items()
        .iter()
        .filter(|candidate| {
            model_context_item_fingerprint(candidate).as_deref() == Some(fingerprint.as_str())
        })
        .count();
    if matching_fingerprints != 1 {
        return None;
    }
    let item_id = match item {
        ResponseItem::ToolSearchCall { id, .. } => id
            .as_deref()
            .filter(|id| !id.is_empty())
            .filter(|item_id| {
                history
                    .raw_items()
                    .iter()
                    .filter(|candidate| {
                        matches!(
                            candidate,
                            ResponseItem::ToolSearchCall {
                                id: Some(candidate_id),
                                ..
                            } if candidate_id.as_str() == *item_id
                        )
                    })
                    .count()
                    == 1
            })
            .map(str::to_string),
        _ => None,
    };
    Some(ModelContextQuarantineReference::ModelItem {
        kind,
        call_id: call_id
            .filter(|call_id| !call_id.is_empty())
            .map(str::to_string),
        item_id,
        fingerprint,
    })
}

fn same_turn_item_display_slot(active: &TurnItem, completed: &TurnItem) -> bool {
    active.id() == completed.id()
        && std::mem::discriminant(active) == std::mem::discriminant(completed)
}

pub(crate) fn replace_compact_summary_display_text(turn_item: &mut TurnItem) {
    if let TurnItem::AgentMessage(message) = turn_item {
        message.content = vec![protocol::items::AgentMessageContent::Text {
            text: crate::compact::DEFAULT_COMPACTED_MESSAGE.to_string(),
        }];
    }
}

pub(crate) fn response_item_is_projectable_assistant_message(item: &ResponseItem) -> bool {
    matches!(
        item,
        ResponseItem::Message { role, phase, .. }
            if role == "assistant" && !matches!(phase, Some(protocol::models::MessagePhase::Commentary))
    )
}

pub(crate) async fn handle_non_tool_response_item(
    sess: &Session,
    turn_context: &TurnContext,
    contributor_policy: TurnItemContributorPolicy<'_>,
    item: &ResponseItem,
) -> Option<TurnItem> {
    debug!(?item, "Output item");

    match item {
        ResponseItem::Message { .. }
        | ResponseItem::Reasoning { .. }
        | ResponseItem::WebSearchCall { .. }
        | ResponseItem::ImageGenerationCall { .. } => {
            let mut turn_item = parse_turn_item(item)?;
            if let TurnItemContributorPolicy::Run(turn_store) = contributor_policy {
                apply_turn_item_contributors(sess, turn_store, &mut turn_item).await;
            }
            if let TurnItem::ImageGeneration(image_item) = &mut turn_item {
                let session_id = sess.conversation_id.to_string();
                match save_image_generation_result(
                    &turn_context.config.codex_home,
                    &session_id,
                    &image_item.id,
                    &image_item.result,
                )
                .await
                {
                    Ok(path) => {
                        image_item.saved_path = Some(path);
                        let image_output_path = image_generation_artifact_path(
                            &turn_context.config.codex_home,
                            &session_id,
                            "<image_id>",
                        );
                        let image_output_dir = image_output_path
                            .parent()
                            .unwrap_or_else(|| turn_context.config.codex_home.clone());
                        let message: ResponseItem =
                            ContextualUserFragment::into(ImageGenerationInstructions::new(
                                image_output_dir.display(),
                                image_output_path.display(),
                            ));
                        sess.record_conversation_items(turn_context, &[message])
                            .await;
                    }
                    Err(err) => {
                        let output_path = image_generation_artifact_path(
                            &turn_context.config.codex_home,
                            &session_id,
                            &image_item.id,
                        );
                        let output_dir = output_path
                            .parent()
                            .unwrap_or_else(|| turn_context.config.codex_home.clone());
                        tracing::warn!(
                            call_id = %image_item.id,
                            output_dir = %output_dir.display(),
                            "failed to save generated image: {err}"
                        );
                    }
                }
            }
            Some(turn_item)
        }
        ResponseItem::FunctionCallOutput { .. }
        | ResponseItem::CustomToolCallOutput { .. }
        | ResponseItem::ToolSearchOutput { .. } => {
            debug!("unexpected tool output from stream");
            None
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "stream_events_utils_tests.rs"]
mod tests;

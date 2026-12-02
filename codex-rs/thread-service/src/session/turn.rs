use std::borrow::Cow;
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
#[cfg(test)]
use std::sync::LazyLock;
use std::sync::atomic::Ordering;

use approval_service_api::is_guardian_reviewer_source;
use features::Feature;
use skill_service_api::SkillLoadOutcome;
use skill_service_api::collect_env_var_dependencies;
use skill_service_api::collect_explicit_app_ids_from_messages;
use skill_service_api::collect_explicit_app_ids_from_skill_items;
use skill_service_api::filter_connectors_for_user_messages;
use skill_service_api::injection::SkillInjections;
use skill_service_api::injection::SkillInvocationType;
use skill_service_api::injection::build_skill_injections;
use skill_service_api::injection::collect_explicit_skill_mentions;

use crate::SharedTurnDiffTracker;
use crate::PendingInputItem;
use crate::TurnResolvedConfigFactInput;
use crate::build_turn_resolved_config_fact;
use crate::client_common::Prompt;
use crate::client_common::PromptBuildParams;
use crate::client_common::ResponseEvent;
use crate::client_common::build_prompt;
use crate::compact::InitialContextInjection;
use crate::compact::collect_user_messages;
use crate::compact::run_inline_auto_compact_task;
use crate::compact::run_inline_auto_compact_task_with_retained_suffix;
use crate::compact::run_inline_auto_compact_task_without_context_window_error_event;
use crate::emit_thread_skills_update;
use crate::feedback_tags;
use crate::mentions::build_connector_slug_counts;
use crate::mentions::build_skill_name_counts;
use crate::mentions::collect_explicit_plugin_mentions;
use crate::parse_turn_item;
use crate::resolve_skill_dependencies_for_turn;
use crate::session::PreviousTurnSettings;
use crate::session::session::Session;
use crate::session::turn_context::TurnContext;
use crate::state::InMemoryHistorySnapshot;
use crate::stream_events_utils::HandleOutputCtx;
use crate::stream_events_utils::InFlightFuture;
use crate::stream_events_utils::TurnItemContributorPolicy;
use crate::stream_events_utils::finalize_non_tool_response_items;
use crate::stream_events_utils::handle_non_tool_response_item;
use crate::stream_events_utils::handle_output_item_done_observed;
use crate::stream_events_utils::mark_thread_memory_mode_polluted_if_external_context;
use crate::stream_events_utils::project_assistant_message_display_id;
use crate::stream_events_utils::project_model_stream_item_display_id;
use crate::stream_events_utils::record_completed_response_item_with_finalized_facts;
use crate::stream_events_utils::scoped_model_stream_item_id;
use crate::turn_plugin_injection::build_plugin_injections;
use crate::turn_timing::record_turn_ttft_metric;
use crate::util::error_or_panic;
use analytics_api::AppInvocation;
use analytics_api::CompactionPhase;
use analytics_api::CompactionReason;
use analytics_api::InvocationType;
use analytics_api::SkillInvocation;
use analytics_api::build_track_events_context;
use async_utils::OrCancelExt;
use context_manager::ContextualUserFragment;
use context_manager::SkillInstructions;
use git_info::get_git_repo_root;
use turn_items::AssistantMessageStreamParsers;
use turn_items::ParsedAssistantTextDelta;
use turn_items::PlanModeStreamAction;
use turn_items::PlanModeStreamState;
use turn_items::raw_assistant_output_text_from_item;
use utils_output_truncation::approx_token_count;
use compact_service_api::AutoCompactPolicy;
use compact_service_api::AutoCompactTrigger;
use futures::prelude::*;
use futures::stream::FuturesOrdered;
use hooks::PendingInputHookDisposition;
use hooks::PendingInputRecord;
use hooks::emit_hook_completed_events;
use hooks::inspect_pending_input;
use hooks::record_additional_contexts;
use hooks::record_pending_input;
use hooks::run_pending_session_start_hooks;
use hooks::run_user_prompt_submit_hooks;
use hooks_api::HookEvent;
use hooks_api::HookEventAfterAgent;
use hooks_api::HookPayload;
use hooks_api::HookResult;
use model_service_api::CreateModelClientRequest;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelSelectionPolicy;
use model_service_api::OwnedModelTurnClientApi;
use model_service_api::SharedModelClientApi;
use model_service_api::TurnModelRequest;
use plugin_service_api::PluginCapabilitySummary;
use protocol::config_types::ModeKind;
use protocol::error::ProtocolErr;
use protocol::error::InvalidModelInputError;
use protocol::error::ModelInputItemReference;
use protocol::error::ProtocolResult;
use protocol::items::TurnItem;
use protocol::items::UserMessageItem;
use protocol::items::build_hook_prompt_message;
use protocol::models::MessagePhase;
use protocol::models::BaseInstructions;
use protocol::models::ResponseInputItem;
use protocol::models::ResponseItem;
use protocol::protocol::AgentMessageContentDeltaEvent;
use protocol::protocol::AgentReasoningSectionBreakEvent;
use protocol::protocol::AskForApproval;
use protocol::protocol::ErrorInfo;
use protocol::protocol::ErrorEvent;
use protocol::protocol::EventMsg;
use protocol::protocol::ModelStreamRecoveryEvent;
use protocol::protocol::ModelStreamRecoveryReason;
use protocol::protocol::PlanDeltaEvent;
use protocol::protocol::RetryAttemptEvent;
use protocol::protocol::RetryAttemptSource;
use protocol::protocol::ReasoningContentDeltaEvent;
use protocol::protocol::ReasoningRawContentDeltaEvent;
use protocol::protocol::TurnDiffEvent;
use protocol::protocol::WarningEvent;
use protocol::user_input::UserInput;
use session_telemetry_api::ResponseEvent as SessionTelemetryResponseEvent;
use thread_service_api::TurnDiffTracker;
use tokio_util::sync::CancellationToken;
use tool_service_api::ExtensionToolBuildParams;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolName;
use tool_service_api::ToolServiceParams;
use tracing::Instrument;
use tracing::error;
use tracing::field;
use tracing::info;
use tracing::instrument;
use tracing::trace;
use tracing::trace_span;
use tracing::warn;

pub(crate) const CURRENT_INPUT_CONTEXT_WINDOW_ERROR_MESSAGE: &str = "The current input is too large for this model's context window. Shorten the latest message or attach less content, then try again.";
pub(crate) const AUTO_COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE: &str = "The thread is still too large for this model's context window after automatic compaction. Reduce recent tool output or switch to a model with a larger context window, then try again.";
const MAX_SUFFIX_STAGED_COMPACT_ATTEMPTS: usize = 64;
/// Hard ceiling on context-window compact recoveries per turn.
///
/// The old value (`MAX_SUFFIX_STAGED_COMPACT_ATTEMPTS + 1`, i.e. 65) existed
/// only because trimming the suffix never shrank the request, so every attempt
/// looked identical and the loop had to exhaust the suffix budget before it
/// gave up. With `prefix_start` advancing on each attempt, the sent history
/// strictly decreases, so a handful of attempts is enough to either fit or
/// prove the payload cannot be reduced further. Eight keeps a real chance of
/// converging while capping worst-case recovery at a small fraction of the old
/// 65 x 20-30MB (~2GB) write amplification.
const MAX_CONTEXT_WINDOW_COMPACT_RECOVERIES: usize = 8;
const MAX_MODEL_CONTEXT_QUARANTINES_PER_TURN: usize = 2;
pub(crate) type ModelContextQuarantineState =
    Arc<tokio::sync::Mutex<HashSet<ModelInputItemReference>>>;

pub(super) fn can_reuse_initial_user_input_projection(input: &[UserInput]) -> bool {
    !input.is_empty()
        && input.iter().all(|item| match item {
            UserInput::Text { .. }
            | UserInput::Image { .. }
            | UserInput::Skill { .. }
            | UserInput::Mention { .. }
            | UserInput::ConversationAnnotation { .. } => true,
            UserInput::LocalImage { .. } => false,
            _ => false,
        })
}

pub(super) fn reusable_initial_user_input_projection(
    input: &[UserInput],
    model_context_window: Option<i64>,
) -> Option<(ResponseItem, protocol::items::ModelInputProvenance)> {
    model_context_window
        .filter(|context_window| *context_window > 0)
        .filter(|_| can_reuse_initial_user_input_projection(input))
        .map(|_| {
            let projected = model_input::project_user_input(input.to_vec());
            (
                ResponseItem::from(projected.response_input_item),
                projected.model_input_provenance,
            )
        })
}

pub(super) fn select_user_input_response_item<F>(
    input: &[UserInput],
    initial_projection: Option<(ResponseItem, protocol::items::ModelInputProvenance)>,
    reproject: F,
) -> (ResponseItem, protocol::items::ModelInputProvenance)
where
    F: FnOnce(Vec<UserInput>) -> (ResponseItem, protocol::items::ModelInputProvenance),
{
    if can_reuse_initial_user_input_projection(input) {
        initial_projection.expect("reusable nonempty user input must have an initial projection")
    } else {
        reproject(input.to_vec())
    }
}

#[cfg(test)]
type AutoCompactTestHook = Arc<
    dyn Fn(&Session, &TurnContext, CompactionReason, CompactionPhase) -> Option<ProtocolResult<bool>>
        + Send
        + Sync
        + 'static,
>;

#[cfg(test)]
static AUTO_COMPACT_TEST_HOOK: LazyLock<std::sync::Mutex<Option<AutoCompactTestHook>>> =
    LazyLock::new(|| std::sync::Mutex::new(None));

#[cfg(test)]
pub(crate) struct AutoCompactTestHookGuard;

#[cfg(test)]
impl Drop for AutoCompactTestHookGuard {
    fn drop(&mut self) {
        *AUTO_COMPACT_TEST_HOOK
            .lock()
            .expect("auto compact test hook mutex poisoned") = None;
    }
}

#[cfg(test)]
pub(crate) fn set_auto_compact_test_hook(hook: AutoCompactTestHook) -> AutoCompactTestHookGuard {
    *AUTO_COMPACT_TEST_HOOK
        .lock()
        .expect("auto compact test hook mutex poisoned") = Some(hook);
    AutoCompactTestHookGuard
}

/// Takes a user message as input and runs a loop where, at each sampling request, the model
/// replies with either:
///
/// - requested function calls
/// - an assistant message
///
/// While it is possible for the model to return multiple of these items in a
/// single sampling request, in practice, we generally one item per sampling request:
///
/// - If the model requests a function call, we execute it and send the output
///   back to the model in the next sampling request.
/// - If the model sends only an assistant message, we record it in the
///   conversation history and consider the turn complete.
///
pub(crate) async fn run_turn(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    turn_extension_data: Arc<extension_api::ExtensionData>,
    input: Vec<UserInput>,
    allow_empty_input_without_pending: bool,
    prewarmed_client_session: Option<OwnedModelTurnClientApi>,
    cancellation_token: CancellationToken,
) -> Option<String> {
    Box::pin(run_turn_with_model_context_quarantine_state(
        sess,
        turn_context,
        turn_extension_data,
        input,
        allow_empty_input_without_pending,
        prewarmed_client_session,
        cancellation_token,
        Arc::new(tokio::sync::Mutex::new(HashSet::new())),
    ))
    .await
}

#[expect(clippy::await_holding_invalid_type, reason = "the mcp connection-manager read guard is held while resolving turn tools so the catalog cannot change mid-resolution")]
pub(crate) async fn run_turn_with_model_context_quarantine_state(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    turn_extension_data: Arc<extension_api::ExtensionData>,
    mut input: Vec<UserInput>,
    allow_empty_input_without_pending: bool,
    prewarmed_client_session: Option<OwnedModelTurnClientApi>,
    cancellation_token: CancellationToken,
    model_context_quarantines: ModelContextQuarantineState,
) -> Option<String> {
    model_input::ensure_image_attachment_ids(&mut input);
    if input.is_empty() && !allow_empty_input_without_pending && !sess.has_pending_input().await {
        return None;
    }
    if let Some(err) = unsupported_hosted_web_search_error(turn_context.as_ref()) {
        sess.send_event(&turn_context, EventMsg::Error(err.to_error_event(None)))
            .await;
        return None;
    }

    let model_info = turn_context.model_info.clone();
    let auto_compact_trigger =
        AutoCompactPolicy::resolve(Some(turn_context.config.model_auto_compact_ratio))
            .expect("auto compact ratio is validated during config load")
            .trigger(
                model_info.auto_compact_token_limit(),
                model_info.resolved_context_window(),
            );
    let model_context_window = turn_context.model_context_window();
    let mut reusable_initial_user_input_projection =
        reusable_initial_user_input_projection(&input, model_context_window);
    let mut current_turn_input_exceeds_context_window =
        model_context_window.is_some_and(|context_window| {
            reusable_initial_user_input_projection
                .as_ref()
                .map_or_else(
                    || estimate_user_input_tokens(&input),
                    |(item, _)| estimate_response_item_tokens(item),
                )
                .is_some_and(|tokens| tokens > context_window)
        });
    let turn_provider_id = Some(turn_context.config.model_provider_id.as_str());
    let prewarmed_client_session = prewarmed_client_session.and_then(|mut client| {
        if client.provider() != turn_provider_id {
            return None;
        }
        client
            .replace_prepared_request(turn_context.prepared_model_provider_request.clone())
            .then_some(client)
    });
    let model_client_api = match model_client_api_for_turn(&sess, &turn_context).await {
        Ok(client) => client,
        Err(err) => {
            error!("failed to resolve turn model client api: {err}");
            return None;
        }
    };
    let mut client_session = match prewarmed_client_session {
        Some(client) => client,
        None => match model_client_api
            .create_turn_client_with_prepared_request(
                turn_context.prepared_model_provider_request.clone(),
            )
            .await
        {
            Ok(client) => client,
            Err(err) => {
                error!("failed to create turn model client: {err}");
                return None;
            }
        },
    };
    let skills_outcome = Some(turn_context.turn_skills.outcome.as_ref());

    let plugin_capability_summaries = sess
        .services
        .plugins_manager
        .capability_summaries_for_config(&turn_context.config.plugins_config_input())
        .await;
    // Structured plugin:// mentions are resolved from the current session's
    // enabled plugins, then converted into turn-scoped guidance below.
    let mentioned_plugins = collect_explicit_plugin_mentions(&input, &plugin_capability_summaries);
    let mcp_tools = if turn_context.apps_enabled() || !mentioned_plugins.is_empty() {
        // Plugin mentions need raw MCP/app inventory even when app tools
        // are normally hidden so we can describe the plugin's currently
        // usable capabilities for this turn.
        match sess
            .services
            .mcp_connection_manager
            .read()
            .await
            .list_all_tools()
            .or_cancel(&cancellation_token)
            .await
        {
            Ok(mcp_tools) => mcp_tools,
            Err(_) if turn_context.apps_enabled() => return None,
            Err(_) => Vec::new(),
        }
    } else {
        Vec::new()
    };
    let available_connectors = if turn_context.apps_enabled() {
        sess.services
            .mcp_service
            .list_available_connectors(
                sess.services.plugins_manager.as_ref(),
                &mcp_tools,
                &turn_context.config,
            )
            .await
    } else {
        Vec::new()
    };
    let connector_slug_counts = build_connector_slug_counts(&available_connectors);
    let skill_name_counts_lower = skills_outcome
        .as_ref()
        .map_or_else(HashMap::new, |outcome| {
            build_skill_name_counts(&outcome.skills, &outcome.disabled_paths).1
        });
    let mentioned_skills = skills_outcome.as_ref().map_or_else(Vec::new, |outcome| {
        collect_explicit_skill_mentions(
            &input,
            &outcome.skills,
            &outcome.disabled_paths,
            &connector_slug_counts,
        )
    });
    let config = turn_context.config.clone();
    if config
        .features
        .enabled(Feature::SkillEnvVarDependencyPrompt)
    {
        let env_var_dependencies = collect_env_var_dependencies(&mentioned_skills);
        resolve_skill_dependencies_for_turn(&sess, &turn_context, &env_var_dependencies).await;
    }

    sess.services
        .mcp_service
        .maybe_prompt_and_install_mcp_dependencies(
            sess.as_ref(),
            turn_context.as_ref(),
            &turn_context.config,
            &cancellation_token,
            &mentioned_skills,
            Some(sess.mcp_elicitation_reviewer()),
        )
        .await;

    let session_telemetry = turn_context.session_telemetry.clone();
    let thread_id = sess.conversation_id.to_string();
    let tracking = build_track_events_context(
        turn_context.model_info.slug.clone(),
        thread_id,
        turn_context.sub_id.clone(),
    );
    let SkillInjections {
        items: skill_injections,
        warnings: skill_warnings,
        invocations: skill_invocations,
    } = build_skill_injections(
        &mentioned_skills,
        skills_outcome,
        Some(session_telemetry.as_ref()),
    )
    .await;
    let analytics_skill_invocations = skill_invocations
        .iter()
        .map(|invocation| SkillInvocation {
            skill_name: invocation.skill_name.clone(),
            skill_scope: invocation.skill_scope,
            skill_path: invocation.skill_path.clone(),
            plugin_id: invocation.plugin_id.clone(),
            invocation_type: match invocation.invocation_type {
                SkillInvocationType::Explicit => InvocationType::Explicit,
                SkillInvocationType::Implicit => InvocationType::Implicit,
            },
        })
        .collect::<Vec<_>>();
    sess.services
        .analytics_events_client
        .track_skill_invocations(tracking.clone(), analytics_skill_invocations.clone());
    emit_thread_skills_update(
        sess.as_ref(),
        turn_context.as_ref(),
        &analytics_skill_invocations,
    )
    .await;

    for message in skill_warnings {
        sess.send_event(&turn_context, EventMsg::Warning(WarningEvent { message }))
            .await;
    }

    let skill_items: Vec<ResponseItem> = skill_injections
        .iter()
        .map(|skill| ContextualUserFragment::into(SkillInstructions::from(skill)))
        .collect();

    let plugin_items =
        build_plugin_injections(&mentioned_plugins, &mcp_tools, &available_connectors);
    let mentioned_plugin_metadata = mentioned_plugins
        .iter()
        .filter_map(PluginCapabilitySummary::telemetry_metadata)
        .collect::<Vec<_>>();

    let user_messages = input
        .iter()
        .filter_map(|item| match item {
            UserInput::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<&str>>();
    let mut explicitly_enabled_connectors = collect_explicit_app_ids_from_messages(
        &user_messages,
        &available_connectors,
        &skill_name_counts_lower,
    );
    explicitly_enabled_connectors.extend(collect_explicit_app_ids_from_skill_items(
        &skill_items,
        &available_connectors,
        &skill_name_counts_lower,
    ));
    let connector_names_by_id = available_connectors
        .iter()
        .map(|connector| (connector.id.as_str(), connector.name.as_str()))
        .collect::<HashMap<&str, &str>>();
    let mentioned_app_invocations = explicitly_enabled_connectors
        .iter()
        .map(|connector_id| AppInvocation {
            connector_id: Some(connector_id.clone()),
            app_name: connector_names_by_id
                .get(connector_id.as_str())
                .map(|name| (*name).to_string()),
            invocation_type: Some(InvocationType::Explicit),
        })
        .collect::<Vec<_>>();

    let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
        Arc::clone(&sess) as Arc<dyn thread_service_api::ThreadContextCapability>;
    let initial_tool_input = (!input.is_empty())
        .then(|| {
            reusable_initial_user_input_projection
                .as_ref()
                .map(|(item, _)| item.clone())
                .unwrap_or_else(|| {
                    let projected = model_input::project_user_input(input.clone());
                    ResponseItem::from(projected.response_input_item)
                })
        })
        .into_iter()
        .collect::<Vec<_>>();
    let initial_tool_inputs = match built_tools(
        Arc::clone(&sess),
        Arc::clone(&turn_context),
        Arc::downgrade(&session_capability),
        &initial_tool_input,
        &explicitly_enabled_connectors,
        skills_outcome,
        Some(&skill_name_counts_lower),
        &cancellation_token,
    )
    .await
    {
        Ok(tool_inputs) => Arc::new(tool_inputs),
        Err(err) => {
            error!("failed to build ordinary-turn tools: {err:#}");
            return None;
        }
    };
    let mut effective_tool_specs =
        model_visible_tool_specs(&sess, &turn_context, initial_tool_inputs.as_ref());

    // Pre-turn compaction captures the authoritative tool projection available before
    // the compact boundary. Ordinary sampling rebuilds after later extensibility hooks.
    if !current_turn_input_exceeds_context_window {
        loop {
            match run_pre_sampling_compact(
                &sess,
                &turn_context,
                &mut *client_session,
                auto_compact_trigger,
                Some(&effective_tool_specs),
                &cancellation_token,
                &model_context_quarantines,
            )
            .await
            {
                Ok(()) => break,
                Err(ProtocolErr::InvalidModelInput(error)) => {
                    if quarantine_recoverable_model_context(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        &error,
                        &model_context_quarantines,
                    )
                    .await
                    {
                        continue;
                    }
                    let error = ProtocolErr::InvalidModelInput(error);
                    info!("Pre-sampling compact error: {error:#}");
                    sess.send_event(&turn_context, EventMsg::Error(error.to_error_event(None)))
                        .await;
                    return None;
                }
                Err(ProtocolErr::RequestBodyTooLarge { bytes, limit }) => {
                    error!(
                        "Failed to run pre-sampling compact: request body is {bytes} bytes over \
                         the {limit} byte limit"
                    );
                    send_request_body_too_large_error(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        bytes,
                        limit,
                    )
                    .await;
                    return None;
                }
                Err(err) => {
                    error!("Failed to run pre-sampling compact: {err:#}");
                    return None;
                }
            }
        }
    }

    sess.record_context_updates_and_set_reference_context_item(turn_context.as_ref())
        .await;

    // Permanently drop orphan tool outputs from the source history before any
    // history-index bookkeeping below. `for_prompt` only normalizes a clone, so
    // without this an orphan would be re-reported on every turn's projection.
    let _ = sess.prune_orphan_outputs().await;

    if run_pending_session_start_hooks(sess.as_ref(), turn_context.as_ref()).await {
        return None;
    }
    let mut current_input_history_start = None;
    let mut current_input_history_range = None;
    let additional_contexts = if input.is_empty() {
        Vec::new()
    } else {
        let (response_item, model_input_provenance) = select_user_input_response_item(
            &input,
            reusable_initial_user_input_projection.take(),
            |input| {
                let projected = model_input::project_user_input(input);
                (
                    ResponseItem::from(projected.response_input_item),
                    projected.model_input_provenance,
                )
            },
        );
        let user_prompt_submit_outcome = run_user_prompt_submit_hooks(
            sess.as_ref(),
            turn_context.as_ref(),
            UserMessageItem::new(&input).message(),
        )
        .await;
        if user_prompt_submit_outcome.should_stop {
            record_additional_contexts(
                sess.as_ref(),
                turn_context.as_ref(),
                user_prompt_submit_outcome.additional_contexts,
            )
            .await;
            return None;
        }
        let current_input_start = sess.history_len().await;
        sess.record_user_prompt_and_emit_turn_item(
            turn_context.as_ref(),
            &input,
            response_item,
            model_input_provenance,
        )
        .await;
        current_input_history_start = Some(current_input_start);
        user_prompt_submit_outcome.additional_contexts
    };
    sess.services
        .analytics_events_client
        .track_app_mentioned(tracking.clone(), mentioned_app_invocations);
    for plugin in mentioned_plugin_metadata {
        sess.services
            .analytics_events_client
            .track_plugin_used(tracking.clone(), plugin);
    }
    sess.merge_connector_selection(explicitly_enabled_connectors.clone())
        .await;
    record_additional_contexts(sess.as_ref(), turn_context.as_ref(), additional_contexts).await;
    if let Some(current_input_start) = current_input_history_start {
        let current_input_end = sess.history_len().await;
        current_input_history_range = Some((current_input_start, current_input_end));
    }
    if !input.is_empty() {
        // Track the previous-turn baseline from the regular user-turn path only so
        // standalone tasks (compact/shell/review) cannot suppress future
        // model/realtime injections.
        sess.set_previous_turn_settings(Some(PreviousTurnSettings {
            model: turn_context.model_info.slug.clone(),
            realtime_active: Some(turn_context.realtime_active),
        }))
        .await;
    }
    if !skill_items.is_empty() {
        sess.record_conversation_items(&turn_context, &skill_items)
            .await;
    }
    if !plugin_items.is_empty() {
        sess.record_conversation_items(&turn_context, &plugin_items)
            .await;
    }
    let turn_scoped_injections = skill_items
        .iter()
        .chain(plugin_items.iter())
        .cloned()
        .collect::<Vec<_>>();

    track_turn_resolved_config_analytics(&sess, &turn_context, &input).await;

    let skills_outcome = Some(turn_context.turn_skills.outcome.as_ref());
    let mut last_agent_message: Option<String> = None;
    let mut stop_hook_active = false;
    let mut context_window_compact_recovery_attempts = 0;
    let mut context_window_recovery_history = None;
    let mut context_window_recovery_protected_range = current_input_history_range;
    // Although from the perspective of codex.rs, TurnDiffTracker has the lifecycle of a Task which contains
    // many turns, from the perspective of the user, it is a single turn.
    #[allow(deprecated)]
    let display_root = get_git_repo_root(turn_context.cwd.as_path())
        .unwrap_or_else(|| turn_context.cwd.clone().into_path_buf());
    let turn_diff_tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::with_display_root(
        display_root,
    )));

    // `ModelClientSession` is turn-scoped and caches WebSocket + sticky routing state, so we reuse
    // one instance across retries within this turn.
    // Pending input is drained into history before building the next model request.
    // However, we defer that drain until after sampling in two cases:
    // 1. At the start of a turn, so the fresh user prompt in `input` gets sampled first.
    // 2. After auto-compact, when model/tool continuation needs to resume before any steer.
    let mut can_drain_pending_input = input.is_empty();
    // The pre-turn tool assembly is capture-only. Rebuild at the ordinary sampling
    // boundary so context contributors, SessionStart hooks, and connector selection
    // retain their pre-existing influence on the first request.
    let mut next_tool_inputs = None;

    loop {
        if run_pending_session_start_hooks(sess.as_ref(), turn_context.as_ref()).await {
            break;
        }

        // Note that pending_input would be something like a message the user
        // submitted through the UI while the model was running. Though the UI
        // may support this, the model might not.
        let pending_input = if can_drain_pending_input {
            sess.get_pending_input().await
        } else {
            Vec::new()
        };

        let mut blocked_pending_input = false;
        let mut blocked_pending_input_contexts = Vec::new();
        let mut requeued_pending_input = false;
        let mut accepted_pending_input = Vec::new();
        let mut recorded_accepted_pending_input = false;
        let mut accepted_pending_input_start = None;
        if !pending_input.is_empty() {
            let mut pending_input_iter = pending_input.into_iter();
            while let Some(pending_input_item) = pending_input_iter.next() {
                let pending_input_item = match pending_input_item {
                    PendingInputItem::CodeModeNotification(notification) => {
                        if accepted_pending_input_start.is_none() {
                            accepted_pending_input_start = Some(sess.history_len().await);
                        }
                        for accepted in accepted_pending_input.drain(..) {
                            if pending_input_exceeds_context_window(&accepted, turn_context.as_ref()) {
                                current_turn_input_exceeds_context_window = true;
                            }
                            record_pending_input(sess.as_ref(), turn_context.as_ref(), accepted).await;
                        }
                        if let Err(error) = sess.commit_code_mode_notification(notification).await {
                            let remaining = pending_input_iter.collect::<Vec<_>>();
                            if !remaining.is_empty() {
                                sess.requeue_code_mode_uninspected_input(remaining).await;
                            }
                            sess.send_event(
                                &turn_context,
                                EventMsg::Error(error.to_error_event(None)),
                            ).await;
                            return None;
                        }
                        next_tool_inputs = None;
                        recorded_accepted_pending_input = true;
                        continue;
                    }
                    item => item,
                };
                match inspect_pending_input(
                    sess.as_ref(),
                    turn_context.as_ref(),
                    pending_input_item,
                )
                .await
                {
                    PendingInputHookDisposition::Accepted(pending_input) => {
                        accepted_pending_input.push(*pending_input);
                    }
                    PendingInputHookDisposition::Blocked {
                        additional_contexts,
                    } => {
                        let remaining_pending_input = pending_input_iter.collect::<Vec<_>>();
                        if !remaining_pending_input.is_empty() {
                            let _ = sess.prepend_pending_input(remaining_pending_input).await;
                            requeued_pending_input = true;
                        }
                        blocked_pending_input_contexts = additional_contexts;
                        blocked_pending_input = true;
                        break;
                    }
                }
            }
        }

        let has_accepted_pending_input = recorded_accepted_pending_input || !accepted_pending_input.is_empty();
        if has_accepted_pending_input {
            // The pending messages can explicitly enable connector tools, so a tool surface
            // assembled before they entered history is no longer authoritative.
            next_tool_inputs = None;
        }
        if has_accepted_pending_input && accepted_pending_input_start.is_none() {
            accepted_pending_input_start = Some(sess.history_len().await);
        }
        for pending_input in accepted_pending_input {
            if pending_input_exceeds_context_window(&pending_input, turn_context.as_ref()) {
                current_turn_input_exceeds_context_window = true;
            }
            record_pending_input(sess.as_ref(), turn_context.as_ref(), pending_input).await;
        }
        record_additional_contexts(
            sess.as_ref(),
            turn_context.as_ref(),
            blocked_pending_input_contexts,
        )
        .await;
        if let Some(accepted_pending_input_start) = accepted_pending_input_start {
            let accepted_pending_input_end = sess.history_len().await;
            context_window_recovery_protected_range =
                Some((accepted_pending_input_start, accepted_pending_input_end));
            context_window_recovery_history = None;
            context_window_compact_recovery_attempts = 0;
        }

        if blocked_pending_input && !has_accepted_pending_input {
            if requeued_pending_input {
                continue;
            }
            break;
        }

        if current_turn_input_exceeds_context_window {
            send_controlled_context_window_error(
                sess.as_ref(),
                turn_context.as_ref(),
                CURRENT_INPUT_CONTEXT_WINDOW_ERROR_MESSAGE,
            )
            .await;
            break;
        }

        // Construct the input that we will send to the model.
        let sampling_request_input: Vec<ResponseItem> = {
            context_manager::ContextManager::project_prompt_items(
                sess.clone_prompt_history_items().await,
                &turn_context.model_info.input_modalities,
            )
        };

        let sampling_request_input_messages = sampling_request_input
            .iter()
            .filter_map(|item| match parse_turn_item(item) {
                Some(TurnItem::UserMessage(user_message)) => Some(user_message),
                _ => None,
            })
            .map(|user_message| user_message.message())
            .collect::<Vec<String>>();
        let turn_tool_inputs = match next_tool_inputs.take() {
            Some(tool_inputs) => tool_inputs,
            None => match built_tools(
                Arc::clone(&sess),
                Arc::clone(&turn_context),
                Arc::downgrade(&session_capability),
                &sampling_request_input,
                &explicitly_enabled_connectors,
                skills_outcome,
                Some(&skill_name_counts_lower),
                &cancellation_token,
            )
            .await
            {
                Ok(tool_inputs) => Arc::new(tool_inputs),
                Err(err) => {
                    error!("failed to rebuild ordinary-turn tools: {err:#}");
                    return None;
                }
            },
        };
        effective_tool_specs =
            model_visible_tool_specs(&sess, &turn_context, turn_tool_inputs.as_ref());
        let turn_metadata_header = turn_context.turn_metadata_state.current_header_value();
        match run_sampling_request(SamplingRequest {
            tool_inputs_override: Some(Arc::clone(&turn_tool_inputs)),
            sess: Arc::clone(&sess),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_extension_data),
            turn_diff_tracker: Arc::clone(&turn_diff_tracker),
            client_session: &mut *client_session,
            turn_metadata_header: turn_metadata_header.as_deref(),
            input: sampling_request_input,
            explicitly_enabled_connectors: &explicitly_enabled_connectors,
            skills_outcome,
            cancellation_token: cancellation_token.child_token(),
            assistant_message_display_id: None,
        })
        .await
        {
            Ok(sampling_request_output) => {
                let SamplingRequestResult {
                    needs_follow_up: model_needs_follow_up,
                    last_agent_message: sampling_request_last_agent_message,
                    finish_turn,
                    canonical_assistant_message: _,
                } = sampling_request_output;
                if finish_turn {
                    sess.mark_current_turn_terminal_handoff().await;
                    last_agent_message = sampling_request_last_agent_message;
                    break;
                }
                can_drain_pending_input = true;
                let has_pending_input = sess.has_pending_input().await;
                let needs_follow_up = model_needs_follow_up || has_pending_input;
                let compact_usage = sess.compact_token_usage_estimate(&turn_context).await;
                let total_usage_tokens = compact_usage.total_tokens;
                let auto_compact_trigger_reached = auto_compact_trigger
                    .is_some_and(|trigger| trigger.is_reached_by(total_usage_tokens));
                // A token budget does not bound the request bytes: the
                // bytes-per-token ratio varies with content, so an endpoint
                // enforcing a byte limit can reject a body that is still far
                // below the token threshold. When a byte limit is configured,
                // treat it as a compaction trigger on the same path.
                let byte_limit = turn_context.model_info.auto_compact_byte_limit();
                let auto_compact_byte_limit_reached = byte_limit
                    .is_some_and(|limit| limit > 0 && compact_usage.wire_bytes >= limit);
                let compact_trigger_reached =
                    auto_compact_trigger_reached || auto_compact_byte_limit_reached;

                let estimated_token_count =
                    estimated_token_count_for_diagnostics(sess.as_ref(), turn_context.as_ref())
                        .await;

                trace!(
                    turn_id = %turn_context.sub_id,
                    total_usage_tokens,
                    estimated_token_count = ?estimated_token_count,
                    auto_compact_trigger = auto_compact_trigger.map(AutoCompactTrigger::token_count),
                    auto_compact_trigger_reached,
                    auto_compact_byte_limit = ?byte_limit,
                    auto_compact_byte_limit_reached,
                    model_visible_bytes = compact_usage.total_bytes,
                    model_needs_follow_up,
                    has_pending_input,
                    needs_follow_up,
                    "post sampling token usage"
                );

                // as long as compaction works well in getting us way below the token limit, we shouldn't worry about being in an infinite loop.
                if compact_trigger_reached && needs_follow_up {
                    trace_auto_compact_trigger(
                        &sess, &turn_context, CompactTriggerBoundary::PostSampling,
                        &compact_usage, auto_compact_trigger,
                        Some((model_needs_follow_up, has_pending_input)), None, None,
                    );
                    loop {
                        match run_auto_compact(
                            &sess,
                            &turn_context,
                            &mut *client_session,
                            InitialContextInjection::BeforeLastUserMessage,
                            CompactionReason::ContextLimit,
                            CompactionPhase::MidTurn,
                            Some(&effective_tool_specs),
                            &cancellation_token,
                            &model_context_quarantines,
                        )
                        .await
                        {
                            Ok(_) => break,
                            Err(ProtocolErr::InvalidModelInput(error)) => {
                                if quarantine_recoverable_model_context(
                                    sess.as_ref(),
                                    turn_context.as_ref(),
                                    &error,
                                    &model_context_quarantines,
                                )
                                .await
                                {
                                    continue;
                                }
                                let error = ProtocolErr::InvalidModelInput(error);
                                info!("Mid-turn compact error: {error:#}");
                                sess.send_event(
                                    &turn_context,
                                    EventMsg::Error(error.to_error_event(None)),
                                )
                                .await;
                                return None;
                            }
                            Err(ProtocolErr::RequestBodyTooLarge { bytes, limit }) => {
                                error!(
                                    "Mid-turn compact error: request body is {bytes} bytes over \
                                     the {limit} byte limit"
                                );
                                send_request_body_too_large_error(
                                    sess.as_ref(),
                                    turn_context.as_ref(),
                                    bytes,
                                    limit,
                                )
                                .await;
                                return None;
                            }
                            Err(_) => return None,
                        }
                    }
                    replay_turn_scoped_injections_after_auto_compact(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        &turn_scoped_injections,
                    )
                    .await;
                    can_drain_pending_input = !model_needs_follow_up;
                    continue;
                }

                if !needs_follow_up {
                    last_agent_message = sampling_request_last_agent_message;
                    let stop_hook_permission_mode = match turn_context.approval_policy.value() {
                        AskForApproval::Never => "bypassPermissions",
                        AskForApproval::UnlessTrusted
                        | AskForApproval::OnFailure
                        | AskForApproval::OnRequest
                        | AskForApproval::Granular(_) => "default",
                    }
                    .to_string();
                    let stop_request = hooks_api::StopRequest {
                        session_id: sess.session_id().into(),
                        turn_id: turn_context.sub_id.clone(),
                        #[allow(deprecated)]
                        cwd: turn_context.cwd.clone(),
                        transcript_path: sess.hook_transcript_path().await,
                        model: turn_context.model_info.slug.clone(),
                        permission_mode: stop_hook_permission_mode,
                        stop_hook_active,
                        last_assistant_message: last_agent_message.clone(),
                    };
                    let hooks = sess.hooks();
                    for run in hooks.preview_stop(&stop_request) {
                        sess.send_event(
                            &turn_context,
                            EventMsg::HookStarted(protocol::protocol::HookStartedEvent {
                                turn_id: Some(turn_context.sub_id.clone()),
                                run,
                            }),
                        )
                        .await;
                    }
                    let stop_outcome = hooks.run_stop(stop_request).await;
                    emit_hook_completed_events(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        stop_outcome.hook_events,
                    )
                    .await;
                    if stop_outcome.should_block {
                        if let Some(hook_prompt_message) =
                            build_hook_prompt_message(&stop_outcome.continuation_fragments)
                        {
                            sess.record_response_item_and_emit_turn_item(
                                &turn_context,
                                hook_prompt_message,
                            )
                            .await;
                            stop_hook_active = true;
                            continue;
                        } else {
                            sess.send_event(
                                &turn_context,
                                EventMsg::Warning(WarningEvent {
                                    message: "Stop hook requested continuation without a prompt; ignoring the block.".to_string(),
                                }),
                            )
                            .await;
                        }
                    }
                    if stop_outcome.should_stop {
                        break;
                    }
                    let hook_outcomes = sess
                        .hooks()
                        .dispatch(HookPayload {
                            session_id: sess.session_id().into(),
                            #[allow(deprecated)]
                            cwd: turn_context.cwd.clone(),
                            client: turn_context.app_server_client_name.clone(),
                            triggered_at: chrono::Utc::now(),
                            hook_event: HookEvent::AfterAgent {
                                event: HookEventAfterAgent {
                                    thread_id: sess.conversation_id,
                                    turn_id: turn_context.sub_id.clone(),
                                    input_messages: sampling_request_input_messages,
                                    last_assistant_message: last_agent_message.clone(),
                                },
                            },
                        })
                        .await;

                    let mut abort_message = None;
                    for hook_outcome in hook_outcomes {
                        let hook_name = hook_outcome.hook_name;
                        match hook_outcome.result {
                            HookResult::Success => {}
                            HookResult::FailedContinue(error) => {
                                warn!(
                                    turn_id = %turn_context.sub_id,
                                    hook_name = %hook_name,
                                    error = %error,
                                    "after_agent hook failed; continuing"
                                );
                            }
                            HookResult::FailedAbort(error) => {
                                let message = format!(
                                    "after_agent hook '{hook_name}' failed and aborted turn completion: {error}"
                                );
                                warn!(
                                    turn_id = %turn_context.sub_id,
                                    hook_name = %hook_name,
                                    error = %error,
                                    "after_agent hook failed; aborting operation"
                                );
                                if abort_message.is_none() {
                                    abort_message = Some(message);
                                }
                            }
                        }
                    }
                    if let Some(message) = abort_message {
                        sess.send_event(
                            &turn_context,
                            EventMsg::Error(ErrorEvent {
                                message,
                                codex_error_info: None,
                            }),
                        )
                        .await;
                        return None;
                    }
                    break;
                }
                continue;
            }
            Err(ProtocolErr::TurnAborted) => {
                // Aborted turn is reported via a different event.
                break;
            }
            Err(ProtocolErr::InvalidModelInput(error)) => {
                if quarantine_recoverable_model_context(
                    sess.as_ref(),
                    turn_context.as_ref(),
                    &error,
                    &model_context_quarantines,
                )
                .await
                {
                    client_session.reset_websocket_session();
                    can_drain_pending_input = false;
                    continue;
                }
                let error = ProtocolErr::InvalidModelInput(error);
                info!("Turn error: {error:#}");
                sess.send_event(&turn_context, EventMsg::Error(error.to_error_event(None)))
                    .await;
                break;
            }
            Err(ProtocolErr::ContextWindowExceeded | ProtocolErr::RequestBodyTooLarge { .. })
                if context_window_compact_recovery_attempts
                    < MAX_CONTEXT_WINDOW_COMPACT_RECOVERIES =>
            {
                if context_window_recovery_history.is_none() {
                    context_window_recovery_history =
                        Some(sess.clone_in_memory_history_snapshot().await);
                }

                let mut recovery_result = Err(ProtocolErr::ContextWindowExceeded);
                // Monotonic floor for the suffix trim, advanced past the plan
                // actually used so a retry against an unchanged snapshot cannot
                // repeat it. Tracked separately from the attempt cap so a large
                // byte-driven trim does not consume several retries.
                let mut recovery_trim_floor = context_window_compact_recovery_attempts;
                while context_window_compact_recovery_attempts
                    < MAX_CONTEXT_WINDOW_COMPACT_RECOVERIES
                {
                    let recovery_history = context_window_recovery_history
                        .as_ref()
                        .expect("recovery history is initialized");
                    let trim_suffix_items = recovery_trim_for_byte_budget(
                        recovery_history,
                        context_window_recovery_protected_range,
                        recovery_trim_floor,
                        turn_context.model_info.auto_compact_byte_limit(),
                    );
                    recovery_trim_floor = trim_suffix_items.saturating_add(1);
                    context_window_compact_recovery_attempts =
                        context_window_compact_recovery_attempts.saturating_add(1);
                    loop {
                        #[cfg(all(test, target_os = "macos"))]
                        recovery_snapshot_tests::observe_original(
                            context_window_recovery_history.as_ref().unwrap(),
                        );
                        let recovery_history = context_window_recovery_history
                            .as_ref()
                            .expect("recovery history is initialized");
                        match run_suffix_trimmed_context_limit_compact(
                            &sess,
                            &turn_context,
                            &mut *client_session,
                            recovery_history,
                            context_window_recovery_protected_range,
                            trim_suffix_items,
                            Some(&effective_tool_specs),
                            &cancellation_token,
                            &model_context_quarantines,
                        )
                        .await
                        {
                            Err(ProtocolErr::InvalidModelInput(error)) => {
                                if quarantine_recoverable_model_context(
                                    sess.as_ref(),
                                    turn_context.as_ref(),
                                    &error,
                                    &model_context_quarantines,
                                )
                                .await
                                {
                                    context_window_recovery_history =
                                        Some(sess.clone_in_memory_history_snapshot().await);
                                    continue;
                                }
                                recovery_result = Err(ProtocolErr::InvalidModelInput(error));
                                break;
                            }
                            result => {
                                recovery_result = result;
                                break;
                            }
                        }
                    }
                    if !matches!(recovery_result, Err(ProtocolErr::ContextWindowExceeded)) {
                        break;
                    }
                }
                match recovery_result {
                    Ok(_) => {}
                    Err(ProtocolErr::TurnAborted) => return None,
                    Err(err) => {
                        info!("Turn error after context-window compact retry failed: {err:#}");
                        if matches!(err, ProtocolErr::ContextWindowExceeded) {
                            send_controlled_context_window_error(
                                sess.as_ref(),
                                turn_context.as_ref(),
                                AUTO_COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE,
                            )
                            .await;
                        } else if let ProtocolErr::RequestBodyTooLarge { bytes, limit } = err {
                            send_request_body_too_large_error(
                                sess.as_ref(),
                                turn_context.as_ref(),
                                bytes,
                                limit,
                            )
                            .await;
                        } else {
                            let event = EventMsg::Error(err.to_error_event(None));
                            sess.send_event(&turn_context, event).await;
                        }
                        break;
                    }
                }
                replay_turn_scoped_injections_after_auto_compact(
                    sess.as_ref(),
                    turn_context.as_ref(),
                    &turn_scoped_injections,
                )
                .await;
                can_drain_pending_input = false;
                continue;
            }
            Err(ProtocolErr::ContextWindowExceeded) => {
                send_controlled_context_window_error(
                    sess.as_ref(),
                    turn_context.as_ref(),
                    if current_turn_input_exceeds_context_window {
                        CURRENT_INPUT_CONTEXT_WINDOW_ERROR_MESSAGE
                    } else {
                        AUTO_COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE
                    },
                )
                .await;
                break;
            }
            Err(ProtocolErr::RequestBodyTooLarge { bytes, limit }) => {
                send_request_body_too_large_error(sess.as_ref(), turn_context.as_ref(), bytes, limit)
                    .await;
                break;
            }
            Err(ProtocolErr::InvalidImageRequest()) => {
                {
                    let mut state = sess.state.lock().await;
                    error_or_panic(
                        "Invalid image detected; sanitizing tool output to prevent poisoning",
                    );
                    if state.history.replace_last_turn_images("Invalid image") {
                        continue;
                    }
                }

                let event = EventMsg::Error(ErrorEvent {
                    message: "Invalid image in your last message. Please remove it and try again."
                        .to_string(),
                    codex_error_info: Some(ErrorInfo::BadRequest),
                });
                sess.send_event(&turn_context, event).await;
                break;
            }
            Err(e) => {
                info!("Turn error: {e:#}");
                let event = EventMsg::Error(e.to_error_event(/*message_prefix*/ None));
                sess.send_event(&turn_context, event).await;
                // let the user continue the conversation
                break;
            }
        }
    }

    last_agent_message
}

fn recoverable_model_context_target(
    error: &InvalidModelInputError,
    history: &context_manager::ContextManager,
    quarantined_this_turn: &HashSet<ModelInputItemReference>,
) -> Option<ModelInputItemReference> {
    if error.error_type.as_deref() != Some("invalid_request_error")
        || !is_recoverable_invalid_model_input_code(error.code.as_deref())
    {
        return None;
    }
    let index = error.input_index?;
    let param = error.param.as_deref()?;
    let expected_prefix = format!("input[{index}].");
    let field = param.strip_prefix(&expected_prefix)?;
    if !matches!(
        field.split(['.', '[']).next(),
        Some("arguments" | "input" | "action" | "output" | "tools")
    ) {
        return None;
    }
    let target = error.source.clone()?;
    if quarantined_this_turn.contains(&target)
        || !history.has_complete_unique_model_input_transaction(&target)
    {
        return None;
    }
    Some(target)
}

pub(crate) async fn quarantine_recoverable_model_context(
    sess: &Session,
    turn_context: &TurnContext,
    error: &InvalidModelInputError,
    quarantined_this_turn: &ModelContextQuarantineState,
) -> bool {
    let history = sess.clone_history().await;
    let target = {
        let quarantined = quarantined_this_turn.lock().await;
        if quarantined.len() >= MAX_MODEL_CONTEXT_QUARANTINES_PER_TURN {
            return false;
        }
        let Some(target) = recoverable_model_context_target(error, &history, &quarantined) else {
            return false;
        };
        target
    };
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: target.clone().into(),
        reason: "historical structured tool transaction rejected by model input validation"
            .to_string(),
        error_code: error.code.as_deref().map(bounded_quarantine_field),
        error_param: error.param.as_deref().map(bounded_quarantine_field),
    };
    sess.record_conversation_items(turn_context, &[quarantine])
        .await;
    sess.recompute_token_usage(turn_context).await;
    quarantined_this_turn.lock().await.insert(target.clone());
    sess.send_event(
        turn_context,
        EventMsg::Warning(WarningEvent {
            message: "Morpheus isolated one invalid historical tool transaction and retried the model request without executing it again.".to_string(),
        }),
    )
    .await;
    true
}

fn is_recoverable_invalid_model_input_code(code: Option<&str>) -> bool {
    matches!(
        code,
        None | Some(
            "model_context_invalid_json_property_name"
                | "invalid_prompt"
                | "invalid_value"
                | "string_too_long"
                | "json_property_name_too_long"
                | "property_name_above_max_length"
        )
    )
}

fn bounded_quarantine_field(value: &str) -> String {
    const MAX_CHARS: usize = 160;
    let sanitized = value
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect::<String>();
    if sanitized.chars().count() <= MAX_CHARS {
        return sanitized;
    }
    let mut bounded = sanitized.chars().take(MAX_CHARS).collect::<String>();
    bounded.push('…');
    bounded
}

pub(crate) async fn model_client_api_for_turn(
    sess: &Session,
    turn_context: &TurnContext,
) -> Result<SharedModelClientApi, model_service_api::ModelServiceError> {
    let requested_provider = turn_context.config.model_provider_id.clone();
    if sess.services.model_client_api.descriptor().provider == Some(requested_provider.clone()) {
        return Ok(Arc::clone(&sess.services.model_client_api));
    }

    sess.services
        .model_service
        .create_client(CreateModelClientRequest {
            selection: ModelSelectionPolicy {
                requested_model: Some(turn_context.model_info.slug.clone()),
                provider_hint: Some(requested_provider),
                allow_default_fallback: true,
                refresh: ModelCatalogRefresh::OnlineIfUncached,
            },
            installation_id: sess.installation_id.clone(),
            session_id: sess.session_id(),
            thread_id: sess.conversation_id,
            session_source: turn_context.session_source.clone(),
            reasoning_effort: turn_context.reasoning_effort,
            service_tier: model_service_tier(turn_context.config.service_tier.as_deref()),
            verbosity: None,
            chat_completions_max_tokens_by_model: HashMap::new(),
            enable_request_compression: sess.features.enabled(Feature::EnableRequestCompression),
            include_timing_metrics: sess.features.enabled(Feature::RuntimeMetrics),
            beta_features_header: None,
        })
        .await
}

pub(crate) fn model_service_tier(
    service_tier: Option<&str>,
) -> Option<protocol::config_types::ServiceTier> {
    service_tier.and_then(protocol::config_types::ServiceTier::from_request_value)
}

async fn track_turn_resolved_config_analytics(
    sess: &Session,
    turn_context: &TurnContext,
    input: &[UserInput],
) {
    let thread_config = {
        let state = sess.state.lock().await;
        state.session_configuration.thread_config_snapshot()
    };
    let is_first_turn = {
        let mut state = sess.state.lock().await;
        state.take_next_turn_is_first()
    };
    sess.services
        .analytics_events_client
        .track_turn_resolved_config(build_turn_resolved_config_fact(
            TurnResolvedConfigFactInput {
                turn_id: turn_context.sub_id.clone(),
                thread_id: sess.conversation_id.to_string(),
                num_input_images: input
                    .iter()
                    .filter(|item| {
                        matches!(item, UserInput::Image { .. } | UserInput::LocalImage { .. })
                    })
                    .count(),
                ephemeral: thread_config.ephemeral,
                session_source: thread_config.session_source,
                model: turn_context.model_info.slug.clone(),
                model_provider: turn_context.config.model_provider_id.clone(),
                permission_profile: turn_context.permission_profile(),
                #[allow(deprecated)]
                permission_profile_cwd: turn_context.cwd.to_path_buf(),
                reasoning_effort: turn_context.reasoning_effort,
                reasoning_summary: turn_context.reasoning_summary,
                service_tier: turn_context.config.service_tier.clone(),
                approval_policy: turn_context.approval_policy.value(),
                approvals_reviewer: turn_context.config.approvals_reviewer,
                sandbox_network_access: turn_context.network_sandbox_policy().is_enabled(),
                collaboration_mode: turn_context.collaboration_mode.mode,
                personality: turn_context.personality,
                is_first_turn,
            },
        ));
}

async fn run_pre_sampling_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    auto_compact_trigger: Option<AutoCompactTrigger>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<()> {
    let usage_before_compaction = sess.compact_token_usage_estimate(turn_context).await;
    let _ = maybe_run_previous_model_inline_compact(
        sess,
        turn_context,
        client_session,
        &usage_before_compaction,
        auto_compact_trigger,
        effective_tool_specs,
        cancellation_token,
        model_context_quarantines,
    )
    .await?;
    let compact_usage = sess.compact_token_usage_estimate(turn_context).await;
    let total_usage_tokens = compact_usage.total_tokens;
    let token_limit_reached =
        auto_compact_trigger.is_some_and(|trigger| trigger.is_reached_by(total_usage_tokens));
    // Guard the send itself: a byte-limited endpoint can reject a body whose
    // token count is still under the token threshold, so the pre-turn decision
    // must consider bytes too instead of discovering the limit from a 413.
    let byte_limit_reached = turn_context
        .model_info
        .auto_compact_byte_limit()
        .is_some_and(|limit| limit > 0 && compact_usage.wire_bytes >= limit);
    if token_limit_reached || byte_limit_reached {
        trace_auto_compact_trigger(
            sess, turn_context, CompactTriggerBoundary::PreTurn,
            &compact_usage, auto_compact_trigger, None, None, None,
        );
        let _ = run_auto_compact(
            sess,
            turn_context,
            client_session,
            InitialContextInjection::BeforeLastUserMessage,
            CompactionReason::ContextLimit,
            CompactionPhase::PreTurn,
            effective_tool_specs,
            cancellation_token,
            model_context_quarantines,
        )
        .await?;
    }
    Ok(())
}

fn pending_input_exceeds_context_window(
    pending_input: &PendingInputRecord,
    turn_context: &TurnContext,
) -> bool {
    match pending_input {
        PendingInputRecord::UserMessage { content, .. } => {
            user_input_exceeds_context_window(content, turn_context)
        }
        PendingInputRecord::ConversationItem { .. }
        | PendingInputRecord::GoalContext { .. }
        | PendingInputRecord::InterAgentCommunication { .. } => false,
    }
}

pub(crate) fn user_input_exceeds_context_window(
    input: &[UserInput],
    turn_context: &TurnContext,
) -> bool {
    let Some(context_window) = turn_context.model_context_window() else {
        return false;
    };
    estimate_user_input_tokens(input).is_some_and(|tokens| tokens > context_window)
}

pub(super) fn estimate_user_input_tokens(input: &[UserInput]) -> Option<i64> {
    if input.is_empty() {
        return Some(0);
    }
    let input_item: ResponseInputItem =
        model_input::response_input_item_from_user_input(input.to_vec());
    let response_item: ResponseItem = input_item.into();
    estimate_response_item_tokens(&response_item)
}

pub(super) fn estimate_response_item_tokens(response_item: &ResponseItem) -> Option<i64> {
    let serialized = serde_json::to_string(response_item).ok()?;
    Some(i64::try_from(approx_token_count(&serialized)).unwrap_or(i64::MAX))
}

pub(crate) async fn send_controlled_context_window_error(
    sess: &Session,
    turn_context: &TurnContext,
    message: &str,
) {
    sess.send_event(
        turn_context,
        EventMsg::Error(ErrorEvent {
            message: message.to_string(),
            codex_error_info: Some(ErrorInfo::ContextWindowExceeded),
        }),
    )
    .await;
}

pub(crate) async fn send_request_body_too_large_error(
    sess: &Session,
    turn_context: &TurnContext,
    bytes: usize,
    limit: usize,
) {
    sess.send_event(
        turn_context,
        EventMsg::Error(ErrorEvent {
            message: format!(
                "request body is {bytes} bytes, over the configured {limit} byte limit, and \
                 compaction could not bring it below the limit (a single oversized item, such \
                 as a tool output or system prompt, cannot be fixed by compacting history)"
            ),
            codex_error_info: Some(ErrorInfo::BadRequest),
        }),
    )
    .await;
}

pub(crate) async fn replay_turn_scoped_injections_after_auto_compact(
    sess: &Session,
    turn_context: &TurnContext,
    turn_scoped_injections: &[ResponseItem],
) {
    if turn_scoped_injections.is_empty() {
        return;
    }
    let history = sess.clone_history().await;
    let missing_injections: Vec<ResponseItem> = turn_scoped_injections
        .iter()
        .filter(|item| !history.raw_items().contains(item))
        .cloned()
        .collect();
    if missing_injections.is_empty() {
        return;
    }
    sess.record_conversation_items(turn_context, &missing_injections)
        .await;
}

/// Runs pre-sampling compaction against the previous model when switching to a smaller
/// context-window model.
///
/// Returns `Ok(true)` when compaction ran successfully, `Ok(false)` when compaction was skipped
/// because the model/context-window preconditions were not met, and `Err(_)` only when compaction
/// was attempted and failed.
async fn maybe_run_previous_model_inline_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    compact_usage: &context_manager::TokenUsageEstimate,
    auto_compact_trigger: Option<AutoCompactTrigger>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    let Some(previous_turn_settings) = sess.previous_turn_settings().await else {
        return Ok(false);
    };
    let previous_model_turn_context = Arc::new(
        turn_context
            .with_model(previous_turn_settings.model, &sess.services.model_service)
            .await,
    );

    let Some(old_context_window) = previous_model_turn_context.model_context_window() else {
        return Ok(false);
    };
    let Some(new_context_window) = turn_context.model_context_window() else {
        return Ok(false);
    };
    let should_run = auto_compact_trigger
        .is_some_and(|trigger| trigger.is_reached_by(compact_usage.total_tokens))
        && previous_model_turn_context.model_info.slug != turn_context.model_info.slug
        && old_context_window > new_context_window;
    if should_run {
        trace_auto_compact_trigger(
            sess, turn_context, CompactTriggerBoundary::ModelDownshift,
            compact_usage, auto_compact_trigger, None, Some(old_context_window), None,
        );
        let _ = run_auto_compact(
            sess,
            &previous_model_turn_context,
            client_session,
            InitialContextInjection::BeforeLastUserMessage,
            CompactionReason::ModelDownshift,
            CompactionPhase::PreTurn,
            effective_tool_specs,
            cancellation_token,
            model_context_quarantines,
        )
        .await?;
        return Ok(true);
    }
    Ok(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CompactTriggerBoundary {
    PreTurn,
    PostSampling,
    ContextWindowError,
    ModelDownshift,
}

impl CompactTriggerBoundary {
    fn label(self) -> &'static str {
        match self {
            Self::PreTurn => "pre_turn_threshold",
            Self::PostSampling => "post_sampling_threshold",
            Self::ContextWindowError => "context_window_error",
            Self::ModelDownshift => "model_downshift",
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn trace_auto_compact_trigger(
    sess: &Session,
    turn_context: &TurnContext,
    boundary: CompactTriggerBoundary,
    usage: &context_manager::TokenUsageEstimate,
    trigger: Option<AutoCompactTrigger>,
    follow_up: Option<(bool, bool)>,
    previous_effective_window: Option<i64>,
    recovery_trim_items: Option<usize>,
) {
    if !model_service::ProviderPhase::enabled() {
        return;
    }
    let model = &turn_context.model_info;
    let last = usage.last_api_usage.as_ref();
    // Reaching an auto-compact boundary is a normal, expected lifecycle event
    // once a turn's context grows; it is opt-in diagnostics, not a failure.
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "auto_compact_trigger",
        thread_id = %sess.thread_id(),
        turn_id = %turn_context.sub_id,
        reason = boundary.label(),
        raw_context_window = model.context_window,
        max_context_window = model.max_context_window,
        resolved_context_window = model.resolved_context_window(),
        effective_context_window_percent = model.effective_context_window_percent,
        effective_context_window = turn_context.model_context_window(),
        previous_effective_context_window = previous_effective_window,
        auto_compact_ratio = turn_context.config.model_auto_compact_ratio,
        explicit_auto_compact_token_limit = model.auto_compact_token_limit(),
        threshold = trigger.map(AutoCompactTrigger::token_count),
        threshold_reached = trigger.map(|trigger| trigger.is_reached_by(usage.total_tokens)),
        auto_compact_byte_limit = model.auto_compact_byte_limit(),
        byte_limit_reached = model
            .auto_compact_byte_limit()
            .is_some_and(|limit| limit > 0 && usage.wire_bytes >= limit),
        model_visible_bytes = usage.total_bytes,
        request_wire_bytes = usage.wire_bytes,
        total_usage_tokens = usage.total_tokens,
        last_usage_total_tokens = last.map(|usage| usage.total_tokens),
        last_usage_input_tokens = last.map(|usage| usage.input_tokens),
        last_usage_output_tokens = last.map(|usage| usage.output_tokens),
        last_usage_reasoning_tokens = last.map(|usage| usage.reasoning_output_tokens),
        added_history_estimated_tokens = usage.added_history_tokens,
        added_reasoning_tokens = usage.added_reasoning_tokens,
        server_reasoning_included = usage.server_reasoning_included,
        server_reasoning_coverage = ?usage.server_reasoning_coverage,
        model_needs_follow_up = follow_up.map(|(model, _)| model),
        has_pending_input = follow_up.map(|(_, pending)| pending),
        needs_follow_up = follow_up.map(|(model, pending)| model || pending),
        recovery_trim_items,
        ui_picker_denominator = "unknown",
    );
}

/// Diagnostic-only full-history token estimate for the post-sampling trace.
///
/// The estimate walks and serializes the entire history, so gate off must not
/// acquire the state lock or do that work. `compact_usage` remains the
/// authoritative input for auto-compact decisions and is computed regardless.
async fn estimated_token_count_for_diagnostics(
    sess: &Session,
    turn_context: &TurnContext,
) -> Option<i64> {
    if !model_service::ProviderPhase::enabled() {
        return None;
    }
    sess.get_estimated_token_count(turn_context).await
}

async fn trace_context_window_recovery(
    sess: &Session,
    turn_context: &TurnContext,
    trim_suffix_items: usize,
) {
    // This estimate is diagnostic-only; gate off must not acquire the state
    // lock or walk history for error recovery.
    if !model_service::ProviderPhase::enabled() {
        return;
    }
    let usage = sess.compact_token_usage_estimate(turn_context).await;
    let trigger = AutoCompactPolicy::resolve(Some(turn_context.config.model_auto_compact_ratio))
        .expect("auto compact ratio is validated during config load")
        .trigger(
            turn_context.model_info.auto_compact_token_limit(),
            turn_context.model_info.resolved_context_window(),
        );
    trace_auto_compact_trigger(
        sess, turn_context, CompactTriggerBoundary::ContextWindowError,
        &usage, trigger, None, None, Some(trim_suffix_items),
    );
}

#[cfg(test)]
mod compact_trigger_trace_tests {
    use super::*;
    use std::io::Write;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl Write for Capture {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    #[tokio::test]
    #[serial_test::serial(compact_trigger_trace)]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
    async fn compact_trigger_trace_gate_and_four_reasons() {
        let home = tempfile::tempdir().unwrap();
        let flag = home.path().join("diagnostics/provider-phase-trace.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        struct Reset(std::path::PathBuf);
        impl Drop for Reset {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
                model_service::initialize_provider_phase_trace(&self.0);
            }
        }
        let _reset = Reset(home.path().to_path_buf());
        model_service::initialize_provider_phase_trace(home.path());
        let (sess, tc) = crate::session::tests::make_session_and_context().await;
        let sess = Arc::new(sess);
        let tc = Arc::new(tc);
        // A diagnostic-off recovery must not even wait for the usage lock.
        let held = sess.state.lock().await;
        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            trace_context_window_recovery(&sess, &tc, 0),
        ).await.expect("disabled diagnostic must not read history");
        // Same contract for the post-sampling diagnostic estimate: with the gate
        // off it must return None without touching the held state lock.
        let estimate = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            estimated_token_count_for_diagnostics(&sess, &tc),
        ).await.expect("disabled diagnostic must not walk history");
        assert_eq!(estimate, None);
        drop(held);

        let bytes = Arc::new(Mutex::new(Vec::new()));
        let writer = Capture(Arc::clone(&bytes));
        let subscriber = tracing_subscriber::fmt()
            .without_time().with_ansi(false)
            .with_writer(move || writer.clone()).finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        let usage = context_manager::TokenUsageEstimate {
            total_tokens: 450_000,
            total_bytes: 3_400_000,
            wire_bytes: 3_400_000,
            last_api_usage: Some(protocol::protocol::TokenUsage {
                input_tokens: 240_000, output_tokens: 10_000, total_tokens: 250_000,
                ..Default::default()
            }),
            added_history_tokens: 190_000,
            added_reasoning_tokens: 10_000,
            server_reasoning_included: false,
            server_reasoning_coverage: None,
        };
        trace_auto_compact_trigger(
            &sess, &tc, CompactTriggerBoundary::PreTurn, &usage, None, None, None, None,
        );
        assert!(bytes.lock().unwrap().is_empty());
        std::fs::write(&flag, b"1").unwrap();
        model_service::initialize_provider_phase_trace(home.path());
        // No threshold means a real pre-sampling decision does not compact/log.
        let mut client = sess.services.model_client_api.create_turn_client().await.unwrap();
        let quarantines: ModelContextQuarantineState =
            Arc::new(tokio::sync::Mutex::new(HashSet::new()));
        run_pre_sampling_compact(
            &sess, &tc, &mut *client, None, None, &CancellationToken::new(), &quarantines,
        ).await.unwrap();
        assert!(bytes.lock().unwrap().is_empty());
        let trigger = AutoCompactPolicy::resolve(Some(0.9)).unwrap().trigger(None, Some(500_000));
        run_pre_sampling_compact(
            &sess, &tc, &mut *client, trigger, None, &CancellationToken::new(), &quarantines,
        ).await.unwrap();
        assert!(bytes.lock().unwrap().is_empty());

        // A byte limit alone must be able to trigger compaction even when the
        // token threshold is not reached: a byte-limited endpoint rejects on
        // size, not on tokens. This asserts the decision predicate directly,
        // because a byte-limited `TurnContext` cannot be cloned here.
        let byte_limit = 1_000_000i64;
        let token_trigger_unreached =
            AutoCompactPolicy::resolve(Some(0.9)).unwrap().trigger(None, Some(5_000_000));
        assert!(
            token_trigger_unreached
                .is_some_and(|trigger| !trigger.is_reached_by(usage.total_tokens)),
            "fixture must keep the token threshold unreached so only bytes can trigger"
        );
        assert!(
            byte_limit > 0 && usage.total_bytes >= byte_limit,
            "the fixture's byte count must exceed the configured byte limit"
        );
        assert!(
            usage.total_bytes < 8 * 1024 * 1024,
            "the fixture must stay under a typical proxy body limit, which is why \
             only a byte-aware trigger can catch it"
        );

        for boundary in [
            CompactTriggerBoundary::PreTurn,
            CompactTriggerBoundary::PostSampling,
            CompactTriggerBoundary::ModelDownshift,
        ] {
            trace_auto_compact_trigger(
                &sess, &tc, boundary, &usage, trigger,
                Some((false, true)), Some(800_000), None,
            );
        }
        trace_context_window_recovery(&sess, &tc, 2).await;
        let text = String::from_utf8(bytes.lock().unwrap().clone()).unwrap();
        assert_eq!(text.matches("event=\"auto_compact_trigger\"").count(), 4);
        for reason in ["pre_turn_threshold", "post_sampling_threshold",
                       "model_downshift", "context_window_error"] {
            assert!(text.contains(reason));
        }
        for fact in ["threshold=450000", "last_usage_total_tokens=250000",
                     "added_history_estimated_tokens=190000", "added_reasoning_tokens=10000",
                     "previous_effective_context_window=800000",
                     "ui_picker_denominator=\"unknown\"", "recovery_trim_items=2",
                     "model_visible_bytes=3400000", "byte_limit_reached=false"] {
            assert!(text.contains(fact), "missing {fact}: {text}");
        }
    }

    /// The suffix-trimmed compact attempt must not serialize the bodies when the
    /// provider-phase diagnostic is off. The closure is the only place the
    /// `serde_json::to_vec` walk lives, so a gate-off run must never call it.
    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn suffix_trimmed_sent_bytes_skips_serialization_when_gate_is_off() {
        let home = tempfile::tempdir().unwrap();
        struct Reset(std::path::PathBuf);
        impl Drop for Reset {
            fn drop(&mut self) {
                // The test writes the marker below; drop it before re-init so
                // the process-wide provider gate returns to off instead of
                // leaking "on" into later tests in this binary.
                let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
                model_service::initialize_provider_phase_trace(&self.0);
            }
        }
        let _reset = Reset(home.path().to_path_buf());
        // Gate off (no marker file).
        model_service::initialize_provider_phase_trace(home.path());
        let mut calls = 0;
        let bytes = suffix_trimmed_sent_bytes(|| {
            calls += 1;
            1234
        });
        assert_eq!(bytes, None, "gate off must report no measurement");
        assert_eq!(calls, 0, "gate off must not run the serialization closure");

        // Gate on: the marker must contain exactly b"1".
        let flag = home.path().join("diagnostics/provider-phase-trace.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        std::fs::write(&flag, b"1").unwrap();
        model_service::initialize_provider_phase_trace(home.path());
        let mut calls = 0;
        let bytes = suffix_trimmed_sent_bytes(|| {
            calls += 1;
            1234
        });
        assert_eq!(bytes, Some(1234), "gate on must return the measured bytes");
        assert_eq!(calls, 1, "gate on must run the closure exactly once");

        // Dropping the guard must delete the marker and re-initialize the
        // process-wide gate back to off, so it cannot pollute later tests.
        drop(_reset);
        assert!(
            !flag.exists(),
            "the provider-phase marker must be removed on drop"
        );
        assert!(
            !model_service::ProviderPhase::enabled(),
            "the provider gate must return to off after the test"
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
mod recovery_snapshot_tests {
    use super::*;
    use protocol::models::ContentItem;
    use std::sync::Mutex;
    use tokio::sync::Notify;

    tokio::task_local! {
        static PROBE: Arc<Probe>;
    }

    #[derive(Default)]
    struct Probe {
        rows: Mutex<Vec<serde_json::Value>>,
        reached: Notify,
        release: Notify,
    }

    // Only inspect the two explicitly marked payload buffers. Do not count an
    // inline ResponseItem/Value shell as another payload allocation.
    fn selected(snapshot: &InMemoryHistorySnapshot) -> serde_json::Value {
        unsafe extern "C" {
            fn malloc_size(ptr: *const std::ffi::c_void) -> usize;
        }
        let text = snapshot.items.iter().find_map(|item| match item {
            ResponseItem::Message { content, .. } => content.iter().find_map(|item| match item {
                ContentItem::InputText { text } if text.starts_with("recovery-measure:") => Some(text),
                _ => None,
            }),
            _ => None,
        }).expect("marked message");
        let value = snapshot.reference_context_item.as_ref().unwrap()
            .final_output_json_schema.as_ref().unwrap()["description"].as_str().unwrap();
        // SAFETY: both pointers are bases of nonempty, live heap String buffers
        // allocated by the system allocator on this macOS test target.
        let (text_allocated, value_allocated) = unsafe {
            (malloc_size(text.as_ptr().cast()), malloc_size(value.as_ptr().cast()))
        };
        serde_json::json!({
            "snapshot_ptr": snapshot as *const _ as usize,
            "text_ptr": text.as_ptr() as usize, "text_len": text.len(),
            "text_capacity": text.capacity(), "text_malloc_size": text_allocated,
            "value_ptr": value.as_ptr() as usize, "value_len": value.len(),
            "value_malloc_size": value_allocated,
            "typed": (&snapshot.items, &snapshot.reference_context_item, snapshot.compact_window_start),
        })
    }

    pub(super) fn observe_original(snapshot: &InMemoryHistorySnapshot) {
        let _ = PROBE.try_with(|probe| {
            probe.rows.lock().unwrap().push(serde_json::json!({
                "kind": "original", "selected": selected(snapshot),
            }));
        });
    }

    pub(super) async fn pause_attempt(snapshot: &InMemoryHistorySnapshot, trim: usize) {
        if let Ok(probe) = PROBE.try_with(Arc::clone) {
            probe.rows.lock().unwrap().push(serde_json::json!({
                "kind": "attempt", "trim": trim, "selected": selected(snapshot),
            }));
            probe.reached.notify_one();
            probe.release.notified().await;
        }
    }

    struct Client {
        provider: String,
        requests: usize,
        new_input_session: Option<Arc<Session>>,
        always_overflow: bool,
    }
    impl model_service_api::ModelTurnClientApi for Client {
        fn provider(&self) -> Option<&str> { Some(&self.provider) }
        fn replace_prepared_request(&mut self, _: model_service_api::PreparedModelProviderRequest) -> bool { true }
        fn begin_request_transport(&mut self) {}
        fn fallback_transport_active(&self) -> bool { false }
        fn reset_websocket_session(&mut self) {}
        fn send_response_processed<'a>(&'a self, _: &'a str) -> model_service_api::ModelFuture<'a, ()> {
            Box::pin(async {})
        }
        fn prewarm_websocket(&mut self, _: model_service_api::TurnModelRequest)
            -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
            Box::pin(async { Ok(()) })
        }
        fn stream_responses(&mut self, _: model_service_api::TurnModelRequest)
            -> model_service_api::ModelFuture<'_, Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>> {
            self.requests += 1;
            let overflow = self.always_overflow || self.requests == 1
                || (self.requests == 3 && self.new_input_session.is_some());
            let new_input = (self.requests == 2).then(|| self.new_input_session.clone()).flatten();
            Box::pin(async move {
                if let Some(session) = new_input {
                    session.mailbox.send(
                        crate::PendingInputItem::from(message("new accepted input".into())),
                    );
                }
                if overflow {
                    Err(model_service_api::ModelRequestError::context_window_exceeded())
                } else {
                    Ok(Box::pin(futures::stream::iter([Ok(
                        model_service_api::ModelResponseEvent::Completed {
                            response_id: "recovery-measure".into(), token_usage: None,
                            // Pending input itself keeps the turn alive. A
                            // model-requested follow-up can defer its admission.
                            source_usage: Default::default(), end_turn: Some(true),
                        },
                    )])) as model_service_api::ModelResponseStream)
                }
            })
        }
        fn try_switch_fallback_transport(&mut self, _: session_telemetry_api::SharedSessionTelemetry,
            _: protocol::openai_models::ModelInfo) -> bool { false }
    }

    fn message(text: String) -> ResponseItem {
        ResponseItem::Message {
            id: None, role: "user".into(),
            content: vec![ContentItem::InputText { text }], phase: None,
        }
    }

    // All cases drive the real run_turn call site, not a clone/borrow simulation.
    async fn controlled_case(outcome: &str) {
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            drive_controlled_case(outcome),
        ).await.expect("entire controlled recovery must finish within 30 seconds");
    }

    #[expect(clippy::print_stdout, reason = "test emits bench/diagnostic timing output to stdout")]
    async fn drive_controlled_case(outcome: &str) {
        let (session, mut context, rx) = crate::session::tests::make_session_and_context_with_rx().await;
        let mut raw_session = Arc::try_unwrap(session).ok().expect("fixture has one strong owner");
        raw_session.self_weak.take();
        let _rollout = crate::session::tests::attach_thread_persistence(&mut raw_session).await;
        let session = Arc::new(raw_session);
        session.self_weak.set(Arc::downgrade(&session)).ok().unwrap();
        Arc::get_mut(&mut context).unwrap().session = Arc::downgrade(&session);
        Arc::get_mut(&mut context).unwrap().final_output_json_schema = Some(serde_json::json!({
            "type": "string", "description": "v".repeat(64 * 1024),
        }));
        let reference = session.reference_context_item_for_turn(&context).await;
        session.state.lock().await.replace_history_with_compact_window_start(
            vec![message(format!("recovery-measure:{}", "x".repeat(256 * 1024))),
                 message("retained suffix".into())],
            Some(reference), None,
        );
        let quarantine = outcome == "quarantine";
        if quarantine {
            session.state.lock().await.history.record_items(
                &[ResponseItem::FunctionCall {
                    id: None, name: "fixture".into(), namespace: None,
                    arguments: "{}".into(), call_id: "recovery-poison".into(),
                }, ResponseItem::FunctionCallOutput {
                    call_id: "recovery-poison".into(),
                    output: protocol::models::FunctionCallOutputPayload::from_text("fixture output".into()),
                }],
                utils_output_truncation::TruncationPolicy::Bytes(4096),
            );
        }
        let target = Arc::as_ptr(&session) as usize;
        let success = matches!(outcome, "success" | "new_input" | "quarantine" | "bounded_retry");
        let error = outcome == "error";
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook_attempts = Arc::clone(&attempts);
        let _guard = set_auto_compact_test_hook(Arc::new(move |sess, _, reason, phase| {
            if sess as *const _ as usize != target { return None; }
            if !matches!(reason, CompactionReason::ContextLimit)
                || !matches!(phase, CompactionPhase::MidTurn) { return Some(Ok(false)); }
            let attempt = hook_attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if quarantine && attempt == 0 {
                return Some(Err(ProtocolErr::InvalidModelInput(protocol::error::InvalidModelInputError {
                    message: "controlled invalid item".into(),
                    error_type: Some("invalid_request_error".into()),
                    code: Some("invalid_value".into()),
                    param: Some("input[2].arguments".into()), input_index: Some(2),
                    source: Some(protocol::error::ModelInputItemReference {
                        kind: protocol::error::ModelInputItemKind::FunctionCall,
                        call_id: "recovery-poison".into(),
                    }),
                })));
            }
            if error { return Some(Err(ProtocolErr::ContextWindowExceeded)); }
            if success {
                let mut state = sess.state.try_lock().unwrap();
                let mut replacement = state.history.raw_items().iter().filter(|item| matches!(
                    item, ResponseItem::Message { .. } | ResponseItem::ModelContextQuarantine { .. }
                )).cloned().collect::<Vec<_>>();
                replacement.push(message("compacted".into()));
                state.replace_in_memory_history_for_compact_prefix(replacement);
                Some(Ok(false))
            } else {
                Some(Err(ProtocolErr::TurnAborted))
            }
        }));
        let probe = Arc::new(Probe::default());
        let token = CancellationToken::new();
        let client = Client {
            provider: context.config.model_provider_id.clone(), requests: 0,
            new_input_session: (outcome == "new_input").then(|| Arc::clone(&session)),
            always_overflow: outcome == "bounded_retry",
        };
        let mut task = Box::pin(PROBE.scope(Arc::clone(&probe), run_turn(
            Arc::clone(&session), Arc::clone(&context), Arc::clone(&context.extension_data),
            vec![UserInput::Text { text: "current input".into(), text_elements: vec![] }],
            false, Some(Box::new(client)), token.clone(),
        )));
        tokio::select! {
            _ = &mut task => {
                let mut events = Vec::new();
                while let Ok(event) = rx.try_recv() { events.push(event); }
                panic!("turn ended before controlled await: {events:?}");
            }
            _ = probe.reached.notified() => {}
        }
        let rows = probe.rows.lock().unwrap().clone();
        assert_eq!(rows.len(), 2);
        let original = &rows[0]["selected"];
        let attempt = &rows[1]["selected"];
        assert!(original["typed"] == attempt["typed"], "original/attempt typed equality");
        let expect_clone = std::env::var("MORPHEUS_RECOVERY_EXPECT_CLONE").as_deref() == Ok("1");
        for field in ["snapshot_ptr", "text_ptr", "value_ptr"] {
            assert_eq!(original[field] != attempt[field], expect_clone, "{field}");
        }
        assert_eq!(original["text_len"], 256 * 1024 + "recovery-measure:".len());
        assert_eq!(original["value_len"], 64 * 1024);
        assert!(original["text_malloc_size"].as_u64().unwrap() >= original["text_len"].as_u64().unwrap());
        assert!(original["value_malloc_size"].as_u64().unwrap() >= 64 * 1024);
        assert!(attempt["text_malloc_size"].as_u64().unwrap() >= attempt["text_len"].as_u64().unwrap());
        assert!(attempt["value_malloc_size"].as_u64().unwrap() >= attempt["value_len"].as_u64().unwrap());
        let state_at_pause = session.clone_in_memory_history_snapshot().await;
        assert!(state_at_pause.items.len() < original["typed"][0].as_array().unwrap().len());
        if outcome == "future_drop" {
            drop(task);
            // Future drop performs no async restore. Borrowing must not invent one.
            let after = session.clone_in_memory_history_snapshot().await;
            assert_eq!(serde_json::to_value((&after.items, &after.reference_context_item)).unwrap(),
                serde_json::to_value((&state_at_pause.items, &state_at_pause.reference_context_item)).unwrap());
        } else {
            if outcome == "returned_abort" { token.cancel(); }
            probe.release.notify_one();
            if matches!(outcome, "new_input" | "quarantine" | "bounded_retry" | "error") {
                let mut pauses = 1;
                loop {
                tokio::select! {
                    _ = &mut task => break,
                    _ = probe.reached.notified() => {}
                }
                pauses += 1;
                assert!(pauses <= MAX_CONTEXT_WINDOW_COMPACT_RECOVERIES + 1);
                let refreshed = probe.rows.lock().unwrap().clone();
                let newest = &refreshed[refreshed.len() - 2]["selected"]["typed"];
                assert!(*newest == refreshed.last().unwrap()["selected"]["typed"],
                    "refreshed original/attempt typed equality");
                if outcome == "new_input" {
                    assert!(refreshed[0]["selected"]["typed"] != *newest,
                        "accepted new input must refresh original snapshot");
                    assert!(newest[0].as_array().unwrap().iter().any(|item|
                        *item == serde_json::to_value(message("new accepted input".into())).unwrap()));
                } else if quarantine {
                    assert!(refreshed[0]["selected"]["typed"] != *newest,
                        "quarantine must refresh original snapshot");
                    assert!(newest[0].as_array().unwrap().iter().any(|item|
                        item["type"] == "model_context_quarantine"
                        && item["target"]["call_id"] == "recovery-poison"));
                    assert_eq!(rows[1]["trim"], refreshed.last().unwrap()["trim"],
                        "quarantine refresh must retry the same trim plan");
                } else {
                    assert!(refreshed[0]["selected"]["typed"] == *newest,
                        "retry must preserve original snapshot");
                }
                probe.release.notify_one();
                }
                if matches!(outcome, "new_input" | "quarantine" | "bounded_retry") {
                    assert!(pauses >= 2, "must drive a second real recovery");
                }
                if quarantine { assert_eq!(pauses, 2); }
                if outcome == "new_input" {
                    assert_eq!(pauses, 2, "one recovery before and one after admission");
                    // With the fixed large prefix, the completed response with
                    // pending input also triggers one ordinary post-sampling
                    // compact. It uses this shared hook but no suffix snapshot.
                    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 3);
                } else {
                    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), pauses);
                }
                if matches!(outcome, "bounded_retry" | "error") {
                    let items = original["typed"][0].as_array().unwrap();
                    let protected_start = items.iter().position(|item|
                        *item == serde_json::to_value(message("current input".into())).unwrap()).unwrap();
                    let plans = (0..MAX_CONTEXT_WINDOW_COMPACT_RECOVERIES).filter(|trim|
                        suffix_trim_plan(items.len(), Some((protected_start, protected_start + 1)), *trim).is_some()
                    ).count();
                    assert_eq!(pauses, plans, "must exhaust exactly the available suffix plans");
                }
            } else {
                task.await;
            }
            let after = session.clone_in_memory_history_snapshot().await;
            if success {
                assert!(after.items.iter().any(|item| item == &message("compacted".into())));
                assert!(after.items.iter().any(|item| item == &message("current input".into())));
            } else {
                assert_eq!(serde_json::to_value((&after.items, &after.reference_context_item, after.compact_window_start)).unwrap(),
                    original["typed"]);
            }
        }
        let mut errors = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let EventMsg::Error(error) = event.msg { errors.push(error.message); }
        }
        if matches!(outcome, "bounded_retry" | "error") {
            assert_eq!(errors, vec![AUTO_COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE]);
        } else {
            assert!(errors.is_empty(), "unexpected errors: {errors:?}");
        }
        println!("recovery_matrix outcome={outcome} compact_attempts={} observations={}",
            attempts.load(std::sync::atomic::Ordering::SeqCst), probe.rows.lock().unwrap().len());
        if let Ok(path) = std::env::var("MORPHEUS_RECOVERY_MEASURE_OUT") {
            let mut output = rows;
            // Preserve pointers/capacities, not large duplicated diagnostic DTOs.
            for row in &mut output { row["selected"].as_object_mut().unwrap().remove("typed"); }
            std::fs::write(path, serde_json::to_vec_pretty(&serde_json::json!({
                "outcome": outcome, "expected_clone": expect_clone, "rows": output,
            })).unwrap()).unwrap();
        }
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_success() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("success").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_returned_abort() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("returned_abort").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_future_drop() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("future_drop").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_new_input() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("new_input").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_quarantine() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("quarantine").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_bounded_retry() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("bounded_retry").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_error_restore() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("error").await;
        });
    }
}

async fn run_auto_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    run_auto_compact_inner(
        sess,
        turn_context,
        client_session,
        initial_context_injection,
        reason,
        phase,
        effective_tool_specs,
        cancellation_token,
        model_context_quarantines,
        /*emit_context_window_error*/ true,
    )
    .await
}

async fn run_auto_compact_inner(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
    emit_context_window_error: bool,
) -> ProtocolResult<bool> {
    #[cfg(test)]
    if let Some(result) = {
        let hook = AUTO_COMPACT_TEST_HOOK
            .lock()
            .expect("auto compact test hook mutex poisoned")
            .clone();
        hook.and_then(|hook| hook(sess.as_ref(), turn_context.as_ref(), reason, phase))
    } {
        let _ = result?;
        return Ok(false);
    }

    if emit_context_window_error {
        run_inline_auto_compact_task(
            Arc::clone(sess),
            Arc::clone(turn_context),
            client_session,
            initial_context_injection,
            reason,
            phase,
            effective_tool_specs,
            cancellation_token.child_token(),
            Arc::clone(model_context_quarantines),
        )
        .await?;
    } else {
        run_inline_auto_compact_task_without_context_window_error_event(
            Arc::clone(sess),
            Arc::clone(turn_context),
            client_session,
            initial_context_injection,
            reason,
            phase,
            effective_tool_specs,
            cancellation_token.child_token(),
            Arc::clone(model_context_quarantines),
        )
        .await?;
    }
    Ok(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SuffixTrimPlan {
    /// First item of the prefix that is actually sent to the compact request.
    ///
    /// The retained suffix is appended only *after* the compact succeeds, so it
    /// is not part of this request; advancing `prefix_start` with the trim makes
    /// each recovery attempt's compact payload strictly smaller as a secondary
    /// guarantee. The primary convergence lever is byte-aware suffix trimming
    /// plus gating on true wire bytes, not this field.
    pub(crate) prefix_start: usize,
    pub(crate) prefix_len: usize,
    pub(crate) suffix_end: usize,
    pub(crate) protected_start: usize,
    pub(crate) protected_end: usize,
}

pub(crate) fn suffix_trim_plan(
    total_items: usize,
    protected_range: Option<(usize, usize)>,
    trim_suffix_items: usize,
) -> Option<SuffixTrimPlan> {
    if total_items == 0 {
        return None;
    }

    let (protected_start, protected_end) =
        protected_range.unwrap_or((total_items - 1, total_items));
    if protected_start >= protected_end || protected_end > total_items {
        return None;
    }

    let base_suffix_len = total_items
        .saturating_sub(total_items - protected_start + 1)
        .min(MAX_SUFFIX_STAGED_COMPACT_ATTEMPTS);
    if base_suffix_len < trim_suffix_items {
        return None;
    }

    let retained_suffix_len = base_suffix_len - trim_suffix_items;
    let prefix_len = protected_start - base_suffix_len;
    // Drop the oldest prefix items as the trim deepens. The protected range
    // (current input) lives after the prefix, so it is never dropped.
    let prefix_start = trim_suffix_items.min(prefix_len);
    Some(SuffixTrimPlan {
        prefix_start,
        prefix_len,
        suffix_end: prefix_len + retained_suffix_len,
        protected_start,
        protected_end,
    })
}

/// The `call_id` of a tool-call item, or `None` for non-call items (and for
/// `LocalShellCall`/`ToolSearchCall` without an id, which the normalizer never
/// pairs).
fn response_item_call_id(item: &ResponseItem) -> Option<&str> {
    match item {
        ResponseItem::FunctionCall { call_id, .. }
        | ResponseItem::CustomToolCall { call_id, .. } => Some(call_id.as_str()),
        ResponseItem::LocalShellCall {
            call_id: Some(call_id),
            ..
        }
        | ResponseItem::ToolSearchCall {
            call_id: Some(call_id),
            ..
        } => Some(call_id.as_str()),
        _ => None,
    }
}

/// The `call_id` of a tool-output item, or `None` for non-output items.
fn response_item_output_call_id(item: &ResponseItem) -> Option<&str> {
    match item {
        ResponseItem::FunctionCallOutput { call_id, .. }
        | ResponseItem::CustomToolCallOutput { call_id, .. } => Some(call_id.as_str()),
        ResponseItem::ToolSearchOutput {
            call_id: Some(call_id),
            ..
        } => Some(call_id.as_str()),
        _ => None,
    }
}

/// Inclusive index ranges `[lo, hi]` of every boundary value that would split a
/// tool call/output pair, merged and sorted.
///
/// A pair whose endpoints sit at `min` and `max` (`min < max`) is split by any
/// boundary `b` with `min < b <= max`, i.e. `b` in `[min + 1, max]`. Interleaved
/// parallel calls (`call_a, call_b, out_a, out_b`) produce overlapping ranges
/// that merge into one, so a single snap moves the boundary clear of every pair
/// it would otherwise cut.
fn pair_split_boundaries(items: &[ResponseItem]) -> Vec<(usize, usize)> {
    use std::collections::HashMap;
    // The pairing the normalizer enforces: a `FunctionCallOutput` matches a
    // `FunctionCall` *or* a `LocalShellCall`, and custom/tool-search pairs match
    // themselves. Keying purely by `call_id` reproduces that union.
    //
    // For a (corrupt) history that repeats one `call_id`, track the minimum and
    // maximum index across *every* call and output with that id, so the range
    // spans all occurrences in either order (an output can precede a duplicate
    // call). The `bool` is whether the id was seen as a call and as an output.
    let mut spans: HashMap<&str, (usize, usize, bool, bool)> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(call_id) = response_item_call_id(item) {
            let entry = spans.entry(call_id).or_insert((index, index, false, false));
            entry.0 = entry.0.min(index);
            entry.1 = entry.1.max(index);
            entry.2 = true;
        } else if let Some(call_id) = response_item_output_call_id(item) {
            let entry = spans.entry(call_id).or_insert((index, index, false, false));
            entry.0 = entry.0.min(index);
            entry.1 = entry.1.max(index);
            entry.3 = true;
        }
    }

    let mut intervals: Vec<(usize, usize)> = spans
        .iter()
        .filter_map(|(_, &(min, max, saw_call, saw_output))| {
            // Only ids seen as both a call and an output form a pair; a lone
            // call (missing output) or lone output (orphan) needs no range.
            (saw_call && saw_output && min < max).then_some((min + 1, max))
        })
        .collect();
    intervals.sort_unstable();

    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(intervals.len());
    for (lo, hi) in intervals {
        match merged.last_mut() {
            // `lo <= last.hi + 1` merges overlapping and adjacent ranges; an
            // adjacent range has no clean boundary between them anyway.
            Some(last) if lo <= last.1 + 1 => last.1 = last.1.max(hi),
            _ => merged.push((lo, hi)),
        }
    }
    merged
}

/// Largest boundary `<= boundary` that does not split a pair.
fn snap_boundary_down(boundary: usize, split_ranges: &[(usize, usize)]) -> usize {
    for &(lo, hi) in split_ranges {
        if boundary >= lo && boundary <= hi {
            // `lo >= 1`, so `lo - 1` is a valid (and clean) boundary.
            return lo - 1;
        }
    }
    boundary
}

/// Smallest boundary `>= boundary` that does not split a pair.
fn snap_boundary_up(boundary: usize, split_ranges: &[(usize, usize)]) -> usize {
    for &(lo, hi) in split_ranges {
        if boundary >= lo && boundary <= hi {
            return hi + 1;
        }
    }
    boundary
}

fn boundary_splits_pair(boundary: usize, split_ranges: &[(usize, usize)]) -> bool {
    split_ranges
        .iter()
        .any(|&(lo, hi)| boundary >= lo && boundary <= hi)
}

/// Adjust a raw [`suffix_trim_plan`] so none of its three slice boundaries
/// splits a tool call from its output.
///
/// The compact-recovery slice is `prefix = items[prefix_start..prefix_len]`,
/// `suffix = items[prefix_len..suffix_end] + items[protected_start..protected_end]`,
/// and everything else is dropped. Each boundary can cut a pair:
///
/// * `prefix_len` — the call lands in the sampled prefix with its output in the
///   retained suffix, so `for_prompt` reports a missing output (the chronic
///   `Custom tool call output is missing` error).
/// * `suffix_end` — the call is retained but its output falls in the dropped
///   gap, so the next turn's prompt sees an orphan call.
/// * `prefix_start` — the call is dropped but its output is retained, so the
///   prompt sees an orphan output.
///
/// The snaps keep real data instead of fabricating or dropping it:
/// `suffix_end` expands up to retain a trailing output, and `prefix_start` /
/// `prefix_len` shrink down so the pair stays whole in the retained suffix (the
/// smaller sampled prefix is also what recovery wants). The protected current
/// input is a single message and never straddles a pair, so `suffix_end` stays
/// `<= protected_start`.
pub(crate) fn snap_suffix_trim_plan_to_pairs(
    items: &[ResponseItem],
    plan: SuffixTrimPlan,
) -> SuffixTrimPlan {
    debug_assert!(
        plan.protected_end <= items.len(),
        "plan protected range {}..{} out of bounds for {} items",
        plan.protected_start,
        plan.protected_end,
        items.len(),
    );
    let split_ranges = pair_split_boundaries(items);
    snap_suffix_trim_plan_to_pairs_with_ranges(plan, &split_ranges)
}

/// The pure snapping step, taking precomputed [`pair_split_boundaries`].
///
/// Split out so the byte-budget scan can compute the ranges once and snap each
/// candidate plan without re-walking the history per step.
fn snap_suffix_trim_plan_to_pairs_with_ranges(
    mut plan: SuffixTrimPlan,
    split_ranges: &[(usize, usize)],
) -> SuffixTrimPlan {
    if split_ranges.is_empty() {
        return plan;
    }

    // 1. `suffix_end`: retain a trailing output rather than dropping it. If
    //    expanding to the output would cross into the protected current input,
    //    drop the whole pair instead so the boundary is still clean.
    let expanded_end = snap_boundary_up(plan.suffix_end, split_ranges);
    plan.suffix_end = if expanded_end <= plan.protected_start {
        expanded_end
    } else {
        snap_boundary_down(plan.suffix_end, split_ranges)
    };

    // 2. `prefix_len`: move a call that would be sampled without its output out
    //    of the compacted prefix and into the retained suffix.
    plan.prefix_len = snap_boundary_down(plan.prefix_len, split_ranges);

    // 3. `prefix_start`: keep the whole pair instead of dropping the call while
    //    retaining its output. Snap after clamping to `prefix_len` so the final
    //    value is clean even when the clamp moved it.
    plan.prefix_start = snap_boundary_down(plan.prefix_start.min(plan.prefix_len), split_ranges);

    // 4. Restore ordering; `prefix_len` is already clean, so raising
    //    `suffix_end` to it stays clean.
    plan.suffix_end = plan.suffix_end.max(plan.prefix_len);
    debug_assert!(
        !boundary_splits_pair(plan.prefix_start, split_ranges)
            && !boundary_splits_pair(plan.prefix_len, split_ranges)
            && !boundary_splits_pair(plan.suffix_end, split_ranges),
        "snapped plan still splits a pair: {plan:?} ranges={split_ranges:?}"
    );
    plan
}

/// Whether the last prefix item is a tool call whose output begins the suffix.
///
/// Used only as a debug invariant at the recovery slice seam.
fn prefix_ends_with_split_call(prefix: &[ResponseItem], suffix: &[ResponseItem]) -> bool {
    let Some(call_id) = prefix.last().and_then(response_item_call_id) else {
        return false;
    };
    let Some(output_call_id) = suffix.first().and_then(response_item_output_call_id) else {
        return false;
    };
    // A `FunctionCallOutput` may pair with a `LocalShellCall` as well as a
    // `FunctionCall`, so compare by `call_id` only, matching the normalizer.
    call_id == output_call_id
}

/// Choose how many suffix items the next recovery attempt should trim.
///
/// `min_trim` is the monotonic floor the caller advances past the previously
/// used plan; without a byte limit this returns it unchanged, preserving the
/// legacy one-item-per-attempt progression. With a byte limit it searches the
/// smallest trim whose *whole* next body (prefix after `prefix_start` plus the
/// retained suffix plus the protected current input) fits half the limit, so a
/// real overflow converges within a turn instead of walking the suffix one item
/// at a time. The result is never smaller than `min_trim`, so repeated failures
/// against an unchanged snapshot still make strict progress.
pub(crate) fn recovery_trim_for_byte_budget(
    history: &crate::state::InMemoryHistorySnapshot,
    protected_range: Option<(usize, usize)>,
    min_trim: usize,
    byte_limit: Option<i64>,
) -> usize {
    let Some(limit) = byte_limit.filter(|limit| *limit > 0) else {
        // No byte limit: preserve the legacy one-item-per-attempt progression.
        return min_trim;
    };
    let total_items = history.items.len();
    let Some(base) = suffix_trim_plan(total_items, protected_range, 0) else {
        return min_trim;
    };
    // Leave headroom for the compact summary and the fresh initial context that
    // are re-added to the retained suffix after a successful compaction.
    let target = (limit / 2).max(0);
    // The sent body is `items[prefix_start..prefix_len]` + the retained suffix
    // + the protected range. As the trim deepens, `prefix_start` advances and
    // `suffix_end` retreats together, so scan the trim value that first fits.
    // A prefix sum of wire bytes keeps each candidate O(1) instead of
    // re-serializing the whole body per step.
    let mut wire_prefix_sum = Vec::with_capacity(total_items + 1);
    wire_prefix_sum.push(0i64);
    for item in &history.items {
        let next = wire_prefix_sum
            .last()
            .copied()
            .unwrap_or(0)
            .saturating_add(context_manager::estimate_response_item_wire_bytes(item));
        wire_prefix_sum.push(next);
    }
    let range_bytes = |start: usize, end: usize| -> i64 {
        wire_prefix_sum[end].saturating_sub(wire_prefix_sum[start])
    };
    let base_suffix_len = base.suffix_end.saturating_sub(base.prefix_len);
    // Snapping to pair edges only ever *expands* the sent range (prefix_start
    // moves down, suffix_end moves up), so estimate the bytes of the *snapped*
    // plan — the same plan the slice will actually send — not the raw one.
    let split_ranges = pair_split_boundaries(&history.items);
    let mut best = None;
    for trim in min_trim..=base_suffix_len {
        let Some(plan) = suffix_trim_plan(total_items, protected_range, trim) else {
            break;
        };
        let plan = snap_suffix_trim_plan_to_pairs_with_ranges(plan, &split_ranges);
        // `[prefix_start..suffix_end]` covers the prefix and retained suffix;
        // the protected range follows it.
        let sent_bytes = range_bytes(plan.prefix_start, plan.suffix_end)
            .saturating_add(range_bytes(plan.protected_start, plan.protected_end));
        best = Some(trim);
        if sent_bytes <= target {
            break;
        }
    }
    best.unwrap_or(min_trim)
}

async fn run_auto_compact_with_retained_suffix(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    retained_suffix: Vec<ResponseItem>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    #[cfg(test)]
    if let Some(result) = {
        let hook = AUTO_COMPACT_TEST_HOOK
            .lock()
            .expect("auto compact test hook mutex poisoned")
            .clone();
        hook.and_then(|hook| hook(sess.as_ref(), turn_context.as_ref(), reason, phase))
    } {
        let _ = result?;
        if !retained_suffix.is_empty() {
            let mut items = sess.clone_history().await.raw_items().to_vec();
            items.extend(retained_suffix);
            sess.replace_in_memory_history_for_compact_prefix(items)
                .await;
        }
        return Ok(false);
    }

    run_inline_auto_compact_task_with_retained_suffix(
        Arc::clone(sess),
        Arc::clone(turn_context),
        client_session,
        initial_context_injection,
        reason,
        phase,
        retained_suffix,
        effective_tool_specs,
        cancellation_token.child_token(),
        Some(Arc::clone(model_context_quarantines)),
        /*emit_context_window_error*/ false,
    )
    .await?;
    Ok(false)
}

/// Measure the bytes a suffix-trimmed compact attempt actually sends.
///
/// The measurement serializes both bodies in full, so it must only run when the
/// provider-phase diagnostic is on. Returning `None` (without calling `measure`)
/// when the gate is off keeps the `serde_json::to_vec` walk from ever running.
fn suffix_trimmed_sent_bytes(measure: impl FnOnce() -> usize) -> Option<usize> {
    if model_service::ProviderPhase::enabled() {
        Some(measure())
    } else {
        None
    }
}

async fn run_suffix_trimmed_context_limit_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    original_history: &InMemoryHistorySnapshot,
    protected_range: Option<(usize, usize)>,
    trim_suffix_items: usize,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    let total_items = original_history.items.len();
    let Some(plan) = suffix_trim_plan(total_items, protected_range, trim_suffix_items) else {
        return Err(ProtocolErr::ContextWindowExceeded);
    };
    // The plan is pure index math and can land a boundary between a tool call
    // and its output. Snap the boundaries to pair edges so the sampled prefix
    // never carries an orphan call (which `for_prompt` would turn into a
    // synthetic "aborted" output) and the retained suffix never carries an
    // orphan call/output.
    let plan = snap_suffix_trim_plan_to_pairs(&original_history.items, plan);

    trace_context_window_recovery(sess, turn_context, trim_suffix_items).await;

    // Only the prefix is sampled by the compact request. Advancing
    // `prefix_start` with the trim is what makes each retry send strictly less
    // history; the retained suffix is appended after a successful compact.
    let mut prefix = original_history.items[plan.prefix_start..plan.prefix_len].to_vec();
    let mut suffix = original_history.items[plan.prefix_len..plan.suffix_end].to_vec();
    suffix.extend(
        original_history.items[plan.protected_start..plan.protected_end]
            .iter()
            .cloned(),
    );
    // The snapped plan must not hand the compact request a prefix whose final
    // item is a tool call whose output lives in the retained suffix: that is
    // exactly the split `for_prompt` turns into a synthetic "aborted" output.
    debug_assert!(
        !prefix_ends_with_split_call(&prefix, &suffix),
        "snapped recovery prefix ends mid-pair: prefix_len={} suffix_end={}",
        plan.prefix_len,
        plan.suffix_end,
    );
    // Diagnostic-only: a real recovery loop ran 17 times without the sent
    // request shrinking, so record what each attempt actually sends.
    let sent_items = prefix.len() + suffix.len();
    // Serializing prefix+suffix is a full walk of both bodies; the helper only
    // runs it when the provider-phase diagnostic is on. `sent_items` above is
    // just a length sum, so it stays outside the gate.
    if let Some(sent_bytes) = suffix_trimmed_sent_bytes(|| {
        serde_json::to_vec(&prefix).map(|b| b.len()).unwrap_or(0)
            + serde_json::to_vec(&suffix).map(|b| b.len()).unwrap_or(0)
    }) {
        tracing::info!(
            target: "app_server.performance",
            event = "context_window_recovery_attempt",
            thread_id = %sess.thread_id(),
            turn_id = %turn_context.sub_id,
            trim_suffix_items,
            total_items = total_items,
            prefix_start = plan.prefix_start,
            prefix_len = plan.prefix_len,
            retained_suffix_len = plan.suffix_end.saturating_sub(plan.prefix_len),
            protected_start = plan.protected_start,
            protected_end = plan.protected_end,
            sent_items,
            sent_bytes,
            "context-window compact recovery attempt"
        );
    }
    context_manager::preserve_relevant_model_context_quarantines(
        &original_history.items,
        &mut prefix,
    );
    context_manager::preserve_relevant_model_context_quarantines(
        &original_history.items,
        &mut suffix,
    );
    sess.replace_in_memory_history_for_compact_prefix(prefix)
        .await;

    #[cfg(all(test, target_os = "macos"))]
    recovery_snapshot_tests::pause_attempt(original_history, trim_suffix_items).await;

    match run_auto_compact_with_retained_suffix(
        sess,
        turn_context,
        client_session,
        InitialContextInjection::BeforeLastUserMessage,
        CompactionReason::ContextLimit,
        CompactionPhase::MidTurn,
        suffix,
        effective_tool_specs,
        cancellation_token,
        model_context_quarantines,
    )
    .await
    {
        Ok(reset_client_session) => Ok(reset_client_session),
        Err(err) => {
            sess.restore_in_memory_history_snapshot(original_history.clone())
                .await;
            Err(err)
        }
    }
}

#[allow(deprecated)]
#[instrument(level = "trace",
    skip_all,
    fields(
        turn_id = %request.turn_context.sub_id,
        model = %request.turn_context.model_info.slug,
        cwd = %request.turn_context.cwd.display()
    )
)]
pub(crate) async fn run_sampling_request(
    request: SamplingRequest<'_>,
) -> ProtocolResult<SamplingRequestResult> {
    let SamplingRequest {
        tool_inputs_override,
        sess,
        turn_context,
        turn_store,
        turn_diff_tracker,
        client_session,
        turn_metadata_header,
        input,
        explicitly_enabled_connectors,
        skills_outcome,
        cancellation_token,
        assistant_message_display_id,
    } = request;
    let _logical_request = client_session.begin_logical_request();
    run_sampling_request_inner(SamplingRequest {
        tool_inputs_override,
        sess,
        turn_context,
        turn_store,
        turn_diff_tracker,
        client_session,
        turn_metadata_header,
        input,
        explicitly_enabled_connectors,
        skills_outcome,
        cancellation_token,
        assistant_message_display_id,
    })
    .await
}

async fn run_sampling_request_inner(
    request: SamplingRequest<'_>,
) -> ProtocolResult<SamplingRequestResult> {
    let SamplingRequest {
        tool_inputs_override,
        sess,
        turn_context,
        turn_store,
        turn_diff_tracker,
        client_session,
        turn_metadata_header,
        input,
        explicitly_enabled_connectors,
        skills_outcome,
        cancellation_token,
        assistant_message_display_id,
    } = request;
    if let Some(err) = unsupported_hosted_web_search_error(turn_context.as_ref()) {
        return Err(err);
    }
    let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
        Arc::clone(&sess) as Arc<dyn thread_service_api::ThreadContextCapability>;
    let tool_inputs = match tool_inputs_override {
        Some(tool_inputs) => tool_inputs,
        None => Arc::new(
            built_tools(
                Arc::clone(&sess),
                Arc::clone(&turn_context),
                Arc::downgrade(&session_capability),
                &input,
                explicitly_enabled_connectors,
                skills_outcome,
                None,
                &cancellation_token,
            )
            .await?,
        ),
    };

    let base_instructions = BaseInstructions {
        text: sess.base_instructions_for_turn(turn_context.as_ref()).await,
    };
    client_session.begin_request_transport();
    let mut retries = 0u64;
    // Monotonic 1-based ordinal of the upcoming retry for the client card. Unlike
    // `retries` (reset on a successful transport switch for backoff scheduling),
    // this never resets, so the card's "retry n of N" never jumps backwards.
    let mut attempt_ordinal = 0u64;
    // `retries` is reset whenever a transport switch succeeds, so it cannot
    // bound the loop on its own. The budget never resets and caps every retry
    // path, including durable-checkpoint recovery.
    let mut retry_budget = RetryBudget::new(turn_context.provider.info().stream_max_retries());
    // The configured cap surfaced to the client retry card. `None` = no limit;
    // the budget still terminates via `try_consume`.
    let retry_limit = turn_context.provider.info().stream_max_retries();
    let mut last_retry_status: Option<http::StatusCode> = None;
    let mut checkpoint_canonical_assistant_message = None;
    let mut checkpoint_recovery_context = Vec::new();
    let mut initial_input = Some(input);
    loop {
        let mut prompt_input = if let Some(input) = initial_input.take() {
            input
        } else {
            context_manager::ContextManager::project_prompt_items(
                sess.clone_prompt_history_items().await,
                &turn_context.model_info.input_modalities,
            )
        };
        prompt_input.extend(checkpoint_recovery_context.iter().cloned());
        let prompt = build_prompt(PromptBuildParams {
            input: prompt_input,
            tools: model_visible_tool_specs(&sess, &turn_context, &tool_inputs),
            parallel_tool_calls: turn_context.model_info.supports_parallel_tool_calls,
            base_instructions: base_instructions.clone(),
            personality: turn_context.personality,
            output_schema: turn_context.final_output_json_schema.clone(),
            output_schema_strict: !is_guardian_reviewer_source(&turn_context.session_source),
        });
        let prepared_tools_json = tool_service_api::create_tools_json_for_responses_api(
            &prompt.tools,
        )
        .map_err(|err| {
            ProtocolErr::Fatal(format!(
                "failed to prepare provider tool definitions: {err}"
            ))
        })?;
        sess.persist_initial_tools_before_dispatch(
            &turn_context,
            &prepared_tools_json,
            &cancellation_token,
        )
        .await?;
        // Logical prepared definitions, not provider-acknowledged or suffix bytes.
        if cancellation_token.is_cancelled() {
            return Err(ProtocolErr::TurnAborted);
        }
        let definition_bytes =
            crate::context_usage::prepared_tool_metadata_bytes(&prepared_tools_json);
        {
            let mut state = sess.state.lock().await;
            state.history.set_registered_tool_metadata_bytes(definition_bytes);
            state.history.set_reasoning_content_replay(
                turn_context.prepared_model_provider_request.capabilities.replay_reasoning_content,
            );
        }
        // Existing history/token usage publication will carry this projection.
        // Statistics must not add persistence or UI backpressure before dispatch.
        let err = match try_run_sampling_request(TrySamplingRequest {
            tool_inputs: Arc::clone(&tool_inputs),
            sess: Arc::clone(&sess),
            turn_context: Arc::clone(&turn_context),
            turn_store: Arc::clone(&turn_store),
            client_session,
            turn_metadata_header,
            turn_diff_tracker: Arc::clone(&turn_diff_tracker),
            prompt,
            prepared_tools_json,
            cancellation_token: cancellation_token.child_token(),
            assistant_message_display_id: assistant_message_display_id.clone(),
            assistant_message_projection_already_committed: checkpoint_canonical_assistant_message
                .is_some(),
        })
        .await
        {
            Ok(mut output) => {
                if output.canonical_assistant_message.is_none() {
                    output.canonical_assistant_message =
                        checkpoint_canonical_assistant_message.clone();
                }
                return Ok(output);
            }
            Err(SamplingAttemptError::Error(ProtocolErr::ContextWindowExceeded)) => {
                sess.set_total_tokens_full(&turn_context).await;
                return Err(ProtocolErr::ContextWindowExceeded);
            }
            Err(SamplingAttemptError::Error(ProtocolErr::UsageLimitReached(e))) => {
                let rate_limits = e.rate_limits.clone();
                if let Some(rate_limits) = rate_limits {
                    sess.update_rate_limits(&turn_context, *rate_limits).await;
                }
                return Err(ProtocolErr::UsageLimitReached(e));
            }
            Err(SamplingAttemptError::RecoverableCheckpoint {
                source,
                committed_item_count,
                canonical_assistant_message,
                reason,
            }) => {
                if let Some(status) = source.http_status_code() {
                    last_retry_status = Some(status);
                }
                if !retry_budget.try_consume() {
                    return Err(retry_budget_exceeded(last_retry_status));
                }
                // Consume the card ordinal together with the budget so `retry n
                // of N` shares one source (a transport switch still advances the
                // budget, so `n` can always reach `N` and `· last attempt`
                // remains reachable).
                attempt_ordinal = attempt_ordinal.saturating_add(1);
                retries = retries.saturating_add(1);
                if canonical_assistant_message.is_some() {
                    checkpoint_canonical_assistant_message = canonical_assistant_message;
                }
                let recovery = record_model_stream_recovery(
                    sess.as_ref(),
                    turn_context.as_ref(),
                    committed_item_count,
                    reason,
                )
                .await;
                checkpoint_recovery_context.clear();
                checkpoint_recovery_context.push(recovery.model_context_message());
                warn!(
                    retries,
                    committed_item_count,
                    error = %source,
                    "model stream disconnected after a durable output checkpoint; continuing from committed history"
                );
                if switch_retry_transport_if_ready(client_session, turn_context.as_ref(), retries) {
                    retries = 0;
                    continue;
                }
                if !client_session.fallback_transport_active() {
                    client_session.reset_websocket_session();
                    client_session.begin_request_transport();
                }
                let delay = retry_delay(&source, retries);
                let (retry_source, retry_after) = retry_source(&source);
                emit_retry_attempt(
                    sess.as_ref(),
                    turn_context.as_ref(),
                    attempt_ordinal,
                    delay,
                    retry_source,
                    retry_after,
                    retry_limit,
                )
                .await;
                client_session.approved_note_retry_backoff(retries, delay);
                wait_for_retry(&cancellation_token, delay).await?;
                continue;
            }
            Err(SamplingAttemptError::Error(err)) => err,
        };

        if !err.is_retryable() {
            return Err(err);
        }
        if let Some(status) = err.http_status_code() {
            last_retry_status = Some(status);
        }
        if !retry_budget.try_consume() {
            return Err(retry_budget_exceeded(last_retry_status));
        }
        attempt_ordinal = attempt_ordinal.saturating_add(1);
        retries = retries.saturating_add(1);
        if switch_retry_transport_if_ready(client_session, turn_context.as_ref(), retries) {
            retries = 0;
            continue;
        }
        if !client_session.fallback_transport_active() {
            client_session.reset_websocket_session();
            client_session.begin_request_transport();
        }
        let delay = retry_delay(&err, retries);
        warn!(
            retries,
            ?delay,
            error = %err,
            "retryable stream failure; rebuilding the request from durable history"
        );
        let (retry_source, retry_after) = retry_source(&err);
        emit_retry_attempt(
            sess.as_ref(),
            turn_context.as_ref(),
            attempt_ordinal,
            delay,
            retry_source,
            retry_after,
            retry_limit,
        )
        .await;
        client_session.approved_note_retry_backoff(retries, delay);
        wait_for_retry(&cancellation_token, delay).await?;
    }
}

fn switch_retry_transport_if_ready(
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    turn_context: &TurnContext,
    retries: u64,
) -> bool {
    (client_session.websocket_probe_active() || retries > 1)
        && client_session.try_switch_fallback_transport(
            turn_context.session_telemetry.clone(),
            turn_context.model_info.clone(),
        )
}

fn retry_delay(error: &ProtocolErr, retries: u64) -> std::time::Duration {
    match error {
        // A server-requested `Retry-After` is authoritative and is not clamped
        // to the local backoff cap; honoring it avoids retrying a rate-limited
        // provider earlier than it asked.
        ProtocolErr::Stream(_, Some(requested_delay)) => *requested_delay,
        _ => crate::util::capped_backoff(
            utils_backoff::DEFAULT_RETRY_BASE_DELAY,
            retries.min(8),
            utils_backoff::DEFAULT_RETRY_MAX_DELAY,
        ),
    }
}

/// Build and emit the typed retry projection right before the wait begins.
///
/// `attempt` is the 1-based ordinal of the upcoming retry. `limit` is the
/// configured retry cap (`None` = no retry limit). The client renders its retry
/// card purely from this fact and never infers attempt/limit itself.
async fn emit_retry_attempt(
    sess: &Session,
    turn_context: &TurnContext,
    attempt: u64,
    delay: std::time::Duration,
    source: RetryAttemptSource,
    retry_after: Option<std::time::Duration>,
    limit: Option<u64>,
) {
    let delay_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX);
    let now_ms = crate::turn_timing::now_unix_timestamp_ms();
    let next_attempt_at_ms = now_ms.saturating_add(i64::try_from(delay_ms).unwrap_or(i64::MAX));
    let event = RetryAttemptEvent {
        turn_id: turn_context.sub_id.clone(),
        attempt,
        delay_ms,
        next_attempt_at_ms,
        source,
        base_delay_ms: u64::try_from(
            utils_backoff::DEFAULT_RETRY_BASE_DELAY.as_millis(),
        )
        .unwrap_or(u64::MAX),
        max_delay_ms: u64::try_from(
            utils_backoff::DEFAULT_RETRY_MAX_DELAY.as_millis(),
        )
        .unwrap_or(u64::MAX),
        retry_after_ms: retry_after
            .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX)),
        limit,
    };
    sess.send_event(turn_context, EventMsg::RetryAttempt(event))
        .await;
}

/// Classify the retry wait for `error`: a server `Retry-After` vs local backoff.
fn retry_source(error: &ProtocolErr) -> (RetryAttemptSource, Option<std::time::Duration>) {
    match error {
        ProtocolErr::Stream(_, Some(requested_delay)) => {
            (RetryAttemptSource::RetryAfter, Some(*requested_delay))
        }
        _ => (RetryAttemptSource::Backoff, None),
    }
}

/// Terminal error once the per-turn retry budget is exhausted.
fn retry_budget_exceeded(status: Option<http::StatusCode>) -> ProtocolErr {
    ProtocolErr::RetryLimit(protocol::error::RetryLimitReachedError {
        status: status.unwrap_or(http::StatusCode::INTERNAL_SERVER_ERROR),
        request_id: None,
    })
}

/// Hard, non-resetting retry allowance for one logical request.
///
/// The per-loop `retries` counter is reset whenever a transport switch
/// succeeds, so it cannot terminate a loop that keeps switching transports.
/// This budget is only ever decremented and therefore always terminates.
///
/// `remaining: None` is the unlimited budget: `try_consume` always succeeds and
/// the loop can only end via a non-retryable error or caller cancellation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct RetryBudget {
    remaining: Option<u64>,
}

impl RetryBudget {
    pub(crate) fn new(limit: Option<u64>) -> Self {
        Self { remaining: limit }
    }

    /// Consume one retry. Returns `false` when the budget is exhausted.
    pub(crate) fn try_consume(&mut self) -> bool {
        match self.remaining.as_mut() {
            None => true,
            Some(remaining) => {
                if *remaining == 0 {
                    return false;
                }
                *remaining -= 1;
                true
            }
        }
    }
}

async fn wait_for_retry(
    cancellation_token: &CancellationToken,
    delay: std::time::Duration,
) -> ProtocolResult<()> {
    tokio::select! {
        _ = cancellation_token.cancelled() => Err(ProtocolErr::TurnAborted),
        _ = tokio::time::sleep(delay) => Ok(()),
    }
}

pub(crate) fn unsupported_hosted_web_search_error(turn_context: &TurnContext) -> Option<ProtocolErr> {
    turn_context
        .tools_config
        .unsupported_hosted_web_search_mode
        .map(|mode| {
            ProtocolErr::UnsupportedOperation(format!(
                "hosted web_search mode `{mode}` is unavailable for the active model provider"
            ))
        })
}

#[expect(
    clippy::await_holding_invalid_type,
    reason = "tool router construction reads through the session-owned manager guard"
)]
pub(crate) async fn built_tools(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    session_capability: std::sync::Weak<dyn thread_service_api::ThreadContextCapability>,
    input: &[ResponseItem],
    explicitly_enabled_connectors: &HashSet<String>,
    skills_outcome: Option<&SkillLoadOutcome>,
    precomputed_skill_name_counts_lower: Option<&HashMap<String, usize>>,
    cancellation_token: &CancellationToken,
) -> ProtocolResult<TurnToolInputs> {
    let mcp_connection_manager = sess.services.mcp_connection_manager.read().await;
    let has_mcp_servers = mcp_connection_manager.has_servers();
    let all_mcp_tools = mcp_connection_manager
        .list_all_tools()
        .or_cancel(cancellation_token)
        .await
        .map_err(|_| ProtocolErr::TurnAborted)?;
    drop(mcp_connection_manager);
    let mut effective_explicitly_enabled_connectors = explicitly_enabled_connectors.clone();
    effective_explicitly_enabled_connectors.extend(sess.get_connector_selection().await);

    let apps_enabled = turn_context.apps_enabled();
    let accessible_connectors = apps_enabled.then(|| {
        sess.services
            .mcp_service
            .list_accessible_connectors(&all_mcp_tools, &turn_context.config)
    });
    let connectors = if apps_enabled {
        Some(
            sess.services
                .mcp_service
                .list_available_connectors(
                    sess.services.plugins_manager.as_ref(),
                    &all_mcp_tools,
                    &turn_context.config,
                )
                .await,
        )
    } else {
        None
    };
    let discoverable_tools = if apps_enabled && turn_context.tools_config.tool_suggest {
        if let Some(accessible_connectors) = accessible_connectors.as_ref() {
            match sess
                .services
                .mcp_service
                .list_discoverable_tools(
                    turn_context.as_ref(),
                    sess.services.plugins_manager.as_ref(),
                    accessible_connectors.as_slice(),
                    &turn_context.config,
                    turn_context.app_server_client_name.as_deref(),
                    turn_context.tools_config.tool_suggest,
                    apps_enabled,
                )
                .await
            {
                Ok(discoverable_tools) if discoverable_tools.is_empty() => None,
                Ok(discoverable_tools) => Some(discoverable_tools),
                Err(err) => {
                    warn!("failed to load discoverable tool suggestions: {err:#}");
                    None
                }
            }
        } else {
            None
        }
    } else {
        None
    };

    let explicitly_enabled = if let Some(connectors) = connectors.as_ref() {
        let skill_name_counts_lower =
            borrow_or_build_skill_name_counts_lower(precomputed_skill_name_counts_lower, || {
                skills_outcome.map_or_else(HashMap::new, |outcome| {
                    build_skill_name_counts(&outcome.skills, &outcome.disabled_paths).1
                })
            });

        let user_messages = collect_user_messages(input);
        let user_message_refs = user_messages
            .iter()
            .map(std::convert::AsRef::as_ref)
            .collect::<Vec<_>>();
        filter_connectors_for_user_messages(
            connectors,
            &user_message_refs,
            &effective_explicitly_enabled_connectors,
            skill_name_counts_lower.as_ref(),
        )
    } else {
        Vec::new()
    };
    let mcp_tool_exposure = sess.services.mcp_service.build_tool_exposure(
        &all_mcp_tools,
        connectors.as_deref(),
        explicitly_enabled.as_slice(),
        &turn_context.config,
        &turn_context.tools_config,
    );
    // Promote deferred servers the model has already loaded. A server counts as
    // loaded only when this history has a `ToolSearchCall{server}` *and* the
    // matching `ToolSearchOutput` for the same `call_id` (see
    // `loaded_deferred_servers`). Promoted tools become direct for this turn so
    // the model can call them: under code mode they are documented inside
    // `exec`; without code mode they are top-level JSON Schema functions.
    //
    // The load is derived from context (the tool_search call/output pair), so
    // compaction drops the pair and the tools disappear again — no session
    // state and no explicit unload are needed.
    let loaded_servers = loaded_deferred_servers(input);
    let mut direct_tools = mcp_tool_exposure.direct_tools;
    let mut deferred_mcp_tools = mcp_tool_exposure.deferred_tools.unwrap_or_default();
    if !loaded_servers.is_empty() {
        let (promoted, remaining): (Vec<_>, Vec<_>) = deferred_mcp_tools
            .into_iter()
            .partition(|tool| loaded_servers.contains(tool.server_name.as_str()));
        direct_tools.extend(promoted);
        deferred_mcp_tools = remaining;
    }
    let mcp_tools = has_mcp_servers.then_some(direct_tools);
    let default_agent_type_description =
        agent_roles::spawn_tool_spec::build(&turn_context.config.agent_roles);
    Ok(TurnToolInputs {
        session_capability,
        mcp_tools: mcp_tools.unwrap_or_default(),
        deferred_mcp_tools,
        discoverable_tools: discoverable_tools.unwrap_or_default(),
        default_agent_type_description,
        expose_model_visible_tools: true,
    })
}

fn borrow_or_build_skill_name_counts_lower(
    precomputed: Option<&HashMap<String, usize>>,
    build: impl FnOnce() -> HashMap<String, usize>,
) -> Cow<'_, HashMap<String, usize>> {
    precomputed.map_or_else(|| Cow::Owned(build()), Cow::Borrowed)
}

pub(crate) struct TurnToolInputs {
    pub(crate) session_capability: std::sync::Weak<dyn thread_service_api::ThreadContextCapability>,
    pub(crate) mcp_tools: Vec<mcp_types::ToolInfo>,
    pub(crate) deferred_mcp_tools: Vec<mcp_types::ToolInfo>,
    pub(crate) discoverable_tools: Vec<tool_service_api::DiscoverableTool>,
    pub(crate) default_agent_type_description: String,
    pub(crate) expose_model_visible_tools: bool,
}

/// Deferred MCP servers the model has already loaded in this history.
///
/// A server is loaded only when a `ToolSearchCall` whose arguments carry
/// `server: Some(s)` has a matching `ToolSearchOutput` for the *same* `call_id`.
/// Both halves are required: a call without its output (in-flight or dropped)
/// and an output without its call (orphan) do not count. This is intentionally
/// strict so a half-written or pruned pair never silently exposes tools.
///
/// Because this is derived purely from history items, compaction (which drops
/// the pair) automatically unloads the server — no session state or explicit
/// unload is needed.
fn loaded_deferred_servers(items: &[ResponseItem]) -> std::collections::HashSet<String> {
    use std::collections::{HashMap, HashSet};

    let mut loaded = HashSet::new();
    if items.is_empty() {
        return loaded;
    }

    // Map each tool_search call id to the server it asked to load.
    let mut call_servers: HashMap<&str, &str> = HashMap::new();
    // Call ids that have a corresponding tool_search output.
    let mut output_call_ids: HashSet<&str> = HashSet::new();
    for item in items {
        match item {
            ResponseItem::ToolSearchCall {
                call_id: Some(call_id),
                arguments,
                ..
            } => {
                if let Some(server) = arguments
                    .get("server")
                    .and_then(serde_json::Value::as_str)
                    .map(str::trim)
                    .filter(|server| !server.is_empty())
                {
                    call_servers.insert(call_id.as_str(), server);
                }
            }
            ResponseItem::ToolSearchOutput {
                call_id: Some(call_id),
                ..
            } => {
                output_call_ids.insert(call_id.as_str());
            }
            _ => {}
        }
    }

    for (call_id, server) in call_servers {
        if output_call_ids.contains(call_id) {
            loaded.insert(server.to_string());
        }
    }
    loaded
}

pub(crate) fn tool_service_request<'a>(
    sess: &'a Arc<Session>,
    turn_context: &'a Arc<TurnContext>,
    tool_inputs: &'a TurnToolInputs,
) -> tool_service_api::ToolSpecRequest<'a> {
    tool_service_api::ToolSpecRequest {
        config: &turn_context.tools_config,
        current_agent_path: Some(sess.current_agent_path_for_turn(turn_context)),
        session_capability: tool_inputs.session_capability.clone(),
        session: Arc::clone(sess) as Arc<dyn thread_service_api::ThreadContextCapability>,
        approval_session: Arc::clone(sess)
            as Arc<dyn approval_service_api::ApprovalSessionCapability>,
        session_command_state: Arc::clone(&sess.services.command_service_state)
            as Arc<dyn command_service_api::CommandServiceSessionState>,
        session_command_interaction: Arc::clone(sess)
            as Arc<dyn command_service_api::SessionCommandInteractionCaller>,
        turn: Arc::clone(turn_context) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
        params: ToolServiceParams {
            mcp_tools: Some(tool_inputs.mcp_tools.as_slice()),
            deferred_mcp_tools: Some(tool_inputs.deferred_mcp_tools.as_slice()),
            discoverable_tools: Some(tool_inputs.discoverable_tools.as_slice()),
            extension_tools: Some(ExtensionToolBuildParams {
                tool_contributors: sess.services.extensions.tool_contributors(),
                session_store: &sess.services.session_extension_data,
                thread_store: &sess.services.thread_extension_data,
            }),
            dynamic_tools: turn_context.dynamic_tools.as_slice(),
            default_agent_type_description: &tool_inputs.default_agent_type_description,
        },
    }
}

pub(crate) fn model_visible_tool_specs(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    tool_inputs: &TurnToolInputs,
) -> Vec<tool_service_api::ToolSpec> {
    if !tool_inputs.expose_model_visible_tools {
        return Vec::new();
    }
    let specs = sess
        .services
        .tool_service
        .model_visible_specs(tool_service_request(sess, turn_context, tool_inputs));
    filter_provider_tool_specs(
        specs,
        turn_context.prepared_model_provider_request.capabilities,
    )
}

fn filter_provider_tool_specs(
    mut specs: Vec<tool_service_api::ToolSpec>,
    capabilities: model_service_api::ProviderCapabilities,
) -> Vec<tool_service_api::ToolSpec> {
    if capabilities.freeform_exec_tool {
        return specs;
    }
    specs.retain(|spec| {
        !matches!(
            spec,
            tool_service_api::ToolSpec::Freeform(tool)
                if tool.name == code_mode_api::PUBLIC_TOOL_NAME
        )
    });
    specs
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn dispatch_tool_call(
    tool_service: Arc<crate::ToolServiceApi>,
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    tool_inputs: Arc<TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    call: tool_service_api::ToolCall,
    display_item_id: String,
    source: tool_service_api::ToolCallSource,
    attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    cancellation_token: CancellationToken,
) -> Result<tool_service_api::ToolCallOutcome, FunctionCallError> {
    let code_mode_host_result = (|| {
        Ok::<_, FunctionCallError>(if call.tool_name.namespace.is_none()
        && call.tool_name.name == code_mode_api::PUBLIC_TOOL_NAME
    {
        let max_output_tokens = match &call.payload {
            tool_service_api::ToolPayload::Custom { input } =>
                code_mode_api::parse_exec_source(input)
                    .map_err(FunctionCallError::RespondToModel)?.max_output_tokens,
            _ => None,
        };
        Some(crate::code_mode_cell_host::CellHost::new(
            &sess,
            Arc::clone(&turn_context),
            call.call_id.clone(),
            Arc::clone(&tool_inputs),
            Arc::clone(&tracker),
            Arc::clone(&attempt_context),
            max_output_tokens,
        )?)
    } else {
        None
    })
    })();
    let code_mode_host = match code_mode_host_result {
        Ok(host) => host,
        Err(error) => {
            // These rejects belong to the caller, before ToolService receives
            // the call. Preserve that boundary and the original error.
            let mut display = protocol::protocol::BuiltinToolCallDisplayEvent {
                thread_id: sess.conversation_id,
                turn_id: turn_context.sub_id.clone(),
                id: display_item_id,
                tool: call.tool_name.to_string(),
                arguments: serde_json::json!({
                    "input": call.payload.log_payload().chars().take(4096).collect::<String>(),
                }),
                status: protocol::protocol::BuiltinToolCallStatus::InProgress,
                output: None,
                lifecycle_at_ms: chrono::Utc::now().timestamp_millis(),
            };
            sess.send_event(&turn_context, EventMsg::BuiltinToolCallStarted(display.clone())).await;
            display.status = protocol::protocol::BuiltinToolCallStatus::Failed;
            display.output = Some(serde_json::json!({
                "error": error.to_string().chars().take(4096).collect::<String>(),
            }));
            display.lifecycle_at_ms = chrono::Utc::now().timestamp_millis();
            sess.send_event(&turn_context, EventMsg::BuiltinToolCallCompleted(display)).await;
            return Err(error);
        }
    };
    dispatch_traced_tool(&sess, &tool_service, tool_service_api::ToolDispatchRequest {
            tool: tool_service_request(&sess, &turn_context, &tool_inputs),
            attempt_context,
            cancellation_token,
            tracker,
            call,
            display_item_id,
            source,
            code_mode_host,
        }).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn dispatch_bound_tool_call(
    tool_service: Arc<crate::ToolServiceApi>,
    sess: Arc<Session>,
    authority: Arc<TurnContext>,
    tool_inputs: Arc<TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    call: tool_service_api::ToolCall,
    display_item_id: String,
    source: tool_service_api::ToolCallSource,
    attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    cancellation_token: CancellationToken,
    bound_turn: Arc<dyn thread_service_api::ThreadRuntimeCapability>,
) -> Result<tool_service_api::ToolCallOutcome, FunctionCallError> {
    let mut tool = tool_service_request(&sess, &authority, &tool_inputs);
    tool.turn = bound_turn;
    dispatch_traced_tool(&sess, &tool_service, tool_service_api::ToolDispatchRequest {
        tool,
        attempt_context,
        cancellation_token,
        tracker,
        call,
        display_item_id,
        source,
        code_mode_host: None,
    }).await
}

async fn dispatch_traced_tool(
    session: &Session,
    service: &Arc<crate::ToolServiceApi>,
    request: tool_service_api::ToolDispatchRequest<'_>,
) -> Result<tool_service_api::ToolCallOutcome, FunctionCallError> {
    use thread_service_api::ToolSessionDispatchTrace;
    let trace = crate::tool_dispatch_trace::ToolDispatchTrace::start_parts(
        session.conversation_id,
        request.tool.turn.rollout_turn_id(),
        &request.call.call_id,
        &request.call.tool_name,
        &request.source,
        &request.call.payload,
        // The concrete session owns trace persistence; the bound turn only
        // supplies execution identity, leaving the cell requester untouched.
        session.services.rollout_thread_trace.clone(),
    );
    let terminal_call = trace.is_enabled().then(|| request.call.clone());
    let result = service.dispatch_tool(request).await;
    match &result {
        Ok(tool_service_api::ToolCallOutcome::ReturnToModel(output)) =>
            trace.record_completed(&output.call_id, &output.payload, output.result.as_ref()),
        Ok(tool_service_api::ToolCallOutcome::FinishTurn) => {
            if let Some(call) = terminal_call { trace.record_finished(call); }
        }
        Err(error) => trace.record_failed(error),
    }
    result
}

pub(crate) async fn handle_tool_call(
    tool_service: Arc<crate::ToolServiceApi>,
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    tool_inputs: Arc<TurnToolInputs>,
    tracker: SharedTurnDiffTracker,
    call: tool_service_api::ToolCall,
    display_item_id: String,
    attempt_context: model_service_api::SharedModelAttemptInvocationContext,
    cancellation_token: CancellationToken,
) -> Result<crate::stream_events_utils::InFlightToolResult, ProtocolErr> {
    let error_call = call.clone();
    match dispatch_tool_call(
        tool_service,
        sess,
        turn_context,
        tool_inputs,
        tracker,
        call,
        display_item_id,
        tool_service_api::ToolCallSource::Direct,
        attempt_context,
        cancellation_token,
    )
    .await
    {
        Ok(tool_service_api::ToolCallOutcome::ReturnToModel(response)) => {
            let item = response.into_response().into();
            Ok(if error_call.tool_name.namespace.is_none()
                && error_call.tool_name.name == code_mode_api::PUBLIC_TOOL_NAME
            {
                crate::stream_events_utils::InFlightToolResult::ExecInitialOutput(item)
            } else {
                crate::stream_events_utils::InFlightToolResult::ReturnToModel(item)
            })
        }
        Ok(tool_service_api::ToolCallOutcome::FinishTurn) => {
            Ok(crate::stream_events_utils::InFlightToolResult::FinishTurn(
                terminal_tool_completion_response(error_call).into(),
            ))
        }
        Err(FunctionCallError::AmbiguousToolExecution(reason)) => {
            Err(ProtocolErr::AmbiguousToolExecution {
                call_id: error_call.call_id,
                reason,
            })
        }
        Err(FunctionCallError::Fatal(message)) => Err(ProtocolErr::Fatal(message)),
        Err(other) => Ok(
            crate::stream_events_utils::InFlightToolResult::ReturnToModel(failure_response(
                error_call, other,
            )),
        ),
    }
}

fn failure_response(call: tool_service_api::ToolCall, err: FunctionCallError) -> ResponseItem {
    let message = err.to_string();
    match call.payload {
        tool_service_api::ToolPayload::ToolSearch { .. } => ResponseItem::ToolSearchOutput {
            call_id: Some(call.call_id),
            status: "completed".to_string(),
            execution: "client".to_string(),
            tools: Vec::new(),
        },
        tool_service_api::ToolPayload::Custom { .. } => ResponseItem::CustomToolCallOutput {
            call_id: call.call_id,
            name: None,
            output: protocol::models::FunctionCallOutputPayload {
                body: protocol::models::FunctionCallOutputBody::Text(message),
                success: Some(false),
            },
        },
        _ => ResponseItem::FunctionCallOutput {
            call_id: call.call_id,
            output: protocol::models::FunctionCallOutputPayload {
                body: protocol::models::FunctionCallOutputBody::Text(message),
                success: Some(false),
            },
        },
    }
}

pub(crate) fn terminal_tool_completion_response(call: tool_service_api::ToolCall) -> protocol::models::ResponseInputItem {
    let output = protocol::models::FunctionCallOutputPayload {
        body: protocol::models::FunctionCallOutputBody::Text(
            "Terminal tool completed and ended the model turn.".to_string(),
        ),
        success: Some(true),
    };
    match call.payload {
        tool_service_api::ToolPayload::ToolSearch { .. } => protocol::models::ResponseInputItem::ToolSearchOutput {
            call_id: call.call_id,
            status: "completed".to_string(),
            execution: "client".to_string(),
            tools: Vec::new(),
        },
        tool_service_api::ToolPayload::Custom { .. } => protocol::models::ResponseInputItem::CustomToolCallOutput {
            call_id: call.call_id,
            name: None,
            output,
        },
        _ => protocol::models::ResponseInputItem::FunctionCallOutput {
            call_id: call.call_id,
            output,
        },
    }
}

pub(crate) fn map_model_response_event(
    event: model_service_api::ModelResponseEvent,
) -> ResponseEvent {
    match event {
        model_service_api::ModelResponseEvent::Created => ResponseEvent::Created,
        model_service_api::ModelResponseEvent::ItemDone { item } => {
            ResponseEvent::OutputItemDone(item)
        }
        model_service_api::ModelResponseEvent::ItemAdded { item } => {
            ResponseEvent::OutputItemAdded(item)
        }
        model_service_api::ModelResponseEvent::ServerModel { model } => {
            ResponseEvent::ServerModel(model)
        }
        model_service_api::ModelResponseEvent::ModelVerifications { verifications } => {
            ResponseEvent::ModelVerifications(verifications)
        }
        model_service_api::ModelResponseEvent::ServerReasoningIncluded { included } => {
            ResponseEvent::ServerReasoningIncluded(included)
        }
        model_service_api::ModelResponseEvent::Completed {
            response_id,
            token_usage,
            source_usage,
            end_turn,
        } => ResponseEvent::Completed {
            response_id,
            token_usage,
            source_usage,
            end_turn,
        },
        model_service_api::ModelResponseEvent::OutputTextDelta { delta } => {
            ResponseEvent::OutputTextDelta { delta, item_id: None }
        }
        model_service_api::ModelResponseEvent::ToolCallInputDelta {
            item_id,
            call_id,
            delta,
        } => ResponseEvent::ToolCallInputDelta {
            item_id,
            call_id,
            delta,
        },
        model_service_api::ModelResponseEvent::ReasoningSummaryDelta {
            delta,
            summary_index,
        } => ResponseEvent::ReasoningSummaryDelta {
            delta,
            summary_index,
        },
        model_service_api::ModelResponseEvent::ReasoningContentDelta {
            delta,
            content_index,
        } => ResponseEvent::ReasoningContentDelta {
            delta,
            content_index,
        },
        model_service_api::ModelResponseEvent::ReasoningSummaryPartAdded { summary_index } => {
            ResponseEvent::ReasoningSummaryPartAdded { summary_index }
        }
        model_service_api::ModelResponseEvent::RateLimits { snapshot } => {
            ResponseEvent::RateLimits(snapshot)
        }
        model_service_api::ModelResponseEvent::ModelsEtag { etag } => {
            ResponseEvent::ModelsEtag(etag)
        }
    }
}

#[derive(Debug)]
pub(crate) struct SamplingRequestResult {
    pub(crate) needs_follow_up: bool,
    pub(crate) last_agent_message: Option<String>,
    pub(crate) finish_turn: bool,
    pub(crate) canonical_assistant_message: Option<String>,
}

pub(crate) struct SamplingRequest<'a> {
    pub(crate) tool_inputs_override: Option<Arc<TurnToolInputs>>,
    pub(crate) sess: Arc<Session>,
    pub(crate) turn_context: Arc<TurnContext>,
    pub(crate) turn_store: Arc<extension_api::ExtensionData>,
    pub(crate) turn_diff_tracker: SharedTurnDiffTracker,
    pub(crate) client_session: &'a mut dyn model_service_api::ModelTurnClientApi,
    pub(crate) turn_metadata_header: Option<&'a str>,
    pub(crate) input: Vec<ResponseItem>,
    pub(crate) explicitly_enabled_connectors: &'a HashSet<String>,
    pub(crate) skills_outcome: Option<&'a SkillLoadOutcome>,
    pub(crate) cancellation_token: CancellationToken,
    pub(crate) assistant_message_display_id: Option<String>,
}

struct TrySamplingRequest<'a> {
    tool_inputs: Arc<TurnToolInputs>,
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    turn_store: Arc<extension_api::ExtensionData>,
    client_session: &'a mut dyn model_service_api::ModelTurnClientApi,
    turn_metadata_header: Option<&'a str>,
    turn_diff_tracker: SharedTurnDiffTracker,
    prompt: Prompt,
    prepared_tools_json: Vec<serde_json::Value>,
    cancellation_token: CancellationToken,
    assistant_message_display_id: Option<String>,
    assistant_message_projection_already_committed: bool,
}

enum SamplingAttemptError {
    Error(ProtocolErr),
    RecoverableCheckpoint {
        source: ProtocolErr,
        committed_item_count: usize,
        canonical_assistant_message: Option<String>,
        reason: ModelStreamRecoveryReason,
    },
}

impl From<ProtocolErr> for SamplingAttemptError {
    fn from(value: ProtocolErr) -> Self {
        Self::Error(value)
    }
}

async fn retract_provisional_items(
    sess: &Session,
    turn_context: &TurnContext,
    provisional_item_ids: &HashSet<String>,
) -> ProtocolResult<()> {
    if provisional_item_ids.is_empty() {
        return Ok(());
    }
    let mut item_ids = provisional_item_ids.iter().cloned().collect::<Vec<_>>();
    item_ids.sort();
    sess.retract_items_durable(turn_context, item_ids, /*require_persistence*/ true)
        .await
}

async fn record_model_stream_recovery(
    sess: &Session,
    turn_context: &TurnContext,
    committed_item_count: usize,
    reason: ModelStreamRecoveryReason,
) -> ModelStreamRecoveryEvent {
    let occurred_at_ms = crate::turn_timing::now_unix_timestamp_ms();
    let recovery_id = format!("model-stream-recovery-{}", uuid::Uuid::new_v4());
    let recovery = ModelStreamRecoveryEvent {
        thread_id: sess.conversation_id,
        turn_id: turn_context.sub_id.clone(),
        recovery_id,
        committed_item_count,
        reason,
        occurred_at_ms,
    };
    sess.send_event(
        turn_context,
        EventMsg::ModelStreamRecovery(recovery.clone()),
    )
    .await;
    recovery
}

async fn emit_plan_mode_stream_actions(
    sess: &Session,
    turn_context: &TurnContext,
    actions: Vec<PlanModeStreamAction>,
    provisional_item_ids: &mut HashSet<String>,
    first_visible_text: &mut bool,
) {
    for action in actions {
        match action {
            PlanModeStreamAction::TurnItemStarted(item) => {
                model_service::trace_first_visible_item(&sess.conversation_id, &turn_context.sub_id, &item, first_visible_text);
                provisional_item_ids.insert(item.id());
                sess.emit_turn_item_started(turn_context, &item).await;
            }
            PlanModeStreamAction::TurnItemCompleted(item) => {
                model_service::trace_first_visible_item(&sess.conversation_id, &turn_context.sub_id, &item, first_visible_text);
                sess.emit_turn_item_completed(turn_context, item).await;
            }
            PlanModeStreamAction::AgentMessageDelta { item_id, delta } => {
                if !delta.is_empty() {
                    model_service::trace_first_visible_text(&sess.conversation_id, &turn_context.sub_id, &item_id, first_visible_text);
                }
                provisional_item_ids.insert(item_id.clone());
                let event = AgentMessageContentDeltaEvent {
                    thread_id: sess.conversation_id.to_string(),
                    turn_id: turn_context.sub_id.clone(),
                    item_id,
                    delta,
                };
                sess.send_event(turn_context, EventMsg::AgentMessageContentDelta(event))
                    .await;
            }
            PlanModeStreamAction::PlanDelta { item_id, delta } => {
                if !delta.is_empty() {
                    model_service::trace_first_visible_text(&sess.conversation_id, &turn_context.sub_id, &item_id, first_visible_text);
                }
                provisional_item_ids.insert(item_id.clone());
                let event = PlanDeltaEvent {
                    thread_id: sess.conversation_id.to_string(),
                    turn_id: turn_context.sub_id.clone(),
                    item_id,
                    delta,
                };
                sess.send_event(turn_context, EventMsg::PlanDelta(event))
                    .await;
            }
        }
    }
}

async fn emit_streamed_assistant_text_delta(
    sess: &Session,
    turn_context: &TurnContext,
    plan_mode_state: Option<&mut PlanModeStreamState>,
    item_id: &str,
    parsed: ParsedAssistantTextDelta,
    provisional_item_ids: &mut HashSet<String>,
    first_visible_text: &mut bool,
) {
    if parsed.is_empty() {
        return;
    }
    if !parsed.citations.is_empty() {
        // Citation extraction is intentionally local for now; we strip citations from display text
        // but do not yet surface them in protocol events.
        let _citations = parsed.citations;
    }
    if let Some(state) = plan_mode_state {
        if !parsed.plan_segments.is_empty() {
            let actions = state.handle_segments(item_id, parsed.plan_segments);
            emit_plan_mode_stream_actions(sess, turn_context, actions, provisional_item_ids, first_visible_text).await;
        }
        return;
    }
    if parsed.visible_text.is_empty() {
        return;
    }
    provisional_item_ids.insert(item_id.to_string());
    model_service::trace_first_visible_text(&sess.conversation_id, &turn_context.sub_id, item_id, first_visible_text);
    let event = AgentMessageContentDeltaEvent {
        thread_id: sess.conversation_id.to_string(),
        turn_id: turn_context.sub_id.clone(),
        item_id: item_id.to_string(),
        delta: parsed.visible_text,
    };
    sess.send_event(turn_context, EventMsg::AgentMessageContentDelta(event))
        .await;
}

/// Flush buffered assistant text parser state when an assistant message item ends.
async fn flush_assistant_text_segments_for_item(
    sess: &Session,
    turn_context: &TurnContext,
    plan_mode_state: Option<&mut PlanModeStreamState>,
    parsers: &mut AssistantMessageStreamParsers,
    item_id: &str,
    provisional_item_ids: &mut HashSet<String>,
    first_visible_text: &mut bool,
) {
    let parsed = parsers.finish_item(item_id);
    emit_streamed_assistant_text_delta(
        sess,
        turn_context,
        plan_mode_state,
        item_id,
        parsed,
        provisional_item_ids,
        first_visible_text,
    )
    .await;
}

/// Handle a completed assistant response item in plan mode, returning true if handled.
async fn handle_assistant_item_done_in_plan_mode(
    sess: &Session,
    turn_context: &TurnContext,
    turn_store: &extension_api::ExtensionData,
    item: &ResponseItem,
    state: &mut PlanModeStreamState,
    previously_active_item: Option<&TurnItem>,
    last_agent_message: &mut Option<String>,
    sampling_attempt_id: &str,
    assistant_message_display_id: Option<&str>,
    suppress_assistant_message_display: bool,
    compact_summary_display_usable: bool,
    provisional_item_ids: &mut HashSet<String>,
    first_visible_text: &mut bool,
) -> ProtocolResult<bool> {
    if let ResponseItem::Message { role, .. } = item
        && role == "assistant"
    {
        let mut finalized_facts = None;
        let mut finalized_turn_items = Vec::new();
        if let Some(finalized) = finalize_non_tool_response_items(
            sess,
            turn_context,
            TurnItemContributorPolicy::Run(turn_store),
            item,
            /*plan_mode*/ true,
        )
        .await
        {
            finalized_facts = Some(finalized.facts.clone());
            finalized_turn_items = finalized.turn_items;
        }
        record_completed_response_item_with_finalized_facts(
            sess,
            turn_context,
            item,
            finalized_facts.as_ref(),
            /*require_persistence*/ false,
        )
        .await?;

        if !suppress_assistant_message_display {
            let actions = state.complete_plan_from_message(item);
            emit_plan_mode_stream_actions(sess, turn_context, actions, provisional_item_ids, first_visible_text).await;
        }

        for (index, mut turn_item) in finalized_turn_items.into_iter().enumerate() {
            if suppress_assistant_message_display && matches!(turn_item, TurnItem::AgentMessage(_))
            {
                continue;
            }
            if !compact_summary_display_usable && matches!(turn_item, TurnItem::AgentMessage(_)) {
                crate::stream_events_utils::replace_compact_summary_display_text(&mut turn_item);
            }
            project_model_stream_item_display_id(&mut turn_item, sampling_attempt_id);
            project_assistant_message_display_id(&mut turn_item, assistant_message_display_id);
            let previous = if index == 0
                && let Some(active) = previously_active_item
                && active.id() == turn_item.id()
                && std::mem::discriminant(active) == std::mem::discriminant(&turn_item)
            {
                Some(active)
            } else {
                None
            };
            let actions = state.complete_turn_item(turn_item, previous);
            emit_plan_mode_stream_actions(sess, turn_context, actions, provisional_item_ids, first_visible_text).await;
        }
        let final_last_agent_message = finalized_facts
            .as_ref()
            .and_then(|facts| facts.last_agent_message.clone());
        if let Some(agent_message) = final_last_agent_message {
            *last_agent_message = Some(agent_message);
        }
        return Ok(true);
    }
    Ok(false)
}

fn response_item_is_projectable_assistant_message(item: &ResponseItem) -> bool {
    matches!(
        item,
        ResponseItem::Message { role, phase, .. }
            if role == "assistant" && !matches!(phase, Some(MessagePhase::Commentary))
    )
}

fn response_item_checkpoint_ids(item: &ResponseItem) -> Vec<String> {
    match item {
        ResponseItem::Message { id, .. }
        | ResponseItem::LocalShellCall { id, .. }
        | ResponseItem::WebSearchCall { id, .. } => id.iter().cloned().collect(),
        ResponseItem::FunctionCall { id, call_id, .. }
        | ResponseItem::CustomToolCall { id, call_id, .. } => {
            let mut ids = id.iter().cloned().collect::<Vec<_>>();
            ids.push(call_id.clone());
            ids
        }
        ResponseItem::ToolSearchCall { id, call_id, .. } => {
            id.iter().chain(call_id.iter()).cloned().collect()
        }
        ResponseItem::Reasoning { id, .. } | ResponseItem::ImageGenerationCall { id, .. } => {
            vec![id.clone()]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
async fn drain_in_flight(
    in_flight: &mut FuturesOrdered<InFlightFuture<'static>>,
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
) -> ProtocolResult<bool> {
    let mut completed = Vec::new();
    collect_in_flight(in_flight, &mut completed).await;
    process_collected_tool_results(&mut completed, sess.as_ref(), turn_context.as_ref()).await
}

async fn collect_in_flight(
    in_flight: &mut FuturesOrdered<InFlightFuture<'static>>,
    completed: &mut Vec<ProtocolResult<crate::stream_events_utils::InFlightToolResult>>,
) {
    while let Some(res) = in_flight.next().await {
        completed.push(res);
    }
}

async fn process_collected_tool_results(
    completed: &mut Vec<ProtocolResult<crate::stream_events_utils::InFlightToolResult>>,
    sess: &Session,
    turn_context: &TurnContext,
) -> ProtocolResult<bool> {
    let mut finish_turn = false;
    let mut first_error = None;
    for result in completed.drain(..) {
        match process_in_flight_result(result, sess, turn_context).await {
            Ok(result_finishes_turn) => finish_turn |= result_finishes_turn,
            Err(err) if first_error.is_none() => first_error = Some(err),
            Err(_) => {}
        }
    }
    if let Some(err) = first_error {
        Err(err)
    } else {
        Ok(finish_turn)
    }
}

async fn process_in_flight_result(
    result: ProtocolResult<crate::stream_events_utils::InFlightToolResult>,
    sess: &Session,
    turn_context: &TurnContext,
) -> ProtocolResult<bool> {
    match result {
        Ok(crate::stream_events_utils::InFlightToolResult::ExecInitialOutput(response_item)) => {
            sess.commit_code_mode_initial_output(turn_context.self_arc(), response_item).await?;
            Ok(false)
        }
        Ok(crate::stream_events_utils::InFlightToolResult::ReturnToModel(response_item)) => {
            record_durable_tool_output(response_item, sess, turn_context).await?;
            Ok(false)
        }
        Ok(crate::stream_events_utils::InFlightToolResult::FinishTurn(response_item)) => {
            record_durable_tool_output(response_item, sess, turn_context).await?;
            Ok(true)
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
pub(crate) async fn process_tool_result_for_test(
    result: ProtocolResult<crate::stream_events_utils::InFlightToolResult>,
    sess: &Session,
    turn_context: &TurnContext,
) -> ProtocolResult<bool> {
    process_in_flight_result(result, sess, turn_context).await
}

#[cfg(test)]
pub(super) async fn record_code_mode_initial_output_for_test(
    response_item: ResponseItem,
    sess: &Session,
    turn_context: &TurnContext,
) -> ProtocolResult<()> {
    sess.commit_code_mode_initial_output(turn_context.self_arc(), response_item).await
}

pub(super) async fn record_durable_tool_output(
    mut response_item: ResponseItem,
    sess: &Session,
    turn_context: &TurnContext,
) -> ProtocolResult<()> {
    crate::tool_image_input::admit_tool_images(&mut response_item);
    let call_id = match &response_item {
        ResponseItem::FunctionCallOutput { call_id, .. }
        | ResponseItem::CustomToolCallOutput { call_id, .. } => call_id.clone(),
        ResponseItem::ToolSearchOutput {
            call_id: Some(call_id),
            ..
        } => call_id.clone(),
        ResponseItem::ToolSearchOutput { call_id: None, .. } => {
            return Err(ProtocolErr::AmbiguousToolExecution {
                call_id: "<missing-tool-search-call-id>".to_string(),
                reason: "tool search completed without a call ID, so its durable output cannot be correlated"
                    .to_string(),
            });
        }
        _ => {
            return Err(ProtocolErr::AmbiguousToolExecution {
                call_id: "<unknown-tool-call>".to_string(),
                reason: "tool completed with an unsupported output variant".to_string(),
            });
        }
    };
    let durable_result = sess.record_conversation_items_durable(
        turn_context,
        std::slice::from_ref(&response_item),
        /*require_persistence*/ true,
    )
    .await;
    if let Err(error) = durable_result {
        // The script has already run. Settle its live work; never convert this
        // uncertain checkpoint into a retry of the tool call.
        let settled = sess.services.code_mode_service
            .cancel_origin(&turn_context.sub_id, &call_id).await;
        return Err(ProtocolErr::AmbiguousToolExecution {
            call_id,
            reason: format!(
                "tool completed but its output could not be durably recorded: {error}; exec settlement: {settled:?}"
            ),
        });
    }
    sess.services.code_mode_service
        .publish_ready_for_origin(&turn_context.sub_id, &call_id)
        .await
        .map_err(|error| ProtocolErr::AmbiguousToolExecution {
            call_id: call_id.clone(),
            reason: format!("tool output is durable but exec delivery could not be released: {error}"),
        })?;
    mark_thread_memory_mode_polluted_if_external_context(sess, turn_context, &response_item).await;
    Ok(())
}

#[instrument(level = "trace",
    skip_all,
    fields(
        turn_id = %request.turn_context.sub_id,
        model = %request.turn_context.model_info.slug
    )
)]
async fn try_run_sampling_request(
    request: TrySamplingRequest<'_>,
) -> Result<SamplingRequestResult, SamplingAttemptError> {
    let sess = Arc::clone(&request.sess);
    let turn_id = request.turn_context.sub_id.clone();
    let mut usage = sess.begin_cache_request(
        &turn_id,
        request.client_session.create_usage_observation(),
        &request.cancellation_token,
    ).await?;
    // Keep the transport future out of the outer request-bookkeeping state.
    // Its large debug poll frames otherwise compound through the turn loop.
    let result = Box::pin(try_run_sampling_request_observed(request, usage.observer())).await;
    if usage.finish() {
        sess.publish_cache_usage(&turn_id).await;
    }
    result
}

async fn try_run_sampling_request_observed(
    request: TrySamplingRequest<'_>,
    usage_observer: Option<Arc<dyn model_service_api::ModelUsageObserver>>,
) -> Result<SamplingRequestResult, SamplingAttemptError> {
    let mut reasoning_included = None;
    let TrySamplingRequest {
        tool_inputs,
        sess,
        turn_context,
        turn_store,
        client_session,
        turn_metadata_header,
        turn_diff_tracker,
        prompt,
        prepared_tools_json,
        cancellation_token,
        assistant_message_display_id,
        assistant_message_projection_already_committed,
    } = request;
    feedback_tags!(
        model = turn_context.model_info.slug.clone(),
        approval_policy = turn_context.approval_policy.value(),
        sandbox_policy = &turn_context.sandbox_policy(),
        effort = turn_context.reasoning_effort,
        auth_mode = turn_context
            .auth_runtime
            .as_deref()
            .and_then(|auth_runtime| auth_runtime.telemetry_snapshot().auth_mode),
        features = sess.features.enabled_features(),
    );
    let inference_trace = sess.services.rollout_thread_trace.inference_trace_context(
        turn_context.sub_id.as_str(),
        turn_context.model_info.slug.as_str(),
        turn_context.provider.info().name.as_str(),
    );
    let model_request = responses_model_request_from_prompt(
        prompt,
        Some(prepared_tools_json),
        turn_context.model_info.slug.clone(),
        turn_context.reasoning_effort,
        turn_context.reasoning_summary,
        model_service_tier(turn_context.config.service_tier.as_deref()),
        turn_metadata_header.map(ToOwned::to_owned),
    );
    // Construct provider futures inside the diagnostic scope as well as polling
    // them there: instrumented callees may capture their parent at construction.
    let started_response = async {
        client_session
            .stream_responses_started(TurnModelRequest {
                usage_observer,
                request: model_request,
                model_info: turn_context.model_info.clone(),
                session_telemetry: turn_context.session_telemetry.clone(),
                turn_metadata_header: turn_metadata_header.map(ToOwned::to_owned),
                inference_trace,
            })
            .instrument(trace_span!("stream_request"))
            .await
    }
    .instrument(model_service::ProviderPhase::request_span(
        &sess.thread_id().to_string(),
        &turn_context.sub_id,
    ))
    .or_cancel(&cancellation_token)
    .await
    .map_err(|_| ProtocolErr::TurnAborted)?
    .map_err(model_service_api::ModelRequestError::into_codex_err)?;
    let mut stream = started_response.stream;
    let attempt_context = started_response.attempt_context;
    let mut in_flight: FuturesOrdered<InFlightFuture<'static>> = FuturesOrdered::new();
    let mut completed_tool_results = Vec::new();
    let mut needs_follow_up = false;
    let mut model_context_rewritten = false;
    let mut last_agent_message: Option<String> = None;
    let mut canonical_assistant_message: Option<String> = None;
    let mut active_item: Option<TurnItem> = None;
    let mut active_tool_argument_diff_consumer: Option<(
        String,
        Box<dyn tool_service_api::ErasedToolArgumentDiffConsumer>,
    )> = None;
    let mut should_emit_turn_diff = false;
    let mut should_emit_token_count = false;
    let reasoning_effort = turn_context.effective_reasoning_effort_for_tracing();
    let plan_mode = turn_context.collaboration_mode.mode == ModeKind::Plan;
    let mut assistant_message_stream_parsers = AssistantMessageStreamParsers::new(plan_mode);
    let sampling_attempt_id = uuid::Uuid::new_v4().simple().to_string();
    let mut plan_mode_state = plan_mode
        .then(|| PlanModeStreamState::new_scoped(&turn_context.sub_id, Some(&sampling_attempt_id)));
    let defer_streamed_turn_items_for_contributors =
        !sess.services.extensions.turn_item_contributors().is_empty();
    let mut active_item_is_streaming_to_client = false;
    let mut active_item_uses_assistant_message_projection = false;
    let mut canonical_assistant_message_selected = assistant_message_projection_already_committed;
    let receiving_span = trace_span!("receiving_stream");
    let mut completed_response_id: Option<String> = None;
    let mut received_business_output = false;
    let mut committed_item_count = 0usize;
    let mut has_non_durable_completed_item = false;
    let mut provider_output_items_in_progress = 0usize;
    let mut provisional_item_ids = HashSet::new();
    let mut first_visible_text = true;
    let mut compact_summary_stream = assistant_message_display_id
        .is_some()
        .then(crate::compact::CompactSummaryStreamGuard::default);
    let mut provisional_items_retracted = false;
    let outcome: Result<SamplingRequestResult, SamplingAttemptError> = loop {
        let handle_responses = trace_span!(
            parent: &receiving_span,
            "handle_responses",
            otel.name = field::Empty,
            tool_name = field::Empty,
            from = field::Empty,
            codex.request.reasoning_effort = %reasoning_effort,
            gen_ai.usage.input_tokens = field::Empty,
            gen_ai.usage.cache_read.input_tokens = field::Empty,
            gen_ai.usage.output_tokens = field::Empty,
            codex.usage.reasoning_output_tokens = field::Empty,
            codex.usage.total_tokens = field::Empty,
        );

        let event = match stream
            .next()
            .instrument(trace_span!(parent: &handle_responses, "receiving"))
            .or_cancel(&cancellation_token)
            .await
        {
            Ok(event) => event,
            Err(async_utils::CancelErr::Cancelled) => {
                break Err(ProtocolErr::TurnAborted.into());
            }
        };

        let event = match event {
            Some(Ok(event)) => map_model_response_event(event),
            Some(Err(err)) => {
                let err = err.into_codex_err();
                if received_business_output {
                    retract_provisional_items(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        &provisional_item_ids,
                    )
                    .await?;
                    provisional_items_retracted = true;
                    if err.is_retryable() && committed_item_count > 0 {
                        break Err(SamplingAttemptError::RecoverableCheckpoint {
                            source: err,
                            committed_item_count,
                            canonical_assistant_message: canonical_assistant_message.clone(),
                            reason: ModelStreamRecoveryReason::StreamDisconnected,
                        });
                    }
                    if has_non_durable_completed_item {
                        break Err(SamplingAttemptError::Error(
                            non_replayable_after_business_output(err, true),
                        ));
                    }
                }
                break Err(SamplingAttemptError::Error(err));
            }
            None => {
                let err = ProtocolErr::Stream("stream closed before response.completed".into(), None);
                if received_business_output {
                    retract_provisional_items(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        &provisional_item_ids,
                    )
                    .await?;
                    provisional_items_retracted = true;
                    if committed_item_count > 0 {
                        break Err(SamplingAttemptError::RecoverableCheckpoint {
                            source: err,
                            committed_item_count,
                            canonical_assistant_message: canonical_assistant_message.clone(),
                            reason: ModelStreamRecoveryReason::StreamDisconnected,
                        });
                    }
                    if has_non_durable_completed_item {
                        break Err(SamplingAttemptError::Error(
                            non_replayable_after_business_output(err, true),
                        ));
                    }
                }
                break Err(SamplingAttemptError::Error(err));
            }
        };
        received_business_output |= response_event_has_business_output(&event);

        let telemetry_event = session_telemetry_response_event(&event);
        sess.services
            .session_telemetry
            .record_responses(&handle_responses, &telemetry_event);
        record_turn_ttft_metric(&turn_context, &event).await;

        match event {
            ResponseEvent::Created => {}
            ResponseEvent::OutputItemDone(item) => {
                provider_output_items_in_progress =
                    provider_output_items_in_progress.saturating_sub(1);
                let completed_item_ids = response_item_checkpoint_ids(&item)
                    .into_iter()
                    .map(|item_id| scoped_model_stream_item_id(&sampling_attempt_id, &item_id))
                    .collect::<Vec<_>>();
                if let Some((_, mut consumer)) = active_tool_argument_diff_consumer.take()
                    && let Ok(Some(event)) = consumer.finish()
                {
                    sess.send_event(&turn_context, event).await;
                }
                let previously_active_item = active_item.take();
                let had_previously_active_item = previously_active_item.is_some();
                let previously_active_item_used_projection =
                    active_item_uses_assistant_message_projection;
                active_item_uses_assistant_message_projection = false;
                let previously_streamed_item = if active_item_is_streaming_to_client {
                    previously_active_item
                } else {
                    None
                };
                let previously_streamed_item_id =
                    previously_streamed_item.as_ref().map(TurnItem::id);
                active_item_is_streaming_to_client = false;
                let is_projectable_assistant_message =
                    response_item_is_projectable_assistant_message(&item);
                let item_uses_assistant_message_projection = if assistant_message_display_id
                    .is_some()
                    && is_projectable_assistant_message
                    && !had_previously_active_item
                    && !canonical_assistant_message_selected
                {
                    canonical_assistant_message_selected = true;
                    true
                } else {
                    previously_active_item_used_projection
                };
                let compact_summary_display_usable = assistant_message_display_id.is_none()
                    || raw_assistant_output_text_from_item(&item)
                        .is_none_or(|text| crate::compact::compact_summary_is_usable(&text));
                // A compact summary that is not usable (for example tool-call
                // markup) must not be projected as an assistant message. The
                // compaction marker alone represents the checkpoint.
                let suppress_assistant_message_display = assistant_message_display_id.is_some()
                    && matches!(
                        &item,
                        ResponseItem::Message { role, .. } if role == "assistant"
                    )
                    && (!item_uses_assistant_message_projection
                        || !compact_summary_display_usable);
                // A streamed compact summary that turns out to be unusable (for
                // example tool-call markup) already announced an empty started
                // preview from its initial empty item-added event. Retract that
                // provisional preview so the compaction marker alone represents
                // the checkpoint instead of a dangling empty assistant message.
                // Non-streamed summaries never emit a started preview, so this
                // only fires for the streamed manual-compact path.
                if !compact_summary_display_usable
                    && let Some(display_id) = assistant_message_display_id.as_deref()
                    && previously_streamed_item_id.as_deref() == Some(display_id)
                {
                    if let Err(error) = sess
                        .retract_items_durable(
                            &turn_context,
                            vec![display_id.to_string()],
                            /*require_persistence*/ false,
                        )
                        .await
                    {
                        warn!(
                            %error,
                            "failed to retract unusable compact summary display"
                        );
                    }
                }
                let projected_display_id = item_uses_assistant_message_projection
                    .then(|| assistant_message_display_id.clone())
                    .flatten();
                if let Some(previous) = previously_streamed_item.as_ref()
                    && matches!(previous, TurnItem::AgentMessage(_))
                {
                    let item_id = previous.id();
                    flush_assistant_text_segments_for_item(
                        &sess,
                        &turn_context,
                        plan_mode_state.as_mut(),
                        &mut assistant_message_stream_parsers,
                        &item_id,
                        &mut provisional_item_ids,
                        &mut first_visible_text,
                    )
                    .await;
                }
                if compact_summary_display_usable
                    && let Some(guard) = compact_summary_stream.as_mut()
                {
                    let delta = guard.flush_pending();
                    if !delta.is_empty()
                        && let Some(display_id) = projected_display_id.as_deref()
                    {
                        sess.send_event(
                            &turn_context,
                            EventMsg::AgentMessageContentDelta(AgentMessageContentDeltaEvent {
                                thread_id: sess.conversation_id.to_string(),
                                turn_id: turn_context.sub_id.clone(),
                                item_id: display_id.to_string(),
                                delta,
                            }),
                        )
                        .await;
                    }
                }
                if let Some(state) = plan_mode_state.as_mut() {
                    let handled = match handle_assistant_item_done_in_plan_mode(
                        &sess,
                        &turn_context,
                        turn_store.as_ref(),
                        &item,
                        state,
                        previously_streamed_item.as_ref(),
                        &mut last_agent_message,
                        &sampling_attempt_id,
                        projected_display_id.as_deref(),
                        suppress_assistant_message_display,
                        compact_summary_display_usable,
                        &mut provisional_item_ids,
                        &mut first_visible_text,
                    )
                    .await
                    {
                        Ok(handled) => handled,
                        Err(err) => break Err(err.into()),
                    };
                    if handled {
                        if last_agent_message.is_some()
                            && (assistant_message_display_id.is_none()
                                || item_uses_assistant_message_projection)
                        {
                            canonical_assistant_message = last_agent_message.clone();
                        }
                        provisional_item_ids.clear();
                        if sess.live_thread().is_some() {
                            committed_item_count = committed_item_count.saturating_add(1);
                        } else {
                            has_non_durable_completed_item = true;
                        }
                        continue;
                    }
                }

                let mut ctx = HandleOutputCtx {
                    sess: sess.clone(),
                    turn_context: turn_context.clone(),
                    turn_store: Arc::clone(&turn_store),
                    tool_inputs: Arc::clone(&tool_inputs),
                    turn_diff_tracker: Arc::clone(&turn_diff_tracker),
                    cancellation_token: cancellation_token.child_token(),
                    sampling_attempt_id: sampling_attempt_id.clone(),
                    assistant_message_display_id: projected_display_id,
                    suppress_assistant_message_display,
                    compact_summary_display_usable,
                    attempt_context: Arc::clone(&attempt_context),
                };

                let preempt_for_mailbox_mail = match &item {
                    ResponseItem::Message { role, phase, .. } => {
                        role == "assistant" && matches!(phase, Some(MessagePhase::Commentary))
                    }
                    ResponseItem::Reasoning { .. } => true,
                    ResponseItem::LocalShellCall { .. }
                    | ResponseItem::FunctionCall { .. }
                    | ResponseItem::ToolSearchCall { .. }
                    | ResponseItem::FunctionCallOutput { .. }
                    | ResponseItem::CustomToolCall { .. }
                    | ResponseItem::CustomToolCallOutput { .. }
                    | ResponseItem::ToolSearchOutput { .. }
                    | ResponseItem::WebSearchCall { .. }
                    | ResponseItem::ImageGenerationCall { .. }
                    | ResponseItem::CommandWait { .. }
                    | ResponseItem::CommandWriteStdin { .. }
                    | ResponseItem::WorkflowRunProgress { .. }
                    | ResponseItem::CodeModeCellNotification { .. }
                    | ResponseItem::CommandExecutionNotification { .. }
                    | ResponseItem::EventCommandEvent { .. }
                    | ResponseItem::EventDrivenTool { .. }
                    | ResponseItem::McpInput { .. }
                    | ResponseItem::ThreadGoalUpdate { .. }
                    | ResponseItem::InterAgentCommunication { .. }
                    | ResponseItem::ModelContextQuarantine { .. }
                    | ResponseItem::Compaction { .. }
                    | ResponseItem::ContextCompaction { .. }
                    | ResponseItem::Other => false,
                };

                let output_result =
                    match handle_output_item_done_observed(&mut ctx, item, previously_streamed_item, &mut first_visible_text)
                        .instrument(handle_responses)
                        .await
                    {
                        Ok(output_result) => output_result,
                        Err(err) => break Err(err.into()),
                    };
                if let Some(previous_id) = previously_streamed_item_id {
                    provisional_item_ids.remove(&previous_id);
                }
                for item_id in completed_item_ids {
                    provisional_item_ids.remove(&item_id);
                }
                if let Some(tool_future) = output_result.tool_future {
                    if output_result.tool_is_terminal_control {
                        collect_in_flight(&mut in_flight, &mut completed_tool_results).await;
                        match tool_future.await {
                            Ok(crate::stream_events_utils::InFlightToolResult::FinishTurn(
                                response_item,
                            )) => {
                                completed_tool_results.push(Ok(
                                    crate::stream_events_utils::InFlightToolResult::FinishTurn(
                                        response_item,
                                    ),
                                ));
                                match process_collected_tool_results(
                                    &mut completed_tool_results,
                                    sess.as_ref(),
                                    turn_context.as_ref(),
                                )
                                .await
                                {
                                    Ok(true) => {}
                                    Ok(false) => {
                                        break Err(ProtocolErr::Fatal(
                                            "terminal tool completed without finish-turn outcome"
                                                .to_string(),
                                        )
                                        .into());
                                    }
                                    Err(err) => break Err(err.into()),
                                }
                                break Ok(SamplingRequestResult {
                                    needs_follow_up: false,
                                    last_agent_message,
                                    finish_turn: true,
                                    canonical_assistant_message,
                                });
                            }
                            result => completed_tool_results.push(result),
                        }
                    } else {
                        in_flight.push_back(tool_future);
                    }
                }
                if let Some(agent_message) = output_result.last_agent_message {
                    if assistant_message_display_id.is_none()
                        || item_uses_assistant_message_projection
                    {
                        canonical_assistant_message = Some(agent_message.clone());
                    }
                    last_agent_message = Some(agent_message);
                }
                needs_follow_up |= output_result.needs_follow_up;
                model_context_rewritten |= output_result.model_context_rewritten;
                if sess.live_thread().is_some() {
                    committed_item_count = committed_item_count.saturating_add(1);
                } else {
                    has_non_durable_completed_item = true;
                }
                // todo: remove before stabilizing multi-agent v2
                if preempt_for_mailbox_mail && sess.has_pending_mailbox_items().await {
                    break Ok(SamplingRequestResult {
                        needs_follow_up: true,
                        last_agent_message,
                        finish_turn: false,
                        canonical_assistant_message,
                    });
                }
            }
            ResponseEvent::OutputItemAdded(item) => {
                provider_output_items_in_progress =
                    provider_output_items_in_progress.saturating_add(1);
                if let ResponseItem::CustomToolCall { call_id, name, .. } = &item {
                    let tool_name = ToolName::plain(name.as_str());
                    active_tool_argument_diff_consumer = sess
                        .services
                        .tool_service
                        .create_diff_consumer(tool_service_api::ToolDiffConsumerRequest {
                            tool: tool_service_request(&sess, &turn_context, &tool_inputs),
                            tool_name: &tool_name,
                        })
                        .map(|consumer| (call_id.clone(), consumer));
                } else if matches!(&item, ResponseItem::FunctionCall { .. }) {
                    active_tool_argument_diff_consumer = None;
                }
                if let Some(turn_item) = handle_non_tool_response_item(
                    sess.as_ref(),
                    turn_context.as_ref(),
                    TurnItemContributorPolicy::Skip,
                    &item,
                    plan_mode,
                )
                .await
                {
                    let mut turn_item = turn_item;
                    let is_agent_message = matches!(turn_item, TurnItem::AgentMessage(_));
                    let compact_summary_item_usable = compact_summary_stream.is_none()
                        || raw_assistant_output_text_from_item(&item).is_none_or(|text| {
                            text.trim().is_empty()
                                || crate::compact::compact_summary_is_usable(&text)
                        });
                    if let Some(guard) = compact_summary_stream.as_mut()
                        && is_agent_message
                        && let Some(text) = raw_assistant_output_text_from_item(&item)
                        && !text.trim().is_empty()
                        && !crate::compact::compact_summary_is_usable(&text)
                    {
                        guard.suppress();
                        crate::stream_events_utils::replace_compact_summary_display_text(
                            &mut turn_item,
                        );
                    }
                    project_model_stream_item_display_id(&mut turn_item, &sampling_attempt_id);
                    let use_assistant_message_projection = assistant_message_display_id.is_some()
                        && is_agent_message
                        && response_item_is_projectable_assistant_message(&item)
                        && !canonical_assistant_message_selected;
                    if use_assistant_message_projection {
                        canonical_assistant_message_selected = true;
                        project_assistant_message_display_id(
                            &mut turn_item,
                            assistant_message_display_id.as_deref(),
                        );
                    }
                    let stream_item_to_client =
                        if assistant_message_display_id.is_some() && is_agent_message {
                            use_assistant_message_projection && compact_summary_item_usable
                        } else {
                            !defer_streamed_turn_items_for_contributors
                        };
                    let mut seeded_parsed: Option<ParsedAssistantTextDelta> = None;
                    let mut seeded_item_id: Option<String> = None;
                    if stream_item_to_client
                        && matches!(turn_item, TurnItem::AgentMessage(_))
                        && let Some(raw_text) = raw_assistant_output_text_from_item(&item)
                        && (compact_summary_stream.is_none()
                            || raw_text.trim().is_empty()
                            || crate::compact::compact_summary_is_usable(&raw_text))
                    {
                        let item_id = turn_item.id();
                        let mut seeded =
                            assistant_message_stream_parsers.seed_item_text(&item_id, &raw_text);
                        if let TurnItem::AgentMessage(agent_message) = &mut turn_item {
                            agent_message.content =
                                vec![protocol::items::AgentMessageContent::Text {
                                    text: if plan_mode {
                                        String::new()
                                    } else {
                                        std::mem::take(&mut seeded.visible_text)
                                    },
                                }];
                        }
                        seeded_parsed = plan_mode.then_some(seeded);
                        seeded_item_id = Some(item_id);
                    }
                    if stream_item_to_client {
                        if let Some(state) = plan_mode_state.as_mut()
                            && matches!(turn_item, TurnItem::AgentMessage(_))
                        {
                            let item_id = turn_item.id();
                            state.stage_agent_message_item(item_id, turn_item.clone());
                        } else {
                            provisional_item_ids.insert(turn_item.id());
                            model_service::trace_first_visible_item(&sess.conversation_id, &turn_context.sub_id, &turn_item, &mut first_visible_text);
                            sess.emit_turn_item_started(&turn_context, &turn_item).await;
                        }
                        if let (Some(state), Some(item_id), Some(parsed)) = (
                            plan_mode_state.as_mut(),
                            seeded_item_id.as_deref(),
                            seeded_parsed,
                        ) {
                            emit_streamed_assistant_text_delta(
                                &sess,
                                &turn_context,
                                Some(state),
                                item_id,
                                parsed,
                                &mut provisional_item_ids,
                                &mut first_visible_text,
                            )
                            .await;
                        }
                    }
                    active_item = Some(turn_item);
                    active_item_is_streaming_to_client = stream_item_to_client;
                    active_item_uses_assistant_message_projection =
                        use_assistant_message_projection;
                }
            }
            ResponseEvent::ServerModel(server_model) => {
                if !turn_context
                    .server_model_warning_emitted
                    .load(Ordering::Relaxed)
                    && sess
                        .maybe_warn_on_server_model_mismatch(&turn_context, server_model)
                        .await
                {
                    turn_context
                        .server_model_warning_emitted
                        .store(true, Ordering::Relaxed);
                }
            }
            ResponseEvent::ModelVerifications(verifications) => {
                if !turn_context
                    .model_verification_emitted
                    .swap(true, Ordering::Relaxed)
                {
                    sess.emit_model_verification(&turn_context, verifications)
                        .await;
                }
            }
            ResponseEvent::ServerReasoningIncluded(included) => {
                reasoning_included = Some(included);
            }
            ResponseEvent::RateLimits(snapshot) => {
                // Update internal state with latest rate limits, but defer sending until
                // token usage is available to avoid duplicate TokenCount events.
                sess.record_rate_limits_info(snapshot).await;
                should_emit_token_count = true;
            }
            ResponseEvent::ModelsEtag(etag) => {
                // Update internal state with latest models etag
                let _ = sess.services.model_service.refresh_if_new_etag(etag).await;
            }
            ResponseEvent::Completed {
                response_id,
                token_usage,
                end_turn,
                ..
            } => {
                if provider_output_items_in_progress > 0
                    || active_item.is_some()
                    || active_tool_argument_diff_consumer.is_some()
                    || !provisional_item_ids.is_empty()
                {
                    retract_provisional_items(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        &provisional_item_ids,
                    )
                    .await?;
                    provisional_items_retracted = true;
                    let err = ProtocolErr::Stream(
                        "response.completed arrived before output_item.done".into(),
                        None,
                    );
                    if committed_item_count > 0 {
                        break Err(SamplingAttemptError::RecoverableCheckpoint {
                            source: err,
                            committed_item_count,
                            canonical_assistant_message: canonical_assistant_message.clone(),
                            reason: ModelStreamRecoveryReason::ResponseCompletedBeforeItemDone,
                        });
                    }
                    if has_non_durable_completed_item {
                        break Err(SamplingAttemptError::Error(
                            ProtocolErr::StreamAfterPartialOutput(
                                "response.completed arrived after a non-durable completed item and before output_item.done"
                                    .to_string(),
                            ),
                        ));
                    }
                    break Err(SamplingAttemptError::Error(err));
                }
                sess.record_token_usage_info(&turn_context, token_usage.as_ref(), reasoning_included)
                    .await;
                if model_context_rewritten {
                    sess.recompute_token_usage_state(&turn_context).await;
                }
                should_emit_token_count = true;
                should_emit_turn_diff = true;
                if let Some(false) = end_turn {
                    needs_follow_up = true;
                }
                completed_response_id = Some(response_id);
                break Ok(SamplingRequestResult {
                    needs_follow_up,
                    last_agent_message,
                    finish_turn: false,
                    canonical_assistant_message,
                });
            }
            ResponseEvent::OutputTextDelta { delta, .. } => {
                // In review child threads, suppress assistant text deltas; the
                // UI will show a selection popup from the final ReviewOutput.
                if let Some(active) = active_item.as_ref() {
                    if !active_item_is_streaming_to_client {
                        continue;
                    }
                    let item_id = active.id();
                    if matches!(active, TurnItem::AgentMessage(_)) {
                        let parsed = assistant_message_stream_parsers.parse_delta(&item_id, &delta);
                        let parsed = match compact_summary_stream.as_mut() {
                            Some(guard) if item_id == assistant_message_display_id.as_deref().unwrap_or_default() => {
                                guard.filter_parsed(parsed)
                            }
                            _ => parsed,
                        };
                        emit_streamed_assistant_text_delta(
                            &sess,
                            &turn_context,
                            plan_mode_state.as_mut(),
                            &item_id,
                            parsed,
                            &mut provisional_item_ids,
                            &mut first_visible_text,
                        )
                        .await;
                    } else if matches!(
                        active,
                        TurnItem::EventDrivenTool(_) | TurnItem::CollabAgentMessage(_)
                    ) {
                        continue;
                    } else {
                        if !delta.is_empty() {
                            model_service::trace_first_visible_text(&sess.conversation_id, &turn_context.sub_id, &item_id, &mut first_visible_text);
                        }
                        let event = AgentMessageContentDeltaEvent {
                            thread_id: sess.conversation_id.to_string(),
                            turn_id: turn_context.sub_id.clone(),
                            item_id,
                            delta,
                        };
                        sess.send_event(&turn_context, EventMsg::AgentMessageContentDelta(event))
                            .await;
                    }
                } else {
                    error_or_panic("OutputTextDelta without active item".to_string());
                }
            }
            ResponseEvent::ToolCallInputDelta {
                item_id,
                call_id,
                delta,
            } => {
                provisional_item_ids
                    .insert(scoped_model_stream_item_id(&sampling_attempt_id, &item_id));
                let Some((active_call_id, consumer)) = active_tool_argument_diff_consumer.as_mut()
                else {
                    continue;
                };
                let call_id = match call_id {
                    Some(call_id) if call_id.as_str() != active_call_id.as_str() => continue,
                    Some(call_id) => call_id,
                    None => active_call_id.clone(),
                };
                let call_id = scoped_model_stream_item_id(&sampling_attempt_id, &call_id);
                provisional_item_ids.insert(call_id.clone());
                if let Some(event) = consumer.consume_diff(turn_context.as_ref(), call_id, &delta) {
                    sess.send_event(&turn_context, event).await;
                }
            }
            ResponseEvent::ReasoningSummaryDelta {
                delta,
                summary_index,
            } => {
                if let Some(active) = active_item.as_ref() {
                    if !active_item_is_streaming_to_client {
                        continue;
                    }
                    let event = ReasoningContentDeltaEvent {
                        thread_id: sess.conversation_id.to_string(),
                        turn_id: turn_context.sub_id.clone(),
                        item_id: active.id(),
                        delta,
                        summary_index,
                    };
                    provisional_item_ids.insert(active.id());
                    sess.send_event(&turn_context, EventMsg::ReasoningContentDelta(event))
                        .await;
                } else {
                    error_or_panic("ReasoningSummaryDelta without active item".to_string());
                }
            }
            ResponseEvent::ReasoningSummaryPartAdded { summary_index } => {
                if let Some(active) = active_item.as_ref() {
                    if !active_item_is_streaming_to_client {
                        continue;
                    }
                    let event =
                        EventMsg::AgentReasoningSectionBreak(AgentReasoningSectionBreakEvent {
                            turn_id: turn_context.sub_id.clone(),
                            item_id: active.id(),
                            summary_index,
                        });
                    provisional_item_ids.insert(active.id());
                    sess.send_event(&turn_context, event).await;
                } else {
                    error_or_panic("ReasoningSummaryPartAdded without active item".to_string());
                }
            }
            ResponseEvent::ReasoningContentDelta {
                delta,
                content_index,
            } => {
                if let Some(active) = active_item.as_ref() {
                    if !active_item_is_streaming_to_client {
                        continue;
                    }
                    let event = ReasoningRawContentDeltaEvent {
                        thread_id: sess.conversation_id.to_string(),
                        turn_id: turn_context.sub_id.clone(),
                        item_id: active.id(),
                        delta,
                        content_index,
                    };
                    provisional_item_ids.insert(active.id());
                    sess.send_event(&turn_context, EventMsg::ReasoningRawContentDelta(event))
                        .await;
                } else {
                    error_or_panic("ReasoningRawContentDelta without active item".to_string());
                }
            }
        }
    };

    if !provisional_items_retracted && !provisional_item_ids.is_empty() {
        retract_provisional_items(sess.as_ref(), turn_context.as_ref(), &provisional_item_ids)
            .await?;
    }

    if sess
        .features
        .enabled(Feature::ResponsesWebsocketResponseProcessed)
        && outcome.is_ok()
        && let Some(response_id) = completed_response_id.as_deref()
    {
        client_session.send_response_processed(response_id).await;
    }

    collect_in_flight(&mut in_flight, &mut completed_tool_results).await;
    let finish_turn = process_collected_tool_results(
        &mut completed_tool_results,
        sess.as_ref(),
        turn_context.as_ref(),
    )
    .await?;

    if should_emit_token_count {
        // A tool call such as request_user_input can intentionally pause the turn. Emit token
        // counts only after pending tools resolve so clients do not see progress events while the
        // turn is waiting on the user. This also needs to happen before returning cancellation so
        // token usage already recorded from the completed response is still persisted.
        sess.send_token_count_event(&turn_context).await;
    }

    if cancellation_token.is_cancelled() {
        return Err(ProtocolErr::TurnAborted.into());
    }

    if should_emit_turn_diff {
        let unified_diff = {
            let tracker = turn_diff_tracker.lock().await;
            tracker.get_unified_diff()
        };
        if let Some(unified_diff) = unified_diff {
            let msg = EventMsg::TurnDiff(TurnDiffEvent { unified_diff });
            sess.clone().send_event(&turn_context, msg).await;
        }
    }

    let mut outcome = outcome?;
    if finish_turn {
        outcome.needs_follow_up = false;
        outcome.finish_turn = true;
    }
    Ok(outcome)
}

fn responses_model_request_from_prompt(
    prompt: Prompt,
    prepared_tools_json: Option<Vec<serde_json::Value>>,
    model: String,
    reasoning_effort: Option<protocol::openai_models::ReasoningEffort>,
    reasoning_summary: protocol::config_types::ReasoningSummary,
    service_tier: Option<protocol::config_types::ServiceTier>,
    turn_metadata_header: Option<String>,
) -> model_service_api::ResponsesModelRequest {
    let Prompt {
        input,
        tools,
        parallel_tool_calls,
        base_instructions,
        personality,
        output_schema,
        output_schema_strict,
    } = prompt;
    model_service_api::ResponsesModelRequest {
        input,
        tools,
        prepared_tools_json,
        parallel_tool_calls,
        base_instructions,
        personality,
        output_schema,
        output_schema_strict,
        model: Some(model),
        reasoning_effort,
        reasoning_summary,
        service_tier,
        verbosity: None,
        turn_metadata_header,
    }
}

fn response_event_has_business_output(event: &ResponseEvent) -> bool {
    matches!(
        event,
        ResponseEvent::OutputItemDone(_)
            | ResponseEvent::OutputItemAdded(_)
            | ResponseEvent::OutputTextDelta { .. }
            | ResponseEvent::ToolCallInputDelta { .. }
            | ResponseEvent::ReasoningSummaryDelta { .. }
            | ResponseEvent::ReasoningContentDelta { .. }
            | ResponseEvent::ReasoningSummaryPartAdded { .. }
    )
}

pub(crate) fn non_replayable_after_business_output(
    err: ProtocolErr,
    received_business_output: bool,
) -> ProtocolErr {
    if received_business_output && err.is_retryable() {
        ProtocolErr::StreamAfterPartialOutput(err.to_string())
    } else {
        err
    }
}

#[cfg(test)]
#[path = "turn_tests.rs"]
mod tests;
fn session_telemetry_response_event(event: &ResponseEvent) -> SessionTelemetryResponseEvent {
    match event {
        ResponseEvent::Created => SessionTelemetryResponseEvent::Created,
        ResponseEvent::OutputItemDone(item) => {
            SessionTelemetryResponseEvent::OutputItemDone(item.clone())
        }
        ResponseEvent::OutputItemAdded(item) => {
            SessionTelemetryResponseEvent::OutputItemAdded(item.clone())
        }
        ResponseEvent::ServerModel(model) => {
            SessionTelemetryResponseEvent::ServerModel(model.clone())
        }
        ResponseEvent::ModelVerifications(verifications) => {
            SessionTelemetryResponseEvent::ModelVerifications(verifications.clone())
        }
        ResponseEvent::ServerReasoningIncluded(included) => {
            SessionTelemetryResponseEvent::ServerReasoningIncluded(*included)
        }
        ResponseEvent::Completed {
            response_id,
            token_usage,
            source_usage,
            end_turn,
        } => SessionTelemetryResponseEvent::Completed {
            response_id: response_id.clone(),
            token_usage: token_usage.clone(),
            source_usage: source_usage.clone(),
            end_turn: *end_turn,
        },
        ResponseEvent::OutputTextDelta { delta, .. } => {
            SessionTelemetryResponseEvent::OutputTextDelta { delta: delta.clone(), item_id: None }
        }
        ResponseEvent::ToolCallInputDelta {
            item_id,
            call_id,
            delta,
        } => SessionTelemetryResponseEvent::ToolCallInputDelta {
            item_id: item_id.clone(),
            call_id: call_id.clone(),
            delta: delta.clone(),
        },
        ResponseEvent::ReasoningSummaryDelta {
            delta,
            summary_index,
        } => SessionTelemetryResponseEvent::ReasoningSummaryDelta {
            delta: delta.clone(),
            summary_index: *summary_index,
        },
        ResponseEvent::ReasoningContentDelta {
            delta,
            content_index,
        } => SessionTelemetryResponseEvent::ReasoningContentDelta {
            delta: delta.clone(),
            content_index: *content_index,
        },
        ResponseEvent::ReasoningSummaryPartAdded { summary_index } => {
            SessionTelemetryResponseEvent::ReasoningSummaryPartAdded {
                summary_index: *summary_index,
            }
        }
        ResponseEvent::RateLimits(snapshot) => {
            SessionTelemetryResponseEvent::RateLimits(snapshot.clone())
        }
        ResponseEvent::ModelsEtag(etag) => SessionTelemetryResponseEvent::ModelsEtag(etag.clone()),
    }
}

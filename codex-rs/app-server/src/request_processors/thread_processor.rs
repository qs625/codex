use super::*;
use crate::error_code::method_not_found;
use protocol::models::BUILT_IN_PERMISSION_PROFILE_DANGER_FULL_ACCESS;
use protocol::models::BUILT_IN_PERMISSION_PROFILE_WORKSPACE;
use protocol::protocol::EventMsg;
#[cfg(test)]
use std::path::PathBuf;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadElicitationRuntime;
use thread_service_api::LiveThreadGoalRuntime;
use thread_service_api::LiveThreadHistoryRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadListenerRuntime;
use thread_service_api::LiveThreadSkillWatchRuntime;
use thread_service_api::LiveThreadTurnRuntime;
use thread_service_api::LiveThreadUsageRuntime;
use thread_service_api::PersistedThreadMetadataRuntime;

mod listing;
mod ops;
mod runtime;
mod start;
mod support;
mod thread_read_activity_projection;
mod thread_turns_projection;

pub(crate) use self::listing::project_thread_from_runtime_snapshots;
pub(super) use self::ops::external_thread_startup_config;
pub(super) use self::ops::unsupported_external_root_active_op;
pub(crate) use self::runtime::thread_processor_new_thread;
use self::runtime::*;
pub(crate) use self::support::apply_stored_agent_metadata_to_loaded_thread;
pub(super) use self::support::apply_thread_stats_from_rollout_items;
pub(crate) use self::support::build_thread_from_snapshot;
pub(super) use self::support::cold_thread_lifecycle_status;
pub(crate) use self::support::stored_thread_root_agent_metadata_with_persisted;
pub(crate) use self::support::stored_thread_session_source_with_agent_metadata;
pub(crate) use self::support::thread_from_stored_thread;
pub(crate) use self::support::thread_store_resume_read_error;
use self::support::*;
pub(crate) use self::thread_read_activity_projection::build_display_turns_from_rollout_items;
pub(crate) use self::thread_read_activity_projection::build_display_turns_from_rollout_items_for_thread;
pub(crate) use self::thread_read_activity_projection::place_compaction_initialization_after_summary;
pub(crate) use self::thread_read_activity_projection::populate_projected_display_turns_from_rollout_items;
pub(crate) use self::thread_read_activity_projection::restore_persisted_display_turns_from_rollout_items;
pub(crate) use self::thread_read_activity_projection::compact_native_turn_resume_display_input;
use self::thread_read_activity_projection::*;
use self::thread_turns_projection::*;

const THREAD_LIST_DEFAULT_LIMIT: usize = 25;
const THREAD_LIST_MAX_LIMIT: usize = 100;

/// Request-local measurements only; all history and restore decisions remain
/// with the existing read owner.
#[derive(Default)]
struct ThreadReadTimings {
    projected_resume_applied: bool,
    auto_resume: Option<std::time::Duration>,
    listener: Option<std::time::Duration>,
    view: Option<std::time::Duration>,
    persisted_history: Option<std::time::Duration>,
}
const PERSIST_EXTENDED_HISTORY_DEPRECATION_SUMMARY: &str =
    "persistExtendedHistory is deprecated and ignored";
const PERSIST_EXTENDED_HISTORY_DEPRECATION_DETAILS: &str =
    "Remove this parameter. App-server always uses limited history persistence.";

fn thread_config_snapshot_sandbox_policy(
    config_snapshot: &ThreadConfigSnapshot,
) -> protocol::protocol::SandboxPolicy {
    let file_system_sandbox_policy = config_snapshot
        .permission_profile
        .file_system_sandbox_policy();
    codex_sandboxing_api::compatibility_sandbox_policy_for_permission_profile(
        &config_snapshot.permission_profile,
        &file_system_sandbox_policy,
        config_snapshot.permission_profile.network_sandbox_policy(),
        config_snapshot.cwd.as_path(),
    )
}

fn collect_resume_override_mismatches(
    request: &ThreadResumeParams,
    config_snapshot: &ThreadConfigSnapshot,
) -> Vec<String> {
    let mut mismatch_details = Vec::new();

    if let Some(requested_model) = request.model.as_deref()
        && requested_model != config_snapshot.model
    {
        mismatch_details.push(format!(
            "model requested={requested_model} active={}",
            config_snapshot.model
        ));
    }
    if let Some(requested_provider) = request.model_provider.as_deref()
        && requested_provider != config_snapshot.model_provider_id
    {
        mismatch_details.push(format!(
            "model_provider requested={requested_provider} active={}",
            config_snapshot.model_provider_id
        ));
    }
    if let Some(requested_service_tier) = request.service_tier.as_ref()
        && requested_service_tier != &config_snapshot.service_tier
    {
        mismatch_details.push(format!(
            "service_tier requested={requested_service_tier:?} active={:?}",
            config_snapshot.service_tier
        ));
    }
    if let Some(requested_cwd) = request.cwd.as_deref() {
        let requested_cwd_path = std::path::PathBuf::from(requested_cwd);
        if requested_cwd_path != config_snapshot.cwd.as_path() {
            mismatch_details.push(format!(
                "cwd requested={} active={}",
                requested_cwd_path.display(),
                config_snapshot.cwd.display()
            ));
        }
    }
    if let Some(requested_runtime_workspace_roots) = request.runtime_workspace_roots.as_ref() {
        let base_cwd = request
            .cwd
            .as_deref()
            .map(|cwd| {
                AbsolutePathBuf::resolve_path_against_base(cwd, config_snapshot.cwd.as_path())
            })
            .unwrap_or_else(|| config_snapshot.cwd.clone());
        let requested_runtime_workspace_roots = requested_runtime_workspace_roots
            .iter()
            .map(|path| AbsolutePathBuf::resolve_path_against_base(path, base_cwd.as_path()))
            .collect::<Vec<_>>();
        if requested_runtime_workspace_roots != config_snapshot.workspace_roots {
            mismatch_details.push(format!(
                "runtime_workspace_roots requested={requested_runtime_workspace_roots:?} active={:?}",
                config_snapshot.workspace_roots
            ));
        }
    }
    if let Some(requested_approval) = request.approval_policy.as_ref() {
        let active_approval: AskForApproval = config_snapshot.approval_policy.into();
        if requested_approval != &active_approval {
            mismatch_details.push(format!(
                "approval_policy requested={requested_approval:?} active={active_approval:?}"
            ));
        }
    }
    if let Some(requested_review_policy) = request.approvals_reviewer.as_ref() {
        let active_review_policy: app_server_protocol::ApprovalsReviewer =
            config_snapshot.approvals_reviewer.into();
        if requested_review_policy != &active_review_policy {
            mismatch_details.push(format!(
                "approvals_reviewer requested={requested_review_policy:?} active={active_review_policy:?}"
            ));
        }
    }
    if let Some(requested_sandbox) = request.sandbox.as_ref() {
        let active_sandbox = thread_config_snapshot_sandbox_policy(config_snapshot);
        let sandbox_matches = matches!(
            (requested_sandbox, &active_sandbox),
            (
                SandboxMode::ReadOnly,
                protocol::protocol::SandboxPolicy::ReadOnly { .. }
            ) | (
                SandboxMode::WorkspaceWrite,
                protocol::protocol::SandboxPolicy::WorkspaceWrite { .. }
            ) | (
                SandboxMode::DangerFullAccess,
                protocol::protocol::SandboxPolicy::DangerFullAccess
            ) | (
                SandboxMode::DangerFullAccess,
                protocol::protocol::SandboxPolicy::ExternalSandbox { .. }
            )
        );
        if !sandbox_matches {
            mismatch_details.push(format!(
                "sandbox requested={requested_sandbox:?} active={active_sandbox:?}"
            ));
        }
    }
    if request.permissions.is_some() {
        mismatch_details.push(format!(
            "permissions override was provided and ignored while running; active={:?}",
            config_snapshot.active_permission_profile
        ));
    }
    if let Some(requested_personality) = request.personality.as_ref()
        && config_snapshot.personality.as_ref() != Some(requested_personality)
    {
        mismatch_details.push(format!(
            "personality requested={requested_personality:?} active={:?}",
            config_snapshot.personality
        ));
    }

    if request.config.is_some() {
        mismatch_details
            .push("config overrides were provided and ignored while running".to_string());
    }
    if request.base_instructions.is_some() {
        mismatch_details
            .push("baseInstructions override was provided and ignored while running".to_string());
    }
    if request.developer_instructions.is_some() {
        mismatch_details.push(
            "developerInstructions override was provided and ignored while running".to_string(),
        );
    }
    mismatch_details
}

pub(super) fn native_agent_role_for_resume<'a>(
    session_source: Option<&'a protocol::protocol::SessionSource>,
    agent_metadata: Option<&'a codex_agent_runtime::AgentMetadata>,
) -> Option<&'a str> {
    let role = if let Some(protocol::protocol::SessionSource::SubAgent(
        protocol::protocol::SubAgentSource::ThreadSpawn {
            agent_role: Some(agent_role),
            ..
        },
    )) = session_source
    {
        Some(agent_role.as_str())
    } else {
        agent_metadata.and_then(|metadata| metadata.agent_role.as_deref())
    }?;

    if is_external_agent_provider_label(role) {
        return None;
    }

    Some(role)
}

fn is_external_agent_provider_label(label: &str) -> bool {
    is_external_cli_thread_provider_id(label)
}

#[cfg(test)]
pub(super) fn resume_config_cwd(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Option<PathBuf> {
    resume_config_cwd_candidates(thread_history, persisted_metadata, stored_thread_cwd)
        .into_iter()
        .next()
}

#[cfg(test)]
pub(super) fn resume_agent_role_cwd(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Option<PathBuf> {
    resume_agent_role_cwd_candidates(thread_history, persisted_metadata, stored_thread_cwd)
        .into_iter()
        .next()
}

pub(super) async fn load_resume_config_for_agent_role(
    config_manager: &ConfigManager,
    request_overrides: Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: ConfigOverrides,
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<PathBuf>,
    resume_agent_role: Option<&str>,
    prefer_persisted_cwd: bool,
) -> Result<Config, JSONRPCErrorError> {
    load_resume_config_for_agent_role_with_live_layers(
        config_manager, request_overrides, typesafe_overrides, thread_history,
        persisted_metadata, stored_thread_cwd, resume_agent_role, prefer_persisted_cwd, None,
    ).await
}

pub(super) async fn load_resume_config_for_agent_role_with_live_layers(
    config_manager: &ConfigManager,
    mut request_overrides: Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: ConfigOverrides,
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<PathBuf>,
    resume_agent_role: Option<&str>,
    prefer_persisted_cwd: bool,
    live_layers: Option<&[config_service::ConfigLayerEntry]>,
) -> Result<Config, JSONRPCErrorError> {
    let clear_reasoning_effort = request_overrides
        .as_mut()
        .and_then(|overrides| overrides.get("model_reasoning_effort"))
        .is_some_and(serde_json::Value::is_null);
    if clear_reasoning_effort && let Some(overrides) = request_overrides.as_mut() {
        overrides.remove("model_reasoning_effort");
    }
    let cwd_candidates = if resume_agent_role.is_some() {
        resume_agent_role_cwd_candidates(
            thread_history,
            persisted_metadata,
            stored_thread_cwd.as_ref(),
        )
    } else if prefer_persisted_cwd {
        resume_agent_role_cwd_candidates(
            thread_history,
            persisted_metadata,
            stored_thread_cwd.as_ref(),
        )
    } else {
        resume_config_cwd_candidates(
            thread_history,
            persisted_metadata,
            stored_thread_cwd.as_ref(),
        )
    };
    let resume_cwd = cwd_candidates.first().cloned();
    let mut config = config_manager
        .load_for_cwd(
            request_overrides.clone(),
            typesafe_overrides.clone(),
            resume_cwd,
        )
        .await
        .map_err(|err| config_load_error(&err))?;
    if let Some(layers) = live_layers {
        config = config_manager.retain_live_caller_capability_flags(config, layers, typesafe_overrides.clone())
            .await.map_err(|err| config_load_error(&err))?;
    }
    if clear_reasoning_effort {
        config.model_reasoning_effort = None;
    }

    let Some(agent_role) = resume_agent_role else {
        return Ok(config);
    };
    match codex_agent_runtime::apply_role_to_config(&mut config, Some(agent_role)).await {
        Ok(()) => Ok(config),
        Err(err) if is_unknown_agent_type_error(&err) => {
            let mut last_err = err;
            for cwd in cwd_candidates.into_iter().skip(1) {
                let mut config = config_manager
                    .load_for_cwd(
                        request_overrides.clone(),
                        typesafe_overrides.clone(),
                        Some(cwd),
                    )
                    .await
                    .map_err(|err| config_load_error(&err))?;
                if let Some(layers) = live_layers {
                    config = config_manager.retain_live_caller_capability_flags(config, layers, typesafe_overrides.clone())
                        .await.map_err(|err| config_load_error(&err))?;
                }
                if clear_reasoning_effort {
                    config.model_reasoning_effort = None;
                }
                match codex_agent_runtime::apply_role_to_config(&mut config, Some(agent_role)).await
                {
                    Ok(()) => return Ok(config),
                    Err(err) if is_unknown_agent_type_error(&err) => {
                        last_err = err;
                    }
                    Err(err) => return Err(invalid_request(err)),
                }
            }
            Err(invalid_request(last_err))
        }
        Err(err) => Err(invalid_request(err)),
    }
}

fn resume_config_cwd_candidates(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for cwd in [
        thread_history.session_cwd(),
        persisted_metadata.map(|metadata| metadata.cwd.clone()),
        stored_thread_cwd.cloned(),
    ]
    .into_iter()
    .flatten()
    {
        if !candidates.iter().any(|candidate| candidate == &cwd) {
            candidates.push(cwd);
        }
    }
    candidates
}

fn resume_agent_role_cwd_candidates(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for cwd in [
        persisted_metadata.map(|metadata| metadata.cwd.clone()),
        stored_thread_cwd.cloned(),
        thread_history.session_cwd(),
    ]
    .into_iter()
    .flatten()
    {
        if !candidates.iter().any(|candidate| candidate == &cwd) {
            candidates.push(cwd);
        }
    }
    candidates
}

fn is_unknown_agent_type_error(err: &str) -> bool {
    err.starts_with("unknown agent_type ")
}

pub(super) fn merge_persisted_resume_metadata(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    persisted_metadata: &ThreadMetadata,
) {
    let stale_projection_replayed =
        persisted_metadata
            .run_config
            .as_ref()
            .is_some_and(|run_config| {
                resume_request_replays_stale_model_projection(
                    request_overrides.as_ref(),
                    typesafe_overrides,
                    persisted_metadata,
                    run_config,
                )
            });
    if stale_projection_replayed
        || !has_model_resume_override(request_overrides.as_ref(), typesafe_overrides)
    {
        if let Some(run_config) = persisted_metadata.run_config.as_ref() {
            typesafe_overrides.model = Some(run_config.model.clone());
            typesafe_overrides.model_provider = Some(run_config.model_provider.clone());
            typesafe_overrides.service_tier = Some(run_config.service_tier.clone());
            request_overrides.get_or_insert_with(HashMap::new).insert(
                "model_reasoning_effort".to_string(),
                run_config
                    .reasoning_effort
                    .map(|effort| serde_json::Value::String(effort.to_string()))
                    .unwrap_or(serde_json::Value::Null),
            );
        } else {
            typesafe_overrides.model = persisted_metadata.model.clone();
            typesafe_overrides.model_provider = Some(persisted_metadata.model_provider.clone());

            if let Some(reasoning_effort) = persisted_metadata.reasoning_effort {
                request_overrides.get_or_insert_with(HashMap::new).insert(
                    "model_reasoning_effort".to_string(),
                    serde_json::Value::String(reasoning_effort.to_string()),
                );
            }
        }
    }

    if typesafe_overrides.approval_policy.is_none()
        && let Some(approval_policy) = parse_persisted_enum::<protocol::protocol::AskForApproval>(
            &persisted_metadata.approval_mode,
        )
    {
        typesafe_overrides.approval_policy = Some(approval_policy);
    }

    if typesafe_overrides.sandbox_mode.is_none()
        && typesafe_overrides.permission_profile.is_none()
        && typesafe_overrides.default_permissions.is_none()
    {
        typesafe_overrides.sandbox_mode =
            parse_persisted_enum::<protocol::config_types::SandboxMode>(
                &persisted_metadata.sandbox_policy,
            )
            .or_else(|| {
                parse_persisted_enum::<protocol::protocol::SandboxPolicy>(
                    &persisted_metadata.sandbox_policy,
                )
                .map(|sandbox_policy| match sandbox_policy {
                    protocol::protocol::SandboxPolicy::ReadOnly { .. } => {
                        protocol::config_types::SandboxMode::ReadOnly
                    }
                    protocol::protocol::SandboxPolicy::WorkspaceWrite { .. } => {
                        protocol::config_types::SandboxMode::WorkspaceWrite
                    }
                    protocol::protocol::SandboxPolicy::DangerFullAccess
                    | protocol::protocol::SandboxPolicy::ExternalSandbox { .. } => {
                        protocol::config_types::SandboxMode::DangerFullAccess
                    }
                })
            });
    }
}

pub(super) fn merge_persisted_resume_metadata_from_history(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    persisted_metadata: &mut ThreadMetadata,
    thread_history: &InitialHistory,
) -> bool {
    let rollout_items: &[RolloutItem] = match thread_history {
        InitialHistory::New | InitialHistory::Cleared => &[],
        InitialHistory::Resumed(resumed) => resumed.history.as_slice(),
        InitialHistory::Forked(items) => items.as_slice(),
    };
    let latest_run_config = latest_thread_run_config(rollout_items);
    let run_config_changed = latest_run_config
        .as_ref()
        .is_some_and(|run_config| persisted_metadata.run_config.as_ref() != Some(run_config));
    if let Some(run_config) = latest_run_config {
        persisted_metadata.run_config = Some(run_config);
    }
    merge_persisted_resume_metadata(request_overrides, typesafe_overrides, persisted_metadata);
    let projection_changed = reconcile_thread_metadata_with_run_config(persisted_metadata);
    run_config_changed || projection_changed
}

pub(super) fn latest_thread_run_config(
    items: &[RolloutItem],
) -> Option<protocol::protocol::ThreadRunConfig> {
    items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)) => {
            Some(event.run_config.clone())
        }
        _ => None,
    })
}

fn parse_persisted_enum<T>(value: &str) -> Option<T>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_str(value)
        .or_else(|_| serde_json::from_value(serde_json::Value::String(value.to_string())))
        .ok()
}

fn normalize_thread_list_cwd_filters(
    cwd: Option<ThreadListCwdFilter>,
) -> Result<Option<Vec<PathBuf>>, JSONRPCErrorError> {
    let Some(cwd) = cwd else {
        return Ok(None);
    };

    let cwds = match cwd {
        ThreadListCwdFilter::One(cwd) => vec![cwd],
        ThreadListCwdFilter::Many(cwds) => cwds,
    };
    let mut normalized_cwds = Vec::with_capacity(cwds.len());
    for cwd in cwds {
        let cwd = AbsolutePathBuf::relative_to_current_dir(cwd.as_str())
            .map(AbsolutePathBuf::into_path_buf)
            .map_err(|err| {
                invalid_params(format!("invalid thread/list cwd filter `{cwd}`: {err}"))
            })?;
        normalized_cwds.push(cwd);
    }

    Ok(Some(normalized_cwds))
}

fn has_model_resume_override(
    request_overrides: Option<&HashMap<String, serde_json::Value>>,
    typesafe_overrides: &ConfigOverrides,
) -> bool {
    typesafe_overrides.model.is_some()
        || typesafe_overrides.model_provider.is_some()
        || typesafe_overrides.service_tier.is_some()
        || request_overrides.is_some_and(|overrides| overrides.contains_key("model"))
        || request_overrides
            .is_some_and(|overrides| overrides.contains_key("model_reasoning_effort"))
}

fn resume_request_replays_stale_model_projection(
    request_overrides: Option<&HashMap<String, serde_json::Value>>,
    typesafe_overrides: &ConfigOverrides,
    persisted_metadata: &ThreadMetadata,
    run_config: &protocol::protocol::ThreadRunConfig,
) -> bool {
    if persisted_metadata.model.as_deref() == Some(run_config.model.as_str())
        && persisted_metadata.model_provider == run_config.model_provider
    {
        return false;
    }
    let requested_model = typesafe_overrides.model.as_deref().or_else(|| {
        request_overrides
            .and_then(|overrides| overrides.get("model"))
            .and_then(serde_json::Value::as_str)
    });
    let requested_provider = typesafe_overrides.model_provider.as_deref();
    let reasoning_effort_matches = request_overrides
        .and_then(|overrides| overrides.get("model_reasoning_effort"))
        .is_none_or(|value| match value {
            serde_json::Value::Null => run_config.reasoning_effort.is_none(),
            serde_json::Value::String(value) => run_config
                .reasoning_effort
                .is_some_and(|effort| effort.to_string() == *value),
            _ => false,
        });
    requested_model.is_some_and(|model| persisted_metadata.model.as_deref() == Some(model))
        && requested_provider.is_some_and(|provider| persisted_metadata.model_provider == provider)
        && reasoning_effort_matches
        && typesafe_overrides
            .service_tier
            .as_ref()
            .is_none_or(|service_tier| service_tier == &run_config.service_tier)
}

fn reconcile_thread_metadata_with_run_config(metadata: &mut ThreadMetadata) -> bool {
    let Some(run_config) = metadata.run_config.as_ref() else {
        return false;
    };
    let changed = metadata.model.as_deref() != Some(run_config.model.as_str())
        || metadata.model_provider != run_config.model_provider
        || metadata.reasoning_effort != run_config.reasoning_effort;
    if changed {
        metadata.model = Some(run_config.model.clone());
        metadata.model_provider = run_config.model_provider.clone();
        metadata.reasoning_effort = run_config.reasoning_effort;
    }
    changed
}

pub(super) async fn persist_reconciled_thread_run_config(
    thread_store: &Arc<dyn ThreadStore>,
    metadata: &ThreadMetadata,
) -> Result<(), JSONRPCErrorError> {
    let Some(run_config) = metadata.run_config.clone() else {
        return Ok(());
    };
    thread_store
        .update_thread_metadata(thread_store::UpdateThreadMetadataParams {
            thread_id: metadata.id,
            patch: StoreThreadMetadataPatch {
                run_config: Some(run_config),
                ..Default::default()
            },
            include_archived: true,
        })
        .await
        .map(|_| ())
        .map_err(|err| {
            internal_error(format!(
                "failed to reconcile persisted run config for thread {}: {err}",
                metadata.id
            ))
        })
}

fn validate_dynamic_tools(tools: &[ApiDynamicToolSpec]) -> Result<(), String> {
    const DYNAMIC_TOOL_NAME_MAX_LEN: usize = 128;
    const DYNAMIC_TOOL_NAMESPACE_MAX_LEN: usize = 64;
    const DYNAMIC_TOOL_IDENTIFIER_PATTERN: &str = "^[a-zA-Z0-9_-]+$";
    const RESERVED_RESPONSES_NAMESPACES: &[&str] = &[
        "api_tool",
        "browser",
        "computer",
        "container",
        "file_search",
        "functions",
        "image_gen",
        "multi_tool_use",
        "python",
        "python_user_visible",
        "submodel_delegator",
        "terminal",
        "tool_search",
        "web",
    ];
    const RESERVED_HOST_NAMESPACES: &[&str] = &["codex_app"];

    fn escape_identifier_for_error(value: &str) -> String {
        value.escape_default().to_string()
    }

    fn validate_dynamic_tool_identifier(
        value: &str,
        label: &str,
        max_len: usize,
    ) -> Result<(), String> {
        if !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(format!(
                "{label} must match {DYNAMIC_TOOL_IDENTIFIER_PATTERN} to match Responses API: {}",
                escape_identifier_for_error(value),
            ));
        }
        if value.chars().count() > max_len {
            return Err(format!(
                "{label} must be at most {max_len} characters to match Responses API: {}",
                escape_identifier_for_error(value),
            ));
        }
        Ok(())
    }

    let mut seen = HashSet::new();
    for tool in tools {
        let name = tool.name.trim();
        if name.is_empty() {
            return Err("dynamic tool name must not be empty".to_string());
        }
        if name != tool.name {
            return Err(format!(
                "dynamic tool name has leading/trailing whitespace: {}",
                escape_identifier_for_error(&tool.name),
            ));
        }
        validate_dynamic_tool_identifier(name, "dynamic tool name", DYNAMIC_TOOL_NAME_MAX_LEN)?;
        if name == "mcp" || name.starts_with("mcp__") {
            return Err(format!("dynamic tool name is reserved: {name}"));
        }
        let namespace = tool.namespace.as_deref().map(str::trim);
        if let Some(namespace) = namespace {
            if namespace.is_empty() {
                return Err(format!(
                    "dynamic tool namespace must not be empty for {name}"
                ));
            }
            if Some(namespace) != tool.namespace.as_deref() {
                return Err(format!(
                    "dynamic tool namespace has leading/trailing whitespace for {name}: {namespace}",
                    name = escape_identifier_for_error(name),
                    namespace = escape_identifier_for_error(namespace),
                ));
            }
            validate_dynamic_tool_identifier(
                namespace,
                "dynamic tool namespace",
                DYNAMIC_TOOL_NAMESPACE_MAX_LEN,
            )?;
            if namespace == "mcp" || namespace.starts_with("mcp__") {
                return Err(format!(
                    "dynamic tool namespace is reserved for {name}: {namespace}"
                ));
            }
            if RESERVED_HOST_NAMESPACES.contains(&namespace) {
                return Err(format!(
                    "dynamic tool namespace is reserved by Morpheus for {name}: {namespace}",
                ));
            }
            if RESERVED_RESPONSES_NAMESPACES.contains(&namespace) {
                return Err(format!(
                    "dynamic tool namespace collides with a reserved Responses API namespace for {name}: {namespace}",
                ));
            }
        }
        if !seen.insert((namespace, name)) {
            if let Some(namespace) = namespace {
                return Err(format!(
                    "duplicate dynamic tool name in namespace {namespace}: {name}"
                ));
            }
            return Err(format!("duplicate dynamic tool name: {name}"));
        }
        if tool.defer_loading && namespace.is_none() {
            return Err(format!(
                "deferred dynamic tool must include a namespace: {name}"
            ));
        }

        if let Err(err) = tool_service_api::parse_tool_input_schema(&tool.input_schema) {
            return Err(format!(
                "dynamic tool input schema is not supported for {name}: {err}"
            ));
        }
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct ThreadRequestProcessor {
    pub(super) native_thread_creation: Arc<dyn NativeThreadCreationRuntime>,
    pub(super) external_thread_runtime: Arc<dyn thread_service_api::ExternalThreadRuntime>,
    pub(super) thread_provider_catalog: Arc<dyn thread_service_api::ThreadProviderCatalogRuntime>,
    pub(super) environment_runtime: Arc<dyn NativeThreadEnvironmentRuntime>,
    pub(super) live_thread_listener: Arc<dyn LiveThreadListenerRuntime>,
    pub(super) live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    pub(super) live_thread_command: Arc<dyn LiveThreadCommandRuntime>,
    pub(super) live_thread_skill_watch: Arc<dyn LiveThreadSkillWatchRuntime>,
    pub(super) live_thread_history: Arc<dyn LiveThreadHistoryRuntime>,
    pub(super) live_thread_presentation: Arc<dyn thread_service_api::LiveThreadPresentationRuntime>,
    pub(super) live_thread_usage: Arc<dyn LiveThreadUsageRuntime>,
    pub(super) live_thread_goal: Arc<dyn LiveThreadGoalRuntime>,
    pub(super) live_thread_elicitation: Arc<dyn LiveThreadElicitationRuntime>,
    pub(super) live_thread_turn: Arc<dyn LiveThreadTurnRuntime>,
    pub(super) persisted_thread_metadata_runtime: Arc<dyn PersistedThreadMetadataRuntime>,
    pub(super) thread_agent_directory_runtime:
        Arc<dyn thread_service_api::ThreadAgentDirectoryRuntime>,
    pub(super) thread_agent_deletion_runtime:
        Arc<dyn thread_service_api::ThreadAgentDeletionRuntime>,
    pub(super) persisted_thread_provider_facts_runtime:
        Arc<dyn thread_service_api::PersistedThreadProviderFactsRuntime>,
    pub(super) thread_lifecycle_runtime: Arc<dyn thread_service_api::ThreadLifecycleRuntime>,
    pub(super) outgoing: Arc<OutgoingMessageSender>,
    pub(super) arg0_paths: Arg0DispatchPaths,
    pub(super) config: Arc<Config>,
    pub(super) config_manager: ConfigManager,
    pub(super) thread_store: Arc<dyn ThreadStore>,
    pub(super) pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    pub(super) thread_state_manager: ThreadStateManager,
    pub(super) thread_watch_manager: ThreadWatchManager,
    pub(super) thread_list_state_permit: Arc<Semaphore>,
    pub(super) thread_goal_processor: ThreadGoalRequestProcessor,
    pub(super) state_db: Option<StateDbHandle>,
    pub(super) skills_watcher: Arc<SkillsWatcher>,
    pub(super) background_tasks: TaskTracker,
}

impl ThreadRequestProcessor {
    #[cfg(test)]
    pub(crate) fn watch_manager_for_tests(&self) -> ThreadWatchManager {
        self.thread_watch_manager.clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        thread_service: Arc<ThreadService>,
        outgoing: Arc<OutgoingMessageSender>,
        arg0_paths: Arg0DispatchPaths,
        config: Arc<Config>,
        config_manager: ConfigManager,
        thread_store: Arc<dyn ThreadStore>,
        pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
        thread_state_manager: ThreadStateManager,
        thread_watch_manager: ThreadWatchManager,
        thread_list_state_permit: Arc<Semaphore>,
        thread_goal_processor: ThreadGoalRequestProcessor,
        state_db: Option<StateDbHandle>,
        skills_watcher: Arc<SkillsWatcher>,
    ) -> Self {
        Self {
            native_thread_creation: thread_service.clone(),
            external_thread_runtime: thread_service.clone(),
            thread_provider_catalog: thread_service.clone(),
            environment_runtime: thread_service.clone(),
            live_thread_listener: thread_service.clone(),
            live_thread_inspection: thread_service.clone(),
            live_thread_command: thread_service.clone(),
            live_thread_skill_watch: thread_service.clone(),
            live_thread_history: thread_service.clone(),
            live_thread_presentation: thread_service.clone(),
            live_thread_usage: thread_service.clone(),
            live_thread_goal: thread_service.clone(),
            live_thread_elicitation: thread_service.clone(),
            live_thread_turn: thread_service.clone(),
            persisted_thread_metadata_runtime: thread_service.clone(),
            thread_agent_directory_runtime: thread_service.clone(),
            thread_agent_deletion_runtime: thread_service.clone(),
            persisted_thread_provider_facts_runtime: thread_service.clone(),
            thread_lifecycle_runtime: thread_service,
            outgoing,
            arg0_paths,
            config,
            config_manager,
            thread_store,
            pending_thread_unloads,
            thread_state_manager,
            thread_watch_manager,
            thread_list_state_permit,
            thread_goal_processor,
            state_db,
            skills_watcher,
            background_tasks: TaskTracker::new(),
        }
    }

    fn default_thread_list_model_providers(&self) -> Vec<String> {
        let mut providers = vec![self.config.model_provider_id.clone()];
        for provider in self.thread_provider_catalog.list_thread_providers() {
            if provider.kind == thread_service_api::ThreadProviderRuntimeKind::ExternalCli
                && !providers.iter().any(|existing| existing == &provider.id)
            {
                providers.push(provider.id);
            }
        }
        providers
    }

    pub(crate) async fn thread_start(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadStartParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        request_context: RequestContext,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_start_inner(
            request_id,
            params,
            app_server_client_name,
            app_server_client_version,
            request_context,
        )
        .await
        .map(|()| None)
    }

    pub(crate) async fn thread_unsubscribe(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadUnsubscribeParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_unsubscribe_response_inner(params, request_id.connection_id)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_resume(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadResumeParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_resume_inner(
            request_id,
            params,
            app_server_client_name,
            app_server_client_version,
        )
        .await
        .map(|()| None)
    }

    pub(crate) async fn restore_active_event_subscription_threads_on_startup(&self) {
        self.restore_active_event_subscription_threads_on_startup_inner()
            .await;
    }

    pub(crate) async fn thread_fork(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadForkParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_fork_inner(
            request_id,
            params,
            app_server_client_name,
            app_server_client_version,
        )
        .await
        .map(|()| None)
    }

    pub(crate) async fn thread_archive(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadArchiveParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        match self.thread_archive_inner(params).await {
            Ok((response, archived_thread_ids)) => {
                self.outgoing
                    .send_response(request_id.clone(), response)
                    .await;
                for thread_id in archived_thread_ids {
                    self.outgoing
                        .send_server_notification(ServerNotification::ThreadArchived(
                            ThreadArchivedNotification { thread_id },
                        ))
                        .await;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn agent_delete(
        &self,
        request_id: ConnectionRequestId,
        params: AgentDeleteParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let response = self.agent_delete_inner(params).await?;
        self.outgoing.send_response(request_id, response).await;
        Ok(None)
    }

    pub(crate) async fn thread_increment_elicitation(
        &self,
        params: ThreadIncrementElicitationParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_increment_elicitation_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_decrement_elicitation(
        &self,
        params: ThreadDecrementElicitationParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_decrement_elicitation_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_set_name(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadSetNameParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let ThreadSetNameParams { thread_id, name } = params;
        let thread_id = ThreadId::from_string(&thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        let Some(name) = thread_service::util::normalize_thread_name(&name) else {
            return Err(invalid_request("thread name must not be empty"));
        };
        let _thread_list_state_permit = self.acquire_thread_list_state_permit().await?;
        let thread_state = self.thread_state_manager.thread_state(thread_id).await;
        let mut thread_state = thread_state.lock().await;
        match self
            .thread_set_name_response_inner(thread_id, name.clone())
            .await
        {
            Ok(response) => {
                self.outgoing
                    .send_response(request_id.clone(), response)
                    .await;
                if thread_state.reconcile_thread_name_projection(Some(name.clone())) {
                    self.outgoing
                        .send_server_notification(ServerNotification::ThreadNameUpdated(
                            ThreadNameUpdatedNotification {
                                thread_id: thread_id.to_string(),
                                thread_name: Some(name),
                            },
                        ))
                        .await;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn thread_metadata_update(
        &self,
        params: ThreadMetadataUpdateParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_metadata_update_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_memory_mode_set(
        &self,
        params: ThreadMemoryModeSetParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_memory_mode_set_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn memory_reset(
        &self,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.memory_reset_response_inner()
            .await
            .map(|response: MemoryResetResponse| Some(response.into()))
    }

    pub(crate) async fn thread_unarchive(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadUnarchiveParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        match self.thread_unarchive_inner(params).await {
            Ok((response, notification)) => {
                self.outgoing
                    .send_response(request_id.clone(), response)
                    .await;
                self.outgoing
                    .send_server_notification(ServerNotification::ThreadUnarchived(notification))
                    .await;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn thread_compact_start(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadCompactStartParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_compact_start_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_background_terminals_clean(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadBackgroundTerminalsCleanParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_background_terminals_clean_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_rollback(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRollbackParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_rollback_inner(request_id, params)
            .await
            .map(|()| None)
    }

    pub(crate) async fn thread_list(
        &self,
        params: ThreadListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_list_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_loaded_list(
        &self,
        params: ThreadLoadedListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_loaded_list_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_read(
        &self,
        params: ThreadReadParams,
        connection_id: ConnectionId,
        queue_wait: std::time::Duration,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let started = std::time::Instant::now();
        let thread_id = protocol::ThreadId::from_string(&params.thread_id)
            .ok().map(|id| id.to_string());
        let include_turns = params.include_turns;
        let mut phases = ThreadReadTimings::default();
        let result = self.thread_read_response_inner(params, connection_id, &mut phases).await;
        let handler_ms = started.elapsed().as_secs_f64() * 1000.0;
        let queue_wait_ms = queue_wait.as_secs_f64() * 1000.0;
        macro_rules! summary {
            ($level:expr) => {
                tracing::event!(
                    target: "app_server.performance", $level,
                    event = "thread_read_completed", rpc_method = "thread/read",
                    thread_id = thread_id.as_deref(), include_turns, queue_wait_ms, handler_ms,
                    total_to_handler_complete_ms = handler_ms + queue_wait_ms,
                    auto_resume_ms = phases.auto_resume.map(|d| d.as_secs_f64() * 1000.0),
                    listener_ms = phases.listener.map(|d| d.as_secs_f64() * 1000.0),
                    view_ms = phases.view.map(|d| d.as_secs_f64() * 1000.0),
                    persisted_history_ms = phases.persisted_history.map(|d| d.as_secs_f64() * 1000.0),
                    projected_resume_applied = phases.projected_resume_applied,
                    failed = result.is_err(),
                    "thread read handler complete before response enqueue"
                );
            };
        }
        if handler_ms + queue_wait_ms >= 200.0 {
            summary!(tracing::Level::WARN);
        } else {
            summary!(tracing::Level::INFO);
        }
        result.map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_run_config_set(
        &self,
        params: ThreadRunConfigSetParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        self.live_thread_turn
            .update_live_thread_run_config(thread_id, params.run_config.clone())
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                CodexErr::InvalidRequest(message) => invalid_request(message),
                err => internal_error(format!("failed to update thread run config: {err}")),
            })?;
        Ok(Some(
            ThreadRunConfigSetResponse {
                run_config: params.run_config,
            }
            .into(),
        ))
    }

    pub(crate) async fn thread_turns_list(
        &self,
        params: ThreadTurnsListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_turns_list_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_turns_items_list(
        &self,
        _params: ThreadTurnsItemsListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        Err(method_not_found(
            "thread/turns/items/list is not supported yet",
        ))
    }

    pub(crate) async fn thread_shell_command(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadShellCommandParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_shell_command_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_approve_guardian_denied_action(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadApproveGuardianDeniedActionParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_approve_guardian_denied_action_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }
}

#[cfg(test)]
#[path = "thread_processor_tests.rs"]
mod thread_processor_tests;

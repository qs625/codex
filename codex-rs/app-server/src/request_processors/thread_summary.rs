use super::*;

pub(super) fn with_thread_spawn_agent_metadata(
    source: protocol::protocol::SessionSource,
    agent_nickname: Option<String>,
    agent_role: Option<String>,
    agent_path: Option<String>,
) -> protocol::protocol::SessionSource {
    if agent_nickname.is_none() && agent_role.is_none() && agent_path.is_none() {
        return source;
    }

    let stored_agent_path = agent_path.and_then(|path| match protocol::AgentPath::try_from(path) {
        Ok(path) => Some(path),
        Err(err) => {
            warn!("stored thread agent_path is invalid and will be ignored: {err}");
            None
        }
    });

    match source {
        protocol::protocol::SessionSource::SubAgent(
            protocol::protocol::SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth,
                agent_path: existing_agent_path,
                agent_nickname: existing_agent_nickname,
                agent_role: existing_agent_role,
            },
        ) => protocol::protocol::SessionSource::SubAgent(
            protocol::protocol::SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth,
                agent_path: existing_agent_path.or(stored_agent_path),
                agent_nickname: agent_nickname.or(existing_agent_nickname),
                agent_role: agent_role.or(existing_agent_role),
            },
        ),
        _ => source,
    }
}

pub(super) fn thread_response_active_permission_profile(
    active_permission_profile: Option<protocol::models::ActivePermissionProfile>,
) -> Option<app_server_protocol::ActivePermissionProfile> {
    active_permission_profile.map(Into::into)
}

pub(super) fn apply_permission_profile_selection_to_config_overrides(
    overrides: &mut ConfigOverrides,
    permissions: Option<PermissionProfileSelectionParams>,
) {
    let Some(selection) = permissions else {
        return;
    };
    overrides.default_permissions = Some(selection.id().to_string());
    if selection.legacy_additional_writable_roots().is_empty() {
        return;
    }

    let legacy_roots = selection
        .legacy_additional_writable_roots()
        .iter()
        .map(AbsolutePathBuf::to_path_buf);
    if let Some(workspace_roots) = overrides.workspace_roots.as_mut() {
        workspace_roots.extend(legacy_roots);
    } else {
        overrides.additional_writable_roots.extend(legacy_roots);
    }
}

pub(super) fn thread_response_sandbox_policy(
    permission_profile: &protocol::models::PermissionProfile,
    cwd: &Path,
) -> app_server_protocol::SandboxPolicy {
    let file_system_policy = permission_profile.file_system_sandbox_policy();
    let sandbox_policy = codex_sandboxing_api::compatibility_sandbox_policy_for_permission_profile(
        permission_profile,
        &file_system_policy,
        permission_profile.network_sandbox_policy(),
        cwd,
    );
    sandbox_policy.into()
}

pub(super) fn thread_started_notification(mut thread: Thread) -> ThreadStartedNotification {
    thread.turns.clear();
    ThreadStartedNotification { thread }
}

pub(super) fn thread_started_notification_with_turns(thread: Thread) -> ThreadStartedNotification {
    ThreadStartedNotification { thread }
}

#[cfg(test)]
#[path = "thread_summary_tests.rs"]
mod thread_summary_tests;

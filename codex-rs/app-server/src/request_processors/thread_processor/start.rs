use super::listing::project_thread_from_runtime_snapshots;
use super::*;
use crate::request_processors::thread_processor::ops::ThreadStartAgent;
use crate::request_processors::thread_processor::ops::parse_thread_start_agent;
use codex_agent_runtime::AgentMetadata;
use futures::StreamExt;
use protocol::AgentPath;
use std::future::Future;

const STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY: usize = 8;

enum NativeResumeOutcome {
    Declined,
    Finished(Result<Option<protocol::protocol::ThreadRunConfig>, JSONRPCErrorError>),
}

/// Result of ensuring a thread is loaded for `thread/read`.
///
/// `restart_history` is `Some` only when a cold full resume parsed the segment
/// in this call *and* the caller asked for it; the caller then uses it instead
/// of scanning the rollout again. It is `None` on the warm (already-loaded)
/// path, where the caller reads the restart history through the stat-keyed
/// cache as before, and for a cold read that will not return turns.
pub(super) struct NativeReadRefresh {
    pub(super) run_config: Option<protocol::protocol::ThreadRunConfig>,
    pub(super) restart_history: Option<Vec<app_server_protocol::RuntimeRestartHistoryEvent>>,
}

/// Derive the runtime-restart history from a parsed resume, only when asked.
///
/// An `include_turns` `thread/read` asks for it so it can skip a second segment
/// scan; startup subscription restore only needs the run config, so it pays no
/// O(n) projection over the whole parsed history.
fn restart_history_for_refresh(
    history: Option<&thread_store_api::StoredThreadHistory>,
    derive_restart_history: bool,
) -> Option<Vec<app_server_protocol::RuntimeRestartHistoryEvent>> {
    if !derive_restart_history {
        return None;
    }
    history.map(|history| super::listing::runtime_restart_history(&history.items))
}

/// Whether a cold `thread/read` should project the restart history from its
/// resume parse.
///
/// Only a read that returns turns consumes the projection; a metadata-only read
/// discards it, so deriving it there would be pure cost. The cold-read call
/// site must derive through this helper rather than inlining `true`: the unit
/// test pins this helper's semantics, and it is the single place that encodes
/// the "only for include_turns" rule.
fn derive_restart_history_for_read(include_turns: bool) -> bool {
    include_turns
}

/// Pick the thread id whose lifecycle lock a `thread/resume` must hold.
///
/// The lock key must be the thread the request actually establishes live state
/// for. In path mode that is the *resolved stored thread id*, which can differ
/// from the request id (path overrides the id); the caller passes it as
/// `resolved_stored_id`. Everywhere else the request id is the real id. Using
/// the request id in path mode would leave the real thread unprotected and
/// shrink the former global permit's scope, so path mode must win here even when
/// the request id parses to a valid but different thread.
fn resolve_resume_lifecycle_thread_id(
    resolved_stored_id: Option<protocol::ThreadId>,
    request_thread_id: &str,
) -> Option<protocol::ThreadId> {
    resolved_stored_id.or_else(|| protocol::ThreadId::from_string(request_thread_id).ok())
}

#[cfg(test)]
#[test]
fn restart_history_is_derived_only_when_requested() {
    use protocol::protocol::EventMsg;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::TurnStartedEvent;

    let history = thread_store_api::StoredThreadHistory {
        thread_id: protocol::ThreadId::new(),
        items: vec![RolloutItem::EventMsg(EventMsg::TurnStarted(
            TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: None,
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            },
        ))],
    };

    // Startup subscription restore passes false: no O(n) projection over the
    // whole parsed history, and the field stays None.
    assert_eq!(restart_history_for_refresh(Some(&history), false), None);
    // thread/read passes true: it derives the projection from the same parse.
    let derived = restart_history_for_refresh(Some(&history), true)
        .expect("thread/read derives restart history");
    assert_eq!(derived.len(), 1);
    // No history at all (nothing parsed) yields None regardless of the flag.
    assert_eq!(restart_history_for_refresh(None, true), None);
}

#[cfg(test)]
#[test]
fn restart_history_is_not_derived_for_a_metadata_only_read() {
    // The cold-read wiring passes `derive_restart_history_for_read(include_turns)`
    // here; pin that a metadata-only read derives nothing.
    assert!(!derive_restart_history_for_read(false));
    assert!(derive_restart_history_for_read(true));
}

#[cfg(test)]
#[test]
fn resume_lifecycle_lock_prefers_resolved_path_thread_over_request_id() {
    let resolved = protocol::ThreadId::new();
    let request = protocol::ThreadId::new();
    assert_ne!(resolved, request);
    let request_str = request.to_string();

    // Path mode: the resolved stored thread id wins even though the request id
    // is itself a valid, different id. This is the regression guard for the
    // path-mode lock-key bug (locking the request id left the real thread
    // unprotected).
    assert_eq!(
        resolve_resume_lifecycle_thread_id(Some(resolved), &request_str),
        Some(resolved),
    );

    // Non-path resume: no resolved id, so the request id is the lock key.
    assert_eq!(
        resolve_resume_lifecycle_thread_id(None, &request_str),
        Some(request),
    );

    // Unparseable request id with no resolved thread: nothing to lock by.
    assert_eq!(
        resolve_resume_lifecycle_thread_id(None, "not-a-valid-thread-id"),
        None,
    );
}

async fn consume_bounded_unordered<I, F, Fut, T, H>(
    items: I,
    limit: usize,
    attempt: F,
    mut consume: H,
) where
    I: IntoIterator,
    F: FnMut(I::Item) -> Fut,
    Fut: Future<Output = T>,
    H: FnMut(T),
{
    debug_assert!(limit > 0);
    futures::stream::iter(items)
        .map(attempt)
        .buffer_unordered(limit)
        .for_each(|output| {
            consume(output);
            std::future::ready(())
        })
        .await;
}

fn resolve_root_thread_provider(
    catalog_runtime: &dyn thread_service_api::ThreadProviderCatalogRuntime,
    thread_provider: Option<&str>,
    capability: thread_service_api::ThreadProviderRootCapability,
) -> Result<thread_service_api::RootThreadProviderRoute, JSONRPCErrorError> {
    catalog_runtime
        .resolve_root_thread_provider(thread_provider, capability)
        .map_err(|error| match error {
            thread_service_api::RootThreadProviderResolutionError::UnknownProvider {
                provider_id,
                capability,
            } => invalid_request(format!(
                "unknown thread provider '{provider_id}' for {}",
                capability.method()
            )),
            thread_service_api::RootThreadProviderResolutionError::UnsupportedCapability {
                provider_id,
                capability,
            } => invalid_request(format!(
                "thread provider '{provider_id}' is advertised but does not support {} yet",
                capability.method()
            )),
        })
}

fn reject_unsupported_external_root_thread_provider(
    catalog_runtime: &dyn thread_service_api::ThreadProviderCatalogRuntime,
    thread_provider: &str,
    capability: thread_service_api::ThreadProviderRootCapability,
) -> Result<(), JSONRPCErrorError> {
    if is_external_cli_thread_provider_id(thread_provider) {
        resolve_root_thread_provider(catalog_runtime, Some(thread_provider), capability)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_external_root_start_params(
    approvals_reviewer: Option<app_server_protocol::ApprovalsReviewer>,
    dynamic_tools: &Option<Vec<ApiDynamicToolSpec>>,
    session_start_source: Option<app_server_protocol::ThreadStartSource>,
    environments: &Option<Vec<app_server_protocol::TurnEnvironmentParams>>,
    service_name: &Option<String>,
) -> Result<(), JSONRPCErrorError> {
    if approvals_reviewer.is_some() {
        return Err(invalid_request(
            "external root thread/start does not support approval reviewer overrides yet",
        ));
    }
    if dynamic_tools
        .as_ref()
        .is_some_and(|dynamic_tools| !dynamic_tools.is_empty())
    {
        return Err(invalid_request(
            "external root thread/start does not support dynamic tools yet",
        ));
    }
    if matches!(
        session_start_source,
        Some(app_server_protocol::ThreadStartSource::Clear)
    ) {
        return Err(invalid_request(
            "external root thread/start does not support clear history start yet",
        ));
    }
    if environments.is_some() {
        return Err(invalid_request(
            "external root thread/start does not support environments yet",
        ));
    }
    if service_name.is_some() {
        return Err(invalid_request(
            "external root thread/start does not support serviceName metrics override yet",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod root_thread_provider_route_tests {
    use super::*;
    use crate::error_code::INVALID_REQUEST_ERROR_CODE;
    use codex_utils_absolute_path::test_support::PathBufExt;
    use serde_json::json;
    use thread_service_api::ThreadProviderCatalogRuntime;

    struct FakeThreadProviderCatalog;

    impl thread_service_api::ThreadProviderCatalogRuntime for FakeThreadProviderCatalog {
        fn list_thread_providers(
            &self,
        ) -> Vec<thread_service_api::ThreadProviderRuntimeDescriptor> {
            vec![
                thread_service_api::ThreadProviderRuntimeDescriptor {
                    id: "native".to_string(),
                    display_name: "Morpheus".to_string(),
                    description: "Native runtime".to_string(),
                    kind: thread_service_api::ThreadProviderRuntimeKind::Native,
                    external_root_provider: None,
                    capabilities: thread_service_api::ThreadProviderRuntimeCapabilities {
                        start_thread: true,
                        send_input: true,
                        close_thread: true,
                        list_children: true,
                        restore_thread: true,
                        restore_snapshot: true,
                        event_stream: true,
                        spawn_child: true,
                        compact: true,
                        workflow: true,
                        poll_event: true,
                        command_session: true,
                        permissions: true,
                        dynamic_tools: true,
                        fork_thread: true,
                    },
                },
                external_provider(
                    thread_service_api::ExternalRootThreadProvider::ClaudeCli,
                    "claude_cli",
                ),
                external_provider(
                    thread_service_api::ExternalRootThreadProvider::Opencode,
                    "opencode",
                ),
                external_provider(
                    thread_service_api::ExternalRootThreadProvider::CodexCli,
                    "codex_cli",
                ),
            ]
        }

        fn resolve_root_thread_provider(
            &self,
            provider_id: Option<&str>,
            capability: thread_service_api::ThreadProviderRootCapability,
        ) -> Result<
            thread_service_api::RootThreadProviderRoute,
            thread_service_api::RootThreadProviderResolutionError,
        > {
            let Some(provider_id) = provider_id else {
                return Ok(thread_service_api::RootThreadProviderRoute::Native);
            };
            let Some(descriptor) = self
                .list_thread_providers()
                .into_iter()
                .find(|descriptor| descriptor.id == provider_id)
            else {
                return Err(
                    thread_service_api::RootThreadProviderResolutionError::UnknownProvider {
                        provider_id: provider_id.to_string(),
                        capability,
                    },
                );
            };
            if !descriptor.capabilities.supports_root_capability(capability) {
                return Err(
                    thread_service_api::RootThreadProviderResolutionError::UnsupportedCapability {
                        provider_id: descriptor.id,
                        capability,
                    },
                );
            }
            Ok(match descriptor.external_root_provider {
                Some(provider) => thread_service_api::RootThreadProviderRoute::External(provider),
                None => thread_service_api::RootThreadProviderRoute::Native,
            })
        }
    }

    fn external_provider(
        provider: thread_service_api::ExternalRootThreadProvider,
        id: &str,
    ) -> thread_service_api::ThreadProviderRuntimeDescriptor {
        thread_service_api::ThreadProviderRuntimeDescriptor {
            id: id.to_string(),
            display_name: id.to_string(),
            description: "External test provider".to_string(),
            kind: thread_service_api::ThreadProviderRuntimeKind::ExternalCli,
            external_root_provider: Some(provider),
            capabilities: thread_service_api::ThreadProviderRuntimeCapabilities {
                start_thread: true,
                send_input: true,
                close_thread: true,
                list_children: true,
                restore_thread: false,
                restore_snapshot: true,
                event_stream: true,
                spawn_child: true,
                compact: false,
                workflow: false,
                poll_event: true,
                command_session: false,
                permissions: false,
                dynamic_tools: false,
                fork_thread: false,
            },
        }
    }

    #[test]
    fn resolves_missing_and_native_provider_to_native_route() {
        let catalog = FakeThreadProviderCatalog;
        assert_eq!(
            resolve_root_thread_provider(
                &catalog,
                None,
                thread_service_api::ThreadProviderRootCapability::StartThread,
            )
            .unwrap(),
            thread_service_api::RootThreadProviderRoute::Native
        );
        assert_eq!(
            resolve_root_thread_provider(
                &catalog,
                Some("native"),
                thread_service_api::ThreadProviderRootCapability::StartThread,
            )
            .unwrap(),
            thread_service_api::RootThreadProviderRoute::Native
        );
        assert_eq!(
            resolve_root_thread_provider(
                &catalog,
                Some("native"),
                thread_service_api::ThreadProviderRootCapability::RestoreSnapshot,
            )
            .unwrap(),
            thread_service_api::RootThreadProviderRoute::Native
        );
    }

    #[test]
    fn resolves_advertised_external_provider_for_start_and_snapshot_restore_only() {
        let catalog = FakeThreadProviderCatalog;
        for (provider, expected_route) in [
            (
                "claude_cli",
                thread_service_api::RootThreadProviderRoute::External(
                    thread_service_api::ExternalRootThreadProvider::ClaudeCli,
                ),
            ),
            (
                "opencode",
                thread_service_api::RootThreadProviderRoute::External(
                    thread_service_api::ExternalRootThreadProvider::Opencode,
                ),
            ),
            (
                "codex_cli",
                thread_service_api::RootThreadProviderRoute::External(
                    thread_service_api::ExternalRootThreadProvider::CodexCli,
                ),
            ),
        ] {
            let capabilities = catalog
                .list_thread_providers()
                .into_iter()
                .find(|descriptor| descriptor.id == provider)
                .unwrap_or_else(|| panic!("{provider} should have shared capabilities"))
                .capabilities;
            assert!(capabilities.start_thread);
            assert!(!capabilities.restore_thread);
            assert!(capabilities.restore_snapshot);
            assert!(!capabilities.fork_thread);
            let start_route = resolve_root_thread_provider(
                &catalog,
                Some(provider),
                thread_service_api::ThreadProviderRootCapability::StartThread,
            )
            .unwrap();
            assert_eq!(start_route, expected_route);

            let snapshot_route = resolve_root_thread_provider(
                &catalog,
                Some(provider),
                thread_service_api::ThreadProviderRootCapability::RestoreSnapshot,
            )
            .unwrap();
            assert_eq!(snapshot_route, expected_route);
        }

        for provider in ["claude_cli", "opencode", "codex_cli"] {
            let resume_error = resolve_root_thread_provider(
                &catalog,
                Some(provider),
                thread_service_api::ThreadProviderRootCapability::RestoreThread,
            )
            .unwrap_err();
            assert_eq!(resume_error.code, INVALID_REQUEST_ERROR_CODE);
            assert!(resume_error.message.contains("thread/resume"));

            let fork_error = resolve_root_thread_provider(
                &catalog,
                Some(provider),
                thread_service_api::ThreadProviderRootCapability::ForkThread,
            )
            .unwrap_err();
            assert_eq!(fork_error.code, INVALID_REQUEST_ERROR_CODE);
            assert!(fork_error.message.contains("thread/fork"));
        }
    }

    #[test]
    fn rejects_unknown_root_provider() {
        let catalog = FakeThreadProviderCatalog;
        let error = resolve_root_thread_provider(
            &catalog,
            Some("unknown_provider"),
            thread_service_api::ThreadProviderRootCapability::StartThread,
        )
        .unwrap_err();

        assert_eq!(error.code, INVALID_REQUEST_ERROR_CODE);
        assert_eq!(
            error.message,
            "unknown thread provider 'unknown_provider' for thread/start"
        );
    }

    #[test]
    fn allows_external_root_start_common_unified_params() {
        validate_external_root_start_params(None, &None, None, &None, &None)
            .expect("external root should accept common unified thread/start params");
    }

    #[test]
    fn rejects_external_root_start_truly_unsupported_params() {
        let dynamic_tool = ApiDynamicToolSpec {
            namespace: None,
            name: "demo_tool".to_string(),
            description: "Demo tool".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: false,
        };
        let environment = app_server_protocol::TurnEnvironmentParams {
            environment_id: "env".to_string(),
            cwd: codex_utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
        };

        let cases = [
            (
                Some(app_server_protocol::ApprovalsReviewer::AutoReview),
                None,
                None,
                None,
                None,
                "approval reviewer",
            ),
            (
                None,
                Some(vec![dynamic_tool]),
                None,
                None,
                None,
                "dynamic tools",
            ),
            (
                None,
                None,
                Some(app_server_protocol::ThreadStartSource::Clear),
                None,
                None,
                "clear history",
            ),
            (
                None,
                None,
                None,
                Some(vec![environment]),
                None,
                "environments",
            ),
            (
                None,
                None,
                None,
                None,
                Some("metrics".to_string()),
                "serviceName",
            ),
        ];

        for (
            approvals_reviewer,
            dynamic_tools,
            session_start_source,
            environments,
            service_name,
            expected_message,
        ) in cases
        {
            let error = validate_external_root_start_params(
                approvals_reviewer,
                &dynamic_tools,
                session_start_source,
                &environments,
                &service_name,
            )
            .unwrap_err();
            assert!(
                error.message.contains(expected_message),
                "expected `{expected_message}` in `{}`",
                error.message
            );
        }
    }
}

impl ThreadRequestProcessor {
    pub(super) async fn thread_start_inner(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadStartParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        request_context: RequestContext,
    ) -> Result<(), JSONRPCErrorError> {
        let ThreadStartParams {
            thread_provider,
            thread_mode,
            system_thread,
            model,
            model_provider,
            reasoning_effort,
            service_tier,
            cwd,
            mut agent_path,
            mut task_name,
            agent_type,
            runtime_workspace_roots,
            mut approval_policy,
            approvals_reviewer,
            mut sandbox,
            mut permissions,
            config: mut request_overrides,
            service_name,
            base_instructions,
            developer_instructions,
            dynamic_tools,
            mock_experimental_field: _mock_experimental_field,
            personality,
            ephemeral,
            session_start_source,
            mut thread_source,
            environments,
            persist_extended_history,
        } = params;
        let root_thread_provider_route = resolve_root_thread_provider(
            self.thread_provider_catalog.as_ref(),
            thread_provider.as_deref(),
            thread_service_api::ThreadProviderRootCapability::StartThread,
        )?;
        let is_external_root_start = matches!(
            root_thread_provider_route,
            thread_service_api::RootThreadProviderRoute::External(_)
        );
        let is_self_project = matches!(
            system_thread,
            Some(app_server_protocol::SystemThreadKind::SelfProject)
        );
        let is_chat_thread = matches!(thread_mode, Some(app_server_protocol::ThreadMode::Chat));
        if is_self_project {
            if !matches!(thread_mode, Some(app_server_protocol::ThreadMode::Project)) {
                return Err(invalid_request(
                    "systemThread `selfProject` requires threadMode `project`",
                ));
            }
            if is_external_root_start {
                return Err(invalid_request(
                    "systemThread `selfProject` requires the native thread provider",
                ));
            }
            if task_name.is_some() {
                return Err(invalid_request(
                    "systemThread `selfProject` cannot be combined with taskName",
                ));
            }
            if agent_path.is_some() {
                return Err(invalid_request(
                    "systemThread `selfProject` cannot be combined with agentPath",
                ));
            }
        }
        if is_chat_thread && agent_path.is_some() {
            return Err(invalid_request(
                "threadMode `chat` cannot be combined with agentPath",
            ));
        }
        if is_external_root_start {
            validate_external_root_start_params(
                approvals_reviewer,
                &dynamic_tools,
                session_start_source,
                &environments,
                &service_name,
            )?;
            approval_policy = None;
            sandbox = None;
            permissions = None;
            thread_source = None;
        }
        if sandbox.is_some() && permissions.is_some() {
            return Err(invalid_request(
                "`permissions` cannot be combined with `sandbox`",
            ));
        }
        if persist_extended_history {
            self.send_persist_extended_history_deprecation_notice(request_id.connection_id)
                .await;
        }
        let environment_selections =
            parse_environment_selections(environments, self.environment_runtime.as_ref())?;
        let mut thread_start_agent = if is_external_root_start {
            parse_thread_start_agent(
                agent_path.take(),
                if thread_mode.is_none() {
                    task_name.take()
                } else {
                    None
                },
                None,
            )?
        } else {
            parse_thread_start_agent(
                agent_path,
                if is_chat_thread { None } else { task_name },
                agent_type,
            )?
        };
        if is_chat_thread {
            let agent_path = thread_service_api::new_chat_root_agent_path();
            match thread_start_agent.as_mut() {
                Some(agent) => agent.agent_path = Some(agent_path),
                None => {
                    thread_start_agent = Some(ThreadStartAgent {
                        agent_path: Some(agent_path),
                        agent_role: None,
                    });
                }
            }
        } else if is_self_project {
            let agent_path = AgentPath::try_from("/self").expect("/self is a valid path");
            match thread_start_agent.as_mut() {
                Some(agent) => agent.agent_path = Some(agent_path),
                None => {
                    thread_start_agent = Some(ThreadStartAgent {
                        agent_path: Some(agent_path),
                        agent_role: None,
                    });
                }
            }
        }
        if let Some(reasoning_effort) = reasoning_effort {
            request_overrides
                .get_or_insert_with(std::collections::HashMap::new)
                .insert(
                    "model_reasoning_effort".to_string(),
                    serde_json::Value::String(reasoning_effort.to_string()),
                );
        }
        let mut typesafe_overrides = self.build_thread_config_overrides(
            model,
            model_provider,
            service_tier,
            cwd,
            runtime_workspace_roots,
            approval_policy,
            approvals_reviewer,
            sandbox,
            permissions,
            base_instructions,
            developer_instructions,
            personality,
        );
        typesafe_overrides.ephemeral = ephemeral;
        let listener_task_context = ListenerTaskContext {
            live_thread_listener: Arc::clone(&self.live_thread_listener),
            live_thread_inspection: Arc::clone(&self.live_thread_inspection),
            live_thread_history: Arc::clone(&self.live_thread_history),
            live_thread_presentation: Arc::clone(&self.live_thread_presentation),
            thread_lifecycle_runtime: Arc::clone(&self.thread_lifecycle_runtime),
            live_thread_command: Arc::clone(&self.live_thread_command),
            live_thread_usage: Arc::clone(&self.live_thread_usage),
            live_thread_goal: Arc::clone(&self.live_thread_goal),
            live_thread_skill_watch: Arc::clone(&self.live_thread_skill_watch),
            thread_state_manager: self.thread_state_manager.clone(),
            outgoing: Arc::clone(&self.outgoing),
            pending_thread_unloads: Arc::clone(&self.pending_thread_unloads),
            thread_watch_manager: self.thread_watch_manager.clone(),
            thread_lifecycle_locks: self.thread_lifecycle_locks.clone(),
            codex_home: self.config.codex_home.to_path_buf(),
            skills_watcher: Arc::clone(&self.skills_watcher),
            thread_idle_unload_delay: std::time::Duration::from_secs(
                self.config.thread_idle_unload_sec,
            ),
        };
        let request_trace = request_context.request_trace();
        let config_manager = self.config_manager.clone();
        let native_thread_creation = Arc::clone(&self.native_thread_creation);
        let external_thread_runtime = Arc::clone(&self.external_thread_runtime);
        let environment_runtime = Arc::clone(&self.environment_runtime);
        let live_thread_command = Arc::clone(&self.live_thread_command);
        let thread_store = Arc::clone(&self.thread_store);
        let outgoing = Arc::clone(&listener_task_context.outgoing);
        let error_request_id = request_id.clone();
        let external_root_provider = match root_thread_provider_route {
            thread_service_api::RootThreadProviderRoute::Native => None,
            thread_service_api::RootThreadProviderRoute::External(provider) => Some(provider),
        };
        let thread_start_task = async move {
            if let Err(error) = Self::thread_start_task(
                listener_task_context,
                external_root_provider,
                native_thread_creation,
                external_thread_runtime,
                environment_runtime,
                live_thread_command,
                thread_store,
                config_manager,
                request_id,
                app_server_client_name,
                app_server_client_version,
                request_overrides,
                typesafe_overrides,
                dynamic_tools,
                thread_mode,
                thread_start_agent,
                session_start_source,
                thread_source.map(Into::into),
                environment_selections,
                service_name,
                request_trace,
            )
            .await
            {
                outgoing.send_error(error_request_id, error).await;
            }
        };
        self.background_tasks
            .spawn(thread_start_task.instrument(request_context.span()));
        Ok(())
    }

    pub(super) async fn thread_resume_inner(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadResumeParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<(), JSONRPCErrorError> {
        let route = resolve_root_thread_provider(
            self.thread_provider_catalog.as_ref(),
            None,
            thread_service_api::ThreadProviderRootCapability::RestoreThread,
        )?;
        debug_assert_eq!(route, thread_service_api::RootThreadProviderRoute::Native);
        if let Ok(thread_id) = ThreadId::from_string(&params.thread_id)
            && self
                .pending_thread_unloads
                .lock()
                .await
                .contains(&thread_id)
        {
            self.outgoing
                .send_error(
                    request_id,
                    invalid_request(format!(
                        "thread {thread_id} is closing; retry thread/resume after the thread is closed"
                    )),
                )
                .await;
            return Ok(());
        }

        if params.sandbox.is_some() && params.permissions.is_some() {
            self.outgoing
                .send_error(
                    request_id,
                    invalid_request("`permissions` cannot be combined with `sandbox`"),
                )
                .await;
            return Ok(());
        }
        if params.persist_extended_history {
            self.send_persist_extended_history_deprecation_notice(request_id.connection_id)
                .await;
        }
        let redact_resume_payloads =
            should_redact_thread_resume_payloads(app_server_client_name.as_deref());

        // Resolve the *actual* thread id this request establishes live state for
        // before locking. In path mode `params.path` overrides `params.thread_id`,
        // so the live thread is the stored thread's id (`stored.thread_id`),
        // which can differ from the request id; locking the request id would
        // leave the real thread unprotected and shrink the former global
        // permit's scope. Elsewhere the request id is the real id. This probe
        // read only resolves the lock key; the authoritative read still happens
        // under the lock below so the establish observes post-lock (e.g.
        // archived) state.
        let path_probe_source = if params.history.is_none() && params.path.is_some() {
            match self
                .read_stored_thread_for_resume(
                    &params.thread_id,
                    params.path.as_ref(),
                    /*include_history*/ true,
                )
                .await
            {
                Ok(stored_thread) => Some(stored_thread),
                Err(error) => {
                    self.outgoing.send_error(request_id, error).await;
                    return Ok(());
                }
            }
        } else {
            None
        };
        let resolved_thread_id = resolve_resume_lifecycle_thread_id(
            path_probe_source.as_ref().map(|stored| stored.thread_id),
            &params.thread_id,
        );

        // Hold the per-thread lifecycle lock for this thread only (keyed on the
        // resolved thread id), so resuming one thread no longer blocks
        // resumes/reads of unrelated threads.
        let _thread_lifecycle_guard = match resolved_thread_id {
            Some(thread_id) => Some(self.thread_lifecycle_locks.acquire(thread_id).await),
            None => None,
        };
        match self
            .resume_running_thread(
                &request_id,
                &params,
                path_probe_source.as_ref(),
                app_server_client_name.clone(),
                app_server_client_version.clone(),
            )
            .await
        {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(error) => {
                self.outgoing.send_error(request_id, error).await;
                return Ok(());
            }
        }

        let ThreadResumeParams {
            thread_id,
            history,
            path,
            model,
            model_provider,
            service_tier,
            cwd,
            runtime_workspace_roots,
            approval_policy,
            approvals_reviewer,
            sandbox,
            permissions,
            config: mut request_overrides,
            base_instructions,
            developer_instructions,
            personality,
            exclude_turns,
            persist_extended_history: _persist_extended_history,
        } = params;
        let include_turns = !exclude_turns;

        let (thread_history, resume_source_thread) = if let Some(history) = history {
            match self.resume_thread_from_history(history.as_slice()).await {
                Ok(thread_history) => (thread_history, None),
                Err(error) => {
                    self.outgoing.send_error(request_id, error).await;
                    return Ok(());
                }
            }
        } else {
            let mut source_thread = match self
                .read_stored_thread_for_resume(
                    &thread_id,
                    path.as_ref(),
                    /*include_history*/ true,
                )
                .await
            {
                Ok(stored_thread) => stored_thread,
                Err(error) => {
                    self.outgoing.send_error(request_id, error).await;
                    return Ok(());
                }
            };
            let external_root_facts = match self
                .persisted_external_root_thread_facts_for_source(&source_thread, path.as_ref())
                .await
            {
                Ok(facts) => facts,
                Err(error) => {
                    self.outgoing.send_error(request_id, error).await;
                    return Ok(());
                }
            };
            if let Some(facts) = external_root_facts {
                if let Err(error) = resolve_root_thread_provider(
                    self.thread_provider_catalog.as_ref(),
                    Some(facts.provider_id.as_str()),
                    thread_service_api::ThreadProviderRootCapability::RestoreSnapshot,
                ) {
                    self.outgoing.send_error(request_id, error).await;
                    return Ok(());
                }
                self.send_external_root_readonly_resume_response(
                    request_id,
                    source_thread.clone(),
                    include_turns,
                    redact_resume_payloads,
                )
                .await;
                return Ok(());
            }
            if let Err(error) = reject_unsupported_external_root_thread_provider(
                self.thread_provider_catalog.as_ref(),
                source_thread.model_provider.as_str(),
                thread_service_api::ThreadProviderRootCapability::RestoreThread,
            ) {
                self.outgoing.send_error(request_id, error).await;
                return Ok(());
            }
            match self.take_stored_thread_initial_history(&mut source_thread).await {
                Ok(thread_history) => (thread_history, Some(source_thread)),
                Err(error) => {
                    self.outgoing.send_error(request_id, error).await;
                    return Ok(());
                }
            }
        };
        let resume_session_source = resume_source_thread
            .as_ref()
            .map(stored_thread_session_source_with_agent_metadata);

        let mut typesafe_overrides = self.build_thread_config_overrides(
            model,
            model_provider,
            service_tier,
            cwd,
            runtime_workspace_roots,
            approval_policy,
            approvals_reviewer,
            sandbox,
            permissions,
            base_instructions,
            developer_instructions,
            personality,
        );
        // A caller-explicit provider is a real selection and must never be
        // dropped by the vanished-provider fallback; only a provider that the
        // persisted resume metadata injected is eligible.
        let caller_selected_provider = typesafe_overrides.model_provider.is_some();
        let persisted_metadata = self
            .load_and_apply_persisted_resume_metadata(
                &thread_history,
                &mut request_overrides,
                &mut typesafe_overrides,
            )
            .await?;
        let mut resume_agent_metadata = resume_source_thread
            .as_ref()
            .and_then(|thread| {
                stored_thread_root_agent_metadata_with_persisted(
                    thread,
                    persisted_metadata.as_ref(),
                )
                .transpose()
            })
            .transpose()?;
        let resume_is_typed_chat = resume_source_thread.as_ref().is_some_and(|thread| {
            if thread.source.is_non_root_agent() {
                return false;
            }
            let root_thread_mode = persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.root_thread_mode)
                .or(thread.root_thread_mode);
            matches!(
                root_thread_mode,
                Some(protocol::protocol::RootThreadMode::Chat)
            )
        });
        let resume_is_legacy_chat = resume_source_thread.as_ref().is_some_and(|thread| {
            if thread.source.is_non_root_agent() {
                return false;
            }
            let root_thread_mode = persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.root_thread_mode)
                .or(thread.root_thread_mode);
            if root_thread_mode.is_some() {
                return false;
            }
            let thread_source = persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.thread_source)
                .or(thread.thread_source);
            let has_typed_generated_path = resume_agent_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_path.as_ref())
                .is_some_and(|agent_path| {
                    thread_service_api::is_generated_chat_root_agent_path(agent_path.as_str())
                });
            matches!(thread_source, Some(protocol::protocol::ThreadSource::User))
                && has_typed_generated_path
        });
        if resume_is_legacy_chat && let Some(source_thread) = resume_source_thread.as_ref() {
            let metadata = resume_agent_metadata.get_or_insert_with(AgentMetadata::default);
            metadata.agent_path = Some(thread_service_api::chat_root_agent_path(
                source_thread.thread_id,
            ));
        }
        let resume_is_chat = resume_is_typed_chat || resume_is_legacy_chat;
        let resume_agent_role = native_agent_role_for_resume(
            resume_session_source.as_ref(),
            resume_agent_metadata.as_ref(),
        );
        let resume_root_thread_mode = persisted_metadata
            .as_ref()
            .and_then(|metadata| metadata.root_thread_mode)
            .or_else(|| {
                resume_source_thread
                    .as_ref()
                    .and_then(|thread| thread.root_thread_mode)
            })
            .or_else(|| resume_is_chat.then_some(protocol::protocol::RootThreadMode::Chat));

        // Derive a Config using the same logic as new conversation, honoring overrides if provided.
        // The persisted provider is eligible for the vanished-provider fallback
        // only when the caller did not pick one itself.
        let persisted_model_provider_override =
            !caller_selected_provider && typesafe_overrides.model_provider.is_some();
        let config = match load_resume_config_for_agent_role(
            &self.config_manager,
            request_overrides,
            typesafe_overrides,
            &thread_history,
            persisted_metadata.as_ref(),
            resume_source_thread
                .as_ref()
                .map(|thread| thread.cwd.clone()),
            resume_agent_role,
            /*prefer_persisted_cwd*/ false,
            persisted_model_provider_override,
        )
        .await
        {
            Ok(config) => config,
            Err(error) => {
                self.outgoing.send_error(request_id, error).await;
                return Ok(());
            }
        };

        let instruction_sources = Self::instruction_sources_from_config(&config).await;
        let response_history = thread_history.clone();
        let parent_trace = self.request_trace_context(&request_id).await;

        let resume_result = if let Some(session_source) = resume_session_source {
            self.native_thread_creation
                .resume_thread_with_history_and_source(
                    config.clone(),
                    thread_history,
                    session_source,
                    resume_agent_metadata,
                    resume_root_thread_mode,
                    parent_trace,
                )
                .await
        } else {
            self.native_thread_creation
                .resume_thread_with_history(
                    config.clone(),
                    thread_history,
                    resume_root_thread_mode,
                    /*persist_extended_history*/ false,
                    parent_trace,
                )
                .await
        };

        match resume_result {
            Ok(new_thread) => {
                let ThreadProcessorNewThread {
                    thread_id,
                    session_configured,
                    ..
                } = thread_processor_new_thread(new_thread);
                if let Err(err) = self
                    .set_app_server_client_info(
                        thread_id,
                        app_server_client_name,
                        app_server_client_version,
                    )
                    .await
                {
                    self.outgoing.send_error(request_id, err).await;
                    return Ok(());
                }
                let SessionConfiguredEvent { rollout_path, .. } = session_configured;
                let Some(rollout_path) = rollout_path else {
                    let error =
                        internal_error(format!("rollout path missing for thread {thread_id}"));
                    self.outgoing.send_error(request_id, error).await;
                    return Ok(());
                };
                // Auto-attach a thread listener when resuming a thread.
                log_listener_attach_result(
                    self.ensure_conversation_listener(thread_id, request_id.connection_id)
                        .await,
                    thread_id,
                    request_id.connection_id,
                    "thread",
                );

                let (mut thread, usage_snapshot, live_snapshot) = match self
                    .load_thread_from_resume_source_or_send_internal(
                        thread_id,
                        &response_history,
                        rollout_path.as_path(),
                        resume_source_thread,
                        include_turns,
                    )
                    .await
                {
                    Ok(result) => result,
                    Err(message) => {
                        self.outgoing
                            .send_error(request_id, internal_error(message))
                            .await;
                        return Ok(());
                    }
                };
                let config_snapshot = live_snapshot.config_snapshot;
                thread.thread_source = config_snapshot.thread_source.map(Into::into);
                overlay_live_root_agent_metadata(&mut thread, &config_snapshot);
                thread.model = Some(config_snapshot.model.clone());
                thread.model_provider = config_snapshot.model_provider_id.clone();
                thread.reasoning_effort = config_snapshot.reasoning_effort;

                self.thread_watch_manager
                    .upsert_thread(thread.clone())
                    .await;

                let thread_status = self
                    .thread_watch_manager
                    .loaded_status_for_thread(&thread.id)
                    .await;

                set_thread_status_and_interrupt_stale_turns(
                    &mut thread,
                    thread_status,
                    /*has_live_in_progress_turn*/ false,
                );
                let sandbox = thread_response_sandbox_policy(
                    &config_snapshot.permission_profile,
                    config_snapshot.cwd.as_path(),
                );
                let active_permission_profile = thread_response_active_permission_profile(
                    config_snapshot.active_permission_profile,
                );
                let token_usage_thread = include_turns.then(|| thread.clone());
                if redact_resume_payloads {
                    redact_thread_resume_payloads(&mut thread);
                }

                let response = ThreadResumeResponse {
                    thread,
                    model: session_configured.model,
                    model_provider: session_configured.model_provider_id,
                    service_tier: session_configured.service_tier,
                    cwd: session_configured.cwd,
                    runtime_workspace_roots: config_snapshot.workspace_roots,
                    instruction_sources,
                    approval_policy: session_configured.approval_policy.into(),
                    approvals_reviewer: session_configured.approvals_reviewer.into(),
                    sandbox,
                    permission_profile: Some(config_snapshot.permission_profile.into()),
                    active_permission_profile,
                    reasoning_effort: session_configured.reasoning_effort,
                };

                let connection_id = request_id.connection_id;
                self.outgoing.send_response(request_id, response).await;
                // `excludeTurns` is explicitly the cheap resume path, so avoid
                // rebuilding history only to attribute a replayed usage update.
                if let Some(token_usage_thread) = token_usage_thread {
                    let rollout_items = response_history.get_rollout_items();
                    let token_usage_turn_id = latest_token_usage_turn_id_from_rollout_items(
                        &rollout_items,
                        token_usage_thread.turns.as_slice(),
                    );
                    // The client needs restored usage before it starts another turn.
                    // Sending after the response preserves JSON-RPC request ordering while
                    // still filling the status line before the next turn lifecycle begins.
                    send_thread_token_usage_update_to_connection(
                        &self.outgoing,
                        connection_id,
                        thread_id,
                        &token_usage_thread,
                        &usage_snapshot,
                        token_usage_turn_id,
                    )
                    .await;
                    send_thread_context_usage_update_to_connection(
                        &self.outgoing,
                        connection_id,
                        thread_id,
                        &token_usage_thread,
                        &usage_snapshot,
                        rollout_items.as_slice(),
                    )
                    .await;
                }
                self.thread_goal_processor
                    .emit_resume_goal_snapshot_and_continue(thread_id)
                    .await;
            }
            Err(err) => {
                let error = thread_materialization_error("resuming", err);
                self.outgoing.send_error(request_id, error).await;
            }
        }
        Ok(())
    }

    pub(super) async fn load_and_apply_persisted_resume_metadata(
        &self,
        thread_history: &InitialHistory,
        request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
        typesafe_overrides: &mut ConfigOverrides,
    ) -> Result<Option<ThreadMetadata>, JSONRPCErrorError> {
        let InitialHistory::Resumed(resumed_history) = thread_history else {
            return Ok(None);
        };
        let Some(state_db_ctx) = self.state_db.clone() else {
            return Ok(None);
        };
        let mut persisted_metadata = state_db_ctx
            .get_thread(resumed_history.conversation_id)
            .await
            .ok()
            .flatten();
        let Some(metadata) = persisted_metadata.as_mut() else {
            return Ok(None);
        };
        let reconciled = merge_persisted_resume_metadata_from_history(
            request_overrides,
            typesafe_overrides,
            metadata,
            thread_history,
        );
        if reconciled {
            persist_reconciled_thread_run_config(&self.thread_store, metadata).await?;
        }
        Ok(persisted_metadata)
    }

    pub(super) async fn resume_running_thread(
        &self,
        request_id: &ConnectionRequestId,
        params: &ThreadResumeParams,
        path_probe_source: Option<&StoredThread>,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<bool, JSONRPCErrorError> {
        let running_thread_id = if params.history.is_some() {
            if let Ok(existing_thread_id) = ThreadId::from_string(&params.thread_id)
                && self
                    .live_thread_inspection
                    .is_live_thread_loaded(existing_thread_id)
                    .await
            {
                return Err(invalid_request(format!(
                    "cannot resume thread {existing_thread_id} with history while it is already running"
                )));
            }
            None
        } else if params.path.is_some() {
            let source_thread = match path_probe_source {
                Some(source_thread) => source_thread.clone(),
                None => {
                    self.read_stored_thread_for_resume(
                        &params.thread_id,
                        params.path.as_ref(),
                        /*include_history*/ true,
                    )
                    .await?
                }
            };
            let existing_thread_id = source_thread.thread_id;
            if let Ok(live_info) = self
                .live_thread_inspection
                .live_thread_info(existing_thread_id)
                .await
            {
                if let (Some(requested_path), Some(active_path)) =
                    (params.path.as_ref(), live_info.rollout_path.as_ref())
                    && requested_path != active_path
                {
                    return Err(invalid_request(format!(
                        "cannot resume running thread {existing_thread_id} with stale path: requested `{}`, active `{}`",
                        requested_path.display(),
                        active_path.display()
                    )));
                }
                Some(existing_thread_id)
            } else {
                None
            }
        } else if let Ok(existing_thread_id) = ThreadId::from_string(&params.thread_id)
            && self
                .live_thread_inspection
                .is_live_thread_loaded(existing_thread_id)
                .await
        {
            Some(existing_thread_id)
        } else {
            None
        };

        if let Some(existing_thread_id) = running_thread_id {
            let running_external = matches!(
                self.external_thread_runtime
                    .external_thread_input_route(existing_thread_id)
                    .await
                    .map_err(|err| {
                        internal_error(format!("failed to inspect running thread provider: {err}"))
                    })?,
                thread_service_api::ExternalThreadInputRoute::LiveExternal { .. }
            );
            let listener_result = if running_external {
                super::thread_lifecycle::ensure_external_root_unload_watcher(
                    self.listener_task_context(),
                    existing_thread_id,
                    request_id.connection_id,
                )
                .await?
            } else {
                self.ensure_conversation_listener(existing_thread_id, request_id.connection_id)
                    .await?
            };
            match listener_result {
                EnsureConversationListenerResult::Attached => {}
                EnsureConversationListenerResult::ConnectionClosed => {
                    return Ok(true);
                }
            }
            let live_snapshot = self
                .live_thread_inspection
                .live_thread_snapshot(existing_thread_id)
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    err => internal_error(format!(
                        "failed to load running thread snapshot {existing_thread_id}: {err}"
                    )),
                })?;
            let redact_resume_payloads =
                should_redact_thread_resume_payloads(app_server_client_name.as_deref());
            let display_snapshot = self
                .live_thread_history
                .live_thread_display_snapshot(existing_thread_id)
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    err => internal_error(format!(
                        "failed to read authoritative live thread history for resume \
                         {existing_thread_id}: {err}"
                    )),
                })?;
            let config_snapshot = live_snapshot.config_snapshot.clone();
            let mismatch_details = collect_resume_override_mismatches(params, &config_snapshot);
            if !mismatch_details.is_empty() {
                tracing::warn!(
                    "thread/resume overrides ignored for running thread {}: {}",
                    existing_thread_id,
                    mismatch_details.join("; ")
                );
            }
            let instruction_sources = self
                .instruction_sources_for_live_thread(existing_thread_id)
                .await;
            if running_external {
                let include_turns = !params.exclude_turns;
                let mut thread = project_thread_from_runtime_snapshots(
                    existing_thread_id,
                    &live_snapshot,
                    display_snapshot,
                    include_turns,
                );
                let has_live_in_progress_turn = match self
                    .thread_lifecycle_runtime
                    .live_thread_agent_status(existing_thread_id)
                    .await
                {
                    Ok(status) => matches!(status, AgentStatus::Running),
                    Err(err) => {
                        tracing::warn!(
                            thread_id = %existing_thread_id,
                            "failed to read external live thread agent status while composing resume response: {err}"
                        );
                        false
                    }
                };
                let thread_status = self
                    .thread_watch_manager
                    .loaded_status_for_thread(&thread.id)
                    .await;
                set_thread_status_and_interrupt_stale_turns(
                    &mut thread,
                    thread_status,
                    has_live_in_progress_turn,
                );
                thread.session_id = live_snapshot.info.session_id.to_string();
                if redact_resume_payloads {
                    redact_thread_resume_payloads(&mut thread);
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
                } = config_snapshot;
                let sandbox = thread_response_sandbox_policy(&permission_profile, cwd.as_path());
                let active_permission_profile =
                    thread_response_active_permission_profile(active_permission_profile);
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
                let connection_id = request_id.connection_id;
                self.outgoing
                    .send_response(request_id.clone(), response)
                    .await;
                self.outgoing
                    .replay_requests_to_connection_for_thread(connection_id, existing_thread_id)
                    .await;
                return Ok(true);
            }

            self.set_app_server_client_info(
                existing_thread_id,
                app_server_client_name,
                app_server_client_version,
            )
            .await?;
            let thread_state = self
                .thread_state_manager
                .thread_state(existing_thread_id)
                .await;
            let history_items = super::listing::materialize_display_items(
                display_snapshot.items.clone(),
            );
            let mut thread_summary = project_thread_from_runtime_snapshots(
                existing_thread_id,
                &live_snapshot,
                display_snapshot,
                /*include_turns*/ false,
            );
            thread_summary.session_id = live_snapshot.info.session_id.to_string();
            let (emit_thread_goal_update, thread_goal_state_db) =
                self.thread_goal_processor.pending_resume_goal_state().await;
            let pending = crate::thread_state::PendingThreadResumeRequest {
                request_id: request_id.clone(),
                session_id: live_snapshot.info.session_id,
                history_items,
                config_snapshot,
                instruction_sources,
                thread_summary,
                emit_thread_goal_update,
                thread_goal_state_db,
                include_turns: !params.exclude_turns,
                redact_resume_payloads,
            };
            let listener_command_tx = {
                let thread_state = thread_state.lock().await;
                thread_state.listener_command_tx()
            };
            let Some(listener_command_tx) = listener_command_tx else {
                return Err(internal_error(format!(
                    "failed to enqueue running thread resume for thread {existing_thread_id}: thread listener is not running"
                )));
            };
            let command = crate::thread_state::ThreadListenerCommand::SendThreadResumeResponse(
                Box::new(pending),
            );
            if listener_command_tx.send(command).is_err() {
                return Err(internal_error(format!(
                    "failed to enqueue running thread resume for thread {existing_thread_id}: thread listener command channel is closed"
                )));
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) async fn resume_thread_from_history(
        &self,
        history: &[ResponseItem],
    ) -> Result<InitialHistory, JSONRPCErrorError> {
        if history.is_empty() {
            return Err(invalid_request("history must not be empty"));
        }
        Ok(InitialHistory::Forked(
            history
                .iter()
                .cloned()
                .map(RolloutItem::ResponseItem)
                .collect(),
        ))
    }

    pub(super) async fn ensure_native_thread_loaded_for_read(
        &self,
        thread_id: ThreadId,
        timings: &mut ThreadReadTimings,
        // Whether the read returns turns. Only an `include_turns` read consumes
        // the restart history, so a metadata-only read skips projecting it.
        include_turns: bool,
    ) -> Result<NativeReadRefresh, JSONRPCErrorError> {
        // A successful loaded metadata refresh uses the projected reader's
        // narrower parse diagnostics and retained-item counts. If it declines,
        // the full read still supplies the ordinary errors and diagnostics.
        // The cold full read below derives restart history from the items it
        // parses and returns it, so the caller does not scan the segment again.
        let pending_unload = self.pending_thread_unloads.lock().await.contains(&thread_id);
        let finished = if !pending_unload
            && let Ok(Some(owner)) = self.live_thread_listener.live_thread_listener_handle(thread_id).await
            && let Some(stored) = {
                let read_started = timings.trace_enabled.then(std::time::Instant::now);
                let stored = self
                    .thread_store
                    .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ true)
                    .await;
                if let Some(started) = read_started {
                    timings.resume_projected_read = Some(started.elapsed());
                }
                stored
            }
            && let Ok(NativeResumeOutcome::Finished(result)) = self
                .repair_or_restore_persisted_native_thread(
                    thread_id,
                    None,
                    stored,
                    Some(owner),
                    // Unchanged: the projected path always supplies timings, so
                    // its existing buckets keep being reported as before.
                    Some(timings),
                    thread_service::StartupPrewarmPolicy::Defer,
                )
                .await
        {
            Some(result)
        } else {
            None
        };
        let projected = finished.is_some();
        // A projected attempt can fail after timing some of its steps, and the
        // same `timings` is reused below. Drop those stale sub-laps so the
        // full-resume event never mixes projected timings with its own.
        if !projected {
            timings.discard_projected_buckets();
        }
        // Only the cold path below is instrumented, so record whether the
        // thread was already live before the full resume starts.
        let live_before = if projected || !timings.trace_enabled {
            None
        } else {
            Some(
                self.live_thread_inspection
                    .is_live_thread_loaded(thread_id)
                    .await,
            )
        };
        timings.resume_full_live_before = live_before;
        let refresh = match finished {
            // The projected (already-loaded) path never parsed the segment here,
            // so it carries no restart history; the caller reads it through the
            // stat-keyed cache as before.
            Some(run_config) => NativeReadRefresh {
                run_config: run_config?,
                restart_history: None,
            },
            None => {
                self.ensure_persisted_native_thread_loaded(
                    thread_id,
                    None,
                    Some(&mut *timings),
                    thread_service::StartupPrewarmPolicy::Defer,
                    // Only an include_turns read consumes the restart history;
                    // a metadata-only read discards it, so don't project it.
                    /*derive_restart_history*/
                    derive_restart_history_for_read(include_turns),
                )
                .await?
            }
        };
        timings.projected_resume_applied = projected;
        Ok(refresh)
    }

    pub(super) async fn ensure_persisted_native_thread_loaded(
        &self,
        thread_id: ThreadId,
        parent_trace: Option<W3cTraceContext>,
        timings: Option<&mut ThreadReadTimings>,
        startup_prewarm_policy: thread_service::StartupPrewarmPolicy,
        // Whether the caller needs the runtime-restart history. `thread/read`
        // asks for it (to avoid a second segment scan); startup subscription
        // restore only needs the run config, so it skips the O(n) projection
        // over the whole parsed history.
        derive_restart_history: bool,
    ) -> Result<NativeReadRefresh, JSONRPCErrorError> {
        // Single gate for this path: when tracing is off, drop the timings
        // handle so none of the buckets below read a clock.
        let mut timings = timings.filter(|timings| timings.trace_enabled);
        if self
            .pending_thread_unloads
            .lock()
            .await
            .contains(&thread_id)
        {
            return Err(invalid_request(format!(
                "thread {thread_id} is closing; retry after the thread is closed"
            )));
        }
        let store_read_started = timings.as_ref().map(|_| std::time::Instant::now());
        let stored_thread = self
            .read_stored_thread_for_resume(
                &thread_id.to_string(),
                /*path*/ None,
                /*include_history*/ true,
            )
            .await?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), store_read_started) {
            timings.resume_full_store_read = Some(started.elapsed());
        }
        // `thread/read` on a cold thread resumes from a full rollout parse here,
        // then would separately scan the same segment for runtime-restart
        // history. Derive that projection from the items this parse already
        // produced and hand it back, so the caller skips the second scan. This
        // mirrors the unknown-agent-role branch, which likewise derives restart
        // history from the items it read instead of scanning again. The
        // projection is thus taken from this resume parse of the segment rather
        // than from a later, separate narrow scan. It reflects the segment as
        // parsed *before* restore; restore must not append restart-history
        // events (it currently doesn't), or the response would omit them.
        let restart_history =
            restart_history_for_refresh(stored_thread.history.as_ref(), derive_restart_history);
        let run_config = match self
            .repair_or_restore_persisted_native_thread(
                thread_id,
                parent_trace,
                stored_thread,
                None,
                timings,
                startup_prewarm_policy,
            )
            .await?
        {
            NativeResumeOutcome::Finished(result) => result?,
            NativeResumeOutcome::Declined => unreachable!("full history never declines restore"),
        };
        Ok(NativeReadRefresh {
            run_config,
            restart_history,
        })
    }

    async fn repair_or_restore_persisted_native_thread(
        &self,
        thread_id: ThreadId,
        parent_trace: Option<W3cTraceContext>,
        mut stored_thread: thread_store_api::StoredThread,
        expected_owner: Option<Arc<dyn thread_service_api::LiveThreadListenerHandle>>,
        mut timings: Option<&mut ThreadReadTimings>,
        startup_prewarm_policy: thread_service::StartupPrewarmPolicy,
    ) -> Result<NativeResumeOutcome, JSONRPCErrorError> {
        let projected = expected_owner.is_some();
        if let Some(owner) = &expected_owner {
            let pending_unload = self.pending_thread_unloads.lock().await.contains(&thread_id);
            if pending_unload
                || !self.live_thread_listener.live_thread_listener_handle(thread_id).await
                    .ok().flatten().is_some_and(|current| Arc::ptr_eq(owner, &current))
            {
                return Ok(NativeResumeOutcome::Declined);
            }
        }
        if stored_thread.archived_at.is_some() {
            return Err(invalid_request(format!("thread {thread_id} is archived")));
        }
        let history_run_config = stored_thread
            .history
            .as_ref()
            .and_then(|history| latest_thread_run_config(history.items.as_slice()));
        // Clocks are read only when a caller asked for timings, so ordinary
        // `turn/start` callers pay nothing.
        let state_db_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut persisted_metadata = match self.state_db.as_ref() {
            Some(state_db) => state_db.get_thread(thread_id).await.ok().flatten(),
            None => None,
        };
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), state_db_started) {
            let elapsed = started.elapsed();
            // The legacy bucket keeps its original shape: only the projected
            // path ever filled it. The full path gets its own bucket instead.
            if projected {
                timings.resume_state_db_get = Some(elapsed);
            } else {
                timings.resume_full_state_db = Some(elapsed);
            }
        }
        let mut run_config = history_run_config.or_else(|| {
            persisted_metadata
                .as_ref()
                .and_then(|metadata| metadata.run_config.clone())
        });
        let repair_cwd = persisted_metadata
            .as_ref()
            .map(|metadata| metadata.cwd.as_path())
            .unwrap_or(stored_thread.cwd.as_path());
        let stored_cwd = AbsolutePathBuf::relative_to_current_dir(
            path_utils::normalize_for_native_workdir(repair_cwd),
        )
        .map_err(|err| {
            internal_error(format!(
                "failed to normalize persisted cwd for thread {thread_id}: {err}"
            ))
        })?;
        // This operation already obtained the authoritative persisted source.
        // The old provider-facts request re-read that same history merely to
        // classify it; its restore eligibility was not consumed on this path.
        // Keep later native metadata/config repair and response reads intact.
        if thread_store::persisted_external_provider_id(&stored_thread).is_some() {
            return Ok(if projected {
                NativeResumeOutcome::Declined
            } else {
                NativeResumeOutcome::Finished(Ok(run_config))
            });
        }
        if let Err(error) = reject_unsupported_external_root_thread_provider(
            self.thread_provider_catalog.as_ref(),
            stored_thread.model_provider.as_str(),
            thread_service_api::ThreadProviderRootCapability::RestoreThread,
        ) {
            return Err(error);
        }
        let history = stored_thread.history.take().ok_or_else(|| {
            internal_error(format!("thread {thread_id} did not include persisted history"))
        })?;
        // Resolve the lifecycle-relevant subscription snapshot from the history we
        // just loaded, before it is moved into the resumed session. Otherwise the
        // lifecycle check below rescans the whole rollout for the same facts.
        let subscriptions_started = timings.as_ref().map(|_| std::time::Instant::now());
        let persisted_subscriptions = self
            .thread_store
            .read_thread_subscriptions_with_history(
                thread_id,
                /*include_archived*/ true,
                Some(history.items.as_slice()),
            )
            .await;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), subscriptions_started) {
            let elapsed = started.elapsed();
            if projected {
                timings.resume_subscriptions = Some(elapsed);
            } else {
                timings.resume_full_subscriptions = Some(elapsed);
            }
        }
        let thread_history = ResumedHistory {
            conversation_id: thread_id,
            history: history.items,
            rollout_path: stored_thread.rollout_path.clone(),
        };
        let session_source = stored_thread_session_source_with_agent_metadata(&stored_thread);
        let agent_metadata = stored_thread_root_agent_metadata_with_persisted(
            &stored_thread,
            persisted_metadata.as_ref(),
        )?;
        let resume_agent_role =
            native_agent_role_for_resume(Some(&session_source), agent_metadata.as_ref());
        let stored_agent_path = stored_thread.agent_path.clone();
        let stored_agent_role = stored_thread.agent_role.clone();
        let mut request_overrides = None;
        let mut typesafe_overrides = self.build_thread_config_overrides(
            /*model*/ None, /*model_provider*/ None, /*service_tier*/ None,
            /*cwd*/ None, /*runtime_workspace_roots*/ None,
            /*approval_policy*/ None, /*approvals_reviewer*/ None, /*sandbox*/ None,
            /*permissions*/ None, /*base_instructions*/ None,
            /*developer_instructions*/ None, /*personality*/ None,
        );
        let thread_history = InitialHistory::Resumed(thread_history);
        let mut persisted_model_provider_override = false;
        if let Some(persisted_metadata) = persisted_metadata.as_mut() {
            // A projected read only has the head-only snapshot, which drops
            // `turn_context` and therefore cannot tell whether a run config was
            // superseded. Cold restores keep full history and reconcile from it.
            let reconciled = if projected {
                let live_config = match self
                    .live_thread_inspection
                    .live_thread_config_snapshot(thread_id)
                    .await
                {
                    Ok(live_config) => live_config,
                    // The thread unloaded after the owner check; the caller
                    // falls back to the full read, which re-reads persisted
                    // history instead of trusting a stale live projection.
                    Err(CodexErr::ThreadNotFound(_)) => {
                        return Ok(NativeResumeOutcome::Declined);
                    }
                    Err(err) => {
                        return Err(internal_error(format!(
                            "failed to read live config for thread {thread_id}: {err}"
                        )));
                    }
                };
                merge_persisted_resume_metadata_from_live_config(
                    &mut request_overrides,
                    &mut typesafe_overrides,
                    persisted_metadata,
                    &live_config,
                )
            } else {
                merge_persisted_resume_metadata_from_history(
                    &mut request_overrides,
                    &mut typesafe_overrides,
                    persisted_metadata,
                    &thread_history,
                )
            };
            if reconciled {
                let persist_started = timings.as_ref().map(|_| std::time::Instant::now());
                persist_reconciled_thread_run_config(&self.thread_store, persisted_metadata)
                    .await?;
                if let (Some(timings), Some(started)) =
                    (timings.as_deref_mut(), persist_started)
                {
                    if projected {
                        timings.resume_persist_reconciled = Some(started.elapsed());
                    }
                }
            }
            // This path builds overrides without a caller model selection, so a
            // provider here came from persisted metadata (droppable when gone).
            persisted_model_provider_override = typesafe_overrides.model_provider.is_some();
        }
        // Both the projected read (which scans the tail) and the full read
        // supply the file's last `ThreadRunConfigUpdated`, which can be older
        // than a run config repaired against the live session. The persisted
        // column is the reconciled value, so it wins whenever it exists; the
        // rollout only supplies a run config when the DB has none.
        if let Some(persisted_run_config) = persisted_metadata
            .as_ref()
            .and_then(|metadata| metadata.run_config.clone())
        {
            run_config = Some(persisted_run_config);
        }

        let live_config_refresh_started = timings
            .as_ref()
            .filter(|timings| timings.trace_enabled)
            .map(|_| std::time::Instant::now());
        let live_snapshot = if self.live_thread_inspection.is_live_thread_loaded(thread_id).await {
            Some(self.live_thread_inspection.live_thread_config_refresh_snapshot(thread_id)
                .await.map_err(|err| internal_error(format!("failed to read live config for thread {thread_id}: {err}")))?)
        } else {
            None
        };
        if let (Some(timings), Some(started)) =
            (timings.as_deref_mut(), live_config_refresh_started)
        {
            if projected {
                timings.resume_live_config_refresh = Some(started.elapsed());
            }
        }
        let config_load_started = timings.as_ref().map(|_| std::time::Instant::now());
        let config = load_resume_config_for_agent_role_with_live_layers(
            &self.config_manager,
            request_overrides,
            typesafe_overrides,
            &thread_history,
            persisted_metadata.as_ref(),
            Some(stored_thread.cwd.clone()),
            resume_agent_role,
            /*prefer_persisted_cwd*/ true,
            persisted_model_provider_override,
            live_snapshot.as_ref().map(|snapshot| snapshot.session_layers.as_slice()),
        )
        .await?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), config_load_started) {
            let elapsed = started.elapsed();
            if projected {
                timings.resume_config_load = Some(elapsed);
            } else {
                timings.resume_full_config_load = Some(elapsed);
            }
        }
        let owner_recheck_started = timings
            .as_ref()
            .filter(|timings| timings.trace_enabled)
            .map(|_| std::time::Instant::now());
        if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await
        {
            if let Some(owner) = expected_owner.as_ref() {
                if self.pending_thread_unloads.lock().await.contains(&thread_id)
                    || !self.live_thread_listener.live_thread_listener_handle(thread_id).await
                        .ok().flatten().is_some_and(|current| Arc::ptr_eq(owner, &current))
                {
                    return Ok(NativeResumeOutcome::Declined);
                }
            }
            if let (Some(timings), Some(started)) =
                (timings.as_deref_mut(), owner_recheck_started)
            {
                if projected {
                    timings.resume_owner_recheck = Some(started.elapsed());
                }
            }
            // Once application starts, its result is terminal. The owner check
            // can fail after application has already updated the old session.
            let apply_live_started = timings.as_ref().map(|_| std::time::Instant::now());
            let applied = self.live_thread_turn
                .apply_live_thread_persisted_resume_metadata(
                    thread_id,
                    expected_owner,
                    Arc::new(config),
                    stored_cwd,
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_path.clone())
                        .or_else(|| stored_thread.agent_path.clone()),
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_role.clone())
                        .or_else(|| stored_thread.agent_role.clone()),
                    // A read-only refresh publishes the same session settings.
                    // Only turn admission consumes the hook runtime, so it
                    // rebuilds hooks on its own path and freshness is unchanged.
                    thread_service_api::LiveThreadHooksPolicy::Skip,
                )
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    err => thread_materialization_error("repairing live resume metadata for", err),
                });
            if let (Some(timings), Some(started)) =
                (timings.as_deref_mut(), apply_live_started)
            {
                if projected {
                    timings.resume_apply_live = Some(started.elapsed());
                }
            }
            return Ok(NativeResumeOutcome::Finished(applied.map(|_| run_config)));
        }

        if projected {
            return Ok(NativeResumeOutcome::Declined);
        }
        // Prepare the display projection (and the cache-usage / subscription
        // scans over the same items) off the async worker. `thread_history` is
        // moved into the blocking task and handed straight back, so the restore
        // below still consumes the identical history with no clone.
        let InitialHistory::Resumed(resumed) = thread_history else {
            unreachable!("native restore always uses resumed history")
        };
        let prepared = super::thread_read_activity_projection::prepare_cold_display_blocking(
            thread_id,
            resumed.history,
        )
        .await;
        let super::thread_read_activity_projection::PreparedColdDisplay {
            history,
            display,
            cache_usage,
            has_history_subscriptions,
        } = prepared;
        let thread_history = InitialHistory::Resumed(ResumedHistory {
            conversation_id: resumed.conversation_id,
            history,
            rollout_path: resumed.rollout_path,
        });
        // Cold-path buckets are laps of the restore, so they sum to it. The
        // clock is only read when the request-level gate was on.
        let restore_started = timings.as_ref().map(|_| std::time::Instant::now());
        // The thread service fills these sub-laps through the existing
        // `RestoreTimings` sink; `None` unless the request-level gate is on, so
        // no clock is read inside the restore on a normal install.
        let mut restore_timings = timings
            .as_ref()
            .filter(|timings| timings.trace_enabled)
            .map(|_| thread_service_api::RestoreTimings::default());
        let new_thread = self
            .native_thread_creation
            .resume_thread_with_history_and_source_with_prewarm(
                config,
                thread_history,
                session_source,
                agent_metadata,
                persisted_metadata
                    .as_ref()
                    .and_then(|metadata| metadata.root_thread_mode)
                    .or(stored_thread.root_thread_mode),
                parent_trace,
                startup_prewarm_policy,
                restore_timings.as_mut(),
            )
            .await
            .map_err(|err| thread_materialization_error("resuming", err))?;
        if let (Some(timings), Some(restore_timings)) =
            (timings.as_deref_mut(), restore_timings.as_ref())
        {
            timings.resume_restore_preamble = restore_timings.resume_preamble;
            timings.resume_restore_probe = restore_timings.resume_probe;
            timings.resume_restore_prepare = restore_timings.resume_prepare;
            timings.resume_restore_agent_path = restore_timings.agent_path_materialization;
            timings.resume_restore_spawn_thread = restore_timings.spawn_thread;
            timings.resume_restore_spawn_thread_permit = restore_timings.spawn_thread_permit;
            timings.resume_restore_spawn_thread_live = restore_timings.spawn_thread_live;
            timings.resume_restore_spawn_thread_env = restore_timings.spawn_thread_env;
            timings.resume_restore_spawn_thread_codex_spawn =
                restore_timings.spawn_thread_codex_spawn;
            timings.resume_restore_spawn_thread_finalize = restore_timings.spawn_thread_finalize;
            timings.resume_restore_spawn_thread_lifecycle = restore_timings.spawn_thread_lifecycle;
            timings.resume_restore_spawn_id = restore_timings.spawn_id.map(|id| id.to_string());
            timings.resume_restore_persist_metadata = restore_timings.persist_metadata;
        }
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), restore_started) {
            timings.resume_full_restore = Some(started.elapsed());
        }
        let ThreadProcessorNewThread {
            thread_id,
            session_configured,
            ..
        } = thread_processor_new_thread(new_thread);
        let snapshot_started = timings.as_ref().map(|_| std::time::Instant::now());
        let config_snapshot = self
            .live_thread_inspection
            .live_thread_config_snapshot(thread_id)
            .await
            .map_err(|err| {
                internal_error(format!("failed to read live thread config snapshot: {err}"))
            })?;
        if let (Some(timings), Some(started)) = (timings.as_deref_mut(), snapshot_started) {
            timings.resume_full_snapshot = Some(started.elapsed());
        }
        let build_thread_started = timings.as_ref().map(|_| std::time::Instant::now());
        let mut loaded_thread = build_thread_from_snapshot(
            thread_id,
            session_configured.session_id.to_string(),
            &config_snapshot,
            session_configured.rollout_path,
        );
        if let (Some(timings), Some(started)) = (timings, build_thread_started) {
            timings.resume_full_build_thread = Some(started.elapsed());
        }
        loaded_thread.cache_usage = Some(cache_usage);
        // Apply the projection (move its turns into the loaded thread, then
        // prune/reorder) off the async worker. The owned thread and display are
        // moved in and the mutated thread is moved back out — no clone.
        let mut loaded_thread =
            super::thread_read_activity_projection::apply_cold_display_blocking(
                loaded_thread,
                display,
            )
            .await;
        apply_stored_agent_metadata_to_loaded_thread(
            &mut loaded_thread,
            stored_agent_path,
            stored_agent_role,
        );
        let lifecycle_status = self
            .loaded_thread_initial_lifecycle_status(
                &stored_thread,
                thread_id,
                has_history_subscriptions,
                persisted_subscriptions,
            )
            .await;
        self.thread_watch_manager
            .upsert_thread_silently_with_lifecycle_status(loaded_thread, lifecycle_status.clone())
            .await;
        if let Some(lifecycle_status) = lifecycle_status {
            self.persist_thread_status(thread_id, &lifecycle_status)
                .await;
        }
        Ok(NativeResumeOutcome::Finished(Ok(run_config)))
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the startup-resume guard is held across the per-thread load so exactly one restore runs per thread and later callers observe the already-loaded thread"
    )]
    pub(super) async fn restore_active_event_subscription_threads_on_startup_inner(&self) {
        let thread_ids = match self
            .thread_store
            .list_thread_ids_with_active_subscriptions()
            .await
        {
            Ok(thread_ids) => thread_ids,
            Err(err) => {
                tracing::warn!("failed to list persisted active subscription threads: {err}");
                return;
            }
        };

        consume_bounded_unordered(
            thread_ids,
            STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY,
            |thread_id| async move {
                let lock = self.thread_state_manager.startup_resume_lock(thread_id).await;
                let _resume = lock.lock().await;
                if self.live_thread_inspection.is_live_thread_loaded(thread_id).await {
                    return (thread_id, Ok(None));
                }
                let result = self
                    .ensure_persisted_native_thread_loaded(
                        thread_id,
                        /*parent_trace*/ None,
                        /*timings*/ None,
                        // Startup subscription restore only re-attaches
                        // listeners for threads the client is watching. It is
                        // not a turn, so it must not start MCP children or
                        // issue a provider request; a later `turn/start`
                        // restores with the normal schedule policy.
                        thread_service::StartupPrewarmPolicy::Defer,
                        // It only needs the run config; skip the restart-history
                        // projection over the whole parsed segment.
                        /*derive_restart_history*/ false,
                    )
                    .await
                    .map(|refresh| refresh.run_config);
                (thread_id, result)
            },
            |(thread_id, result)| match result {
                Ok(_) => {
                    tracing::info!(
                        thread_id = %thread_id,
                        "restored persisted event subscriptions on app-server startup"
                    );
                }
                Err(err) => {
                    tracing::warn!(
                        thread_id = %thread_id,
                        "failed to restore persisted event subscriptions on app-server startup: {err:?}"
                    );
                }
            },
        )
        .await;
    }

    async fn loaded_thread_initial_lifecycle_status(
        &self,
        stored_thread: &StoredThread,
        thread_id: ThreadId,
        has_history_subscriptions: bool,
        persisted_subscriptions: Result<
            Option<Vec<protocol::subscriptions::PersistedSubscription>>,
            thread_store_api::ThreadStoreError,
        >,
    ) -> Option<ThreadLifecycleStatus> {
        // Restoring a subscription does not consume a pending restart recovery.
        // The next ordinary turn owns the transition back to active/waiting.
        if matches!(
            stored_thread.thread_status,
            Some(ThreadLifecycleStatus::Final {
                result: app_server_protocol::ThreadLifecycleFinalStatus::Interrupted
                    | app_server_protocol::ThreadLifecycleFinalStatus::RuntimeRestartInterrupted,
            })
        ) {
            return stored_thread.thread_status.clone();
        }
        let has_active_subscriptions = match persisted_subscriptions {
            Ok(Some(subscriptions)) => !subscriptions.is_empty(),
            Ok(None) => has_history_subscriptions,
            Err(err) => {
                tracing::warn!(
                    thread_id = %thread_id,
                    "failed to read persisted subscriptions for restored thread lifecycle: {err}"
                );
                has_history_subscriptions
            }
        };
        if has_active_subscriptions {
            return Some(ThreadLifecycleStatus::Waiting {
                reason: app_server_protocol::ThreadLifecycleWaitReason::EventSubscription,
            });
        }
        stored_thread.thread_status.clone()
    }

    pub(super) async fn read_stored_thread_for_resume(
        &self,
        thread_id: &str,
        path: Option<&PathBuf>,
        include_history: bool,
    ) -> Result<StoredThread, JSONRPCErrorError> {
        let result = if let Some(path) = path {
            self.thread_store
                .read_thread_by_rollout_path(StoreReadThreadByRolloutPathParams {
                    rollout_path: path.clone(),
                    include_archived: true,
                    include_history,
                })
                .await
        } else {
            let existing_thread_id = match ThreadId::from_string(thread_id) {
                Ok(id) => id,
                Err(err) => {
                    return Err(invalid_request(format!("invalid thread id: {err}")));
                }
            };
            let params = StoreReadThreadParams {
                thread_id: existing_thread_id,
                include_archived: true,
                include_history,
            };
            self.thread_store.read_thread(params).await
        };

        result.map_err(thread_store_resume_read_error)
    }

    pub(super) async fn persisted_external_root_thread_facts_for_source(
        &self,
        stored_thread: &StoredThread,
        path: Option<&PathBuf>,
    ) -> Result<Option<thread_service_api::PersistedExternalThreadFacts>, JSONRPCErrorError> {
        let selector = match path {
            Some(path) => {
                thread_service_api::PersistedThreadProviderFactsSelector::RolloutPath(path.clone())
            }
            None => thread_service_api::PersistedThreadProviderFactsSelector::ThreadId(
                stored_thread.thread_id,
            ),
        };
        self.persisted_thread_provider_facts_runtime
            .persisted_external_thread_facts(selector)
            .await
            .map_err(|err| internal_error(format!("failed to inspect thread provider: {err}")))
    }

    pub(super) async fn take_stored_thread_initial_history(
        &self,
        stored_thread: &mut StoredThread,
    ) -> Result<InitialHistory, JSONRPCErrorError> {
        let thread_id = stored_thread.thread_id;
        let history = stored_thread
            .history
            .take()
            .map(|history| history.items)
            .ok_or_else(|| {
                internal_error(format!(
                    "thread {thread_id} did not include persisted history"
                ))
            })?;
        Ok(InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history,
            rollout_path: stored_thread.rollout_path.clone(),
        }))
    }

    pub(super) fn stored_thread_to_api_thread(
        &self,
        stored_thread: StoredThread,
        fallback_provider: &str,
        include_turns: bool,
    ) -> Thread {
        let (mut thread, history) =
            thread_from_stored_thread(stored_thread, fallback_provider, &self.config.cwd);
        if include_turns && let Some(history) = history {
            populate_thread_turns_from_history(
                &mut thread,
                &history.items,
                /*active_turn*/ None,
            );
        }
        thread
    }

    pub(super) async fn send_external_root_readonly_resume_response(
        &self,
        request_id: ConnectionRequestId,
        stored_thread: StoredThread,
        include_turns: bool,
        redact_resume_payloads: bool,
    ) {
        let persisted_model = stored_thread.model.clone().unwrap_or_default();
        let persisted_reasoning_effort = stored_thread.reasoning_effort;
        let persisted_approval_mode = stored_thread.approval_mode;
        let persisted_sandbox_policy = stored_thread.sandbox_policy.clone();
        let fallback_provider = self.config.model_provider_id.as_str();
        let mut thread =
            self.stored_thread_to_api_thread(stored_thread, fallback_provider, include_turns);
        set_thread_status_and_interrupt_stale_turns(
            &mut thread,
            ThreadLifecycleStatus::NotLoaded,
            /*has_live_in_progress_turn*/ false,
        );
        let permission_profile =
            protocol::models::PermissionProfile::from_legacy_sandbox_policy_for_cwd(
                &persisted_sandbox_policy,
                thread.cwd.as_path(),
            );
        let sandbox = thread_response_sandbox_policy(&permission_profile, thread.cwd.as_path());
        let instruction_sources = self.instruction_sources_for_cwd(&thread.cwd).await;
        if redact_resume_payloads {
            redact_thread_resume_payloads(&mut thread);
        }
        let response = ThreadResumeResponse {
            model: persisted_model,
            model_provider: thread.model_provider.clone(),
            service_tier: None,
            cwd: thread.cwd.clone(),
            runtime_workspace_roots: self.config.effective_workspace_roots(),
            instruction_sources,
            approval_policy: persisted_approval_mode.into(),
            approvals_reviewer: self.config.approvals_reviewer.into(),
            sandbox,
            permission_profile: Some(permission_profile.into()),
            active_permission_profile: None,
            reasoning_effort: persisted_reasoning_effort,
            thread,
        };
        self.outgoing.send_response(request_id, response).await;
    }

    pub(super) async fn read_stored_thread_for_new_fork(
        &self,
        thread_id: ThreadId,
        include_history: bool,
    ) -> Result<StoredThread, JSONRPCErrorError> {
        self.thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                include_history,
            })
            .await
            .map_err(thread_store_resume_read_error)
    }

    pub(super) async fn load_thread_from_resume_source_or_send_internal(
        &self,
        thread_id: ThreadId,
        thread_history: &InitialHistory,
        rollout_path: &Path,
        resume_source_thread: Option<StoredThread>,
        include_turns: bool,
    ) -> std::result::Result<
        (
            Thread,
            super::context_usage_replay::ReplayThreadUsageSnapshot,
            thread_service_api::LiveThreadSnapshot,
        ),
        String,
    > {
        let live_snapshot = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
            .map_err(|err| format!("failed to read live thread snapshot: {err}"))?;
        let config_snapshot = &live_snapshot.config_snapshot;
        let session_id = live_snapshot.info.session_id.to_string();
        let thread = match thread_history {
            InitialHistory::Resumed(resumed) => {
                let fallback_provider = config_snapshot.model_provider_id.as_str();
                if let Some(stored_thread) = resume_source_thread {
                    Ok(thread_from_stored_thread(
                        StoredThread {
                            history: None,
                            ..stored_thread
                        },
                        fallback_provider,
                        &self.config.cwd,
                    )
                    .0)
                } else {
                    match self
                        .thread_store
                        .read_thread(StoreReadThreadParams {
                            thread_id: resumed.conversation_id,
                            include_archived: true,
                            include_history: false,
                        })
                        .await
                    {
                        Ok(stored_thread) => Ok(thread_from_stored_thread(
                            stored_thread,
                            fallback_provider,
                            &self.config.cwd,
                        )
                        .0),
                        Err(read_err) => {
                            Err(format!("failed to read thread from store: {read_err}"))
                        }
                    }
                }
            }
            InitialHistory::Forked(items) => {
                let mut thread = build_thread_from_snapshot(
                    thread_id,
                    session_id.clone(),
                    config_snapshot,
                    Some(rollout_path.into()),
                );
                thread.preview = preview_from_rollout_items(items);
                Ok(thread)
            }
            InitialHistory::New | InitialHistory::Cleared => Err(format!(
                "failed to build resume response for thread {thread_id}: initial history missing"
            )),
        };
        let mut thread = thread?;
        thread.id = thread_id.to_string();
        thread.session_id = session_id;
        thread.path = Some(rollout_path.to_path_buf());
        let history_items = thread_history.get_rollout_items();
        apply_thread_usage_from_rollout_items(&mut thread, history_items.as_slice());
        let usage_snapshot = super::context_usage_replay::usage_snapshot_for_rollout(
            self.live_thread_usage.as_ref(),
            thread_id,
            history_items.as_slice(),
            thread_service_api::LiveThreadContextUsageMode::Include,
        )
        .await;
        if let Some(token_usage) = usage_snapshot.token_usage.clone().map(Into::into) {
            thread.token_usage = Some(token_usage);
        }
        if thread.context_usage.is_none() {
            thread.context_usage = Some(usage_snapshot.context_usage.clone().into());
        }
        if include_turns {
            populate_thread_turns_from_history(
                &mut thread,
                history_items.as_slice(),
                /*active_turn*/ None,
            );
        }
        self.attach_thread_name(thread_id, &mut thread).await;
        thread.cache_usage = Some(usage_snapshot.cache_usage.clone());
        Ok((thread, usage_snapshot, live_snapshot))
    }

    pub(super) async fn attach_thread_name(&self, thread_id: ThreadId, thread: &mut Thread) {
        if let Ok(stored_thread) = self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            && let Some(title) = stored_thread.name.as_deref().map(str::trim)
            && !title.is_empty()
        {
            thread.name = Some(title.to_string());
        }
    }

    pub(super) async fn thread_fork_inner(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadForkParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<(), JSONRPCErrorError> {
        let route = resolve_root_thread_provider(
            self.thread_provider_catalog.as_ref(),
            None,
            thread_service_api::ThreadProviderRootCapability::ForkThread,
        )?;
        debug_assert_eq!(route, thread_service_api::RootThreadProviderRoute::Native);
        let ThreadForkParams {
            thread_id,
            path,
            model,
            model_provider,
            service_tier,
            cwd,
            runtime_workspace_roots,
            approval_policy,
            approvals_reviewer,
            sandbox,
            permissions,
            config: cli_overrides,
            base_instructions,
            developer_instructions,
            ephemeral,
            thread_source,
            exclude_turns,
            persist_extended_history,
        } = params;
        let include_turns = !exclude_turns;
        if sandbox.is_some() && permissions.is_some() {
            return Err(invalid_request(
                "`permissions` cannot be combined with `sandbox`",
            ));
        }
        if persist_extended_history {
            self.send_persist_extended_history_deprecation_notice(request_id.connection_id)
                .await;
        }

        let source_thread = self
            .read_stored_thread_for_resume(&thread_id, path.as_ref(), /*include_history*/ true)
            .await?;
        if self
            .persisted_external_root_thread_facts_for_source(&source_thread, path.as_ref())
            .await?
            .is_none()
        {
            reject_unsupported_external_root_thread_provider(
                self.thread_provider_catalog.as_ref(),
                source_thread.model_provider.as_str(),
                thread_service_api::ThreadProviderRootCapability::ForkThread,
            )?;
        }
        let source_thread_id = source_thread.thread_id;
        let source_is_chat = !source_thread.source.is_non_root_agent()
            && (matches!(
                source_thread.root_thread_mode,
                Some(protocol::protocol::RootThreadMode::Chat)
            ) || (source_thread.root_thread_mode.is_none()
                && matches!(
                    source_thread.thread_source,
                    Some(protocol::protocol::ThreadSource::User)
                )
                && source_thread
                    .agent_path
                    .as_deref()
                    .is_some_and(thread_service_api::is_generated_chat_root_agent_path)));
        let fork_root_thread_mode = source_thread
            .root_thread_mode
            .or_else(|| source_is_chat.then_some(protocol::protocol::RootThreadMode::Chat));
        let history_items = source_thread
            .history
            .as_ref()
            .map(|history| history.items.clone())
            .ok_or_else(|| {
                internal_error(format!(
                    "thread {source_thread_id} did not include persisted history"
                ))
            })?;
        let history_cwd = Some(source_thread.cwd.clone());

        // Persist Windows sandbox mode.
        let mut cli_overrides = cli_overrides.unwrap_or_default();
        if cfg!(windows) {
            match WindowsSandboxLevel::from_config(&self.config) {
                WindowsSandboxLevel::Elevated => {
                    cli_overrides
                        .insert("windows.sandbox".to_string(), serde_json::json!("elevated"));
                }
                WindowsSandboxLevel::RestrictedToken => {
                    cli_overrides.insert(
                        "windows.sandbox".to_string(),
                        serde_json::json!("unelevated"),
                    );
                }
                WindowsSandboxLevel::Disabled => {}
            }
        }
        let request_overrides = if cli_overrides.is_empty() {
            None
        } else {
            Some(cli_overrides)
        };
        let mut typesafe_overrides = self.build_thread_config_overrides(
            model,
            model_provider,
            service_tier,
            cwd,
            runtime_workspace_roots,
            approval_policy,
            approvals_reviewer,
            sandbox,
            permissions,
            base_instructions,
            developer_instructions,
            /*personality*/ None,
        );
        typesafe_overrides.ephemeral = ephemeral.then_some(true);
        // Derive a Config using the same logic as new conversation, honoring overrides if provided.
        let config = self
            .config_manager
            .load_for_cwd(request_overrides, typesafe_overrides, history_cwd)
            .await
            .map_err(|err| config_load_error(&err))?;

        let fallback_model_provider = config.model_provider_id.clone();
        let instruction_sources = Self::instruction_sources_from_config(&config).await;

        let new_thread = self
            .native_thread_creation
            .fork_thread_from_history(
                ForkSnapshot::Interrupted,
                config,
                InitialHistory::Resumed(ResumedHistory {
                    conversation_id: source_thread_id,
                    history: history_items.clone(),
                    rollout_path: source_thread.rollout_path.clone(),
                }),
                source_is_chat.then(|| AgentMetadata {
                    agent_path: Some(thread_service_api::new_chat_root_agent_path()),
                    ..Default::default()
                }),
                fork_root_thread_mode,
                thread_source.map(Into::into),
                /*persist_extended_history*/ false,
                self.request_trace_context(&request_id).await,
            )
            .await
            .map_err(|err| match err {
                CodexErr::Io(_) | CodexErr::Json(_) => {
                    invalid_request(format!("failed to load thread {source_thread_id}: {err}"))
                }
                err => thread_materialization_error("forking", err),
            })?;
        let ThreadProcessorNewThread {
            thread_id,
            session_configured,
            ..
        } = thread_processor_new_thread(new_thread);

        self.set_app_server_client_info(
            thread_id,
            app_server_client_name,
            app_server_client_version,
        )
        .await?;

        // Auto-attach a conversation listener when forking a thread.
        log_listener_attach_result(
            self.ensure_conversation_listener(thread_id, request_id.connection_id)
                .await,
            thread_id,
            request_id.connection_id,
            "thread",
        );

        // Persistent forks materialize their own rollout immediately. Ephemeral forks stay
        // pathless, so they rebuild their visible history from the copied source history instead.
        let mut ephemeral_config_snapshot = None;
        let mut thread = if session_configured.rollout_path.is_some() {
            let stored_thread = self
                .read_stored_thread_for_new_fork(thread_id, include_turns)
                .await?;
            self.stored_thread_to_api_thread(
                stored_thread,
                fallback_model_provider.as_str(),
                include_turns,
            )
        } else {
            let config_snapshot = self
                .live_thread_inspection
                .live_thread_config_snapshot(thread_id)
                .await
                .map_err(|err| internal_error(format!("error forking thread: {err}")))?;
            // forked thread names do not inherit the source thread name
            let mut thread = build_thread_from_snapshot(
                thread_id,
                session_configured.session_id.to_string(),
                &config_snapshot,
                /*path*/ None,
            );
            thread.preview = preview_from_rollout_items(&history_items);
            thread.forked_from_id = Some(source_thread_id.to_string());
            if include_turns {
                populate_thread_turns_from_history(
                    &mut thread,
                    &history_items,
                    /*active_turn*/ None,
                );
            }
            apply_fork_config_metadata(&mut thread, &config_snapshot);
            ephemeral_config_snapshot = Some(config_snapshot);
            thread
        };
        thread.session_id = session_configured.session_id.to_string();
        let config_snapshot = match ephemeral_config_snapshot {
            Some(config_snapshot) => config_snapshot,
            None => {
                let config_snapshot = self
                    .live_thread_inspection
                    .live_thread_config_snapshot(thread_id)
                    .await
                    .map_err(|err| internal_error(format!("error forking thread: {err}")))?;
                apply_fork_config_metadata(&mut thread, &config_snapshot);
                config_snapshot
            }
        };
        let usage_snapshot = super::context_usage_replay::usage_snapshot_for_rollout(
            self.live_thread_usage.as_ref(),
            thread_id,
            history_items.as_slice(),
            thread_service_api::LiveThreadContextUsageMode::Include,
        )
        .await;
        if let Some(token_usage) = usage_snapshot.token_usage.clone().map(Into::into) {
            thread.token_usage = Some(token_usage);
        }
        if thread.context_usage.is_none() {
            thread.context_usage = Some(usage_snapshot.context_usage.clone().into());
        }
        thread.cache_usage = Some(usage_snapshot.cache_usage.clone());

        self.thread_watch_manager
            .upsert_thread_silently(thread.clone())
            .await;

        thread.lifecycle_status = resolve_thread_status(
            self.thread_watch_manager
                .loaded_status_for_thread(&thread.id)
                .await,
            /*has_in_progress_turn*/ false,
        );
        let sandbox = thread_response_sandbox_policy(
            &config_snapshot.permission_profile,
            config_snapshot.cwd.as_path(),
        );
        let active_permission_profile =
            thread_response_active_permission_profile(config_snapshot.active_permission_profile);

        let response = ThreadForkResponse {
            thread: thread.clone(),
            model: config_snapshot.model,
            model_provider: config_snapshot.model_provider_id,
            service_tier: config_snapshot.service_tier,
            cwd: config_snapshot.cwd,
            runtime_workspace_roots: config_snapshot.workspace_roots,
            instruction_sources,
            approval_policy: config_snapshot.approval_policy.into(),
            approvals_reviewer: config_snapshot.approvals_reviewer.into(),
            sandbox,
            permission_profile: Some(config_snapshot.permission_profile.into()),
            active_permission_profile,
            reasoning_effort: config_snapshot.reasoning_effort,
        };

        let notif = thread_started_notification(thread);
        let connection_id = request_id.connection_id;
        let token_usage_thread = include_turns.then(|| response.thread.clone());
        self.outgoing.send_response(request_id, response).await;
        // `excludeTurns` is the cheap fork path, so skip restored usage replay
        // instead of rebuilding history only to attribute a historical update.
        if let Some(token_usage_thread) = token_usage_thread {
            let token_usage_turn_id = latest_token_usage_turn_id_from_rollout_items(
                &history_items,
                token_usage_thread.turns.as_slice(),
            );
            // Mirror the resume contract for forks: the new thread is usable as soon
            // as the response arrives, so restored usage must follow immediately.
            send_thread_token_usage_update_to_connection(
                &self.outgoing,
                connection_id,
                thread_id,
                &token_usage_thread,
                &usage_snapshot,
                token_usage_turn_id,
            )
            .await;
            send_thread_context_usage_update_to_connection(
                &self.outgoing,
                connection_id,
                thread_id,
                &token_usage_thread,
                &usage_snapshot,
                history_items.as_slice(),
            )
            .await;
        }

        self.thread_goal_processor
            .emit_resume_goal_snapshot_and_continue(thread_id)
            .await;
        self.outgoing
            .send_server_notification(ServerNotification::ThreadStarted(notif))
            .await;
        Ok(())
    }
}

fn apply_fork_config_metadata(
    thread: &mut Thread,
    config_snapshot: &thread_service_api::ThreadConfigSnapshot,
) {
    thread.thread_source = config_snapshot.thread_source.map(Into::into);
    overlay_live_root_agent_metadata(thread, config_snapshot);
}

#[cfg(test)]
mod startup_subscription_restore_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use tokio::sync::Semaphore;
    use tokio::sync::mpsc;

    #[tokio::test]
    async fn bounded_restore_attempts_wait_for_all_and_continue_after_error() {
        let total = STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY * 2;
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let attempted = Arc::new(Mutex::new(Vec::new()));
        let consumed = Arc::new(Mutex::new(Vec::new()));
        let permits = Arc::new(Semaphore::new(0));
        let (entered_tx, mut entered_rx) = mpsc::unbounded_channel();

        let task = {
            let active = Arc::clone(&active);
            let max_active = Arc::clone(&max_active);
            let attempted = Arc::clone(&attempted);
            let consumed = Arc::clone(&consumed);
            let permits = Arc::clone(&permits);
            tokio::spawn(async move {
                consume_bounded_unordered(
                    0..total,
                    STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY,
                    |id| {
                        let active = Arc::clone(&active);
                        let max_active = Arc::clone(&max_active);
                        let attempted = Arc::clone(&attempted);
                        let permits = Arc::clone(&permits);
                        let entered_tx = entered_tx.clone();
                        async move {
                            attempted.lock().expect("attempted lock").push(id);
                            let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                            max_active.fetch_max(current, Ordering::SeqCst);
                            entered_tx.send(id).expect("entry observer should remain");
                            let permit = permits.acquire().await.expect("semaphore open");
                            permit.forget();
                            active.fetch_sub(1, Ordering::SeqCst);
                            (id, (id != 2).then_some(()).ok_or("injected failure"))
                        }
                    },
                    |result| consumed.lock().expect("consumed lock").push(result),
                )
                .await;
            })
        };

        for _ in 0..STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY {
            entered_rx
                .recv()
                .await
                .expect("initial attempt should enter");
        }
        assert_eq!(
            active.load(Ordering::SeqCst),
            STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY
        );
        assert_eq!(
            max_active.load(Ordering::SeqCst),
            STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY
        );
        assert!(!task.is_finished());

        permits.add_permits(total - 1);
        for _ in STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY..total {
            entered_rx
                .recv()
                .await
                .expect("remaining attempt should enter");
        }
        tokio::task::yield_now().await;
        assert!(!task.is_finished());

        permits.add_permits(1);
        task.await.expect("bounded restore task should complete");

        let mut attempted = attempted.lock().expect("attempted lock").clone();
        attempted.sort_unstable();
        assert_eq!(attempted, (0..total).collect::<Vec<_>>());
        assert!(max_active.load(Ordering::SeqCst) <= STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY);

        let consumed = consumed.lock().expect("consumed lock");
        assert_eq!(consumed.len(), total);
        assert_eq!(
            consumed
                .iter()
                .filter(|(_, result)| result.is_err())
                .count(),
            1
        );
    }
}

use std::sync::Arc;
use std::time::Duration;

use crate::session::session::Session;
use crate::session::turn_context::TurnContext;
use crate::thread::ThreadService;
use protocol::error::ProtocolResult;
use protocol::models::ResponseItem;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::ThreadRunConfigUpdatedEvent;
use config_service::Config;
use model_service_api::ModelCatalogRefresh;
use thread_service_api::NativeAgentRuntime;
use thread_service_api::NativeTurnEventRuntime;
use thread_service_api::PersistedThreadMetadataRuntime;
use thread_service_api::RootThreadProviderResolutionError;
use thread_service_api::RootThreadProviderRoute;
use thread_service_api::ThreadAgentDeletionRuntime;
use thread_service_api::ThreadModelCatalogEntry;
use thread_service_api::ThreadModelSelection;
use thread_service_api::ThreadUpdateRoleResult;
use thread_service_api::ThreadCreatedEvent;
use thread_service_api::ThreadLifecycleRuntime;
use thread_service_api::ThreadPollEventRequest;
use thread_service_api::ThreadPollEventResult;
use thread_service_api::ThreadPollEventTimeoutMetadata;
use thread_service_api::ThreadProviderCatalogRuntime;
use thread_service_api::ThreadProviderRootCapability;
use thread_service_api::ThreadProviderRuntimeCapabilities;
use thread_service_api::ThreadProviderRuntimeDescriptor;
use thread_service_api::ThreadProviderRuntimeKind;
use thread_service_api::ThreadServiceFuture;
use thread_service_api::ThreadShutdownReport;
use thread_service_api::ThreadTurnCapability;
use tokio::sync::broadcast;
use tool_service_api::FunctionCallError;

fn turn_context(
    turn: Arc<dyn ThreadTurnCapability>,
) -> Result<Arc<TurnContext>, FunctionCallError> {
    if let Some(bound) = turn.as_any().downcast_ref::<crate::bound_tool_execution::BoundTurnCapabilities>() {
        return Ok(Arc::clone(&bound.authority));
    }
    turn.into_any_arc().downcast::<TurnContext>().map_err(|_| {
        FunctionCallError::Fatal("thread turn capability must be TurnContext".to_string())
    })
}

fn bound_turn_context(turn: &dyn ThreadTurnCapability) -> Result<crate::bound_tool_execution::BoundTurnCapabilities, FunctionCallError> {
    if let Some(bound) = turn.as_any().downcast_ref::<crate::bound_tool_execution::BoundTurnCapabilities>() {
        return Ok(bound.clone());
    }
    crate::session_capability::turn_context(turn).map(|turn| turn.self_arc().into())
        .ok_or_else(|| FunctionCallError::Fatal("unsupported tool turn capability".to_string()))
}

fn session(turn: &TurnContext) -> Arc<Session> {
    turn.session_arc()
}

const NATIVE_THREAD_PROVIDER_CAPABILITIES: ThreadProviderRuntimeCapabilities =
    ThreadProviderRuntimeCapabilities {
        start_thread: true,
        send_input: true,
        close_thread: true,
        list_children: true,
        restore_thread: true,
        restore_snapshot: true,
        event_stream: true,
        spawn_child: true,
        compact: true,
        workflow: false,
        poll_event: true,
        command_session: true,
        permissions: true,
        dynamic_tools: true,
        fork_thread: true,
    };

fn runtime_thread_provider_descriptors() -> Vec<ThreadProviderRuntimeDescriptor> {
    vec![
        ThreadProviderRuntimeDescriptor {
            id: "native".to_string(),
            display_name: "Morpheus".to_string(),
            description: "Native Morpheus runtime with agent roles, model catalog, tools, compact, workflow, and unified EventMsg replay.".to_string(),
            kind: ThreadProviderRuntimeKind::Native,
            capabilities: NATIVE_THREAD_PROVIDER_CAPABILITIES,
        },
    ]
}

fn resolve_runtime_root_thread_provider(
    provider_id: Option<&str>,
    capability: ThreadProviderRootCapability,
) -> Result<RootThreadProviderRoute, RootThreadProviderResolutionError> {
    let Some(provider_id) = provider_id else {
        return Ok(RootThreadProviderRoute::Native);
    };
    let Some(descriptor) = runtime_thread_provider_descriptors()
        .into_iter()
        .find(|descriptor| descriptor.id == provider_id)
    else {
        return Err(RootThreadProviderResolutionError::UnknownProvider {
            provider_id: provider_id.to_string(),
            capability,
        });
    };
    if !descriptor.capabilities.supports_root_capability(capability) {
        return Err(RootThreadProviderResolutionError::UnsupportedCapability {
            provider_id: descriptor.id,
            capability,
        });
    }
    match descriptor.kind {
        ThreadProviderRuntimeKind::Native => Ok(RootThreadProviderRoute::Native),
    }
}

impl ThreadLifecycleRuntime for ThreadService {
    fn shutdown_all_threads_bounded<'a>(
        &'a self,
        timeout: Duration,
    ) -> ThreadServiceFuture<'a, ThreadShutdownReport> {
        Box::pin(ThreadService::shutdown_all_threads_bounded(self, timeout))
    }

    fn shutdown_live_thread<'a>(
        &'a self,
        thread_id: protocol::ThreadId,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<String>> {
        Box::pin(ThreadService::shutdown_live_thread(self, thread_id))
    }

    fn remove_live_thread<'a>(
        &'a self,
        thread_id: protocol::ThreadId,
    ) -> ThreadServiceFuture<'a, bool> {
        Box::pin(ThreadService::remove_live_thread(self, thread_id))
    }

    fn subscribe_thread_created(&self) -> broadcast::Receiver<ThreadCreatedEvent> {
        ThreadService::subscribe_thread_created(self)
    }

    fn live_thread_agent_status<'a>(
        &'a self,
        thread_id: protocol::ThreadId,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<protocol::protocol::AgentStatus>> {
        Box::pin(ThreadService::live_thread_agent_status(self, thread_id))
    }

    fn live_thread_runtime_status<'a>(
        &'a self,
        thread_id: protocol::ThreadId,
    ) -> ThreadServiceFuture<'a, protocol::error::ProtocolResult<thread_service_api::ThreadRuntimeStatus>>
    {
        Box::pin(ThreadService::live_thread_runtime_status(self, thread_id))
    }

    fn subscribe_live_thread_status<'a>(
        &'a self,
        thread_id: protocol::ThreadId,
    ) -> ThreadServiceFuture<
        'a,
        protocol::error::ProtocolResult<tokio::sync::watch::Receiver<protocol::protocol::AgentStatus>>,
    > {
        Box::pin(ThreadService::subscribe_live_thread_status(self, thread_id))
    }

    fn active_event_subscriptions(
        &self,
    ) -> Arc<thread_service_api::ActiveEventSubscriptionTracker> {
        ThreadService::active_event_subscriptions(self)
    }
}

async fn thread_model_catalog_entries(
    service: &ThreadService,
    config: &Config,
    include_hidden: bool,
) -> Vec<ThreadModelCatalogEntry> {
    let mut provider_ids = config.model_providers.keys().cloned().collect::<Vec<_>>();
    provider_ids.sort();
    let mut entries = Vec::new();
    for provider_id in provider_ids {
        let Some(provider_info) = config.model_providers.get(&provider_id).cloned() else {
            continue;
        };
        let model_catalog = (provider_id == config.model_provider_id)
            .then(|| config.model_catalog.clone())
            .flatten();
        let presets = service
            .list_models_for_provider(
                config,
                &provider_id,
                provider_info,
                model_catalog,
                // Model tools must stay responsive; they read the existing
                // catalog instead of triggering a network refresh.
                ModelCatalogRefresh::Offline,
            )
            .await;
        for preset in presets {
            if !include_hidden && !preset.show_in_picker {
                continue;
            }
            entries.push(ThreadModelCatalogEntry {
                model: preset.model.to_string(),
                model_provider: provider_id.clone(),
                display_name: preset.display_name.to_string(),
                description: preset.description.to_string(),
                context_window: preset.context_window,
                default_reasoning_effort: Some(preset.default_reasoning_effort.to_string()),
                supported_reasoning_efforts: preset
                    .supported_reasoning_efforts
                    .into_iter()
                    .map(|effort| effort.effort.to_string())
                    .collect(),
                is_default: preset.is_default,
            });
        }
    }
    entries
}

impl NativeAgentRuntime for ThreadService {
    fn update_role<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        _call_id: String,
        description: String,
        instructions: String,
    ) -> ThreadServiceFuture<'a, Result<ThreadUpdateRoleResult, FunctionCallError>> {
        Box::pin(async move {
            let turn = turn_context(turn)?;
            session(turn.as_ref())
                .update_role_for_next_compact(description, instructions)
                .await
                .map_err(FunctionCallError::RespondToModel)
        })
    }

    fn list_models<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        include_hidden: bool,
    ) -> ThreadServiceFuture<'a, Result<Vec<ThreadModelCatalogEntry>, FunctionCallError>> {
        Box::pin(async move {
            let turn = turn_context(turn)?;
            let config = session(turn.as_ref()).get_config().await;
            Ok(thread_model_catalog_entries(self, &config, include_hidden).await)
        })
    }

    fn set_model<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        selection: ThreadModelSelection,
    ) -> ThreadServiceFuture<'a, Result<protocol::protocol::ThreadRunConfig, FunctionCallError>> {
        Box::pin(async move {
            let turn = turn_context(turn)?;
            let session = session(turn.as_ref());
            let config = session.get_config().await;
            let model = selection.model.trim().to_string();
            if model.is_empty() {
                return Err(FunctionCallError::RespondToModel(
                    "model is required and must be a non-empty string".to_string(),
                ));
            }
            let model_provider = match selection
                .model_provider
                .as_deref()
                .map(str::trim)
                .filter(|provider| !provider.is_empty())
            {
                Some(provider) => {
                    if !config.model_providers.contains_key(provider) {
                        return Err(FunctionCallError::RespondToModel(format!(
                            "unknown model provider `{provider}`; call list_models to see available providers"
                        )));
                    }
                    provider.to_string()
                }
                None => {
                    let entries = thread_model_catalog_entries(self, &config, true).await;
                    let mut providers = entries
                        .into_iter()
                        .filter(|entry| entry.model == model)
                        .map(|entry| entry.model_provider)
                        .collect::<Vec<_>>();
                    providers.sort();
                    providers.dedup();
                    match providers.as_slice() {
                        [provider] => provider.clone(),
                        [] => {
                            return Err(FunctionCallError::RespondToModel(format!(
                                "no catalog entry offers model `{model}`; call list_models and pass modelProvider explicitly"
                            )));
                        }
                        providers => {
                            return Err(FunctionCallError::RespondToModel(format!(
                                "model `{model}` is offered by multiple providers ({}); call list_models and pass modelProvider explicitly",
                                providers.join(", ")
                            )));
                        }
                    }
                }
            };
            let run_config = protocol::protocol::ThreadRunConfig {
                model,
                model_provider,
                reasoning_effort: selection
                    .reasoning_effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|effort| !effort.is_empty())
                    .map(protocol::openai_models::ReasoningEffort::from),
                service_tier: selection
                    .service_tier
                    .as_deref()
                    .map(str::trim)
                    .filter(|tier| !tier.is_empty())
                    .map(str::to_string),
            };
            session
                .update_run_config(run_config.clone())
                .await
                .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?;
            // `update_run_config` persists the durable rollout fact; notify the
            // live event stream so app-server can broadcast
            // `thread/runConfig/updated` to subscribed clients.
            let _ = session
                .get_tx_event()
                .send(Event {
                    id: turn.sub_id.clone(),
                    msg: EventMsg::ThreadRunConfigUpdated(ThreadRunConfigUpdatedEvent {
                        run_config: run_config.clone(),
                    }),
                })
                .await;
            Ok(run_config)
        })
    }
}

impl ThreadProviderCatalogRuntime for ThreadService {
    fn list_thread_providers(&self) -> Vec<ThreadProviderRuntimeDescriptor> {
        runtime_thread_provider_descriptors()
    }

    fn resolve_root_thread_provider(
        &self,
        provider_id: Option<&str>,
        capability: ThreadProviderRootCapability,
    ) -> Result<RootThreadProviderRoute, RootThreadProviderResolutionError> {
        resolve_runtime_root_thread_provider(provider_id, capability)
    }
}

impl ThreadAgentDeletionRuntime for ThreadService {
    fn delete_agent_subtree<'a>(
        &'a self,
        thread_id: protocol::ThreadId,
    ) -> ThreadServiceFuture<'a, ProtocolResult<thread_service_api::AgentSubtreeDeleteResult>> {
        Box::pin(async move { self.agent_control().delete_agent_subtree(thread_id).await })
    }
}


impl PersistedThreadMetadataRuntime for ThreadService {
    fn update_persisted_thread_metadata<'a>(
        &'a self,
        thread_id: protocol::ThreadId,
        patch: thread_store_api::ThreadMetadataPatch,
        include_archived: bool,
    ) -> ThreadServiceFuture<'a, ProtocolResult<thread_store_api::StoredThread>> {
        Box::pin(ThreadService::update_thread_metadata(
            self,
            thread_id,
            patch,
            include_archived,
        ))
    }
}


impl NativeTurnEventRuntime for ThreadService {
    fn poll_event<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        request: ThreadPollEventRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadPollEventResult, FunctionCallError>> {
        Box::pin(async move {
            let turn = turn_context(turn)?;
            let (default_initial_timeout_ms, default_hard_cap_timeout_ms) =
                turn.default_wait_agent_timeouts();
            session(turn.as_ref())
                .poll_event(ThreadPollEventRequest {
                    initial_timeout_ms: Some(
                        request
                            .initial_timeout_ms
                            .unwrap_or(default_initial_timeout_ms),
                    ),
                    hard_cap_timeout_ms: Some(
                        request
                            .hard_cap_timeout_ms
                            .unwrap_or(default_hard_cap_timeout_ms),
                    ),
                })
                .await
        })
    }

    fn poll_event_timeout_metadata<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        request: ThreadPollEventRequest,
    ) -> ThreadServiceFuture<'a, Result<ThreadPollEventTimeoutMetadata, FunctionCallError>> {
        Box::pin(async move {
            let turn = turn_context(turn)?;
            let (default_initial_timeout_ms, default_hard_cap_timeout_ms) =
                turn.default_wait_agent_timeouts();
            session(turn.as_ref())
                .poll_event_timeout_metadata(ThreadPollEventRequest {
                    initial_timeout_ms: Some(
                        request
                            .initial_timeout_ms
                            .unwrap_or(default_initial_timeout_ms),
                    ),
                    hard_cap_timeout_ms: Some(
                        request
                            .hard_cap_timeout_ms
                            .unwrap_or(default_hard_cap_timeout_ms),
                    ),
                })
                .await
        })
    }

    fn record_model_items_and_emit_display_events<'a>(
        &'a self,
        turn: Arc<dyn ThreadTurnCapability>,
        items: Vec<ResponseItem>,
    ) -> ThreadServiceFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let turn = bound_turn_context(turn.as_ref()).map_err(|err| err.to_string())?.owner;
            session(turn.as_ref())
                .record_model_items_and_emit_display_events(turn.as_ref(), items.as_slice())
                .await;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_thread_service_api_split<T>()
    where
        T: ThreadLifecycleRuntime
            + NativeAgentRuntime
            + ThreadProviderCatalogRuntime
            + NativeTurnEventRuntime,
    {
    }

    #[test]
    fn thread_service_implements_split_runtime_traits() {
        assert_thread_service_api_split::<ThreadService>();
    }

    #[test]
    fn runtime_thread_provider_catalog_exposes_root_capabilities() {
        let providers = runtime_thread_provider_descriptors();
        assert_eq!(
            providers
                .iter()
                .map(|provider| provider.id.as_str())
                .collect::<Vec<_>>(),
            vec!["native"]
        );

        let native = providers
            .iter()
            .find(|provider| provider.id == "native")
            .expect("native provider");
        assert_eq!(native.kind, ThreadProviderRuntimeKind::Native);
        assert!(native.capabilities.restore_thread);
        assert!(native.capabilities.restore_snapshot);
        assert!(native.capabilities.fork_thread);

        assert_eq!(
            resolve_runtime_root_thread_provider(
                Some("opencode"),
                ThreadProviderRootCapability::StartThread,
            )
            .unwrap_err(),
            RootThreadProviderResolutionError::UnknownProvider {
                provider_id: "opencode".to_string(),
                capability: ThreadProviderRootCapability::StartThread,
            }
        );
        assert_eq!(
            resolve_runtime_root_thread_provider(
                Some("native"),
                ThreadProviderRootCapability::RestoreSnapshot,
            )
            .unwrap(),
            RootThreadProviderRoute::Native
        );
        assert_eq!(
            resolve_runtime_root_thread_provider(
                Some("unknown"),
                ThreadProviderRootCapability::StartThread,
            )
            .unwrap_err(),
            RootThreadProviderResolutionError::UnknownProvider {
                provider_id: "unknown".to_string(),
                capability: ThreadProviderRootCapability::StartThread,
            }
        );
    }
}

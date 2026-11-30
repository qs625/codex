use crate::bespoke_event_handling::apply_bespoke_event_handling;
use crate::chatgpt_config::chatgpt_config_from_core;
use crate::command_exec::CommandExecManager;
use crate::command_exec::StartCommandExecParams;
use crate::config_manager::ConfigManager;
use crate::error_code::INPUT_TOO_LARGE_ERROR_CODE;
use crate::error_code::invalid_params;
use crate::models::add_configured_model;
use crate::models::supported_models;
use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::ConnectionRequestId;
use crate::outgoing_message::OutgoingMessageSender;
use crate::outgoing_message::RequestContext;
use crate::outgoing_message::ThreadScopedOutgoingMessageSender;
use crate::skills_watcher::SkillsWatcher;
use crate::thread_status::ThreadWatchManager;
use crate::thread_status::resolve_thread_status;
use app_server_protocol::Account;
use app_server_protocol::AccountLoginCompletedNotification;
use app_server_protocol::AccountUpdatedNotification;
use app_server_protocol::AddCreditsNudgeCreditType;
use app_server_protocol::AddCreditsNudgeEmailStatus;
use app_server_protocol::AgentDeleteOutcome;
use app_server_protocol::AgentDeleteParams;
use app_server_protocol::AgentDeleteResponse;
use app_server_protocol::AgentType;
use app_server_protocol::AgentTypeListParams;
use app_server_protocol::AgentTypeListResponse;
use app_server_protocol::AppInfo;
use app_server_protocol::AppListUpdatedNotification;
use app_server_protocol::AppSummary;
use app_server_protocol::AppsListParams;
use app_server_protocol::AppsListResponse;
use app_server_protocol::AskForApproval;
use app_server_protocol::CancelLoginAccountParams;
use app_server_protocol::CancelLoginAccountResponse;
use app_server_protocol::CancelLoginAccountStatus;
use app_server_protocol::ClientInfo;
use app_server_protocol::ClientRequest;
use app_server_protocol::ClientResponsePayload;
use app_server_protocol::CodexErrorInfo;
use app_server_protocol::CollaborationModeListParams;
use app_server_protocol::CollaborationModeListResponse;
use app_server_protocol::CommandExecParams;
use app_server_protocol::CommandExecResizeParams;
use app_server_protocol::CommandExecTerminateParams;
use app_server_protocol::CommandExecWriteParams;
use app_server_protocol::ConfigWarningNotification;
use app_server_protocol::DeprecationNoticeNotification;
use app_server_protocol::DynamicToolSpec as ApiDynamicToolSpec;
use app_server_protocol::EnvironmentAddParams;
use app_server_protocol::EnvironmentAddResponse;
use app_server_protocol::ExperimentalFeature as ApiExperimentalFeature;
use app_server_protocol::ExperimentalFeatureListParams;
use app_server_protocol::ExperimentalFeatureListResponse;
use app_server_protocol::ExperimentalFeatureStage as ApiExperimentalFeatureStage;
use app_server_protocol::FeedbackUploadParams;
use app_server_protocol::FeedbackUploadResponse;
use app_server_protocol::GetAccountParams;
use app_server_protocol::GetAccountRateLimitsResponse;
use app_server_protocol::GetAccountResponse;
use app_server_protocol::GitInfo as ApiGitInfo;
use app_server_protocol::HookMetadata;
use app_server_protocol::HooksListParams;
use app_server_protocol::HooksListResponse;
use app_server_protocol::InitializeParams;
use app_server_protocol::InitializeResponse;
use app_server_protocol::JSONRPCErrorError;
use app_server_protocol::ListMcpServerStatusParams;
use app_server_protocol::ListMcpServerStatusResponse;
use app_server_protocol::LoginAccountParams;
use app_server_protocol::LoginAccountResponse;
use app_server_protocol::LogoutAccountResponse;
use app_server_protocol::MarketplaceAddParams;
use app_server_protocol::MarketplaceAddResponse;
use app_server_protocol::MarketplaceInterface;
use app_server_protocol::MarketplaceRemoveParams;
use app_server_protocol::MarketplaceRemoveResponse;
use app_server_protocol::MarketplaceUpgradeErrorInfo;
use app_server_protocol::MarketplaceUpgradeParams;
use app_server_protocol::MarketplaceUpgradeResponse;
use app_server_protocol::McpResourceReadParams;
use app_server_protocol::McpResourceReadResponse;
use app_server_protocol::McpServerOauthLoginCompletedNotification;
use app_server_protocol::McpServerOauthLoginParams;
use app_server_protocol::McpServerOauthLoginResponse;
use app_server_protocol::McpServerRefreshResponse;
use app_server_protocol::McpServerStatus;
use app_server_protocol::McpServerStatusDetail;
use app_server_protocol::McpServerToolCallParams;
use app_server_protocol::McpServerToolCallResponse;
use app_server_protocol::MemoryResetResponse;
use app_server_protocol::MockExperimentalMethodParams;
use app_server_protocol::MockExperimentalMethodResponse;
use app_server_protocol::ModelListParams;
use app_server_protocol::ModelListResponse;
use app_server_protocol::PermissionProfileSelectionParams;
use app_server_protocol::PluginDetail;
use app_server_protocol::PluginInstallParams;
use app_server_protocol::PluginInstallResponse;
use app_server_protocol::PluginInterface;
use app_server_protocol::PluginListMarketplaceKind;
use app_server_protocol::PluginListParams;
use app_server_protocol::PluginListResponse;
use app_server_protocol::PluginMarketplaceEntry;
use app_server_protocol::PluginReadParams;
use app_server_protocol::PluginReadResponse;
use app_server_protocol::PluginShareCheckoutParams;
use app_server_protocol::PluginShareCheckoutResponse;
use app_server_protocol::PluginShareContext;
use app_server_protocol::PluginShareDeleteParams;
use app_server_protocol::PluginShareDeleteResponse;
use app_server_protocol::PluginShareDiscoverability;
use app_server_protocol::PluginShareListItem;
use app_server_protocol::PluginShareListParams;
use app_server_protocol::PluginShareListResponse;
use app_server_protocol::PluginSharePrincipal;
use app_server_protocol::PluginSharePrincipalType;
use app_server_protocol::PluginShareSaveParams;
use app_server_protocol::PluginShareSaveResponse;
use app_server_protocol::PluginShareTarget;
use app_server_protocol::PluginShareUpdateDiscoverability;
use app_server_protocol::PluginShareUpdateTargetsParams;
use app_server_protocol::PluginShareUpdateTargetsResponse;
use app_server_protocol::PluginSkillReadParams;
use app_server_protocol::PluginSkillReadResponse;
use app_server_protocol::PluginSource;
use app_server_protocol::PluginSummary;
use app_server_protocol::PluginUninstallParams;
use app_server_protocol::PluginUninstallResponse;
use app_server_protocol::RequestId;
use app_server_protocol::ReviewDelivery as ApiReviewDelivery;
use app_server_protocol::ReviewStartParams;
use app_server_protocol::ReviewStartResponse;
use app_server_protocol::ReviewTarget as ApiReviewTarget;
use app_server_protocol::SandboxMode;
use app_server_protocol::SendAddCreditsNudgeEmailParams;
use app_server_protocol::SendAddCreditsNudgeEmailResponse;
use app_server_protocol::ServerNotification;
use app_server_protocol::ServerRequestResolvedNotification;
use app_server_protocol::SkillSummary;
use app_server_protocol::SkillsConfigWriteParams;
use app_server_protocol::SkillsConfigWriteResponse;
use app_server_protocol::SkillsListParams;
use app_server_protocol::SkillsListResponse;
use app_server_protocol::SortDirection;
use app_server_protocol::TerminalPreferredSizeUpdateParams;
use app_server_protocol::TerminalPreferredSizeUpdateResponse;
use app_server_protocol::TerminalSessionDescriptor;
use app_server_protocol::TerminalSessionListParams;
use app_server_protocol::TerminalSessionListResponse;
use app_server_protocol::TerminalSessionOrigin;
use app_server_protocol::TerminalSessionRef;
use app_server_protocol::TerminalSessionResizeParams;
use app_server_protocol::TerminalSessionResizeResponse;
use app_server_protocol::TerminalSessionTerminateParams;
use app_server_protocol::TerminalSessionTerminateResponse;
use app_server_protocol::TerminalSessionWriteParams;
use app_server_protocol::TerminalSessionWriteResponse;
use app_server_protocol::Thread;
use app_server_protocol::ThreadApproveGuardianDeniedActionParams;
use app_server_protocol::ThreadApproveGuardianDeniedActionResponse;
use app_server_protocol::ThreadArchiveParams;
use app_server_protocol::ThreadArchiveResponse;
use app_server_protocol::ThreadArchivedNotification;
use app_server_protocol::ThreadBackgroundTerminalsCleanParams;
use app_server_protocol::ThreadBackgroundTerminalsCleanResponse;
use app_server_protocol::ThreadClientRecoveryRecordParams;
use app_server_protocol::ThreadClientRecoveryRecordResponse;
use app_server_protocol::ThreadClosedNotification;
use app_server_protocol::ThreadCompactStartParams;
use app_server_protocol::ThreadCompactStartResponse;
use app_server_protocol::ThreadDecrementElicitationParams;
use app_server_protocol::ThreadDecrementElicitationResponse;
use app_server_protocol::ThreadForkParams;
use app_server_protocol::ThreadForkResponse;
use app_server_protocol::ThreadGoal;
use app_server_protocol::ThreadGoalClearParams;
use app_server_protocol::ThreadGoalClearResponse;
use app_server_protocol::ThreadGoalClearedNotification;
use app_server_protocol::ThreadGoalGetParams;
use app_server_protocol::ThreadGoalGetResponse;
use app_server_protocol::ThreadGoalSetParams;
use app_server_protocol::ThreadGoalSetResponse;
use app_server_protocol::ThreadGoalUpdatedNotification;
use app_server_protocol::ThreadIncrementElicitationParams;
use app_server_protocol::ThreadIncrementElicitationResponse;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadLifecycleStatus;
use app_server_protocol::ThreadListCwdFilter;
use app_server_protocol::ThreadListParams;
use app_server_protocol::ThreadListResponse;
use app_server_protocol::ThreadLoadedListParams;
use app_server_protocol::ThreadLoadedListResponse;
use app_server_protocol::ThreadMemoryModeSetParams;
use app_server_protocol::ThreadMemoryModeSetResponse;
use app_server_protocol::ThreadMetadataGitInfoUpdateParams;
use app_server_protocol::ThreadMetadataUpdateParams;
use app_server_protocol::ThreadMetadataUpdateResponse;
use app_server_protocol::ThreadNameUpdatedNotification;
use app_server_protocol::ThreadProviderCapabilities;
use app_server_protocol::ThreadProviderDescriptor;
use app_server_protocol::ThreadProviderKind;
use app_server_protocol::ThreadProviderListParams;
use app_server_protocol::ThreadProviderListResponse;
use app_server_protocol::ThreadProviderModelSelection;
use app_server_protocol::ThreadProviderModelSelectionMode;
use app_server_protocol::ThreadReadParams;
use app_server_protocol::ThreadReadResponse;
use app_server_protocol::ThreadRealtimeAppendAudioParams;
use app_server_protocol::ThreadRealtimeAppendAudioResponse;
use app_server_protocol::ThreadRealtimeAppendTextParams;
use app_server_protocol::ThreadRealtimeAppendTextResponse;
use app_server_protocol::ThreadRealtimeListVoicesResponse;
use app_server_protocol::ThreadRealtimeStartParams;
use app_server_protocol::ThreadRealtimeStartResponse;
use app_server_protocol::ThreadRealtimeStartTransport;
use app_server_protocol::ThreadRealtimeStopParams;
use app_server_protocol::ThreadRealtimeStopResponse;
use app_server_protocol::ThreadResumeParams;
use app_server_protocol::ThreadResumeResponse;
use app_server_protocol::ThreadRollbackParams;
use app_server_protocol::ThreadRunConfigSetParams;
use app_server_protocol::ThreadRunConfigSetResponse;
use app_server_protocol::ThreadSetNameParams;
use app_server_protocol::ThreadSetNameResponse;
use app_server_protocol::ThreadShellCommandParams;
use app_server_protocol::ThreadShellCommandResponse;
use app_server_protocol::ThreadSortKey;
use app_server_protocol::ThreadSourceKind;
use app_server_protocol::ThreadStartParams;
use app_server_protocol::ThreadStartResponse;
use app_server_protocol::ThreadStartedNotification;
use app_server_protocol::ThreadTurnsItemsListParams;
use app_server_protocol::ThreadTurnsListParams;
use app_server_protocol::ThreadTurnsListResponse;
use app_server_protocol::ThreadUnarchiveParams;
use app_server_protocol::ThreadUnarchiveResponse;
use app_server_protocol::ThreadUnarchivedNotification;
use app_server_protocol::ThreadUnsubscribeParams;
use app_server_protocol::ThreadUnsubscribeResponse;
use app_server_protocol::ThreadUnsubscribeStatus;
use app_server_protocol::Turn;
use app_server_protocol::TurnEnvironmentParams;
use app_server_protocol::TurnError;
use app_server_protocol::TurnInterruptParams;
use app_server_protocol::TurnInterruptResponse;
use app_server_protocol::TurnItemsView;
use app_server_protocol::TurnStartParams;
use app_server_protocol::TurnStartResponse;
use app_server_protocol::TurnStatus;
use app_server_protocol::TurnSteerParams;
use app_server_protocol::TurnSteerResponse;
use app_server_protocol::UserInput as V2UserInput;
use app_server_protocol::WindowsSandboxReadiness;
use app_server_protocol::WindowsSandboxReadinessResponse;
use app_server_protocol::WindowsSandboxSetupCompletedNotification;
use app_server_protocol::WindowsSandboxSetupMode;
use app_server_protocol::WindowsSandboxSetupStartParams;
use app_server_protocol::WindowsSandboxSetupStartResponse;
use base64::Engine as _;
use chrono::Duration as ChronoDuration;
use chrono::SecondsFormat;
use codex_analytics::AnalyticsEventsClient;
use codex_analytics::AnalyticsJsonRpcError;
use codex_analytics::InputError;
use codex_analytics::TurnSteerRequestError;
use codex_arg0::Arg0DispatchPaths;
use codex_auth_types::AuthMode;
use codex_auth_types::RequestAuthSnapshot;
use codex_chatgpt::connectors as chatgpt_connectors;
use codex_chatgpt::workspace_settings;
use codex_config_types::McpServerTransportConfig;
use codex_exec_server::EnvironmentManager;
use codex_exec_server::LOCAL_FS;
use codex_features::FEATURES;
use codex_features::Feature;
use codex_features::Stage;
use codex_feedback::CodexFeedback;
use codex_feedback::FeedbackAttachmentPath;
use codex_feedback::FeedbackUploadOptions;
use codex_git_info::resolve_root_git_project_for_trust;
use codex_login::AuthManager;
use codex_login::CLIENT_ID;
use codex_login::CodexAuth;
use codex_login::ServerOptions as LoginServerOptions;
use codex_login::ShutdownHandle;
use codex_login::auth::login_with_chatgpt_auth_tokens;
use codex_login::complete_device_code_login;
use codex_login::login_with_api_key;
use codex_login::request_device_code;
use codex_login::run_login_server;
use codex_rmcp_client::perform_oauth_login_return_url;
use codex_sandboxing::WindowsSandboxLevelExt;
use codex_sandboxing::WindowsSandboxSetupMode as CoreWindowsSandboxSetupMode;
use codex_sandboxing::WindowsSandboxSetupRequest;
use codex_sandboxing::sandbox_setup_is_complete;
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_pty::DEFAULT_OUTPUT_BYTES_CAP;
use command_service::create_env;
use command_service_api::ExecCapturePolicy;
use command_service_api::ExecExpiration;
use command_service_api::ExecParams;
use config_service::CloudRequirementsLoadError;
use config_service::CloudRequirementsLoadErrorCode;
use config_service::ConfigLayerStack;
use config_service::project_trust_key;
use mcp_service as core_connectors;
use mcp_service::McpServerStatusSnapshot;
use mcp_service::McpSnapshotDetail;
use mcp_service::collect_mcp_server_status_snapshot_with_detail;
use mcp_service::discover_supported_scopes;
use mcp_service::read_mcp_resource as read_mcp_resource_without_thread;
use mcp_service_api::McpRuntimeEnvironment;
use mcp_types::effective_mcp_servers;
use mcp_types::resolve_oauth_scopes;
use memory_service::clear_memory_roots_contents;
use model_service::builtin_collaboration_mode_presets;
use model_service::create_model_provider;
use model_service_api::ProviderAccountError;
use openai_backend_client::AddCreditsNudgeCreditType as BackendAddCreditsNudgeCreditType;
use openai_backend_client::Client as BackendClient;
use plugin_service::OPENAI_CURATED_MARKETPLACE_NAME;
use plugin_service::PluginInstallError as CorePluginInstallError;
use plugin_service::PluginInstallRequest;
use plugin_service::PluginLoadOutcome;
use plugin_service::PluginReadRequest;
use plugin_service::PluginUninstallError as CorePluginUninstallError;
use plugin_service::PluginsManager;
use plugin_service::RemoteMarketplace;
use plugin_service::RemoteMarketplaceSource;
use plugin_service::RemotePluginCatalogError;
use plugin_service::RemotePluginDetail as RemoteCatalogPluginDetail;
use plugin_service::RemotePluginServiceConfig;
use plugin_service::RemotePluginShareContext as RemoteCatalogPluginShareContext;
use plugin_service::RemotePluginShareSummary as RemoteCatalogPluginShareSummary;
use plugin_service::RemotePluginSummary as RemoteCatalogPluginSummary;
use plugin_service::loader::load_plugin_apps;
use plugin_service::loader::load_plugin_mcp_servers;
use plugin_service::loader::plugin_telemetry_metadata_from_root;
use plugin_service::manifest::PluginManifestInterface;
use plugin_service::marketplace::MarketplaceError;
use plugin_service::marketplace::MarketplacePluginSource;
use plugin_service::marketplace_add::MarketplaceAddError;
use plugin_service::marketplace_add::MarketplaceAddRequest;
use plugin_service::marketplace_add::add_marketplace as add_marketplace_to_codex_home;
use plugin_service::marketplace_remove::MarketplaceRemoveError;
use plugin_service::marketplace_remove::MarketplaceRemoveRequest as CoreMarketplaceRemoveRequest;
use plugin_service::marketplace_remove::remove_marketplace;
use protocol::ThreadId;
use protocol::config_types::CollaborationMode;
use protocol::config_types::ForcedLoginMethod;
use protocol::config_types::Personality;
use protocol::config_types::TrustLevel;
use protocol::config_types::WindowsSandboxLevel;
use protocol::dynamic_tools::DynamicToolSpec as CoreDynamicToolSpec;
use protocol::error::CodexErr;
use protocol::models::ResponseItem;
use protocol::models::SandboxPermissions;
use protocol::permissions::FileSystemSandboxPolicy;
use protocol::protocol::AgentStatus;
use protocol::protocol::ConversationAudioParams;
use protocol::protocol::ConversationStartParams;
use protocol::protocol::ConversationStartTransport;
use protocol::protocol::ConversationTextParams;
use protocol::protocol::InitialHistory;
use protocol::protocol::McpAuthStatus as CoreMcpAuthStatus;
use protocol::protocol::Op;
use protocol::protocol::RateLimitSnapshot as CoreRateLimitSnapshot;
use protocol::protocol::RealtimeVoicesList;
use protocol::protocol::ResumedHistory;
use protocol::protocol::ReviewDelivery as CoreReviewDelivery;
use protocol::protocol::ReviewRequest;
use protocol::protocol::ReviewTarget as CoreReviewTarget;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionConfiguredEvent;
use protocol::protocol::TurnEnvironmentSelection;
use protocol::protocol::USER_MESSAGE_BEGIN;
use protocol::protocol::W3cTraceContext;
use protocol::user_input::MAX_USER_INPUT_TEXT_CHARS;
use protocol::user_input::UserInput as CoreInputItem;
use rollout::EventPersistenceMode;
#[cfg(test)]
use rollout::SessionMeta;
use rollout::is_persisted_rollout_item;
use rollout::state_db::StateDbHandle;
use rollout::state_db::reconcile_rollout;
use state::ThreadMetadata;
use state::log_db::LogDbLayer;
use state_api::ExternalGoalPreviousStatus;
use state_api::ExternalGoalSet;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io::Error as IoError;
use std::path::Path;
use std::path::PathBuf;
use std::result::Result;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;
#[cfg(test)]
use thread_history::ThreadHistoryBuilder;
use thread_service::ForkSnapshot;
use thread_service::NativeThreadCreationRuntime;
use thread_service::NativeThreadEnvironmentRuntime;
use thread_service::NewThread;
use thread_service::StartThreadOptions;
use thread_service::SteerInputError;
use thread_service::ThreadService;
use thread_service::config::Config;
use thread_service::config::ConfigOverrides;
use thread_service::config::NetworkProxyAuditMetadata;
use thread_service::config::edit::ConfigEdit;
use thread_service::config::edit::ConfigEditsBuilder;
use thread_service::path_utils;
use thread_service_api::AppServerClientInfo;
use thread_service_api::CodexThreadTurnContextOverrides;
use thread_service_api::LiveThreadSnapshot;
use thread_service_api::ThreadConfigSnapshot;
use thread_service_api::ThreadCreatedEvent;
use thread_store::ArchiveThreadParams as StoreArchiveThreadParams;
use thread_store::GitInfoPatch as StoreGitInfoPatch;
use thread_store::ListThreadsParams as StoreListThreadsParams;
use thread_store::ReadThreadByRolloutPathParams as StoreReadThreadByRolloutPathParams;
use thread_store::ReadThreadParams as StoreReadThreadParams;
use thread_store::RunConfigPatchMode as StoreRunConfigPatchMode;
use thread_store::SortDirection as StoreSortDirection;
use thread_store::StoredThread;
use thread_store::ThreadMetadataPatch as StoreThreadMetadataPatch;
use thread_store::ThreadSortKey as StoreThreadSortKey;
use thread_store::ThreadStore;
use thread_store::ThreadStoreError;
use tokio::sync::Mutex;
use tokio::sync::Semaphore;
use tokio::sync::SemaphorePermit;
use tokio::sync::broadcast;
use tokio::sync::oneshot;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use toml::Value as TomlValue;
use tracing::Instrument;
use tracing::error;
use tracing::info;
use tracing::warn;
use uuid::Uuid;

#[cfg(test)]
use app_server_protocol::ServerRequest;

mod account_processor;
mod apps_processor;
mod catalog_processor;
mod command_exec_processor;
mod config_processor;
pub(crate) mod context_usage_replay;
mod environment_processor;
mod external_agent_config_processor;
mod feedback_doctor_report;
mod feedback_processor;
mod fs_processor;
mod initialize_processor;
mod marketplace_processor;
mod mcp_processor;
mod plugins;
mod process_exec_processor;
mod remote_control_processor;
mod search;
mod thread_processor;
mod token_usage_replay;
mod turn_processor;
mod windows_sandbox_processor;
mod workflow_processor;

fn parse_environment_selections(
    environments: Option<Vec<TurnEnvironmentParams>>,
    environment_runtime: &dyn NativeThreadEnvironmentRuntime,
) -> Result<Option<Vec<TurnEnvironmentSelection>>, JSONRPCErrorError> {
    let environment_selections = environments.map(|environments| {
        environments
            .into_iter()
            .map(|environment| TurnEnvironmentSelection {
                environment_id: environment.environment_id,
                cwd: environment.cwd,
            })
            .collect::<Vec<_>>()
    });
    if let Some(environment_selections) = environment_selections.as_ref() {
        environment_runtime
            .validate_environment_selections(environment_selections)
            .map_err(|err| invalid_request(environment_selection_error_message(err)))?;
    }
    Ok(environment_selections)
}

#[cfg(test)]
mod environment_selection_tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct EnvironmentRuntime {
        calls: Mutex<Vec<Vec<TurnEnvironmentSelection>>>,
        error: Mutex<Option<CodexErr>>,
    }

    impl NativeThreadEnvironmentRuntime for EnvironmentRuntime {
        fn default_environment_selections(
            &self,
            _cwd: &AbsolutePathBuf,
        ) -> Vec<TurnEnvironmentSelection> {
            panic!("request adapter must not resolve defaults")
        }

        fn validate_environment_selections(
            &self,
            environments: &[TurnEnvironmentSelection],
        ) -> protocol::error::Result<()> {
            self.calls.lock().unwrap().push(environments.to_vec());
            match self.error.lock().unwrap().take() {
                Some(error) => Err(error),
                None => Ok(()),
            }
        }
    }

    #[test]
    fn environment_selection_adapter_preserves_presence_order_and_values() {
        let runtime = EnvironmentRuntime::default();
        assert_eq!(parse_environment_selections(None, &runtime).unwrap(), None);
        assert!(runtime.calls.lock().unwrap().is_empty());
        assert_eq!(
            parse_environment_selections(Some(Vec::new()), &runtime).unwrap(),
            Some(Vec::new())
        );
        assert_eq!(*runtime.calls.lock().unwrap(), vec![Vec::new()]);

        let cwd = AbsolutePathBuf::try_from(std::env::temp_dir()).unwrap();
        let expected: Vec<_> = ["second", " First ", "second"]
            .into_iter()
            .map(|environment_id| TurnEnvironmentSelection {
                environment_id: environment_id.to_string(),
                cwd: cwd.clone(),
            })
            .collect();
        let input = expected
            .iter()
            .map(|selection| TurnEnvironmentParams {
                environment_id: selection.environment_id.clone(),
                cwd: selection.cwd.clone(),
            })
            .collect();
        assert_eq!(
            parse_environment_selections(Some(input), &runtime).unwrap(),
            Some(expected.clone())
        );
        assert_eq!(*runtime.calls.lock().unwrap(), vec![Vec::new(), expected]);
    }

    #[test]
    fn environment_selection_adapter_preserves_rpc_errors() {
        for (error, expected_message) in [
            (
                CodexErr::InvalidRequest("literal invalid environment".to_string()),
                "literal invalid environment",
            ),
            (
                CodexErr::UnsupportedOperation("literal unsupported environment".to_string()),
                "unsupported operation: literal unsupported environment",
            ),
        ] {
            let runtime = EnvironmentRuntime {
                error: Mutex::new(Some(error)),
                ..Default::default()
            };
            let error = parse_environment_selections(Some(Vec::new()), &runtime).unwrap_err();
            assert_eq!(error.code, -32600);
            assert_eq!(error.message, expected_message);
            assert_eq!(error.data, None);
            assert_eq!(*runtime.calls.lock().unwrap(), vec![Vec::new()]);
        }
    }
}

fn is_external_cli_thread_provider_id(id: &str) -> bool {
    thread_service_api::ExternalRootThreadProvider::from_provider_id(id).is_some()
}

pub(crate) use account_processor::AccountRequestProcessor;
pub(crate) use apps_processor::AppsRequestProcessor;
pub(crate) use catalog_processor::CatalogRequestProcessor;
pub(crate) use command_exec_processor::CommandExecRequestProcessor;
pub(crate) use config_processor::ConfigRequestProcessor;
pub(crate) use config_processor::ConfigReloadRuntime;
pub(crate) use environment_processor::EnvironmentRequestProcessor;
pub(crate) use external_agent_config_processor::ExternalAgentConfigRequestProcessor;
pub(crate) use feedback_processor::FeedbackRequestProcessor;
pub(crate) use fs_processor::FsRequestProcessor;
pub(crate) use initialize_processor::InitializeRequestProcessor;
pub(crate) use marketplace_processor::MarketplaceRequestProcessor;
pub(crate) use mcp_processor::McpRequestProcessor;
pub(crate) use plugins::PluginRequestProcessor;
pub(crate) use process_exec_processor::ProcessExecRequestProcessor;
pub(crate) use remote_control_processor::RemoteControlRequestProcessor;
pub(crate) use search::SearchRequestProcessor;
pub(crate) use thread_goal_processor::ThreadGoalRequestProcessor;
pub(crate) use thread_processor::ThreadRequestProcessor;
#[cfg(test)]
pub(crate) use thread_processor::runtime_restart_history;
#[cfg(test)]
pub(crate) use thread_processor::turn_projection_cache_test_counts;
pub(crate) use turn_processor::TurnRequestProcessor;
pub(crate) use turn_processor::TurnStartObservation;
pub(crate) use windows_sandbox_processor::WindowsSandboxRequestProcessor;
pub(crate) use workflow_processor::WorkflowRequestProcessor;

use crate::error_code::internal_error;
use crate::error_code::invalid_request;
use crate::filters::compute_source_filters;
use crate::filters::source_kind_matches;
use crate::thread_state::ConnectionCapabilities;
use crate::thread_state::ThreadListenerCommand;
use crate::thread_state::ThreadState;
use crate::thread_state::ThreadStateManager;
use context_usage_replay::send_thread_context_usage_update_to_connection;
use token_usage_replay::latest_token_usage_turn_id_from_rollout_items;
use token_usage_replay::send_thread_token_usage_update_to_connection;

pub(super) fn thread_materialization_error(action: &str, err: CodexErr) -> JSONRPCErrorError {
    match err {
        CodexErr::InvalidRequest(message) => invalid_request(message),
        CodexErr::AgentPathAmbiguous {
            agent_path,
            thread_ids,
        } => invalid_request(
            CodexErr::AgentPathAmbiguous {
                agent_path,
                thread_ids,
            }
            .to_string(),
        ),
        CodexErr::UnsupportedOperation(message)
            if message.contains("agent path") && message.contains("already exists") =>
        {
            invalid_request(message)
        }
        err => internal_error(format!("error {action} thread: {err}")),
    }
}

async fn load_latest_config_for_request(
    config_manager: &ConfigManager,
    fallback_cwd: Option<PathBuf>,
) -> Result<Config, JSONRPCErrorError> {
    config_manager
        .load_latest_config(fallback_cwd)
        .await
        .map_err(|err| internal_error(format!("failed to reload config: {err}")))
}

mod config_errors;
mod request_errors;
mod thread_goal_processor;
mod thread_lifecycle;
mod thread_resume_projection;
mod thread_resume_redaction;
mod thread_summary;

use self::config_errors::*;
use self::request_errors::*;
use self::thread_goal_processor::api_thread_goal_from_state;
use self::thread_lifecycle::*;
use self::thread_resume_projection::*;
use self::thread_resume_redaction::*;
use self::thread_summary::*;

use self::thread_processor::apply_thread_stats_from_rollout_items;
pub(crate) use self::thread_processor::project_thread_from_runtime_snapshots;
pub(crate) use self::thread_processor::thread_from_stored_thread;
pub(crate) use self::thread_resume_projection::populate_thread_turns_from_history;

#[cfg(test)]
pub(crate) fn build_api_turns_from_rollout_items(items: &[RolloutItem]) -> Vec<Turn> {
    let mut builder = ThreadHistoryBuilder::new();
    for item in items {
        if is_persisted_rollout_item(item, EventPersistenceMode::Limited) {
            builder.handle_rollout_item(item);
        }
    }
    builder.finish()
}

pub(crate) fn apply_thread_cache_usage_from_rollout_items(thread: &mut Thread, items: &[RolloutItem]) {
    thread.cache_usage = Some(thread_service::cache_usage_from_rollout(&thread.id, items));
}

pub(crate) fn prune_turns_to_latest_compaction_boundary(turns: &mut Vec<Turn>) {
    prune_turns_impl(turns, /*skip_compaction_free_turns*/ true);
}

/// `skip_compaction_free_turns` is the only behavior switch: when true, turns
/// with no compaction marker or `:summary` message are not rebuilt, because
/// `normalize_compaction_display_items` and `dedupe_compaction_display_pairs_impl`
/// would return them byte-identical anyway. The reference path passes false.
fn prune_turns_impl(turns: &mut Vec<Turn>, skip_compaction_free_turns: bool) {
    let initialization_fact = turns.iter().find_map(|turn| {
        turn.items.iter().find_map(|item| {
            is_initialization_boundary_item(item).then(|| (turn_metadata_shell(turn), item.clone()))
        })
    });
    let compaction_boundary_fact = turns.iter().rev().find_map(|turn| {
        turn.items.iter().find_map(|item| {
            is_compaction_boundary_item(item).then(|| (turn_metadata_shell(turn), item.clone()))
        })
    });
    let (compaction_fact, same_compaction_boundary) =
        if let Some(fact) = compaction_boundary_fact {
            (
                Some(fact),
                is_compaction_boundary_item as fn(&ThreadItem) -> bool,
            )
        } else {
            (
                turns.iter().rev().find_map(|turn| {
                    turn.items.iter().find_map(|item| {
                        is_compaction_tools_item(item)
                            .then(|| (turn_metadata_shell(turn), item.clone()))
                    })
                }),
                is_compaction_tools_item as fn(&ThreadItem) -> bool,
            )
        };
    for turn in turns.iter_mut() {
        // A turn with no compaction marker or `:summary` message comes out of
        // `normalize_compaction_display_items` byte-identical, so skip the
        // full-item deep clone it would otherwise perform. On a large thread
        // only the compacted turn carries these facts; every later turn was
        // being cloned for nothing.
        if !skip_compaction_free_turns || turn_has_compaction_facts(turn) {
            let items = std::mem::take(&mut turn.items);
            turn.items = normalize_compaction_display_items_owned(items);
        }
    }
    dedupe_compaction_display_pairs_impl(turns, skip_compaction_free_turns);
    let latest_compaction = turns
        .iter()
        .enumerate()
        .flat_map(|(turn_index, turn)| {
            turn.items
                .iter()
                .enumerate()
                .filter(|(_, item)| matches!(item, ThreadItem::ContextCompaction { .. }))
                .map(move |(item_index, _)| (turn_index, item_index))
        })
        .last();
    let Some((turn_index, item_index)) = latest_compaction else {
        return;
    };

    for (index, turn) in turns.iter_mut().enumerate() {
        if index > turn_index {
            continue;
        }
        let prefix_end = if index == turn_index {
            item_index
        } else {
            turn.items.len()
        };
        let mut retained_prefix = retain_compaction_display_pairs(&turn.items[..prefix_end]);
        if index == turn_index {
            // Move the committed head/continuation out of the turn instead of
            // cloning it: this slice carries the (possibly multi-MB) compaction
            // boundary payload, and `turn.items` is replaced below anyway.
            let items = std::mem::take(&mut turn.items);
            retained_prefix.extend(retain_committed_compaction_head_and_continuation_owned(
                items,
                item_index,
            ));
        }
        turn.items = retained_prefix;
    }
    turns.retain(|turn| turn.id != "active-subscriptions" && turn.id != "active-commands");
    turns.retain(|turn| !turn.items.is_empty() || matches!(turn.status, TurnStatus::InProgress));
    let active_segment_has_compact_initialization = turns.iter().any(|turn| {
        turn.items.iter().any(|item| {
            matches!(
                item,
                ThreadItem::InjectedContext {
                    kind: Some(protocol::items::InjectedContextKind::Initialization),
                    injection_reason: Some(reason),
                    ..
                } if reason == "compaction"
            )
        })
    });
    if !active_segment_has_compact_initialization {
        restore_boundary_fact(turns, initialization_fact, is_initialization_boundary_item);
    }
    restore_boundary_fact(turns, compaction_fact, same_compaction_boundary);
}

/// Pre-optimization prune (unconditional normalize + dedupe). Test-only so a
/// parity test can prove the compaction-free-turn fast path is identical.
#[cfg(test)]
pub(crate) fn prune_turns_reference(turns: &mut Vec<Turn>) {
    prune_turns_impl(turns, /*skip_compaction_free_turns*/ false);
}

/// Test-only reference: the exact pre-optimization clone-based prune. The
/// production `prune_turns_impl` now moves items out of each turn instead of
/// deep-cloning them; this keeps the old clone-per-stage implementation verbatim
/// so a parity test can prove the move-based path produces byte-identical turns.
#[cfg(test)]
pub(crate) fn prune_turns_legacy_clone_reference(turns: &mut Vec<Turn>) {
    // Fact collection: clone the boundary items (the unavoidable copy).
    let initialization_fact = turns.iter().find_map(|turn| {
        turn.items.iter().find_map(|item| {
            is_initialization_boundary_item(item).then(|| (turn_metadata_shell(turn), item.clone()))
        })
    });
    let compaction_boundary_fact = turns.iter().rev().find_map(|turn| {
        turn.items.iter().find_map(|item| {
            is_compaction_boundary_item(item).then(|| (turn_metadata_shell(turn), item.clone()))
        })
    });
    let (compaction_fact, same_compaction_boundary) =
        if let Some(fact) = compaction_boundary_fact {
            (Some(fact), is_compaction_boundary_item as fn(&ThreadItem) -> bool)
        } else {
            (
                turns.iter().rev().find_map(|turn| {
                    turn.items.iter().find_map(|item| {
                        is_compaction_tools_item(item)
                            .then(|| (turn_metadata_shell(turn), item.clone()))
                    })
                }),
                is_compaction_tools_item as fn(&ThreadItem) -> bool,
            )
        };
    for turn in turns.iter_mut() {
        if turn_has_compaction_facts(turn) {
            turn.items = normalize_compaction_display_items(&turn.items);
        }
    }
    dedupe_compaction_display_pairs_legacy_clone(turns);
    let latest_compaction = turns
        .iter()
        .enumerate()
        .flat_map(|(turn_index, turn)| {
            turn.items
                .iter()
                .enumerate()
                .filter(|(_, item)| matches!(item, ThreadItem::ContextCompaction { .. }))
                .map(move |(item_index, _)| (turn_index, item_index))
        })
        .last();
    let Some((turn_index, item_index)) = latest_compaction else {
        return;
    };
    for (index, turn) in turns.iter_mut().enumerate() {
        if index > turn_index {
            continue;
        }
        let prefix_end = if index == turn_index { item_index } else { turn.items.len() };
        let mut retained_prefix = retain_compaction_display_pairs(&turn.items[..prefix_end]);
        if index == turn_index {
            retained_prefix.extend(retain_committed_compaction_head_and_continuation(
                &turn.items,
                item_index,
            ));
        }
        turn.items = retained_prefix;
    }
    turns.retain(|turn| turn.id != "active-subscriptions" && turn.id != "active-commands");
    turns.retain(|turn| !turn.items.is_empty() || matches!(turn.status, TurnStatus::InProgress));
    let active_segment_has_compact_initialization = turns.iter().any(|turn| {
        turn.items.iter().any(|item| {
            matches!(
                item,
                ThreadItem::InjectedContext {
                    kind: Some(protocol::items::InjectedContextKind::Initialization),
                    injection_reason: Some(reason),
                    ..
                } if reason == "compaction"
            )
        })
    });
    if !active_segment_has_compact_initialization {
        restore_boundary_fact(turns, initialization_fact, is_initialization_boundary_item);
    }
    restore_boundary_fact(turns, compaction_fact, same_compaction_boundary);
}

/// Test-only clone-based twin of the (now move-based) dedupe stage, used by the
/// legacy reference above.
#[cfg(test)]
fn dedupe_compaction_display_pairs_legacy_clone(turns: &mut [Turn]) {
    let mut latest_marker_positions = HashMap::new();
    let mut summary_items = HashMap::new();
    for (turn_index, turn) in turns.iter().enumerate() {
        for (item_index, item) in turn.items.iter().enumerate() {
            match item {
                ThreadItem::ContextCompaction { id, .. } => {
                    latest_marker_positions.insert(id.clone(), (turn_index, item_index));
                }
                ThreadItem::AgentMessage { id, .. } => {
                    if let Some(compaction_id) = id.strip_suffix(":summary") {
                        summary_items
                            .entry(compaction_id.to_string())
                            .and_modify(|existing| {
                                *existing = merge_compaction_summary_items(existing, item);
                            })
                            .or_insert_with(|| item.clone());
                    }
                }
                _ => {}
            }
        }
    }
    let compaction_ids = latest_marker_positions.keys().cloned().collect::<HashSet<_>>();
    for (turn_index, turn) in turns.iter_mut().enumerate() {
        if !turn_has_compaction_facts(turn) {
            continue;
        }
        let mut items = Vec::new();
        for (item_index, item) in turn.items.iter().enumerate() {
            match item {
                ThreadItem::ContextCompaction { id, .. } => {
                    if latest_marker_positions.get(id) != Some(&(turn_index, item_index)) {
                        continue;
                    }
                    items.push(item.clone());
                    if let Some(summary_item) = summary_items.get(id) {
                        items.push(summary_item.clone());
                    }
                }
                ThreadItem::AgentMessage { id, .. }
                    if id
                        .strip_suffix(":summary")
                        .is_some_and(|compaction_id| compaction_ids.contains(compaction_id)) => {}
                _ => items.push(item.clone()),
            }
        }
        turn.items = items;
    }
}

/// Whether a turn can be affected by the compaction-display normalization.
///
/// `normalize_compaction_display_items` and `dedupe_compaction_display_pairs_impl`
/// only rewrite a turn's items when it holds a `ContextCompaction` marker or a
/// `:summary` agent message. A turn with neither is returned unchanged, so the
/// deep clone both stages perform can be skipped.
fn turn_has_compaction_facts(turn: &Turn) -> bool {
    turn.items.iter().any(|item| match item {
        ThreadItem::ContextCompaction { .. } => true,
        ThreadItem::AgentMessage { id, .. } => id.ends_with(":summary"),
        _ => false,
    })
}

fn is_initialization_boundary_item(item: &ThreadItem) -> bool {
    matches!(
        item,
        ThreadItem::InjectedContext {
            kind: Some(
                protocol::items::InjectedContextKind::Initialization
                    | protocol::items::InjectedContextKind::InitializationTools
            ),
            ..
        }
    )
}

fn is_compaction_boundary_item(item: &ThreadItem) -> bool {
    matches!(
        item,
        ThreadItem::InjectedContext {
            kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
            ..
        }
    )
}

fn is_compaction_tools_item(item: &ThreadItem) -> bool {
    matches!(
        item,
        ThreadItem::InjectedContext {
            kind: Some(protocol::items::InjectedContextKind::CompactionTools),
            ..
        }
    )
}

/// A `Turn` carrying every field except `items`.
///
/// Boundary-fact scans only need the turn's identity and metadata; cloning the
/// whole `items` vector just to read `source_turn.id`/`status` was a large,
/// discarded deep copy on long histories. `restore_boundary_fact` always
/// replaces `items` with the single boundary item, so an empty shell is
/// equivalent. Destructure exhaustively so adding a `Turn` field fails to
/// compile instead of silently dropping it here.
fn turn_metadata_shell(turn: &Turn) -> Turn {
    let Turn {
        id,
        items: _,
        items_view,
        status,
        error,
        started_at,
        completed_at,
        duration_ms,
    } = turn;
    Turn {
        id: id.clone(),
        items: Vec::new(),
        items_view: *items_view,
        status: status.clone(),
        error: error.clone(),
        started_at: *started_at,
        completed_at: *completed_at,
        duration_ms: *duration_ms,
    }
}

fn restore_boundary_fact(
    turns: &mut Vec<Turn>,
    fact: Option<(Turn, ThreadItem)>,
    same_boundary: fn(&ThreadItem) -> bool,
) {
    if let Some((source_turn, item)) = fact {
        let item_id = item.id().to_string();
        for turn in turns.iter_mut() {
            turn.items.retain(|candidate| {
                candidate.id() != item_id && !same_boundary(candidate)
            });
        }
        turns
            .retain(|turn| !turn.items.is_empty() || matches!(turn.status, TurnStatus::InProgress));
        if let Some(turn) = turns.iter_mut().find(|turn| turn.id == source_turn.id) {
            turn.items.insert(0, item);
        } else {
            turns.insert(
                0,
                Turn {
                    items: vec![item],
                    ..source_turn
                },
            );
        }
    }
}

#[cfg(test)]
fn retain_committed_compaction_head_and_continuation(
    items: &[ThreadItem],
    marker_index: usize,
) -> Vec<ThreadItem> {
    let Some(ThreadItem::ContextCompaction { id, .. }) = items.get(marker_index) else {
        return Vec::new();
    };
    let summary_id = format!("{id}:summary");
    let pair_end = if matches!(
        items.get(marker_index + 1),
        Some(ThreadItem::AgentMessage { id, .. }) if id == &summary_id
    ) {
        marker_index + 2
    } else {
        marker_index + 1
    };
    let continuation_index = items[pair_end..]
        .iter()
        .position(|item| matches!(item, ThreadItem::InjectedContext { .. }))
        .map(|index| pair_end + index);

    let mut retained = items[marker_index..pair_end].to_vec();
    if let Some(continuation_index) = continuation_index {
        retained.extend_from_slice(&items[continuation_index..]);
    }
    retained
}

/// Move-based twin of [`retain_committed_compaction_head_and_continuation`].
/// Takes ownership of the turn's items so the retained head pair and the
/// continuation tail (which may carry a multi-MB boundary payload) are moved,
/// not cloned.
fn retain_committed_compaction_head_and_continuation_owned(
    items: Vec<ThreadItem>,
    marker_index: usize,
) -> Vec<ThreadItem> {
    let Some(ThreadItem::ContextCompaction { id, .. }) = items.get(marker_index) else {
        return Vec::new();
    };
    let summary_id = format!("{id}:summary");
    let pair_end = if matches!(
        items.get(marker_index + 1),
        Some(ThreadItem::AgentMessage { id, .. }) if id == &summary_id
    ) {
        marker_index + 2
    } else {
        marker_index + 1
    };
    let continuation_index = items[pair_end..]
        .iter()
        .position(|item| matches!(item, ThreadItem::InjectedContext { .. }))
        .map(|index| pair_end + index);

    let mut iter = items.into_iter();
    // Drop everything before the marker.
    iter.by_ref().take(marker_index).for_each(drop);
    let mut retained: Vec<ThreadItem> = iter.by_ref().take(pair_end - marker_index).collect();
    if let Some(continuation_index) = continuation_index {
        // Skip the gap between pair_end and the continuation, keep the tail.
        iter.by_ref().take(continuation_index - pair_end).for_each(drop);
        retained.extend(iter);
    }
    retained
}

/// `skip_compaction_free_turns` is a pure fast-path switch: when true, turns
/// without compaction facts are left untouched (they would be rebuilt to an
/// identical value anyway). The reference path passes false.
fn dedupe_compaction_display_pairs_impl(turns: &mut [Turn], skip_compaction_free_turns: bool) {
    let mut latest_marker_positions = HashMap::new();
    let mut summary_items = HashMap::new();
    for (turn_index, turn) in turns.iter().enumerate() {
        for (item_index, item) in turn.items.iter().enumerate() {
            match item {
                ThreadItem::ContextCompaction { id, .. } => {
                    latest_marker_positions.insert(id.clone(), (turn_index, item_index));
                }
                ThreadItem::AgentMessage { id, .. } => {
                    if let Some(compaction_id) = id.strip_suffix(":summary") {
                        summary_items
                            .entry(compaction_id.to_string())
                            .and_modify(|existing| {
                                *existing = merge_compaction_summary_items(existing, item);
                            })
                            .or_insert_with(|| item.clone());
                    }
                }
                _ => {}
            }
        }
    }
    let compaction_ids = latest_marker_positions
        .keys()
        .cloned()
        .collect::<HashSet<_>>();

    for (turn_index, turn) in turns.iter_mut().enumerate() {
        // Compaction-free turns pass through unchanged; skip rebuilding (and
        // deep-cloning) their items.
        if skip_compaction_free_turns && !turn_has_compaction_facts(turn) {
            continue;
        }
        // Move items out of the turn and rebuild by moving, so a multi-MB
        // payload on a kept item is not deep-cloned just to survive the dedupe.
        let owned = std::mem::take(&mut turn.items);
        let mut items = Vec::with_capacity(owned.len());
        for (item_index, item) in owned.into_iter().enumerate() {
            match &item {
                ThreadItem::ContextCompaction { id, .. } => {
                    if latest_marker_positions.get(id) != Some(&(turn_index, item_index)) {
                        continue;
                    }
                    let id = id.clone();
                    items.push(item);
                    if let Some(summary_item) = summary_items.get(&id) {
                        items.push(summary_item.clone());
                    }
                }
                ThreadItem::AgentMessage { id, .. }
                    if id
                        .strip_suffix(":summary")
                        .is_some_and(|compaction_id| compaction_ids.contains(compaction_id)) => {}
                _ => items.push(item),
            }
        }
        turn.items = items;
    }
}

fn merge_compaction_summary_items(existing: &ThreadItem, next: &ThreadItem) -> ThreadItem {
    match (existing, next) {
        (
            ThreadItem::AgentMessage {
                text: existing_text,
                phase: existing_phase,
                memory_citation: existing_memory_citation,
                ..
            },
            ThreadItem::AgentMessage {
                id,
                text: next_text,
                phase: next_phase,
                memory_citation: next_memory_citation,
            },
        ) => ThreadItem::AgentMessage {
            id: id.clone(),
            text: prefer_more_complete_summary_text(existing_text, next_text).to_string(),
            phase: next_phase.clone().or_else(|| existing_phase.clone()),
            memory_citation: next_memory_citation
                .clone()
                .or_else(|| existing_memory_citation.clone()),
        },
        _ => next.clone(),
    }
}

#[cfg(test)]
fn normalize_compaction_display_items(items: &[ThreadItem]) -> Vec<ThreadItem> {
    let compaction_ids = items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::ContextCompaction { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let summary_items = items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::AgentMessage { id, .. } => id
                .strip_suffix(":summary")
                .filter(|compaction_id| compaction_ids.contains(compaction_id))
                .map(|compaction_id| (compaction_id, item)),
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    let mut normalized = Vec::new();

    for item in items {
        match item {
            ThreadItem::ContextCompaction { id, summary } => {
                normalized.push(ThreadItem::ContextCompaction {
                    id: id.clone(),
                    summary: None,
                });
                let typed_summary = summary_items.get(id.as_str());
                let typed_summary_text = typed_summary.and_then(|item| match item {
                    ThreadItem::AgentMessage { text, .. } => Some(text.as_str()),
                    _ => None,
                });
                let (summary_text, preserve_whitespace) = prefer_compaction_summary_text(
                    summary.as_deref().unwrap_or_default(),
                    typed_summary_text.unwrap_or_default(),
                );
                let summary_text = if preserve_whitespace {
                    summary_text
                } else {
                    summary_text.trim()
                };
                if !summary_text.trim().is_empty() {
                    let (phase, memory_citation) = typed_summary
                        .and_then(|item| match item {
                            ThreadItem::AgentMessage {
                                phase,
                                memory_citation,
                                ..
                            } => Some((phase.clone(), memory_citation.clone())),
                            _ => None,
                        })
                        .unwrap_or((None, None));
                    normalized.push(ThreadItem::AgentMessage {
                        id: format!("{id}:summary"),
                        text: summary_text.to_string(),
                        phase,
                        memory_citation,
                    });
                }
            }
            ThreadItem::AgentMessage { id, .. }
                if id
                    .strip_suffix(":summary")
                    .is_some_and(|compaction_id| compaction_ids.contains(compaction_id)) => {}
            _ => normalized.push(item.clone()),
        }
    }

    normalized
}

/// Move-based twin of [`normalize_compaction_display_items`] for callers that
/// own the items (prune). Produces the identical `Vec<ThreadItem>` but moves
/// each kept item instead of cloning it, so a multi-MB `InjectedContext`
/// payload is not deep-copied just to survive the rebuild.
fn normalize_compaction_display_items_owned(items: Vec<ThreadItem>) -> Vec<ThreadItem> {
    // Own the id set / summary map so `items` can be moved in the loop below.
    let compaction_ids = items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::ContextCompaction { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect::<HashSet<String>>();
    // Owned clone of each compaction summary message (a small AgentMessage, not
    // the multi-MB boundary payload) so `items` can be moved in the loop below.
    let summary_items = items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::AgentMessage { id, .. } => id
                .strip_suffix(":summary")
                .filter(|compaction_id| compaction_ids.contains(*compaction_id))
                .map(|compaction_id| (compaction_id.to_string(), item.clone())),
            _ => None,
        })
        .collect::<HashMap<String, ThreadItem>>();
    let mut normalized = Vec::with_capacity(items.len());

    for item in items {
        match item {
            ThreadItem::ContextCompaction { id, summary } => {
                let typed_summary = summary_items.get(id.as_str());
                let typed_summary_text = typed_summary.and_then(|item| match item {
                    ThreadItem::AgentMessage { text, .. } => Some(text.as_str()),
                    _ => None,
                });
                let (summary_text, preserve_whitespace) = prefer_compaction_summary_text(
                    summary.as_deref().unwrap_or_default(),
                    typed_summary_text.unwrap_or_default(),
                );
                let summary_text = if preserve_whitespace {
                    summary_text
                } else {
                    summary_text.trim()
                };
                let summary_meta = if !summary_text.trim().is_empty() {
                    let (phase, memory_citation) = typed_summary
                        .and_then(|item| match item {
                            ThreadItem::AgentMessage { phase, memory_citation, .. } =>
                                Some((phase.clone(), memory_citation.clone())),
                            _ => None,
                        })
                        .unwrap_or((None, None));
                    Some((summary_text.to_string(), phase, memory_citation))
                } else {
                    None
                };
                normalized.push(ThreadItem::ContextCompaction { id: id.clone(), summary: None });
                if let Some((text, phase, memory_citation)) = summary_meta {
                    normalized.push(ThreadItem::AgentMessage {
                        id: format!("{id}:summary"),
                        text,
                        phase,
                        memory_citation,
                    });
                }
            }
            ThreadItem::AgentMessage { ref id, .. }
                if id
                    .strip_suffix(":summary")
                    .is_some_and(|compaction_id| compaction_ids.contains(compaction_id)) => {}
            other => normalized.push(other),
        }
    }

    normalized
}

fn prefer_compaction_summary_text<'a>(
    marker_summary: &'a str,
    typed_summary: &'a str,
) -> (&'a str, bool) {
    if marker_summary.trim().is_empty() {
        (typed_summary, true)
    } else if marker_summary == typed_summary {
        (typed_summary, true)
    } else if typed_summary.trim().is_empty() || marker_summary.starts_with(typed_summary) {
        (marker_summary, false)
    } else {
        (typed_summary, true)
    }
}

fn prefer_more_complete_summary_text<'a>(existing: &'a str, next: &'a str) -> &'a str {
    if existing == next || existing.starts_with(next) {
        existing
    } else {
        next
    }
}

fn retain_compaction_display_pairs(items: &[ThreadItem]) -> Vec<ThreadItem> {
    let mut retained = Vec::new();
    let mut index = 0;
    while index < items.len() {
        let ThreadItem::ContextCompaction { id, .. } = &items[index] else {
            index += 1;
            continue;
        };
        retained.push(items[index].clone());
        if let Some(ThreadItem::AgentMessage { id: summary_id, .. }) = items.get(index + 1) {
            if summary_id == &format!("{id}:summary") {
                retained.push(items[index + 1].clone());
                index += 1;
            }
        }
        index += 1;
    }
    retained
}

#[cfg(test)]
mod build_api_turns_from_rollout_items_tests {
    use super::build_api_turns_from_rollout_items;
    use super::prune_turns_to_latest_compaction_boundary;
    use app_server_protocol::CommandAction;
    use app_server_protocol::CommandExecutionNotifyOn as ApiCommandExecutionNotifyOn;
    use app_server_protocol::CommandExecutionSource;
    use app_server_protocol::CommandExecutionStatus;
    use app_server_protocol::DynamicToolCallStatus;
    use app_server_protocol::ThreadItem;
    use app_server_protocol::Turn;
    use app_server_protocol::TurnStatus;
    use codex_utils_absolute_path::test_support::PathBufExt;
    use codex_utils_absolute_path::test_support::test_path_buf;
    use pretty_assertions::assert_eq;
    use protocol::models::ContentItem;
    use protocol::models::ResponseItem;
    use protocol::parse_command::ParsedCommand;
    use protocol::protocol::EventMsg;
    use protocol::protocol::ExecCommandBeginEvent;
    use protocol::protocol::ExecCommandEndEvent;
    use protocol::protocol::ExecCommandNotifyOn;
    use protocol::protocol::ExecCommandSource as CoreExecCommandSource;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::RolloutLine;
    use protocol::protocol::TurnContextItem;
    use protocol::protocol::TurnStartedEvent;
    use rollout::EventPersistenceMode;
    use rollout::persisted_rollout_items;
    use std::time::Duration;

    fn completed_turn(id: &str, items: Vec<ThreadItem>) -> Turn {
        Turn {
            id: id.into(),
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
            items_view: app_server_protocol::TurnItemsView::Full,
            items,
        }
    }

    fn rollout_items_from_jsonl(jsonl: &str) -> Vec<RolloutItem> {
        jsonl
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| {
                serde_json::from_str::<RolloutLine>(line)
                    .expect("rollout line fixture parses")
                    .item
            })
            .collect()
    }

    fn agent_message(id: &str, text: &str) -> ThreadItem {
        ThreadItem::AgentMessage {
            id: id.into(),
            text: text.into(),
            phase: None,
            memory_citation: None,
        }
    }

    fn context_compaction(id: &str) -> ThreadItem {
        ThreadItem::ContextCompaction {
            id: id.into(),
            summary: None,
        }
    }

    fn compaction_pair(id: &str, summary: &str) -> Vec<ThreadItem> {
        vec![
            context_compaction(id),
            agent_message(&format!("{id}:summary"), summary),
        ]
    }

    fn injected_context(id: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.into(),
            kind: None,
            injection_reason: None,
            title: "Init Context".into(),
            preview: "Environment".into(),
            sections: Vec::new(),
        }
    }

    fn initialization_context(id: &str, reason: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.into(),
            kind: Some(protocol::items::InjectedContextKind::Initialization),
            injection_reason: Some(reason.into()),
            title: "Initialization Context".into(),
            preview: String::new(),
            sections: Vec::new(),
        }
    }

    fn initialization_tools(id: &str, payload: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.into(),
            kind: Some(protocol::items::InjectedContextKind::InitializationTools),
            injection_reason: None,
            title: "Initialization Tools".into(),
            preview: "tool specifications captured at initialization".into(),
            sections: vec![app_server_protocol::InjectedContextSection {
                id: None,
                kind: "tools".into(),
                channel: None,
                placement: None,
                order: None,
                label: "Tools".into(),
                text: payload.into(),
                structured: None,
            }],
        }
    }

    fn compaction_tools(id: &str, payload: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.into(),
            kind: Some(protocol::items::InjectedContextKind::CompactionTools),
            injection_reason: None,
            title: "Compact-time Tools".into(),
            preview: "tool specifications captured at Compact time".into(),
            sections: vec![app_server_protocol::InjectedContextSection {
                id: None,
                kind: "tools".into(),
                channel: None,
                placement: None,
                order: None,
                label: "Tools".into(),
                text: payload.into(),
                structured: None,
            }],
        }
    }

    #[test]
    fn prune_leaves_compaction_free_turns_byte_identical() {
        // Turns with no compaction marker or `:summary` message are skipped by
        // the normalization/dedupe fast path. They must survive prune unchanged
        // (including large, unusual items), so skipping the deep clone cannot
        // change the response.
        let bulky = |id: &str| ThreadItem::AgentMessage {
            id: id.into(),
            text: "x".repeat(4096),
            phase: None,
            memory_citation: None,
        };
        let free_a = completed_turn(
            "free-a",
            vec![bulky("a1"), agent_message("a2", "answer"), bulky("a3")],
        );
        let free_b = completed_turn("free-b", vec![bulky("b1"), bulky("b2")]);
        // Compaction-free turns AFTER the boundary are the real-world case: on
        // a long thread the compaction turn is early and every later turn has
        // no compaction facts. Turns before the boundary are dropped by prune.
        let mut turns = vec![
            completed_turn(
                "compact-turn",
                vec![
                    agent_message("pre-compact", "pre compact"),
                    context_compaction("compact-1"),
                    agent_message("compact-1:summary", "summary"),
                    injected_context("ctx-1"),
                ],
            ),
            free_a.clone(),
            free_b.clone(),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        // Prune may reorder the compaction turn, so locate by id.
        let by_id = |id: &str| {
            turns
                .iter()
                .find(|turn| turn.id == id)
                .unwrap_or_else(|| panic!("turn {id} missing"))
                .clone()
        };
        assert_eq!(by_id("free-a"), free_a);
        assert_eq!(by_id("free-b"), free_b);
    }

    /// The compaction-free-turn fast path must produce exactly the same turns
    /// as the pre-optimization unconditional normalize+dedupe over a realistic
    /// history (compaction turn plus large untouched turns).
    #[test]
    fn optimized_prune_matches_reference_on_mixed_history() {
        let bulky = |id: &str| ThreadItem::AgentMessage {
            id: id.into(),
            text: "y".repeat(2048),
            phase: None,
            memory_citation: None,
        };
        let history = || {
            vec![
                completed_turn("free-a", vec![bulky("a1"), agent_message("a2", "x")]),
                completed_turn(
                    "compact-turn",
                    vec![
                        agent_message("pre-compact", "pre compact"),
                        context_compaction("compact-1"),
                        agent_message("compact-1:summary", "summary text"),
                        injected_context("ctx-1"),
                        agent_message("suffix-agent", "after compact suffix"),
                    ],
                ),
                completed_turn("free-b", vec![bulky("b1"), bulky("b2")]),
                completed_turn("free-c", vec![agent_message("c1", "c")]),
            ]
        };
        let mut optimized = history();
        prune_turns_to_latest_compaction_boundary(&mut optimized);
        let mut reference = history();
        super::prune_turns_reference(&mut reference);
        assert_eq!(optimized, reference);
    }

    /// Cross-turn coupling: a turn that holds only a `:summary` message (no
    /// local marker) is dropped via the global compaction ids, so it must not be
    /// skipped. A repeated compaction id in a later turn must also survive the
    /// skip. Both must match the reference exactly.
    #[test]
    fn optimized_prune_matches_reference_on_cross_turn_summary_and_duplicate_marker() {
        let history = || {
            vec![
                completed_turn(
                    "compact-turn",
                    vec![
                        context_compaction("compact-1"),
                        agent_message("compact-1:summary", "summary"),
                        injected_context("ctx-1"),
                    ],
                ),
                // No local marker, only a `:summary` for an existing compaction id.
                completed_turn(
                    "summary-only-turn",
                    vec![agent_message("compact-1:summary", "duplicate summary")],
                ),
                // The same compaction id repeated in a later turn.
                completed_turn(
                    "duplicate-marker-turn",
                    vec![
                        context_compaction("compact-1"),
                        agent_message("after", "after duplicate"),
                    ],
                ),
            ]
        };
        let mut optimized = history();
        prune_turns_to_latest_compaction_boundary(&mut optimized);
        let mut reference = history();
        super::prune_turns_reference(&mut reference);
        assert_eq!(optimized, reference);
    }

    #[test]
    fn prunes_display_turns_to_latest_compaction_boundary() {
        let mut turns = vec![
            completed_turn("old-turn", vec![agent_message("old-agent", "old answer")]),
            completed_turn(
                "compact-turn",
                vec![
                    agent_message("pre-compact", "pre compact"),
                    context_compaction("compact-1"),
                    injected_context("ctx-1"),
                    agent_message("suffix-agent", "after compact suffix"),
                ],
            ),
            completed_turn("new-turn", vec![agent_message("new-agent", "new answer")]),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(
            turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["compact-turn", "new-turn"]
        );
        assert_eq!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter().map(ThreadItem::id))
                .collect::<Vec<_>>(),
            vec!["compact-1", "ctx-1", "suffix-agent", "new-agent"]
        );
        assert_eq!(turns[0].items[0], context_compaction("compact-1"));
    }

    #[test]
    fn pruning_restores_legacy_initialization_when_latest_compact_has_no_own_fact() {
        let mut turns = vec![
            completed_turn(
                "initialization",
                vec![initialization_context("init-a", "initialization")],
            ),
            completed_turn(
                "first-compact",
                vec![
                    context_compaction("compact-1"),
                    agent_message("compact-1:summary", "summary one"),
                    initialization_context("init-b1", "compaction"),
                ],
            ),
            completed_turn(
                "latest-compact",
                compaction_pair("compact-2", "summary two"),
            ),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        let initialization_ids = turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext {
                    id,
                    kind: Some(protocol::items::InjectedContextKind::Initialization),
                    ..
                } => Some(id.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(initialization_ids, vec!["init-a"]);
        assert!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .any(|item| item.id() == "compact-2")
        );
    }

    #[test]
    fn pruning_preserves_one_canonical_initialization_tools_item_across_compactions() {
        let payload =
            r#"[{"type":"function","name":"exec","parameters":{"type":"object","required":[]}}]"#;
        let canonical = initialization_tools("tools-1", payload);
        let mut turns = vec![
            completed_turn("initialization", vec![canonical.clone()]),
            completed_turn(
                "first-compact",
                vec![context_compaction("compact-1"), agent_message("old", "old")],
            ),
            completed_turn(
                "duplicate",
                vec![initialization_tools("tools-duplicate", "must be discarded")],
            ),
            completed_turn(
                "latest-compact",
                vec![context_compaction("compact-2"), injected_context("ctx-2")],
            ),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);
        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(turns[0].id, "initialization");
        assert_eq!(turns[0].items, vec![canonical.clone()]);
        assert_eq!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .filter(|item| {
                    matches!(
                        item,
                        ThreadItem::InjectedContext {
                            kind: Some(protocol::items::InjectedContextKind::InitializationTools),
                            ..
                        }
                    )
                })
                .count(),
            1
        );
        assert_eq!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .find(|item| item.id() == "tools-1"),
            Some(&canonical)
        );
        assert!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .all(|item| item.id() != "old")
        );
    }

    #[test]
    fn pruning_preserves_first_compaction_tools_capture_across_compactions() {
        let canonical = compaction_tools("compact-tools-1", r#"[{"name":"exec"}]"#);
        let mut turns = vec![
            completed_turn("first-capture", vec![canonical.clone()]),
            completed_turn("compact", vec![context_compaction("compact-2")]),
            completed_turn(
                "duplicate",
                vec![compaction_tools("compact-tools-duplicate", "wrong")],
            ),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);
        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(turns[0].id, "first-capture");
        assert_eq!(turns[0].items, vec![canonical]);
        assert_eq!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .filter(|item| matches!(
                    item,
                    ThreadItem::InjectedContext {
                        kind: Some(protocol::items::InjectedContextKind::CompactionTools),
                        ..
                    }
                ))
                .count(),
            1
        );
    }

    #[test]
    fn pruning_preserves_initialization_and_compaction_facts_independently() {
        let initialization = initialization_tools("init-tools", "[]");
        let older_compaction = compaction_tools("compact-tools-old", "[\"old\"]");
        let compaction = compaction_tools("compact-tools", "[\"latest\"]");
        let mut turns = vec![
            completed_turn("initialization", vec![initialization.clone()]),
            completed_turn(
                "compact-old",
                vec![context_compaction("compact-0"), older_compaction],
            ),
            completed_turn(
                "compact-latest",
                vec![context_compaction("compact-1"), compaction.clone()],
            ),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);
        prune_turns_to_latest_compaction_boundary(&mut turns);

        let retained = turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter(|item| item.id() == "init-tools" || item.id() == "compact-tools")
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(retained.len(), 2);
        assert!(retained.contains(&initialization));
        assert!(retained.contains(&compaction));
        assert!(turns
            .iter()
            .flat_map(|turn| &turn.items)
            .all(|item| item.id() != "compact-tools-old"));
    }

    #[test]
    fn pruning_preserves_empty_initialization_tools_payload_but_not_ordinary_context() {
        let empty_tools = initialization_tools("tools-empty", "[]");
        let mut turns = vec![
            completed_turn(
                "initialization",
                vec![empty_tools.clone(), injected_context("ordinary-before")],
            ),
            completed_turn("compact", vec![context_compaction("compact-1")]),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(turns[0].items, vec![empty_tools]);
        assert!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .all(|item| item.id() != "ordinary-before")
        );
    }

    #[test]
    fn pruning_normalizes_legacy_compaction_summary_and_drops_unproven_suffix() {
        let mut turns = vec![completed_turn(
            "compact-turn",
            vec![
                ThreadItem::ContextCompaction {
                    id: "compact-1".into(),
                    summary: Some("legacy summary".into()),
                },
                agent_message("after-agent", "after"),
            ],
        )];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(
            turns[0].items,
            compaction_pair("compact-1", "legacy summary")
        );
    }

    #[test]
    fn pruning_preserves_typed_compaction_summary_whitespace() {
        let mut turns = vec![completed_turn(
            "compact-turn",
            vec![
                context_compaction("compact-1"),
                agent_message("compact-1:summary", " streamed summary "),
            ],
        )];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(
            turns[0].items,
            compaction_pair("compact-1", " streamed summary ")
        );
    }

    #[test]
    fn pruning_prefers_typed_summary_by_authority_and_prefix_relationship() {
        for (marker_summary, typed_summary, expected_summary) in [
            (
                "long but wrong wording",
                "corrected summary",
                "corrected summary",
            ),
            ("complete summary", "complete", "complete summary"),
            (
                "partial summary",
                "partial summary extended",
                "partial summary extended",
            ),
            (
                " streamed summary ",
                " streamed summary ",
                " streamed summary ",
            ),
        ] {
            let mut turns = vec![completed_turn(
                "compact-turn",
                vec![
                    ThreadItem::ContextCompaction {
                        id: "compact-1".into(),
                        summary: Some(marker_summary.into()),
                    },
                    agent_message("compact-1:summary", typed_summary),
                ],
            )];

            prune_turns_to_latest_compaction_boundary(&mut turns);

            assert_eq!(
                turns[0].items,
                compaction_pair("compact-1", expected_summary)
            );
        }
    }

    #[test]
    fn compact_summary_response_item_is_not_displayed_twice() {
        let turns = build_api_turns_from_rollout_items(&[
            RolloutItem::Compacted(protocol::protocol::CompactedItem {
                message: "summary".to_string(),
                replacement_history: Some(vec![ResponseItem::Message {
                    id: None,
                    role: "assistant".to_string(),
                    content: vec![ContentItem::OutputText {
                        text: "summary".to_string(),
                    }],
                    phase: None,
                }]),
                visible_replacement_history_len: None,
            }),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "summary".to_string(),
                }],
                phase: None,
            }),
        ]);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items, compaction_pair("item-1", "summary"));
    }

    #[test]
    fn compacted_item_ignores_replacement_history_for_display_api() {
        let turns = build_api_turns_from_rollout_items(&[RolloutItem::Compacted(
            protocol::protocol::CompactedItem {
                message: "summary".to_string(),
                replacement_history: Some(vec![ResponseItem::Message {
                    id: None,
                    role: "user".to_string(),
                    content: vec![ContentItem::InputText {
                        text: "recent request".to_string(),
                    }],
                    phase: None,
                }]),
                visible_replacement_history_len: None,
            },
        )]);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items, compaction_pair("item-1", "summary"));
    }

    #[test]
    fn compacted_item_projects_summary_as_typed_agent_message() {
        let turns = build_api_turns_from_rollout_items(&[RolloutItem::Compacted(
            protocol::protocol::CompactedItem {
                message: "## Current Goal\n\n- Compact summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            },
        )]);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            compaction_pair("item-1", "## Current Goal\n\n- Compact summary")
        );
    }

    #[test]
    fn compact_head_projects_following_init_context_as_flat_item() {
        let thread_id = protocol::ThreadId::from_string("00000000-0000-0000-0000-000000000001")
            .expect("valid thread id");
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::Compacted(protocol::protocol::CompactedItem {
                    message: "summary".to_string(),
                    replacement_history: Some(Vec::new()),
                    visible_replacement_history_len: None,
                }),
                RolloutItem::EventMsg(EventMsg::ContextCompacted(
                    protocol::protocol::ContextCompactedEvent {},
                )),
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    thread_id,
                    turn_id: "turn-after-compact".to_string(),
                    item: protocol::items::TurnItem::InjectedContext(
                        protocol::items::InjectedContextItem {
                            id: "ctx-1".to_string(),
                            kind: None,
                            injection_reason: None,
                            title: "Init Context".to_string(),
                            preview: "Permissions, Environment".to_string(),
                            sections: vec![
                                protocol::items::InjectedContextSection {
                                    id: None,
                                    kind: "other".to_string(),
                                    channel: None,
                                    placement: None,
                                    order: None,
                                    label: "Permissions".to_string(),
                                    text: "danger-full-access".to_string(),
                                    structured: None,
                                },
                                protocol::items::InjectedContextSection {
                                    id: None,
                                    kind: "other".to_string(),
                                    channel: None,
                                    placement: None,
                                    order: None,
                                    label: "Environment".to_string(),
                                    text: "cwd=/tmp/project".to_string(),
                                    structured: None,
                                },
                            ],
                        },
                    ),
                    completed_at_ms: 1,
                })),
                RolloutItem::TurnContext(TurnContextItem {
                    turn_id: Some("turn-after-compact".to_string()),
                    trace_id: None,
                    cwd: std::path::PathBuf::from("/tmp/project"),
                    current_date: None,
                    timezone: None,
                    approval_policy: protocol::protocol::AskForApproval::Never,
                    sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
                    permission_profile: None,
                    network: None,
                    file_system_sandbox_policy: None,
                    model: "test-model".to_string(),
                    personality: None,
                    collaboration_mode: None,
                    realtime_active: None,
                    effort: None,
                    summary: protocol::config_types::ReasoningSummary::Auto,
                    user_instructions: None,
                    developer_instructions: None,
                    init_context_snapshot: None,
                    final_output_json_schema: None,
                    truncation_policy: None,
                }),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items.len(), 3);
        assert_eq!(&turns[0].items[..2], compaction_pair("item-1", "summary"));
        assert!(matches!(
            &turns[0].items[2],
            ThreadItem::InjectedContext { title, sections, .. }
                if title == "Init Context"
                    && sections.iter().map(|section| section.label.as_str()).collect::<Vec<_>>()
                        == vec!["Permissions", "Environment"]
        ));
    }

    #[test]
    fn compact_head_deduplicates_repeated_init_context_completion() {
        let thread_id = protocol::ThreadId::from_string("00000000-0000-0000-0000-000000000001")
            .expect("valid thread id");
        let context_item =
            protocol::items::TurnItem::InjectedContext(protocol::items::InjectedContextItem {
                id: "ctx-1".to_string(),
                kind: None,
                injection_reason: None,
                title: "Init Context".to_string(),
                preview: "Permissions".to_string(),
                sections: vec![protocol::items::InjectedContextSection {
                    id: None,
                    kind: "other".to_string(),
                    channel: None,
                    placement: None,
                    order: None,
                    label: "Permissions".to_string(),
                    text: "danger-full-access".to_string(),
                    structured: None,
                }],
            });
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::Compacted(protocol::protocol::CompactedItem {
                    message: "summary".to_string(),
                    replacement_history: Some(Vec::new()),
                    visible_replacement_history_len: None,
                }),
                RolloutItem::EventMsg(EventMsg::ContextCompacted(
                    protocol::protocol::ContextCompactedEvent {},
                )),
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    thread_id: thread_id.clone(),
                    turn_id: "turn-after-compact".to_string(),
                    item: context_item.clone(),
                    completed_at_ms: 1,
                })),
                RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                    thread_id,
                    turn_id: "turn-after-compact".to_string(),
                    item: context_item,
                    completed_at_ms: 2,
                })),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns[0].items.len(), 3);
        assert_eq!(&turns[0].items[..2], compaction_pair("item-1", "summary"));
        assert_eq!(
            turns[0]
                .items
                .iter()
                .filter(|item| matches!(item, ThreadItem::InjectedContext { .. }))
                .count(),
            1
        );
    }

    #[test]
    fn compact_head_jsonl_projects_real_init_context_shape_as_flat_item() {
        let items = rollout_items_from_jsonl(
            r#"{"timestamp":"2026-09-22T06:42:12.722Z","type":"compacted","payload":{"message":"summary","replacement_history":[]}}
{"timestamp":"2026-09-22T06:42:12.751Z","type":"event_msg","payload":{"type":"context_compacted"}}
{"timestamp":"2026-09-22T06:42:12.825Z","type":"event_msg","payload":{"type":"item_completed","thread_id":"01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b","turn_id":"01a0c7d8-6d88-72e3-b595-432324a3cb2d","item":{"type":"InjectedContext","id":"1b3bafee-6686-4454-8ddb-f3582e6b31f4","title":"Init Context","preview":"Permissions \u2022 Apps \u2022 Skills","sections":[{"label":"Permissions","text":"Filesystem sandboxing defines which files can be read or written."},{"label":"Apps","text":"Apps can be explicitly triggered."},{"label":"Skills","text":"Available skills."}]}}}
{"timestamp":"2026-09-22T06:42:12.825Z","type":"turn_context","payload":{"turn_id":"01a0c7d8-6d88-72e3-b595-432324a3cb2d","cwd":"/Users/bytedance/.morpheus/source_workspace","current_date":"2026-09-22","timezone":"Asia/Shanghai","approval_policy":"never","sandbox_policy":{"type":"danger-full-access"},"model":"gpt-5.5","summary":"none"}}"#,
        );

        let turns = build_api_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items.len(), 3);
        assert_eq!(&turns[0].items[..2], compaction_pair("item-1", "summary"));
        assert!(matches!(
            &turns[0].items[2],
            ThreadItem::InjectedContext {
                title,
                preview,
                sections,
                ..
            } if title == "Init Context"
                && preview == "Permissions \u{2022} Apps \u{2022} Skills"
                && sections.iter().map(|section| section.label.as_str()).collect::<Vec<_>>()
                    == vec!["Permissions", "Apps", "Skills"]
        ));
    }

    #[test]
    fn compact_head_jsonl_keeps_init_context_top_level_when_turn_context_arrives_first() {
        let items = rollout_items_from_jsonl(
            r#"{"timestamp":"2026-09-22T06:42:12.722Z","type":"compacted","payload":{"message":"summary"}}
{"timestamp":"2026-09-22T06:42:12.751Z","type":"event_msg","payload":{"type":"context_compacted"}}
{"timestamp":"2026-09-22T06:42:12.825Z","type":"turn_context","payload":{"turn_id":"01a0c7d8-6d88-72e3-b595-432324a3cb2d","cwd":"/Users/bytedance/.morpheus/source_workspace","current_date":"2026-09-22","timezone":"Asia/Shanghai","approval_policy":"never","sandbox_policy":{"type":"danger-full-access"},"model":"gpt-5.5","summary":"none"}}
{"timestamp":"2026-09-22T06:42:12.825Z","type":"event_msg","payload":{"type":"item_completed","thread_id":"01a08b3c-f5de-7ae3-99e3-b72f4f0a6c7b","turn_id":"01a0c7d8-6d88-72e3-b595-432324a3cb2d","item":{"type":"InjectedContext","id":"1b3bafee-6686-4454-8ddb-f3582e6b31f4","title":"Init Context","preview":"Permissions","sections":[{"label":"Permissions","text":"danger-full-access"}]}}}"#,
        );

        let turns = build_api_turns_from_rollout_items(&items);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].items, compaction_pair("item-1", "summary"));
        assert!(matches!(
            &turns[1].items[0],
            ThreadItem::InjectedContext { title, .. } if title == "Init Context"
        ));
    }

    /// Byte-equality parity: the move-based prune must produce serde_json
    /// output identical to the pre-optimization clone-based prune on the real
    /// 01a1e3d3 shape (a turn holding a multi-MB InjectedContext boundary plus a
    /// compaction marker/summary). This is the proof that avoiding the deep
    /// clones does not change any output byte.
    #[test]
    #[expect(clippy::print_stderr, reason = "test emits bench/diagnostic timing output to stderr")]
    fn move_based_prune_is_byte_identical_to_legacy_clone_prune() {
        let Ok(path) = std::env::var("TURNS_PROJECTION_REAL_ROLLOUT") else {
            eprintln!("TURNS_PROJECTION_REAL_ROLLOUT not set; skipping");
            return;
        };
        let text = std::fs::read_to_string(&path).expect("read rollout");
        let items = rollout_items_from_jsonl(&text);
        let built = build_api_turns_from_rollout_items(&items);

        let mut optimized = built.clone();
        prune_turns_to_latest_compaction_boundary(&mut optimized);
        let mut legacy = built;
        super::prune_turns_legacy_clone_reference(&mut legacy);

        let opt_bytes = serde_json::to_vec(&optimized).expect("serialize optimized");
        let legacy_bytes = serde_json::to_vec(&legacy).expect("serialize legacy");
        assert_eq!(
            opt_bytes.len(),
            legacy_bytes.len(),
            "byte length must match ({}, {})",
            opt_bytes.len(),
            legacy_bytes.len()
        );
        assert!(
            opt_bytes == legacy_bytes,
            "move-based prune must be byte-identical to legacy clone prune"
        );
    }

    /// Same parity on a synthetic history with a large InjectedContext payload
    /// and cross-turn duplicate markers, so the test is meaningful even without
    /// the external fixture (and exercises dedupe/normalize paths).
    #[test]
    fn move_based_prune_is_byte_identical_to_legacy_on_synthetic_bulk() {
        let bulky_ctx = |id: &str| ThreadItem::InjectedContext {
            id: id.into(),
            kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
            injection_reason: Some("compaction".into()),
            title: "Boundary".into(),
            preview: "p".into(),
            sections: vec![app_server_protocol::InjectedContextSection {
                id: Some(format!("{id}:0")),
                kind: "tools".into(),
                channel: None,
                placement: None,
                order: Some(0),
                label: "Tools".into(),
                text: "x".repeat(200_000),
                structured: None,
            }],
        };
        let history = || {
            vec![
                // Earlier marker turn: a bulky boundary here is dropped by prune.
                completed_turn(
                    "compact-turn",
                    vec![
                        context_compaction("compact-1"),
                        agent_message("compact-1:summary", "summary"),
                        bulky_ctx("bnd-old"),
                        agent_message("after", "after"),
                    ],
                ),
                completed_turn("free", vec![agent_message("free-a", "a")]),
                // Latest marker turn: the bulky boundary sits *after* the marker
                // pair, so it is retained through the owned continuation tail
                // move (the path that used to deep-clone the payload).
                completed_turn(
                    "latest-compact-turn",
                    vec![
                        context_compaction("compact-1"),
                        agent_message("compact-1:summary", "summary"),
                        bulky_ctx("bnd-latest"),
                    ],
                ),
            ]
        };
        let mut optimized = history();
        prune_turns_to_latest_compaction_boundary(&mut optimized);
        let mut legacy = history();
        super::prune_turns_legacy_clone_reference(&mut legacy);
        assert_eq!(
            serde_json::to_vec(&optimized).unwrap(),
            serde_json::to_vec(&legacy).unwrap(),
        );
    }

    #[test]
    fn preserves_each_compaction_pair_while_pruning_ordinary_history() {
        let mut turns = vec![
            completed_turn(
                "first-compact-turn",
                vec![
                    context_compaction("compact-old"),
                    agent_message("compact-old:summary", "old summary"),
                ],
            ),
            completed_turn("middle-turn", vec![agent_message("middle-agent", "middle")]),
            completed_turn(
                "latest-compact-turn",
                vec![context_compaction("compact-new")],
            ),
            completed_turn("after-turn", vec![agent_message("after-agent", "after")]),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(
            turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["first-compact-turn", "latest-compact-turn", "after-turn"]
        );
        assert_eq!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter().map(ThreadItem::id))
                .collect::<Vec<_>>(),
            vec![
                "compact-old",
                "compact-old:summary",
                "compact-new",
                "after-agent"
            ]
        );
    }

    #[test]
    fn preserves_same_turn_compaction_pairs_without_crossing_summaries() {
        let mut turns = vec![completed_turn(
            "compact-turn",
            vec![
                context_compaction("compact-old"),
                agent_message("between", "between"),
                agent_message("compact-old:summary", "old summary"),
                context_compaction("compact-new"),
                agent_message("compact-new:summary", "new summary"),
                injected_context("ctx-new"),
                agent_message("after", "after"),
            ],
        )];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec![
                "compact-old",
                "compact-old:summary",
                "compact-new",
                "compact-new:summary",
                "ctx-new",
                "after"
            ]
        );
    }

    #[test]
    fn duplicate_compaction_pairs_keep_complete_summary_on_latest_marker() {
        let mut turns = vec![
            completed_turn(
                "persisted-compact-turn",
                vec![
                    context_compaction("compact-1"),
                    agent_message("compact-1:summary", "complete persisted compact summary"),
                ],
            ),
            completed_turn(
                "live-compact-turn",
                vec![
                    context_compaction("compact-1"),
                    agent_message("compact-1:summary", "complete persisted"),
                    injected_context("ctx-1"),
                    agent_message("live-after", "live suffix"),
                ],
            ),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].id, "live-compact-turn");
        assert_eq!(
            turns[0].items,
            [
                compaction_pair("compact-1", "complete persisted compact summary"),
                vec![
                    injected_context("ctx-1"),
                    agent_message("live-after", "live suffix"),
                ],
            ]
            .concat()
        );
    }

    #[test]
    fn duplicate_compaction_pairs_accept_later_corrections_and_extensions() {
        for (existing, incoming, expected) in [
            (
                "long but wrong wording",
                "corrected summary",
                "corrected summary",
            ),
            (
                "partial summary",
                "partial summary extended",
                "partial summary extended",
            ),
        ] {
            let mut turns = vec![
                completed_turn(
                    "persisted-compact-turn",
                    vec![
                        context_compaction("compact-1"),
                        agent_message("compact-1:summary", existing),
                    ],
                ),
                completed_turn(
                    "live-compact-turn",
                    vec![
                        context_compaction("compact-1"),
                        agent_message("compact-1:summary", incoming),
                    ],
                ),
            ];

            prune_turns_to_latest_compaction_boundary(&mut turns);

            assert_eq!(turns.len(), 1);
            assert_eq!(turns[0].id, "live-compact-turn");
            assert_eq!(turns[0].items, compaction_pair("compact-1", expected));
        }
    }

    #[test]
    fn pruning_removes_active_subscriptions_from_display_turns() {
        let mut turns = vec![
            completed_turn(
                "active-subscriptions",
                vec![agent_message("subscription", "active schedule")],
            ),
            completed_turn("old-turn", vec![agent_message("old-agent", "old answer")]),
            completed_turn("compact-turn", vec![context_compaction("compact-1")]),
        ];

        prune_turns_to_latest_compaction_boundary(&mut turns);

        assert_eq!(
            turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["compact-turn"]
        );
    }

    fn exec_command_begin_event(source: CoreExecCommandSource) -> ExecCommandBeginEvent {
        ExecCommandBeginEvent {
            call_id: "exec-1".into(),
            started_at_ms: 123,
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            command: vec!["echo".into(), "hello world".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo hello world".into(),
            }],
            source,
            interaction_input: None,
            initial_wait_ms: Some(1_000),
            notify_on: Some(ExecCommandNotifyOn::Exit),
        }
    }

    fn exec_command_end_event(source: CoreExecCommandSource) -> ExecCommandEndEvent {
        ExecCommandEndEvent {
            call_id: "exec-1".into(),
            process_id: Some("pid-1".into()),
            turn_id: "turn-1".into(),
            completed_at_ms: 123,
            command: vec!["echo".into(), "hello world".into()],
            cwd: test_path_buf("/tmp").abs(),
            parsed_cmd: vec![ParsedCommand::Unknown {
                cmd: "echo hello world".into(),
            }],
            source,
            interaction_input: None,
            initial_wait_ms: Some(1_000),
            notify_on: Some(ExecCommandNotifyOn::Exit),
            stdout: "hello world\n".into(),
            stderr: String::new(),
            aggregated_output: "hello world\n".into(),
            exit_code: 0,
            duration: Duration::from_millis(12),
            formatted_output: "hello world\n".into(),
            status: protocol::protocol::ExecCommandStatus::Completed,
        }
    }

    fn schedule_subscribe_event(
        message: Option<&str>,
    ) -> protocol::protocol::BuiltinToolCallDisplayEvent {
        let mut arguments = serde_json::json!({
            "schedule": {
                "kind": "every_interval",
                "interval_ms": 60000,
            },
            "label": "standup",
        });
        if let Some(message) = message {
            arguments["message"] = serde_json::Value::String(message.to_string());
        }
        protocol::protocol::BuiltinToolCallDisplayEvent {
            thread_id: protocol::ThreadId::new(),
            turn_id: "turn-1".into(),
            id: "builtin-subscribe".into(),
            tool: "schedule_subscribe".into(),
            arguments,
            status: protocol::protocol::BuiltinToolCallStatus::Completed,
            output: Some(serde_json::json!({
                "subscription_id": "sub-schedule",
            })),
            lifecycle_at_ms: 123,
        }
    }

    fn schedule_unsubscribe_event() -> protocol::protocol::BuiltinToolCallDisplayEvent {
        protocol::protocol::BuiltinToolCallDisplayEvent {
            thread_id: protocol::ThreadId::new(),
            turn_id: "turn-2".into(),
            id: "builtin-unsubscribe".into(),
            tool: "schedule_unsubscribe".into(),
            arguments: serde_json::json!({
                "subscription_id": "sub-schedule",
            }),
            status: protocol::protocol::BuiltinToolCallStatus::Completed,
            output: Some(serde_json::json!({
                "subscription_id": "sub-schedule",
                "unsubscribed": true,
            })),
            lifecycle_at_ms: 456,
        }
    }

    #[test]
    fn limited_replay_keeps_agent_command_execution_items_completed_after_reload() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                    CoreExecCommandSource::Agent,
                ))),
                RolloutItem::EventMsg(EventMsg::ExecCommandEnd(exec_command_end_event(
                    CoreExecCommandSource::Agent,
                ))),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::CommandExecution {
                id: "exec-1".into(),
                command: "echo 'hello world'".into(),
                cwd: test_path_buf("/tmp").abs(),
                process_id: Some("pid-1".into()),
                source: CommandExecutionSource::Agent,
                status: CommandExecutionStatus::Completed,
                initial_wait_ms: Some(1_000),
                notify_on: Some(ApiCommandExecutionNotifyOn::Exit),
                command_actions: vec![CommandAction::Unknown {
                    command: "echo hello world".into(),
                }],
                aggregated_output: Some("hello world\n".into()),
                exit_code: Some(0),
                duration_ms: Some(12),
            }]
        );
    }

    #[test]
    fn limited_replay_skips_user_shell_command_execution_items() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                    CoreExecCommandSource::UserShell,
                ))),
                RolloutItem::EventMsg(EventMsg::ExecCommandEnd(exec_command_end_event(
                    CoreExecCommandSource::UserShell,
                ))),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
    }

    #[test]
    fn limited_replay_truncates_large_agent_command_execution_output() {
        let large_output = "x".repeat(20_000);
        let mut end_event = exec_command_end_event(CoreExecCommandSource::Agent);
        end_event.stdout = large_output.clone();
        end_event.stderr = large_output.clone();
        end_event.aggregated_output = large_output.clone();
        end_event.formatted_output = large_output;

        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                    CoreExecCommandSource::Agent,
                ))),
                RolloutItem::EventMsg(EventMsg::ExecCommandEnd(end_event)),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        let [
            ThreadItem::CommandExecution {
                status,
                aggregated_output,
                exit_code,
                ..
            },
        ] = turns[0].items.as_slice()
        else {
            panic!("expected one command execution item");
        };
        assert_eq!(*status, CommandExecutionStatus::Completed);
        assert_eq!(*exit_code, Some(0));
        let output = aggregated_output
            .as_ref()
            .expect("limited replay should keep aggregated output");
        assert!(output.len() < 20_000);
        assert!(output.contains("chars truncated"));
    }

    #[test]
    fn limited_replay_skips_unified_exec_interaction_items() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                    CoreExecCommandSource::UnifiedExecInteraction,
                ))),
                RolloutItem::EventMsg(EventMsg::ExecCommandEnd(exec_command_end_event(
                    CoreExecCommandSource::UnifiedExecInteraction,
                ))),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items, Vec::<ThreadItem>::new());
    }

    #[test]
    fn limited_replay_keeps_poll_event_builtin_tool_items() {
        let started_output = serde_json::json!({
            "initialTimeoutMs": 50,
            "currentTimeoutMs": 50,
            "hardCapTimeoutMs": 1000
        });
        let output = serde_json::json!({
            "timedOut": false,
            "sourceHint": "user_input",
            "waitedMs": 5,
            "initialTimeoutMs": 50,
            "currentTimeoutMs": 50,
            "hardCapTimeoutMs": 1000
        });
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallStarted(
                    protocol::protocol::BuiltinToolCallDisplayEvent {
                        thread_id: protocol::ThreadId::new(),
                        turn_id: "turn-1".into(),
                        id: "builtin-1".into(),
                        tool: "poll_event".into(),
                        arguments: serde_json::json!({}),
                        status: protocol::protocol::BuiltinToolCallStatus::InProgress,
                        output: Some(started_output),
                        lifecycle_at_ms: 100,
                    },
                )),
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                    protocol::protocol::BuiltinToolCallDisplayEvent {
                        thread_id: protocol::ThreadId::new(),
                        turn_id: "turn-1".into(),
                        id: "builtin-1".into(),
                        tool: "poll_event".into(),
                        arguments: serde_json::json!({}),
                        status: protocol::protocol::BuiltinToolCallStatus::Completed,
                        output: Some(output.clone()),
                        lifecycle_at_ms: 123,
                    },
                )),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: Some(100),
                completed_at_ms: Some(123),
                id: "builtin-1".into(),
                tool: "poll_event".into(),
                arguments: serde_json::json!({}),
                status: DynamicToolCallStatus::Completed,
                output: Some(output),
            }]
        );
    }

    /// End-to-end restart path for a client `publish_artifact` call: the
    /// response event the session now emits is the only persisted fact in
    /// limited history mode, and replay must rebuild a completed
    /// `DynamicToolCall` item carrying the original `arguments` (the artifact
    /// card's data source).
    #[test]
    fn limited_replay_rebuilds_publish_artifact_item_from_response_event() {
        let arguments = serde_json::json!({
            "title": "Chart",
            "source": {
                "type": "inline",
                "content": "<h1>hi</h1>",
                "mimeType": "text/html",
            },
        });
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::DynamicToolCallResponse(
                    protocol::protocol::DynamicToolCallResponseEvent {
                        call_id: "artifact-1".into(),
                        turn_id: "turn-1".into(),
                        completed_at_ms: 7,
                        namespace: None,
                        tool: "publish_artifact".into(),
                        arguments: arguments.clone(),
                        content_items: vec![
                            protocol::dynamic_tools::DynamicToolCallOutputContentItem::InputText {
                                text: "Artifact displayed to the user.".into(),
                            },
                        ],
                        success: true,
                        error: None,
                        duration: Duration::from_millis(5),
                    },
                )),
            ],
            EventPersistenceMode::Limited,
        );
        assert_eq!(
            persisted.len(),
            2,
            "limited mode must persist exactly the turn start and the response"
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::DynamicToolCall {
                id: "artifact-1".into(),
                namespace: None,
                tool: "publish_artifact".into(),
                arguments,
                status: DynamicToolCallStatus::Completed,
                content_items: Some(vec![
                    app_server_protocol::DynamicToolCallOutputContentItem::InputText {
                        text: "Artifact displayed to the user.".into(),
                    },
                ]),
                success: Some(true),
                duration_ms: Some(5),
            }]
        );
    }

    #[test]
    fn limited_replay_projects_active_schedule_subscription_from_persisted_event_after_compact() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                    schedule_subscribe_event(None),
                )),
                RolloutItem::Compacted(protocol::protocol::CompactedItem {
                    message: String::new(),
                    replacement_history: None,
                    visible_replacement_history_len: None,
                }),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 2);
        assert_eq!(
            turns[1].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: None,
                completed_at_ms: Some(123),
                id: "builtin-subscribe".into(),
                tool: "schedule_subscribe".into(),
                arguments: serde_json::json!({
                    "schedule": {
                        "kind": "every_interval",
                        "interval_ms": 60000,
                    },
                    "label": "standup",
                }),
                status: DynamicToolCallStatus::Completed,
                output: Some(serde_json::json!({
                    "subscription_id": "sub-schedule",
                })),
            }]
        );
    }

    #[test]
    fn limited_replay_projects_active_schedule_subscription_message_from_persisted_event() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                    schedule_subscribe_event(Some("Clean checkout targets and report the result.")),
                )),
                RolloutItem::Compacted(protocol::protocol::CompactedItem {
                    message: String::new(),
                    replacement_history: None,
                    visible_replacement_history_len: None,
                }),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 2);
        assert_eq!(
            turns[1].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: None,
                completed_at_ms: Some(123),
                id: "builtin-subscribe".into(),
                tool: "schedule_subscribe".into(),
                arguments: serde_json::json!({
                    "schedule": {
                        "kind": "every_interval",
                        "interval_ms": 60000,
                    },
                    "label": "standup",
                    "message": "Clean checkout targets and report the result.",
                }),
                status: DynamicToolCallStatus::Completed,
                output: Some(serde_json::json!({
                    "subscription_id": "sub-schedule",
                })),
            }]
        );
    }

    #[test]
    fn limited_replay_does_not_revive_session_meta_subscription_display() {
        let persisted = persisted_rollout_items(
            &[RolloutItem::SessionMeta(
                protocol::protocol::SessionMetaLine {
                    meta: protocol::protocol::SessionMeta {
                        subscriptions: Some(vec![
                            protocol::subscriptions::PersistedSubscription::Schedule {
                                subscription_id: "sub-schedule".into(),
                                schedule: protocol::subscriptions::ScheduleSpec::EveryInterval {
                                    interval_ms: 60_000,
                                },
                                label: Some("standup".into()),
                                message: None,
                            },
                        ]),
                        ..Default::default()
                    },
                    git: None,
                },
            )],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert!(turns.is_empty());
    }

    #[test]
    fn limited_replay_does_not_restore_unsubscribed_schedule_after_compact() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                    schedule_subscribe_event(None),
                )),
                RolloutItem::Compacted(protocol::protocol::CompactedItem {
                    message: String::new(),
                    replacement_history: None,
                    visible_replacement_history_len: None,
                }),
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-2".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallCompleted(
                    schedule_unsubscribe_event(),
                )),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 3);
        assert_eq!(turns[1].id, "turn-2");
        assert_eq!(turns[1].items.len(), 1);
        assert_eq!(turns[2].id, "active-subscriptions");
        assert!(turns[2].items.is_empty());
    }

    #[test]
    fn limited_replay_projects_running_command_activity_after_compact() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                    CoreExecCommandSource::Agent,
                ))),
                RolloutItem::Compacted(protocol::protocol::CompactedItem {
                    message: String::new(),
                    replacement_history: None,
                    visible_replacement_history_len: None,
                }),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].id, "active-commands");
        assert!(matches!(
            turns[1].items.as_slice(),
            [ThreadItem::CommandExecution {
                id,
                status: CommandExecutionStatus::InProgress,
                source: CommandExecutionSource::Agent,
                ..
            }] if id == "exec-1"
        ));
    }

    #[test]
    fn limited_replay_projects_terminal_command_activity_when_end_follows_compact() {
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::ExecCommandBegin(exec_command_begin_event(
                    CoreExecCommandSource::Agent,
                ))),
                RolloutItem::Compacted(protocol::protocol::CompactedItem {
                    message: String::new(),
                    replacement_history: None,
                    visible_replacement_history_len: None,
                }),
                RolloutItem::EventMsg(EventMsg::ExecCommandEnd(exec_command_end_event(
                    CoreExecCommandSource::Agent,
                ))),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 2);
        assert_eq!(turns[1].id, "active-commands");
        assert!(matches!(
            turns[1].items.as_slice(),
            [ThreadItem::CommandExecution {
                id,
                status: CommandExecutionStatus::Completed,
                aggregated_output: Some(output),
                exit_code: Some(0),
                ..
            }] if id == "exec-1" && output == "hello world\n"
        ));
    }

    #[test]
    fn limited_replay_keeps_in_progress_poll_event_timeout_metadata() {
        let output = serde_json::json!({
            "initialTimeoutMs": 50,
            "currentTimeoutMs": 50,
            "hardCapTimeoutMs": 1000
        });
        let persisted = persisted_rollout_items(
            &[
                RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                    turn_id: "turn-1".into(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                })),
                RolloutItem::EventMsg(EventMsg::BuiltinToolCallStarted(
                    protocol::protocol::BuiltinToolCallDisplayEvent {
                        thread_id: protocol::ThreadId::new(),
                        turn_id: "turn-1".into(),
                        id: "builtin-1".into(),
                        tool: "poll_event".into(),
                        arguments: serde_json::json!({}),
                        status: protocol::protocol::BuiltinToolCallStatus::InProgress,
                        output: Some(output.clone()),
                        lifecycle_at_ms: 100,
                    },
                )),
            ],
            EventPersistenceMode::Limited,
        );

        let turns = build_api_turns_from_rollout_items(&persisted);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::BuiltinToolCall {
                started_at_ms: Some(100),
                completed_at_ms: None,
                id: "builtin-1".into(),
                tool: "poll_event".into(),
                arguments: serde_json::json!({}),
                status: DynamicToolCallStatus::InProgress,
                output: Some(output),
            }]
        );
    }
}
async fn workspace_codex_plugins_enabled(
    config: &Config,
    auth: Option<&CodexAuth>,
    cache: &workspace_settings::WorkspaceSettingsCache,
) -> bool {
    match workspace_settings::codex_plugins_enabled_for_workspace(
        &chatgpt_config_from_core(config),
        auth,
        Some(cache),
    )
    .await
    {
        Ok(enabled) => enabled,
        Err(err) => {
            warn!(
                "failed to fetch workspace Codex plugins setting; allowing Codex plugins: {err:#}"
            );
            true
        }
    }
}

#[cfg(test)]
use protocol::error::Result as CodexResult;

#[cfg(test)]
mod workspace_plugin_gate_tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use codex_login::AuthCredentialsStoreMode;
    use codex_login::AuthDotJson;
    use codex_login::TokenData;
    use codex_login::token_data::parse_chatgpt_jwt_claims;
    use thread_service::config::ConfigBuilder;
    use wiremock::Mock;
    use wiremock::MockServer;
    use wiremock::ResponseTemplate;
    use wiremock::matchers::method;
    use wiremock::matchers::path;

    #[tokio::test]
    async fn workspace_plugin_gate_preserves_policy_cache_and_fail_open() -> anyhow::Result<()> {
        for (status, setting, expected) in
            [(200, true, true), (200, false, false), (500, false, true)]
        {
            let server = MockServer::start().await;
            let home = tempfile::TempDir::new()?;
            let mut config = ConfigBuilder::default()
                .codex_home(home.path().to_path_buf())
                .fallback_cwd(Some(home.path().to_path_buf()))
                .build()
                .await?;
            config.chatgpt_base_url = server.uri();
            config.cli_auth_credentials_store_mode = AuthCredentialsStoreMode::File;
            let claims = serde_json::json!({
                "https://api.openai.com/auth": {
                    "chatgpt_plan_type": "business",
                    "chatgpt_account_id": "workspace"
                }
            });
            let jwt = format!(
                "{}.{}.signature",
                URL_SAFE_NO_PAD.encode(b"{}"),
                URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims)?)
            );
            codex_login::save_auth(
                home.path(),
                &AuthDotJson {
                    auth_mode: Some(AuthMode::Chatgpt),
                    openai_api_key: None,
                    tokens: Some(TokenData {
                        id_token: parse_chatgpt_jwt_claims(&jwt)?,
                        access_token: "test-access-token".to_string(),
                        refresh_token: "test-refresh-token".to_string(),
                        account_id: Some("workspace".to_string()),
                    }),
                    last_refresh: Some(chrono::Utc::now()),
                    agent_identity: None,
                },
                AuthCredentialsStoreMode::File,
            )?;
            let auth = CodexAuth::from_auth_storage(
                home.path(),
                AuthCredentialsStoreMode::File,
                Some(&config.chatgpt_base_url),
            )
            .await?
            .expect("stored ChatGPT auth");
            Mock::given(method("GET"))
                .and(path("/accounts/workspace/settings"))
                .respond_with(
                    ResponseTemplate::new(status).set_body_json(serde_json::json!({
                        "beta_settings": {"enable_plugins": setting}
                    })),
                )
                .expect(if status == 200 { 1 } else { 2 })
                .mount(&server)
                .await;
            let cache = workspace_settings::WorkspaceSettingsCache::default();
            // Missing/non-ChatGPT auth must neither query nor populate the cache.
            assert!(workspace_codex_plugins_enabled(&config, None, &cache).await);
            assert!(
                workspace_codex_plugins_enabled(
                    &config,
                    Some(&CodexAuth::from_api_key("test-api-key")),
                    &cache,
                )
                .await
            );
            assert_eq!(
                workspace_codex_plugins_enabled(&config, Some(&auth), &cache).await,
                expected
            );
            assert_eq!(
                workspace_codex_plugins_enabled(&config, Some(&auth), &cache).await,
                expected
            );
            server.verify().await;
        }
        Ok(())
    }
}

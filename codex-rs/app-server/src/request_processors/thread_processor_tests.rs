mod ephemeral_startup_projection_tests {
    #[test]
    fn ephemeral_startup_projection_keeps_memory_root_identity_without_rollout() {
        let cwd = utils_absolute_path::AbsolutePathBuf::from_absolute_path(std::env::temp_dir())
            .expect("absolute temp path");
        let snapshot = thread_service_api::ThreadConfigSnapshot {
            model: "offline-test-model".into(),
            model_provider_id: "offline-test-provider".into(),
            service_tier: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            approvals_reviewer: protocol::config_types::ApprovalsReviewer::User,
            permission_profile: protocol::models::PermissionProfile::Disabled,
            active_permission_profile: None,
            cwd: cwd.clone(),
            workspace_roots: Vec::new(),
            ephemeral: true,
            reasoning_effort: None,
            personality: None,
            session_source: protocol::protocol::SessionSource::VSCode,
            root_agent_path: Some("/ephemeral_root".into()),
            root_agent_role: Some("test-role".into()),
            thread_source: Some(protocol::protocol::ThreadSource::User),
        };
        let thread = super::super::thread_processor::build_thread_from_snapshot(
            protocol::ThreadId::new(),
            "test-session".into(),
            &snapshot,
            None,
        );
        let value = serde_json::to_value(thread).expect("startup thread projection");
        assert_eq!(value["ephemeral"], true);
        assert_eq!(value["agentPath"], "/ephemeral_root");
        assert_eq!(value["agentRole"], "test-role");
        assert_eq!(value["cwd"], serde_json::to_value(cwd).expect("cwd"));
        assert!(value["path"].is_null());
    }
}

mod thread_list_cwd_filter_tests {
    use super::super::normalize_thread_list_cwd_filters;
    use app_server_protocol::ThreadListCwdFilter;
    use pretty_assertions::assert_eq;
    use std::path::PathBuf;
    use utils_absolute_path::AbsolutePathBuf;

    #[test]
    fn normalize_thread_list_cwd_filter_preserves_absolute_paths() {
        let cwd = if cfg!(windows) {
            String::from(r"C:\srv\repo-b")
        } else {
            String::from("/srv/repo-b")
        };

        assert_eq!(
            normalize_thread_list_cwd_filters(Some(ThreadListCwdFilter::One(cwd.clone())))
                .expect("cwd filter should parse"),
            Some(vec![PathBuf::from(cwd)])
        );
    }

    #[test]
    fn normalize_thread_list_cwd_filter_resolves_relative_paths_against_server_cwd()
    -> std::io::Result<()> {
        let expected = AbsolutePathBuf::relative_to_current_dir("repo-b")?.to_path_buf();

        assert_eq!(
            normalize_thread_list_cwd_filters(Some(ThreadListCwdFilter::Many(vec![String::from(
                "repo-b"
            ),])))
            .expect("cwd filter should parse"),
            Some(vec![expected])
        );
        Ok(())
    }
}

mod thread_processor_behavior_tests {
    /// Resume-config loading builds a large `Config` future; on the default
    /// libtest stack it overflows. Mirrors
    /// `message_processor_tracing_tests::run_current_thread_test_with_stack`.
    fn run_resume_config_test_with_stack<F>(name: &str, future: F) -> Result<()>
    where
        F: std::future::Future<Output = Result<()>> + Send + 'static,
    {
        const TEST_STACK_SIZE_BYTES: usize = 16 * 1024 * 1024;
        let handle = std::thread::Builder::new()
            .name(name.to_string())
            .stack_size(TEST_STACK_SIZE_BYTES)
            .spawn(move || -> Result<()> {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()?;
                runtime.block_on(Box::pin(future))
            })?;
        match handle.join() {
            Ok(result) => result,
            Err(_) => Err(anyhow::anyhow!("{name} thread panicked")),
        }
    }

    async fn forked_from_id_from_rollout(path: &Path) -> Option<String> {
        rollout::read_session_meta_line(path)
            .await
            .ok()
            .and_then(|meta_line| meta_line.meta.forked_from_id)
            .map(|thread_id| thread_id.to_string())
    }

    /// Project keys are TOML basic strings, so a Windows path's backslashes
    /// must be escaped or `\U`/`\A` make the whole config unparsable.
    fn toml_project_key(path: &Path) -> String {
        path.to_string_lossy().replace('\\', "\\\\")
    }

    use super::super::*;
    use crate::outgoing_message::OutgoingEnvelope;
    use crate::outgoing_message::OutgoingMessage;
    use anyhow::Result;
    use app_server_protocol::CommandAction;
    use app_server_protocol::CommandExecutionSource;
    use app_server_protocol::CommandExecutionStatus;
    use app_server_protocol::ServerRequestPayload;
    use app_server_protocol::SessionSource as ApiSessionSource;
    use app_server_protocol::ThreadItem;
    use app_server_protocol::ThreadLifecycleStatus;
    use app_server_protocol::ThreadLifecycleWaitReason;
    use app_server_protocol::ToolRequestUserInputParams;
    use chrono::DateTime;
    use chrono::Utc;
    use config_service::CloudRequirementsLoader;
    use config_service::LoaderOverrides;
    use config_service::SessionThreadConfig;
    use config_service::StaticThreadConfigLoader;
    use config_service::ThreadConfigSource;
    use git_info::GitSha;
    use model_service_api::ModelProviderInfo;
    use model_service_api::WireApi;
    use pretty_assertions::assert_eq;
    use protocol::ThreadId;
    use protocol::models::BUILT_IN_PERMISSION_PROFILE_DANGER_FULL_ACCESS;
    use protocol::models::BUILT_IN_PERMISSION_PROFILE_READ_ONLY;
    use protocol::models::BUILT_IN_PERMISSION_PROFILE_WORKSPACE;
    use protocol::openai_models::ReasoningEffort;
    use protocol::permissions::FileSystemAccessMode;
    use protocol::permissions::FileSystemPath;
    use protocol::permissions::FileSystemSandboxEntry;
    use protocol::permissions::NetworkSandboxPolicy;
    use protocol::protocol::AgentMessageEvent;
    use protocol::protocol::AskForApproval;
    use protocol::protocol::CompactedItem;
    use protocol::protocol::EventMsg;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::SandboxPolicy;
    use protocol::protocol::SessionSource;
    use protocol::protocol::SubAgentSource;
    use protocol::protocol::ThreadRunConfig;
    use protocol::protocol::ThreadRunConfigUpdatedEvent;
    use serde_json::json;
    use state::ThreadMetadataBuilder;
    use std::collections::BTreeMap;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tempfile::TempDir;
    use thread_service_api::ActiveEventSubscriptionTracker;
    use thread_store::StoredThread;
    use utils_absolute_path::test_support::PathBufExt;
    use utils_absolute_path::test_support::test_path_buf;

    #[test]
    fn validate_dynamic_tools_rejects_unsupported_input_schema() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: None,
            name: "my_tool".to_string(),
            description: "test".to_string(),
            input_schema: json!({"type": "null"}),
            defer_loading: false,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("invalid schema");
        assert!(err.contains("my_tool"), "unexpected error: {err}");
    }

    #[test]
    fn validate_dynamic_tools_accepts_sanitizable_input_schema() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: None,
            name: "my_tool".to_string(),
            description: "test".to_string(),
            // Missing `type` is common; core sanitizes these to a supported schema.
            input_schema: json!({"properties": {}}),
            defer_loading: false,
        }];
        validate_dynamic_tools(&tools).expect("valid schema");
    }

    #[test]
    fn validate_dynamic_tools_accepts_nullable_field_schema() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: None,
            name: "my_tool".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": {"type": ["string", "null"]}
                },
                "required": ["query"],
                "additionalProperties": false
            }),
            defer_loading: false,
        }];
        validate_dynamic_tools(&tools).expect("valid schema");
    }

    #[test]
    fn validate_dynamic_tools_accepts_same_name_in_different_namespaces() {
        let tools = vec![
            ApiDynamicToolSpec {
                namespace: Some("client_app".to_string()),
                name: "my_tool".to_string(),
                description: "test".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
                defer_loading: true,
            },
            ApiDynamicToolSpec {
                namespace: Some("other_app".to_string()),
                name: "my_tool".to_string(),
                description: "test".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
                defer_loading: true,
            },
        ];
        validate_dynamic_tools(&tools).expect("valid schema");
    }

    #[test]
    fn validate_dynamic_tools_accepts_responses_compatible_identifiers() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: Some("Codex-App_2".to_string()),
            name: "lookup-ticket_2".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: true,
        }];
        validate_dynamic_tools(&tools).expect("valid schema");
    }

    #[test]
    fn validate_dynamic_tools_rejects_duplicate_name_in_same_namespace() {
        let tools = vec![
            ApiDynamicToolSpec {
                namespace: Some("client_app".to_string()),
                name: "my_tool".to_string(),
                description: "test".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
                defer_loading: true,
            },
            ApiDynamicToolSpec {
                namespace: Some("client_app".to_string()),
                name: "my_tool".to_string(),
                description: "test".to_string(),
                input_schema: json!({
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }),
                defer_loading: true,
            },
        ];
        let err = validate_dynamic_tools(&tools).expect_err("duplicate name");
        assert!(err.contains("client_app"), "unexpected error: {err}");
        assert!(err.contains("my_tool"), "unexpected error: {err}");
    }

    #[tokio::test]
    async fn sync_active_event_subscriptions_updates_core_tracker() {
        let active_event_subscriptions = ActiveEventSubscriptionTracker::default();
        let thread_watch_manager = ThreadWatchManager::new();
        let thread_id = ThreadId::new();

        sync_active_event_subscriptions(
            &active_event_subscriptions,
            &thread_watch_manager,
            thread_id,
            /*active_count*/ 2,
        )
        .await;
        assert_eq!(active_event_subscriptions.active_count(thread_id), 2);
        let status = thread_watch_manager
            .loaded_status_for_thread(&thread_id.to_string())
            .await;
        assert_eq!(
            status,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription
            }
        );

        sync_active_event_subscriptions(
            &active_event_subscriptions,
            &thread_watch_manager,
            thread_id,
            /*active_count*/ 0,
        )
        .await;
        assert_eq!(active_event_subscriptions.active_count(thread_id), 0);
        assert_eq!(
            thread_watch_manager
                .loaded_status_for_thread(&thread_id.to_string())
                .await,
            ThreadLifecycleStatus::completed(None)
        );
    }

    #[test]
    fn resume_config_matches_direct_load_for_existing_persisted_provider() -> Result<()> {
        run_resume_config_test_with_stack(
            "resume_config_matches_direct_load_for_existing_persisted_provider",
            async move {
                resume_config_matches_direct_load_for_existing_persisted_provider_body().await
            },
        )
    }

    async fn resume_config_matches_direct_load_for_existing_persisted_provider_body() -> Result<()>
    {
        let home = tempfile::TempDir::new()?;
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"openai\"\n\
             [model_providers.custom]\nname = \"custom\"\nbase_url = \"https://custom.test/v1\"\n\
             [agents.live_role]\ndescription = \"live role fixture\"\nconfig_file = \"live-role.toml\"\n",
        )
        .await?;
        tokio::fs::write(
            home.path().join("live-role.toml"),
            "developer_instructions = \"role instructions\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let mut metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "custom-model".into(),
                model_provider: "custom".into(),
                reasoning_effort: Some(ReasoningEffort::High),
                service_tier: None,
            },
        );
        metadata.cwd = home.path().to_path_buf();
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);
        let cwd = Some(home.path().to_path_buf());
        let actual = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides.clone(),
            typesafe_overrides.clone(),
            &InitialHistory::New,
            Some(&metadata),
            cwd.clone(),
            Some("live_role"),
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;

        // Reference: the pre-optimization shape minus the redundant probe —
        // one load, live-layer retention, then the role rebuild — using the
        // cwd the resume actually resolved so both see the same project layer.
        let mut reference_overrides = typesafe_overrides;
        reference_overrides.cwd = Some(actual.cwd.to_path_buf());
        let mut expected = manager
            .load_for_cwd(
                request_overrides,
                reference_overrides,
                Some(actual.cwd.to_path_buf()),
            )
            .await?;
        agent_runtime::apply_role_to_config(&mut expected, Some("live_role"))
            .await
            .map_err(anyhow::Error::msg)?;

        assert_eq!(
            actual, expected,
            "resume config must stay field-for-field identical to a direct load + role apply"
        );
        assert!(
            actual.startup_warnings.is_empty(),
            "an existing persisted provider must not add a fallback warning: {:?}",
            actual.startup_warnings
        );
        Ok(())
    }

    #[test]
    fn vanished_provider_fallback_still_retains_live_layers() -> Result<()> {
        run_resume_config_test_with_stack(
            "vanished_provider_fallback_still_retains_live_layers",
            async move { vanished_provider_fallback_still_retains_live_layers_body().await },
        )
    }

    async fn vanished_provider_fallback_still_retains_live_layers_body() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        let config_path = home.path().join("config.toml");
        tokio::fs::write(
            &config_path,
            "model_provider = \"openai\"\ninclude_environment_context = true\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let initial = manager
            .load_for_cwd(
                Some(HashMap::from([(
                    "features.plugins".to_string(),
                    serde_json::json!(false),
                )])),
                ConfigOverrides::default(),
                Some(home.path().to_path_buf()),
            )
            .await?;
        let live_layers = initial
            .config_layer_stack
            .get_layers(
                config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
                true,
            )
            .into_iter()
            .filter(|layer| matches!(layer.name, config_types::ConfigLayerSource::SessionFlags))
            .cloned()
            .collect::<Vec<_>>();
        let metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "modelhub-gpt-5".into(),
                model_provider: "modelhub".into(),
                reasoning_effort: Some(ReasoningEffort::High),
                service_tier: None,
            },
        );
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);

        let config = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            Some(live_layers.as_slice()),
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;

        assert_eq!(config.model_provider_id, "openai");
        assert!(
            !config.features.enabled(features::Feature::Plugins),
            "the fallback reload must still retain caller live layers"
        );
        assert!(
            config
                .startup_warnings
                .iter()
                .any(|warning| warning.contains("modelhub")),
            "expected a fallback warning after the reload, got {:?}",
            config.startup_warnings
        );
        Ok(())
    }

    #[tokio::test]
    async fn vanished_persisted_provider_falls_back_to_default_with_warning() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        // `modelhub` is intentionally absent: the thread's persisted provider
        // no longer resolves, so the resume must fall back to `openai`.
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"openai\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "modelhub-gpt-5".into(),
                model_provider: "modelhub".into(),
                reasoning_effort: Some(ReasoningEffort::High),
                service_tier: None,
            },
        );
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);
        let config = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert_eq!(config.model_provider_id, "openai");
        assert_ne!(config.model.as_deref(), Some("modelhub-gpt-5"));
        assert!(
            config
                .startup_warnings
                .iter()
                .any(|warning| warning.contains("modelhub")),
            "expected a startup warning naming the vanished provider, got {:?}",
            config.startup_warnings
        );
        Ok(())
    }

    #[tokio::test]
    async fn existing_persisted_provider_is_kept_without_warning() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"openai\"\n\
             [model_providers.custom]\nname = \"custom\"\nbase_url = \"https://custom.test/v1\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "custom-model".into(),
                model_provider: "custom".into(),
                reasoning_effort: None,
                service_tier: None,
            },
        );
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);
        let config = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert_eq!(config.model_provider_id, "custom");
        assert_eq!(config.model.as_deref(), Some("custom-model"));
        assert!(
            !config
                .startup_warnings
                .iter()
                .any(|warning| warning.contains("no longer exists")),
            "an existing provider must not warn: {:?}",
            config.startup_warnings
        );
        Ok(())
    }

    #[tokio::test]
    async fn vanished_caller_provider_still_errors() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"openai\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        // The caller explicitly asks for a provider that does not exist; this is
        // not a persisted resume, so it must keep failing.
        let result = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            None,
            ConfigOverrides {
                model_provider: Some("missing-provider".into()),
                ..Default::default()
            },
            &InitialHistory::New,
            None,
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ false,
            /*live_layers*/ None,
        )
        .await;
        assert!(
            result.is_err(),
            "a caller-selected missing provider must still fail"
        );
        Ok(())
    }

    #[tokio::test]
    async fn vanished_provider_keeps_error_when_default_also_missing() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        // The default provider is missing too, so falling back would not help;
        // keep the original load error instead of silently switching.
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"also-missing\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "modelhub-gpt-5".into(),
                model_provider: "modelhub".into(),
                reasoning_effort: None,
                service_tier: None,
            },
        );
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);
        let result = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await;
        assert!(
            result.is_err(),
            "a missing default provider must keep the original error"
        );
        Ok(())
    }

    /// The default provider is resolved from the active profile first, so a
    /// resolvable top-level `openai` must not mask a missing profile provider.
    #[tokio::test]
    async fn vanished_provider_keeps_error_when_profile_default_is_missing() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"openai\"\nprofile = \"work\"\n\
             [profiles.work]\nmodel_provider = \"profile-missing\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "modelhub-gpt-5".into(),
                model_provider: "modelhub".into(),
                reasoning_effort: None,
                service_tier: None,
            },
        );
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);
        // Reference error: the same load without the resume wrapper, so any
        // rewriting by the deferred provider probe would show up as a mismatch.
        // Mirror `load_resume_config_for_agent_role_with_live_layers`: the same
        // overrides, including the null-reasoning-effort cleanup it performs.
        let mut reference_overrides = request_overrides.clone();
        if let Some(overrides) = reference_overrides.as_mut() {
            overrides.remove("model_reasoning_effort");
        }
        let direct_error = manager
            .load_for_cwd(
                reference_overrides,
                typesafe_overrides.clone(),
                Some(home.path().to_path_buf()),
            )
            .await
            .expect_err("the direct load must fail the same way");
        let result = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await;
        let error =
            result.expect_err("the default provider is missing, so falling back must not succeed");
        // Exact match: the resume error must be the untouched load error. This
        // pins `config_load_error`'s message prefix, so a prefix change updates
        // this line too rather than looking like a provider-probe regression.
        assert_eq!(
            error.message,
            format!("failed to load configuration: {direct_error}"),
            "the resume error must be the untouched load error, not a provider fallback message"
        );
        assert!(
            !error.message.contains("no longer exists"),
            "a non-recoverable NotFound must not be rewritten as a provider fallback, got {:?}",
            error.message
        );
        Ok(())
    }

    /// Regression guard: a persisted provider that vanished before the role
    /// retry loop must still produce its startup warning after the role
    /// rebuild, even when the role only resolves in a later cwd candidate.
    #[test]
    fn vanished_provider_warning_survives_role_cwd_retry() -> Result<()> {
        run_resume_config_test_with_stack(
            "vanished_provider_warning_survives_role_cwd_retry",
            async move { vanished_provider_warning_survives_role_cwd_retry_body().await },
        )
    }

    async fn vanished_provider_warning_survives_role_cwd_retry_body() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        let first_cwd = tempfile::TempDir::new()?;
        let role_cwd = tempfile::TempDir::new()?;
        for cwd in [first_cwd.path(), role_cwd.path()] {
            tokio::fs::create_dir_all(cwd.join(".git")).await?;
            tokio::fs::create_dir_all(cwd.join(".morpheus")).await?;
        }
        tokio::fs::write(
            home.path().join("config.toml"),
            format!(
                "model_provider = \"openai\"\n\
                 [projects.\"{}\"]\ntrust_level = \"trusted\"\n\
                 [projects.\"{}\"]\ntrust_level = \"trusted\"\n",
                toml_project_key(first_cwd.path()),
                toml_project_key(role_cwd.path()),
            ),
        )
        .await?;
        // The role only exists in the second cwd candidate's project layer.
        tokio::fs::write(
            role_cwd.path().join(".morpheus/worker.toml"),
            "developer_instructions = \"retry role\"\n",
        )
        .await?;
        tokio::fs::write(
            role_cwd.path().join(".morpheus/config.toml"),
            "[agents.worker]\ndescription = \"worker\"\nconfig_file = \"worker.toml\"\n",
        )
        .await?;

        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        // `modelhub` is absent everywhere: the persisted provider has vanished.
        let mut metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "modelhub-gpt-5".into(),
                model_provider: "modelhub".into(),
                reasoning_effort: None,
                service_tier: None,
            },
        );
        metadata.cwd = first_cwd.path().to_path_buf();
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);

        let config = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(role_cwd.path().to_path_buf()),
            /*resume_agent_role*/ Some("worker"),
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;

        assert_eq!(config.model_provider_id, "openai");
        assert_eq!(config.developer_instructions.as_deref(), Some("retry role"));
        assert!(
            config
                .startup_warnings
                .iter()
                .any(|warning| warning.contains("modelhub")),
            "the fallback warning must survive the role cwd retry, got {:?}",
            config.startup_warnings
        );
        Ok(())
    }

    /// Both the main resume load and the role-cwd retry load go through this
    /// helper, so its fallback contract is what keeps the two paths identical.
    #[test]
    fn vanished_provider_fallback_helper_falls_back_only_for_persisted_provider() -> Result<()> {
        run_resume_config_test_with_stack(
            "vanished_provider_fallback_helper_falls_back_only_for_persisted_provider",
            async move {
                vanished_provider_fallback_helper_falls_back_only_for_persisted_provider_body()
                    .await
            },
        )
    }

    async fn vanished_provider_fallback_helper_falls_back_only_for_persisted_provider_body()
    -> Result<()> {
        let home = tempfile::TempDir::new()?;
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"openai\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );

        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("modelhub-gpt-5".into()),
            model_provider: Some("modelhub".into()),
            ..ConfigOverrides::default()
        };
        let (config, warning) = load_resume_config_with_vanished_provider_fallback(
            &manager,
            &mut request_overrides,
            &mut typesafe_overrides,
            /*persisted_model_provider_override*/ true,
            Some(home.path().to_path_buf()),
            /*timings*/ None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert_eq!(config.model_provider_id, "openai");
        assert!(
            warning
                .as_deref()
                .is_some_and(|text| text.contains("modelhub")),
            "a vanished persisted provider must yield the fallback warning"
        );

        // The same missing provider must stay a hard error when it came from an
        // explicit caller selection rather than persisted metadata.
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("modelhub-gpt-5".into()),
            model_provider: Some("modelhub".into()),
            ..ConfigOverrides::default()
        };
        let err = load_resume_config_with_vanished_provider_fallback(
            &manager,
            &mut request_overrides,
            &mut typesafe_overrides,
            /*persisted_model_provider_override*/ false,
            Some(home.path().to_path_buf()),
            /*timings*/ None,
        )
        .await
        .expect_err("explicit caller provider must not silently fall back");
        assert!(err.message.contains("modelhub"), "got {err:?}");
        Ok(())
    }

    /// A missing top-level default is fine when the active profile supplies a
    /// resolvable provider: the fallback targets the profile's provider.
    #[tokio::test]
    async fn vanished_provider_falls_back_to_profile_default() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"top-level-missing\"\nprofile = \"work\"\n\
             [model_providers.work-provider]\nname = \"work\"\n\
             base_url = \"https://work.test/v1\"\n\
             [profiles.work]\nmodel_provider = \"work-provider\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "modelhub-gpt-5".into(),
                model_provider: "modelhub".into(),
                reasoning_effort: None,
                service_tier: None,
            },
        );
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);
        let config = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert_eq!(config.model_provider_id, "work-provider");
        assert!(
            config
                .startup_warnings
                .iter()
                .any(|warning| warning.contains("modelhub")),
            "expected a startup warning naming the vanished provider, got {:?}",
            config.startup_warnings
        );
        Ok(())
    }

    /// Applying a non-empty agent role rebuilds `Config` from a fresh layer
    /// stack, which drops startup warnings; the fallback warning must survive.
    #[tokio::test]
    async fn vanished_provider_warning_survives_agent_role_rebuild() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        tokio::fs::write(
            home.path().join("role.toml"),
            "developer_instructions = \"role\"\n",
        )
        .await?;
        tokio::fs::write(
            home.path().join("config.toml"),
            "model_provider = \"openai\"\n\
             [agents.worker]\ndescription = \"worker\"\nconfig_file = \"role.toml\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let metadata = metadata_with_run_config(
            ThreadId::new(),
            ThreadRunConfig {
                model: "modelhub-gpt-5".into(),
                model_provider: "modelhub".into(),
                reasoning_effort: None,
                service_tier: None,
            },
        );
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);
        let config = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request_overrides,
            typesafe_overrides,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            /*resume_agent_role*/ Some("worker"),
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ true,
            /*live_layers*/ None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert_eq!(config.model_provider_id, "openai");
        assert_eq!(config.developer_instructions.as_deref(), Some("role"));
        assert!(
            config
                .startup_warnings
                .iter()
                .any(|warning| warning.contains("modelhub")),
            "warning must survive the agent-role rebuild, got {:?}",
            config.startup_warnings
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_restores_approval_and_sandbox() {
        let thread_id =
            ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52137").expect("thread id");
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("openai");
        metadata.model = Some("gpt-5.4".to_string());
        metadata.sandbox_policy = "danger-full-access".to_string();
        metadata.approval_mode = "never".to_string();
        metadata.run_config = Some(ThreadRunConfig {
            model: "gpt-6-astra".to_string(),
            model_provider: "openai".to_string(),
            reasoning_effort: None,
            service_tier: None,
        });

        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);

        assert_eq!(typesafe_overrides.model, Some("gpt-6-astra".to_string()));
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::Null,
            )]))
        );
        assert_eq!(
            typesafe_overrides.approval_policy,
            Some(AskForApproval::Never)
        );
        assert_eq!(
            typesafe_overrides.sandbox_mode,
            Some(protocol::config_types::SandboxMode::DangerFullAccess)
        );
    }

    fn run_config_event(run_config: ThreadRunConfig) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(
            ThreadRunConfigUpdatedEvent { run_config },
        ))
    }

    fn unrelated_response_item() -> RolloutItem {
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: Vec::new(),
            phase: None,
        })
    }

    fn metadata_with_run_config(
        thread_id: ThreadId,
        run_config: ThreadRunConfig,
    ) -> ThreadMetadata {
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("openai");
        metadata.run_config = Some(run_config);
        metadata
    }

    #[test]
    fn merge_persisted_resume_metadata_from_resumed_history_uses_latest_run_config() {
        let thread_id = ThreadId::new();
        let stale = ThreadRunConfig {
            model: "stale".to_string(),
            model_provider: "stale-provider".to_string(),
            reasoning_effort: Some(ReasoningEffort::High),
            service_tier: Some("priority".to_string()),
        };
        let older = ThreadRunConfig {
            model: "older".to_string(),
            model_provider: "older-provider".to_string(),
            reasoning_effort: Some(ReasoningEffort::High),
            service_tier: Some("priority".to_string()),
        };
        let latest = ThreadRunConfig {
            model: "latest".to_string(),
            model_provider: "latest-provider".to_string(),
            reasoning_effort: None,
            service_tier: None,
        };
        let history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: vec![
                run_config_event(older),
                unrelated_response_item(),
                run_config_event(latest.clone()),
                compacted("after"),
            ],
            rollout_path: Some(test_path_buf("/tmp/rollout.jsonl")),
        });
        let mut metadata = metadata_with_run_config(thread_id, stale);
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        let reconciled = merge_persisted_resume_metadata_from_history(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &history,
        );

        assert!(reconciled);
        assert_eq!(metadata.run_config, Some(latest.clone()));
        assert_eq!(metadata.model.as_deref(), Some(latest.model.as_str()));
        assert_eq!(metadata.model_provider, latest.model_provider);
        assert_eq!(metadata.reasoning_effort, latest.reasoning_effort);
        assert_eq!(typesafe_overrides.model, Some("latest".to_string()));
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::Null,
            )]))
        );
        assert_eq!(typesafe_overrides.service_tier, Some(None));
    }

    #[tokio::test]
    async fn live_capability_rebuild_preserves_projected_layer_facts() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let fresh = manager
            .load_for_cwd(
                None,
                ConfigOverrides::default(),
                Some(home.path().to_path_buf()),
            )
            .await?;
        let requirements = fresh.config_layer_stack.requirements().clone();
        let requirements_toml = fresh.config_layer_stack.requirements_toml().clone();
        let raw = "model = 'discarded'\n[skills]\ninclude_instructions = false\n[features]\nplugins = false\n";
        let hooks = AbsolutePathBuf::from_absolute_path(home.path())?;
        let caller = config_service::ConfigLayerEntry::new_with_raw_toml(
            config_types::ConfigLayerSource::SessionFlags,
            toml::from_str(raw)?,
            raw.into(),
        )
        .with_hooks_config_folder_override(Some(hooks));
        let mut disabled = caller.clone();
        disabled.disabled_reason = Some("disabled test flags".into());
        disabled.config["skills"]["include_instructions"] = toml::Value::Boolean(true);
        let expected = vec![
            caller.caller_capability_flags()?.unwrap(),
            disabled.caller_capability_flags()?.unwrap(),
        ];
        let rebuilt = manager
            .retain_live_caller_capability_flags(
                fresh,
                &[caller, disabled],
                ConfigOverrides::default(),
            )
            .await?;
        assert!(
            !rebuilt.include_skill_instructions,
            "disabled higher layer must not apply"
        );
        let actual = rebuilt
            .config_layer_stack
            .get_layers(
                config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
                true,
            )
            .into_iter()
            .filter(|layer| layer.config.get("skills").is_some())
            .cloned()
            .collect::<Vec<_>>();
        assert_eq!(
            actual, expected,
            "source, disabled, raw, hooks and order survive rebuild"
        );
        assert_eq!(rebuilt.config_layer_stack.requirements(), &requirements);
        assert_eq!(
            rebuilt.config_layer_stack.requirements_toml(),
            &requirements_toml
        );
        Ok(())
    }

    #[tokio::test]
    async fn live_resume_retains_caller_flags_without_pinning_home_or_role() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        let config_path = home.path().join("config.toml");
        let role_path = home.path().join("live-role.toml");
        tokio::fs::write(&config_path,
            "include_environment_context = true\n[agents.live_role]\ndescription = \"live role fixture\"\nconfig_file = \"live-role.toml\"\n").await?;
        tokio::fs::write(&role_path, "developer_instructions = \"old role\"\n").await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let mut initial = manager
            .load_for_cwd(
                Some(HashMap::from([
                    (
                        "skills.include_instructions".into(),
                        serde_json::json!(false),
                    ),
                    ("features.plugins".into(), serde_json::json!(false)),
                    ("model".into(), serde_json::json!("stale-caller-model")),
                    ("model_reasoning_effort".into(), serde_json::json!("high")),
                    ("service_tier".into(), serde_json::json!("flex")),
                ])),
                ConfigOverrides::default(),
                Some(home.path().to_path_buf()),
            )
            .await?;
        agent_runtime::apply_role_to_config(&mut initial, Some("live_role"))
            .await
            .map_err(anyhow::Error::msg)?;
        let layers = initial
            .config_layer_stack
            .get_layers(
                config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
                true,
            )
            .into_iter()
            .filter(|layer| matches!(layer.name, config_types::ConfigLayerSource::SessionFlags))
            .cloned()
            .collect::<Vec<_>>();
        tokio::fs::write(&config_path,
            "include_environment_context = false\n[agents.live_role]\ndescription = \"live role fixture\"\nconfig_file = \"live-role.toml\"\n").await?;
        tokio::fs::write(&role_path, "developer_instructions = \"fresh role\"\n").await?;
        let run_config = ThreadRunConfig {
            model: "durable-model".into(),
            model_provider: "openai".into(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: Some("priority".into()),
        };
        let mut metadata = metadata_with_run_config(ThreadId::new(), run_config);
        let mut request = None;
        let mut typed = ConfigOverrides::default();
        merge_persisted_resume_metadata_from_history(
            &mut request,
            &mut typed,
            &mut metadata,
            &InitialHistory::New,
        );
        let refreshed = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            request,
            typed,
            &InitialHistory::New,
            Some(&metadata),
            Some(home.path().to_path_buf()),
            Some("live_role"),
            true,
            /*persisted_model_provider_override*/ false,
            Some(&layers),
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert!(!refreshed.include_skill_instructions);
        assert!(!refreshed.features.enabled(features::Feature::Plugins));
        assert!(
            !refreshed.include_environment_context,
            "fresh unoverridden home field"
        );
        assert_eq!(
            refreshed.developer_instructions.as_deref(),
            Some("fresh role")
        );
        assert_eq!(refreshed.model.as_deref(), Some("durable-model"));
        assert_eq!(refreshed.model_reasoning_effort, Some(ReasoningEffort::Low));
        assert_eq!(refreshed.service_tier.as_deref(), Some("priority"));
        let default = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            None,
            ConfigOverrides::default(),
            &InitialHistory::New,
            None,
            Some(home.path().to_path_buf()),
            None,
            true,
            /*persisted_model_provider_override*/ false,
            None,
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert!(default.include_skill_instructions);
        assert!(default.features.enabled(features::Feature::Plugins));
        tokio::fs::write(
            &role_path,
            "[skills]\ninclude_instructions = true\n[features]\nplugins = true\n",
        )
        .await?;
        let role_enabled = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            None,
            ConfigOverrides::default(),
            &InitialHistory::New,
            None,
            Some(home.path().to_path_buf()),
            Some("live_role"),
            true,
            /*persisted_model_provider_override*/ false,
            Some(&layers),
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert!(role_enabled.include_skill_instructions);
        assert!(role_enabled.features.enabled(features::Feature::Plugins));
        Ok(())
    }

    #[tokio::test]
    async fn live_resume_keeps_fresh_role_profile_model_precedence() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        let config_path = home.path().join("config.toml");
        let home_config = |model: &str| {
            format!(
                "[agents.live_role]\ndescription = \"live role fixture\"\nconfig_file = \"live-role.toml\"\n\
             [profiles.role_profile]\nmodel = \"{model}\"\nmodel_reasoning_effort = \"high\"\n"
            )
        };
        tokio::fs::write(&config_path, home_config("old-profile-model")).await?;
        tokio::fs::write(
            home.path().join("live-role.toml"),
            "profile = \"role_profile\"\n",
        )
        .await?;
        let manager = crate::config_manager::ConfigManager::without_managed_config_for_tests(
            home.path().to_path_buf(),
        );
        let mut initial = manager
            .load_for_cwd(
                Some(HashMap::from([
                    (
                        "skills.include_instructions".into(),
                        serde_json::json!(false),
                    ),
                    ("profile".into(), serde_json::json!("caller_profile")),
                    (
                        "profiles.caller_profile.model".into(),
                        serde_json::json!("caller-profile-model"),
                    ),
                ])),
                ConfigOverrides::default(),
                Some(home.path().to_path_buf()),
            )
            .await?;
        agent_runtime::apply_role_to_config(&mut initial, Some("live_role"))
            .await
            .map_err(anyhow::Error::msg)?;
        let layers = initial
            .config_layer_stack
            .get_layers(
                config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
                true,
            )
            .into_iter()
            .filter(|layer| matches!(layer.name, config_types::ConfigLayerSource::SessionFlags))
            .cloned()
            .collect::<Vec<_>>();
        tokio::fs::write(&config_path, home_config("fresh-profile-model")).await?;
        let refreshed = load_resume_config_for_agent_role_with_live_layers(
            &manager,
            None,
            ConfigOverrides {
                model: Some("durable-model".into()),
                ..Default::default()
            },
            &InitialHistory::New,
            None,
            Some(home.path().to_path_buf()),
            Some("live_role"),
            true,
            /*persisted_model_provider_override*/ false,
            Some(&layers),
        )
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.message))?;
        assert_eq!(
            refreshed.model.as_deref(),
            Some("fresh-profile-model"),
            "retain existing durable-then-role order; not a durable-last policy change"
        );
        assert_eq!(
            refreshed.model_reasoning_effort,
            Some(ReasoningEffort::High)
        );
        assert!(!refreshed.include_skill_instructions);
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_from_forked_history_uses_latest_run_config() {
        let thread_id = ThreadId::new();
        let stale = ThreadRunConfig {
            model: "stale".to_string(),
            model_provider: "stale-provider".to_string(),
            reasoning_effort: Some(ReasoningEffort::High),
            service_tier: Some("priority".to_string()),
        };
        let latest = ThreadRunConfig {
            model: "forked-latest".to_string(),
            model_provider: "forked-provider".to_string(),
            reasoning_effort: None,
            service_tier: None,
        };
        let history = InitialHistory::Forked(vec![
            run_config_event(stale.clone()),
            compacted("between"),
            run_config_event(latest.clone()),
            unrelated_response_item(),
        ]);
        let mut metadata = metadata_with_run_config(thread_id, stale);
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        merge_persisted_resume_metadata_from_history(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &history,
        );

        assert_eq!(metadata.run_config, Some(latest));
        assert_eq!(typesafe_overrides.model, Some("forked-latest".to_string()));
    }

    #[test]
    fn merge_persisted_resume_metadata_without_history_event_keeps_fallback() {
        let histories = [
            InitialHistory::New,
            InitialHistory::Cleared,
            InitialHistory::Forked(vec![unrelated_response_item(), compacted("summary")]),
        ];

        for history in histories {
            let thread_id = ThreadId::new();
            let fallback = ThreadRunConfig {
                model: "fallback".to_string(),
                model_provider: "fallback-provider".to_string(),
                reasoning_effort: Some(ReasoningEffort::High),
                service_tier: Some("priority".to_string()),
            };
            let mut metadata = metadata_with_run_config(thread_id, fallback.clone());
            let mut request_overrides = None;
            let mut typesafe_overrides = ConfigOverrides::default();

            merge_persisted_resume_metadata_from_history(
                &mut request_overrides,
                &mut typesafe_overrides,
                &mut metadata,
                &history,
            );

            assert_eq!(metadata.run_config, Some(fallback));
            assert_eq!(typesafe_overrides.model, Some("fallback".to_string()));
        }
    }

    fn turn_context_item(model: &str, effort: Option<ReasoningEffort>) -> RolloutItem {
        RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
            turn_id: None,
            trace_id: None,
            cwd: test_path_buf("/tmp/rollout.jsonl").abs().to_path_buf(),
            current_date: None,
            timezone: None,
            approval_policy: AskForApproval::Never,
            sandbox_policy: SandboxPolicy::new_read_only_policy(),
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: model.to_string(),
            personality: None,
            collaboration_mode: None,
            effort,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: None,
            final_output_json_schema: None,
            truncation_policy: None,
        })
    }

    #[test]
    fn cold_history_keeps_turn_context_model_after_superseded_run_config() {
        let thread_id = ThreadId::new();
        let stale_run_config = ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        };
        // The explicit set happened before later turns switched model; the last
        // turn_context is the newest model fact.
        let history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: vec![
                run_config_event(stale_run_config.clone()),
                turn_context_item("DeepSeek-V4.1-Flash", Some(ReasoningEffort::Low)),
            ],
            rollout_path: Some(test_path_buf("/tmp/rollout.jsonl")),
        });
        let mut metadata = metadata_with_run_config(thread_id, stale_run_config);
        metadata.model = Some("DeepSeek-V4.1-Flash".to_string());
        metadata.model_provider = "traex".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::Low);
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        let reconciled = merge_persisted_resume_metadata_from_history(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &history,
        );

        assert!(
            !reconciled,
            "a superseded run config must not rewrite the correct projection"
        );
        assert_eq!(metadata.model.as_deref(), Some("DeepSeek-V4.1-Flash"));
        assert_eq!(metadata.model_provider, "traex");
        assert_eq!(
            typesafe_overrides.model.as_deref(),
            Some("DeepSeek-V4.1-Flash")
        );
        assert_eq!(typesafe_overrides.model_provider.as_deref(), Some("traex"));
    }

    #[test]
    fn cold_history_still_converges_to_run_config_when_it_is_the_last_fact() {
        let thread_id = ThreadId::new();
        let run_config = ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        };
        let history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: vec![
                turn_context_item("older-model", Some(ReasoningEffort::High)),
                run_config_event(run_config.clone()),
            ],
            rollout_path: Some(test_path_buf("/tmp/rollout.jsonl")),
        });
        let mut metadata = metadata_with_run_config(thread_id, run_config);
        metadata.model = Some("older-model".to_string());
        metadata.model_provider = "openai".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::High);
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        let reconciled = merge_persisted_resume_metadata_from_history(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &history,
        );

        assert!(
            reconciled,
            "a run config that is the last fact must converge"
        );
        assert_eq!(metadata.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(metadata.model_provider, "deepseek");
        assert_eq!(metadata.reasoning_effort, Some(ReasoningEffort::Low));
    }

    #[test]
    fn live_config_reconciliation_keeps_an_explicit_caller_model() {
        let thread_id = ThreadId::new();
        let mut metadata = metadata_with_run_config(
            thread_id,
            ThreadRunConfig {
                model: "stored-model".to_string(),
                model_provider: "mock_provider".to_string(),
                reasoning_effort: Some(ReasoningEffort::Low),
                service_tier: None,
            },
        );
        metadata.model = Some("stored-model".to_string());
        metadata.model_provider = "mock_provider".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::Low);
        let live_config = ThreadConfigSnapshot {
            model: "live-model".to_string(),
            model_provider_id: "mock_provider".to_string(),
            service_tier: None,
            reasoning_effort: Some(ReasoningEffort::Low),
            ..live_config_snapshot_fixture()
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("caller-model".to_string()),
            ..Default::default()
        };

        merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &live_config,
        );

        assert_eq!(
            typesafe_overrides.model.as_deref(),
            Some("caller-model"),
            "an explicit caller model must survive reconciliation"
        );
        assert_eq!(
            metadata.model.as_deref(),
            Some("live-model"),
            "durable metadata still converges to the live thread"
        );
    }

    #[test]
    fn projected_read_reconciles_from_live_config_not_head_only_snapshot() {
        let thread_id = ThreadId::new();
        let stale_run_config = ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        };
        // Head-only snapshots keep the run config but drop turn_context, so the
        // live config is the only source that can tell the run config is stale.
        let mut metadata = metadata_with_run_config(thread_id, stale_run_config);
        metadata.model = Some("deepseek-flash".to_string());
        metadata.model_provider = "deepseek".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::Low);
        let live_config = ThreadConfigSnapshot {
            model: "DeepSeek-V4.1-Flash".to_string(),
            model_provider_id: "traex".to_string(),
            service_tier: None,
            reasoning_effort: Some(ReasoningEffort::Low),
            ..live_config_snapshot_fixture()
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        let reconciled = merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &live_config,
        );

        assert!(
            reconciled,
            "drifted metadata must converge to the live session"
        );
        assert_eq!(metadata.model.as_deref(), Some("DeepSeek-V4.1-Flash"));
        assert_eq!(metadata.model_provider, "traex");
        assert_eq!(
            typesafe_overrides.model.as_deref(),
            Some("DeepSeek-V4.1-Flash"),
            "the live config must seed the resume override, not the stale run config"
        );
        assert_eq!(typesafe_overrides.model_provider.as_deref(), Some("traex"));
    }

    #[test]
    fn projected_read_is_a_no_op_when_metadata_already_matches_live_config() {
        let thread_id = ThreadId::new();
        let mut metadata = metadata_with_run_config(
            thread_id,
            ThreadRunConfig {
                model: "DeepSeek-V4.1-Flash".to_string(),
                model_provider: "traex".to_string(),
                reasoning_effort: Some(ReasoningEffort::Low),
                service_tier: None,
            },
        );
        metadata.model = Some("DeepSeek-V4.1-Flash".to_string());
        metadata.model_provider = "traex".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::Low);
        let live_config = ThreadConfigSnapshot {
            model: "DeepSeek-V4.1-Flash".to_string(),
            model_provider_id: "traex".to_string(),
            service_tier: None,
            reasoning_effort: Some(ReasoningEffort::Low),
            ..live_config_snapshot_fixture()
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        let reconciled = merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &live_config,
        );

        assert!(
            !reconciled,
            "a steady-state read must not write to the database"
        );
    }

    #[test]
    fn projected_read_repairs_only_a_stale_run_config() {
        let thread_id = ThreadId::new();
        // The model columns already agree with the live session; only the run
        // config still holds the superseded explicit set.
        let mut metadata = metadata_with_run_config(
            thread_id,
            ThreadRunConfig {
                model: "deepseek-flash".to_string(),
                model_provider: "deepseek".to_string(),
                reasoning_effort: Some(ReasoningEffort::High),
                service_tier: Some("priority".to_string()),
            },
        );
        metadata.model = Some("DeepSeek-V4.1-Flash".to_string());
        metadata.model_provider = "traex".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::Low);
        let live_config = ThreadConfigSnapshot {
            model: "DeepSeek-V4.1-Flash".to_string(),
            model_provider_id: "traex".to_string(),
            service_tier: None,
            reasoning_effort: Some(ReasoningEffort::Low),
            ..live_config_snapshot_fixture()
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        let reconciled = merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &live_config,
        );
        assert!(
            reconciled,
            "a stale run config must be repaired even when no model column changed"
        );

        let repaired = reconciled_run_config(&metadata).expect("run config should be repairable");
        assert_eq!(repaired.model, "DeepSeek-V4.1-Flash");
        assert_eq!(repaired.model_provider, "traex");
        assert_eq!(repaired.reasoning_effort, Some(ReasoningEffort::Low));
        assert_eq!(
            repaired.service_tier.as_deref(),
            Some("priority"),
            "the projection has no service tier, so the recorded one is kept"
        );
        assert_eq!(
            metadata.model.as_deref(),
            Some("DeepSeek-V4.1-Flash"),
            "building the repaired run config must not mutate the model columns"
        );
    }

    #[test]
    fn reconciled_run_config_is_none_without_an_explicit_run_config() {
        let thread_id = ThreadId::new();
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("openai");
        metadata.model = Some("live-model".to_string());
        assert_eq!(reconciled_run_config(&metadata), None);
    }

    #[test]
    fn reconciled_run_config_patch_still_repairs_provider_without_a_model() {
        let thread_id = ThreadId::new();
        let mut metadata = metadata_with_run_config(
            thread_id,
            ThreadRunConfig {
                model: "old-model".to_string(),
                model_provider: "old-provider".to_string(),
                reasoning_effort: Some(ReasoningEffort::Low),
                service_tier: None,
            },
        );
        // A run config with no reconciled model fact cannot restate the run
        // config, but the provider column is still repairable.
        metadata.model = None;
        metadata.model_provider = "new-provider".to_string();

        let patch = reconciled_run_config_patch(&metadata);
        assert!(patch.run_config.is_none());
        assert!(patch.model.is_none());
        assert_eq!(patch.model_provider.as_deref(), Some("new-provider"));
        assert!(
            !patch.is_empty(),
            "a provider-only repair must not be skipped"
        );
    }

    #[test]
    fn projected_read_repairs_a_cleared_reasoning_effort() {
        let thread_id = ThreadId::new();
        let mut metadata = metadata_with_run_config(
            thread_id,
            ThreadRunConfig {
                model: "DeepSeek-V4.1-Flash".to_string(),
                model_provider: "traex".to_string(),
                reasoning_effort: Some(ReasoningEffort::Low),
                service_tier: None,
            },
        );
        metadata.model = Some("DeepSeek-V4.1-Flash".to_string());
        metadata.model_provider = "traex".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::Low);
        // The live session cleared the effort override without a new
        // `turn_context` yet, so the projection is `None` while the DB is not.
        let live_config = ThreadConfigSnapshot {
            model: "DeepSeek-V4.1-Flash".to_string(),
            model_provider_id: "traex".to_string(),
            service_tier: None,
            reasoning_effort: None,
            ..live_config_snapshot_fixture()
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();

        let reconciled = merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &live_config,
        );
        assert!(reconciled);
        assert_eq!(metadata.reasoning_effort, None);
        assert_eq!(
            metadata
                .run_config
                .as_ref()
                .map(|run_config| run_config.reasoning_effort),
            Some(None),
            "the in-memory run config must be repaired to the cleared projection"
        );

        // A second read over the now-coherent metadata must be a no-op.
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let reconciled_again = merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &live_config,
        );
        assert!(
            !reconciled_again,
            "a repaired run config must converge so later reads stop writing"
        );
    }

    #[tokio::test]
    async fn head_only_snapshot_never_rewrites_model_from_a_superseded_run_config() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        let path = home.path().join("rollout.jsonl");
        let thread_id = ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52137")?;
        let timestamp = "2026-11-20T10:00:00Z";
        let run_config = ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        };
        let lines = [
            serde_json::json!({
                "timestamp": timestamp, "type": "session_meta",
                "payload": {"id": thread_id, "timestamp": timestamp, "cwd": home.path(),
                    "originator": "fixture", "cli_version": "fixture", "source": "cli",
                    "model_provider": "traex"}
            }),
            serde_json::json!({
                "timestamp": timestamp, "type": "event_msg",
                "payload": {"type": "thread_run_config_updated", "runConfig": run_config}
            }),
            serde_json::json!({
                "timestamp": timestamp, "type": "turn_context",
                "payload": {"cwd": home.path(), "approval_policy": "never",
                    "sandbox_policy": {"type": "danger-full-access"},
                    "model": "DeepSeek-V4.1-Flash", "effort": "low"}
            }),
        ];
        std::fs::write(
            &path,
            lines
                .iter()
                .map(serde_json::Value::to_string)
                .collect::<Vec<_>>()
                .join("\n"),
        )?;

        // The projected read only sees this snapshot. It must not treat the
        // older run config as the newest model fact.
        let snapshot = rollout::RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
        assert!(
            snapshot
                .items
                .iter()
                .all(|item| !matches!(item, RolloutItem::TurnContext(_))),
            "head-only snapshots intentionally drop turn_context"
        );
        let head_history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: snapshot.items,
            rollout_path: Some(path.clone()),
        });
        // Reconciling head-only items would read the superseded run config as
        // the newest fact, so the projected path must not use them.
        assert_eq!(
            last_model_fact(&head_history.get_rollout_items()).map(|fact| fact.model),
            Some("deepseek-flash".to_string()),
            "head-only facts cannot distinguish a superseded run config"
        );

        // The projected path reconciles from the live config instead.
        let mut projected_metadata = metadata_with_run_config(thread_id, run_config.clone());
        projected_metadata.model = Some("deepseek-flash".to_string());
        projected_metadata.model_provider = "deepseek".to_string();
        projected_metadata.reasoning_effort = Some(ReasoningEffort::Low);
        let live_config = ThreadConfigSnapshot {
            model: "DeepSeek-V4.1-Flash".to_string(),
            model_provider_id: "traex".to_string(),
            service_tier: None,
            reasoning_effort: Some(ReasoningEffort::Low),
            ..live_config_snapshot_fixture()
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let reconciled = merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut projected_metadata,
            &live_config,
        );
        assert!(reconciled);
        assert_eq!(
            projected_metadata.model.as_deref(),
            Some("DeepSeek-V4.1-Flash")
        );
        assert_eq!(projected_metadata.model_provider, "traex");
        Ok(())
    }

    /// Pins the rollout projection and the live-config merge in isolation.
    ///
    /// Two facts are checked directly: `include_latest_run_config=false` drops
    /// the tail run config from the projected history, and
    /// `merge_persisted_resume_metadata_from_live_config` resolves the model
    /// from the live snapshot even though the metadata it starts from is
    /// stale. This does **not** cover the processor's branch selection —
    /// swapping the projected branch for `_from_history` or flipping the call
    /// site's `false` would leave this test green. The end-to-end wiring is
    /// covered by `message_processor_tracing_tests::warm_turn_model_comes_from_live_config_not_the_tail`.
    #[tokio::test]
    async fn warm_projection_resolves_model_from_live_config_not_a_tail_run_config() -> Result<()> {
        let home = tempfile::TempDir::new()?;
        let path = home.path().join("tail-config.jsonl");
        let thread_id = ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52138")?;
        let timestamp = "2026-11-20T10:00:00Z";
        let tail_run_config = ThreadRunConfig {
            model: "tail-run-config-model".to_string(),
            model_provider: "tail-provider".to_string(),
            reasoning_effort: Some(ReasoningEffort::High),
            service_tier: None,
        };

        let mut lines = vec![
            serde_json::json!({
                "timestamp": timestamp, "type": "session_meta",
                "payload": {"id": thread_id, "timestamp": timestamp, "cwd": home.path(),
                    "originator": "fixture", "cli_version": "fixture", "source": "cli",
                    "model_provider": "traex"}
            })
            .to_string(),
            // Satisfies the head summary, so the head stops here.
            serde_json::json!({
                "timestamp": timestamp, "type": "event_msg",
                "payload": {"type": "user_message", "message": "hello", "images": []}
            })
            .to_string(),
        ];
        lines.extend(std::iter::repeat_n(
            format!(
                r#"{{"timestamp":"{timestamp}","type":"turn_context","payload":{{"cwd":"/first","padding":"{}"}}}}"#,
                "x".repeat(4096)
            ),
            600,
        ));
        // The only run config sits past the head.
        lines.push(
            serde_json::json!({
                "timestamp": timestamp, "type": "event_msg",
                "payload": {"type": "thread_run_config_updated",
                    "runConfig": tail_run_config}
            })
            .to_string(),
        );
        std::fs::write(&path, lines.join("\n"))?;

        // Control: the fixture really has a tail run config the tail scan sees.
        let with_tail = rollout::RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
        assert_eq!(
            last_model_fact(&with_tail.items).map(|fact| fact.model),
            Some("tail-run-config-model".to_string()),
            "fixture must place a run config past the head for this test to mean anything"
        );

        // Warm path: no tail scan, so the history cannot supply any model.
        let warm = rollout::RolloutRecorder::load_loaded_resume_snapshot(&path, false).await?;
        assert!(
            !warm.items.iter().any(|item| matches!(
                item,
                RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_))
            )),
            "the warm projection must not carry the tail run config"
        );
        assert_eq!(
            last_model_fact(&warm.items).map(|fact| fact.model),
            None,
            "with no run config and no turn_context, the warm history carries no model fact"
        );

        // Model resolution must therefore come from the live session.
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("traex");
        metadata.model = Some("stale-model".to_string());
        metadata.model_provider = "traex".to_string();
        metadata.reasoning_effort = Some(ReasoningEffort::Low);
        metadata.run_config = Some(ThreadRunConfig {
            model: "stale-model".to_string(),
            model_provider: "traex".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        });
        let live_config = ThreadConfigSnapshot {
            model: "live-session-model".to_string(),
            model_provider_id: "traex".to_string(),
            service_tier: None,
            reasoning_effort: Some(ReasoningEffort::Low),
            ..live_config_snapshot_fixture()
        };
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let reconciled = merge_persisted_resume_metadata_from_live_config(
            &mut request_overrides,
            &mut typesafe_overrides,
            &mut metadata,
            &live_config,
        );
        assert!(
            reconciled,
            "stale metadata must be repaired against the live session"
        );
        assert_eq!(
            metadata
                .run_config
                .as_ref()
                .map(|run_config| run_config.model.as_str()),
            Some("live-session-model"),
            "a stale stored run config must be rewritten to the reconciled projection"
        );
        assert_eq!(
            metadata.model.as_deref(),
            Some("live-session-model"),
            "the warm resume model must come from the live config"
        );
        assert_eq!(
            typesafe_overrides.model.as_deref(),
            Some("live-session-model"),
            "the resume override must be seeded from the live config, not history"
        );
        assert_ne!(
            typesafe_overrides.model.as_deref(),
            Some("tail-run-config-model"),
            "a run config only the tail scan would find must never reach the warm resume"
        );
        Ok(())
    }

    fn live_config_snapshot_fixture() -> ThreadConfigSnapshot {
        ThreadConfigSnapshot {
            model: "fixture-model".to_string(),
            model_provider_id: "fixture-provider".to_string(),
            service_tier: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            approvals_reviewer: protocol::config_types::ApprovalsReviewer::User,
            permission_profile: protocol::models::PermissionProfile::Disabled,
            active_permission_profile: None,
            cwd: test_path_buf("/tmp/rollout.jsonl").abs(),
            workspace_roots: Vec::new(),
            ephemeral: false,
            reasoning_effort: None,
            personality: None,
            session_source: protocol::protocol::SessionSource::Cli,
            root_agent_path: None,
            root_agent_role: None,
            thread_source: None,
        }
    }

    #[test]
    fn resume_config_cwd_falls_back_to_persisted_metadata_cwd() {
        let thread_id =
            ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52137").expect("thread id");
        let persisted_cwd = test_path_buf("/tmp/project").abs().to_path_buf();
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("openai");
        metadata.cwd = persisted_cwd.clone();
        let history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: vec![RolloutItem::EventMsg(EventMsg::UserMessage(
                protocol::protocol::UserMessageEvent {
                    message: "hello".to_string(),
                    images: None,
                    local_images: Vec::new(),
                    skills: Vec::new(),
                    text_elements: Vec::new(),
                },
            ))],
            rollout_path: Some(test_path_buf("/tmp/rollout.jsonl")),
        });

        assert_eq!(
            resume_config_cwd(&history, Some(&metadata), None),
            Some(persisted_cwd)
        );
    }

    #[test]
    fn resume_config_cwd_falls_back_to_stored_thread_cwd() {
        let thread_id =
            ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52137").expect("thread id");
        let stored_thread_cwd = test_path_buf("/tmp/stored-project").abs().to_path_buf();
        let history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: vec![RolloutItem::EventMsg(EventMsg::UserMessage(
                protocol::protocol::UserMessageEvent {
                    message: "hello".to_string(),
                    images: None,
                    local_images: Vec::new(),
                    skills: Vec::new(),
                    text_elements: Vec::new(),
                },
            ))],
            rollout_path: Some(test_path_buf("/tmp/rollout.jsonl")),
        });

        assert_eq!(
            resume_config_cwd(&history, None, Some(&stored_thread_cwd)),
            Some(stored_thread_cwd)
        );
    }

    #[test]
    fn resume_config_cwd_prefers_history_cwd_over_persisted_metadata_cwd() {
        let thread_id =
            ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52137").expect("thread id");
        let history_cwd = test_path_buf("/tmp/history-project").abs().to_path_buf();
        let persisted_cwd = test_path_buf("/tmp/persisted-project").abs().to_path_buf();
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("openai");
        metadata.cwd = persisted_cwd;
        let history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: vec![RolloutItem::SessionMeta(
                protocol::protocol::SessionMetaLine {
                    meta: SessionMeta {
                        id: thread_id,
                        cwd: history_cwd.clone(),
                        ..SessionMeta::default()
                    },
                    git: None,
                },
            )],
            rollout_path: Some(test_path_buf("/tmp/rollout.jsonl")),
        });

        assert_eq!(
            resume_config_cwd(&history, Some(&metadata), None),
            Some(history_cwd)
        );
    }

    #[test]
    fn resume_agent_role_cwd_prefers_persisted_metadata_over_history_cwd() {
        let thread_id =
            ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52137").expect("thread id");
        let history_cwd = test_path_buf("/tmp/history-project").abs().to_path_buf();
        let persisted_cwd = test_path_buf("/tmp/persisted-project").abs().to_path_buf();
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("openai");
        metadata.cwd = persisted_cwd.clone();
        let history = InitialHistory::Resumed(protocol::protocol::ResumedHistory {
            conversation_id: thread_id,
            history: vec![RolloutItem::SessionMeta(
                protocol::protocol::SessionMetaLine {
                    meta: SessionMeta {
                        id: thread_id,
                        cwd: history_cwd,
                        ..SessionMeta::default()
                    },
                    git: None,
                },
            )],
            rollout_path: Some(test_path_buf("/tmp/rollout.jsonl")),
        });

        assert_eq!(
            resume_agent_role_cwd(&history, Some(&metadata), None),
            Some(persisted_cwd)
        );
    }

    #[test]
    fn merge_persisted_resume_metadata_preserves_explicit_permission_overrides() {
        let thread_id =
            ThreadId::from_string("019e62fa-2c20-77c3-b942-858ef2a52137").expect("thread id");
        let mut metadata = ThreadMetadataBuilder::new(
            thread_id,
            test_path_buf("/tmp/rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        )
        .build("openai");
        metadata.sandbox_policy = "danger-full-access".to_string();
        metadata.approval_mode = "never".to_string();

        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            approval_policy: Some(AskForApproval::OnRequest),
            permission_profile: Some(protocol::models::PermissionProfile::read_only()),
            ..Default::default()
        };

        merge_persisted_resume_metadata(&mut request_overrides, &mut typesafe_overrides, &metadata);

        assert_eq!(
            typesafe_overrides.approval_policy,
            Some(AskForApproval::OnRequest)
        );
        assert_eq!(typesafe_overrides.sandbox_mode, None);
    }

    #[test]
    fn thread_turns_list_merges_in_progress_active_turn_before_agent_status_running() {
        let persisted_items = vec![RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: "persisted".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ))];
        let active_turn = Turn {
            id: "live-turn".to_string(),
            items: vec![ThreadItem::UserMessage {
                id: "live-user-message".to_string(),
                content: vec![V2UserInput::Text {
                    text: "live".to_string(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: None,
                created_at_ms: None,
            }],
            items_view: TurnItemsView::Full,
            error: None,
            status: TurnStatus::InProgress,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        };

        let turns = reconstruct_thread_turns_for_turns_list(
            &persisted_items,
            ThreadLifecycleStatus::completed(None),
            /*has_live_running_thread*/ false,
            Some(active_turn.clone()),
        );
        let owned_turns = reconstruct_thread_turns_for_turns_list_owned(
            persisted_items,
            ThreadLifecycleStatus::completed(None),
            /*has_live_running_thread*/ false,
            Some(active_turn.clone()),
        );

        assert_eq!(owned_turns, turns);
        assert_eq!(turns.last(), Some(&active_turn));
    }

    #[test]
    fn thread_turns_list_uses_only_in_progress_live_turn_snapshots() {
        let mut state = ThreadState::default();
        state.track_current_turn_event(
            "turn-1",
            &EventMsg::TurnStarted(protocol::protocol::TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            }),
        );
        state.track_current_turn_event(
            "turn-1",
            &EventMsg::ExecCommandBegin(protocol::protocol::ExecCommandBeginEvent {
                call_id: "exec-1".to_string(),
                started_at_ms: 1,
                process_id: Some("pid-1".to_string()),
                turn_id: "turn-1".to_string(),
                command: vec!["rtk".to_string(), "cargo".to_string(), "test".to_string()],
                cwd: test_path_buf("/tmp").abs(),
                parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                    cmd: "rtk cargo test".to_string(),
                }],
                source: protocol::protocol::ExecCommandSource::Agent,
                interaction_input: None,
                notify_on: None,
            }),
        );
        state.track_current_turn_event(
            "turn-1",
            &EventMsg::TurnComplete(protocol::protocol::TurnCompleteEvent {
                turn_id: "turn-1".to_string(),
                last_agent_message: None,
                completed_at: Some(2),
                duration_ms: Some(1),
                time_to_first_token_ms: None,
            }),
        );

        assert_eq!(state.active_in_progress_turn_snapshot(), None);

        let persisted_items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(
                protocol::protocol::TurnStartedEvent {
                    turn_id: "turn-1".to_string(),
                    started_at: Some(1),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            )),
            RolloutItem::EventMsg(EventMsg::ExecCommandEnd(
                protocol::protocol::ExecCommandEndEvent {
                    call_id: "exec-1".to_string(),
                    process_id: Some("pid-1".to_string()),
                    turn_id: "turn-1".to_string(),
                    completed_at_ms: 123,
                    command: vec!["rtk".to_string(), "cargo".to_string(), "test".to_string()],
                    cwd: test_path_buf("/tmp").abs(),
                    parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                        cmd: "rtk cargo test".to_string(),
                    }],
                    source: protocol::protocol::ExecCommandSource::Agent,
                    interaction_input: None,
                    notify_on: None,
                    stdout: "ok\n".to_string(),
                    stderr: String::new(),
                    aggregated_output: "ok\n".to_string(),
                    exit_code: 0,
                    duration: std::time::Duration::from_millis(12),
                    formatted_output: "ok\n".to_string(),
                    status: protocol::protocol::ExecCommandStatus::Completed,
                },
            )),
        ];

        let turns = reconstruct_thread_turns_for_turns_list(
            &persisted_items,
            ThreadLifecycleStatus::completed(None),
            /*has_live_running_thread*/ false,
            state.active_in_progress_turn_snapshot(),
        );

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::CommandExecution {
                id: "exec-1".to_string(),
                command: "rtk cargo test".to_string(),
                cwd: test_path_buf("/tmp").abs(),
                process_id: Some("pid-1".to_string()),
                source: CommandExecutionSource::Agent,
                status: CommandExecutionStatus::Completed,
                notify_on: None,
                command_actions: vec![CommandAction::Unknown {
                    command: "rtk cargo test".to_string(),
                }],
                aggregated_output: Some("ok\n".to_string()),
                exit_code: Some(0),
                duration_ms: Some(12),
                created_at_ms: Some(123),
            }]
        );
    }

    fn test_thread(lifecycle_status: ThreadLifecycleStatus) -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: "preview".to_string(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status,
            path: None,
            cwd: test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: ApiSessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    fn completed_thread() -> Thread {
        test_thread(ThreadLifecycleStatus::completed(None))
    }

    fn active_thread() -> Thread {
        test_thread(ThreadLifecycleStatus::Active {
            active_flags: Vec::new(),
        })
    }

    fn waiting_command_thread() -> Thread {
        test_thread(ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Command,
        })
    }

    fn turn_started(turn_id: &str) -> RolloutItem {
        turn_started_at(turn_id, 1)
    }

    fn turn_started_at(turn_id: &str, started_at: i64) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: turn_id.to_string(),
                started_at: Some(started_at),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            },
        ))
    }

    fn turn_complete(turn_id: &str, completed_at: i64) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TurnComplete(
            protocol::protocol::TurnCompleteEvent {
                turn_id: turn_id.to_string(),
                last_agent_message: None,
                completed_at: Some(completed_at),
                duration_ms: Some(1),
                time_to_first_token_ms: None,
            },
        ))
    }

    fn user_message(message: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: message.to_string(),
                images: Some(Vec::new()),
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ))
    }

    fn agent_message(message: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: message.to_string(),
            phase: None,
            memory_citation: None,
        }))
    }

    fn compacted(message: &str) -> RolloutItem {
        RolloutItem::Compacted(CompactedItem {
            message: message.to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        })
    }

    fn injected_context(turn_id: &str, id: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: turn_id.to_string(),
            item: protocol::items::TurnItem::InjectedContext(
                protocol::items::InjectedContextItem {
                    id: id.to_string(),
                    injection_reason: None,
                    kind: None,
                    title: "Init Context".to_string(),
                    preview: "Init Context".to_string(),
                    sections: vec![protocol::items::InjectedContextSection {
                        id: None,
                        kind: "other".to_string(),
                        channel: None,
                        placement: None,
                        order: None,
                        label: "User Preferences".to_string(),
                        text: "# User Preferences\n\nProject body".to_string(),
                        structured: None,
                    }],
                },
            ),
            completed_at_ms: 4,
        }))
    }

    fn command_execution_item(
        id: &str,
        command: &str,
        status: CommandExecutionStatus,
    ) -> ThreadItem {
        command_execution_item_with_options(id, command, status, Some("pid-1"))
    }

    fn command_execution_item_with_options(
        id: &str,
        command: &str,
        status: CommandExecutionStatus,
        process_id: Option<&str>,
    ) -> ThreadItem {
        ThreadItem::CommandExecution {
            id: id.to_string(),
            command: command.to_string(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: process_id.map(ToString::to_string),
            source: CommandExecutionSource::Agent,
            status,
            notify_on: None,
            command_actions: vec![CommandAction::Unknown {
                command: command.to_string(),
            }],
            aggregated_output: None,
            exit_code: None,
            duration_ms: None,
            created_at_ms: None,
        }
    }

    fn completed_command_rollout_item() -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ExecCommandEnd(
            protocol::protocol::ExecCommandEndEvent {
                call_id: "exec-1".to_string(),
                process_id: Some("pid-1".to_string()),
                turn_id: "turn-1".to_string(),
                completed_at_ms: 123,
                command: vec!["rtk".to_string(), "cargo".to_string(), "test".to_string()],
                cwd: test_path_buf("/tmp").abs(),
                parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                    cmd: "rtk cargo test".to_string(),
                }],
                source: protocol::protocol::ExecCommandSource::Agent,
                interaction_input: None,
                notify_on: None,
                stdout: "ok\n".to_string(),
                stderr: String::new(),
                aggregated_output: "ok\n".to_string(),
                exit_code: 0,
                duration: std::time::Duration::from_millis(12),
                formatted_output: "ok\n".to_string(),
                status: protocol::protocol::ExecCommandStatus::Completed,
            },
        ))
    }

    fn completed_command_item() -> ThreadItem {
        ThreadItem::CommandExecution {
            id: "exec-1".to_string(),
            command: "rtk cargo test".to_string(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: Some("pid-1".to_string()),
            source: CommandExecutionSource::Agent,
            status: CommandExecutionStatus::Completed,
            notify_on: None,
            command_actions: vec![CommandAction::Unknown {
                command: "rtk cargo test".to_string(),
            }],
            aggregated_output: Some("ok\n".to_string()),
            exit_code: Some(0),
            duration_ms: Some(12),
            created_at_ms: Some(123),
        }
    }

    fn agent_message_item(id: &str, text: &str) -> ThreadItem {
        ThreadItem::AgentMessage {
            id: id.to_string(),
            text: text.to_string(),
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }
    }

    fn context_compaction_item(id: &str) -> ThreadItem {
        ThreadItem::ContextCompaction {
            id: id.to_string(),
            summary: None,
            created_at_ms: None,
        }
    }

    fn in_progress_turn(id: &str, items: Vec<ThreadItem>) -> Turn {
        Turn {
            id: id.to_string(),
            items,
            items_view: TurnItemsView::Full,
            error: None,
            status: TurnStatus::InProgress,
            started_at: Some(1),
            completed_at: None,
            duration_ms: None,
        }
    }

    fn completed_turn(id: &str, items: Vec<ThreadItem>) -> Turn {
        Turn {
            id: id.to_string(),
            items,
            items_view: TurnItemsView::Full,
            error: None,
            status: TurnStatus::Completed,
            started_at: Some(1),
            completed_at: Some(2),
            duration_ms: Some(1),
        }
    }

    fn item_ids<'a>(items: impl IntoIterator<Item = &'a ThreadItem>) -> Vec<&'a str> {
        items.into_iter().map(ThreadItem::id).collect()
    }

    fn turn_item_ids(turn: &Turn) -> Vec<&str> {
        item_ids(&turn.items)
    }

    fn all_turn_item_ids(turns: &[Turn]) -> Vec<&str> {
        turns
            .iter()
            .flat_map(|turn| turn.items.iter().map(ThreadItem::id))
            .collect()
    }

    fn pagination_turns(ids: &[&str]) -> Vec<Turn> {
        ids.iter()
            .map(|id| completed_turn(id, Vec::new()))
            .collect()
    }

    fn pagination_turn_ids(page: &ThreadTurnsPage) -> Vec<&str> {
        page.turns.iter().map(|turn| turn.id.as_str()).collect()
    }

    fn pagination_cursor(turn_id: &str, include_anchor: bool) -> String {
        serialize_thread_turns_cursor(turn_id, include_anchor).expect("cursor should serialize")
    }

    fn assert_pagination_cursor(
        cursor: Option<&str>,
        expected_turn_id: &str,
        expected_include_anchor: bool,
    ) {
        let cursor = cursor.expect("expected cursor");
        parse_thread_turns_cursor(cursor).expect("cursor should parse");
        let parsed: serde_json::Value =
            serde_json::from_str(cursor).expect("cursor JSON should parse");
        assert_eq!(parsed["turnId"], expected_turn_id);
        assert_eq!(parsed["includeAnchor"], expected_include_anchor);
    }

    #[test]
    fn paginate_thread_turns_empty_input_precedes_cursor_validation() {
        let page =
            paginate_thread_turns(Vec::new(), Some("not-json"), Some(0), SortDirection::Desc)
                .expect("empty input should return before cursor validation");

        assert!(page.turns.is_empty());
        assert_eq!(page.next_cursor, None);
        assert_eq!(page.backwards_cursor, None);
    }

    #[test]
    fn paginate_thread_turns_single_turn_preserves_anchor_semantics() {
        for sort_direction in [SortDirection::Asc, SortDirection::Desc] {
            let first_page =
                paginate_thread_turns(pagination_turns(&["only"]), None, Some(1), sort_direction)
                    .expect("first page");
            assert_eq!(pagination_turn_ids(&first_page), vec!["only"]);
            assert_eq!(first_page.next_cursor, None);
            assert_pagination_cursor(first_page.backwards_cursor.as_deref(), "only", true);

            let included = paginate_thread_turns(
                pagination_turns(&["only"]),
                Some(&pagination_cursor("only", true)),
                Some(1),
                sort_direction,
            )
            .expect("included anchor page");
            assert_eq!(pagination_turn_ids(&included), vec!["only"]);
            assert_eq!(included.next_cursor, None);
            assert_pagination_cursor(included.backwards_cursor.as_deref(), "only", true);

            let excluded = paginate_thread_turns(
                pagination_turns(&["only"]),
                Some(&pagination_cursor("only", false)),
                Some(1),
                sort_direction,
            )
            .expect("excluded anchor page");
            assert!(excluded.turns.is_empty());
            assert_eq!(excluded.next_cursor, None);
            assert_eq!(excluded.backwards_cursor, None);
        }
    }

    #[test]
    fn paginate_thread_turns_pages_ascending_and_round_trips_backwards() {
        let ids = ["0", "1", "2", "3", "4"];
        let first =
            paginate_thread_turns(pagination_turns(&ids), None, Some(2), SortDirection::Asc)
                .expect("ascending first page");
        assert_eq!(pagination_turn_ids(&first), vec!["0", "1"]);
        assert_pagination_cursor(first.backwards_cursor.as_deref(), "0", true);
        assert_pagination_cursor(first.next_cursor.as_deref(), "1", false);

        let middle = paginate_thread_turns(
            pagination_turns(&ids),
            first.next_cursor.as_deref(),
            Some(2),
            SortDirection::Asc,
        )
        .expect("ascending middle page");
        assert_eq!(pagination_turn_ids(&middle), vec!["2", "3"]);
        assert_pagination_cursor(middle.backwards_cursor.as_deref(), "2", true);
        assert_pagination_cursor(middle.next_cursor.as_deref(), "3", false);

        let last = paginate_thread_turns(
            pagination_turns(&ids),
            middle.next_cursor.as_deref(),
            Some(2),
            SortDirection::Asc,
        )
        .expect("ascending last page");
        assert_eq!(pagination_turn_ids(&last), vec!["4"]);
        assert_eq!(last.next_cursor, None);
        assert_pagination_cursor(last.backwards_cursor.as_deref(), "4", true);

        let backwards = paginate_thread_turns(
            pagination_turns(&ids),
            middle.backwards_cursor.as_deref(),
            Some(2),
            SortDirection::Desc,
        )
        .expect("descending backwards page");
        assert_eq!(pagination_turn_ids(&backwards), vec!["2", "1"]);
    }

    #[test]
    fn paginate_thread_turns_pages_descending_and_round_trips_backwards() {
        let ids = ["0", "1", "2", "3", "4"];
        let first =
            paginate_thread_turns(pagination_turns(&ids), None, Some(2), SortDirection::Desc)
                .expect("descending first page");
        assert_eq!(pagination_turn_ids(&first), vec!["4", "3"]);
        assert_pagination_cursor(first.backwards_cursor.as_deref(), "4", true);
        assert_pagination_cursor(first.next_cursor.as_deref(), "3", false);

        let middle = paginate_thread_turns(
            pagination_turns(&ids),
            first.next_cursor.as_deref(),
            Some(2),
            SortDirection::Desc,
        )
        .expect("descending middle page");
        assert_eq!(pagination_turn_ids(&middle), vec!["2", "1"]);
        assert_pagination_cursor(middle.backwards_cursor.as_deref(), "2", true);
        assert_pagination_cursor(middle.next_cursor.as_deref(), "1", false);

        let last = paginate_thread_turns(
            pagination_turns(&ids),
            middle.next_cursor.as_deref(),
            Some(2),
            SortDirection::Desc,
        )
        .expect("descending last page");
        assert_eq!(pagination_turn_ids(&last), vec!["0"]);
        assert_eq!(last.next_cursor, None);
        assert_pagination_cursor(last.backwards_cursor.as_deref(), "0", true);

        let backwards = paginate_thread_turns(
            pagination_turns(&ids),
            middle.backwards_cursor.as_deref(),
            Some(2),
            SortDirection::Asc,
        )
        .expect("ascending backwards page");
        assert_eq!(pagination_turn_ids(&backwards), vec!["2", "3"]);
    }

    #[test]
    fn paginate_thread_turns_preserves_cursor_errors_and_first_duplicate_anchor() {
        let malformed = match paginate_thread_turns(
            pagination_turns(&["0"]),
            Some("not-json"),
            Some(1),
            SortDirection::Asc,
        ) {
            Ok(_) => panic!("malformed cursor should fail"),
            Err(err) => err,
        };
        assert_eq!(malformed.message, "invalid cursor: not-json");

        let missing_cursor = pagination_cursor("missing", false);
        let missing = match paginate_thread_turns(
            pagination_turns(&["0"]),
            Some(&missing_cursor),
            Some(1),
            SortDirection::Asc,
        ) {
            Ok(_) => panic!("missing anchor should fail"),
            Err(err) => err,
        };
        assert_eq!(
            missing.message,
            "invalid cursor: anchor turn is no longer present"
        );

        let duplicate_cursor = pagination_cursor("duplicate", false);
        let duplicate = paginate_thread_turns(
            pagination_turns(&["duplicate", "1", "duplicate", "3"]),
            Some(&duplicate_cursor),
            Some(3),
            SortDirection::Asc,
        )
        .expect("duplicate anchor page");
        assert_eq!(pagination_turn_ids(&duplicate), vec!["1", "duplicate", "3"]);
    }

    #[test]
    fn paginate_thread_turns_clamps_limits_and_preserves_cursor_bytes() {
        let ids = (0..105).map(|index| index.to_string()).collect::<Vec<_>>();
        let id_refs = ids.iter().map(String::as_str).collect::<Vec<_>>();

        let zero = paginate_thread_turns(
            pagination_turns(&id_refs),
            None,
            Some(0),
            SortDirection::Asc,
        )
        .expect("zero limit page");
        assert_eq!(pagination_turn_ids(&zero), vec!["0"]);

        let default =
            paginate_thread_turns(pagination_turns(&id_refs), None, None, SortDirection::Asc)
                .expect("default limit page");
        assert_eq!(default.turns.len(), THREAD_TURNS_DEFAULT_LIMIT);
        assert_eq!(
            default.next_cursor.as_deref(),
            Some(r#"{"turnId":"24","includeAnchor":false}"#)
        );
        assert_eq!(
            default.backwards_cursor.as_deref(),
            Some(r#"{"turnId":"0","includeAnchor":true}"#)
        );

        let maximum = paginate_thread_turns(
            pagination_turns(&id_refs),
            None,
            Some(101),
            SortDirection::Asc,
        )
        .expect("maximum limit page");
        assert_eq!(maximum.turns.len(), THREAD_TURNS_MAX_LIMIT);
        assert_pagination_cursor(maximum.next_cursor.as_deref(), "99", false);
    }

    #[test]
    fn populate_thread_turns_from_history_keeps_persisted_completed_command_when_no_live_turn() {
        let mut thread = completed_thread();
        let persisted_items = vec![turn_started("turn-1"), completed_command_rollout_item()];

        populate_thread_turns_from_history(&mut thread, &persisted_items, None);

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(thread.turns[0].items, vec![completed_command_item()]);
    }

    #[test]
    fn populate_thread_turns_from_history_preserves_persisted_prefix_when_merging_active_turn() {
        let mut thread = completed_thread();
        let persisted_items = vec![
            turn_started("turn-1"),
            user_message("recovered restart prompt"),
            agent_message("continuing after restart"),
        ];
        let active_turn = in_progress_turn(
            "turn-1",
            vec![
                agent_message_item("item-1", "live agent suffix"),
                agent_message_item("item-2", "second live agent suffix"),
                command_execution_item(
                    "exec-live",
                    "rtk cargo test",
                    CommandExecutionStatus::InProgress,
                ),
            ],
        );

        populate_thread_turns_from_history(&mut thread, &persisted_items, Some(&active_turn));

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(thread.turns[0].id, "turn-1");
        assert_eq!(thread.turns[0].status, TurnStatus::InProgress);
        assert_eq!(
            turn_item_ids(&thread.turns[0]),
            vec![
                "item-1",
                "item-2",
                "live-item-1",
                "live-item-2",
                "exec-live"
            ]
        );
        assert!(matches!(
            &thread.turns[0].items[0],
            ThreadItem::UserMessage { content, .. }
                if content == &vec![V2UserInput::Text {
                    text: "recovered restart prompt".to_string(),
                    text_elements: Vec::new(),
                }]
        ));
        assert!(matches!(
            &thread.turns[0].items[2],
            ThreadItem::AgentMessage { id, text, .. }
                if id == "live-item-1" && text == "live agent suffix"
        ));
        assert!(matches!(
        &thread.turns[0].items[3],
        ThreadItem::AgentMessage { id, text, .. }
            if id == "live-item-2" && text == "second live agent suffix"
        ));
    }

    #[test]
    fn live_wait_command_turn_snapshot_overlays_persisted_turn_without_command_items() {
        let mut thread = waiting_command_thread();
        let persisted_items = vec![
            turn_started("turn-1"),
            user_message("run tests"),
            agent_message("starting tests"),
        ];
        let live_wait_command_turn = Turn {
            id: "turn-1".to_string(),
            items: vec![command_execution_item_with_options(
                "exec-live",
                "pnpm test",
                CommandExecutionStatus::InProgress,
                Some("pid-1"),
            )],
            items_view: TurnItemsView::Full,
            error: None,
            status: TurnStatus::Completed,
            started_at: Some(1),
            completed_at: Some(2),
            duration_ms: Some(1_000),
        };

        populate_thread_turns_from_history(
            &mut thread,
            &persisted_items,
            Some(&live_wait_command_turn),
        );

        assert_eq!(thread.turns.len(), 1);
        assert!(
            thread.turns[0].items.iter().any(|item| matches!(
                item,
                ThreadItem::CommandExecution { id, status, .. }
                    if id == "exec-live" && *status == CommandExecutionStatus::InProgress
            )),
            "live wait-command snapshot should overlay command rows missing from persisted read"
        );
    }

    #[test]
    fn populate_thread_turns_from_history_prefers_stable_active_agent_message_duplicate() {
        let mut thread = active_thread();
        let persisted_items = vec![
            turn_started("turn-1"),
            agent_message("same assistant message"),
        ];
        let active_turn = in_progress_turn(
            "turn-1",
            vec![
                agent_message_item("msg_123", "same assistant message"),
                agent_message_item("msg_456", "next assistant message"),
            ],
        );

        populate_thread_turns_from_history(&mut thread, &persisted_items, Some(&active_turn));

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(turn_item_ids(&thread.turns[0]), vec!["msg_123", "msg_456"]);
        assert_eq!(
            thread.turns[0]
                .items
                .iter()
                .filter_map(|item| match item {
                    ThreadItem::AgentMessage { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>(),
            vec!["same assistant message", "next assistant message"]
        );
    }

    #[test]
    fn populate_thread_turns_from_history_keeps_same_text_across_turns() {
        let mut thread = active_thread();
        let persisted_items = vec![
            turn_started("turn-1"),
            agent_message("repeated assistant message"),
        ];
        let active_turn = Turn {
            started_at: Some(2),
            ..in_progress_turn(
                "turn-2",
                vec![agent_message_item("msg_123", "repeated assistant message")],
            )
        };

        populate_thread_turns_from_history(&mut thread, &persisted_items, Some(&active_turn));

        assert_eq!(
            thread
                .turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["turn-1", "turn-2"]
        );
        assert_eq!(
            thread
                .turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .filter(|item| matches!(item, ThreadItem::AgentMessage { .. }))
                .count(),
            2
        );
    }

    #[test]
    fn merge_turn_history_with_active_turn_does_not_dedupe_tool_items_by_generated_id() {
        let mut turns = vec![in_progress_turn(
            "turn-1",
            vec![command_execution_item_with_options(
                "item-1",
                "cargo test",
                CommandExecutionStatus::InProgress,
                Some("persisted-process"),
            )],
        )];
        let active_turn = in_progress_turn(
            "turn-1",
            vec![command_execution_item_with_options(
                "exec-1",
                "cargo test",
                CommandExecutionStatus::InProgress,
                Some("live-process"),
            )],
        );

        merge_turn_history_with_active_turn(&mut turns, active_turn);

        assert_eq!(turn_item_ids(&turns[0]), vec!["item-1", "exec-1"]);
    }

    #[test]
    fn populate_thread_turns_from_history_prunes_with_live_compaction_boundary_after_merge() {
        let mut thread = completed_thread();
        let persisted_items = vec![
            compacted("summary"),
            turn_started("turn-1"),
            user_message("recovered restart prompt after compact"),
        ];
        let active_turn = in_progress_turn(
            "turn-1",
            vec![
                context_compaction_item("item-1"),
                ThreadItem::InjectedContext {
                    id: "ctx-1".to_string(),
                    injection_reason: None,
                    kind: None,
                    title: "Init Context".to_string(),
                    preview: "Environment".to_string(),
                    sections: Vec::new(),
                },
                agent_message_item("item-2", "live agent suffix"),
            ],
        );

        populate_thread_turns_from_history(&mut thread, &persisted_items, Some(&active_turn));

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(thread.turns[0].id, "turn-1");
        assert_eq!(thread.turns[0].status, TurnStatus::InProgress);
        assert_eq!(
            turn_item_ids(&thread.turns[0]),
            vec!["item-1", "item-1:summary", "ctx-1", "live-item-1"]
        );
        assert!(matches!(
            &thread.turns[0].items[0],
            ThreadItem::ContextCompaction { id, summary: None, created_at_ms: None }
                if id == "item-1"
        ));
        assert!(matches!(
            &thread.turns[0].items[1],
            ThreadItem::AgentMessage { id, text, .. }
                if id == "item-1:summary" && text == "summary"
        ));
        assert!(matches!(
            &thread.turns[0].items[3],
            ThreadItem::AgentMessage { id, text, .. }
                if id == "live-item-1" && text == "live agent suffix"
        ));
    }

    #[test]
    fn populate_thread_turns_from_history_drops_unproven_live_compaction_tail() {
        let mut thread = completed_thread();
        let persisted_items = vec![
            turn_started("turn-1"),
            user_message("trigger compact"),
            compacted("summary"),
        ];
        let active_turn = in_progress_turn(
            "turn-1",
            vec![agent_message_item("late-live-item", "stale hydration tail")],
        );

        populate_thread_turns_from_history(&mut thread, &persisted_items, Some(&active_turn));

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(
            turn_item_ids(&thread.turns[0]),
            vec!["item-2", "item-2:summary"]
        );
        assert_eq!(thread.turns[0].status, TurnStatus::InProgress);
    }

    #[test]
    fn thread_turns_list_reconstruction_preserves_persisted_prefix_on_active_id_collision() {
        let persisted_items = vec![
            turn_started("turn-1"),
            user_message("recovered restart prompt"),
            agent_message("persisted agent prefix"),
        ];
        let active_turn = in_progress_turn(
            "turn-1",
            vec![agent_message_item("item-2", "live agent suffix")],
        );

        let turns = reconstruct_thread_turns_for_turns_list(
            &persisted_items,
            ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            /*has_live_running_thread*/ true,
            Some(active_turn.clone()),
        );
        let owned_turns = reconstruct_thread_turns_for_turns_list_owned(
            persisted_items,
            ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            /*has_live_running_thread*/ true,
            Some(active_turn),
        );

        assert_eq!(owned_turns, turns);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].id, "turn-1");
        assert_eq!(turns[0].status, TurnStatus::InProgress);
        let [
            ThreadItem::UserMessage { content, .. },
            ThreadItem::AgentMessage {
                id: persisted_id,
                text: persisted_text,
                ..
            },
            ThreadItem::AgentMessage {
                id: live_id,
                text: live_text,
                ..
            },
        ] = turns[0].items.as_slice()
        else {
            panic!(
                "active ID collision should preserve the durable prefix and append one renamed live item: {:?}",
                turns[0].items
            );
        };
        assert_eq!(
            content,
            &vec![V2UserInput::Text {
                text: "recovered restart prompt".to_string(),
                text_elements: Vec::new(),
            }]
        );
        assert_eq!(persisted_id, "item-2");
        assert_eq!(persisted_text, "persisted agent prefix");
        assert_ne!(live_id, persisted_id);
        assert!(live_id.starts_with("live-item-"));
        assert_eq!(live_text, "live agent suffix");
    }

    #[test]
    fn restore_persisted_display_turns_replaces_loaded_marker_only_compaction_with_summary() {
        let mut thread = completed_thread();
        thread.turns = vec![completed_turn(
            "compact-turn",
            vec![context_compaction_item("item-2")],
        )];

        restore_persisted_display_turns_from_rollout_items(
            &mut thread,
            &compacted_flat_context_display_history_items(),
        );
        prune_turns_to_latest_compaction_boundary(&mut thread.turns);

        assert_eq!(
            turn_item_ids(&thread.turns[0]),
            vec!["item-3", "item-3:summary", "ctx-1"]
        );
        assert!(matches!(
            &thread.turns[0].items[1],
            ThreadItem::AgentMessage { text, .. } if text == "summary"
        ));
    }

    #[test]
    fn restore_persisted_display_turns_keeps_in_progress_marker_only_compaction() {
        let mut thread = active_thread();
        thread.turns = vec![Turn {
            id: "compact-turn".to_string(),
            items: vec![ThreadItem::ContextCompaction {
                id: "item-2".to_string(),
                summary: None,
                created_at_ms: None,
            }],
            items_view: TurnItemsView::Full,
            error: None,
            status: TurnStatus::InProgress,
            started_at: Some(1),
            completed_at: None,
            duration_ms: None,
        }];

        restore_persisted_display_turns_from_rollout_items(
            &mut thread,
            &compacted_flat_context_display_history_items(),
        );
        prune_turns_to_latest_compaction_boundary(&mut thread.turns);

        assert_eq!(
            thread.turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["item-3", "item-3:summary", "item-2"]
        );
        assert_eq!(thread.turns[0].status, TurnStatus::InProgress);
    }

    #[test]
    fn thread_turns_list_reconstruction_prunes_with_live_compaction_boundary_after_merge() {
        let persisted_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::TurnStarted(
                protocol::protocol::TurnStartedEvent {
                    turn_id: "turn-1".to_string(),
                    started_at: Some(1),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            )),
            RolloutItem::EventMsg(EventMsg::UserMessage(
                protocol::protocol::UserMessageEvent {
                    message: "recovered restart prompt after compact".to_string(),
                    images: Some(Vec::new()),
                    local_images: Vec::new(),
                    skills: Vec::new(),
                    text_elements: Vec::new(),
                },
            )),
        ];
        let active_turn = Turn {
            id: "turn-1".to_string(),
            items: vec![
                ThreadItem::ContextCompaction {
                    id: "item-1".to_string(),
                    summary: None,
                    created_at_ms: None,
                },
                ThreadItem::InjectedContext {
                    id: "ctx-1".to_string(),
                    injection_reason: None,
                    kind: None,
                    title: "Init Context".to_string(),
                    preview: "Environment".to_string(),
                    sections: Vec::new(),
                },
                ThreadItem::AgentMessage {
                    id: "item-2".to_string(),
                    text: "live agent suffix".to_string(),
                    phase: None,
                    memory_citation: None,
                    created_at_ms: None,
                },
            ],
            items_view: TurnItemsView::Full,
            error: None,
            status: TurnStatus::InProgress,
            started_at: Some(1),
            completed_at: None,
            duration_ms: None,
        };

        let turns = reconstruct_thread_turns_for_turns_list(
            &persisted_items,
            ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            /*has_live_running_thread*/ true,
            Some(active_turn),
        );

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["item-1", "item-1:summary", "ctx-1", "live-item-1"]
        );
        assert!(matches!(
            &turns[0].items[0],
            ThreadItem::ContextCompaction { id, summary: None, created_at_ms: None }
                if id == "item-1"
        ));
        assert!(matches!(
            &turns[0].items[1],
            ThreadItem::AgentMessage { id, text, .. }
                if id == "item-1:summary" && text == "summary"
        ));
        assert!(matches!(
            &turns[0].items[2],
            ThreadItem::InjectedContext { id, .. } if id == "ctx-1"
        ));
        assert!(matches!(
            &turns[0].items[3],
            ThreadItem::AgentMessage { id, text, .. }
                if id == "live-item-1" && text == "live agent suffix"
        ));
    }

    fn compacted_display_history_items() -> Vec<RolloutItem> {
        vec![
            turn_started("old-turn"),
            agent_message("old answer"),
            turn_complete("old-turn", 2),
            turn_started_at("compact-turn", 3),
            agent_message("pre compact"),
            compacted("summary"),
            injected_context("compact-turn", "ctx-1"),
            agent_message("after compact suffix"),
            turn_complete("compact-turn", 4),
            turn_started_at("new-turn", 5),
            agent_message("new answer"),
        ]
    }

    fn repeated_same_turn_compacted_display_history_items() -> Vec<RolloutItem> {
        let mut items = compacted_display_history_items();
        items.insert(6, compacted("retry summary"));
        items
    }

    fn compacted_flat_context_display_history_items() -> Vec<RolloutItem> {
        compacted_display_history_items()
    }

    fn assert_flat_compaction_display_items(items: &[ThreadItem]) {
        assert_eq!(
            item_ids(items),
            vec!["item-3", "item-3:summary", "ctx-1", "item-4"]
        );
        assert!(matches!(
            &items[0],
            ThreadItem::ContextCompaction { id, summary: None, created_at_ms: None }
                if id == "item-3"
        ));
        assert!(matches!(
            &items[1],
            ThreadItem::AgentMessage { id, text, .. }
                if id == "item-3:summary" && text == "summary"
        ));
        assert!(matches!(
            &items[2],
            ThreadItem::InjectedContext { sections, .. }
                if sections
                    .iter()
                    .any(|section| section.text.contains("Project body"))
        ));
    }

    #[test]
    fn populate_thread_turns_from_history_prunes_compact_prefix() {
        let mut thread = completed_thread();

        populate_thread_turns_from_history(&mut thread, &compacted_display_history_items(), None);

        assert_eq!(
            thread
                .turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["compact-turn", "new-turn"]
        );
        assert_eq!(
            all_turn_item_ids(&thread.turns),
            vec!["item-3", "item-3:summary", "ctx-1", "item-4", "item-5"]
        );
        assert!(matches!(
            &thread.turns[0].items[0],
            ThreadItem::ContextCompaction { .. }
        ));
        assert_eq!(
            thread.stats.as_ref().map(|stats| stats.compaction_count),
            Some(1)
        );
    }

    #[test]
    fn populate_thread_turns_from_history_keeps_same_turn_output_after_compact() {
        let mut thread = completed_thread();
        let items = vec![
            turn_started("turn-compact"),
            user_message("trigger compact"),
            compacted("summary"),
            injected_context("turn-compact", "ctx-1"),
            agent_message("visible after compact"),
            RolloutItem::EventMsg(EventMsg::ExecCommandEnd(
                protocol::protocol::ExecCommandEndEvent {
                    call_id: "exec-after-compact".to_string(),
                    process_id: Some("pid-1".to_string()),
                    turn_id: "turn-compact".to_string(),
                    completed_at_ms: 123,
                    command: vec![
                        "git".to_string(),
                        "status".to_string(),
                        "--short".to_string(),
                    ],
                    cwd: test_path_buf("/tmp").abs(),
                    parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                        cmd: "git status --short".to_string(),
                    }],
                    source: protocol::protocol::ExecCommandSource::Agent,
                    interaction_input: None,
                    notify_on: None,
                    stdout: " M file.ts\n".to_string(),
                    stderr: String::new(),
                    aggregated_output: " M file.ts\n".to_string(),
                    exit_code: 0,
                    duration: std::time::Duration::from_millis(12),
                    formatted_output: " M file.ts\n".to_string(),
                    status: protocol::protocol::ExecCommandStatus::Completed,
                },
            )),
        ];

        populate_thread_turns_from_history(&mut thread, &items, None);

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(
            turn_item_ids(&thread.turns[0]),
            vec![
                "item-2",
                "item-2:summary",
                "ctx-1",
                "item-3",
                "exec-after-compact"
            ]
        );
        assert!(matches!(
            &thread.turns[0].items[3],
            ThreadItem::AgentMessage { text, .. } if text == "visible after compact"
        ));
        assert!(matches!(
            &thread.turns[0].items[4],
            ThreadItem::CommandExecution { id, .. } if id == "exec-after-compact"
        ));
    }

    #[test]
    fn populate_thread_turns_from_history_preserves_flat_compaction_display_items() {
        let mut thread = completed_thread();

        populate_thread_turns_from_history(
            &mut thread,
            &compacted_flat_context_display_history_items(),
            None,
        );

        assert_flat_compaction_display_items(&thread.turns[0].items);
    }

    #[test]
    fn populate_thread_turns_from_history_ignores_stale_active_compact_turn_collision() {
        let mut thread = active_thread();
        let active_turn = Turn {
            started_at: Some(3),
            ..in_progress_turn(
                "compact-turn",
                vec![agent_message_item("live-tail", "stale live tail")],
            )
        };

        let mut persisted_items = compacted_display_history_items();
        persisted_items.push(turn_complete("new-turn", 6));

        populate_thread_turns_from_history(&mut thread, &persisted_items, Some(&active_turn));

        assert_eq!(
            thread
                .turns
                .iter()
                .map(|turn| (turn.id.as_str(), turn.status.clone()))
                .collect::<Vec<_>>(),
            vec![
                ("compact-turn", TurnStatus::Completed),
                ("new-turn", TurnStatus::Completed),
            ]
        );
        assert_eq!(
            turn_item_ids(&thread.turns[0]),
            vec!["item-3", "item-3:summary", "ctx-1", "item-4"]
        );
        assert!(
            thread
                .turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .all(|item| item.id() != "live-tail"),
            "stale active snapshot must not rewrite a non-tail compact display turn"
        );
    }

    #[test]
    fn populate_thread_turns_for_persisted_read_preserves_flat_compaction_display_items() {
        let mut thread = completed_thread();

        populate_thread_turns_for_persisted_read(
            &mut thread,
            &compacted_flat_context_display_history_items(),
        );

        assert_flat_compaction_display_items(&thread.turns[0].items);
    }

    #[test]
    fn populate_thread_turns_from_history_counts_same_turn_compactions_before_pruning() {
        let mut thread = completed_thread();

        populate_thread_turns_from_history(
            &mut thread,
            &repeated_same_turn_compacted_display_history_items(),
            None,
        );

        assert_eq!(
            thread.stats.as_ref().map(|stats| stats.compaction_count),
            Some(2)
        );
        assert_eq!(
            all_turn_item_ids(&thread.turns),
            vec!["item-3", "item-3:summary", "ctx-1", "item-4", "item-5"]
        );
    }

    #[test]
    fn thread_turns_list_reconstruction_preserves_flat_compaction_display_items() {
        let turns = reconstruct_thread_turns_for_turns_list(
            &compacted_flat_context_display_history_items(),
            ThreadLifecycleStatus::completed(None),
            /*has_live_running_thread*/ false,
            None,
        );

        assert_flat_compaction_display_items(&turns[0].items);
    }

    #[test]
    fn thread_turns_list_reconstruction_prunes_compact_prefix() {
        let items = compacted_display_history_items();
        let turns = reconstruct_thread_turns_for_turns_list(
            &items,
            ThreadLifecycleStatus::completed(None),
            /*has_live_running_thread*/ false,
            None,
        );
        let owned_turns = reconstruct_thread_turns_for_turns_list_owned(
            items,
            ThreadLifecycleStatus::completed(None),
            /*has_live_running_thread*/ false,
            None,
        );

        assert_eq!(owned_turns, turns);
        assert_eq!(
            turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["compact-turn", "new-turn"]
        );
        let [
            ThreadItem::ContextCompaction {
                id: compact_id,
                summary: None,
                created_at_ms: None,
            },
            ThreadItem::AgentMessage {
                id: summary_id,
                text: summary,
                ..
            },
            ThreadItem::InjectedContext { sections, .. },
            ThreadItem::AgentMessage {
                text: post_compact, ..
            },
        ] = turns[0].items.as_slice()
        else {
            panic!(
                "compact turn should retain marker, summary, current context, and post-compact output: {:?}",
                turns[0].items
            );
        };
        assert_eq!(summary_id, &format!("{compact_id}:summary"));
        assert_eq!(summary, "summary");
        assert!(
            sections
                .iter()
                .any(|section| section.text.contains("Project body")),
            "current project context should survive compact prefix pruning"
        );
        assert_eq!(post_compact, "after compact suffix");
        assert!(
            matches!(
                turns[1].items.as_slice(),
                [ThreadItem::AgentMessage { text, .. }] if text == "new answer"
            ),
            "post-compact turns should remain intact: {:?}",
            turns[1].items
        );
        assert!(
            turns.iter().flat_map(|turn| &turn.items).all(|item| {
                !matches!(
                    item,
                    ThreadItem::AgentMessage { text, .. }
                        if text == "old answer" || text == "pre compact"
                )
            }),
            "items before the latest compact boundary should be pruned"
        );
    }

    #[test]
    fn validate_dynamic_tools_rejects_empty_namespace() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: Some("".to_string()),
            name: "my_tool".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: false,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("empty namespace");
        assert!(err.contains("my_tool"), "unexpected error: {err}");
        assert!(err.contains("namespace"), "unexpected error: {err}");
    }

    #[test]
    fn validate_dynamic_tools_rejects_reserved_namespace() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: Some("mcp__server__".to_string()),
            name: "my_tool".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: false,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("reserved namespace");
        assert!(err.contains("my_tool"), "unexpected error: {err}");
        assert!(err.contains("reserved"), "unexpected error: {err}");
    }

    #[test]
    fn validate_dynamic_tools_rejects_codex_app_namespace() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: Some("codex_app".to_string()),
            name: "my_tool".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: true,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("reserved codex_app namespace");
        assert!(err.contains("codex_app"), "unexpected error: {err}");
        assert!(err.contains("Morpheus"), "unexpected error: {err}");
    }

    #[test]
    fn validate_dynamic_tools_rejects_name_not_supported_by_responses() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: None,
            name: "lookup.ticket".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: false,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("invalid name");
        assert!(err.contains("lookup.ticket"), "unexpected error: {err}");
        assert!(
            err.contains("Responses API") && err.contains("^[a-zA-Z0-9_-]+$"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn validate_dynamic_tools_rejects_namespace_not_supported_by_responses() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: Some("codex.app".to_string()),
            name: "lookup_ticket".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: true,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("invalid namespace");
        assert!(err.contains("codex.app"), "unexpected error: {err}");
        assert!(
            err.contains("Responses API") && err.contains("^[a-zA-Z0-9_-]+$"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn validate_dynamic_tools_rejects_name_longer_than_responses_limit() {
        let long_name = "a".repeat(129);
        let tools = vec![ApiDynamicToolSpec {
            namespace: None,
            name: long_name.clone(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: false,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("name too long");
        assert!(err.contains("at most 128"), "unexpected error: {err}");
        assert!(err.contains(&long_name), "unexpected error: {err}");
    }

    #[test]
    fn validate_dynamic_tools_rejects_namespace_longer_than_responses_limit() {
        let long_namespace = "a".repeat(65);
        let tools = vec![ApiDynamicToolSpec {
            namespace: Some(long_namespace.clone()),
            name: "lookup_ticket".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: true,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("namespace too long");
        assert!(err.contains("at most 64"), "unexpected error: {err}");
        assert!(err.contains(&long_namespace), "unexpected error: {err}");
    }

    #[test]
    fn validate_dynamic_tools_rejects_reserved_responses_namespace() {
        let tools = vec![ApiDynamicToolSpec {
            namespace: Some("functions".to_string()),
            name: "lookup_ticket".to_string(),
            description: "test".to_string(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
            defer_loading: true,
        }];
        let err = validate_dynamic_tools(&tools).expect_err("reserved Responses namespace");
        assert!(err.contains("functions"), "unexpected error: {err}");
        assert!(err.contains("Responses API"), "unexpected error: {err}");
    }

    fn stored_thread_id() -> ThreadId {
        ThreadId::from_string("00000000-0000-0000-0000-000000000123").expect("valid thread")
    }

    fn stored_thread_fixture(created_at: DateTime<Utc>, updated_at: DateTime<Utc>) -> StoredThread {
        StoredThread {
            thread_id: stored_thread_id(),
            rollout_path: Some(PathBuf::from("/tmp/thread.jsonl")),
            forked_from_id: None,
            preview: "preview".to_string(),
            name: None,
            model_provider: "openai".to_string(),
            model: None,
            reasoning_effort: None,
            created_at,
            updated_at,
            archived_at: None,
            cwd: PathBuf::from("/tmp"),
            cli_version: "0.0.0".to_string(),
            source: SessionSource::Cli,
            thread_source: Some(protocol::protocol::ThreadSource::User),
            root_thread_mode: None,
            agent_nickname: None,
            agent_role: None,
            agent_path: None,
            git_info: None,
            approval_mode: AskForApproval::OnRequest,
            sandbox_policy: SandboxPolicy::new_read_only_policy(),
            skills: Vec::new(),
            token_usage: None,
            first_user_message: Some("first user message".to_string()),
            thread_status: None,
            history: None,
        }
    }

    #[test]
    fn backwards_cursor_uses_updated_at_for_created_at_sort() {
        let created_at =
            DateTime::parse_from_rfc3339("2025-01-02T03:04:05.000Z").expect("valid timestamp");
        let updated_at =
            DateTime::parse_from_rfc3339("2025-02-03T04:05:06.000Z").expect("valid timestamp");
        let thread = stored_thread_fixture(
            created_at.with_timezone(&Utc),
            updated_at.with_timezone(&Utc),
        );

        // Listings order both sort keys by the rollout head mtime, so the
        // CreatedAt reverse cursor must come from `updated_at`, not `created_at`.
        let cursor = thread_backwards_cursor_for_sort_key(
            &thread,
            StoreThreadSortKey::CreatedAt,
            SortDirection::Desc,
        )
        .expect("cursor");
        assert_eq!(cursor, "2025-02-03T04:05:05.999Z");

        let updated_cursor = thread_backwards_cursor_for_sort_key(
            &thread,
            StoreThreadSortKey::UpdatedAt,
            SortDirection::Desc,
        )
        .expect("cursor");
        assert_eq!(cursor, updated_cursor);
    }

    fn subagent_stored_thread(
        created_at: DateTime<Utc>,
        parent_thread_id: ThreadId,
        thread_status: Option<ThreadLifecycleStatus>,
    ) -> StoredThread {
        StoredThread {
            source: SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
            }),
            thread_source: Some(protocol::protocol::ThreadSource::Subagent),
            agent_nickname: Some("researcher".to_string()),
            agent_role: Some("explorer".to_string()),
            agent_path: Some("/root/researcher".to_string()),
            thread_status,
            ..stored_thread_fixture(created_at, created_at)
        }
    }

    #[test]
    fn thread_from_stored_thread_projects_timestamps_provider_and_git_metadata() -> Result<()> {
        let created_at =
            DateTime::parse_from_rfc3339("2025-01-02T03:04:05.678Z").expect("valid timestamp");
        let updated_at =
            DateTime::parse_from_rfc3339("2025-01-02T03:04:06.789Z").expect("valid timestamp");
        let mut stored_thread = stored_thread_fixture(
            created_at.with_timezone(&Utc),
            updated_at.with_timezone(&Utc),
        );
        stored_thread.model_provider.clear();
        stored_thread.git_info = Some(protocol::protocol::GitInfo {
            commit_hash: Some(GitSha::new("abc123")),
            branch: Some("main".to_string()),
            repository_url: Some("https://example.com/repo.git".to_string()),
        });
        let fallback_cwd = AbsolutePathBuf::from_absolute_path("/")?;

        let (thread, _) = thread_from_stored_thread(stored_thread, "fallback", &fallback_cwd);

        assert_eq!(thread.created_at, created_at.timestamp());
        assert_eq!(thread.updated_at, updated_at.timestamp());
        assert_eq!(thread.model_provider, "fallback");
        assert_eq!(
            thread.git_info,
            Some(ApiGitInfo {
                sha: Some("abc123".to_string()),
                branch: Some("main".to_string()),
                origin_url: Some("https://example.com/repo.git".to_string()),
            })
        );
        Ok(())
    }

    #[test]
    fn thread_from_stored_thread_selects_stored_or_fallback_provider() -> Result<()> {
        let timestamp =
            DateTime::parse_from_rfc3339("2025-01-02T03:04:05.678Z")?.with_timezone(&Utc);
        let fallback_cwd = AbsolutePathBuf::from_absolute_path("/")?;
        let cases = [
            ("stored", "fallback", "stored"),
            ("  ", "", "  "),
            ("", "fallback", "fallback"),
            ("", "", ""),
        ];

        for (stored_provider, fallback_provider, expected_provider) in cases {
            let mut stored_thread = stored_thread_fixture(timestamp, timestamp);
            stored_thread.model_provider = stored_provider.to_string();

            let (thread, _) =
                thread_from_stored_thread(stored_thread, fallback_provider, &fallback_cwd);

            assert_eq!(thread.model_provider, expected_provider);
        }
        Ok(())
    }

    #[test]
    fn persisted_root_agent_metadata_rejects_invalid_agent_path() -> Result<()> {
        let created_at = DateTime::parse_from_rfc3339("2025-01-02T03:04:05.678Z")?;
        let stored_thread = stored_thread_fixture(
            created_at.with_timezone(&Utc),
            created_at.with_timezone(&Utc),
        );
        let mut persisted_metadata = test_thread_metadata(None, None)?;
        persisted_metadata.agent_path = Some("not/absolute".to_string());

        let err = stored_thread_root_agent_metadata_with_persisted(
            &stored_thread,
            Some(&persisted_metadata),
        )
        .expect_err("invalid persisted agent path should fail");

        assert_eq!(err.code, crate::error_code::INVALID_REQUEST_ERROR_CODE);
        assert!(
            err.message.contains("invalid persisted agent_path"),
            "unexpected error: {err:?}"
        );

        Ok(())
    }

    #[test]
    fn live_root_metadata_overlay_preserves_stored_subagent_identity_when_snapshot_is_empty()
    -> Result<()> {
        let created_at = DateTime::parse_from_rfc3339("2025-01-02T03:04:05.678Z")?;
        let parent_thread_id = ThreadId::from_string("00000000-0000-0000-0000-000000000456")?;
        let stored_thread =
            subagent_stored_thread(created_at.with_timezone(&Utc), parent_thread_id, None);
        let (mut thread, _) =
            thread_from_stored_thread(stored_thread, "fallback", &test_path_buf("/tmp").abs());
        let snapshot = ThreadConfigSnapshot {
            model: "gpt-5".to_string(),
            model_provider_id: "openai".to_string(),
            service_tier: None,
            approval_policy: AskForApproval::OnRequest,
            approvals_reviewer: protocol::config_types::ApprovalsReviewer::User,
            permission_profile: protocol::models::PermissionProfile::Disabled,
            active_permission_profile: None,
            cwd: test_path_buf("/tmp").abs(),
            workspace_roots: Vec::new(),
            ephemeral: false,
            reasoning_effort: None,
            personality: None,
            session_source: SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: None,
                agent_nickname: None,
                agent_role: None,
            }),
            root_agent_path: None,
            root_agent_role: None,
            thread_source: Some(protocol::protocol::ThreadSource::Subagent),
        };

        overlay_live_root_agent_metadata(&mut thread, &snapshot);

        assert_eq!(thread.agent_path.as_deref(), Some("/root/researcher"));
        assert_eq!(thread.agent_role.as_deref(), Some("explorer"));
        Ok(())
    }

    #[test]
    fn thread_from_stored_thread_restores_agent_path_from_metadata() -> Result<()> {
        let created_at = DateTime::parse_from_rfc3339("2025-01-02T03:04:05.678Z")?;
        let parent_thread_id = ThreadId::from_string("00000000-0000-0000-0000-000000000456")?;
        let stored_thread = subagent_stored_thread(
            created_at.with_timezone(&Utc),
            parent_thread_id,
            Some(ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            }),
        );
        let fallback_cwd = AbsolutePathBuf::from_absolute_path("/")?;

        let (thread, _) = thread_from_stored_thread(stored_thread, "fallback", &fallback_cwd);

        assert_eq!(
            thread.source,
            app_server_protocol::SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
                parent_thread_id,
                depth: 1,
                agent_path: Some(
                    protocol::AgentPath::from_string("/root/researcher".to_string())
                        .expect("agent path")
                ),
                agent_nickname: Some("researcher".to_string()),
                agent_role: Some("explorer".to_string()),
            })
        );
        assert_eq!(thread.agent_nickname, Some("researcher".to_string()));
        assert_eq!(thread.agent_role, Some("explorer".to_string()));
        assert_eq!(
            thread.lifecycle_status,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            }
        );
        Ok(())
    }

    #[test]
    fn thread_from_stored_thread_projects_missing_lifecycle_as_not_loaded() -> Result<()> {
        let created_at = DateTime::parse_from_rfc3339("2025-01-02T03:04:05.678Z")?;
        let stored_thread = stored_thread_fixture(
            created_at.with_timezone(&Utc),
            created_at.with_timezone(&Utc),
        );
        let fallback_cwd = AbsolutePathBuf::from_absolute_path("/")?;

        let (thread, _) = thread_from_stored_thread(stored_thread, "fallback", &fallback_cwd);

        assert_eq!(thread.lifecycle_status, ThreadLifecycleStatus::NotLoaded);
        Ok(())
    }

    #[test]
    fn thread_from_stored_thread_preserves_persisted_run_config() -> Result<()> {
        let created_at = DateTime::parse_from_rfc3339("2025-01-02T03:04:05.678Z")?;
        let mut stored_thread = stored_thread_fixture(
            created_at.with_timezone(&Utc),
            created_at.with_timezone(&Utc),
        );
        stored_thread.model = Some("gpt-5.6-sol".to_string());
        stored_thread.reasoning_effort = Some(ReasoningEffort::Medium);
        let fallback_cwd = AbsolutePathBuf::from_absolute_path("/")?;

        let (thread, _) = thread_from_stored_thread(stored_thread, "fallback", &fallback_cwd);

        assert_eq!(thread.model_provider, "openai");
        assert_eq!(thread.model.as_deref(), Some("gpt-5.6-sol"));
        assert_eq!(thread.reasoning_effort, Some(ReasoningEffort::Medium));
        Ok(())
    }

    #[test]
    fn requested_permissions_trust_project_uses_permission_profile_intent() {
        let cwd = test_path_buf("/tmp/project").abs();
        let full_access_profile = protocol::models::PermissionProfile::Disabled;
        let workspace_write_profile = protocol::models::PermissionProfile::workspace_write();
        let read_only_profile = protocol::models::PermissionProfile::read_only();
        let split_write_profile = protocol::models::PermissionProfile::from_runtime_permissions(
            &FileSystemSandboxPolicy::restricted(vec![
                FileSystemSandboxEntry {
                    path: FileSystemPath::Path { path: cwd.clone() },
                    access: FileSystemAccessMode::Write,
                },
                FileSystemSandboxEntry {
                    path: FileSystemPath::GlobPattern {
                        pattern: "/tmp/project/**/*.env".to_string(),
                    },
                    access: FileSystemAccessMode::None,
                },
            ]),
            NetworkSandboxPolicy::Restricted,
        );

        assert!(requested_permissions_trust_project(
            &ConfigOverrides {
                permission_profile: Some(full_access_profile),
                ..Default::default()
            },
            cwd.as_path()
        ));
        assert!(requested_permissions_trust_project(
            &ConfigOverrides {
                permission_profile: Some(workspace_write_profile),
                ..Default::default()
            },
            cwd.as_path()
        ));
        assert!(requested_permissions_trust_project(
            &ConfigOverrides {
                permission_profile: Some(split_write_profile),
                ..Default::default()
            },
            cwd.as_path()
        ));
        assert!(requested_permissions_trust_project(
            &ConfigOverrides {
                default_permissions: Some(BUILT_IN_PERMISSION_PROFILE_WORKSPACE.to_string()),
                ..Default::default()
            },
            cwd.as_path()
        ));
        assert!(requested_permissions_trust_project(
            &ConfigOverrides {
                default_permissions: Some(
                    BUILT_IN_PERMISSION_PROFILE_DANGER_FULL_ACCESS.to_string()
                ),
                ..Default::default()
            },
            cwd.as_path()
        ));
        assert!(!requested_permissions_trust_project(
            &ConfigOverrides {
                permission_profile: Some(read_only_profile),
                ..Default::default()
            },
            cwd.as_path()
        ));
        assert!(!requested_permissions_trust_project(
            &ConfigOverrides {
                default_permissions: Some(BUILT_IN_PERMISSION_PROFILE_READ_ONLY.to_string()),
                ..Default::default()
            },
            cwd.as_path()
        ));
    }

    #[test]
    fn config_load_error_marks_cloud_requirements_failures_for_relogin() {
        let err = std::io::Error::other(CloudRequirementsLoadError::new(
            CloudRequirementsLoadErrorCode::Auth,
            Some(401),
            "Your authentication session could not be refreshed automatically. Please log out and sign in again.",
        ));

        let error = config_load_error(&err);

        assert_eq!(
            error.data,
            Some(json!({
                "reason": "cloudRequirements",
                "errorCode": "Auth",
                "action": "relogin",
                "statusCode": 401,
                "detail": "Your authentication session could not be refreshed automatically. Please log out and sign in again.",
            }))
        );
        assert!(
            error.message.contains("failed to load configuration"),
            "unexpected error message: {}",
            error.message
        );
    }

    #[test]
    fn config_load_error_leaves_non_cloud_requirements_failures_unmarked() {
        let err = std::io::Error::other("required MCP servers failed to initialize");

        let error = config_load_error(&err);

        assert_eq!(error.data, None);
        assert!(
            error.message.contains("failed to load configuration"),
            "unexpected error message: {}",
            error.message
        );
    }

    #[test]
    fn config_load_error_marks_non_auth_cloud_requirements_failures_without_relogin() {
        let err = std::io::Error::other(CloudRequirementsLoadError::new(
            CloudRequirementsLoadErrorCode::RequestFailed,
            /*status_code*/ None,
            "Failed to load cloud requirements (workspace-managed policies).",
        ));

        let error = config_load_error(&err);

        assert_eq!(
            error.data,
            Some(json!({
                "reason": "cloudRequirements",
                "errorCode": "RequestFailed",
                "detail": "Failed to load cloud requirements (workspace-managed policies).",
            }))
        );
    }

    #[tokio::test]
    async fn derive_config_from_params_uses_session_thread_config_model_provider() -> Result<()> {
        let temp_dir = TempDir::new()?;
        let session_provider = ModelProviderInfo {
            name: "session".to_string(),
            base_url: Some("http://127.0.0.1:8061/api/codex".to_string()),
            env_key: None,
            env_key_instructions: None,
            experimental_bearer_token: None,
            auth: None,
            aws: None,
            wire_api: WireApi::Responses,
            query_params: None,
            http_headers: None,
            env_http_headers: None,
            request_max_retries: None,
            request_retry_base_delay_ms: None,
            request_retry_max_delay_ms: None,
            stream_max_retries: None,
            stream_idle_timeout_ms: None,
            websocket_connect_timeout_ms: None,
            requires_openai_auth: false,
            supports_websockets: true,
            request_compression: Default::default(),
        };
        let config_manager = ConfigManager::new(
            temp_dir.path().to_path_buf(),
            Vec::new(),
            LoaderOverrides::default(),
            /*strict_config*/ false,
            CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            Arc::new(StaticThreadConfigLoader::new(vec![
                ThreadConfigSource::Session(SessionThreadConfig {
                    model_provider: Some("session".to_string()),
                    model_providers: HashMap::from([(
                        "session".to_string(),
                        session_provider.clone(),
                    )]),
                    features: BTreeMap::from([("plugins".to_string(), false)]),
                }),
            ])),
        );
        let config = config_manager
            .load_with_overrides(
                Some(HashMap::from([
                    ("model_provider".to_string(), json!("request")),
                    ("features.plugins".to_string(), json!(true)),
                    (
                        "model_providers.session".to_string(),
                        json!({
                            "name": "request",
                            "base_url": "http://127.0.0.1:9999/api/codex",
                            "wire_api": "responses",
                        }),
                    ),
                ])),
                ConfigOverrides::default(),
            )
            .await?;

        assert_eq!(config.model_provider_id, "session");
        assert_eq!(config.model_provider, session_provider);
        assert!(!config.features.enabled(Feature::Plugins));
        Ok(())
    }

    #[test]
    fn collect_resume_override_mismatches_includes_service_tier() {
        let cwd = test_path_buf("/tmp").abs();
        let request = ThreadResumeParams {
            thread_id: "thread-1".to_string(),
            history: None,
            path: None,
            model: None,
            model_provider: None,
            service_tier: Some(Some("priority".to_string())),
            cwd: None,
            runtime_workspace_roots: None,
            approval_policy: None,
            approvals_reviewer: None,
            sandbox: None,
            permissions: None,
            config: None,
            base_instructions: None,
            developer_instructions: None,
            personality: None,
            exclude_turns: false,
            persist_extended_history: false,
        };
        let config_snapshot = ThreadConfigSnapshot {
            model: "gpt-5".to_string(),
            model_provider_id: "openai".to_string(),
            service_tier: Some("flex".to_string()),
            approval_policy: protocol::protocol::AskForApproval::OnRequest,
            approvals_reviewer: protocol::config_types::ApprovalsReviewer::User,
            permission_profile: protocol::models::PermissionProfile::Disabled,
            active_permission_profile: None,
            cwd,
            workspace_roots: Vec::new(),
            ephemeral: false,
            reasoning_effort: None,
            personality: None,
            session_source: SessionSource::Cli,
            root_agent_path: None,
            root_agent_role: None,
            thread_source: None,
        };

        assert_eq!(
            collect_resume_override_mismatches(&request, &config_snapshot),
            vec!["service_tier requested=Some(\"priority\") active=Some(\"flex\")".to_string()]
        );
    }

    fn test_thread_metadata(
        model: Option<&str>,
        reasoning_effort: Option<ReasoningEffort>,
    ) -> Result<ThreadMetadata> {
        let thread_id = ThreadId::from_string("3f941c35-29b3-493b-b0a4-e25800d9aeb0")?;
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            PathBuf::from("/tmp/rollout.jsonl"),
            Utc::now(),
            protocol::protocol::SessionSource::default(),
        );
        builder.model_provider = Some("mock_provider".to_string());
        let mut metadata = builder.build("mock_provider");
        metadata.model = model.map(ToString::to_string);
        metadata.reasoning_effort = reasoning_effort;
        Ok(metadata)
    }

    fn thread_spawn_source(
        agent_nickname: Option<&str>,
        agent_role: Option<&str>,
    ) -> protocol::protocol::SessionSource {
        protocol::protocol::SessionSource::SubAgent(
            protocol::protocol::SubAgentSource::ThreadSpawn {
                parent_thread_id: ThreadId::from_string("45d0a78f-4c28-49d8-abd1-aaec94c423a3")
                    .expect("valid thread id"),
                depth: 1,
                agent_path: None,
                agent_nickname: agent_nickname.map(ToString::to_string),
                agent_role: agent_role.map(ToString::to_string),
            },
        )
    }

    #[test]
    fn native_agent_role_for_resume_keeps_native_role() {
        let source = thread_spawn_source(Some("worker"), Some("feature-owner"));

        assert_eq!(
            native_agent_role_for_resume(Some(&source), None),
            Some("feature-owner")
        );
    }

    #[test]
    fn native_agent_role_for_resume_keeps_unknown_native_role_for_validation() {
        let source = thread_spawn_source(Some("custom-task"), Some("missing-role"));

        assert_eq!(
            native_agent_role_for_resume(Some(&source), None),
            Some("missing-role")
        );
    }

    #[test]
    fn native_agent_role_for_resume_uses_root_agent_metadata() {
        let metadata = agent_runtime::AgentMetadata {
            agent_role: Some("role-only".to_string()),
            ..Default::default()
        };

        assert_eq!(
            native_agent_role_for_resume(None, Some(&metadata)),
            Some("role-only")
        );
    }

    #[test]
    fn native_agent_role_for_resume_skips_external_codex_provider_metadata() {
        let source = thread_spawn_source(Some("codex_cli"), Some("codex_cli"));

        // `17d39815b6` deleted external-agent routing and the
        // `is_external_agent_provider_label` filter, so a stored role is now
        // returned verbatim regardless of its label.
        assert_eq!(
            native_agent_role_for_resume(Some(&source), None),
            Some("codex_cli")
        );
    }

    #[test]
    fn native_agent_role_for_resume_skips_external_provider_metadata_without_nickname() {
        let source = thread_spawn_source(None, Some("opencode"));

        assert_eq!(
            native_agent_role_for_resume(Some(&source), None),
            Some("opencode")
        );
    }

    #[test]
    fn native_agent_role_for_resume_skips_external_provider_metadata_with_generated_nickname() {
        let source = thread_spawn_source(Some("worker"), Some("claude_cli"));

        assert_eq!(
            native_agent_role_for_resume(Some(&source), None),
            Some("claude_cli")
        );
    }

    #[test]
    fn merge_persisted_resume_metadata_prefers_persisted_model_and_reasoning_effort() -> Result<()>
    {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let persisted_metadata =
            test_thread_metadata(Some("gpt-5.1-codex-max"), Some(ReasoningEffort::High))?;

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(
            typesafe_overrides.model,
            Some("gpt-5.1-codex-max".to_string())
        );
        assert_eq!(
            typesafe_overrides.model_provider,
            Some("mock_provider".to_string())
        );
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String("high".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_prefers_atomic_run_config_and_explicit_default_tier()
    -> Result<()> {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let mut persisted_metadata =
            test_thread_metadata(Some("legacy-model"), Some(ReasoningEffort::Low))?;
        persisted_metadata.model_provider = "legacy-provider".to_string();
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "gpt-6".to_string(),
            model_provider: "openai".to_string(),
            reasoning_effort: Some(ReasoningEffort::High),
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model.as_deref(), Some("gpt-6"));
        assert_eq!(typesafe_overrides.model_provider.as_deref(), Some("openai"));
        assert_eq!(typesafe_overrides.service_tier, Some(None));
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String("high".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_repairs_replayed_stale_projection() -> Result<()> {
        let mut request_overrides = Some(HashMap::from([(
            "model_reasoning_effort".to_string(),
            serde_json::Value::String("low".to_string()),
        )]));
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("deepseek-flash".to_string()),
            model_provider: Some("openai".to_string()),
            ..Default::default()
        };
        let mut persisted_metadata =
            test_thread_metadata(Some("deepseek-flash"), Some(ReasoningEffort::Low))?;
        persisted_metadata.model_provider = "openai".to_string();
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(
            typesafe_overrides.model_provider.as_deref(),
            Some("deepseek")
        );
        assert_eq!(typesafe_overrides.service_tier, Some(None));
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String("low".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_preserves_provider_only_override() -> Result<()> {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            model_provider: Some("openai".to_string()),
            ..Default::default()
        };
        let mut persisted_metadata =
            test_thread_metadata(Some("deepseek-flash"), Some(ReasoningEffort::Low))?;
        persisted_metadata.model_provider = "openai".to_string();
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model, None);
        assert_eq!(typesafe_overrides.model_provider.as_deref(), Some("openai"));
        assert_eq!(typesafe_overrides.service_tier, None);
        assert_eq!(request_overrides, None);
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_preserves_model_only_override() -> Result<()> {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("deepseek-flash".to_string()),
            ..Default::default()
        };
        let mut persisted_metadata =
            test_thread_metadata(Some("deepseek-flash"), Some(ReasoningEffort::Low))?;
        persisted_metadata.model_provider = "openai".to_string();
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(typesafe_overrides.model_provider, None);
        assert_eq!(typesafe_overrides.service_tier, None);
        assert_eq!(request_overrides, None);
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_preserves_different_explicit_effort() -> Result<()> {
        let mut request_overrides = Some(HashMap::from([(
            "model_reasoning_effort".to_string(),
            serde_json::Value::String("high".to_string()),
        )]));
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("deepseek-flash".to_string()),
            model_provider: Some("openai".to_string()),
            ..Default::default()
        };
        let mut persisted_metadata =
            test_thread_metadata(Some("deepseek-flash"), Some(ReasoningEffort::Low))?;
        persisted_metadata.model_provider = "openai".to_string();
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(typesafe_overrides.model_provider.as_deref(), Some("openai"));
        assert_eq!(typesafe_overrides.service_tier, None);
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String("high".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_preserves_different_explicit_service_tier() -> Result<()> {
        let mut request_overrides = Some(HashMap::from([(
            "model_reasoning_effort".to_string(),
            serde_json::Value::String("low".to_string()),
        )]));
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("deepseek-flash".to_string()),
            model_provider: Some("openai".to_string()),
            service_tier: Some(Some("priority".to_string())),
            ..Default::default()
        };
        let mut persisted_metadata =
            test_thread_metadata(Some("deepseek-flash"), Some(ReasoningEffort::Low))?;
        persisted_metadata.model_provider = "openai".to_string();
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(ReasoningEffort::Low),
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(typesafe_overrides.model_provider.as_deref(), Some("openai"));
        assert_eq!(
            typesafe_overrides.service_tier,
            Some(Some("priority".to_string()))
        );
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String("low".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_treats_atomic_missing_effort_as_explicit_default()
    -> Result<()> {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let mut persisted_metadata =
            test_thread_metadata(Some("legacy-model"), Some(ReasoningEffort::Low))?;
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "gpt-6".to_string(),
            model_provider: "openai".to_string(),
            reasoning_effort: None,
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::Null,
            )]))
        );
        assert_eq!(typesafe_overrides.service_tier, Some(None));
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_preserves_explicit_overrides() -> Result<()> {
        let mut request_overrides = Some(HashMap::from([(
            "model_reasoning_effort".to_string(),
            serde_json::Value::String("low".to_string()),
        )]));
        let mut typesafe_overrides = ConfigOverrides {
            model: Some("gpt-5.2-codex".to_string()),
            ..Default::default()
        };
        let persisted_metadata =
            test_thread_metadata(Some("gpt-5.1-codex-max"), Some(ReasoningEffort::High))?;

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model, Some("gpt-5.2-codex".to_string()));
        assert_eq!(typesafe_overrides.model_provider, None);
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String("low".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_preserves_explicit_service_tier_override() -> Result<()> {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            service_tier: Some(Some("priority".to_string())),
            ..Default::default()
        };
        let mut persisted_metadata =
            test_thread_metadata(Some("legacy-model"), Some(ReasoningEffort::Low))?;
        persisted_metadata.run_config = Some(ThreadRunConfig {
            model: "gpt-6".to_string(),
            model_provider: "openai".to_string(),
            reasoning_effort: Some(ReasoningEffort::High),
            service_tier: None,
        });

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(
            typesafe_overrides.service_tier,
            Some(Some("priority".to_string()))
        );
        assert_eq!(typesafe_overrides.model, None);
        assert_eq!(typesafe_overrides.model_provider, None);
        assert_eq!(request_overrides, None);
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_skips_persisted_values_when_model_overridden() -> Result<()>
    {
        let mut request_overrides = Some(HashMap::from([(
            "model".to_string(),
            serde_json::Value::String("gpt-5.2-codex".to_string()),
        )]));
        let mut typesafe_overrides = ConfigOverrides::default();
        let persisted_metadata =
            test_thread_metadata(Some("gpt-5.1-codex-max"), Some(ReasoningEffort::High))?;

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model, None);
        assert_eq!(typesafe_overrides.model_provider, None);
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model".to_string(),
                serde_json::Value::String("gpt-5.2-codex".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_skips_persisted_values_when_provider_overridden()
    -> Result<()> {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides {
            model_provider: Some("oss".to_string()),
            ..Default::default()
        };
        let persisted_metadata =
            test_thread_metadata(Some("gpt-5.1-codex-max"), Some(ReasoningEffort::High))?;

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model, None);
        assert_eq!(typesafe_overrides.model_provider, Some("oss".to_string()));
        assert_eq!(request_overrides, None);
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_skips_persisted_values_when_reasoning_effort_overridden()
    -> Result<()> {
        let mut request_overrides = Some(HashMap::from([(
            "model_reasoning_effort".to_string(),
            serde_json::Value::String("low".to_string()),
        )]));
        let mut typesafe_overrides = ConfigOverrides::default();
        let persisted_metadata =
            test_thread_metadata(Some("gpt-5.1-codex-max"), Some(ReasoningEffort::High))?;

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model, None);
        assert_eq!(typesafe_overrides.model_provider, None);
        assert_eq!(
            request_overrides,
            Some(HashMap::from([(
                "model_reasoning_effort".to_string(),
                serde_json::Value::String("low".to_string()),
            )]))
        );
        Ok(())
    }

    #[test]
    fn merge_persisted_resume_metadata_skips_missing_values() -> Result<()> {
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let persisted_metadata =
            test_thread_metadata(/*model*/ None, /*reasoning_effort*/ None)?;

        merge_persisted_resume_metadata(
            &mut request_overrides,
            &mut typesafe_overrides,
            &persisted_metadata,
        );

        assert_eq!(typesafe_overrides.model, None);
        assert_eq!(
            typesafe_overrides.model_provider,
            Some("mock_provider".to_string())
        );
        assert_eq!(request_overrides, None);
        Ok(())
    }

    #[tokio::test]
    async fn rollout_session_meta_preserves_forked_from_id() -> Result<()> {
        use protocol::protocol::RolloutItem;
        use protocol::protocol::RolloutLine;
        use protocol::protocol::SessionMetaLine;
        use std::fs;

        let temp_dir = TempDir::new()?;
        let path = temp_dir.path().join("rollout.jsonl");

        let conversation_id = ThreadId::from_string("bfd12a78-5900-467b-9bc5-d3d35df08191")?;
        let forked_from_id = ThreadId::from_string("ad7f0408-99b8-4f6e-a46f-bd0eec433370")?;
        let timestamp = "2025-09-05T16:53:11.850Z".to_string();

        let session_meta = SessionMeta {
            id: conversation_id,
            forked_from_id: Some(forked_from_id),
            timestamp: timestamp.clone(),
            model_provider: Some("test-provider".to_string()),
            ..SessionMeta::default()
        };

        let line = RolloutLine {
            timestamp,
            item: RolloutItem::SessionMeta(SessionMetaLine {
                meta: session_meta,
                git: None,
            }),
        };
        fs::write(&path, format!("{}\n", serde_json::to_string(&line)?))?;

        assert_eq!(
            forked_from_id_from_rollout(path.as_path()).await,
            Some(forked_from_id.to_string())
        );
        Ok(())
    }

    #[tokio::test]
    async fn aborting_pending_request_clears_pending_state() -> Result<()> {
        let thread_id = ThreadId::from_string("bfd12a78-5900-467b-9bc5-d3d35df08191")?;
        let connection_id = ConnectionId(7);

        let (outgoing_tx, mut outgoing_rx) = tokio::sync::mpsc::channel(8);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            outgoing_tx,
            analytics::AnalyticsEventsClient::disabled(),
        ));
        let thread_outgoing = ThreadScopedOutgoingMessageSender::new(
            outgoing.clone(),
            vec![connection_id],
            thread_id,
        );

        let (request_id, client_request_rx) = thread_outgoing
            .send_request(ServerRequestPayload::ToolRequestUserInput(
                ToolRequestUserInputParams {
                    thread_id: thread_id.to_string(),
                    turn_id: "turn-1".to_string(),
                    item_id: "call-1".to_string(),
                    questions: vec![],
                },
            ))
            .await;
        thread_outgoing.abort_pending_server_requests().await;

        let request_message = outgoing_rx.recv().await.expect("request should be sent");
        let OutgoingEnvelope::ToConnection {
            connection_id: request_connection_id,
            message:
                OutgoingMessage::Request(ServerRequest::ToolRequestUserInput {
                    request_id: sent_request_id,
                    ..
                }),
            ..
        } = request_message
        else {
            panic!("expected tool request to be sent to the subscribed connection");
        };
        assert_eq!(request_connection_id, connection_id);
        assert_eq!(sent_request_id, request_id);

        let response = client_request_rx
            .await
            .expect("callback should be resolved");
        let error = response.expect_err("request should be aborted during cleanup");
        assert_eq!(
            error.message,
            "client request resolved because the turn state was changed"
        );
        assert_eq!(error.data, Some(json!({ "reason": "turnTransition" })));
        assert!(
            outgoing
                .pending_requests_for_thread(thread_id)
                .await
                .is_empty()
        );
        assert!(outgoing_rx.try_recv().is_err());
        Ok(())
    }

    #[tokio::test]
    async fn removing_thread_state_clears_listener_and_active_turn_history() -> Result<()> {
        let manager = ThreadStateManager::new();
        let thread_id = ThreadId::from_string("ad7f0408-99b8-4f6e-a46f-bd0eec433370")?;
        let connection = ConnectionId(1);
        let (cancel_tx, cancel_rx) = oneshot::channel();

        manager
            .connection_initialized(connection, ConnectionCapabilities::default())
            .await;
        manager
            .try_ensure_connection_subscribed(thread_id, connection)
            .await
            .expect("connection should be live");
        {
            let state = manager.thread_state(thread_id).await;
            let mut state = state.lock().await;
            state.cancel_tx = Some(cancel_tx);
            state.track_current_turn_event(
                "turn-1",
                &EventMsg::TurnStarted(protocol::protocol::TurnStartedEvent {
                    turn_id: "turn-1".to_string(),
                    started_at: None,
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                }),
            );
        }

        manager.remove_thread_state(thread_id).await;
        assert_eq!(cancel_rx.await, Ok(()));

        let state = manager.thread_state(thread_id).await;
        let subscribed_connection_ids = manager.subscribed_connection_ids(thread_id).await;
        assert!(subscribed_connection_ids.is_empty());
        let state = state.lock().await;
        assert!(state.cancel_tx.is_none());
        assert!(state.active_turn_snapshot().is_none());
        Ok(())
    }

    #[tokio::test]
    async fn removing_auto_attached_connection_preserves_listener_for_other_connections()
    -> Result<()> {
        let manager = ThreadStateManager::new();
        let thread_id = ThreadId::from_string("ad7f0408-99b8-4f6e-a46f-bd0eec433370")?;
        let connection_a = ConnectionId(1);
        let connection_b = ConnectionId(2);
        let (cancel_tx, mut cancel_rx) = oneshot::channel();

        manager
            .connection_initialized(connection_a, ConnectionCapabilities::default())
            .await;
        manager
            .connection_initialized(connection_b, ConnectionCapabilities::default())
            .await;
        manager
            .try_ensure_connection_subscribed(thread_id, connection_a)
            .await
            .expect("connection_a should be live");
        manager
            .try_ensure_connection_subscribed(thread_id, connection_b)
            .await
            .expect("connection_b should be live");
        {
            let state = manager.thread_state(thread_id).await;
            state.lock().await.cancel_tx = Some(cancel_tx);
        }

        let threads_to_unload = manager.remove_connection(connection_a).await;
        assert_eq!(threads_to_unload, Vec::<ThreadId>::new());
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut cancel_rx)
                .await
                .is_err()
        );

        assert_eq!(
            manager.subscribed_connection_ids(thread_id).await,
            vec![connection_b]
        );
        Ok(())
    }

    #[tokio::test]
    async fn adding_connection_to_thread_updates_has_connections_watcher() -> Result<()> {
        let manager = ThreadStateManager::new();
        let thread_id = ThreadId::from_string("ad7f0408-99b8-4f6e-a46f-bd0eec433370")?;
        let connection_a = ConnectionId(1);
        let connection_b = ConnectionId(2);

        manager
            .connection_initialized(connection_a, ConnectionCapabilities::default())
            .await;
        manager
            .connection_initialized(connection_b, ConnectionCapabilities::default())
            .await;
        manager
            .try_ensure_connection_subscribed(thread_id, connection_a)
            .await
            .expect("connection_a should be live");
        let mut has_connections = manager
            .subscribe_to_has_connections(thread_id)
            .await
            .expect("thread should have a has-connections watcher");
        assert!(*has_connections.borrow());

        assert!(
            manager
                .unsubscribe_connection_from_thread(thread_id, connection_a)
                .await
        );
        tokio::time::timeout(Duration::from_secs(1), has_connections.changed())
            .await
            .expect("timed out waiting for no-subscriber update")
            .expect("has-connections watcher should remain open");
        assert!(!*has_connections.borrow());

        assert!(
            manager
                .try_add_connection_to_thread(thread_id, connection_b)
                .await
        );
        tokio::time::timeout(Duration::from_secs(1), has_connections.changed())
            .await
            .expect("timed out waiting for subscriber update")
            .expect("has-connections watcher should remain open");
        assert!(*has_connections.borrow());
        Ok(())
    }

    #[tokio::test]
    async fn closed_connection_cannot_be_reintroduced_by_auto_subscribe() -> Result<()> {
        let manager = ThreadStateManager::new();
        let thread_id = ThreadId::from_string("ad7f0408-99b8-4f6e-a46f-bd0eec433370")?;
        let connection = ConnectionId(1);

        manager
            .connection_initialized(connection, ConnectionCapabilities::default())
            .await;
        let threads_to_unload = manager.remove_connection(connection).await;
        assert_eq!(threads_to_unload, Vec::<ThreadId>::new());

        assert!(
            manager
                .try_ensure_connection_subscribed(thread_id, connection)
                .await
                .is_none()
        );
        assert!(!manager.has_subscribers(thread_id).await);
        Ok(())
    }

    #[tokio::test]
    async fn first_attestation_capable_connection_for_thread_only_uses_thread_subscribers()
    -> Result<()> {
        let manager = ThreadStateManager::new();
        let thread_id = ThreadId::from_string("dfbd9a95-2f44-470a-8bd8-1cfc04efc243")?;
        let other_thread_id = ThreadId::from_string("6c9a74e4-5e59-479e-90bf-5c5798bb50aa")?;
        let unrelated_supported_connection = ConnectionId(1);
        let earlier_supported_connection = ConnectionId(2);
        let later_supported_connection = ConnectionId(3);
        let unsupported_connection = ConnectionId(4);

        manager
            .connection_initialized(
                unrelated_supported_connection,
                ConnectionCapabilities {
                    request_attestation: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .connection_initialized(
                earlier_supported_connection,
                ConnectionCapabilities {
                    request_attestation: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .connection_initialized(
                later_supported_connection,
                ConnectionCapabilities {
                    request_attestation: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .connection_initialized(unsupported_connection, ConnectionCapabilities::default())
            .await;

        assert!(
            manager
                .try_add_connection_to_thread(other_thread_id, unrelated_supported_connection)
                .await
        );
        assert!(
            manager
                .try_add_connection_to_thread(thread_id, later_supported_connection)
                .await
        );
        assert!(
            manager
                .try_add_connection_to_thread(thread_id, earlier_supported_connection)
                .await
        );
        assert!(
            manager
                .try_add_connection_to_thread(thread_id, unsupported_connection)
                .await
        );

        assert_eq!(
            manager
                .first_attestation_capable_connection_for_thread(thread_id)
                .await,
            Some(earlier_supported_connection)
        );
        assert_eq!(
            manager
                .first_attestation_capable_connection_for_thread(other_thread_id)
                .await,
            Some(unrelated_supported_connection)
        );
        Ok(())
    }

    #[tokio::test]
    async fn first_attestation_capable_connection_for_thread_falls_back_before_subscription()
    -> Result<()> {
        let manager = ThreadStateManager::new();
        let thread_id = ThreadId::from_string("dfbd9a95-2f44-470a-8bd8-1cfc04efc243")?;
        let earlier_supported_connection = ConnectionId(2);
        let later_supported_connection = ConnectionId(3);
        let unsupported_connection = ConnectionId(4);

        manager
            .connection_initialized(
                later_supported_connection,
                ConnectionCapabilities {
                    request_attestation: true,
                    ..Default::default()
                },
            )
            .await;
        manager
            .connection_initialized(unsupported_connection, ConnectionCapabilities::default())
            .await;
        manager
            .connection_initialized(
                earlier_supported_connection,
                ConnectionCapabilities {
                    request_attestation: true,
                    ..Default::default()
                },
            )
            .await;

        assert_eq!(
            manager
                .first_attestation_capable_connection_for_thread(thread_id)
                .await,
            Some(earlier_supported_connection)
        );
        Ok(())
    }
}

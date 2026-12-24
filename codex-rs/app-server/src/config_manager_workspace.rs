use super::*;
use app_server_protocol::{ConfigWorkspaceScope, ConfigWorkspaceWriteParams};
use crate::request_processors::ConfigReloadRuntime;
use config_service::RestrictedConfigTarget;
use std::sync::Arc;

const FIELDS: &[&str] = &[
    "model", "model_provider", "image_provider", "model_reasoning_effort", "model_verbosity",
    "approval_policy", "sandbox_mode", "web_search", "personality",
    "model_auto_compact_ratio",
];
const PROVIDER_FIELDS: &[&str] = &["name", "base_url", "wire_api", "env_key"];

/// The five provider retry/timeout fields that are stored as integers.
const PROVIDER_INTEGER_FIELDS: &[&str] = &[
    "request_max_retries",
    "request_retry_base_delay_ms",
    "request_retry_max_delay_ms",
    "stream_max_retries",
    "stream_idle_timeout_ms",
];

/// Wire protocols a provider may select. Mirrors `model_service_api::WireApi`.
const PROVIDER_WIRE_API_VALUES: &[&str] = &[
    "responses",
    "chat_completions",
    "azure_chat_completions",
];

fn conflict(message: &str) -> ConfigManagerError {
    ConfigManagerError::write(ConfigWriteErrorCode::ConfigVersionConflict, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_server_protocol::{
        ConfigWorkspaceContext, ConfigWorkspaceModelEdit, ConfigWorkspaceProviderEdit,
        ConfigWorkspaceProviderFields, ConfigWorkspaceTarget,
    };
    use futures::future::BoxFuture;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Runtime {
        context: ConfigWorkspaceContext,
        reads: AtomicUsize,
        change_on: Option<usize>,
    }
    impl ConfigReloadRuntime for Runtime {
        fn config_workspace_context(&self, _: String) -> BoxFuture<'_, Result<ConfigWorkspaceContext, app_server_protocol::JSONRPCErrorError>> {
            Box::pin(async move {
                let count = self.reads.fetch_add(1, Ordering::SeqCst) + 1;
                let mut context = self.context.clone();
                if self.change_on == Some(count) { context.cwd_identity = Some("changed".into()); }
                Ok(context)
            })
        }
        fn refresh_live_threads_runtime_config(&self, _: thread_service::config::Config) -> BoxFuture<'_, ()> {
            Box::pin(async {})
        }
        fn queue_best_effort_mcp_refresh_for_current_config<'a>(&'a self, _: &'a ConfigManager) -> BoxFuture<'a, ()> {
            Box::pin(async {})
        }
    }

    fn no_thread() -> ConfigWorkspaceContext {
        ConfigWorkspaceContext {
            thread_id: None, cwd: None, cwd_identity: None, filesystem: None,
            unavailable_reason: Some("No thread selected.".into()),
        }
    }
    fn runtime(context: ConfigWorkspaceContext, change_on: Option<usize>) -> Arc<Runtime> {
        Arc::new(Runtime { context, reads: AtomicUsize::new(0), change_on })
    }
    fn params(path: &Path, source: ConfigLayerSource, scope: ConfigWorkspaceScope, context: ConfigWorkspaceContext) -> ConfigWorkspaceWriteParams {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let value = if text.is_empty() { TomlValue::Table(Default::default()) } else { toml::from_str(&text).unwrap() };
        ConfigWorkspaceWriteParams {
            scope, context,
            target: ConfigWorkspaceTarget {
                path: AbsolutePathBuf::from_absolute_path(path).unwrap(),
                version: ConfigLayerEntry::new(source, value).version,
                exists: path.exists(), identity: None, readonly_reason: None,
            },
            fields: BTreeMap::new(), providers: Vec::new(), models: Vec::new(), catalog_models: Vec::new(),
        }
    }

    #[tokio::test]
    async fn user_provider_rename_requires_explicit_reference_repair_and_keeps_dotted_ids() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, r#"
model_provider = "custom.one"
model_options = [{model = "model", provider = "custom.one"}]
[model_providers."custom.one"]
name = "Custom"
base_url = "https://example.test/v1"
wire_api = "responses"
"#).unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let mut request = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        request.providers.push(ConfigWorkspaceProviderEdit {
            patch: None,
            original_id: Some("custom.one".into()),
            value: Some(ConfigWorkspaceProviderFields {
                id: "custom.two".into(), name: "Renamed".into(),
                base_url: "https://example.test/v1".into(), wire_api: "responses".into(), env_key: None,
                request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None,
                stream_max_retries: None, stream_idle_timeout_ms: None,
            }),
        });
        let before = std::fs::read_to_string(&path).unwrap();
        let rejected = manager.workspace_write(request.clone(), runtime(no_thread(), None)).await.unwrap_err();
        assert_eq!(rejected.write_error_code(), Some(ConfigWriteErrorCode::ConfigValidationError));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        request.fields.insert("model_provider".into(), serde_json::json!("custom.two"));
        request.models.push(ConfigWorkspaceModelEdit { index: Some(0), model: "model".into(), provider: "custom.two".into(), remove: false });
        manager.workspace_write(request, runtime(no_thread(), None)).await.unwrap();
        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(saved["model_providers"].get("custom.one").is_none());
        assert_eq!(saved["model_providers"]["custom.two"]["name"].as_str(), Some("Renamed"));
        assert_eq!(saved["model_options"][0]["provider"].as_str(), Some("custom.two"));
    }

    #[tokio::test]
    async fn workspace_allows_advanced_removal_but_rejects_unknown_field_and_stale_version() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, "[model_providers.advanced]\nname='Advanced'\nexperimental_bearer_token='private'\n").unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let baseline = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        let before = std::fs::read_to_string(&path).unwrap();
        let mut unknown = baseline.clone();
        unknown.fields.insert("experimental_bearer_token".into(), serde_json::json!("forbidden"));
        assert_eq!(manager.workspace_write(unknown, runtime(no_thread(), None)).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigValidationError));
        let mut stale = baseline.clone();
        stale.target.version = "stale".into();
        assert_eq!(manager.workspace_write(stale, runtime(no_thread(), None)).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigVersionConflict));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);

        // A pure removal of an advanced user-layer provider does not need the
        // field-level capability check: the whole entry is deleted.
        let mut removal = baseline.clone();
        removal.providers.push(ConfigWorkspaceProviderEdit { original_id: Some("advanced".into()), value: None, patch: None });
        manager.workspace_write(removal, runtime(no_thread(), None)).await.unwrap();
        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        // Removing the last provider drops the whole (now empty) table from the
        // file, so index the registry only when it is still present.
        assert!(
            saved
                .get("model_providers")
                .and_then(|providers| providers.get("advanced"))
                .is_none()
        );

        // In-place edits of an advanced provider still require the source file.
        std::fs::write(&path, "[model_providers.advanced]\nname='Advanced'\nexperimental_bearer_token='private'\n").unwrap();
        let mut edit = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        edit.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("advanced".into()),
            value: Some(ConfigWorkspaceProviderFields {
                id: "advanced".into(), name: "Renamed".into(), base_url: "https://example.test/v1".into(),
                wire_api: "responses".into(), env_key: None,
                request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None,
                stream_max_retries: None, stream_idle_timeout_ms: None,
            }),
            patch: None,
        });
        assert_eq!(manager.workspace_write(edit, runtime(no_thread(), None)).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigLayerReadonly));

        // Removing an advanced provider that is still referenced must keep the
        // existing reference validation error.
        std::fs::write(&path, "model_provider = 'advanced'\n[model_providers.advanced]\nname='Advanced'\nexperimental_bearer_token='private'\n").unwrap();
        let mut referenced = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        referenced.providers.push(ConfigWorkspaceProviderEdit { original_id: Some("advanced".into()), value: None, patch: None });
        let error = manager.workspace_write(referenced, runtime(no_thread(), None)).await.unwrap_err();
        assert_eq!(error.write_error_code(), Some(ConfigWriteErrorCode::ConfigValidationError));
        assert!(error.to_string().contains("Default provider reference must be repaired before saving."));
    }

    #[tokio::test]
    async fn workspace_accepts_image_provider_in_user_config() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, "[model_providers.images]\nname='Images'\nbase_url='https://images.example.test/v1'\n").unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let mut request = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        request.fields.insert("image_provider".into(), serde_json::json!("images"));
        manager.workspace_write(request, runtime(no_thread(), None)).await.unwrap();
        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["image_provider"].as_str(), Some("images"));
        assert_eq!(saved["model_providers"]["images"]["name"].as_str(), Some("Images"));
    }

    #[tokio::test]
    async fn workspace_direct_key_patch_is_write_only_atomic_and_used_by_auth() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::{ApiKey, Name};
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, "[model_providers.custom]\nname='Custom'\nbase_url='https://example.test/v1'\nenv_key='R332_MUST_NOT_READ_ENV'\nenv_key_instructions='legacy'\nrequest_max_retries=2\n").unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let request = |patch| {
            let mut request = params(&path, ConfigLayerSource::User {
                file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
            }, ConfigWorkspaceScope::User, no_thread());
            request.providers.push(ConfigWorkspaceProviderEdit {
                original_id: Some("custom".into()), value: None, patch: Some(patch),
            });
            request
        };
        let fake = "fixture-direct-token-not-restricted-to-sk";
        let set = request(BTreeMap::from([(ApiKey, Some(JsonValue::String(fake.into())))]));
        assert!(!format!("{set:?}").contains(fake));
        assert!(serde_json::to_string(&set).unwrap().contains(fake));
        manager.workspace_write(set, runtime(no_thread(), None)).await.unwrap();
        let load = || {
            let data: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            data["model_providers"]["custom"].clone()
        };
        let provider = load();
        assert!(provider.get("env_key").is_none() && provider.get("env_key_instructions").is_none());
        assert_eq!(provider["request_max_retries"].as_integer(), Some(2));
        let info: model_service_api::ModelProviderInfo = provider.try_into().unwrap();
        assert!(info.env_key.is_none());
        let auth = model_service_api::resolve_provider_auth(None, &info).unwrap();
        assert!(auth.to_auth_headers().get("authorization").unwrap() == format!("Bearer {fake}").as_str());
        manager.workspace_write(request(BTreeMap::from([(Name, Some(JsonValue::String("Renamed".into())))])), runtime(no_thread(), None)).await.unwrap();
        assert!(load()["experimental_bearer_token"].as_str() == Some(fake));
        let before = std::fs::read_to_string(&path).unwrap();
        let invalid_key = format!("{fake}\n");
        let error = manager.workspace_write(request(BTreeMap::from([(ApiKey, Some(JsonValue::String(invalid_key.clone())))])), runtime(no_thread(), None)).await.unwrap_err();
        assert!(!error.to_string().contains(fake));
        assert!(std::fs::read_to_string(&path).unwrap() == before);
        manager.workspace_write(request(BTreeMap::from([(ApiKey, None)])), runtime(no_thread(), None)).await.unwrap();
        assert!(load().get("experimental_bearer_token").is_none());
        assert!(load().get("env_key").is_none());
        std::fs::write(&path, format!("[model_providers.custom]\nname='Custom'\nenv_key='R332_LEGACY_SOURCE'\nexperimental_bearer_token='{fake}'\n")).unwrap();
        manager.workspace_write(request(BTreeMap::from([(ApiKey, None)])), runtime(no_thread(), None)).await.unwrap();
        assert!(load().get("experimental_bearer_token").is_none());
        assert_eq!(load()["env_key"].as_str(), Some("R332_LEGACY_SOURCE"));
    }

    #[tokio::test]
    async fn workspace_new_provider_key_uses_existing_bearer_field_and_auth_providers_reject_key_edits() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::ApiKey;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        let mut request = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        request.providers.push(ConfigWorkspaceProviderEdit {
            original_id: None,
            value: Some(ConfigWorkspaceProviderFields {
                id: "custom".into(), name: "Custom".into(), base_url: "https://example.test/v1".into(),
                wire_api: "responses".into(), env_key: None, request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None, stream_max_retries: None, stream_idle_timeout_ms: None,
            }),
            patch: Some(BTreeMap::from([(ApiKey, Some(JsonValue::String("fixture-new-provider-token".into())))])),
        });
        let edits = workspace_edits(&request, &TomlValue::Table(Default::default())).unwrap();
        assert!(edits.iter().any(|edit| edit.value.get("experimental_bearer_token").is_some()));
        let manager = ConfigManager::without_managed_config_for_tests(home);
        manager.workspace_write(request, runtime(no_thread(), None)).await.unwrap();
        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let info: model_service_api::ModelProviderInfo = saved["model_providers"]["custom"].clone().try_into().unwrap();
        assert!(info.env_key.is_none());
        let auth = model_service_api::resolve_provider_auth(None, &info).unwrap();
        assert!(auth.to_auth_headers().get("authorization").unwrap() == "Bearer fixture-new-provider-token");
        for value in [
            "name='OAuth'\nrequires_openai_auth=true\n",
            "name='AWS'\naws={region='us-east-1'}\n",
            "name='Command'\nauth={command='fixture'}\n",
        ] {
            let provider: TomlValue = toml::from_str(value).unwrap();
            assert!(!safe_provider_patch_fields(&provider).contains(&ApiKey));
        }
    }

    #[tokio::test]
    async fn advanced_patch_preserves_secret_and_unknown_bytes_and_clears_only_touched_field() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::{BaseUrl, Name};
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        let secret = "experimental_bearer_token = 'private-value' # keep exact";
        let unknown = "future_setting = { nested = 'opaque' } # keep this too";
        std::fs::write(&path, format!(
            "model_provider = 'custom.one'\n[model_providers.\"custom.one\"]\nname = 'Before'\nbase_url = 'https://example.test/v1'\nwire_api = 'responses'\n{secret}\n{unknown}\n"
        )).unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let request = || params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        let mut change = request();
        change.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("custom.one".into()), value: None,
            patch: Some(BTreeMap::from([(Name, Some(JsonValue::String("After".into())))])),
        });
        let stale = change.clone();
        manager.workspace_write(change, runtime(no_thread(), None)).await.unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains(secret) && saved.contains(unknown));
        let parsed: TomlValue = toml::from_str(&saved).unwrap();
        assert_eq!(parsed["model_providers"]["custom.one"]["name"].as_str(), Some("After"));
        assert_eq!(parsed["model_providers"]["custom.one"]["base_url"].as_str(), Some("https://example.test/v1"));
        assert_eq!(manager.workspace_write(stale, runtime(no_thread(), None)).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigVersionConflict));
        let mut clear = request();
        clear.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("custom.one".into()), value: None,
            patch: Some(BTreeMap::from([(BaseUrl, None)])),
        });
        manager.workspace_write(clear, runtime(no_thread(), None)).await.unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains(secret) && saved.contains(unknown));
        let parsed: TomlValue = toml::from_str(&saved).unwrap();
        assert!(parsed["model_providers"]["custom.one"].get("base_url").is_none());
        assert_eq!(parsed["model_providers"]["custom.one"]["name"].as_str(), Some("After"));
    }

    #[tokio::test]
    async fn advanced_provider_wire_api_patch_persists_and_preserves_secret() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::WireApi;
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        let secret = "experimental_bearer_token = 'private-value' # keep exact";
        std::fs::write(&path, format!(
            "[model_providers.deepseek]\nname = 'DeepSeek'\nbase_url = 'https://api.deepseek.test/v1'\nwire_api = 'chat_completions'\n{secret}\n"
        )).unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let request = || params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        let mut change = request();
        change.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("deepseek".into()), value: None,
            patch: Some(BTreeMap::from([(WireApi, Some(JsonValue::String("responses".into())))])),
        });
        manager.workspace_write(change, runtime(no_thread(), None)).await.unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains(secret), "secret bytes must be preserved: {saved}");
        let parsed: TomlValue = toml::from_str(&saved).unwrap();
        assert_eq!(parsed["model_providers"]["deepseek"]["wire_api"].as_str(), Some("responses"));
        assert_eq!(parsed["model_providers"]["deepseek"]["name"].as_str(), Some("DeepSeek"));

        // Invalid protocols are rejected before touching the file.
        let mut bad = request();
        bad.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("deepseek".into()), value: None,
            patch: Some(BTreeMap::from([(WireApi, Some(JsonValue::String("chat".into())))])),
        });
        let error = manager.workspace_write(bad, runtime(no_thread(), None)).await.unwrap_err();
        assert_eq!(error.write_error_code(), Some(ConfigWriteErrorCode::ConfigValidationError));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), saved);
    }

    #[test]
    fn provider_patch_rejects_unknown_keys_and_mixed_whole_values() {
        assert!(serde_json::from_value::<ConfigWorkspaceProviderEdit>(serde_json::json!({
            "originalId": "custom", "value": null, "patch": { "secret": "no" }
        })).is_err());
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.toml");
        let mut request = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        request.providers.push(serde_json::from_value(serde_json::json!({
            "originalId": "custom", "patch": {"name": "After"},
            "value": {"id": "custom", "name": "Other", "baseUrl": "https://example.test", "wireApi": "responses", "envKey": null}
        })).unwrap());
        let original: TomlValue = toml::from_str("[model_providers.custom]\nname='Before'\nexperimental_bearer_token='private'\n").unwrap();
        assert!(workspace_edits(&request, &original).is_err());
        assert_eq!(safe_provider_patch_fields(&toml::from_str::<TomlValue>("name='Safe'\nbase_url='https://user:password@example.test/?token=private'\n").unwrap()),
            vec![app_server_protocol::ConfigWorkspaceProviderPatchField::Name]);
    }

    #[test]
    fn workspace_provider_url_boundaries_preserve_projection_capabilities() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::{
            ApiKey, BaseUrl, Name, RequestMaxRetries, RequestRetryBaseDelayMs,
            RequestRetryMaxDelayMs, StreamIdleTimeoutMs, StreamMaxRetries, WireApi,
        };
        for (source, safe) in [
            ("name='Custom'", true),
            ("name='Custom'\nbase_url='http://example.test/v1'", true),
            ("name='Custom'\nbase_url='https://example.test/v1'", true),
            ("name='Custom'\nbase_url=7", false),
            ("name='Custom'\nbase_url={ nested='opaque' }", false),
            ("name='Custom'\nbase_url='not a URL'", false),
            ("name='Custom'\nbase_url='ftp://example.test/v1'", false),
            ("name='Custom'\nbase_url='https://user@example.test/v1'", false),
            ("name='Custom'\nbase_url='https://user:sentinel@example.test/v1'", false),
            ("name='Custom'\nbase_url='https://example.test/v1?key=sentinel'", false),
            ("name='Custom'\nbase_url='https://example.test/v1#sentinel'", false),
        ] {
            let value: TomlValue = toml::from_str(source).unwrap();
            assert_eq!(ConfigManager::workspace_provider_is_basic(&value), safe);
            // A basic provider also exposes the five retry/timeout fields.
            let retry = [
                RequestMaxRetries, RequestRetryBaseDelayMs, RequestRetryMaxDelayMs,
                StreamMaxRetries, StreamIdleTimeoutMs,
            ];
            assert_eq!(ConfigManager::workspace_provider_patch_fields(&value),
                if safe {
                    let mut fields = vec![Name, BaseUrl, WireApi, ApiKey];
                    fields.extend(retry);
                    fields
                } else { vec![Name] });
        }
        let non_provider = TomlValue::Integer(7);
        assert!(!ConfigManager::workspace_provider_is_basic(&non_provider));
        assert!(ConfigManager::workspace_provider_patch_fields(&non_provider).is_empty());
    }

    #[test]
    fn advanced_provider_wire_api_stays_editable_without_exposing_secrets() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::{
            ApiKey, BaseUrl, Name, WireApi,
        };
        let value: TomlValue = toml::from_str(
            "name='DeepSeek'\nbase_url='https://api.deepseek.test/v1'\nwire_api='chat_completions'\nexperimental_bearer_token='private'\n",
        ).unwrap();
        assert!(!ConfigManager::workspace_provider_is_basic(&value));
        let fields = ConfigManager::workspace_provider_patch_fields(&value);
        // ApiKey stays editable for advanced providers: patching it writes
        // `experimental_bearer_token` and clears `env_key` (existing behavior).
        assert_eq!(fields, vec![Name, BaseUrl, WireApi, ApiKey]);

        // A malformed or non-string `wire_api` is not safe to patch in place.
        for source in [
            "name='DeepSeek'\nbase_url='https://api.deepseek.test/v1'\nwire_api=7\n",
            "name='DeepSeek'\nbase_url='https://api.deepseek.test/v1'\nwire_api={ nested='opaque' }\n",
            "name='DeepSeek'\nbase_url='https://api.deepseek.test/v1'\nwire_api='chat'\n",
        ] {
            let value: TomlValue = toml::from_str(source).unwrap();
            assert!(!ConfigManager::workspace_provider_patch_fields(&value).contains(&WireApi), "{source}");
        }
        // An unsafe base URL keeps the whole provider source-file only.
        let unsafe_url: TomlValue = toml::from_str(
            "name='DeepSeek'\nbase_url='https://user:secret@example.test/v1?key=x'\nwire_api='chat_completions'\n",
        ).unwrap();
        assert_eq!(ConfigManager::workspace_provider_patch_fields(&unsafe_url), vec![Name]);
    }

    #[test]
    fn provider_patch_wire_api_accepts_known_protocols_and_rejects_others() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::WireApi;
        for wire in ["responses", "chat_completions", "azure_chat_completions"] {
            let (key, value) = provider_patch_edit(WireApi, &Some(JsonValue::String(wire.into()))).unwrap();
            assert_eq!(key, "wire_api");
            assert_eq!(value, JsonValue::String(wire.into()));
        }
        for bad in [
            Some(JsonValue::String("chat".into())),
            Some(JsonValue::String("".into())),
            Some(JsonValue::from(1)),
        ] {
            assert!(provider_patch_edit(WireApi, &bad).is_err(), "{bad:?}");
        }
        // A null patch clears the key, falling back to the default protocol.
        let (key, value) = provider_patch_edit(WireApi, &None::<JsonValue>).unwrap();
        assert_eq!(key, "wire_api");
        assert!(value.is_null());
    }

    #[test]
    fn workspace_provider_edit_shapes_preserve_original_id_and_error_precedence() {
        use app_server_protocol::ConfigWorkspaceProviderPatchField::ApiKey;
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("config.toml");
        let original: TomlValue = toml::from_str("[model_providers.custom]\nname='Custom'\nbase_url='https://example.test'\n").unwrap();
        let request = || params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        for has_original in [false, true] {
            for has_value in [false, true] {
                for has_patch in [false, true] {
                    let mut input = request();
                    input.providers.push(ConfigWorkspaceProviderEdit {
                        original_id: has_original.then(|| "custom".into()),
                        value: has_value.then(|| ConfigWorkspaceProviderFields {
                            id: if has_original { "custom" } else { "new" }.into(),
                            name: "Custom".into(), base_url: "https://example.test".into(),
                            wire_api: "responses".into(), env_key: None, request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None, stream_max_retries: None, stream_idle_timeout_ms: None,
                        }),
                        patch: has_patch.then(|| BTreeMap::from([(ApiKey, None)])),
                    });
                    let result = workspace_edits(&input, &original);
                    if !has_original && !has_value {
                        let error = result.err().expect("missing provider identity must fail");
                        assert_eq!(error.write_error_code(), Some(ConfigWriteErrorCode::ConfigValidationError));
                        assert_eq!(error.to_string(), "A provider removal requires its original ID.");
                    } else {
                        assert!(result.is_ok(), "original={has_original} value={has_value} patch={has_patch}");
                    }
                }
            }
        }
        let mut empty_patch = request();
        empty_patch.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("custom".into()), value: None, patch: Some(BTreeMap::new()),
        });
        assert!(workspace_edits(&empty_patch, &original).unwrap().is_empty());

        for (base_url, message) in [
            ("not a URL", "Provider base URL is required."),
            ("https://example.test/?key=sentinel", "Base URL must be HTTP(S) without credentials or query parameters."),
        ] {
            let mut input = request();
            input.providers.push(ConfigWorkspaceProviderEdit {
                original_id: None, patch: None,
                value: Some(ConfigWorkspaceProviderFields {
                    id: "new".into(), name: "Custom".into(), base_url: base_url.into(),
                    wire_api: "responses".into(), env_key: None, request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None, stream_max_retries: None, stream_idle_timeout_ms: None,
                }),
            });
            assert_eq!(workspace_edits(&input, &original).err().expect("invalid URL must fail").to_string(), message);
        }
    }

    #[cfg(unix)]
    fn thread_fixture(absent: bool) -> (tempfile::TempDir, ConfigManager, ConfigWorkspaceWriteParams) {
        use std::os::unix::fs::MetadataExt;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let home = root.join("home");
        let cwd = root.join("project");
        let folder = cwd.join(".morpheus");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir(cwd.join(".git")).unwrap();
        std::fs::write(home.join("config.toml"), format!("[projects.{}]\ntrust_level='trusted'\n", serde_json::to_string(&cwd.to_string_lossy()).unwrap())).unwrap();
        let path = folder.join("config.toml");
        if !absent { std::fs::write(&path, "model='original'\n").unwrap(); }
        let metadata = std::fs::metadata(&cwd).unwrap();
        let context = ConfigWorkspaceContext {
            thread_id: Some("test-thread".into()), cwd: Some(AbsolutePathBuf::from_absolute_path(&cwd).unwrap()),
            cwd_identity: Some(format!("{}:{}", metadata.dev(), metadata.ino())),
            filesystem: Some("local".into()), unavailable_reason: None,
        };
        let mut request = params(&path, ConfigLayerSource::Project {
            dot_codex_folder: AbsolutePathBuf::from_absolute_path(folder).unwrap(),
        }, ConfigWorkspaceScope::Thread, context);
        request.target.identity = Some(RestrictedConfigTarget::open(&path).unwrap().identity().unwrap());
        request.fields.insert("model".into(), serde_json::json!("saved"));
        (temp, ConfigManager::without_managed_config_for_tests(home), request)
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn thread_write_uses_owner_layer_and_rechecks_context_before_commit() {
        for absent in [false, true] {
            let (_temp, manager, request) = thread_fixture(absent);
            let runtime = runtime(request.context.clone(), None);
            let path = request.target.path.clone();
            manager.workspace_write(request, runtime.clone()).await.unwrap();
            assert!(runtime.reads.load(Ordering::SeqCst) >= 3);
            let saved: TomlValue = toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
            assert_eq!(saved["model"].as_str(), Some("saved"));
        }
        let (_temp, manager, request) = thread_fixture(false);
        let path = request.target.path.clone();
        let changed = runtime(request.context.clone(), Some(3));
        assert_eq!(manager.workspace_write(request, changed).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigVersionConflict));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "model='original'\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn thread_write_rejects_replaced_inode_and_unrelated_target() {
        let (_temp, manager, mut request) = thread_fixture(false);
        let path = request.target.path.clone();
        std::fs::rename(path.as_path(), path.with_extension("old")).unwrap();
        std::fs::write(path.as_path(), "model='original'\n").unwrap();
        let runtime = runtime(request.context.clone(), None);
        assert_eq!(manager.workspace_write(request.clone(), runtime.clone()).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigVersionConflict));
        request.target.path = AbsolutePathBuf::from_absolute_path(path.as_path().parent().unwrap().join("outside.toml")).unwrap();
        assert_eq!(manager.workspace_write(request, runtime).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigVersionConflict));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "model='original'\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn thread_write_rejects_image_provider_field() {
        let (_temp, manager, mut request) = thread_fixture(false);
        let path = request.target.path.clone();
        request.fields = BTreeMap::from([("image_provider".into(), serde_json::json!("openai"))]);
        let runtime = runtime(request.context.clone(), None);
        let error = manager.workspace_write(request, runtime).await.unwrap_err();
        assert_eq!(error.write_error_code(), Some(ConfigWriteErrorCode::ConfigValidationError));
        assert_eq!(std::fs::read_to_string(path).unwrap(), "model='original'\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn thread_write_retries_past_transient_lock_holder_and_succeeds() {
        let (_temp, manager, request) = thread_fixture(false);
        let lock_path = request.target.path.with_extension("toml.lock");
        let holder = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        holder.try_lock().unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(holder);
        });

        let runtime = runtime(request.context.clone(), None);
        let path = request.target.path.clone();
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            manager.workspace_write(request, runtime),
        )
        .await
        .unwrap()
        .unwrap();
        release.join().unwrap();
        assert!(std::fs::read_to_string(path).unwrap().contains("saved"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn thread_write_still_conflicts_when_lock_held_past_retry_budget() {
        let (_temp, manager, request) = thread_fixture(false);
        let lock_path = request.target.path.with_extension("toml.lock");
        let holder = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        holder.try_lock().unwrap();

        let runtime = runtime(request.context.clone(), None);
        let error = manager.workspace_write(request, runtime).await.unwrap_err();
        assert_eq!(
            error.write_error_code(),
            Some(ConfigWriteErrorCode::ConfigVersionConflict)
        );
        drop(holder);
    }

    #[tokio::test]
    async fn user_write_retries_past_transient_lock_holder_and_succeeds() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, "model = 'original'\n").unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let mut request = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        request.fields.insert("model".into(), serde_json::json!("after-retry"));

        let lock_path = path.with_extension("toml.lock");
        let holder = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        holder.try_lock().unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(holder);
        });

        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            manager.workspace_write(request, runtime(no_thread(), None)),
        )
        .await
        .unwrap()
        .unwrap();
        release.join().unwrap();
        assert!(std::fs::read_to_string(path).unwrap().contains("after-retry"));
    }

    #[tokio::test]
    async fn user_write_still_conflicts_when_lock_held_past_retry_budget() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, "model = 'original'\n").unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let mut request = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        request.fields.insert("model".into(), serde_json::json!("blocked"));

        let lock_path = path.with_extension("toml.lock");
        let holder = std::fs::OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(&lock_path)
            .unwrap();
        holder.try_lock().unwrap();

        let error = manager
            .workspace_write(request, runtime(no_thread(), None))
            .await
            .unwrap_err();
        assert_eq!(
            error.write_error_code(),
            Some(ConfigWriteErrorCode::ConfigVersionConflict)
        );
        drop(holder);
    }
}
fn invalid(message: impl Into<String>) -> ConfigManagerError {
    ConfigManagerError::write(ConfigWriteErrorCode::ConfigValidationError, message)
}
fn unavailable(message: impl Into<String>) -> ConfigManagerError {
    ConfigManagerError::write(ConfigWriteErrorCode::ConfigLayerReadonly, message)
}

async fn verify_context(
    params: &ConfigWorkspaceWriteParams,
    runtime: &dyn ConfigReloadRuntime,
) -> Result<Option<AbsolutePathBuf>, ConfigManagerError> {
    if let Some(id) = &params.context.thread_id {
        let current = runtime.config_workspace_context(id.clone()).await
            .map_err(|_| unavailable("Thread configuration context is unavailable."))?;
        if current != params.context {
            return Err(conflict("Thread configuration context changed. Reload before saving."));
        }
    } else if params.context.cwd.is_some() || params.context.filesystem.is_some() || params.context.cwd_identity.is_some() {
        return Err(unavailable("A thread is required for this configuration context."));
    }
    let cwd = params.context.unavailable_reason.is_none().then(|| params.context.cwd.clone()).flatten();
    if params.scope == ConfigWorkspaceScope::Thread && cwd.is_none() {
        return Err(unavailable("The thread configuration filesystem could not be verified."));
    }
    Ok(cwd)
}

fn select_layer<'a>(
    layers: &'a ConfigLayerStack,
    scope: &ConfigWorkspaceScope,
    user_path: &AbsolutePathBuf,
) -> Option<&'a ConfigLayerEntry> {
    layers.get_layers(ConfigLayerStackOrdering::HighestPrecedenceFirst, true).into_iter()
        .find(|layer| match (scope, &layer.name) {
            (ConfigWorkspaceScope::User, ConfigLayerSource::User { file, profile }) => file == user_path && profile.is_none(),
            (ConfigWorkspaceScope::Thread, ConfigLayerSource::Project { .. }) => true,
            _ => false,
        })
}

fn edit(segments: Vec<String>, value: JsonValue) -> ConfigWriteEdit {
    ConfigWriteEdit { key_path: segments.join("."), segments: Some(segments), value, merge_strategy: MergeStrategy::Replace }
}

fn basic_provider(value: &TomlValue) -> bool {
    value.as_table().is_some_and(|table| table.iter().all(|(key, value)| {
        if PROVIDER_FIELDS.contains(&key.as_str()) {
            value.as_str().is_some()
        } else if PROVIDER_INTEGER_FIELDS.contains(&key.as_str()) {
            // Retry/timeout fields are integers, so the historical
            // "every value is a string" test would demote a provider that has
            // them to non-basic and make it read-only.
            value.as_integer().is_some()
        } else {
            false
        }
    })) && value.get("base_url").and_then(TomlValue::as_str).is_none_or(safe_provider_url)
        && value.get("env_key").and_then(TomlValue::as_str).is_none_or(valid_env_key)
}

fn valid_env_key(key: &str) -> bool {
    !key.is_empty() && key.bytes().enumerate().all(|(index, byte)| {
        byte.is_ascii_alphabetic() || byte == b'_' || (index > 0 && byte.is_ascii_digit())
    })
}

fn safe_provider_url(base: &str) -> bool {
    url::Url::parse(base).is_ok_and(|url| matches!(url.scheme(), "http" | "https")
        && url.username().is_empty() && url.password().is_none() && url.query().is_none() && url.fragment().is_none())
}

fn safe_provider_patch_fields(value: &TomlValue) -> Vec<app_server_protocol::ConfigWorkspaceProviderPatchField> {
    use app_server_protocol::ConfigWorkspaceProviderPatchField::{
        ApiKey, BaseUrl, Name, RequestMaxRetries, RequestRetryBaseDelayMs,
        RequestRetryMaxDelayMs, StreamIdleTimeoutMs, StreamMaxRetries, WireApi,
    };
    let Some(table) = value.as_table() else { return Vec::new(); };
    let safe_base_url = table.get("base_url").is_none_or(|value| value.as_str().is_some_and(safe_provider_url));
    let mut fields = Vec::new();
    if table.get("name").is_none_or(|value| value.as_str().is_some()) { fields.push(Name); }
    if safe_base_url { fields.push(BaseUrl); }
    // `wire_api` only selects a protocol; it never carries credentials, so an
    // advanced provider (for example one with an inline bearer token) can still
    // switch it in place while auth/aws/headers stay source-file only. Keep it
    // behind the same safe-base-URL gate as BaseUrl/ApiKey: an endpoint that is
    // not safe to patch must stay source-file only.
    if safe_base_url
        && table.get("wire_api").is_none_or(|value| value.as_str().is_some_and(|wire| PROVIDER_WIRE_API_VALUES.contains(&wire)))
    {
        fields.push(WireApi);
    }
    if !table.contains_key("auth") && !table.contains_key("aws")
        && !table.get("requires_openai_auth").and_then(TomlValue::as_bool).unwrap_or(false)
        && !table.contains_key("http_headers") && !table.contains_key("env_http_headers")
        && safe_base_url
    { fields.push(ApiKey); }
    // The five retry/timeout fields are plain integers. They are exposed for
    // basic providers only: the readonly judgment for non-basic providers
    // (auth/aws/headers) must stay exactly as before.
    if basic_provider(value) {
        for (key, field) in [
            ("request_max_retries", RequestMaxRetries),
            ("request_retry_base_delay_ms", RequestRetryBaseDelayMs),
            ("request_retry_max_delay_ms", RequestRetryMaxDelayMs),
            ("stream_max_retries", StreamMaxRetries),
            ("stream_idle_timeout_ms", StreamIdleTimeoutMs),
        ] {
            if table.get(key).is_none_or(|value| value.as_integer().is_some_and(|number| number >= 0)) {
                fields.push(field);
            }
        }
    }
    fields
}

fn workspace_edits(
    params: &ConfigWorkspaceWriteParams,
    original: &TomlValue,
) -> Result<Vec<ConfigWriteEdit>, ConfigManagerError> {
    let mut edits = Vec::new();
    for (field, value) in &params.fields {
        if !FIELDS.contains(&field.as_str())
            || (params.scope == ConfigWorkspaceScope::Thread && (field == "model_provider" || field == "image_provider"))
        {
            return Err(invalid("This field cannot be edited in the selected configuration layer."));
        }
        edits.push(edit(vec![field.clone()], value.clone()));
    }
    if params.scope != ConfigWorkspaceScope::User
        && (!params.providers.is_empty() || !params.models.is_empty() || !params.catalog_models.is_empty())
    {
        return Err(unavailable("Provider and model registries are owned by User configuration."));
    }
    let builtin = model_service_api::built_in_model_providers(None);
    let mut touched = std::collections::HashSet::new();
    for provider in &params.providers {
        if let Some(id) = &provider.original_id {
            if !touched.insert(id.clone()) || builtin.contains_key(id) {
                return Err(invalid("Provider is duplicated or is built-in."));
            }
            let previous = original.get("model_providers").and_then(|registry| registry.get(id))
                .ok_or_else(|| conflict("Provider source changed. Reload before saving."))?;
            if let Some(patch) = &provider.patch
                && provider.value.is_none() {
                let allowed = safe_provider_patch_fields(previous);
                for (field, value) in patch {
                    if !allowed.contains(field) { return Err(unavailable("Provider field is not safely editable.")); }
                    if *field == app_server_protocol::ConfigWorkspaceProviderPatchField::ApiKey {
                        let key_value = match value {
                            None => None,
                            Some(JsonValue::String(key)) => Some(key.clone()),
                            Some(_) => return Err(invalid("API key must be a string.")),
                        };
                        append_provider_key_edits(&mut edits, id, &key_value)?;
                        continue;
                    }
                    let (key, edit_value) = provider_patch_edit(*field, value)?;
                    edits.push(edit(vec!["model_providers".into(), id.clone(), key.into()], edit_value));
                }
                continue;
            }
            // A pure removal deletes the whole table entry, so it does not
            // need the field-level capability check that guards in-place edits
            // and renames of advanced providers. References are still checked
            // on the resulting effective config in `validate_references`.
            let removal = provider.value.is_none() && provider.patch.is_none();
            if !removal && !basic_provider(previous) {
                return Err(unavailable("Advanced providers must be edited in their source file."));
            }
            edits.push(edit(vec!["model_providers".into(), id.clone()], JsonValue::Null));
        }
        if let Some(value) = &provider.value {
            let id = &value.id;
            if !id.as_bytes().first().is_some_and(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
                || !id.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"._-".contains(&byte))
                || builtin.contains_key(id)
            {
                return Err(invalid("Provider ID must be a unique lowercase registry key."));
            }
            if provider.original_id.as_ref() != Some(id) && (
                !touched.insert(id.clone())
                || original.get("model_providers").and_then(|registry| registry.get(id)).is_some()
            ) {
                return Err(invalid("Provider ID already exists."));
            }
            let url = url::Url::parse(&value.base_url).map_err(|_| invalid("Provider base URL is required."))?;
            if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty()
                || url.password().is_some() || url.query().is_some() || url.fragment().is_some()
            {
                return Err(invalid("Base URL must be HTTP(S) without credentials or query parameters."));
            }
            if value.name.trim().is_empty() { return Err(invalid("Provider display name is required.")); }
            if let Some(key) = &value.env_key
                && !valid_env_key(key)
            {
                return Err(invalid("Environment key must be a variable name."));
            }
            let mut entry = serde_json::json!({
                "name": value.name, "base_url": value.base_url, "wire_api": value.wire_api,
            });
            if let Some(key) = &value.env_key { entry["env_key"] = JsonValue::String(key.clone()); }
            for (key, number) in [
                ("request_max_retries", value.request_max_retries),
                ("request_retry_base_delay_ms", value.request_retry_base_delay_ms),
                ("request_retry_max_delay_ms", value.request_retry_max_delay_ms),
                ("stream_max_retries", value.stream_max_retries),
                ("stream_idle_timeout_ms", value.stream_idle_timeout_ms),
            ] {
                if let Some(number) = number { entry[key] = JsonValue::from(number); }
            }
            if let Some(patch) = &provider.patch {
                // With a whole-provider value, the patch may carry the write-only
                // API key and the integer retry fields; both land in the entry.
                for (field, patch_value) in patch {
                    if *field == app_server_protocol::ConfigWorkspaceProviderPatchField::ApiKey {
                        if let Some(key) = patch_value.as_ref().and_then(JsonValue::as_str) {
                            validate_provider_key(key)?;
                            entry["experimental_bearer_token"] = JsonValue::String(key.to_owned());
                            entry.as_object_mut().expect("provider object").remove("env_key");
                        }
                        continue;
                    }
                    let (key, edit_value) = provider_patch_edit(*field, patch_value)?;
                    if !edit_value.is_null() { entry[key] = edit_value; }
                }
            }
            edits.push(edit(vec!["model_providers".into(), id.clone()], entry));
        } else if provider.original_id.is_none() {
            return Err(invalid("A provider removal requires its original ID."));
        }
    }
    if !params.models.is_empty() || !params.catalog_models.is_empty() {
        // Both edit kinds rewrite the same `model_options` array, so they are
        // applied to one copy and committed with a single replace edit. Two
        // separate edits would let the later one clobber the earlier one.
        let mut models = original.get("model_options").and_then(TomlValue::as_array).cloned().unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let mut removals = Vec::new();
        for change in &params.models {
            let value = TomlValue::try_from(serde_json::json!({"model": change.model, "provider": change.provider}))
                .map_err(|error| invalid(error.to_string()))?;
            if let Some(index) = change.index {
                if !seen.insert(index) { return Err(invalid("Model entry edited more than once.")); }
                let previous = models.get_mut(index).ok_or_else(|| conflict("Model entry source changed."))?;
                let Some(table) = previous.as_table_mut() else {
                    return Err(unavailable("Advanced model entries must be edited in their source file."));
                };
                if !table.keys().all(|key| {
                    matches!(key.as_str(), "model" | "provider" | "context_window")
                        || is_legacy_model_option_capacity_key(key)
                }) {
                    return Err(unavailable("Advanced model entries must be edited in their source file."));
                }
                // Drop legacy capacity keys on save: they no longer have a
                // config override and the row is being rewritten anyway.
                table.retain(|key, _| !is_legacy_model_option_capacity_key(key));
                if change.remove {
                    removals.push(index);
                } else {
                    // Merge instead of replacing: a row's `context_window`
                    // override must survive a model/provider edit.
                    table.insert("model".into(), TomlValue::String(change.model.clone()));
                    table.insert("provider".into(), TomlValue::String(change.provider.clone()));
                }
            } else if !change.remove { models.push(value); }
        }
        removals.sort_unstable();
        for index in removals.into_iter().rev() { models.remove(index); }
        let mut catalog_seen = std::collections::HashSet::new();
        for change in &params.catalog_models {
            if change.provider.trim().is_empty() || change.model.trim().is_empty() {
                return Err(invalid("A catalog override requires a provider and model."));
            }
            if !catalog_seen.insert((change.provider.clone(), change.model.clone())) {
                return Err(invalid("A catalog model override was edited more than once."));
            }
            if change
                .context_window
                .flatten()
                .is_some_and(|value| value <= 0)
            {
                return Err(invalid(
                    "Context window must be a positive number of tokens.",
                ));
            }
            // An edit with no field present is a no-op; nothing to write.
            if change.context_window.is_none() {
                continue;
            }
            let existing = models.iter().position(|option| {
                option.get("provider").and_then(TomlValue::as_str) == Some(change.provider.as_str())
                    && option.get("model").and_then(TomlValue::as_str) == Some(change.model.as_str())
            });
            let index = match existing {
                Some(index) => index,
                None => {
                    let mut table = toml::map::Map::new();
                    table.insert("model".into(), TomlValue::String(change.model.clone()));
                    table.insert("provider".into(), TomlValue::String(change.provider.clone()));
                    models.push(TomlValue::Table(table));
                    models.len() - 1
                }
            };
            let table = models[index].as_table_mut()
                .ok_or_else(|| unavailable("Advanced model entries must be edited in their source file."))?;
            // A basic row that still carries legacy capacity keys stays editable
            // as a catalog row; saving it drops those keys so the override
            // converges. Rows with other advanced keys are left untouched apart
            // from the edited `context_window`.
            if table.keys().all(|key| {
                matches!(key.as_str(), "model" | "provider" | "context_window")
                    || is_legacy_model_option_capacity_key(key)
            }) {
                table.retain(|key, _| !is_legacy_model_option_capacity_key(key));
            }
            // `None` = leave as-is, `Some(None)` = clear, `Some(Some(v))` = set.
            match change.context_window {
                None => {}
                Some(Some(value)) => { table.insert("context_window".into(), TomlValue::Integer(value)); }
                Some(None) => { table.remove("context_window"); }
            }
            // Drop the entry entirely once it carries no override, so an
            // un-edited catalog row writes nothing.
            if table.keys().all(|key| matches!(key.as_str(), "model" | "provider")) {
                models.remove(index);
            }
        }
        edits.push(edit(vec!["model_options".into()], serde_json::to_value(models)
            .map_err(|error| invalid(error.to_string()))?));
    }
    Ok(edits)
}

/// Map a safe provider patch field to its TOML key and the value to write.
///
/// A `null` patch value clears the key. String fields accept only a string;
/// integer fields accept only a non-negative integer, preserving an explicit
/// `0` (which means "unlimited" for the retry counts) instead of coercing it.
fn provider_patch_edit(
    field: app_server_protocol::ConfigWorkspaceProviderPatchField,
    value: &Option<JsonValue>,
) -> Result<(&'static str, JsonValue), ConfigManagerError> {
    use app_server_protocol::ConfigWorkspaceProviderPatchField as Field;
    let key = match field {
        Field::Name => "name",
        Field::BaseUrl => "base_url",
        Field::WireApi => "wire_api",
        Field::RequestMaxRetries => "request_max_retries",
        Field::RequestRetryBaseDelayMs => "request_retry_base_delay_ms",
        Field::RequestRetryMaxDelayMs => "request_retry_max_delay_ms",
        Field::StreamMaxRetries => "stream_max_retries",
        Field::StreamIdleTimeoutMs => "stream_idle_timeout_ms",
        Field::Id | Field::EnvKey | Field::ApiKey => {
            return Err(invalid("Only name, base URL, wire API, and retry fields support field patches."));
        }
    };
    let Some(value) = value else {
        return Ok((key, JsonValue::Null));
    };
    match key {
        "name" => {
            let value = value.as_str().ok_or_else(|| invalid("Provider display name must be a string."))?;
            if value.trim().is_empty() { return Err(invalid("Provider display name is required.")); }
            Ok((key, JsonValue::String(value.to_owned())))
        }
        "base_url" => {
            let value = value.as_str().ok_or_else(|| invalid("Base URL must be a string."))?;
            if !safe_provider_url(value) {
                return Err(invalid("Base URL must be HTTP(S) without credentials or query parameters."));
            }
            Ok((key, JsonValue::String(value.to_owned())))
        }
        "wire_api" => {
            let value = value.as_str().ok_or_else(|| invalid("Wire API must be a string."))?;
            if !PROVIDER_WIRE_API_VALUES.contains(&value) {
                return Err(invalid("Wire API must be responses, chat_completions, or azure_chat_completions."));
            }
            Ok((key, JsonValue::String(value.to_owned())))
        }
        _ => {
            let value = value.as_u64()
                .ok_or_else(|| invalid("Provider retry and timeout fields must be non-negative integers."))?;
            Ok((key, JsonValue::from(value)))
        }
    }
}

fn validate_provider_key(value: &str) -> Result<(), ConfigManagerError> {
    if value.trim().is_empty() || value.len() > 16_384 || value.bytes().any(|byte| byte < 0x20 || byte == 0x7f) {
        return Err(invalid("API key must be nonempty and contain no control characters."));
    }
    Ok(())
}

fn append_provider_key_edits(
    edits: &mut Vec<ConfigWriteEdit>,
    id: &str,
    key: &Option<String>,
) -> Result<(), ConfigManagerError> {
    if let Some(key) = key {
        validate_provider_key(key)?;
        for field in ["env_key", "env_key_instructions"] {
            edits.push(edit(vec!["model_providers".into(), id.into(), field.into()], JsonValue::Null));
        }
    }
    edits.push(edit(vec!["model_providers".into(), id.into(), "experimental_bearer_token".into()],
        serde_json::to_value(key).map_err(|_| invalid("Invalid API key edit."))?));
    Ok(())
}

fn validate_references(effective: &TomlValue) -> Result<(), ConfigManagerError> {
    let cfg: ConfigToml = effective.clone().try_into()
        .map_err(|error: toml::de::Error| invalid(error.to_string()))?;
    model_service_api::validate_model_providers(&cfg.model_providers).map_err(invalid)?;
    let mut available = model_service_api::built_in_model_providers(None);
    available.extend(cfg.model_providers);
    for option in &cfg.model_options {
        if option.has_inline_provider_config() {
            available.entry(option.provider.clone()).or_insert_with(|| option.to_provider_info());
        }
    }
    if let Some(id) = cfg.model_provider
        && !available.contains_key(&id)
    { return Err(invalid("Default provider reference must be repaired before saving.")); }
    if let Some(id) = cfg.image_provider
        && !available.contains_key(&id)
    { return Err(invalid("Image provider reference must be repaired before saving.")); }
    if cfg.profiles.values().any(|profile| profile.model_provider.as_ref().is_some_and(|id| !available.contains_key(id))) {
        return Err(invalid("A profile provider reference must be repaired in its source file before saving."));
    }
    if cfg.profiles.values().any(|profile| profile.image_provider.as_ref().is_some_and(|id| !available.contains_key(id))) {
        return Err(invalid("A profile image provider reference must be repaired in its source file before saving."));
    }
    let mut seen = std::collections::HashSet::new();
    for option in cfg.model_options {
        if option.model.trim().is_empty() || !available.contains_key(&option.provider)
            || !seen.insert((option.model, option.provider))
        { return Err(invalid("Model provider references or duplicate model entries must be repaired before saving.")); }
    }
    Ok(())
}

impl ConfigManager {
    pub(crate) fn workspace_provider_patch_fields(value: &TomlValue) -> Vec<app_server_protocol::ConfigWorkspaceProviderPatchField> {
        safe_provider_patch_fields(value)
    }
    fn workspace_base_user_path(&self) -> Result<AbsolutePathBuf, ConfigManagerError> {
        AbsolutePathBuf::from_absolute_path(self.codex_home().join(CONFIG_TOML_FILE))
            .map_err(|error| ConfigManagerError::io("base User config path unavailable", error))
    }

    pub(crate) async fn workspace_base_user_layer(&self) -> Result<(ConfigLayerEntry, bool), ConfigManagerError> {
        let path = self.workspace_base_user_path()?;
        let (text, exists) = match tokio::fs::read_to_string(path.as_path()).await {
            Ok(text) => (text, true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => (String::new(), false),
            Err(error) => return Err(ConfigManagerError::io("base User config unavailable", error)),
        };
        let raw = if text.is_empty() { TomlValue::Table(Default::default()) }
            else { toml::from_str(&text).map_err(|error| ConfigManagerError::toml("invalid base User config", error))? };
        Ok((ConfigLayerEntry::new(ConfigLayerSource::User { file: path, profile: None }, raw), exists))
    }

    pub(crate) fn workspace_provider_is_basic(value: &TomlValue) -> bool {
        basic_provider(value)
    }

    pub(crate) async fn workspace_write(
        &self,
        params: ConfigWorkspaceWriteParams,
        runtime: Arc<dyn ConfigReloadRuntime>,
    ) -> Result<ConfigWriteResponse, ConfigManagerError> {
        let manager = self.clone();
        tokio::spawn(async move { manager.workspace_write_inner(params, runtime).await })
            .await.map_err(|error| ConfigManagerError::anyhow("config workspace write task failed", error.into()))?
    }

    async fn workspace_write_inner(
        &self,
        params: ConfigWorkspaceWriteParams,
        runtime: Arc<dyn ConfigReloadRuntime>,
    ) -> Result<ConfigWriteResponse, ConfigManagerError> {
        let cwd = verify_context(&params, runtime.as_ref()).await?;
        let user_path = self.workspace_base_user_path()?;
        let layers = self.load_config_layers(cwd.clone()).await
            .map_err(|error| ConfigManagerError::io("config layers unavailable", error))?;
        let initial = select_layer(&layers, &params.scope, &user_path);
        let path = initial.and_then(config_layer_path).or_else(|| (params.scope == ConfigWorkspaceScope::User).then(|| user_path.clone()))
            .ok_or_else(|| unavailable("No writable thread layer was resolved."))?;
        if path != params.target.path { return Err(conflict("Configuration target changed.")); }
        let mut restricted = None;
        let mut user_lock = None;
        let mut user_write_path = None;
        match params.scope {
            ConfigWorkspaceScope::Thread => {
                let path = path.clone();
                // `RestrictedConfigTarget::try_lock` stays non-blocking (a
                // competing capability must see an immediate WouldBlock). Retry
                // here so a lock released by a concurrent child that inherited
                // the flock fd until exec does not surface as a spurious
                // conflict, matching `acquire_config_write_lock`.
                let mut locked = None;
                for attempt in 0..WRITE_LOCK_RETRY_ATTEMPTS {
                    let attempt_path = path.clone();
                    let result = task::spawn_blocking(move || {
                        let mut target = RestrictedConfigTarget::open(attempt_path.as_path())?;
                        target.try_lock()?;
                        Ok::<_, std::io::Error>(target)
                    })
                    .await
                    .map_err(|error| ConfigManagerError::anyhow("protected target task failed", error.into()))?;
                    match result {
                        Ok(target) => {
                            locked = Some(target);
                            break;
                        }
                        Err(error)
                            if error.kind() == std::io::ErrorKind::WouldBlock
                                && attempt + 1 < WRITE_LOCK_RETRY_ATTEMPTS =>
                        {
                            tokio::time::sleep(WRITE_LOCK_RETRY_DELAY).await;
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            return Err(conflict("Another configuration write is in progress."));
                        }
                        Err(error) => {
                            return Err(unavailable(format!(
                                "Protected configuration access unavailable: {error}"
                            )));
                        }
                    }
                }
                let target = locked.ok_or_else(|| {
                    conflict("Another configuration write is in progress.")
                })?;
                if Some(target.identity().map_err(|error| unavailable(error.to_string()))?) != params.target.identity
                    || target.exists() != params.target.exists
                { return Err(conflict("Configuration target identity changed.")); }
                restricted = Some(target);
            }
            ConfigWorkspaceScope::User => {
                let paths = resolve_symlink_write_paths(path.as_path())
                    .map_err(|error| ConfigManagerError::io("user target unavailable", error))?;
                let write_path = paths.write_path;
                let file = acquire_config_write_lock(write_path.clone())
                    .await
                    .map_err(|error| match error {
                        ConfigManagerError::Write { code, .. } => ConfigManagerError::write(
                            code,
                            "Another configuration write is in progress.",
                        ),
                        other => other,
                    })?;
                user_lock = Some(file);
                user_write_path = Some(write_path);
            }
        }
        let cwd = verify_context(&params, runtime.as_ref()).await?;
        let layers = self.load_config_layers(cwd).await
            .map_err(|error| ConfigManagerError::io("config layers unavailable", error))?;
        let selected = select_layer(&layers, &params.scope, &user_path);
        if params.scope == ConfigWorkspaceScope::Thread && selected.is_none() {
            return Err(unavailable("The thread configuration layer disappeared."));
        }
        if selected.is_some_and(|layer| config_layer_path(layer).as_ref() != Some(&path) || layer.disabled_reason.is_some()) {
            return Err(unavailable("Configuration layer is disabled or its target changed."));
        }
        let source = if params.scope == ConfigWorkspaceScope::User {
            ConfigLayerSource::User { file: user_path.clone(), profile: None }
        } else {
            selected.expect("verified thread layer").name.clone()
        };
        let original = if let Some(target) = &restricted {
            if target.contents().is_empty() { TomlValue::Table(Default::default()) }
            else { toml::from_str(target.contents()).map_err(|error| ConfigManagerError::toml("invalid protected config", error))? }
        } else {
            let (base, exists) = self.workspace_base_user_layer().await?;
            if exists != params.target.exists { return Err(conflict("Configuration existence changed.")); }
            base.config
        };
        let baseline = ConfigLayerEntry::new(source.clone(), original.clone());
        if tokio::fs::metadata(path.as_path()).await.ok().is_some_and(|metadata| metadata.permissions().readonly()) {
            return Err(unavailable("Configuration source is read-only."));
        }
        if baseline.version != params.target.version { return Err(conflict("Configuration was modified since last read.")); }
        let plan = ConfigWritePlan::new(original.clone()).apply_edits(workspace_edits(&params, &original)?)?;
        validate_config(&plan.user_config).map_err(invalid)?;
        let mut entries: Vec<_> = layers.get_layers(ConfigLayerStackOrdering::LowestPrecedenceFirst, true)
            .into_iter().filter(|layer| layer.name != source).cloned().collect();
        let updated = ConfigLayerEntry::new(source, plan.user_config.clone());
        let version = updated.version.clone();
        if params.scope == ConfigWorkspaceScope::User {
            let position = entries.iter().position(|layer| layer.name.precedence() >= updated.name.precedence()).unwrap_or(entries.len());
            entries.insert(position, updated);
        } else { entries.push(updated); }
        entries.sort_by_key(|layer| layer.name.precedence());
        let updated_layers = ConfigLayerStack::new(entries, layers.requirements().clone(), layers.requirements_toml().clone())
            .map_err(|error| ConfigManagerError::io("invalid config layer stack", error))?;
        let effective = updated_layers.effective_config();
        validate_config(&effective).map_err(invalid)?;
        validate_references(&effective)?;
        let typed = deserialize_config_toml_with_base(plan.user_config, self.codex_home())
            .map_err(|error| ConfigManagerError::write(ConfigWriteErrorCode::ConfigValidationError, error.to_string()))?;
        validate_feature_requirements_for_config_toml(&typed, layers.requirements().feature_requirements.as_ref())
            .map_err(|error| invalid(error.to_string()))?;
        verify_context(&params, runtime.as_ref()).await?;
        let builder = ConfigEditsBuilder::for_config_path(
            user_write_path.as_deref().unwrap_or(path.as_path()),
        ).with_edits(plan.config_edits);
        if let Some(target) = restricted {
            builder.apply_restricted(target).await
                .map_err(|error| conflict(&format!("Protected configuration commit rejected: {error}")))?;
        } else {
            let current = resolve_symlink_write_paths(path.as_path())
                .map_err(|error| ConfigManagerError::io("user target unavailable", error))?;
            if Some(&current.write_path) != user_write_path.as_ref() { return Err(conflict("User configuration target changed.")); }
            // The User scope already holds `config.toml.lock` via
            // `acquire_config_write_lock`; a second flock from this process
            // would report WouldBlock, so commit through the locked variant.
            builder.apply_locked().await.map_err(|error| ConfigManagerError::anyhow("config commit failed", error))?;
        }
        drop(user_lock);
        Ok(ConfigWriteResponse { status: WriteStatus::Ok, version, file_path: path, overridden_metadata: None })
    }
}

#[cfg(test)]
mod retry_and_catalog_tests {
    use super::*;
    use app_server_protocol::ConfigWorkspaceProviderPatchField as Field;
    use app_server_protocol::{ConfigWorkspaceContext, ConfigWorkspaceProviderEdit, ConfigWorkspaceTarget};
    use std::collections::BTreeMap;

    struct Runtime;
    impl ConfigReloadRuntime for Runtime {
        fn config_workspace_context(
            &self,
            _: String,
        ) -> futures::future::BoxFuture<'_, Result<ConfigWorkspaceContext, app_server_protocol::JSONRPCErrorError>> {
            Box::pin(async { Ok(no_thread()) })
        }
        fn refresh_live_threads_runtime_config(&self, _: thread_service::config::Config) -> futures::future::BoxFuture<'_, ()> {
            Box::pin(async {})
        }
        fn queue_best_effort_mcp_refresh_for_current_config<'a>(&'a self, _: &'a ConfigManager) -> futures::future::BoxFuture<'a, ()> {
            Box::pin(async {})
        }
    }

    fn no_thread() -> ConfigWorkspaceContext {
        ConfigWorkspaceContext {
            thread_id: None, cwd: None, cwd_identity: None, filesystem: None,
            unavailable_reason: Some("No thread selected.".into()),
        }
    }

    /// A user config with a basic provider and a `model_options` entry.
    fn fixture(contents: &str) -> (tempfile::TempDir, ConfigManager, std::path::PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, contents).unwrap();
        (temp, ConfigManager::without_managed_config_for_tests(home), path)
    }

    fn write_params(path: &std::path::Path) -> ConfigWorkspaceWriteParams {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let value = if text.is_empty() { TomlValue::Table(Default::default()) } else { toml::from_str(&text).unwrap() };
        ConfigWorkspaceWriteParams {
            scope: ConfigWorkspaceScope::User,
            context: no_thread(),
            target: ConfigWorkspaceTarget {
                path: AbsolutePathBuf::from_absolute_path(path).unwrap(),
                version: ConfigLayerEntry::new(ConfigLayerSource::User {
                    file: AbsolutePathBuf::from_absolute_path(path).unwrap(), profile: None,
                }, value).version,
                exists: path.exists(), identity: None, readonly_reason: None,
            },
            fields: BTreeMap::new(),
            providers: Vec::new(),
            models: Vec::new(),
            catalog_models: Vec::new(),
        }
    }

    fn provider(id: &str) -> app_server_protocol::ConfigWorkspaceProviderFields {
        app_server_protocol::ConfigWorkspaceProviderFields {
            id: id.into(), name: "Custom".into(), base_url: "https://example.test/v1".into(),
            wire_api: "responses".into(), env_key: None,
            request_max_retries: None, request_retry_base_delay_ms: None, request_retry_max_delay_ms: None,
            stream_max_retries: None, stream_idle_timeout_ms: None,
        }
    }

    fn retry_patch() -> BTreeMap<Field, Option<JsonValue>> {
        BTreeMap::from([
            (Field::RequestMaxRetries, Some(JsonValue::from(0u64))),
            (Field::RequestRetryBaseDelayMs, Some(JsonValue::from(500u64))),
            (Field::RequestRetryMaxDelayMs, Some(JsonValue::from(4000u64))),
            (Field::StreamMaxRetries, Some(JsonValue::from(3u64))),
            (Field::StreamIdleTimeoutMs, Some(JsonValue::from(300000u64))),
        ])
    }

    #[tokio::test]
    async fn basic_provider_retry_patch_persists_zero_verbatim_and_stays_editable() {
        let (_temp, manager, path) = fixture(
            "[model_providers.custom]\nname='Custom'\nbase_url='https://example.test/v1'\nwire_api='responses'\n",
        );
        let mut request = write_params(&path);
        request.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("custom".into()), value: None, patch: Some(retry_patch()),
        });
        manager.workspace_write(request, Arc::new(Runtime)).await.unwrap();

        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let provider = &saved["model_providers"]["custom"];
        // `0` must land as an integer, not be dropped or stringified.
        assert_eq!(provider["request_max_retries"].as_integer(), Some(0));
        assert_eq!(provider["request_retry_base_delay_ms"].as_integer(), Some(500));
        assert_eq!(provider["request_retry_max_delay_ms"].as_integer(), Some(4000));
        assert_eq!(provider["stream_max_retries"].as_integer(), Some(3));
        assert_eq!(provider["stream_idle_timeout_ms"].as_integer(), Some(300000));
        // The provider must remain editable, not demoted to "advanced".
        assert!(ConfigManager::workspace_provider_is_basic(provider));

        // A second save succeeds: it is still a basic provider.
        let mut second = write_params(&path);
        second.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("custom".into()), value: None,
            patch: Some(BTreeMap::from([(Field::RequestMaxRetries, Some(JsonValue::from(7u64)))])),
        });
        manager.workspace_write(second, Arc::new(Runtime)).await.unwrap();
        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved["model_providers"]["custom"]["request_max_retries"].as_integer(), Some(7));
    }

    #[tokio::test]
    async fn clearing_a_retry_field_deletes_the_key() {
        let (_temp, manager, path) = fixture(
            "[model_providers.custom]\nname='Custom'\nbase_url='https://example.test/v1'\nwire_api='responses'\nrequest_max_retries=0\nstream_max_retries=2\n",
        );
        let mut request = write_params(&path);
        request.providers.push(ConfigWorkspaceProviderEdit {
            original_id: Some("custom".into()), value: None,
            patch: Some(BTreeMap::from([
                (Field::RequestMaxRetries, None),
                (Field::StreamMaxRetries, None),
            ])),
        });
        manager.workspace_write(request, Arc::new(Runtime)).await.unwrap();

        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let provider = &saved["model_providers"]["custom"];
        assert!(provider.get("request_max_retries").is_none(), "cleared key must be removed, not written as 0");
        assert!(provider.get("stream_max_retries").is_none());
        // Falls back to the shared default once the key is gone.
        let info: model_service_api::ModelProviderInfo = provider.clone().try_into().unwrap();
        // Shared defaults (30s base / 10min cap) apply once the keys are gone.
        assert_eq!(info.request_retry_base_delay(), std::time::Duration::from_secs(30));
        assert_eq!(info.request_retry_max_delay(), std::time::Duration::from_secs(600));
    }

    #[tokio::test]
    async fn new_provider_with_retry_fields_saves_successfully() {
        let (_temp, manager, path) = fixture("");
        let mut request = write_params(&path);
        let mut value = provider("fresh");
        value.request_max_retries = Some(0);
        value.request_retry_base_delay_ms = Some(250);
        value.request_retry_max_delay_ms = Some(8000);
        value.stream_max_retries = Some(1);
        value.stream_idle_timeout_ms = Some(120000);
        request.providers.push(ConfigWorkspaceProviderEdit {
            original_id: None, value: Some(value), patch: None,
        });
        manager.workspace_write(request, Arc::new(Runtime)).await.unwrap();

        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let saved_provider = &saved["model_providers"]["fresh"];
        assert_eq!(saved_provider["request_max_retries"].as_integer(), Some(0));
        assert_eq!(saved_provider["request_retry_max_delay_ms"].as_integer(), Some(8000));
        assert_eq!(saved_provider["stream_idle_timeout_ms"].as_integer(), Some(120000));
    }

    #[tokio::test]
    async fn retry_patch_rejects_string_and_negative_values() {
        let (_temp, manager, path) = fixture(
            "[model_providers.custom]\nname='Custom'\nbase_url='https://example.test/v1'\nwire_api='responses'\n",
        );
        let before = std::fs::read_to_string(&path).unwrap();
        for bad in [JsonValue::from("5"), JsonValue::from(-1i64), JsonValue::from(1.5f64)] {
            let mut request = write_params(&path);
            request.providers.push(ConfigWorkspaceProviderEdit {
                original_id: Some("custom".into()), value: None,
                patch: Some(BTreeMap::from([(Field::RequestMaxRetries, Some(bad.clone()))])),
            });
            assert!(
                manager.workspace_write(request, Arc::new(Runtime)).await.is_err(),
                "{bad:?} must be rejected"
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        }
    }

    #[tokio::test]
    async fn catalog_override_writes_only_that_entry_and_clearing_removes_it() {
        let (_temp, manager, path) = fixture(
            "model_provider='openai'\n[model_providers.custom]\nname='Custom'\nbase_url='https://example.test/v1'\nwire_api='responses'\n",
        );
        let mut request = write_params(&path);
        request.catalog_models.push(app_server_protocol::ConfigWorkspaceCatalogModelEdit::context_window("openai".into(), "gpt-5.4".into(), Some(500_000)));
        manager.workspace_write(request, Arc::new(Runtime)).await.unwrap();

        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let options = saved["model_options"].as_array().unwrap();
        assert_eq!(options.len(), 1, "only the edited catalog row is written");
        assert_eq!(options[0]["model"].as_str(), Some("gpt-5.4"));
        assert_eq!(options[0]["provider"].as_str(), Some("openai"));
        assert_eq!(options[0]["context_window"].as_integer(), Some(500_000));
        // The provider registry is untouched.
        assert!(saved["model_providers"]["custom"].get("model_options").is_none());

        // Clearing removes the override entirely (no empty entry left behind).
        let mut clear = write_params(&path);
        clear.catalog_models.push(app_server_protocol::ConfigWorkspaceCatalogModelEdit::context_window("openai".into(), "gpt-5.4".into(), None));
        manager.workspace_write(clear, Arc::new(Runtime)).await.unwrap();
        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert!(saved.get("model_options").is_none() || saved["model_options"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn catalog_override_rejects_non_positive_context_window() {
        let (_temp, manager, path) = fixture("model_provider='openai'\n");
        let before = std::fs::read_to_string(&path).unwrap();
        for bad in [0i64, -5i64] {
            let mut request = write_params(&path);
            request.catalog_models.push(app_server_protocol::ConfigWorkspaceCatalogModelEdit::context_window("openai".into(), "gpt-5.4".into(), Some(bad)));
            assert!(manager.workspace_write(request, Arc::new(Runtime)).await.is_err());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        }
    }

    #[tokio::test]
    async fn legacy_capacity_keys_stay_editable_and_are_stripped_on_save() {
        // A pre-existing row still carries the four legacy capacity keys.
        let (_temp, manager, path) = fixture(
            "model_provider='openai'\n[[model_options]]\nmodel='gpt-5.4'\nprovider='openai'\ncontext_window=500000\nmax_context_window=1000000\nauto_compact_token_limit=200000\nauto_compact_byte_limit=4000000\nmax_request_bytes=8000000\n",
        );
        let mut request = write_params(&path);
        request.catalog_models.push(app_server_protocol::ConfigWorkspaceCatalogModelEdit::context_window(
            "openai".into(), "gpt-5.4".into(), Some(600_000),
        ));
        manager.workspace_write(request, Arc::new(Runtime)).await.unwrap();

        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let options = saved["model_options"].as_array().unwrap();
        assert_eq!(options.len(), 1, "the edited row is kept, not duplicated");
        let row = &options[0];
        // The new override lands and every legacy capacity key is gone.
        assert_eq!(row["context_window"].as_integer(), Some(600_000));
        for legacy in crate::config_manager_service::LEGACY_MODEL_OPTION_CAPACITY_KEYS {
            assert!(row.get(*legacy).is_none(), "{legacy} must be stripped on save");
        }
    }

    #[tokio::test]
    async fn legacy_capacity_row_is_rewritten_through_the_indexed_model_edit() {
        let (_temp, manager, path) = fixture(
            "model_provider='openai'\n[[model_options]]\nmodel='gpt-5.4'\nprovider='openai'\nmax_context_window=1000000\n",
        );
        let mut request = write_params(&path);
        // An indexed basic-model edit must accept a row that still carries a
        // legacy key, and drop it while merging.
        request.models.push(app_server_protocol::ConfigWorkspaceModelEdit {
            index: Some(0),
            model: "gpt-5.4".into(),
            provider: "openai".into(),
            remove: false,
        });
        manager.workspace_write(request, Arc::new(Runtime)).await.unwrap();

        let saved: TomlValue = toml::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let row = &saved["model_options"].as_array().unwrap()[0];
        assert_eq!(row["provider"].as_str(), Some("openai"));
        assert_eq!(row["model"].as_str(), Some("gpt-5.4"));
        assert!(row.get("max_context_window").is_none(), "legacy key must be stripped");
    }

    #[test]
    fn basic_provider_accepts_integer_retry_fields() {
        let with_retry: TomlValue = toml::from_str(
            "name='Custom'\nbase_url='https://example.test/v1'\nwire_api='responses'\nrequest_max_retries=0\n",
        ).unwrap();
        assert!(ConfigManager::workspace_provider_is_basic(&with_retry));
        let string_retry: TomlValue = toml::from_str(
            "name='Custom'\nbase_url='https://example.test/v1'\nwire_api='responses'\nrequest_max_retries='5'\n",
        ).unwrap();
        assert!(!ConfigManager::workspace_provider_is_basic(&string_retry), "a stringified retry field is not basic");
    }
}

use super::*;
use app_server_protocol::{ConfigWorkspaceScope, ConfigWorkspaceWriteParams};
use crate::request_processors::ConfigReloadRuntime;
use config_service::RestrictedConfigTarget;
use std::sync::Arc;

const FIELDS: &[&str] = &[
    "model", "model_provider", "model_reasoning_effort", "model_verbosity",
    "approval_policy", "sandbox_mode", "web_search", "personality",
    "model_auto_compact_ratio", "model_auto_compact_token_limit",
];
const PROVIDER_FIELDS: &[&str] = &["name", "base_url", "wire_api", "env_key"];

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
            fields: BTreeMap::new(), providers: Vec::new(), models: Vec::new(),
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
    async fn workspace_rejects_advanced_removal_unknown_field_and_stale_version() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let path = home.join("config.toml");
        std::fs::write(&path, "[model_providers.advanced]\nname='Advanced'\nexperimental_bearer_token='private'\n").unwrap();
        let manager = ConfigManager::without_managed_config_for_tests(home);
        let baseline = params(&path, ConfigLayerSource::User {
            file: AbsolutePathBuf::from_absolute_path(&path).unwrap(), profile: None,
        }, ConfigWorkspaceScope::User, no_thread());
        let before = std::fs::read_to_string(&path).unwrap();
        let mut removal = baseline.clone();
        removal.providers.push(ConfigWorkspaceProviderEdit { original_id: Some("advanced".into()), value: None, patch: None });
        assert_eq!(manager.workspace_write(removal, runtime(no_thread(), None)).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigLayerReadonly));
        let mut unknown = baseline.clone();
        unknown.fields.insert("experimental_bearer_token".into(), serde_json::json!("forbidden"));
        assert_eq!(manager.workspace_write(unknown, runtime(no_thread(), None)).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigValidationError));
        let mut stale = baseline;
        stale.target.version = "stale".into();
        assert_eq!(manager.workspace_write(stale, runtime(no_thread(), None)).await.unwrap_err().write_error_code(), Some(ConfigWriteErrorCode::ConfigVersionConflict));
        assert_eq!(std::fs::read_to_string(path).unwrap(), before);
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
        let set = request(BTreeMap::from([(ApiKey, Some(fake.into()))]));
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
        manager.workspace_write(request(BTreeMap::from([(Name, Some("Renamed".into()))])), runtime(no_thread(), None)).await.unwrap();
        assert!(load()["experimental_bearer_token"].as_str() == Some(fake));
        let before = std::fs::read_to_string(&path).unwrap();
        let invalid_key = format!("{fake}\n");
        let error = manager.workspace_write(request(BTreeMap::from([(ApiKey, Some(invalid_key.clone()))])), runtime(no_thread(), None)).await.unwrap_err();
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
                wire_api: "responses".into(), env_key: None,
            }),
            patch: Some(BTreeMap::from([(ApiKey, Some("fixture-new-provider-token".into()))])),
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
            patch: Some(BTreeMap::from([(Name, Some("After".into()))])),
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
        use app_server_protocol::ConfigWorkspaceProviderPatchField::{ApiKey, BaseUrl, Name};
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
            assert_eq!(ConfigManager::workspace_provider_patch_fields(&value),
                if safe { vec![Name, BaseUrl, ApiKey] } else { vec![Name] });
        }
        let non_provider = TomlValue::Integer(7);
        assert!(!ConfigManager::workspace_provider_is_basic(&non_provider));
        assert!(ConfigManager::workspace_provider_patch_fields(&non_provider).is_empty());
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
                            wire_api: "responses".into(), env_key: None,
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
                    wire_api: "responses".into(), env_key: None,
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

fn layer_path(layer: &ConfigLayerEntry) -> Option<AbsolutePathBuf> {
    match &layer.name {
        ConfigLayerSource::User { file, .. } => Some(file.clone()),
        ConfigLayerSource::Project { dot_codex_folder } => Some(dot_codex_folder.join(CONFIG_TOML_FILE)),
        _ => None,
    }
}

fn edit(segments: Vec<String>, value: JsonValue) -> ConfigWriteEdit {
    ConfigWriteEdit { key_path: segments.join("."), segments: Some(segments), value, merge_strategy: MergeStrategy::Replace }
}

fn basic_provider(value: &TomlValue) -> bool {
    value.as_table().is_some_and(|table| table.iter().all(|(key, value)| {
        PROVIDER_FIELDS.contains(&key.as_str()) && value.as_str().is_some()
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
    use app_server_protocol::ConfigWorkspaceProviderPatchField::{ApiKey, BaseUrl, Name};
    let Some(table) = value.as_table() else { return Vec::new(); };
    let safe_base_url = table.get("base_url").is_none_or(|value| value.as_str().is_some_and(safe_provider_url));
    let mut fields = Vec::new();
    if table.get("name").is_none_or(|value| value.as_str().is_some()) { fields.push(Name); }
    if safe_base_url { fields.push(BaseUrl); }
    if !table.contains_key("auth") && !table.contains_key("aws")
        && !table.get("requires_openai_auth").and_then(TomlValue::as_bool).unwrap_or(false)
        && !table.contains_key("http_headers") && !table.contains_key("env_http_headers")
        && safe_base_url
    { fields.push(ApiKey); }
    fields
}

fn workspace_edits(
    params: &ConfigWorkspaceWriteParams,
    original: &TomlValue,
) -> Result<Vec<ConfigWriteEdit>, ConfigManagerError> {
    let mut edits = Vec::new();
    for (field, value) in &params.fields {
        if !FIELDS.contains(&field.as_str())
            || (params.scope == ConfigWorkspaceScope::Thread && field == "model_provider")
        {
            return Err(invalid("This field cannot be edited in the selected configuration layer."));
        }
        edits.push(edit(vec![field.clone()], value.clone()));
    }
    if params.scope != ConfigWorkspaceScope::User && (!params.providers.is_empty() || !params.models.is_empty()) {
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
                    let key = match field {
                        app_server_protocol::ConfigWorkspaceProviderPatchField::Name => "name",
                        app_server_protocol::ConfigWorkspaceProviderPatchField::BaseUrl => "base_url",
                        app_server_protocol::ConfigWorkspaceProviderPatchField::ApiKey => {
                            append_provider_key_edits(&mut edits, id, value)?;
                            continue;
                        }
                        _ => return Err(invalid("Only name and base URL support field patches.")),
                    };
                    if let Some(value) = value {
                        if key == "name" && value.trim().is_empty() { return Err(invalid("Provider display name is required.")); }
                        if key == "base_url" && !safe_provider_url(value) {
                            return Err(invalid("Base URL must be HTTP(S) without credentials or query parameters."));
                        }
                    }
                    edits.push(edit(vec!["model_providers".into(), id.clone(), key.into()], serde_json::to_value(value).map_err(|_| invalid("Invalid provider patch."))?));
                }
                continue;
            }
            if !basic_provider(previous) {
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
            if let Some(patch) = &provider.patch {
                if patch.keys().any(|field| *field != app_server_protocol::ConfigWorkspaceProviderPatchField::ApiKey) {
                    return Err(invalid("Only the API key can accompany provider metadata."));
                }
                if let Some(key) = patch.get(&app_server_protocol::ConfigWorkspaceProviderPatchField::ApiKey) {
                    if let Some(key) = key {
                        validate_provider_key(key)?;
                        entry["experimental_bearer_token"] = JsonValue::String(key.clone());
                        entry.as_object_mut().expect("provider object").remove("env_key");
                    }
                }
            }
            edits.push(edit(vec!["model_providers".into(), id.clone()], entry));
        } else if provider.original_id.is_none() {
            return Err(invalid("A provider removal requires its original ID."));
        }
    }
    if !params.models.is_empty() {
        let mut models = original.get("model_options").and_then(TomlValue::as_array).cloned().unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        let mut removals = Vec::new();
        for change in &params.models {
            let value = TomlValue::try_from(serde_json::json!({"model": change.model, "provider": change.provider}))
                .map_err(|error| invalid(error.to_string()))?;
            if let Some(index) = change.index {
                if !seen.insert(index) { return Err(invalid("Model entry edited more than once.")); }
                let previous = models.get_mut(index).ok_or_else(|| conflict("Model entry source changed."))?;
                if !previous.as_table().is_some_and(|table| table.keys().all(|key| matches!(key.as_str(), "model" | "provider"))) {
                    return Err(unavailable("Advanced model entries must be edited in their source file."));
                }
                if change.remove { removals.push(index); } else { *previous = value; }
            } else if !change.remove { models.push(value); }
        }
        removals.sort_unstable();
        for index in removals.into_iter().rev() { models.remove(index); }
        edits.push(edit(vec!["model_options".into()], serde_json::to_value(models)
            .map_err(|error| invalid(error.to_string()))?));
    }
    Ok(edits)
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
    if cfg.profiles.values().any(|profile| profile.model_provider.as_ref().is_some_and(|id| !available.contains_key(id))) {
        return Err(invalid("A profile provider reference must be repaired in its source file before saving."));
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
    pub(crate) fn workspace_base_user_path(&self) -> Result<AbsolutePathBuf, ConfigManagerError> {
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
        let path = initial.and_then(layer_path).or_else(|| (params.scope == ConfigWorkspaceScope::User).then(|| user_path.clone()))
            .ok_or_else(|| unavailable("No writable thread layer was resolved."))?;
        if path != params.target.path { return Err(conflict("Configuration target changed.")); }
        let mut restricted = None;
        let mut user_lock = None;
        let mut user_write_path = None;
        match params.scope {
            ConfigWorkspaceScope::Thread => {
                let path = path.clone();
                let target = task::spawn_blocking(move || {
                    let mut target = RestrictedConfigTarget::open(path.as_path())?;
                    target.try_lock()?;
                    Ok::<_, std::io::Error>(target)
                }).await.map_err(|error| ConfigManagerError::anyhow("protected target task failed", error.into()))?
                    .map_err(|error| if error.kind() == std::io::ErrorKind::WouldBlock {
                        conflict("Another configuration write is in progress.")
                    } else { unavailable(format!("Protected configuration access unavailable: {error}")) })?;
                if Some(target.identity().map_err(|error| unavailable(error.to_string()))?) != params.target.identity
                    || target.exists() != params.target.exists
                { return Err(conflict("Configuration target identity changed.")); }
                restricted = Some(target);
            }
            ConfigWorkspaceScope::User => {
                let paths = resolve_symlink_write_paths(path.as_path())
                    .map_err(|error| ConfigManagerError::io("user target unavailable", error))?;
                let write_path = paths.write_path;
                let lock_path = write_path.with_extension("toml.lock");
                let file = task::spawn_blocking(move || {
                    if let Some(parent) = lock_path.parent() { std::fs::create_dir_all(parent)?; }
                    let file = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(lock_path)?;
                    file.try_lock().map_err(std::io::Error::from)?;
                    Ok::<_, std::io::Error>(file)
                }).await.map_err(|error| ConfigManagerError::anyhow("user config lock task failed", error.into()))?
                    .map_err(|error| if error.kind() == std::io::ErrorKind::WouldBlock {
                        conflict("Another configuration write is in progress.")
                    } else { ConfigManagerError::io("user config lock failed", error) })?;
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
        if selected.is_some_and(|layer| layer_path(layer).as_ref() != Some(&path) || layer.disabled_reason.is_some()) {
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
            builder.apply().await.map_err(|error| ConfigManagerError::anyhow("config commit failed", error))?;
        }
        drop(user_lock);
        Ok(ConfigWriteResponse { status: WriteStatus::Ok, version, file_path: path, overridden_metadata: None })
    }
}

use arg0::Arg0DispatchPaths;
use cloud_requirements::cloud_requirements_loader;
use config_types::ConfigLayerSource;
use exec_server::LOCAL_FS;
use features::feature_for_key;
use login::AuthManager;
use login::default_client::set_default_client_residency_requirement;
use utils_absolute_path::AbsolutePathBuf;
use utils_json_to_toml::json_to_toml;
use config_service::CloudRequirementsLoader;
use config_service::ConfigLayerStack;
use config_service::ConfigLayerStackOrdering;
use config_service::ConfigLoadOptions;
use config_service::LoaderOverrides;
#[cfg(test)]
use config_service::NoopThreadConfigLoader;
use config_service::ThreadConfigLoader;
use config_service::config_toml::ConfigToml;
use config_service::load_config_layers_state;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::LockResult;
use std::sync::RwLock;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::Ordering;
use thread_service::config::Config;
use thread_service::config::ConfigOverrides;
use thread_service_api::LiveThreadConfigRefreshSnapshot;
use toml::Value as TomlValue;
use tracing::warn;

static CLI_OVERRIDES_POISON_WARNED: AtomicBool = AtomicBool::new(false);
static CLOUD_REQUIREMENTS_POISON_WARNED: AtomicBool = AtomicBool::new(false);
static RUNTIME_FEATURE_POISON_WARNED: AtomicBool = AtomicBool::new(false);
static THREAD_CONFIG_LOADER_POISON_WARNED: AtomicBool = AtomicBool::new(false);

/// Recover the last written value when a config lock was poisoned by a
/// panicking holder.
///
/// These guards hold plain config snapshots with no cross-field invariant, so
/// `into_inner()` is strictly better than dropping CLI overrides, cloud
/// requirements, or feature enablement. The first poison per lock logs one
/// warning so the regression is visible without flooding the log on every
/// later read.
fn read_lock_recovering_poison<T>(
    result: LockResult<T>,
    warned: &AtomicBool,
    lock: &'static str,
) -> T {
    match result {
        Ok(guard) => guard,
        Err(poisoned) => {
            if !warned.swap(true, Ordering::Relaxed) {
                warn!(lock, "config lock was poisoned; continuing with its last value");
            }
            poisoned.into_inner()
        }
    }
}

/// Shared app-server entry point for loading effective Codex configuration.
#[derive(Clone)]
pub(crate) struct ConfigManager {
    codex_home: PathBuf,
    cli_overrides: Arc<RwLock<Vec<(String, TomlValue)>>>,
    runtime_feature_enablement: Arc<RwLock<BTreeMap<String, bool>>>,
    loader_overrides: LoaderOverrides,
    strict_config: bool,
    cloud_requirements: Arc<RwLock<CloudRequirementsLoader>>,
    arg0_paths: Arg0DispatchPaths,
    thread_config_loader: Arc<RwLock<Arc<dyn ThreadConfigLoader>>>,
}

impl ConfigManager {
    pub(crate) fn new(
        codex_home: PathBuf,
        cli_overrides: Vec<(String, TomlValue)>,
        loader_overrides: LoaderOverrides,
        strict_config: bool,
        cloud_requirements: CloudRequirementsLoader,
        arg0_paths: Arg0DispatchPaths,
        thread_config_loader: Arc<dyn ThreadConfigLoader>,
    ) -> Self {
        Self {
            codex_home,
            cli_overrides: Arc::new(RwLock::new(cli_overrides)),
            runtime_feature_enablement: Arc::new(RwLock::new(BTreeMap::new())),
            loader_overrides,
            strict_config,
            cloud_requirements: Arc::new(RwLock::new(cloud_requirements)),
            arg0_paths,
            thread_config_loader: Arc::new(RwLock::new(thread_config_loader)),
        }
    }

    pub(crate) fn codex_home(&self) -> &Path {
        self.codex_home.as_path()
    }

    pub(crate) fn user_config_path(&self) -> std::io::Result<AbsolutePathBuf> {
        self.loader_overrides.user_config_path(self.codex_home())
    }

    pub(crate) fn current_cli_overrides(&self) -> Vec<(String, TomlValue)> {
        read_lock_recovering_poison(
            self.cli_overrides.read(),
            &CLI_OVERRIDES_POISON_WARNED,
            "cli_overrides",
        )
        .clone()
    }

    fn current_cloud_requirements(&self) -> CloudRequirementsLoader {
        read_lock_recovering_poison(
            self.cloud_requirements.read(),
            &CLOUD_REQUIREMENTS_POISON_WARNED,
            "cloud_requirements",
        )
        .clone()
    }

    pub(crate) fn extend_runtime_feature_enablement<I>(&self, enablement: I) -> Result<(), ()>
    where
        I: IntoIterator<Item = (String, bool)>,
    {
        let mut runtime_feature_enablement = read_lock_recovering_poison(
            self.runtime_feature_enablement.write(),
            &RUNTIME_FEATURE_POISON_WARNED,
            "runtime_feature_enablement",
        );
        runtime_feature_enablement.extend(enablement);
        Ok(())
    }

    pub(crate) fn replace_cloud_requirements_loader(
        &self,
        auth_manager: Arc<AuthManager>,
        chatgpt_base_url: String,
    ) {
        let loader =
            cloud_requirements_loader(auth_manager, chatgpt_base_url, self.codex_home.clone());
        *read_lock_recovering_poison(
            self.cloud_requirements.write(),
            &CLOUD_REQUIREMENTS_POISON_WARNED,
            "cloud_requirements",
        ) = loader;
    }

    pub(crate) fn replace_thread_config_loader(
        &self,
        thread_config_loader: Arc<dyn ThreadConfigLoader>,
    ) {
        *read_lock_recovering_poison(
            self.thread_config_loader.write(),
            &THREAD_CONFIG_LOADER_POISON_WARNED,
            "thread_config_loader",
        ) = thread_config_loader;
    }

    fn current_thread_config_loader(&self) -> Arc<dyn ThreadConfigLoader> {
        let guard = read_lock_recovering_poison(
            self.thread_config_loader.read(),
            &THREAD_CONFIG_LOADER_POISON_WARNED,
            "thread_config_loader",
        );
        Arc::clone(&*guard)
    }

    pub(crate) async fn sync_default_client_residency_requirement(&self) {
        match self.load_latest_config(/*fallback_cwd*/ None).await {
            Ok(config) => {
                set_default_client_residency_requirement(config.enforce_residency.value());
            }
            Err(err) => warn!(
                error = %err,
                "failed to sync default client residency requirement after auth refresh"
            ),
        }
    }

    pub(crate) async fn load_latest_config(
        &self,
        fallback_cwd: Option<PathBuf>,
    ) -> std::io::Result<Config> {
        self.load_with_cli_overrides(
            &self.current_cli_overrides(),
            /*request_overrides*/ None,
            ConfigOverrides::default(),
            fallback_cwd,
        )
        .await
    }

    pub(crate) async fn load_latest_config_for_thread_refresh_snapshot(
        &self,
        snapshot: &LiveThreadConfigRefreshSnapshot,
    ) -> std::io::Result<Config> {
        let refreshed_config = self
            .load_latest_config(Some(snapshot.cwd.to_path_buf()))
            .await?;
        self.rebuild_with_session_layers(
            refreshed_config,
            snapshot.cwd.to_path_buf(),
            &snapshot.session_layers,
            true,
            ConfigOverrides::default(),
        ).await
    }

    pub(crate) async fn retain_live_caller_capability_flags(
        &self,
        config: Config,
        live_layers: &[config_service::ConfigLayerEntry],
        overrides: ConfigOverrides,
    ) -> std::io::Result<Config> {
        let flags = live_layers.iter()
            .map(config_service::ConfigLayerEntry::caller_capability_flags)
            .collect::<std::io::Result<Vec<_>>>()?
            .into_iter().flatten().collect::<Vec<_>>();
        if flags.is_empty() {
            return Ok(config);
        }
        let cwd = config.cwd.to_path_buf();
        self.rebuild_with_session_layers(config, cwd, &flags, false, overrides).await
    }

    async fn rebuild_with_session_layers(
        &self,
        refreshed_config: Config,
        cwd: PathBuf,
        session_layers: &[config_service::ConfigLayerEntry],
        replace_session_layers: bool,
        overrides: ConfigOverrides,
    ) -> std::io::Result<Config> {
        let mut layers = refreshed_config
            .config_layer_stack
            .get_layers(
                ConfigLayerStackOrdering::LowestPrecedenceFirst,
                /*include_disabled*/ true,
            )
            .into_iter()
            .filter(|layer| !replace_session_layers || !matches!(layer.name, ConfigLayerSource::SessionFlags))
            .cloned()
            .collect::<Vec<_>>();
        layers.extend_from_slice(session_layers);
        layers.sort_by_key(|layer| layer.name.precedence());

        let config_layer_stack = ConfigLayerStack::new(
            layers,
            refreshed_config.config_layer_stack.requirements().clone(),
            refreshed_config
                .config_layer_stack
                .requirements_toml()
                .clone(),
        )
        .map_err(std::io::Error::other)?
        .with_user_and_project_exec_policy_rules_ignored(
            refreshed_config
                .config_layer_stack
                .ignore_user_and_project_exec_policy_rules(),
        );
        let cfg: ConfigToml = config_layer_stack
            .effective_config()
            .try_into()
            .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
        let mut config = Config::load_config_with_layer_stack(
            LOCAL_FS.as_ref(),
            cfg,
            ConfigOverrides {
                cwd: Some(cwd),
                ..overrides
            },
            refreshed_config.codex_home.clone(),
            config_layer_stack,
        )
        .await?;
        self.apply_runtime_feature_enablement(&mut config);
        self.apply_arg0_paths(&mut config);
        Ok(config)
    }

    pub(crate) async fn load_default_config(&self) -> std::io::Result<Config> {
        let mut config = Config::load_default_preserving_requirements(
            self.codex_home.clone(),
            self.current_cli_overrides(),
            self.loader_overrides.clone(),
            self.current_cloud_requirements(),
        )
        .await?;
        if self.loader_overrides.user_config_path.is_some()
            || self.loader_overrides.user_config_profile.is_some()
        {
            let user_config_path = self.loader_overrides.user_config_path(self.codex_home())?;
            config.config_layer_stack = config.config_layer_stack.with_user_config_profile(
                &user_config_path,
                self.loader_overrides.user_config_profile.as_deref(),
                TomlValue::Table(toml::map::Map::new()),
            );
        }
        self.apply_runtime_feature_enablement(&mut config);
        self.apply_arg0_paths(&mut config);
        Ok(config)
    }

    pub(crate) async fn load_with_overrides(
        &self,
        request_overrides: Option<HashMap<String, serde_json::Value>>,
        typesafe_overrides: ConfigOverrides,
    ) -> std::io::Result<Config> {
        self.load_with_cli_overrides(
            &self.current_cli_overrides(),
            request_overrides,
            typesafe_overrides,
            /*fallback_cwd*/ None,
        )
        .await
    }

    pub(crate) async fn load_for_cwd(
        &self,
        request_overrides: Option<HashMap<String, serde_json::Value>>,
        typesafe_overrides: ConfigOverrides,
        cwd: Option<PathBuf>,
    ) -> std::io::Result<Config> {
        self.load_with_cli_overrides(
            &self.current_cli_overrides(),
            request_overrides,
            typesafe_overrides,
            cwd,
        )
        .await
    }

    pub(crate) async fn load_with_cli_overrides(
        &self,
        cli_overrides: &[(String, TomlValue)],
        request_overrides: Option<HashMap<String, serde_json::Value>>,
        typesafe_overrides: ConfigOverrides,
        fallback_cwd: Option<PathBuf>,
    ) -> std::io::Result<Config> {
        let merged_cli_overrides = cli_overrides
            .iter()
            .cloned()
            .chain(
                request_overrides
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(key, value)| (key, json_to_toml(value))),
            )
            .collect::<Vec<_>>();

        let mut config = crate::config_builder()
            .codex_home(self.codex_home.clone())
            .cli_overrides(merged_cli_overrides)
            .loader_overrides(self.loader_overrides.clone())
            .strict_config(self.strict_config)
            .harness_overrides(typesafe_overrides)
            .fallback_cwd(fallback_cwd)
            .cloud_requirements(self.current_cloud_requirements())
            .thread_config_loader(self.current_thread_config_loader())
            .build()
            .await?;
        self.apply_runtime_feature_enablement(&mut config);
        self.apply_arg0_paths(&mut config);
        Ok(config)
    }

    pub(crate) async fn load_config_layers_for_cwd(
        &self,
        cwd: AbsolutePathBuf,
    ) -> std::io::Result<ConfigLayerStack> {
        self.load_config_layers(Some(cwd)).await
    }

    pub(crate) async fn load_config_layers(
        &self,
        cwd: Option<AbsolutePathBuf>,
    ) -> std::io::Result<ConfigLayerStack> {
        let thread_config_loader = self.current_thread_config_loader();
        load_config_layers_state(
            LOCAL_FS.as_ref(),
            &self.codex_home,
            cwd,
            &self.current_cli_overrides(),
            ConfigLoadOptions {
                loader_overrides: self.loader_overrides.clone(),
                strict_config: self.strict_config,
            },
            self.current_cloud_requirements(),
            thread_config_loader.as_ref(),
        )
        .await
    }

    fn apply_runtime_feature_enablement(&self, config: &mut Config) {
        apply_runtime_feature_enablement(config, &self.current_runtime_feature_enablement());
    }

    fn current_runtime_feature_enablement(&self) -> BTreeMap<String, bool> {
        read_lock_recovering_poison(
            self.runtime_feature_enablement.read(),
            &RUNTIME_FEATURE_POISON_WARNED,
            "runtime_feature_enablement",
        )
        .clone()
    }

    fn apply_arg0_paths(&self, config: &mut Config) {
        config.codex_self_exe = self.arg0_paths.codex_self_exe.clone();
        config.codex_linux_sandbox_exe = self.arg0_paths.codex_linux_sandbox_exe.clone();
        config.main_execve_wrapper_exe = self.arg0_paths.main_execve_wrapper_exe.clone();
    }

    #[cfg(test)]
    pub(crate) fn new_for_tests(
        codex_home: PathBuf,
        cli_overrides: Vec<(String, TomlValue)>,
        loader_overrides: LoaderOverrides,
        cloud_requirements: CloudRequirementsLoader,
    ) -> Self {
        Self::new(
            codex_home,
            cli_overrides,
            loader_overrides,
            /*strict_config*/ false,
            cloud_requirements,
            Arg0DispatchPaths::default(),
            Arc::new(NoopThreadConfigLoader),
        )
    }

    #[cfg(test)]
    pub(crate) fn without_managed_config_for_tests(codex_home: PathBuf) -> Self {
        Self::new_for_tests(
            codex_home,
            Vec::new(),
            LoaderOverrides::without_managed_config_for_tests(),
            CloudRequirementsLoader::default(),
        )
    }
}

fn protected_feature_keys(config_layer_stack: &ConfigLayerStack) -> BTreeSet<String> {
    let mut protected_features = config_layer_stack
        .effective_config()
        .get("features")
        .and_then(toml::Value::as_table)
        .map(|features| features.keys().cloned().collect::<BTreeSet<_>>())
        .unwrap_or_default();

    if let Some(feature_requirements) = config_layer_stack
        .requirements_toml()
        .feature_requirements
        .as_ref()
    {
        protected_features.extend(feature_requirements.entries.keys().cloned());
    }

    protected_features
}

fn apply_runtime_feature_enablement(
    config: &mut Config,
    runtime_feature_enablement: &BTreeMap<String, bool>,
) {
    let protected_features = protected_feature_keys(&config.config_layer_stack);
    for (name, enabled) in runtime_feature_enablement {
        if protected_features.contains(name) {
            continue;
        }
        let Some(feature) = feature_for_key(name) else {
            continue;
        };
        if let Err(err) = config.features.set_enabled(feature, *enabled) {
            warn!(
                feature = name,
                error = %err,
                "failed to apply runtime feature enablement"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use std::panic::AssertUnwindSafe;

    fn manager_with_cli_overrides() -> ConfigManager {
        let mut manager = ConfigManager::without_managed_config_for_tests(
            std::env::temp_dir().join("config-manager-poison-test"),
        );
        manager.cli_overrides = Arc::new(RwLock::new(vec![(
            "model".to_string(),
            TomlValue::String("gpt-test".to_string()),
        )]));
        manager
    }

    #[test]
    fn poisoned_cli_overrides_keep_the_last_value() {
        let manager = manager_with_cli_overrides();
        let cli_overrides = Arc::clone(&manager.cli_overrides);
        let poisoned = std::panic::catch_unwind(AssertUnwindSafe(move || {
            let _guard = cli_overrides
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            panic!("simulated holder panic");
        }));
        assert!(poisoned.is_err());
        assert_eq!(
            manager.current_cli_overrides(),
            vec![(
                "model".to_string(),
                TomlValue::String("gpt-test".to_string()),
            )],
            "a poisoned lock must not drop CLI overrides back to the default"
        );
    }

    #[test]
    fn poisoned_runtime_feature_enablement_stays_writable() {
        let manager = manager_with_cli_overrides();
        let enablement = Arc::clone(&manager.runtime_feature_enablement);
        let poisoned = std::panic::catch_unwind(AssertUnwindSafe(move || {
            let _guard = enablement
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            panic!("simulated holder panic");
        }));
        assert!(poisoned.is_err());
        assert!(
            manager
                .extend_runtime_feature_enablement([("goals".to_string(), true)])
                .is_ok(),
            "poison recovery must keep the write path usable"
        );
        assert_eq!(
            manager.current_runtime_feature_enablement().get("goals"),
            Some(&true)
        );
    }

    #[test]
    fn poisoned_cloud_requirements_and_thread_loader_stay_readable() {
        let manager = manager_with_cli_overrides();
        // Both locks start valid; recover after a simulated poison.
        let cloud = Arc::clone(&manager.cloud_requirements);
        let poisoned_cloud = std::panic::catch_unwind(AssertUnwindSafe(move || {
            let _guard = cloud
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            panic!("simulated holder panic");
        }));
        assert!(poisoned_cloud.is_err());
        let _ = manager.current_cloud_requirements();

        let loader = Arc::clone(&manager.thread_config_loader);
        let poisoned_loader = std::panic::catch_unwind(AssertUnwindSafe(move || {
            let _guard = loader
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            panic!("simulated holder panic");
        }));
        assert!(poisoned_loader.is_err());
        let _ = manager.current_thread_config_loader();
    }
}

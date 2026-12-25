use super::cache::ModelsCacheManager;
use crate::collaboration_mode_presets::builtin_collaboration_mode_presets;
use crate::model_info::construct_model_info_from_candidates;
use async_trait::async_trait;
use auth_types::AuthMode;
pub use model_service_api::ModelsManager;
pub use model_service_api::ModelsManagerConfig;
pub use model_service_api::ModelsManagerFuture;
pub use model_service_api::RefreshStrategy;
use model_service_api::SharedModelProviderAuthManager;
pub use model_service_api::SharedModelsManager;
pub use model_service_api::TryListModelsError;
use protocol::config_types::CollaborationModeMask;
use protocol::error::ProtocolResult as CoreResult;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelPreset;
use protocol::openai_models::ModelVisibility;
use protocol::openai_models::ModelsResponse;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::Instrument as _;
use tracing::error;
use tracing::info;

const MODEL_CACHE_FILE: &str = "models_cache.json";
const DEFAULT_MODEL_CACHE_TTL: Duration = Duration::from_secs(300);

/// Cache file for a provider-scoped catalog.
///
/// OpenAI keeps the historical unscoped `models_cache.json`; every other
/// provider gets its own file so switching providers can never serve another
/// provider's models.
fn model_cache_path(codex_home: &PathBuf, provider: Option<&str>) -> PathBuf {
    match provider {
        None => codex_home.join(MODEL_CACHE_FILE),
        Some(provider) => {
            let sanitized: String = provider
                .chars()
                .map(|ch| {
                    if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                        ch
                    } else {
                        '_'
                    }
                })
                .collect();
            if sanitized == provider {
                codex_home.join(format!("models_cache.{sanitized}.json"))
            } else {
                // Distinct provider ids can collapse to the same sanitized
                // name (`a.b` and `a_b`). Append a short hash of the original
                // id only when sanitizing changed it, so existing simple
                // provider ids keep their historical file name.
                use sha2::Digest;
                let digest: [u8; 32] = sha2::Sha256::digest(provider.as_bytes()).into();
                let short_hash: String = digest[..4]
                    .iter()
                    .map(|byte| format!("{byte:02x}"))
                    .collect();
                codex_home.join(format!("models_cache.{sanitized}.{short_hash}.json"))
            }
        }
    }
}

/// Remote endpoint used by the OpenAI-compatible model manager.
///
/// Implementations own provider-specific auth and transport details. The model
/// manager owns refresh policy, cache behavior, and catalog merging; it calls
/// this endpoint only when it decides a remote refresh should happen.
#[async_trait]
pub trait ModelsEndpointClient: fmt::Debug + Send + Sync {
    /// Returns whether this provider exposes an independently discoverable
    /// model catalog even when it does not use Codex or command auth.
    fn supports_provider_catalog(&self) -> bool {
        false
    }

    /// Returns whether this provider can authenticate command-scoped requests.
    fn has_command_auth(&self) -> bool;

    /// Returns whether the currently resolved auth can use Codex backend-only models.
    async fn uses_codex_backend(&self) -> bool;

    /// Fetches the latest remote model catalog and optional ETag.
    async fn list_models(
        &self,
        client_version: Option<&str>,
    ) -> CoreResult<(Vec<ModelInfo>, Option<String>)>;
}

/// Controls whether a model manager may read and write the shared on-disk model cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelCachePolicy {
    /// Use the shared on-disk cache.
    Enabled,
    /// Ignore the shared on-disk cache.
    Disabled,
}

type SharedModelsEndpointClient = Arc<dyn ModelsEndpointClient>;

/// OpenAI-compatible model manager backed by bundled models, cache, and `/models`.
///
/// All mutable state lives behind one `Arc`, so a background refresh can own a
/// handle to exactly the same state without duplicating it.
#[derive(Debug, Clone)]
pub struct OpenAiModelsManager {
    inner: Arc<OpenAiModelsManagerInner>,
}

#[derive(Debug)]
struct OpenAiModelsManagerInner {
    codex_home: PathBuf,
    remote_models: RwLock<Vec<ModelInfo>>,
    fallback_models: Vec<ModelInfo>,
    etag: RwLock<Option<String>>,
    cache_manager: ModelsCacheManager,
    cache_policy: ModelCachePolicy,
    catalog_client_version: Option<&'static str>,
    /// Provider that owns the on-disk cache; `None` is the shared OpenAI file.
    cache_provider: Option<String>,
    /// Provider id recorded alongside the latest successful remote catalog.
    ///
    /// Separate from `cache_provider` because OpenAI keeps the shared cache
    /// file but still needs its provider-scoped remote snapshot recorded.
    catalog_provider_id: Option<String>,
    endpoint_client: SharedModelsEndpointClient,
    auth_manager: Option<SharedModelProviderAuthManager>,
    /// Held while a background refresh runs, so concurrent callers coalesce
    /// into one network request instead of each spawning their own.
    refresh_in_flight: Arc<tokio::sync::Mutex<()>>,
}

/// Static model manager backed by an authoritative in-process catalog.
#[derive(Debug)]
pub struct StaticModelsManager {
    remote_models: Vec<ModelInfo>,
    auth_manager: Option<SharedModelProviderAuthManager>,
}

impl OpenAiModelsManager {
    /// Construct an OpenAI-compatible remote model manager.
    pub fn new(
        codex_home: PathBuf,
        endpoint_client: Arc<dyn ModelsEndpointClient>,
        auth_manager: Option<SharedModelProviderAuthManager>,
    ) -> Self {
        Self::new_with_catalog_contract(
            codex_home,
            endpoint_client,
            auth_manager,
            load_remote_models_from_file().unwrap_or_default(),
            ModelCachePolicy::Enabled,
            Some(crate::OPENAI_MODEL_CATALOG_COMPATIBILITY_VERSION),
            /*cache_provider*/ None,
            /*capability_bearing_catalog*/ false,
        )
    }

    /// Construct a provider-compatible remote model manager with explicit fallback models.
    ///
    /// This path is used for non-OpenAI providers, so no OpenAI catalog compatibility version is
    /// sent and the shared OpenAI catalog cache remains disabled.
    pub fn new_with_fallback_models(
        codex_home: PathBuf,
        endpoint_client: Arc<dyn ModelsEndpointClient>,
        auth_manager: Option<SharedModelProviderAuthManager>,
        fallback_models: Vec<ModelInfo>,
        cache_policy: ModelCachePolicy,
    ) -> Self {
        Self::new_for_provider(
            codex_home,
            endpoint_client,
            auth_manager,
            fallback_models,
            cache_policy,
            /*provider*/ None,
            /*capability_bearing_catalog*/ false,
        )
    }

    /// Construct a provider-scoped manager whose cache is keyed by provider
    /// identity, so switching providers never serves another provider's models.
    ///
    /// `capability_bearing_catalog` marks providers whose catalog carries the
    /// capability bits (`supports_reasoning_summaries`, …) that the cache
    /// schema describes. Only those invalidate entries written before those
    /// bits were persisted.
    pub fn new_for_provider(
        codex_home: PathBuf,
        endpoint_client: Arc<dyn ModelsEndpointClient>,
        auth_manager: Option<SharedModelProviderAuthManager>,
        fallback_models: Vec<ModelInfo>,
        cache_policy: ModelCachePolicy,
        provider: Option<&str>,
        capability_bearing_catalog: bool,
    ) -> Self {
        Self::new_with_catalog_contract(
            codex_home,
            endpoint_client,
            auth_manager,
            fallback_models,
            cache_policy,
            /*catalog_client_version*/ None,
            provider.map(str::to_string),
            capability_bearing_catalog,
        )
    }

    fn new_with_catalog_contract(
        codex_home: PathBuf,
        endpoint_client: Arc<dyn ModelsEndpointClient>,
        auth_manager: Option<SharedModelProviderAuthManager>,
        fallback_models: Vec<ModelInfo>,
        cache_policy: ModelCachePolicy,
        catalog_client_version: Option<&'static str>,
        cache_provider: Option<String>,
        capability_bearing_catalog: bool,
    ) -> Self {
        let cache_path = model_cache_path(&codex_home, cache_provider.as_deref());
        let cache_manager = ModelsCacheManager::new(
            cache_path,
            DEFAULT_MODEL_CACHE_TTL,
            cache_provider.clone(),
            capability_bearing_catalog,
        );
        Self {
            inner: Arc::new(OpenAiModelsManagerInner {
                codex_home: codex_home.clone(),
                remote_models: RwLock::new(fallback_models.clone()),
                fallback_models,
                etag: RwLock::new(None),
                cache_manager,
                cache_policy,
                catalog_client_version,
                catalog_provider_id: cache_provider.clone(),
                cache_provider,
                endpoint_client,
                auth_manager,
                refresh_in_flight: Arc::new(tokio::sync::Mutex::new(())),
            }),
        }
    }

    /// Record the latest successful remote catalog under `provider_id`.
    pub fn with_catalog_provider_id(mut self, provider_id: &str) -> Self {
        Arc::get_mut(&mut self.inner)
            .expect("manager inner is uniquely owned during construction")
            .catalog_provider_id = Some(provider_id.to_string());
        self
    }
}

impl StaticModelsManager {
    /// Construct a static model manager from an authoritative catalog.
    pub fn new(
        auth_manager: Option<SharedModelProviderAuthManager>,
        model_catalog: ModelsResponse,
    ) -> Self {
        Self {
            remote_models: model_catalog.models,
            auth_manager,
        }
    }
}

impl ModelsManager for OpenAiModelsManager {
    fn list_models(
        &self,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'_, Vec<ModelPreset>> {
        list_models_for(
            refresh_strategy,
            self.raw_model_catalog(refresh_strategy),
            |models| self.build_available_models(models),
        )
    }

    fn raw_model_catalog(
        &self,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'_, ModelsResponse> {
        Box::pin(async move {
            if let Err(err) = self.refresh_available_models(refresh_strategy).await {
                error!("failed to refresh available models: {err}");
            }
            ModelsResponse {
                models: self.get_remote_models().await,
            }
        })
    }

    fn try_list_models(&self) -> Result<Vec<ModelPreset>, TryListModelsError> {
        let remote_models = self
            .inner
            .remote_models
            .try_read()
            .map_err(|_| TryListModelsError)?
            .clone();
        Ok(self.build_available_models(remote_models))
    }

    fn list_collaboration_modes(&self) -> Vec<CollaborationModeMask> {
        list_collaboration_modes_for()
    }

    fn get_default_model<'a>(
        &'a self,
        model: &'a Option<String>,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'a, String> {
        get_default_model_for(self, model, refresh_strategy)
    }

    fn get_model_info<'a>(
        &'a self,
        model: &'a str,
        config: &'a ModelsManagerConfig,
    ) -> ModelsManagerFuture<'a, ModelInfo> {
        get_model_info_for(Box::pin(self.get_remote_models()), model, config)
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the refresh guard must stay held across the fetch so refreshes stay single-flight"
    )]
    fn refresh_if_new_etag(&self, etag: String) -> ModelsManagerFuture<'_, ()> {
        Box::pin(async move {
            if self.etag_matches(&etag).await {
                self.renew_cache_ttl_if_current().await;
                return;
            }
            if !self.should_refresh_models().await {
                return;
            }
            // Serialize with any in-flight background refresh, then re-check: the refresh
            // that just finished may already have applied this exact ETag, so a second
            // fetch would only add latency without changing the catalog.
            let _guard = self.inner.refresh_in_flight.lock().await;
            if self.etag_matches(&etag).await {
                self.renew_cache_ttl_if_current().await;
                return;
            }
            if let Err(err) = self.fetch_and_update_models_locked().await {
                error!("failed to refresh available models: {err}");
            }
        })
    }
}

impl OpenAiModelsManager {
    async fn get_remote_models(&self) -> Vec<ModelInfo> {
        self.inner.remote_models.read().await.clone()
    }

    fn build_available_models(&self, remote_models: Vec<ModelInfo>) -> Vec<ModelPreset> {
        build_available_models(
            remote_models,
            self.inner.auth_manager
                .as_ref()
                .is_some_and(|auth_manager| auth_manager.current_auth_uses_codex_backend()),
        )
    }

    /// Refresh available models according to the specified strategy.
    async fn refresh_available_models(&self, refresh_strategy: RefreshStrategy) -> CoreResult<()> {
        if !self.should_refresh_models().await {
            if matches!(
                refresh_strategy,
                RefreshStrategy::Offline | RefreshStrategy::OnlineIfUncached
            ) {
                self.try_load_cache(matches!(
                    refresh_strategy,
                    RefreshStrategy::OnlineIfUncached
                ))
                .await;
            }
            return Ok(());
        }

        match refresh_strategy {
            RefreshStrategy::Offline => {
                // Only try to load from cache, never fetch
                self.try_load_cache(/*allow_stale_refresh*/ false).await;
                Ok(())
            }
            RefreshStrategy::OnlineIfUncached => {
                // Try cache first, fall back to online if unavailable
                if self
                    .try_load_cache(/*allow_stale_refresh*/ true)
                    .await
                {
                    info!("models cache: using cached models for OnlineIfUncached");
                    return Ok(());
                }
                // A servable catalog (bundled fallback or a previously loaded one) means no
                // caller needs to wait on the network: refresh in the background and let the
                // next lookup observe the result. Only an empty catalog has nothing to serve,
                // so that case keeps the blocking fetch.
                if self.inner.remote_models.read().await.is_empty() {
                    info!("models cache: cache miss with empty catalog, fetching remote models");
                    return self.fetch_and_update_models().await;
                }
                info!("models cache: cache miss, scheduling a background refresh");
                if self.schedule_background_refresh() {
                    Ok(())
                } else {
                    // No async runtime can own the task, so keep the refresh instead of
                    // dropping it.
                    info!("models cache: no async runtime, fetching remote models inline");
                    self.fetch_and_update_models().await
                }
            }
            RefreshStrategy::Online => {
                // Always fetch from network
                self.fetch_and_update_models().await
            }
        }
    }

    /// Start one background refresh and return without waiting for the network.
    ///
    /// The owned lock guard lives inside the spawned task, so the refresh stays
    /// single-flight until the fetch finishes and concurrent callers coalesce
    /// into one request. The next caller retries after a failure instead of
    /// assuming the catalog is current.
    fn schedule_background_refresh(&self) -> bool {
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return false;
        };
        let refresh_lock = Arc::clone(&self.inner.refresh_in_flight);
        let Ok(guard) = refresh_lock.try_lock_owned() else {
            info!("models cache: refresh already in flight");
            return true;
        };
        let this = self.clone();
        handle.spawn(async move {
            let _guard = guard;
            if let Err(err) = this.fetch_and_update_models_locked().await {
                error!("failed to refresh available models: {err}");
            }
        });
        true
    }

    /// Fetch the catalog, serialized against every other real network refresh.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the refresh guard must stay held across the fetch so refreshes stay single-flight"
    )]
    async fn fetch_and_update_models(&self) -> CoreResult<()> {
        let _guard = self.inner.refresh_in_flight.lock().await;
        self.fetch_and_update_models_locked().await
    }

    /// Fetch body; callers must already hold `refresh_in_flight`.
    async fn fetch_and_update_models_locked(&self) -> CoreResult<()> {
        let client_version = self.inner.catalog_client_version;
        let (models, etag) = self.inner.endpoint_client.list_models(client_version).await?;
        let slugs = models
            .iter()
            .map(|model| model.slug.clone())
            .collect::<Vec<_>>();
        if let Some(provider_id) = self.inner.catalog_provider_id.as_deref() {
            crate::remote_catalog::record_remote_model_catalog(
                &self.inner.codex_home,
                provider_id,
                slugs,
            );
        }
        self.apply_remote_models(models.clone()).await;
        *self.inner.etag.write().await = etag.clone();
        if self.inner.cache_policy == ModelCachePolicy::Enabled {
            self.inner.cache_manager
                .persist_cache(&models, etag, client_version.map(str::to_string))
                .await;
        }
        Ok(())
    }

    /// Wait until no background refresh is running.
    ///
    /// The refresh task holds the lock guard for its whole lifetime, so
    /// acquiring it proves the catalog has been applied. Test-only: production
    /// paths must never wait on a background refresh.
    #[cfg(test)]
    async fn wait_for_background_refresh(&self) {
        let _guard = self.inner.refresh_in_flight.lock().await;
    }

    async fn should_refresh_models(&self) -> bool {
        self.inner.endpoint_client.supports_provider_catalog()
            || self.inner.endpoint_client.uses_codex_backend().await
            || self.inner.endpoint_client.has_command_auth()
    }

    #[cfg(test)]
    async fn get_etag(&self) -> Option<String> {
        self.inner.etag.read().await.clone()
    }

    /// Whether the catalog currently in memory was fetched with `etag`.
    async fn etag_matches(&self, etag: &str) -> bool {
        self.inner
            .etag
            .read()
            .await
            .as_deref()
            .is_some_and(|current| current == etag)
    }

    /// Renew the shared cache TTL when the on-disk entry is still current.
    async fn renew_cache_ttl_if_current(&self) {
        if self.inner.cache_policy == ModelCachePolicy::Enabled
            && let Err(err) = self
                .inner
                .cache_manager
                .renew_cache_ttl(self.inner.catalog_client_version)
                .await
        {
            error!("failed to renew cache TTL: {err}");
        }
    }

    /// Replace the cached remote models and rebuild the derived presets list.
    async fn apply_remote_models(&self, models: Vec<ModelInfo>) {
        // Use the remote models list as the source of truth if it contains at least one
        // non-hidden model and the user is using ChatGPT auth.
        let should_use_remote_models_only = !models.is_empty()
            && models
                .iter()
                .any(|model| model.visibility == ModelVisibility::List)
            && self.inner.auth_manager.as_ref().is_some_and(|auth_manager| {
                matches!(
                    auth_manager.auth_mode(),
                    Some(AuthMode::Chatgpt | AuthMode::ChatgptAuthTokens)
                )
            });
        if should_use_remote_models_only {
            *self.inner.remote_models.write().await = models;
            return;
        }

        let mut existing_models = self.inner.fallback_models.clone();
        for model in models {
            if let Some(existing_index) = existing_models
                .iter()
                .position(|existing| existing.slug == model.slug)
            {
                let fallback = existing_models[existing_index].clone();
                existing_models[existing_index] = with_fallback_prompt(model, &fallback);
            } else {
                existing_models.push(model);
            }
        }
        *self.inner.remote_models.write().await = existing_models;
    }

    /// Attempt to satisfy the refresh from the cache when it matches the provider and TTL.
    ///
    /// `allow_stale_refresh` controls what a stale (TTL-expired) hit does: when
    /// true a background refresh is scheduled; when false (e.g. `Offline`) the
    /// stale entry is served without any network request.
    async fn try_load_cache(&self, allow_stale_refresh: bool) -> bool {
        if self.inner.cache_policy == ModelCachePolicy::Disabled {
            info!("models cache: disabled for provider");
            return false;
        }

        let _timer =
            otel::start_global_timer("codex.remote_models.load_cache.duration_ms", &[]);
        let client_version = self.inner.catalog_client_version;
        info!(
            client_version = ?client_version,
            provider = ?self.inner.cache_provider,
            "models cache: evaluating cache eligibility"
        );
        // Stale-while-revalidate: prefer a fresh entry, but fall back to an
        // expired one so an outage in the catalog endpoint does not drop a
        // previously fetched catalog back to the bundled defaults. A stale hit
        // still schedules a background refresh below.
        let (cache, stale) = match self.inner.cache_manager.load_fresh(client_version).await {
            Some(cache) => (cache, false),
            None => match self.inner.cache_manager.load_stale(client_version).await {
                Some(cache) => (cache, true),
                None => {
                    info!("models cache: no usable cache entry");
                    return false;
                }
            },
        };
        let models_count = cache.models.len();
        let etag = cache.etag;
        let models = cache.models;
        *self.inner.etag.write().await = etag.clone();
        self.apply_remote_models(models).await;
        info!(
            models_count,
            etag = ?etag,
            stale,
            "models cache: cache entry applied"
        );
        if stale && allow_stale_refresh {
            // Serving stale data must never become a permanent substitute for a
            // real refresh: schedule one now so the next lookup can observe a
            // current catalog.
            if !self.schedule_background_refresh() {
                info!("models cache: no async runtime, fetching remote models inline");
                let _ = self.fetch_and_update_models().await;
            }
        }
        true
    }
}

/// Providers that only serve model metadata may omit the prompt. Keep the
/// bundled prompt in that case so a remote catalog cannot blank out the
/// harness system instructions.
fn with_fallback_prompt(mut model: ModelInfo, fallback: &ModelInfo) -> ModelInfo {
    if model
        .get_model_instructions(/*personality*/ None)
        .trim()
        .is_empty()
    {
        model.base_instructions = fallback.base_instructions.clone();
        model.model_messages = fallback.model_messages.clone();
    }
    model
}

impl ModelsManager for StaticModelsManager {
    fn list_models(
        &self,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'_, Vec<ModelPreset>> {
        list_models_for(
            refresh_strategy,
            self.raw_model_catalog(refresh_strategy),
            |models| self.build_available_models(models),
        )
    }

    fn raw_model_catalog(
        &self,
        _refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'_, ModelsResponse> {
        Box::pin(async move {
            ModelsResponse {
                models: self.get_remote_models().await,
            }
        })
    }

    fn try_list_models(&self) -> Result<Vec<ModelPreset>, TryListModelsError> {
        Ok(self.build_available_models(self.remote_models.clone()))
    }

    fn list_collaboration_modes(&self) -> Vec<CollaborationModeMask> {
        list_collaboration_modes_for()
    }

    fn get_default_model<'a>(
        &'a self,
        model: &'a Option<String>,
        refresh_strategy: RefreshStrategy,
    ) -> ModelsManagerFuture<'a, String> {
        get_default_model_for(self, model, refresh_strategy)
    }

    fn get_model_info<'a>(
        &'a self,
        model: &'a str,
        config: &'a ModelsManagerConfig,
    ) -> ModelsManagerFuture<'a, ModelInfo> {
        get_model_info_for(Box::pin(self.get_remote_models()), model, config)
    }

    fn refresh_if_new_etag(&self, _etag: String) -> ModelsManagerFuture<'_, ()> {
        Box::pin(async {})
    }
}

impl StaticModelsManager {
    async fn get_remote_models(&self) -> Vec<ModelInfo> {
        self.remote_models.clone()
    }

    fn build_available_models(&self, remote_models: Vec<ModelInfo>) -> Vec<ModelPreset> {
        build_available_models(
            remote_models,
            self.auth_manager
                .as_ref()
                .is_some_and(|auth_manager| auth_manager.current_auth_uses_codex_backend()),
        )
    }
}

fn load_remote_models_from_file() -> Result<Vec<ModelInfo>, std::io::Error> {
    Ok(crate::bundled_models_response()?.models)
}

pub(crate) fn default_model_from_available(available: &[ModelPreset]) -> String {
    available
        .iter()
        .find(|model| model.is_default)
        .or_else(|| available.first())
        .map(|model| model.model.clone())
        .unwrap_or_default()
}

fn build_available_models(
    mut remote_models: Vec<ModelInfo>,
    uses_codex_backend: bool,
) -> Vec<ModelPreset> {
    remote_models.sort_by_key(|a| a.priority);

    let mut presets: Vec<ModelPreset> = remote_models.into_iter().map(Into::into).collect();
    presets = ModelPreset::filter_by_auth(presets, uses_codex_backend);

    ModelPreset::mark_default_by_picker_visibility(&mut presets);

    presets
}

fn list_models_for<'a, F>(
    refresh_strategy: RefreshStrategy,
    raw_model_catalog: ModelsManagerFuture<'a, ModelsResponse>,
    build_available_models: F,
) -> ModelsManagerFuture<'a, Vec<ModelPreset>>
where
    F: FnOnce(Vec<ModelInfo>) -> Vec<ModelPreset> + Send + 'a,
{
    Box::pin(
        async move {
            let catalog = raw_model_catalog.await;
            build_available_models(catalog.models)
        }
        .instrument(tracing::info_span!(
            "list_models",
            refresh_strategy = %refresh_strategy
        )),
    )
}

fn list_collaboration_modes_for() -> Vec<CollaborationModeMask> {
    builtin_collaboration_mode_presets()
}

fn get_default_model_for<'a>(
    manager: &'a dyn ModelsManager,
    model: &'a Option<String>,
    refresh_strategy: RefreshStrategy,
) -> ModelsManagerFuture<'a, String> {
    Box::pin(
        async move {
            if let Some(model) = model.as_ref() {
                return model.to_string();
            }
            default_model_from_available(&manager.list_models(refresh_strategy).await)
        }
        .instrument(tracing::info_span!(
            "get_default_model",
            model.provided = model.is_some(),
            refresh_strategy = %refresh_strategy
        )),
    )
}

fn get_model_info_for<'a>(
    remote_models: ModelsManagerFuture<'a, Vec<ModelInfo>>,
    model: &'a str,
    config: &'a ModelsManagerConfig,
) -> ModelsManagerFuture<'a, ModelInfo> {
    Box::pin(
        async move {
            let remote_models = remote_models.await;
            construct_model_info_from_candidates(model, &remote_models, config)
        }
        .instrument(tracing::info_span!("get_model_info", model = model)),
    )
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;

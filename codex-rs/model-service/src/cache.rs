use chrono::DateTime;
use chrono::Utc;
use protocol::openai_models::ModelInfo;
use serde::Deserialize;
use serde::Serialize;
use std::io;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::Duration;
use tokio::fs;
use tracing::error;
use tracing::info;

/// Manages loading and saving of models cache to disk.
#[derive(Debug)]
pub(crate) struct ModelsCacheManager {
    cache_path: PathBuf,
    cache_ttl: Duration,
    /// Provider identity that owns this cache file. `None` is the OpenAI
    /// shared file, which predates provider scoping.
    provider: Option<String>,
    /// Whether entries must carry the current schema version.
    ///
    /// Only providers whose catalog carries capability bits the schema
    /// describes (sparse-default providers) need this; other provider caches
    /// keep their pre-existing semantics and are not invalidated on upgrade.
    require_schema_version: bool,
}

/// On-disk schema version for provider-scoped caches.
///
/// Bump this whenever the persisted `ModelInfo` semantics change in a way that
/// makes older entries misleading. Entries without the current version are
/// treated as a miss so an upgrade cannot keep serving stale capability bits.
pub(crate) const PROVIDER_CACHE_SCHEMA_VERSION: u32 = 2;

impl ModelsCacheManager {
    /// Create a new cache manager with the given path and TTL.
    pub(crate) fn new(
        cache_path: PathBuf,
        cache_ttl: Duration,
        provider: Option<String>,
        require_schema_version: bool,
    ) -> Self {
        Self {
            cache_path,
            cache_ttl,
            provider,
            require_schema_version,
        }
    }

    /// Attempt to load a fresh cache entry. Returns `None` if the cache doesn't exist or is stale.
    pub(crate) async fn load_fresh(&self, expected_version: Option<&str>) -> Option<ModelsCache> {
        let cache = self.load_validated(expected_version).await?;
        if !cache.is_fresh(self.cache_ttl) {
            info!(
                cache_path = %self.cache_path.display(),
                cache_ttl_secs = self.cache_ttl.as_secs(),
                fetched_at = %cache.fetched_at,
                "models cache: cache is stale"
            );
            return None;
        }
        info!(
            cache_path = %self.cache_path.display(),
            cache_ttl_secs = self.cache_ttl.as_secs(),
            "models cache: cache hit"
        );
        Some(cache)
    }

    /// Attempt to load a cache entry regardless of its TTL.
    ///
    /// Applies the same provider/schema/client-version validation as
    /// [`Self::load_fresh`], but ignores staleness. Used as a stale-while-
    /// revalidate fallback so an expired catalog keeps serving while a
    /// background refresh runs.
    pub(crate) async fn load_stale(&self, expected_version: Option<&str>) -> Option<ModelsCache> {
        let cache = self.load_validated(expected_version).await?;
        info!(
            cache_path = %self.cache_path.display(),
            fetched_at = %cache.fetched_at,
            "models cache: serving stale entry"
        );
        Some(cache)
    }

    /// Load and validate a cache entry, ignoring its TTL.
    ///
    /// Shared by `load_fresh` and `load_stale` so both paths apply the same
    /// provider, schema, and client-version checks.
    async fn load_validated(&self, expected_version: Option<&str>) -> Option<ModelsCache> {
        info!(
                cache_path = %self.cache_path.display(),
                expected_version = ?expected_version,
                provider = ?self.provider,
            "models cache: attempting load"
        );
        let cache = match self.load().await {
            Ok(cache) => cache?,
            Err(err) => {
                error!("failed to load models cache: {err}");
                return None;
            }
        };
        info!(
            cache_path = %self.cache_path.display(),
            cached_version = ?cache.client_version,
            fetched_at = %cache.fetched_at,
            "models cache: loaded cache file"
        );
        if cache.provider.as_deref() != self.provider.as_deref() {
            info!(
                cache_path = %self.cache_path.display(),
                expected_provider = ?self.provider,
                cached_provider = ?cache.provider,
                "models cache: cache provider mismatch"
            );
            return None;
        }
        if let Some(reason) = self.schema_mismatch(&cache) {
            info!(
                cache_path = %self.cache_path.display(),
                reason,
                "models cache: cache schema mismatch"
            );
            return None;
        }
        if let Some(expected_version) = expected_version
            && cache.client_version.as_deref() != Some(expected_version)
        {
            info!(
                cache_path = %self.cache_path.display(),
                expected_version,
                cached_version = ?cache.client_version,
                "models cache: cache version mismatch"
            );
            return None;
        }
        Some(cache)
    }

    /// Persist the cache to disk, creating parent directories as needed.
    pub(crate) async fn persist_cache(
        &self,
        models: &[ModelInfo],
        etag: Option<String>,
        client_version: Option<String>,
    ) {
        let cache = ModelsCache {
            fetched_at: Utc::now(),
            etag,
            client_version,
            provider: self.provider.clone(),
            schema_version: self
                .require_schema_version
                .then_some(PROVIDER_CACHE_SCHEMA_VERSION),
            models: models.to_vec(),
        };
        if let Err(err) = self.save_internal(&cache).await {
            error!("failed to write models cache: {err}");
        }
    }

    /// Renew the cache TTL by updating the fetched_at timestamp to now.
    pub(crate) async fn renew_cache_ttl(&self, expected_version: Option<&str>) -> io::Result<()> {
        let mut cache = match self.load().await? {
            Some(cache) => cache,
            None => return Err(io::Error::new(ErrorKind::NotFound, "cache not found")),
        };
        if cache.provider.as_deref() != self.provider.as_deref() {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "cache provider mismatch",
            ));
        }
        if self.schema_mismatch(&cache).is_some() {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "cache schema mismatch",
            ));
        }
        if let Some(expected_version) = expected_version
            && cache.client_version.as_deref() != Some(expected_version)
        {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "cache client version mismatch",
            ));
        }
        cache.fetched_at = Utc::now();
        self.save_internal(&cache).await
    }

    async fn load(&self) -> io::Result<Option<ModelsCache>> {
        match fs::read(&self.cache_path).await {
            Ok(contents) => {
                let cache = serde_json::from_slice(&contents)
                    .map_err(|err| io::Error::new(ErrorKind::InvalidData, err.to_string()))?;
                Ok(Some(cache))
            }
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Returns a reason when a loaded entry predates the current schema.
    ///
    /// Provider-scoped caches must carry the current schema version; an entry
    /// written before capability bits were persisted would otherwise keep
    /// serving `supports_reasoning_summaries = false` after an upgrade.
    fn schema_mismatch(&self, cache: &ModelsCache) -> Option<&'static str> {
        if !self.require_schema_version {
            // The shared OpenAI file predates provider scoping, and providers
            // whose catalog does not carry these capability bits have nothing
            // to migrate.
            return None;
        }
        match cache.schema_version {
            Some(version) if version == PROVIDER_CACHE_SCHEMA_VERSION => None,
            Some(_) => Some("unsupported schema version"),
            None => Some("missing schema version"),
        }
    }

    async fn save_internal(&self, cache: &ModelsCache) -> io::Result<()> {
        if let Some(parent) = self.cache_path.parent() {
            fs::create_dir_all(parent).await?;
        }
        let json = serde_json::to_vec_pretty(cache)
            .map_err(|err| io::Error::new(ErrorKind::InvalidData, err.to_string()))?;
        // Write a sibling temp file and rename so a crash or concurrent reader
        // never observes a half-written cache file. `rename` is atomic on the
        // same filesystem, and the temp file is cleaned up on failure.
        let temp_path = self.cache_path.with_extension(format!(
            "json.tmp.{}",
            uuid::Uuid::new_v4().simple()
        ));
        if let Err(err) = fs::write(&temp_path, &json).await {
            let _ = fs::remove_file(&temp_path).await;
            return Err(err);
        }
        if let Err(err) = fs::rename(&temp_path, &self.cache_path).await {
            let _ = fs::remove_file(&temp_path).await;
            return Err(err);
        }
        Ok(())
    }

    #[cfg(test)]
    /// Manipulate cache file for testing. Allows setting a custom fetched_at timestamp.
    pub(crate) async fn manipulate_cache_for_test<F>(&self, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut DateTime<Utc>),
    {
        let mut cache = match self.load().await? {
            Some(cache) => cache,
            None => return Err(io::Error::new(ErrorKind::NotFound, "cache not found")),
        };
        f(&mut cache.fetched_at);
        self.save_internal(&cache).await
    }

    #[cfg(test)]
    /// Mutate the full cache contents for testing.
    pub(crate) async fn mutate_cache_for_test<F>(&self, f: F) -> io::Result<()>
    where
        F: FnOnce(&mut ModelsCache),
    {
        let mut cache = match self.load().await? {
            Some(cache) => cache,
            None => return Err(io::Error::new(ErrorKind::NotFound, "cache not found")),
        };
        f(&mut cache);
        self.save_internal(&cache).await
    }
}

/// Serialized snapshot of models and metadata cached on disk.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct ModelsCache {
    pub(crate) fetched_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) client_version: Option<String>,
    /// Owning provider. Absent in legacy OpenAI caches written before provider
    /// scoping, which therefore never match a scoped provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) provider: Option<String>,
    /// Persisted model-schema version. Absent in entries written before
    /// capability bits were stored, which are therefore treated as a miss.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) schema_version: Option<u32>,
    pub(crate) models: Vec<ModelInfo>,
}

impl ModelsCache {
    /// Returns `true` when the cache entry has not exceeded the configured TTL.
    fn is_fresh(&self, ttl: Duration) -> bool {
        if ttl.is_zero() {
            return false;
        }
        let Ok(ttl_duration) = chrono::Duration::from_std(ttl) else {
            return false;
        };
        let age = Utc::now().signed_duration_since(self.fetched_at);
        age <= ttl_duration
    }
}

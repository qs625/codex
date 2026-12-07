use std::collections::HashMap;
use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::RwLock;

use async_utils::single_flight::SingleFlight;
use file_system::ExecutorFileSystem;
use utils_absolute_path::AbsolutePathBuf;
use futures::StreamExt;
use protocol::protocol::Product;
use protocol::protocol::SkillScope;
use tracing::info;

use crate::config_rules::resolve_disabled_skill_paths;
use crate::config_rules::skill_config_rules_from_stack;
use crate::loader::SkillRoot;
use crate::loader::RootSkillScan;
use crate::loader::assemble_skill_outcome;
use crate::loader::scan_skill_root;
use crate::loader::skill_roots_for_scope;
use crate::system::install_system_skills;
use crate::system::uninstall_system_skills;
use skill_service_api::SkillLoadOutcome;
use skill_service_api::SkillServiceApi;
use skill_service_api::SkillServiceApiFuture;
use skill_service_api::SkillsLoadInput;
use skill_service_api::build_implicit_skill_path_indexes;
use skill_service_api::bundled_skills_enabled_from_stack;
use skill_service_api::config_rules::SkillConfigRules;
use skill_service_api::phase_trace_enabled;

/// How many skill roots are walked at once across the whole process.
///
/// Each root is an independent directory tree, and the per-root results are
/// folded back in input order, so this changes only wall-clock time, never the
/// outcome. The bound is process-global rather than per load: several
/// `SkillService` instances (one per session) can cold-load at once, and a
/// per-load bound would multiply into `bound × concurrent loads` directory
/// walks. A single global permit pool keeps the total walk concurrency flat no
/// matter how many sessions miss the cache together. Kept modest so a cold load
/// cannot saturate the filesystem; the individual reads run on the blocking
/// pool, so this only bounds how many root walks are in flight at once.
const ROOT_SCAN_GLOBAL_CONCURRENCY: usize = 4;

/// Process-wide bound on concurrent root directory walks.
///
/// Lazily initialised so tests and production share the same pool without a
/// constructor argument. `Semaphore` is `Send + Sync`, so a `static` handle is
/// safe to share across every `SkillService` instance and task.
fn root_scan_semaphore() -> &'static tokio::sync::Semaphore {
    static SEMAPHORE: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    SEMAPHORE.get_or_init(|| tokio::sync::Semaphore::new(ROOT_SCAN_GLOBAL_CONCURRENCY))
}

enum SkillsForConfigPhase {
    SkillRootsForConfig,
    SkillConfigRules,
    CacheKey,
    CacheMissLookup,
}

/// Zero-overhead unless opt-in phase diagnostics are enabled: the gate is one
/// relaxed atomic load and no clock is read when it returns false.
struct SkillsForConfigPhases {
    enabled: bool,
    started: Option<std::time::Instant>,
    lap: Option<std::time::Instant>,
    skill_roots_for_config: Option<std::time::Duration>,
    skill_config_rules: Option<std::time::Duration>,
    cache_key: Option<std::time::Duration>,
    cache_lookup: Option<std::time::Duration>,
}

impl SkillsForConfigPhases {
    fn start() -> Self {
        let enabled = phase_trace_enabled();
        let started = enabled.then(std::time::Instant::now);
        Self {
            enabled,
            started,
            lap: started,
            skill_roots_for_config: None,
            skill_config_rules: None,
            cache_key: None,
            cache_lookup: None,
        }
    }

    fn mark(&mut self, phase: SkillsForConfigPhase) {
        let Some(started) = self.lap else {
            return;
        };
        let elapsed = started.elapsed();
        self.lap = Some(std::time::Instant::now());
        match phase {
            SkillsForConfigPhase::SkillRootsForConfig => {
                self.skill_roots_for_config = Some(elapsed)
            }
            SkillsForConfigPhase::SkillConfigRules => self.skill_config_rules = Some(elapsed),
            SkillsForConfigPhase::CacheKey => self.cache_key = Some(elapsed),
            SkillsForConfigPhase::CacheMissLookup => self.cache_lookup = Some(elapsed),
        }
    }

    fn finish(&self, cache_hit: bool) {
        if !self.enabled {
            return;
        }
        let ms = |value: Option<std::time::Duration>| {
            value.map(|duration| duration.as_secs_f64() * 1000.0)
        };
        let total = self.started.map(|started| started.elapsed());
        let load = self.started.and_then(|_| {
            let named = [
                self.skill_roots_for_config,
                self.skill_config_rules,
                self.cache_key,
                self.cache_lookup,
            ]
            .into_iter()
            .flatten()
            .sum::<std::time::Duration>();
            total.map(|total| total.saturating_sub(named))
        });
        tracing::info!(
            target: "app_server.performance",
            event = "skills_for_config_phases",
            cache_hit,
            total_ms = ms(total),
            skill_roots_for_config_ms = ms(self.skill_roots_for_config),
            skill_config_rules_ms = ms(self.skill_config_rules),
            cache_key_ms = ms(self.cache_key),
            cache_lookup_ms = ms(self.cache_lookup),
            load_config_outcome_ms = ms(load),
            "skills_for_config phase timing"
        );
    }
}

pub struct SkillService {
    codex_home: AbsolutePathBuf,
    restriction_product: Option<Product>,
    cache_by_cwd: RwLock<HashMap<AbsolutePathBuf, CachedCwdOutcome>>,
    cache_by_config: RwLock<HashMap<ConfigSkillsCacheKey, SkillLoadOutcome>>,
    // Per-root raw discovery results. A different full key (a new cwd, or a
    // different plugin root set) still reuses the walk for every root it shares
    // with an earlier load, instead of re-walking the whole directory tree.
    root_scans: RwLock<HashMap<RootScanCacheKey, Arc<RootSkillScan>>>,
    // Coalesces concurrent cold config-keyed loads so parallel first-time
    // readers run the full skill scan once instead of each scanning the roots.
    in_flight_config_loads: SingleFlight<ConfigSkillsCacheKey, SkillLoadOutcome, ()>,
    // Coalesces concurrent walks of the same root across *different* full cache
    // keys (for example distinct cwds that share the user/system/plugin roots).
    // Without this, N cold loads that miss the per-root cache each walk every
    // shared root, so a shared root is traversed up to N times at once.
    in_flight_root_scans: SingleFlight<RootScanCacheKey, RootSkillScan, ()>,
    // Counts real cold config-keyed loads so tests can prove concurrency
    // coalescing. Compiled only for tests, so it adds no production cost.
    #[cfg(any(test, feature = "test-support"))]
    load_config_outcome_count: std::sync::atomic::AtomicUsize,
    // Counts real per-root directory walks, so tests can prove a later load
    // reused cached roots instead of re-walking them.
    #[cfg(any(test, feature = "test-support"))]
    root_scan_count: std::sync::atomic::AtomicUsize,
    // Live and peak counts of concurrent root walks, so tests can prove the
    // process-wide semaphore actually bounds in-flight walks. Test-only.
    #[cfg(any(test, feature = "test-support"))]
    root_scan_in_flight: std::sync::atomic::AtomicUsize,
    #[cfg(any(test, feature = "test-support"))]
    root_scan_peak: std::sync::atomic::AtomicUsize,
    // When set, `load_config_outcome` blocks until the gate flips to `true`.
    // Test-only; no production cost.
    #[cfg(test)]
    test_load_gate: RwLock<Option<tokio::sync::watch::Receiver<bool>>>,
    // When set, `scan_root_bounded` blocks until the gate flips to `true`.
    // Lets a test force two loads to overlap inside the walk so single-flight
    // coalescing is provable rather than timing-dependent. Test-only.
    #[cfg(test)]
    test_root_scan_gate: RwLock<Option<tokio::sync::watch::Receiver<bool>>>,
    // Number of walks currently parked on `test_root_scan_gate`. Lets a test
    // wait deterministically for the desired overlap instead of sleeping.
    // Test-only.
    #[cfg(test)]
    test_root_scan_gated_waiters: std::sync::atomic::AtomicUsize,
    // Pins `$HOME` for the measurement harness so a run never touches the real
    // `~/.agents/skills`. Test-only.
    #[cfg(test)]
    test_home_dir: RwLock<Option<AbsolutePathBuf>>,
    // Cold-load breakdown counters used by the measurement harness. Compiled
    // only for tests, so production pays nothing.
    #[cfg(test)]
    scan_perf: SkillScanPerf,
}

/// Test-only cold-load breakdown.
///
/// Splits a cold config-keyed load into the four candidate cost centres so a
/// harness can attribute wall-clock time instead of guessing:
/// directory walk, semaphore queueing, assembly (assemble + product filter +
/// disabled paths + finalize), and the config-cache write lock.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct SkillScanPerf {
    pub(crate) walks: std::sync::atomic::AtomicUsize,
    pub(crate) walk_nanos: std::sync::atomic::AtomicU64,
    pub(crate) semaphore_wait_nanos: std::sync::atomic::AtomicU64,
    pub(crate) assembly_nanos: std::sync::atomic::AtomicU64,
    pub(crate) assembled_skills: std::sync::atomic::AtomicUsize,
    pub(crate) cache_write_wait_nanos: std::sync::atomic::AtomicU64,
    pub(crate) cache_writes: std::sync::atomic::AtomicUsize,
    /// Wall time each load spent in the scan phase (the root-walk `collect`),
    /// including semaphore queueing. Per-load values let a harness separate the
    /// walk critical path from CPU-bound assembly contention.
    pub(crate) load_scan_phase_nanos: std::sync::Mutex<Vec<u64>>,
    /// Every root path actually walked, in order. Lets a harness prove which
    /// shared roots single-flight coalesced and which were walked per key.
    pub(crate) walk_paths: std::sync::Mutex<Vec<std::path::PathBuf>>,
    /// `(path, nanos)` for every walk, so a harness can find the straggler root.
    pub(crate) walk_durations: std::sync::Mutex<Vec<(std::path::PathBuf, u64)>>,
}

#[cfg(test)]
impl SkillScanPerf {
    fn add_nanos(counter: &std::sync::atomic::AtomicU64, elapsed: std::time::Duration) {
        counter.fetch_add(
            elapsed.as_nanos().min(u64::MAX as u128) as u64,
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    pub(crate) fn reset(&self) {
        use std::sync::atomic::Ordering::Relaxed;
        self.walks.store(0, Relaxed);
        self.walk_nanos.store(0, Relaxed);
        self.semaphore_wait_nanos.store(0, Relaxed);
        self.assembly_nanos.store(0, Relaxed);
        self.assembled_skills.store(0, Relaxed);
        self.cache_write_wait_nanos.store(0, Relaxed);
        self.cache_writes.store(0, Relaxed);
        self.load_scan_phase_nanos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.walk_paths
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        self.walk_durations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
    }
}

/// A cwd-keyed cached load plus the roots it scanned.
///
/// The roots are kept separately because [`SkillLoadOutcome::skill_roots`]
/// only lists roots that produced at least one skill; invalidation must also
/// cover roots that were scanned and came back empty, or a later SKILL.md
/// added there would never be picked up.
struct CachedCwdOutcome {
    outcome: SkillLoadOutcome,
    scanned_roots: Vec<AbsolutePathBuf>,
}

impl SkillService {
    pub fn new(codex_home: AbsolutePathBuf, bundled_skills_enabled: bool) -> Self {
        Self::new_with_restriction_product(codex_home, bundled_skills_enabled, Some(Product::Codex))
    }

    pub fn new_with_restriction_product(
        codex_home: AbsolutePathBuf,
        bundled_skills_enabled: bool,
        restriction_product: Option<Product>,
    ) -> Self {
        let manager = Self {
            codex_home,
            restriction_product,
            cache_by_cwd: RwLock::new(HashMap::new()),
            cache_by_config: RwLock::new(HashMap::new()),
            root_scans: RwLock::new(HashMap::new()),
            in_flight_config_loads: SingleFlight::default(),
            in_flight_root_scans: SingleFlight::default(),
            #[cfg(any(test, feature = "test-support"))]
            load_config_outcome_count: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(any(test, feature = "test-support"))]
            root_scan_count: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(any(test, feature = "test-support"))]
            root_scan_in_flight: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(any(test, feature = "test-support"))]
            root_scan_peak: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            test_load_gate: RwLock::new(None),
            #[cfg(test)]
            test_root_scan_gate: RwLock::new(None),
            #[cfg(test)]
            test_root_scan_gated_waiters: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(test)]
            test_home_dir: RwLock::new(None),
            #[cfg(test)]
            scan_perf: SkillScanPerf::default(),
        };
        if !bundled_skills_enabled {
            // The loader caches bundled skills under `skills/.system`. Clearing that directory is
            // best-effort cleanup; root selection still enforces the config even if removal fails.
            uninstall_system_skills(&manager.codex_home);
        } else if let Err(err) = install_system_skills(&manager.codex_home) {
            tracing::error!("failed to install system skills: {err}");
        }
        manager
    }

    /// Load skills for an already-constructed [`Config`], avoiding any additional config-layer
    /// loading.
    ///
    /// This path uses a cache keyed by the effective skill-relevant config state rather than just
    /// cwd so role-local and session-local skill overrides cannot bleed across sessions that happen
    /// to share a directory.
    pub async fn skills_for_config(
        &self,
        input: &SkillsLoadInput,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillLoadOutcome {
        let mut phases = SkillsForConfigPhases::start();

        let roots = self.skill_roots_for_config(input, fs).await;
        phases.mark(SkillsForConfigPhase::SkillRootsForConfig);
        let skill_config_rules = skill_config_rules_from_stack(&input.discovery_layer_stack());
        phases.mark(SkillsForConfigPhase::SkillConfigRules);
        // The scan key covers only what decides which files are traversed:
        // roots and the `[skills]` config rules. The allowlist narrows which
        // skills are usable but does not change what the walk finds, so it is
        // applied to the cached scan result afterwards (see `apply_allowlist`).
        // Keeping it out of the key lets a role/session with a different
        // allowlist reuse the same scan instead of re-walking every root.
        let cache_key = config_skills_cache_key(&roots, &skill_config_rules);
        phases.mark(SkillsForConfigPhase::CacheKey);
        if let Some(outcome) = self.cached_outcome_for_config(&cache_key) {
            phases.finish(/*cache_hit*/ true);
            return apply_allowlist(outcome, input.allowlist_patterns.as_deref());
        }
        phases.mark(SkillsForConfigPhase::CacheMissLookup);

        // Coalesce concurrent cold loads for the same key so parallel first-time
        // readers run the full scan once. The cache write happens inside the
        // leader before it publishes, so a waiter always observes the same
        // result the cache will hold. The shared value is the *unfiltered*
        // scan; each caller narrows it with its own allowlist below.
        let loaded = self
            .in_flight_config_loads
            .run(cache_key.clone(), || async {
                Ok::<_, ()>(
                    self.load_config_outcome(
                        cache_key,
                        roots,
                        &skill_config_rules,
                    )
                    .await,
                )
            })
            .await;
        phases.finish(/*cache_hit*/ false);
        // `load_config_outcome` embeds per-skill errors in the outcome and never
        // returns `Err`, so the `E = ()` result is always `Ok`.
        let scanned = Arc::unwrap_or_clone(loaded.expect("config skill load never returns Err"));
        apply_allowlist(scanned, input.allowlist_patterns.as_deref())
    }

    /// Run one real cold config-keyed scan and publish it into the cache.
    ///
    /// The result is *not* narrowed by any allowlist; callers apply that
    /// separately so the scan can be shared across allowlists.
    async fn load_config_outcome(
        &self,
        cache_key: ConfigSkillsCacheKey,
        roots: Vec<SkillRoot>,
        skill_config_rules: &SkillConfigRules,
    ) -> SkillLoadOutcome {
        #[cfg(any(test, feature = "test-support"))]
        self.load_config_outcome_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        #[cfg(test)]
        {
            let mut gate = match self.test_load_gate.read() {
                Ok(gate) => gate.clone(),
                Err(err) => err.into_inner().clone(),
            };
            if let Some(gate_rx) = gate.as_mut() {
                // Wait until the test opens the gate; a dropped sender also
                // releases the load so a test cannot hang the suite.
                let _ = gate_rx.wait_for(|open| *open).await;
            }
        }
        let outcome = self
            // The config-keyed miss is a real cold load; reuse any per-root
            // scans already cached for the roots it shares with earlier loads.
            .scan_skill_outcome(roots, skill_config_rules, /*refresh_roots*/ false)
            .await;
        #[cfg(test)]
        let cache_write_started = std::time::Instant::now();
        let mut cache = self
            .cache_by_config
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        #[cfg(test)]
        {
            SkillScanPerf::add_nanos(
                &self.scan_perf.cache_write_wait_nanos,
                cache_write_started.elapsed(),
            );
            self.scan_perf
                .cache_writes
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        cache.insert(cache_key, outcome.clone());
        outcome
    }

    pub async fn skill_roots_for_config(
        &self,
        input: &SkillsLoadInput,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> Vec<SkillRoot> {
        let stack = input.discovery_layer_stack();
        let mut roots = self
            .resolve_skill_roots(
                fs,
                &stack,
                &input.cwd,
                input.effective_skill_roots.clone(),
                input.include_project_sources,
            )
            .await;
        let bundled = if input.include_project_sources {
            input.bundled_skills_enabled
        } else {
            bundled_skills_enabled_from_stack(&stack)
        };
        if !bundled {
            roots.retain(|root| root.scope != SkillScope::System);
        }
        roots
    }

    /// Resolve skill roots, honoring the test-only pinned `$HOME`.
    ///
    /// Production always uses the real home directory; only the cold-load
    /// measurement harness pins a synthetic home, so this never diverges.
    async fn resolve_skill_roots(
        &self,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
        stack: &skill_service_api::SkillConfigLayerStack,
        cwd: &AbsolutePathBuf,
        effective_skill_roots: Vec<plugin_service_api::PluginSkillRoot>,
        include_project_sources: bool,
    ) -> Vec<SkillRoot> {
        #[cfg(test)]
        let pinned_home = self
            .test_home_dir
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        #[cfg(test)]
        if let Some(home) = pinned_home {
            return crate::loader::skill_roots_for_scope_with_home(
                fs,
                stack,
                cwd,
                Some(&home),
                effective_skill_roots,
                include_project_sources,
            )
            .await;
        }
        skill_roots_for_scope(
            fs,
            stack,
            cwd,
            effective_skill_roots,
            include_project_sources,
        )
        .await
    }

    pub async fn skills_for_cwd(
        &self,
        input: &SkillsLoadInput,
        force_reload: bool,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillLoadOutcome {
        let use_cwd_cache = fs.is_some() && input.include_project_sources;
        if use_cwd_cache
            && !force_reload
            && let Some(outcome) = self.cached_outcome_for_cwd(&input.cwd)
        {
            // The cwd cache holds the unfiltered scan, so the caller's own
            // allowlist still has to be applied on a hit.
            return apply_allowlist(outcome, input.allowlist_patterns.as_deref());
        }

        let stack = input.discovery_layer_stack();
        let mut roots = skill_roots_for_scope(
            fs.clone(),
            &stack,
            &input.cwd,
            input.effective_skill_roots.clone(),
            input.include_project_sources,
        )
        .await;
        if !bundled_skills_enabled_from_stack(&stack) {
            roots.retain(|root| root.scope != SkillScope::System);
        }
        // Record every scanned root, not just the ones that yielded skills.
        // A root with no skills still has to be invalidated when it changes,
        // otherwise a newly added SKILL.md would stay invisible.
        let scanned_roots = roots.iter().map(|root| root.path.clone()).collect();
        let skill_config_rules = skill_config_rules_from_stack(&stack);
        let scanned = self
            // A forced reload means "re-read the disk", so it must not reuse a
            // cached per-root walk; it refreshes those entries instead.
            .scan_skill_outcome(roots, &skill_config_rules, force_reload)
            .await;
        if use_cwd_cache {
            let mut cache = self
                .cache_by_cwd
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.insert(
                input.cwd.clone(),
                CachedCwdOutcome {
                    // Cache the unfiltered scan so a different allowlist can
                    // reuse it; filter below for this caller.
                    outcome: scanned.clone(),
                    scanned_roots,
                },
            );
        }
        apply_allowlist(scanned, input.allowlist_patterns.as_deref())
    }

    /// Walk `roots` once and apply the config rules.
    ///
    /// This is the expensive part (a filesystem traversal per root) and the
    /// only thing that depends on the roots and `[skills]` rules. The allowlist
    /// is deliberately not applied here so the result can be cached and shared
    /// across callers that only differ by allowlist; see [`apply_allowlist`].
    async fn scan_skill_outcome(
        &self,
        roots: Vec<SkillRoot>,
        skill_config_rules: &SkillConfigRules,
        refresh_roots: bool,
    ) -> SkillLoadOutcome {
        // Scan each root at most once per process for a given identity, so a
        // load whose full key differs only by cwd or plugin roots still reuses
        // the walk of every root it shares with an earlier load. Assembly below
        // runs over the same ordered roots, so the outcome is identical to
        // walking every root fresh.
        //
        // Roots are independent, so their walks run with bounded concurrency.
        // `buffered` yields in input order, so assembly still sees the exact
        // serial root order and the outcome is byte-identical to walking one
        // root at a time. On a cold load this turns a sum of per-root walks into
        // roughly the slowest root; the user-level and plugin roots are
        // unrelated directory trees, so their walks overlap instead of queueing.
        //
        // Two bounds sit behind `buffered`:
        // - A per-root single-flight coalesces concurrent walks of the *same*
        //   root across different loads. Distinct cold loads share the
        //   user/system/plugin roots, so without it each would walk those roots
        //   again, N times over.
        // - A process-wide semaphore caps the total number of directory walks
        //   in flight across every load, so N concurrent cold loads cannot
        //   multiply the per-root bound into N × bound walks.
        // `buffered` is kept for ordering; it is no longer the effective
        // concurrency ceiling.
        #[cfg(test)]
        let scan_phase_started = std::time::Instant::now();
        let scanned: Vec<(SkillRoot, Arc<RootSkillScan>)> = futures::stream::iter(roots)
            .map(|root| async move {
                let key = RootScanCacheKey::cacheable(&root);
                let cached = if refresh_roots {
                    None
                } else {
                    key.as_ref().and_then(|key| self.cached_root_scan(key))
                };
                let scan = match cached {
                    Some(scan) => scan,
                    None => match key {
                        // Cacheable root: coalesce concurrent walks of the same
                        // root. The leader stores the scan in the per-root cache
                        // before publishing it.
                        Some(key) if !refresh_roots => self.scan_root_coalesced(&root, key).await,
                        // A forced refresh must re-read the disk, so it bypasses
                        // the single-flight and walks directly, then refreshes
                        // the cache entry with the new scan.
                        Some(key) => {
                            let scan = self.scan_root_bounded(&root).await;
                            self.store_root_scan(key, Arc::clone(&scan));
                            scan
                        }
                        // Non-cacheable (non-local) root: walk directly, never
                        // store, and never share its result.
                        None => self.scan_root_bounded(&root).await,
                    },
                };
                (root, scan)
            })
            .buffered(ROOT_SCAN_GLOBAL_CONCURRENCY)
            .collect()
            .await;
        #[cfg(test)]
        self.scan_perf
            .load_scan_phase_nanos
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(
                scan_phase_started
                    .elapsed()
                    .as_nanos()
                    .min(u64::MAX as u128) as u64,
            );
        #[cfg(test)]
        let assembly_started = std::time::Instant::now();
        let outcome = crate::filter_skill_load_outcome_for_product(
            assemble_skill_outcome(scanned),
            self.restriction_product,
        );
        let disabled_paths = resolve_disabled_skill_paths(&outcome.skills, skill_config_rules);
        let finalized = finalize_skill_outcome(outcome, disabled_paths);
        #[cfg(test)]
        {
            SkillScanPerf::add_nanos(
                &self.scan_perf.assembly_nanos,
                assembly_started.elapsed(),
            );
            self.scan_perf
                .assembled_skills
                .fetch_add(finalized.skills.len(), std::sync::atomic::Ordering::Relaxed);
        }
        finalized
    }

    fn cached_root_scan(&self, key: &RootScanCacheKey) -> Option<Arc<RootSkillScan>> {
        match self.root_scans.read() {
            Ok(cache) => cache.get(key).cloned(),
            Err(err) => err.into_inner().get(key).cloned(),
        }
    }

    fn store_root_scan(&self, key: RootScanCacheKey, scan: Arc<RootSkillScan>) {
        let mut cache = match self.root_scans.write() {
            Ok(cache) => cache,
            Err(err) => err.into_inner(),
        };
        cache.insert(key, scan);
    }

    /// Walk one cacheable root, coalescing concurrent walks of the same key.
    ///
    /// The leader holds a global scan permit while it walks; waiters only await
    /// the shared result and never take a permit, so a slow leader cannot
    /// deadlock waiters against the same permit pool. After the walk the result
    /// is stored in the per-root cache before the single-flight publishes it, so
    /// every waiter and later caller sees the same value the cache will hold.
    async fn scan_root_coalesced(
        &self,
        root: &SkillRoot,
        key: RootScanCacheKey,
    ) -> Arc<RootSkillScan> {
        let loaded = self
            .in_flight_root_scans
            .run(key.clone(), || async {
                let scan = self.scan_root_bounded(root).await;
                self.store_root_scan(key.clone(), Arc::clone(&scan));
                Ok::<_, ()>((*scan).clone())
            })
            .await;
        // `scan_root_bounded` never returns `Err`, so the `E = ()` result is
        // always `Ok`.
        loaded.expect("root scan never returns Err")
    }

    /// Walk one root while holding a process-wide scan permit.
    ///
    /// This bounds the config-keyed cold-load walk path; the permit is released
    /// as soon as the walk returns, before any assembly work runs. (The separate
    /// plugin-skill loader path is not routed through this permit; it is serial
    /// and out of scope here.)
    async fn scan_root_bounded(&self, root: &SkillRoot) -> Arc<RootSkillScan> {
        // Test-only gate: block *before* taking a permit so a parked test never
        // holds a global permit and cannot starve other tests sharing the pool.
        #[cfg(test)]
        {
            let mut gate = match self.test_root_scan_gate.read() {
                Ok(gate) => gate.clone(),
                Err(err) => err.into_inner().clone(),
            };
            if let Some(gate_rx) = gate.as_mut() {
                // Wait until the test opens the gate; a dropped sender also
                // releases the walk so a test cannot hang the suite.
                self.test_root_scan_gated_waiters
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let _ = gate_rx.wait_for(|open| *open).await;
                self.test_root_scan_gated_waiters
                    .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
            }
        }
        #[cfg(test)]
        let permit_wait_started = std::time::Instant::now();
        let _permit = root_scan_semaphore()
            .acquire()
            .await
            .expect("root scan semaphore is never closed");
        #[cfg(test)]
        SkillScanPerf::add_nanos(
            &self.scan_perf.semaphore_wait_nanos,
            permit_wait_started.elapsed(),
        );
        #[cfg(test)]
        let walk_started = std::time::Instant::now();
        // Counted after the permit is held so the peak reflects concurrent
        // walks; the guard decrements on drop, so a panic mid-walk cannot leak
        // the counter (test-only observation).
        #[cfg(any(test, feature = "test-support"))]
        let _in_flight = self.begin_root_scan_in_flight();
        let scan = Arc::new(scan_skill_root(root).await);
        #[cfg(test)]
        {
            let elapsed = walk_started.elapsed();
            SkillScanPerf::add_nanos(&self.scan_perf.walk_nanos, elapsed);
            self.scan_perf
                .walks
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.scan_perf
                .walk_paths
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(root.path.to_path_buf());
            self.scan_perf
                .walk_durations
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((
                    root.path.to_path_buf(),
                    elapsed.as_nanos().min(u64::MAX as u128) as u64,
                ));
        }
        #[cfg(any(test, feature = "test-support"))]
        self.root_scan_count
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        scan
    }

    pub fn clear_cache(&self) {
        let cleared_cwd = {
            let mut cache = self
                .cache_by_cwd
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let cleared = cache.len();
            cache.clear();
            cleared
        };
        let cleared_config = {
            let mut cache = self
                .cache_by_config
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let cleared = cache.len();
            cache.clear();
            cleared
        };
        let cleared_roots = {
            let mut cache = self
                .root_scans
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let cleared = cache.len();
            cache.clear();
            cleared
        };
        let cleared = cleared_cwd + cleared_config + cleared_roots;
        info!("skills cache cleared ({cleared} entries)");
    }

    /// Drop entries whose skill roots overlap any of `paths`.
    ///
    /// Only entries that actually read from an affected path are dropped, so
    /// invalidating one project no longer discards every other project's cache.
    pub fn invalidate_cache_for_paths(&self, paths: &[PathBuf]) {
        if paths.is_empty() {
            return;
        }
        let cleared_cwd = self.retain_cwd_entries(|entry| {
            !entry.scanned_roots.iter().any(|root| {
                paths
                    .iter()
                    .any(|path| paths_overlap(root.as_path(), path))
            })
        });
        let cleared_config = self.retain_config_entries(|key| {
            !key.roots.iter().any(|(path, _, _)| {
                paths
                    .iter()
                    .any(|candidate| paths_overlap(path.as_path(), candidate))
            })
        });
        // The per-root layer must be invalidated with the same rule: a changed
        // SKILL.md under a cached root would otherwise keep serving the old
        // discovery result to every later full-key miss that reuses it.
        let cleared_roots = {
            let mut cache = self
                .root_scans
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = cache.len();
            cache.retain(|key, _| {
                !paths
                    .iter()
                    .any(|candidate| paths_overlap(key.path.as_path(), candidate))
            });
            before - cache.len()
        };
        let cleared = cleared_cwd + cleared_config + cleared_roots;
        if cleared > 0 {
            info!("skills cache invalidated for paths ({cleared} entries)");
        }
    }

    /// Retains cwd-keyed entries for which `keep` returns true and reports how
    /// many were removed.
    fn retain_cwd_entries(&self, keep: impl Fn(&CachedCwdOutcome) -> bool) -> usize {
        let mut cache = self
            .cache_by_cwd
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = cache.len();
        cache.retain(|_, entry| keep(entry));
        before - cache.len()
    }

    /// Retains config-keyed entries for which `keep` returns true and reports
    /// how many were removed.
    fn retain_config_entries(
        &self,
        keep: impl Fn(&ConfigSkillsCacheKey) -> bool,
    ) -> usize {
        let mut cache = self
            .cache_by_config
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let before = cache.len();
        cache.retain(|key, _| keep(key));
        before - cache.len()
    }

    fn cached_outcome_for_cwd(&self, cwd: &AbsolutePathBuf) -> Option<SkillLoadOutcome> {
        match self.cache_by_cwd.read() {
            Ok(cache) => cache.get(cwd).map(|entry| entry.outcome.clone()),
            Err(err) => err
                .into_inner()
                .get(cwd)
                .map(|entry| entry.outcome.clone()),
        }
    }

    fn cached_outcome_for_config(
        &self,
        cache_key: &ConfigSkillsCacheKey,
    ) -> Option<SkillLoadOutcome> {
        match self.cache_by_config.read() {
            Ok(cache) => cache.get(cache_key).cloned(),
            Err(err) => err.into_inner().get(cache_key).cloned(),
        }
    }

    /// Install a gate that blocks real cold config loads until the returned
    /// sender is flipped to `true` (or dropped). Test-only.
    #[cfg(test)]
    fn install_test_load_gate(&self) -> tokio::sync::watch::Sender<bool> {
        let (tx, rx) = tokio::sync::watch::channel(false);
        let mut gate = match self.test_load_gate.write() {
            Ok(gate) => gate,
            Err(err) => err.into_inner(),
        };
        *gate = Some(rx);
        tx
    }

    /// Pin `$HOME` for this service so the measurement harness uses a synthetic
    /// `~/.agents/skills` instead of the real one. Test-only.
    #[cfg(test)]
    pub(crate) fn install_test_home_dir(&self, home: AbsolutePathBuf) {
        *self
            .test_home_dir
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(home);
    }

    /// Real cold config-keyed loads performed so far. Test-only; lets a caller
    /// prove a cache hit instead of only comparing results.
    #[cfg(any(test, feature = "test-support"))]
    pub fn config_load_count(&self) -> usize {
        self.load_config_outcome_count
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Real per-root directory walks performed so far. Test-only; lets a caller
    /// prove a later load reused cached roots instead of re-walking them.
    #[cfg(any(test, feature = "test-support"))]
    pub fn root_scan_count(&self) -> usize {
        self.root_scan_count
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Peak number of root walks that ran concurrently, as observed through
    /// this instance. Test-only; proves the process-wide semaphore bound.
    #[cfg(any(test, feature = "test-support"))]
    pub fn root_scan_peak(&self) -> usize {
        self.root_scan_peak
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Test-only cold-load breakdown used by the measurement harness.
    #[cfg(test)]
    pub(crate) fn scan_perf(&self) -> &SkillScanPerf {
        &self.scan_perf
    }

    /// Increment the in-flight walk counter and return a guard that decrements
    /// it on drop. Using a guard keeps the counter correct even if the walk
    /// panics or is cancelled. Test-only.
    #[cfg(any(test, feature = "test-support"))]
    fn begin_root_scan_in_flight(&self) -> RootScanInFlightGuard<'_> {
        use std::sync::atomic::Ordering;
        let current = self.root_scan_in_flight.fetch_add(1, Ordering::SeqCst) + 1;
        self.root_scan_peak.fetch_max(current, Ordering::SeqCst);
        RootScanInFlightGuard {
            counter: &self.root_scan_in_flight,
        }
    }

    /// Install a gate that blocks every root walk until the returned sender is
    /// flipped to `true` (or dropped). Test-only; forces two loads to overlap
    /// inside the walk so single-flight coalescing is provable.
    #[cfg(test)]
    fn install_test_root_scan_gate(&self) -> tokio::sync::watch::Sender<bool> {
        let (tx, rx) = tokio::sync::watch::channel(false);
        let mut gate = match self.test_root_scan_gate.write() {
            Ok(gate) => gate,
            Err(err) => err.into_inner(),
        };
        *gate = Some(rx);
        tx
    }

    /// Wait until at least `count` walks are parked on the test gate, so a test
    /// can prove overlap without a fixed sleep. Test-only.
    #[cfg(test)]
    async fn wait_for_gated_root_scans(&self, count: usize) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while self
            .test_root_scan_gated_waiters
            .load(std::sync::atomic::Ordering::SeqCst)
            < count
        {
            assert!(
                std::time::Instant::now() < deadline,
                "timed out waiting for {count} gated root scans"
            );
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
    }
}

/// Decrements the in-flight root-walk counter on drop so a panic or cancelled
/// walk cannot leak the test-only observation. Test-only.
#[cfg(any(test, feature = "test-support"))]
struct RootScanInFlightGuard<'a> {
    counter: &'a std::sync::atomic::AtomicUsize,
}

#[cfg(any(test, feature = "test-support"))]
impl Drop for RootScanInFlightGuard<'_> {
    fn drop(&mut self) {
        self.counter
            .fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ConfigSkillsCacheKey {
    roots: Vec<(AbsolutePathBuf, u8, Option<String>)>,
    skill_config_rules: SkillConfigRules,
}

/// Identity of a single root's raw scan.
///
/// Only local-filesystem roots are cached (see [`Self::cacheable`]); the key is
/// therefore just the path, scope and plugin id, with no filesystem identity to
/// conflate. Two such roots share the same discovered skills, so a raw scan can
/// be reused across full cache keys.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RootScanCacheKey {
    path: AbsolutePathBuf,
    scope_rank: u8,
    plugin_id: Option<String>,
}

impl RootScanCacheKey {
    /// Only local-filesystem roots are cacheable.
    ///
    /// A per-root result depends on the filesystem that produced it, and the
    /// local filesystem is the single process-wide `LOCAL_FS` handle, so a
    /// path/scope/plugin key identifies it uniquely. Remote or test
    /// filesystems are scanned directly every time rather than keyed by an
    /// `Arc` address that could be reused after a drop.
    ///
    /// Note that repo roots also resolve to `LOCAL_FS` whenever the caller
    /// passes no explicit filesystem (`repo_fs = fs.unwrap_or(LOCAL_FS)`), so
    /// those are cached too — the key still carries the repo path, so distinct
    /// repos never collide.
    fn cacheable(root: &SkillRoot) -> Option<Self> {
        if !Arc::ptr_eq(&root.file_system, &file_system::LOCAL_FS) {
            return None;
        }
        Some(Self {
            path: root.path.clone(),
            scope_rank: scope_rank(root.scope),
            plugin_id: root.plugin_id.clone(),
        })
    }
}

fn scope_rank(scope: SkillScope) -> u8 {
    match scope {
        SkillScope::Repo => 0,
        SkillScope::User => 1,
        SkillScope::System => 2,
        SkillScope::Admin => 3,
    }
}

fn config_skills_cache_key(
    roots: &[SkillRoot],
    skill_config_rules: &SkillConfigRules,
) -> ConfigSkillsCacheKey {
    ConfigSkillsCacheKey {
        roots: roots
            .iter()
            .map(|root| {
                (
                    root.path.clone(),
                    scope_rank(root.scope),
                    root.plugin_id.clone(),
                )
            })
            .collect(),
        skill_config_rules: skill_config_rules.clone(),
    }
}

/// Whether `path` is `root` itself or lives below it.
fn path_is_within(path: &Path, root: &Path) -> bool {
    path == root || path.starts_with(root)
}

/// Whether two paths could affect each other, i.e. one contains the other.
///
/// Watcher events can report either a directory that contains a skill root or
/// a file inside one, so containment in either direction counts.
fn paths_overlap(left: &Path, right: &Path) -> bool {
    path_is_within(left, right) || path_is_within(right, left)
}

fn skill_matches_pattern(skill: &crate::SkillMetadata, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern == "*" {
        return true;
    }
    let namespaced_name = skill
        .plugin_id
        .as_ref()
        .map(|plugin_id| format!("{plugin_id}:{}", skill.name));
    if let Some(prefix) = pattern.strip_suffix('*') {
        skill.name.starts_with(prefix)
            || namespaced_name
                .as_deref()
                .is_some_and(|name| name.starts_with(prefix))
    } else {
        skill.name == pattern || namespaced_name.as_deref() == Some(pattern)
    }
}

fn finalize_skill_outcome(
    mut outcome: SkillLoadOutcome,
    disabled_paths: HashSet<AbsolutePathBuf>,
) -> SkillLoadOutcome {
    outcome.disabled_paths = disabled_paths;
    let (by_scripts_dir, by_doc_path, by_root_dir) =
        build_implicit_skill_path_indexes(outcome.allowed_skills_for_implicit_invocation());
    outcome.set_implicit_skill_indexes(by_scripts_dir, by_doc_path, by_root_dir);
    outcome
}

/// Narrow a scanned outcome to the skills an allowlist permits.
///
/// This is the cheap, per-caller half of the load: it only adds allowlist
/// misses to `disabled_paths` and rebuilds the implicit-invocation indexes. It
/// must run on every caller's own allowlist, including on cache hits, because
/// the cached value is the shared, unfiltered scan.
///
/// Returns the outcome unchanged (no extra work) when no allowlist is set.
fn apply_allowlist(
    outcome: SkillLoadOutcome,
    allowlist_patterns: Option<&[String]>,
) -> SkillLoadOutcome {
    let Some(allowlist_patterns) = allowlist_patterns else {
        return outcome;
    };
    let mut disabled_paths = outcome.disabled_paths.clone();
    disabled_paths.extend(
        outcome
            .skills
            .iter()
            .filter(|skill| {
                !allowlist_patterns
                    .iter()
                    .any(|pattern| skill_matches_pattern(skill, pattern))
            })
            .map(|skill| skill.path_to_skills_md.clone()),
    );
    finalize_skill_outcome(outcome, disabled_paths)
}

impl SkillServiceApi for SkillService {
    fn skills_for_config<'a>(
        &'a self,
        input: &'a SkillsLoadInput,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, SkillLoadOutcome> {
        Box::pin(async move { Self::skills_for_config(self, input, fs).await })
    }

    fn skills_for_cwd<'a>(
        &'a self,
        input: &'a SkillsLoadInput,
        force_reload: bool,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, SkillLoadOutcome> {
        Box::pin(async move { Self::skills_for_cwd(self, input, force_reload, fs).await })
    }

    fn skill_root_paths_for_config<'a>(
        &'a self,
        input: &'a SkillsLoadInput,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, Vec<AbsolutePathBuf>> {
        Box::pin(async move {
            Self::skill_roots_for_config(self, input, fs)
                .await
                .into_iter()
                .map(|root| root.path)
                .collect()
        })
    }

    fn clear_cache(&self) {
        Self::clear_cache(self);
    }

    fn invalidate_skill_cache_for_paths(&self, paths: &[PathBuf]) {
        Self::invalidate_cache_for_paths(self, paths);
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;

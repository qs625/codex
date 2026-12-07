//! Cold-load measurement harness.
//!
//! Reproduces the production shape behind the 50-360ms config-keyed cold loads:
//! N concurrent `skills_for_config` calls with *different* cwds (different cache
//! keys) but the *same* user/system/plugin roots.
//!
//! It prints a breakdown table and asserts only structural facts (no wall-clock
//! thresholds), so it is safe on a loaded CI box.
//!
//! The timing harnesses are `#[ignore]`d so the default suite stays fast. Run
//! them **serially** (`--test-threads=1`): the walk semaphore is process-global,
//! so parallel harnesses would contend for the very permits being measured.
//!
//! ```text
//! cargo test -p skill-service --lib cold_load_bench -- --ignored --nocapture --test-threads=1
//! ```
//!
//! `cold_load_bench_matches_per_key_reference` is not ignored: it is the
//! equivalence guard for the shared-root path and runs in the default suite
//! (`cargo test -p skill-service --lib`, also `just test`). The Bits CI rust
//! job only does `cargo check --all-targets`, so it compiles the guard but does
//! not execute it.
//!
//! All data is synthetic under `tempfile::TempDir`; the real `~/.agents/skills`
//! is pinned away by `install_test_home_dir`.

use super::config_stack;
use super::bundled_skills_enabled_from_config_stack;
use super::skill_stack;
use crate::manager::ROOT_SCAN_GLOBAL_CONCURRENCY;
use crate::manager::SkillService;
use file_system::LOCAL_FS;
use plugin_service_api::PluginSkillRoot;
use skill_service_api::SkillsLoadInput;
use config_service::ConfigLayerStack;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::TempDir;
use utils_absolute_path::AbsolutePathBuf;
use utils_absolute_path::test_support::PathExt;

/// Production restart recovery cold-loaded 16 interrupted threads at once.
const PROJECTS: usize = 16;
const PROJECT_SKILLS: usize = 6;
const USER_SKILLS: usize = 40;
// Sized to the real install: `~/.agents/skills` is ~770 dirs / 39 SKILL.md,
// `.morpheus/skills` ~33 dirs, `.morpheus/plugins/cache` ~330 dirs / 54
// SKILL.md across ~10 plugin roots.
const AGENTS_SKILLS: usize = 39;
const PLUGIN_ROOTS: usize = 10;
const PLUGIN_SKILLS_PER_ROOT: usize = 5;
const FILLER_DIRS_PER_ROOT: usize = 18;
/// Real `~/.agents/skills` holds ~776 directories, so the walk is dominated by
/// directory descent rather than by SKILL.md parsing. Fill the agents root with
/// nested filler to reproduce that shape.
const AGENTS_FILLER_TOP: usize = 60;
const AGENTS_FILLER_NESTED: usize = 11;

fn write_skill(dir: &std::path::Path, name: &str) {
    fs::create_dir_all(dir).expect("create skill dir");
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: bench skill\n---\n\n# Body\n"),
    )
    .expect("write SKILL.md");
}

/// Populate one root with `skills` skill dirs plus filler directories, so the
/// walk cost is dominated by directory reads/stats rather than by parsing.
fn populate_root(root: &std::path::Path, prefix: &str, skills: usize) {
    fs::create_dir_all(root).expect("create root");
    for index in 0..skills {
        write_skill(&root.join(format!("{prefix}-{index}")), &format!("{prefix}-{index}"));
    }
    for index in 0..FILLER_DIRS_PER_ROOT {
        let dir = root.join(format!("filler-{index}")).join("nested");
        fs::create_dir_all(&dir).expect("create filler dir");
        fs::write(dir.join("README.md"), "not a skill\n").expect("write filler");
    }
}

/// Like [`populate_root`] but with a much larger directory tree, matching the
/// real `~/.agents/skills` (~776 directories).
fn populate_deep_root(root: &std::path::Path, prefix: &str, skills: usize) {
    fs::create_dir_all(root).expect("create root");
    for index in 0..skills {
        write_skill(&root.join(format!("{prefix}-{index}")), &format!("{prefix}-{index}"));
    }
    for top in 0..AGENTS_FILLER_TOP {
        for nested in 0..AGENTS_FILLER_NESTED {
            let dir = root.join(format!("{prefix}-filler-{top}")).join(format!("n{nested}"));
            fs::create_dir_all(&dir).expect("create deep filler dir");
            fs::write(dir.join("README.md"), "not a skill\n").expect("write filler");
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PerfSnapshot {
    walks: usize,
    walk: Duration,
    semaphore_wait: Duration,
    assembly: Duration,
    assembled_skills: usize,
    cache_write_wait: Duration,
    cache_writes: usize,
}

fn snapshot(service: &SkillService) -> PerfSnapshot {
    use std::sync::atomic::Ordering::Relaxed;
    let perf = service.scan_perf();
    PerfSnapshot {
        walks: perf.walks.load(Relaxed),
        walk: Duration::from_nanos(perf.walk_nanos.load(Relaxed)),
        semaphore_wait: Duration::from_nanos(perf.semaphore_wait_nanos.load(Relaxed)),
        assembly: Duration::from_nanos(perf.assembly_nanos.load(Relaxed)),
        assembled_skills: perf.assembled_skills.load(Relaxed),
        cache_write_wait: Duration::from_nanos(perf.cache_write_wait_nanos.load(Relaxed)),
        cache_writes: perf.cache_writes.load(Relaxed),
    }
}

fn ms(value: Duration) -> f64 {
    value.as_secs_f64() * 1000.0
}

struct Fixture {
    codex_home: TempDir,
    home: TempDir,
    projects: Vec<TempDir>,
    plugin_roots: Vec<AbsolutePathBuf>,
    config_layer_stack: ConfigLayerStack,
}

fn fixture() -> Fixture {
    let codex_home = tempfile::tempdir().expect("codex home");
    let home = tempfile::tempdir().expect("pinned home");

    // Legacy user root ($MORPHEUS_HOME/skills), outside the embedded `.system`.
    populate_root(&codex_home.path().join("skills"), "user", USER_SKILLS);
    // `$HOME/.agents/skills` (~776 dirs in the real install).
    populate_deep_root(
        &home.path().join(".agents").join("skills"),
        "agents",
        AGENTS_SKILLS,
    );

    let plugin_roots: Vec<AbsolutePathBuf> = (0..PLUGIN_ROOTS)
        .map(|index| {
            let root = codex_home
                .path()
                .join("plugins/cache")
                .join(format!("market-{index}"))
                .join(format!("plugin-{index}"))
                .join("local")
                .join("skills");
            populate_root(&root, &format!("plugin{index}"), PLUGIN_SKILLS_PER_ROOT);
            root.abs()
        })
        .collect();

    let projects: Vec<TempDir> = (0..PROJECTS)
        .map(|index| {
            let project = tempfile::tempdir().expect("project");
            populate_root(
                &project.path().join(".agents").join("skills"),
                &format!("proj{index}"),
                PROJECT_SKILLS,
            );
            project
        })
        .collect();

    let config_layer_stack = config_stack(&codex_home, "");
    Fixture {
        codex_home,
        home,
        projects,
        plugin_roots,
        config_layer_stack,
    }
}

fn input_for(fixture: &Fixture, project: &TempDir) -> SkillsLoadInput {
    SkillsLoadInput::new(
        project.path().abs(),
        fixture
            .plugin_roots
            .iter()
            .cloned()
            .map(|path| PluginSkillRoot {
                path,
                plugin_id: "bench-plugin@bench-market".to_string(),
            })
            .collect(),
        skill_stack(&fixture.config_layer_stack),
        bundled_skills_enabled_from_config_stack(&fixture.config_layer_stack),
    )
}

fn service_for(fixture: &Fixture) -> Arc<SkillService> {
    let service = Arc::new(SkillService::new(
        fixture.codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    ));
    service.install_test_home_dir(fixture.home.path().abs());
    service
}

/// Nearest-rank percentile (no interpolation). Panics on an empty slice; every
/// call site passes a non-empty run.
fn percentile(values: &[Duration], percent: usize) -> Duration {
    assert!(!values.is_empty(), "percentile of an empty sample");
    let mut sorted = values.to_vec();
    sorted.sort();
    let index = ((sorted.len() - 1) * percent) / 100;
    sorted[index]
}

async fn run_concurrent_cold_loads(
    service: &Arc<SkillService>,
    fixture: &Fixture,
) -> (Vec<Duration>, PerfSnapshot) {
    service.scan_perf().reset();
    let started = std::time::Instant::now();
    let handles: Vec<_> = fixture
        .projects
        .iter()
        .map(|project| {
            let service = Arc::clone(service);
            let input = input_for(fixture, project);
            tokio::spawn(async move {
                let started = std::time::Instant::now();
                let outcome = service
                    .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                    .await;
                (started.elapsed(), outcome)
            })
        })
        .collect();

    let mut per_load = Vec::new();
    let mut outcomes = Vec::new();
    for handle in handles {
        let (elapsed, outcome) = handle.await.expect("load joins");
        per_load.push(elapsed);
        outcomes.push(outcome);
    }
    let total = started.elapsed();
    let snapshot = snapshot(service);

    // Structural assertions: every project is discovered, and every shared root
    // is visible to every project.
    for (index, outcome) in outcomes.iter().enumerate() {
        assert!(
            outcome
                .skills
                .iter()
                .any(|skill| skill.name == format!("proj{index}-0")),
            "project {index} skill missing"
        );
        assert!(
            outcome.skills.iter().any(|skill| skill.name == "user-0"),
            "shared user root missing from project {index}"
        );
        assert!(
            outcome.skills.iter().any(|skill| skill.name == "agents-0"),
            "shared agents root missing from project {index}"
        );
    }

    println!(
        "cold_load_bench: {PROJECTS} concurrent distinct-cwd cold loads in {:.1}ms",
        ms(total)
    );
    println!(
        "  (a) walk            {:>8.1}ms total over {:>3} root walks",
        ms(snapshot.walk),
        snapshot.walks
    );
    println!(
        "  (c) semaphore wait  {:>8.1}ms total (global permit pool = {ROOT_SCAN_GLOBAL_CONCURRENCY})",
        ms(snapshot.semaphore_wait)
    );
    println!(
        "  (b) assembly        {:>8.1}ms total over {:>3} config loads ({} skills assembled)",
        ms(snapshot.assembly),
        snapshot.cache_writes,
        snapshot.assembled_skills
    );
    println!(
        "  (d) cache write     {:>8.1}ms total over {:>3} writes",
        ms(snapshot.cache_write_wait),
        snapshot.cache_writes
    );
    println!(
        "  per-load wall clock p50 {:.1}ms  p90 {:.1}ms  max {:.1}ms",
        ms(percentile(&per_load, 50)),
        ms(percentile(&per_load, 90)),
        ms(*per_load.iter().max().expect("loads")),
    );
    let scan_phase: Vec<Duration> = service
        .scan_perf()
        .load_scan_phase_nanos
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .map(|nanos| Duration::from_nanos(*nanos))
        .collect();
    println!(
        "  per-load scan phase  p50 {:.1}ms  p90 {:.1}ms  max {:.1}ms  (walk+semaphore)",
        ms(percentile(&scan_phase, 50)),
        ms(percentile(&scan_phase, 90)),
        ms(*scan_phase.iter().max().expect("scan phases")),
    );
    // Per-root walk durations: which root is the straggler on the critical path.
    {
        let mut durations = service
            .scan_perf()
            .walk_durations
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        durations.sort_by_key(|(_, nanos)| std::cmp::Reverse(*nanos));
        println!("  slowest root walks:");
        for (path, nanos) in durations.iter().take(6) {
            println!(
                "    {:>8.1}ms  {}",
                *nanos as f64 / 1_000_000.0,
                path.display()
            );
        }
    }

    (per_load, snapshot)
}

#[ignore = "measurement harness; run with --ignored --nocapture"]
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cold_load_bench_shared_roots() {
    let fixture = fixture();
    let service = service_for(&fixture);

    let (first_loads, first) = run_concurrent_cold_loads(&service, &fixture).await;
    assert_eq!(
        first.cache_writes, PROJECTS,
        "each distinct cwd must be one cold config load"
    );

    // Shared roots (legacy user, $HOME/.agents, system, plugin roots) must be
    // walked once total, not once per project: that is what the per-root
    // single-flight plus the per-root cache are supposed to guarantee.
    let shared_roots = 1 + 1 + 1 + PLUGIN_ROOTS;
    assert_eq!(
        first.walks,
        shared_roots + PROJECTS,
        "shared roots must coalesce; only per-project repo roots walk per key"
    );

    // A warm round on the same service must be pure cache hits.
    service.scan_perf().reset();
    let second_started = std::time::Instant::now();
    for project in &fixture.projects {
        let input = input_for(&fixture, project);
        let _ = service
            .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
            .await;
    }
    let second_total = second_started.elapsed();
    let second = snapshot(&service);
    println!(
        "cold_load_bench: warm round {PROJECTS} loads in {:.2}ms (walks {}, assembly {:.2}ms)",
        ms(second_total),
        second.walks,
        ms(second.assembly)
    );
    assert_eq!(second.walks, 0, "warm round must not walk any root");
    assert_eq!(second.cache_writes, 0, "warm round must not cold-load");

    println!(
        "cold_load_bench: cold p50 {:.1}ms vs warm total {:.2}ms for {PROJECTS} loads",
        ms(percentile(&first_loads, 50)),
        ms(second_total)
    );
}

/// Equivalence: the concurrent shared-root path must match a fresh per-key
/// cold compute field by field.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cold_load_bench_matches_per_key_reference() {
    let fixture = fixture();

    let mut reference = Vec::new();
    for project in &fixture.projects {
        let service = service_for(&fixture);
        let input = input_for(&fixture, project);
        reference.push(
            service
                .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                .await,
        );
    }

    let shared_service = service_for(&fixture);
    let mut handles = Vec::new();
    for project in &fixture.projects {
        let service = Arc::clone(&shared_service);
        let input = input_for(&fixture, project);
        handles.push(tokio::spawn(async move {
            service
                .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                .await
        }));
    }
    let mut shared = Vec::new();
    for handle in handles {
        shared.push(handle.await.expect("load joins"));
    }

    for (index, (expected, actual)) in reference.iter().zip(shared.iter()).enumerate() {
        assert_eq!(actual.skills, expected.skills, "project {index}: skills differ");
        assert_eq!(actual.errors, expected.errors, "project {index}: errors differ");
        assert_eq!(
            actual.disabled_paths, expected.disabled_paths,
            "project {index}: disabled paths differ"
        );
        assert_eq!(
            actual.skill_roots(),
            expected.skill_roots(),
            "project {index}: skill roots differ"
        );
        assert_eq!(
            actual.allowed_skills_for_implicit_invocation(),
            expected.allowed_skills_for_implicit_invocation(),
            "project {index}: implicit-invocation index differs"
        );
    }
}

/// Scaling: how per-load latency grows with the number of concurrent loads.
///
/// Distinguishes "cold cost is inherent per root" (flat) from "concurrent loads
/// contend for the global walk permit" (rising). Also separates the shared
/// roots from the per-project repo root.
#[ignore = "measurement harness; run with --ignored --nocapture"]
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cold_load_bench_scaling() {
    for concurrency in [1usize, 2, 3, 4, 8, 16] {
        let fixture = fixture();
        let service = service_for(&fixture);
        service.scan_perf().reset();

        let handles: Vec<_> = fixture
            .projects
            .iter()
            .take(concurrency)
            .map(|project| {
                let service = Arc::clone(&service);
                let input = input_for(&fixture, project);
                tokio::spawn(async move {
                    let started = std::time::Instant::now();
                    service
                        .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                        .await;
                    started.elapsed()
                })
            })
            .collect();
        let mut per_load = Vec::new();
        for handle in handles {
            per_load.push(handle.await.expect("load joins"));
        }
        let snap = snapshot(&service);
        println!(
            "scaling n={concurrency:>2}: p50 {:>7.1}ms p90 {:>7.1}ms | walks {:>3} walk-sum {:>7.1}ms semaphore-sum {:>7.1}ms assembly-sum {:>6.1}ms",
            ms(percentile(&per_load, 50)),
            ms(percentile(&per_load, 90)),
            snap.walks,
            ms(snap.walk),
            ms(snap.semaphore_wait),
            ms(snap.assembly),
        );
    }
}

/// Production shape: one `SkillService` per session.
///
/// `app-server/src/message_processor.rs` builds a fresh `SkillService` inside
/// `ThreadService`, so the per-instance config/root caches and single-flights
/// are **not** shared across sessions. Only the process-wide semaphore is. This
/// test measures that shape, which is the one that actually produced the
/// 50-360ms cold loads during restart recovery.
#[ignore = "measurement harness; run with --ignored --nocapture"]
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cold_load_bench_per_session_services() {
    let fixture = fixture();
    // One service per project == one per session in production.
    let services: Vec<Arc<SkillService>> =
        fixture.projects.iter().map(|_| service_for(&fixture)).collect();
    for service in &services {
        service.scan_perf().reset();
    }

    let started = std::time::Instant::now();
    let handles: Vec<_> = services
        .iter()
        .zip(fixture.projects.iter())
        .map(|(service, project)| {
            let service = Arc::clone(service);
            let input = input_for(&fixture, project);
            tokio::spawn(async move {
                let started = std::time::Instant::now();
                let outcome = service
                    .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                    .await;
                (started.elapsed(), outcome)
            })
        })
        .collect();

    let mut per_load = Vec::new();
    let mut outcomes = Vec::new();
    for handle in handles {
        let (elapsed, outcome) = handle.await.expect("load joins");
        per_load.push(elapsed);
        outcomes.push(outcome);
    }
    let total = started.elapsed();

    // Aggregate every service's own counters: each service only saw its own
    // walks, so summing recovers the process-wide totals.
    let mut walks = 0;
    let mut walk = Duration::ZERO;
    let mut semaphore_wait = Duration::ZERO;
    let mut assembly = Duration::ZERO;
    let mut assembled_skills = 0;
    let mut cache_writes = 0;
    let mut scan_phase = Vec::new();
    for service in &services {
        let snap = snapshot(service);
        walks += snap.walks;
        walk += snap.walk;
        semaphore_wait += snap.semaphore_wait;
        assembly += snap.assembly;
        assembled_skills += snap.assembled_skills;
        cache_writes += snap.cache_writes;
        scan_phase.extend(
            service
                .scan_perf()
                .load_scan_phase_nanos
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .iter()
                .copied(),
        );
    }
    let scan_phase: Vec<Duration> = scan_phase
        .into_iter()
        .map(Duration::from_nanos)
        .collect();

    for (index, outcome) in outcomes.iter().enumerate() {
        assert!(
            outcome
                .skills
                .iter()
                .any(|skill| skill.name == format!("proj{index}-0")),
            "project {index} skill missing"
        );
        assert!(
            outcome.skills.iter().any(|skill| skill.name == "user-0"),
            "shared user root missing from project {index}"
        );
    }

    println!(
        "cold_load_bench[per-session]: {PROJECTS} concurrent sessions, distinct cwds, in {:.1}ms",
        ms(total)
    );
    println!(
        "  (a) walk            {:>8.1}ms total over {:>3} root walks",
        ms(walk),
        walks
    );
    println!(
        "  (c) semaphore wait  {:>8.1}ms total (global permit pool = {ROOT_SCAN_GLOBAL_CONCURRENCY})",
        ms(semaphore_wait)
    );
    println!(
        "  (b) assembly        {:>8.1}ms total over {:>3} config loads ({} skills assembled)",
        ms(assembly),
        cache_writes,
        assembled_skills
    );
    println!(
        "  per-load wall clock p50 {:.1}ms  p90 {:.1}ms  max {:.1}ms",
        ms(percentile(&per_load, 50)),
        ms(percentile(&per_load, 90)),
        ms(*per_load.iter().max().expect("loads")),
    );
    println!(
        "  per-load scan phase  p50 {:.1}ms  p90 {:.1}ms  max {:.1}ms",
        ms(percentile(&scan_phase, 50)),
        ms(percentile(&scan_phase, 90)),
        ms(*scan_phase.iter().max().expect("scan phases")),
    );

    // This is the production shape: with no cross-instance sharing, every
    // session walks every shared root again. That is the cold-load cost we must
    // explain (and, if it dominates, remove).
    let shared_roots = 1 + 1 + 1 + PLUGIN_ROOTS;
    assert_eq!(
        walks,
        PROJECTS * (shared_roots + 1),
        "without cross-instance sharing each session re-walks every shared root"
    );
}

/// Warm-page-cache control: the same fixture, second round on a *fresh* service.
///
/// The synthetic trees are now in the OS page cache, which is the state a
/// running client is in after startup. If the second cold round is much faster
/// than the first, the first-round cost is mostly disk/metadata, not skill
/// assembly — that would mean caching assembly cannot help the steady state.
#[ignore = "measurement harness; run with --ignored --nocapture"]
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cold_load_bench_warm_page_cache() {
    let fixture = fixture();
    // Prime the page cache with a throwaway service.
    let primer = service_for(&fixture);
    let _ = run_concurrent_cold_loads(&primer, &fixture).await;

    // Fresh service (no skill cache), warm page cache.
    let service = service_for(&fixture);
    let (_loads, snap) = run_concurrent_cold_loads(&service, &fixture).await;
    println!(
        "cold_load_bench[warm-page-cache]: walk-sum {:.1}ms over {} walks, semaphore-sum {:.1}ms, assembly-sum {:.1}ms",
        ms(snap.walk),
        snap.walks,
        ms(snap.semaphore_wait),
        ms(snap.assembly),
    );
}

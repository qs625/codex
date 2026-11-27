use super::*;
use pretty_assertions::assert_eq;

fn open_gate(tx: tokio::sync::watch::Sender<bool>) {
    let _ = tx.send(true);
}

/// Give spawned callers time to reach the cache miss and block on the closed
/// gate. The gate makes progress deterministic: a real load cannot finish until
/// [`open_gate`], so this only waits for the callers to arrive.
async fn settle() {
    tokio::time::sleep(std::time::Duration::from_millis(100)).await;
}

/// Build a shared service plus a config input over the given skill roots.
fn service_and_input(
    codex_home: &TempDir,
    cwd: &TempDir,
    allowlist: Option<Vec<String>>,
) -> (Arc<SkillService>, SkillsLoadInput) {
    let config_layer_stack = config_stack(codex_home, "");
    let skill_service = Arc::new(SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    ));
    let input = SkillsLoadInput::new(
        cwd.path().abs(),
        Vec::new(),
        skill_stack(&config_layer_stack),
        bundled_skills_enabled_from_config_stack(&config_layer_stack),
    )
    .with_allowlist_patterns(allowlist);
    (skill_service, input)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_same_key_cold_load_runs_once() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "a", "skill-a", "from a");
    let (service, input) = service_and_input(&codex_home, &cwd, None);
    let gate = service.install_test_load_gate();

    // All eight callers start before any load can finish because the gate is
    // closed, so exactly one becomes the leader and the rest wait.
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let service = Arc::clone(&service);
            let input = input.clone();
            tokio::spawn(async move {
                service
                    .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                    .await
            })
        })
        .collect();

    settle().await;
    assert_eq!(
        service.config_load_count(),
        1,
        "exactly one leader must enter the load while others wait"
    );

    open_gate(gate);
    let mut outcomes = Vec::new();
    for handle in handles {
        outcomes.push(handle.await.expect("caller joins"));
    }
    assert_eq!(
        service.config_load_count(),
        1,
        "the shared load must not run again"
    );
    let first = outcomes.first().expect("at least one outcome");
    assert!(
        outcomes.iter().all(|outcome| outcome.skills == first.skills),
        "every caller must observe the same result"
    );
}

/// Two callers that differ only by allowlist now share one scan, so a
/// concurrent pair must coalesce into a single load instead of each scanning.
///
/// This pins the new cache-key contract: the allowlist narrows the result but
/// does not select a different scan.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn different_allowlists_share_a_concurrent_load() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "a", "skill-a", "from a");
    write_user_skill(&codex_home, "b", "skill-b", "from b");
    let (service, input_a) = service_and_input(&codex_home, &cwd, Some(vec!["skill-a".to_string()]));
    let input_b = {
        let config_layer_stack = config_stack(&codex_home, "");
        SkillsLoadInput::new(
            cwd.path().abs(),
            Vec::new(),
            skill_stack(&config_layer_stack),
            bundled_skills_enabled_from_config_stack(&config_layer_stack),
        )
        .with_allowlist_patterns(Some(vec!["skill-b".to_string()]))
    };
    let gate = service.install_test_load_gate();

    let a = {
        let service = Arc::clone(&service);
        let input = input_a.clone();
        tokio::spawn(async move {
            service
                .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                .await
        })
    };
    let b = {
        let service = Arc::clone(&service);
        let input = input_b.clone();
        tokio::spawn(async move {
            service
                .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                .await
        })
    };
    settle().await;
    assert_eq!(
        service.config_load_count(),
        1,
        "callers that differ only by allowlist must share one scan"
    );

    open_gate(gate);
    let outcome_a = a.await.expect("a joins");
    let outcome_b = b.await.expect("b joins");
    assert_eq!(service.config_load_count(), 1);
    // Each caller still gets its own filtered view from the shared scan.
    assert_eq!(
        outcome_a
            .allowed_skills_for_implicit_invocation()
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["skill-a"]
    );
    assert_eq!(
        outcome_b
            .allowed_skills_for_implicit_invocation()
            .iter()
            .map(|skill| skill.name.as_str())
            .collect::<Vec<_>>(),
        vec!["skill-b"]
    );
}

/// Distinct scan keys (here: distinct roots) must load independently and must
/// not coalesce. `SingleFlight`'s per-key isolation is what makes the allowlist
/// split safe, so it needs its own concurrent coverage.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn different_roots_load_independently() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    write_repo_skill(&project_a, "project-a");
    write_repo_skill(&project_b, "project-b");
    let config_layer_stack = config_stack(&codex_home, "");
    let service = Arc::new(SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    ));
    let input_for = |project: &TempDir| {
        SkillsLoadInput::new(
            project.path().abs(),
            Vec::new(),
            skill_stack(&config_layer_stack),
            bundled_skills_enabled_from_config_stack(&config_layer_stack),
        )
    };
    let input_a = input_for(&project_a);
    let input_b = input_for(&project_b);
    let gate = service.install_test_load_gate();

    let a = {
        let service = Arc::clone(&service);
        let input = input_a.clone();
        tokio::spawn(async move {
            service
                .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                .await
        })
    };
    let b = {
        let service = Arc::clone(&service);
        let input = input_b.clone();
        tokio::spawn(async move {
            service
                .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                .await
        })
    };
    settle().await;
    assert_eq!(
        service.config_load_count(),
        2,
        "distinct roots must each run their own load"
    );

    open_gate(gate);
    a.await.expect("a joins");
    b.await.expect("b joins");
    assert_eq!(service.config_load_count(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cache_hit_after_load_is_fast_and_does_not_reload() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let cwd = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "a", "skill-a", "from a");
    let (service, input) = service_and_input(&codex_home, &cwd, None);

    // First call is a real load.
    service
        .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
        .await;
    assert_eq!(service.config_load_count(), 1);

    // Subsequent concurrent calls hit the cache and must not load again.
    let handles: Vec<_> = (0..8)
        .map(|_| {
            let service = Arc::clone(&service);
            let input = input.clone();
            tokio::spawn(async move {
                service
                    .skills_for_config(&input, Some(Arc::clone(&LOCAL_FS)))
                    .await
            })
        })
        .collect();
    for handle in handles {
        handle.await.expect("caller joins");
    }
    assert_eq!(
        service.config_load_count(),
        1,
        "cache hits must not trigger another load"
    );
}

/// A cancelled root-scan leader must not wedge waiters: the shared slot is
/// removed on drop, a waiter becomes the new leader, and the walk completes.
///
/// This pins the "leader panic/cancel cannot hang waiters" invariant for the
/// per-root single-flight specifically (not just the config-keyed one).
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn cancelled_root_scan_leader_does_not_wedge_waiters() {
    let codex_home = tempfile::tempdir().expect("tempdir");
    let project_a = tempfile::tempdir().expect("tempdir");
    let project_b = tempfile::tempdir().expect("tempdir");
    write_user_skill(&codex_home, "shared", "shared-user-skill", "shared");
    write_repo_skill(&project_a, "project-a");
    write_repo_skill(&project_b, "project-b");
    let config_layer_stack = config_stack(&codex_home, "");
    let service = Arc::new(SkillService::new(
        codex_home.path().abs(),
        /*bundled_skills_enabled*/ true,
    ));
    // Close the root-scan gate so the first leader parks inside its first walk.
    let gate = service.install_test_root_scan_gate();

    let leader = {
        let service = Arc::clone(&service);
        let stack = config_layer_stack.clone();
        tokio::spawn(async move {
            skills_for_config_with_stack(&service, &project_a, &stack, &[]).await
        })
    };
    // Wait deterministically for the leader to register and park on the gate.
    service.wait_for_gated_root_scans(1).await;
    // Abort the leader mid-walk. Its single-flight slot must be cleaned up.
    leader.abort();
    let _ = leader.await;

    // Open the gate and start a fresh load that shares the same roots. It must
    // complete (become the new leader) rather than hang on a dead slot.
    let _ = gate.send(true);
    let outcome = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        skills_for_config_with_stack(&service, &project_b, &config_layer_stack, &[]),
    )
    .await
    .expect("a fresh load must not hang after the leader was cancelled");
    assert!(outcome.skills.iter().any(|s| s.name == "project-b"));
    assert!(outcome.skills.iter().any(|s| s.name == "shared-user-skill"));
}

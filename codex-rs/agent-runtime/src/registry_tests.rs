use super::*;
use pretty_assertions::assert_eq;
use protocol::AgentPath;
use protocol::ThreadId;
use protocol::error::ProtocolErr;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;

fn agent_path(path: &str) -> AgentPath {
    AgentPath::try_from(path).expect("valid agent path")
}

fn agent_metadata(thread_id: ThreadId) -> AgentMetadata {
    AgentMetadata {
        agent_id: Some(thread_id),
        ..Default::default()
    }
}

fn agent_metadata_at_path(thread_id: ThreadId, path: &str) -> AgentMetadata {
    AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(agent_path(path)),
        ..Default::default()
    }
}

#[test]
fn format_agent_nickname_adds_ordinals_after_reset() {
    assert_eq!(
        format_agent_nickname("Plato", /*nickname_reset_count*/ 0),
        "Plato"
    );
    assert_eq!(
        format_agent_nickname("Plato", /*nickname_reset_count*/ 1),
        "Plato the 2nd"
    );
    assert_eq!(
        format_agent_nickname("Plato", /*nickname_reset_count*/ 2),
        "Plato the 3rd"
    );
    assert_eq!(
        format_agent_nickname("Plato", /*nickname_reset_count*/ 10),
        "Plato the 11th"
    );
    assert_eq!(
        format_agent_nickname("Plato", /*nickname_reset_count*/ 20),
        "Plato the 21st"
    );
}

#[test]
fn session_depth_defaults_to_zero_for_root_sources() {
    assert_eq!(session_depth(&SessionSource::Cli), 0);
}

#[test]
fn thread_spawn_depth_increments_and_enforces_limit() {
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn {
        parent_thread_id: ThreadId::new(),
        depth: 1,
        agent_path: None,
        agent_nickname: None,
        agent_role: None,
    });
    let child_depth = next_thread_spawn_depth(&session_source);
    assert_eq!(child_depth, 2);
    assert!(exceeds_thread_spawn_depth_limit(
        child_depth,
        /*max_depth*/ 1
    ));
}

#[test]
fn non_thread_spawn_subagents_default_to_depth_zero() {
    let session_source = SessionSource::SubAgent(SubAgentSource::Review);
    assert_eq!(session_depth(&session_source), 0);
    assert_eq!(next_thread_spawn_depth(&session_source), 1);
    assert!(!exceeds_thread_spawn_depth_limit(
        /*depth*/ 1, /*max_depth*/ 1
    ));
}

#[test]
fn reservation_drop_releases_slot() {
    let registry = Arc::new(AgentRegistry::default());
    let reservation = registry.reserve_spawn_slot(Some(1)).expect("reserve slot");
    drop(reservation);

    let reservation = registry.reserve_spawn_slot(Some(1)).expect("slot released");
    drop(reservation);
}

#[test]
fn commit_holds_slot_until_release() {
    let registry = Arc::new(AgentRegistry::default());
    let reservation = registry.reserve_spawn_slot(Some(1)).expect("reserve slot");
    let thread_id = ThreadId::new();
    assert!(
        reservation
            .commit(agent_metadata(thread_id))
            .expect("commit reservation")
    );

    let err = match registry.reserve_spawn_slot(Some(1)) {
        Ok(_) => panic!("limit should be enforced"),
        Err(err) => err,
    };
    let ProtocolErr::AgentLimitReached { max_threads } = err else {
        panic!("expected ProtocolErr::AgentLimitReached");
    };
    assert_eq!(max_threads, 1);

    registry.release_spawned_thread(thread_id);
    let reservation = registry
        .reserve_spawn_slot(Some(1))
        .expect("slot released after thread removal");
    drop(reservation);
}

#[test]
fn registered_uncounted_agent_can_reserve_and_commit_quota() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = agent_metadata_at_path(thread_id, "/worker");
    registry
        .register_agent_metadata(metadata.clone())
        .expect("register uncounted metadata");

    registry
        .reserve_registered_agent_count(metadata, Some(1))
        .expect("reserve registered quota")
        .expect("uncounted metadata needs a reservation")
        .commit();

    assert!(
        registry
            .agent_metadata_for_thread(thread_id)
            .is_some_and(|metadata| metadata.counted)
    );
    assert!(matches!(
        registry.reserve_spawn_slot(Some(1)),
        Err(ProtocolErr::AgentLimitReached { max_threads: 1 })
    ));
}

#[test]
fn registered_agent_quota_failure_preserves_uncounted_metadata() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = agent_metadata_at_path(thread_id, "/worker");
    registry
        .register_agent_metadata(metadata.clone())
        .expect("register uncounted metadata");

    assert!(matches!(
        registry.reserve_registered_agent_count(metadata, Some(0)),
        Err(ProtocolErr::AgentLimitReached { max_threads: 0 })
    ));
    assert!(
        registry
            .agent_metadata_for_thread(thread_id)
            .is_some_and(|metadata| !metadata.counted)
    );
    assert_eq!(
        registry.agent_id_for_path(&agent_path("/worker")),
        Some(thread_id)
    );
}

#[test]
fn dropped_registered_agent_reservation_rolls_back_and_can_retry() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = agent_metadata_at_path(thread_id, "/worker");
    registry
        .register_agent_metadata(metadata.clone())
        .expect("register uncounted metadata");

    let reservation = registry
        .reserve_registered_agent_count(metadata.clone(), Some(1))
        .expect("reserve registered quota")
        .expect("uncounted metadata needs a reservation");
    drop(reservation);

    assert!(
        registry
            .agent_metadata_for_thread(thread_id)
            .is_some_and(|metadata| !metadata.counted)
    );
    let retry = registry
        .reserve_registered_agent_count(metadata, Some(1))
        .expect("rolled back quota can be reserved again")
        .expect("rolled back metadata is uncounted");
    drop(retry);
}

#[test]
fn dropped_registered_agent_reservation_after_release_does_not_double_decrement() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = agent_metadata_at_path(thread_id, "/worker");
    registry
        .register_agent_metadata(metadata.clone())
        .expect("register uncounted metadata");
    let reservation = registry
        .reserve_registered_agent_count(metadata, Some(1))
        .expect("reserve registered quota")
        .expect("uncounted metadata needs a reservation");

    registry.release_spawned_thread(thread_id);
    drop(reservation);

    let available = registry
        .reserve_spawn_slot(Some(1))
        .expect("release must decrement the registered slot exactly once");
    drop(available);
}

#[test]
fn dropped_registered_agent_reservation_allows_path_move_only_after_rollback() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = agent_metadata_at_path(thread_id, "/worker");
    registry
        .register_agent_metadata(metadata.clone())
        .expect("register uncounted metadata");
    let reservation = registry
        .reserve_registered_agent_count(metadata, Some(1))
        .expect("reserve registered quota")
        .expect("uncounted metadata needs a reservation");

    registry
        .register_agent_metadata(agent_metadata_at_path(thread_id, "/renamed"))
        .expect_err("in-flight identity admission blocks a path move");
    assert_eq!(
        registry.agent_id_for_path(&agent_path("/worker")),
        Some(thread_id)
    );
    assert_eq!(registry.agent_id_for_path(&agent_path("/renamed")), None);
    drop(reservation);
    registry
        .register_agent_metadata(agent_metadata_at_path(thread_id, "/renamed"))
        .expect("path movement remains available after rollback");

    assert!(
        registry
            .agent_metadata_for_thread(thread_id)
            .is_some_and(|metadata| {
                metadata.agent_path.as_ref() == Some(&agent_path("/renamed")) && !metadata.counted
            })
    );
    let available = registry
        .reserve_spawn_slot(Some(1))
        .expect("rollback must release its count before the path moves");
    drop(available);
}

#[test]
fn counted_registered_agent_does_not_reserve_quota_twice() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = agent_metadata_at_path(thread_id, "/worker");
    registry
        .register_agent_metadata(metadata.clone())
        .expect("register uncounted metadata");
    registry
        .reserve_registered_agent_count(metadata.clone(), Some(1))
        .expect("reserve registered quota")
        .expect("uncounted metadata needs a reservation")
        .commit();

    let guard = registry
        .reserve_registered_agent_count(metadata, Some(1))
        .expect("already counted registration is reusable")
        .expect("counted owner still needs identity admission");
    drop(guard);
    assert!(matches!(
        registry.reserve_spawn_slot(Some(1)),
        Err(ProtocolErr::AgentLimitReached { max_threads: 1 })
    ));
}

#[test]
fn registering_same_thread_does_not_downgrade_counted_metadata() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = agent_metadata_at_path(thread_id, "/worker");
    registry
        .register_agent_metadata(metadata.clone())
        .expect("register uncounted metadata");
    registry
        .reserve_registered_agent_count(metadata.clone(), Some(1))
        .expect("reserve registered quota")
        .expect("uncounted metadata needs a reservation")
        .commit();

    registry
        .register_agent_metadata(metadata)
        .expect("refresh same-thread metadata");

    assert!(
        registry
            .agent_metadata_for_thread(thread_id)
            .is_some_and(|metadata| metadata.counted)
    );
    assert!(matches!(
        registry.reserve_spawn_slot(Some(1)),
        Err(ProtocolErr::AgentLimitReached { max_threads: 1 })
    ));
}

#[test]
fn release_ignores_unknown_thread_id() {
    let registry = Arc::new(AgentRegistry::default());
    let reservation = registry.reserve_spawn_slot(Some(1)).expect("reserve slot");
    let thread_id = ThreadId::new();
    assert!(
        reservation
            .commit(agent_metadata(thread_id))
            .expect("commit reservation")
    );

    registry.release_spawned_thread(ThreadId::new());

    let err = match registry.reserve_spawn_slot(Some(1)) {
        Ok(_) => panic!("limit should still be enforced"),
        Err(err) => err,
    };
    let ProtocolErr::AgentLimitReached { max_threads } = err else {
        panic!("expected ProtocolErr::AgentLimitReached");
    };
    assert_eq!(max_threads, 1);

    registry.release_spawned_thread(thread_id);
    let reservation = registry
        .reserve_spawn_slot(Some(1))
        .expect("slot released after real thread removal");
    drop(reservation);
}

#[test]
fn release_is_idempotent_for_registered_threads() {
    let registry = Arc::new(AgentRegistry::default());
    let reservation = registry.reserve_spawn_slot(Some(1)).expect("reserve slot");
    let first_id = ThreadId::new();
    assert!(
        reservation
            .commit(agent_metadata(first_id))
            .expect("commit first reservation")
    );

    registry.release_spawned_thread(first_id);

    let reservation = registry.reserve_spawn_slot(Some(1)).expect("slot reused");
    let second_id = ThreadId::new();
    assert!(
        reservation
            .commit(agent_metadata(second_id))
            .expect("commit second reservation")
    );

    registry.release_spawned_thread(first_id);

    let err = match registry.reserve_spawn_slot(Some(1)) {
        Ok(_) => panic!("limit should still be enforced"),
        Err(err) => err,
    };
    let ProtocolErr::AgentLimitReached { max_threads } = err else {
        panic!("expected ProtocolErr::AgentLimitReached");
    };
    assert_eq!(max_threads, 1);

    registry.release_spawned_thread(second_id);
    let reservation = registry
        .reserve_spawn_slot(Some(1))
        .expect("slot released after second thread removal");
    drop(reservation);
}

#[test]
fn failed_spawn_keeps_nickname_marked_used() {
    let registry = Arc::new(AgentRegistry::default());
    let mut reservation = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve slot");
    let agent_nickname = reservation
        .reserve_agent_nickname_with_preference(&["alpha"], /*preferred*/ None)
        .expect("reserve agent name");
    assert_eq!(agent_nickname, "alpha");
    drop(reservation);

    let mut reservation = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve slot");
    let agent_nickname = reservation
        .reserve_agent_nickname_with_preference(&["alpha", "beta"], /*preferred*/ None)
        .expect("unused name should still be preferred");
    assert_eq!(agent_nickname, "beta");
}

#[test]
fn agent_nickname_resets_used_pool_when_exhausted() {
    let registry = Arc::new(AgentRegistry::default());
    let mut first = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve first slot");
    let first_name = first
        .reserve_agent_nickname_with_preference(&["alpha"], /*preferred*/ None)
        .expect("reserve first agent name");
    let first_id = ThreadId::new();
    assert!(
        first
            .commit(agent_metadata(first_id))
            .expect("commit first agent")
    );
    assert_eq!(first_name, "alpha");

    let mut second = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve second slot");
    let second_name = second
        .reserve_agent_nickname_with_preference(&["alpha"], /*preferred*/ None)
        .expect("name should be reused after pool reset");
    assert_eq!(second_name, "alpha the 2nd");
    let active_agents = registry
        .active_agents
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(active_agents.nickname_reset_count, 1);
}

#[test]
fn released_nickname_stays_used_until_pool_reset() {
    let registry = Arc::new(AgentRegistry::default());

    let mut first = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve first slot");
    let first_name = first
        .reserve_agent_nickname_with_preference(&["alpha"], /*preferred*/ None)
        .expect("reserve first agent name");
    let first_id = ThreadId::new();
    assert!(
        first
            .commit(agent_metadata(first_id))
            .expect("commit first agent")
    );
    assert_eq!(first_name, "alpha");

    registry.release_spawned_thread(first_id);

    let mut second = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve second slot");
    let second_name = second
        .reserve_agent_nickname_with_preference(&["alpha", "beta"], /*preferred*/ None)
        .expect("released name should still be marked used");
    assert_eq!(second_name, "beta");
    let second_id = ThreadId::new();
    assert!(
        second
            .commit(agent_metadata(second_id))
            .expect("commit second agent")
    );
    registry.release_spawned_thread(second_id);

    let mut third = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve third slot");
    let third_name = third
        .reserve_agent_nickname_with_preference(&["alpha", "beta"], /*preferred*/ None)
        .expect("pool reset should permit a duplicate");
    let expected_names = HashSet::from(["alpha the 2nd".to_string(), "beta the 2nd".to_string()]);
    assert!(expected_names.contains(&third_name));
    let active_agents = registry
        .active_agents
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(active_agents.nickname_reset_count, 1);
}

#[test]
fn repeated_resets_advance_the_ordinal_suffix() {
    let registry = Arc::new(AgentRegistry::default());

    let mut first = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve first slot");
    let first_name = first
        .reserve_agent_nickname_with_preference(&["Plato"], /*preferred*/ None)
        .expect("reserve first agent name");
    let first_id = ThreadId::new();
    assert!(
        first
            .commit(agent_metadata(first_id))
            .expect("commit first agent")
    );
    assert_eq!(first_name, "Plato");
    registry.release_spawned_thread(first_id);

    let mut second = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve second slot");
    let second_name = second
        .reserve_agent_nickname_with_preference(&["Plato"], /*preferred*/ None)
        .expect("reserve second agent name");
    let second_id = ThreadId::new();
    assert!(
        second
            .commit(agent_metadata(second_id))
            .expect("commit second agent")
    );
    assert_eq!(second_name, "Plato the 2nd");
    registry.release_spawned_thread(second_id);

    let mut third = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve third slot");
    let third_name = third
        .reserve_agent_nickname_with_preference(&["Plato"], /*preferred*/ None)
        .expect("reserve third agent name");
    assert_eq!(third_name, "Plato the 3rd");
    let active_agents = registry
        .active_agents
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(active_agents.nickname_reset_count, 2);
}

#[test]
fn register_root_thread_indexes_root_path() {
    let registry = Arc::new(AgentRegistry::default());
    let root_thread_id = ThreadId::new();

    registry.register_root_thread(root_thread_id);

    assert_eq!(
        registry.agent_id_for_path(&AgentPath::root()),
        Some(root_thread_id)
    );
}

#[test]
fn reserved_agent_path_is_released_when_spawn_fails() {
    let registry = Arc::new(AgentRegistry::default());
    let mut first = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve first slot");
    first
        .reserve_agent_path(&agent_path("/root/researcher"))
        .expect("reserve first path");
    drop(first);

    let mut second = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve second slot");
    second
        .reserve_agent_path(&agent_path("/root/researcher"))
        .expect("dropped reservation should free the path");
}

#[test]
fn root_scope_agent_path_registration_rejects_duplicates_until_released() {
    let registry = Arc::new(AgentRegistry::default());
    let first = registry
        .reserve_agent_path_registration(&agent_path("/root/project_alpha"))
        .expect("reserve first path");

    let duplicate = registry.reserve_agent_path_registration(&agent_path("/root/project_alpha"));
    let Err(error) = duplicate else {
        panic!("duplicate path should fail");
    };
    assert!(error.to_string().contains("already exists"));

    drop(first);
    registry
        .reserve_agent_path_registration(&agent_path("/root/project_alpha"))
        .expect("released reservation should free the path");
}

#[test]
fn committed_root_scope_agent_path_stays_reserved() {
    let registry = Arc::new(AgentRegistry::default());
    let reservation = registry
        .reserve_agent_path_registration(&agent_path("/root/project_alpha"))
        .expect("reserve path");
    reservation
        .commit(AgentMetadata {
            agent_id: Some(ThreadId::new()),
            agent_path: Some(agent_path("/root/project_alpha")),
            ..Default::default()
        })
        .expect("commit root path");

    let duplicate = registry.reserve_agent_path_registration(&agent_path("/root/project_alpha"));
    assert!(duplicate.is_err());
}

#[test]
fn bare_agent_path_placeholder_can_be_reserved_again() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/project_alpha");
    {
        let mut active_agents = registry
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active_agents.agent_tree.insert(
            path.to_string(),
            AgentMetadata {
                agent_path: Some(path.clone()),
                ..Default::default()
            },
        );
    }

    let reservation = registry
        .reserve_agent_path_registration_for_thread(&path, Some(ThreadId::new()))
        .expect("an ownerless placeholder must not block reservation");
    drop(reservation);
    assert_eq!(registry.agent_id_for_path(&path), None);
    assert_eq!(registry.total_count.load(Ordering::Acquire), 0);
}

#[test]
fn active_path_reservation_blocks_thread_scoped_reservation() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/project_alpha");
    let first = registry
        .reserve_agent_path_registration(&path)
        .expect("reserve first path");

    let error = registry
        .reserve_agent_path_registration_for_thread(&path, Some(ThreadId::new()))
        .err()
        .expect("an active reservation must not be taken over");
    assert!(error.to_string().contains("already exists"));
    drop(first);
}

#[test]
fn same_thread_uncounted_leftover_can_be_reserved_again() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/project_alpha");
    let thread_id = ThreadId::new();
    registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(path.clone()),
            ..Default::default()
        })
        .expect("register uncounted metadata");

    let reservation = registry
        .reserve_agent_path_registration_for_thread(&path, Some(thread_id))
        .expect("same-thread uncounted leftover must be reclaimable");
    reservation
        .commit(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(path.clone()),
            ..Default::default()
        })
        .expect("commit reclaimed reservation");
    assert_eq!(registry.agent_id_for_path(&path), Some(thread_id));
    assert_eq!(registry.total_count.load(Ordering::Acquire), 0);
}

#[test]
fn different_thread_leftover_still_blocks_reservation() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/project_alpha");
    let owner_thread_id = ThreadId::new();
    registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(owner_thread_id),
            agent_path: Some(path.clone()),
            ..Default::default()
        })
        .expect("register owner metadata");

    let error = registry
        .reserve_agent_path_registration_for_thread(&path, Some(ThreadId::new()))
        .err()
        .expect("a different thread's path must stay reserved");
    assert!(error.to_string().contains("already exists"));
    assert_eq!(
        registry.agent_id_for_path(&path),
        Some(owner_thread_id)
    );
}

#[test]
fn counted_same_thread_metadata_still_blocks_reservation() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/project_alpha");
    let thread_id = ThreadId::new();
    registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(path.clone()),
            counted: true,
            ..Default::default()
        })
        .expect("register counted metadata");

    let error = registry
        .reserve_agent_path_registration_for_thread(&path, Some(thread_id))
        .err()
        .expect("counted metadata must not be silently replaced");
    assert!(error.to_string().contains("already exists"));
}

#[test]
fn direct_metadata_registration_does_not_replace_an_existing_path_owner() {
    let registry = Arc::new(AgentRegistry::default());
    let agent_path = agent_path("/root/project_alpha");
    let first_thread_id = ThreadId::new();
    let second_thread_id = ThreadId::new();
    registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(first_thread_id),
            agent_path: Some(agent_path.clone()),
            ..Default::default()
        })
        .expect("first owner should register");

    let error = registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(second_thread_id),
            agent_path: Some(agent_path.clone()),
            ..Default::default()
        })
        .expect_err("second owner should be rejected");

    assert!(error.to_string().contains("already exists"));
    assert_eq!(
        registry.agent_id_for_path(&agent_path),
        Some(first_thread_id)
    );
}

#[test]
fn direct_metadata_registration_does_not_replace_an_active_path_reservation() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/project_alpha");
    let reserved_thread_id = ThreadId::new();
    let competing_thread_id = ThreadId::new();
    let reservation = registry
        .reserve_agent_path_registration(&path)
        .expect("reserve path");

    let error = registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(competing_thread_id),
            agent_path: Some(path.clone()),
            ..Default::default()
        })
        .expect_err("direct registration must not replace a reservation placeholder");
    assert!(error.to_string().contains("already exists"));
    assert_eq!(registry.agent_id_for_path(&path), None);

    reservation
        .commit(AgentMetadata {
            agent_id: Some(reserved_thread_id),
            agent_path: Some(path.clone()),
            ..Default::default()
        })
        .expect("reservation owner should commit");
    assert_eq!(registry.agent_id_for_path(&path), Some(reserved_thread_id));
}

#[test]
fn spawn_commit_rejects_pathful_metadata_without_a_path_reservation() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/unreserved");
    let reservation = registry
        .reserve_spawn_slot(Some(1))
        .expect("reserve spawn slot");

    let error = reservation
        .commit(AgentMetadata {
            agent_id: Some(ThreadId::new()),
            agent_path: Some(path.clone()),
            ..Default::default()
        })
        .expect_err("pathful spawn commit must require a reservation");
    assert!(
        error
            .to_string()
            .contains("requires an active spawn reservation")
    );
    assert_eq!(registry.agent_id_for_path(&path), None);
    registry
        .reserve_spawn_slot(Some(1))
        .expect("rejected commit must release the spawn slot");
}

#[test]
fn direct_metadata_registration_moves_the_same_owner_without_leaving_an_alias() {
    let registry = Arc::new(AgentRegistry::default());
    let old_path = agent_path("/root/old");
    let new_path = agent_path("/root/new");
    let thread_id = ThreadId::new();
    registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(old_path.clone()),
            ..Default::default()
        })
        .expect("initial path should register");
    registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(new_path.clone()),
            ..Default::default()
        })
        .expect("same owner should move paths");

    assert_eq!(registry.agent_id_for_path(&old_path), None);
    assert_eq!(registry.agent_id_for_path(&new_path), Some(thread_id));
}

#[test]
fn reserved_root_path_commit_moves_same_owner_without_leaving_alias() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let old_path = agent_path("/old");
    let new_path = agent_path("/new");
    registry
        .register_agent_metadata(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(old_path.clone()),
            ..Default::default()
        })
        .expect("register old path");
    registry
        .reserve_agent_path_registration(&new_path)
        .expect("reserve new path")
        .commit(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(new_path.clone()),
            ..Default::default()
        })
        .expect("commit new path");

    assert_eq!(registry.agent_id_for_path(&old_path), None);
    assert_eq!(registry.agent_id_for_path(&new_path), Some(thread_id));
}

#[test]
fn unavailable_owner_commit_releases_reserved_root_path_placeholder() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let path = agent_path("/deleting");
    let reservation = registry
        .reserve_agent_path_registration(&path)
        .expect("reserve path");
    assert_eq!(
        registry.begin_agent_subtree_deletion(&[thread_id]),
        AgentSubtreeDeletionAdmission::Started
    );

    reservation
        .commit(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(path.clone()),
            ..Default::default()
        })
        .expect("unavailable owner commit should be safely skipped");

    registry
        .reserve_agent_path_registration(&path)
        .expect("skipped commit must release the placeholder");
}

#[test]
fn unavailable_spawn_commit_releases_reserved_path_and_spawn_slot() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let path = agent_path("/deleting_spawn");
    let mut reservation = registry
        .reserve_spawn_slot(Some(1))
        .expect("reserve spawn slot");
    reservation
        .reserve_agent_path(&path)
        .expect("reserve spawn path");
    assert_eq!(
        registry.begin_agent_subtree_deletion(&[thread_id]),
        AgentSubtreeDeletionAdmission::Started
    );

    assert!(
        !reservation
            .commit(AgentMetadata {
                agent_id: Some(thread_id),
                agent_path: Some(path.clone()),
                ..Default::default()
            })
            .expect("unavailable owner should produce a skipped commit")
    );

    let mut replacement = registry
        .reserve_spawn_slot(Some(1))
        .expect("skipped commit must release the spawn slot");
    replacement
        .reserve_agent_path(&path)
        .expect("skipped commit must release the path placeholder");
}

#[test]
fn releasing_root_scope_agent_path_does_not_decrement_spawn_count() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let reservation = registry
        .reserve_agent_path_registration(&agent_path("/project_alpha"))
        .expect("reserve path");
    reservation
        .commit(AgentMetadata {
            agent_id: Some(thread_id),
            agent_path: Some(agent_path("/project_alpha")),
            ..Default::default()
        })
        .expect("commit root path");

    registry.release_spawned_thread(thread_id);
    registry
        .reserve_spawn_slot(Some(1))
        .expect("root-scope release should not underflow spawn count");
}

#[test]
fn committed_agent_path_is_indexed_until_release() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let mut reservation = registry
        .reserve_spawn_slot(/*max_threads*/ None)
        .expect("reserve slot");
    reservation
        .reserve_agent_path(&agent_path("/root/researcher"))
        .expect("reserve path");
    assert!(
        reservation
            .commit(AgentMetadata {
                agent_id: Some(thread_id),
                agent_path: Some(agent_path("/root/researcher")),
                ..Default::default()
            })
            .expect("commit reserved agent path")
    );

    assert_eq!(
        registry.agent_id_for_path(&agent_path("/root/researcher")),
        Some(thread_id)
    );

    registry.release_spawned_thread(thread_id);
    assert_eq!(
        registry.agent_id_for_path(&agent_path("/root/researcher")),
        None
    );
}

#[test]
fn loaded_subagent_rehydration_restores_count_once() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    let metadata = AgentMetadata {
        agent_id: Some(thread_id),
        agent_path: Some(agent_path("/root/reviewer")),
        ..Default::default()
    };

    registry
        .rehydrate_live_agent_metadata(metadata.clone(), true)
        .expect("rehydrate loaded subagent");
    registry
        .rehydrate_live_agent_metadata(metadata, true)
        .expect("repeat rehydration is idempotent");
    assert!(matches!(
        registry.reserve_spawn_slot(Some(1)),
        Err(ProtocolErr::AgentLimitReached { max_threads: 1 })
    ));

    registry.release_spawned_thread(thread_id);
    registry
        .reserve_spawn_slot(Some(1))
        .expect("release decrements the restored count exactly once");
}

#[test]
fn loaded_root_rehydration_does_not_consume_spawn_quota() {
    let registry = Arc::new(AgentRegistry::default());
    registry
        .rehydrate_live_agent_metadata(
            AgentMetadata {
                agent_id: Some(ThreadId::new()),
                agent_path: Some(agent_path("/project")),
                ..Default::default()
            },
            false,
        )
        .expect("rehydrate loaded root");

    registry
        .reserve_spawn_slot(Some(1))
        .expect("root rehydration must remain uncounted");
}

#[test]
fn loaded_agent_rehydration_rejects_a_different_path_owner() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/reviewer");
    registry
        .rehydrate_live_agent_metadata(
            AgentMetadata {
                agent_id: Some(ThreadId::new()),
                agent_path: Some(path.clone()),
                ..Default::default()
            },
            true,
        )
        .expect("register first live owner");

    let error = registry
        .rehydrate_live_agent_metadata(
            AgentMetadata {
                agent_id: Some(ThreadId::new()),
                agent_path: Some(path),
                ..Default::default()
            },
            true,
        )
        .expect_err("different live owner must be rejected");
    assert!(error.to_string().contains("already exists"));
}

#[test]
fn loaded_agent_rehydration_moves_the_same_thread_to_its_persisted_path() {
    let registry = Arc::new(AgentRegistry::default());
    let thread_id = ThreadId::new();
    registry
        .rehydrate_live_agent_metadata(
            AgentMetadata {
                agent_id: Some(thread_id),
                agent_path: Some(agent_path("/root/old_reviewer")),
                ..Default::default()
            },
            true,
        )
        .expect("register stale live path");

    registry
        .rehydrate_live_agent_metadata(
            AgentMetadata {
                agent_id: Some(thread_id),
                agent_path: Some(agent_path("/root/reviewer")),
                ..Default::default()
            },
            true,
        )
        .expect("move the same live thread to its persisted path");
    assert_eq!(
        registry.agent_id_for_path(&agent_path("/root/old_reviewer")),
        None
    );
    assert_eq!(
        registry.agent_id_for_path(&agent_path("/root/reviewer")),
        Some(thread_id)
    );
    assert!(matches!(
        registry.reserve_spawn_slot(Some(1)),
        Err(ProtocolErr::AgentLimitReached { max_threads: 1 })
    ));
    registry.release_spawned_thread(thread_id);
    registry
        .reserve_spawn_slot(Some(1))
        .expect("path migration must not double-count the live thread");
}

#[test]
fn loaded_agent_rehydration_rejects_an_active_path_reservation() {
    let registry = Arc::new(AgentRegistry::default());
    let path = agent_path("/root/reviewer");
    let reservation = registry
        .reserve_agent_path_registration(&path)
        .expect("reserve target path");

    let error = registry
        .rehydrate_live_agent_metadata(
            AgentMetadata {
                agent_id: Some(ThreadId::new()),
                agent_path: Some(path),
                ..Default::default()
            },
            true,
        )
        .expect_err("rehydration must not replace an active reservation");
    assert!(error.to_string().contains("active reservation"));
    drop(reservation);
}

#[test]
fn closing_parent_rejects_an_inflight_child_at_commit() {
    let registry = Arc::new(AgentRegistry::default());
    let parent_thread_id = ThreadId::new();
    let child_thread_id = ThreadId::new();
    let child_path = agent_path("/root/late_child");
    let mut reservation = registry
        .reserve_spawn_slot(None)
        .expect("reserve child before close gate");
    reservation
        .reserve_agent_path(&child_path)
        .expect("reserve late child path");
    assert_eq!(
        registry.begin_agent_subtree_deletion(&[parent_thread_id]),
        AgentSubtreeDeletionAdmission::Started
    );

    assert!(
        !reservation
            .commit_for_parent(
                AgentMetadata {
                    agent_id: Some(child_thread_id),
                    agent_path: Some(child_path.clone()),
                    ..Default::default()
                },
                parent_thread_id,
            )
            .expect("closing parent produces a rejected commit")
    );
    assert_eq!(registry.agent_id_for_path(&child_path), None);
    registry.cancel_agent_subtree_deletion(&[parent_thread_id]);
    registry
        .reserve_spawn_slot(Some(1))
        .expect("rejected inflight child releases its spawn count");
}

#[test]
fn closing_parent_rolls_back_registered_child_count_promotion() {
    let registry = Arc::new(AgentRegistry::default());
    let parent_thread_id = ThreadId::new();
    let child_thread_id = ThreadId::new();
    let child_path = agent_path("/root/reactivating_child");
    let metadata = AgentMetadata {
        agent_id: Some(child_thread_id),
        agent_path: Some(child_path),
        ..Default::default()
    };
    registry
        .rehydrate_live_agent_metadata(metadata.clone(), false)
        .expect("register unloaded child metadata");
    let mut reservation = registry
        .reserve_registered_agent_count(metadata, Some(1))
        .expect("reserve reactivation count")
        .expect("uncounted child needs a promotion reservation");
    assert_eq!(
        registry.begin_agent_subtree_deletion(&[parent_thread_id]),
        AgentSubtreeDeletionAdmission::Started
    );
    assert!(
        !reservation.commit_for_parent(parent_thread_id),
        "parent close gate must reject final reactivation"
    );
    drop(reservation);
    registry.cancel_agent_subtree_deletion(&[parent_thread_id]);
    registry
        .reserve_spawn_slot(Some(1))
        .expect("failed reactivation must roll back count promotion");
}

#[test]
fn registered_resume_guard_preserves_metadata_and_serializes_identity() {
    for counted in [false, true] {
        let registry = Arc::new(AgentRegistry::default());
        let id = ThreadId::new();
        let parent = ThreadId::new();
        let metadata = agent_metadata_at_path(id, "/root/retained");
        registry
            .rehydrate_live_agent_metadata(metadata.clone(), counted)
            .unwrap();
        registry.update_last_task_message(id, "newer task".into());
        let mut guard = registry
            .reserve_registered_agent_count(metadata.clone(), Some(1))
            .unwrap()
            .expect("identity guard in both count states");
        assert!(
            registry
                .reserve_registered_agent_count(metadata.clone(), Some(1))
                .is_err()
        );
        assert!(registry.register_agent_metadata(metadata.clone()).is_err());
        assert!(
            registry
                .rehydrate_live_agent_metadata(metadata.clone(), true)
                .is_err()
        );
        let mut different = metadata.clone();
        different.agent_id = Some(ThreadId::new());
        assert!(
            registry
                .rehydrate_live_agent_metadata(different, true)
                .is_err()
        );
        registry.update_last_task_message(id, "updated while resuming".into());
        assert!(guard.commit_for_parent(parent));
        assert!(!guard.commit_for_parent(parent), "commit exactly once");
        assert_eq!(
            registry
                .agent_metadata_for_thread(id)
                .unwrap()
                .last_task_message
                .as_deref(),
            Some("updated while resuming")
        );
        drop(guard);
        assert!(registry.agent_metadata_for_thread(id).unwrap().counted);
        drop(
            registry
                .reserve_registered_agent_count(metadata, Some(0))
                .unwrap(),
        );
        assert!(registry.agent_metadata_for_thread(id).unwrap().counted);
        assert!(matches!(
            registry.reserve_spawn_slot(Some(1)),
            Err(ProtocolErr::AgentLimitReached { .. })
        ));
    }
}

#[test]
fn registered_resume_guard_failure_rolls_back_only_its_increment() {
    for counted in [false, true] {
        let registry = Arc::new(AgentRegistry::default());
        let id = ThreadId::new();
        let parent = ThreadId::new();
        let metadata = agent_metadata_at_path(id, "/root/retained");
        registry
            .rehydrate_live_agent_metadata(metadata.clone(), counted)
            .unwrap();
        let mut guard = registry
            .reserve_registered_agent_count(metadata.clone(), Some(1))
            .unwrap()
            .unwrap();
        let mut moved = metadata.clone();
        moved.agent_path = Some(agent_path("/another_root/retained"));
        assert!(registry.register_agent_metadata(moved.clone()).is_err());
        assert!(registry.rehydrate_live_agent_metadata(moved, true).is_err());
        assert_eq!(
            registry.agent_id_for_path(&agent_path("/root/retained")),
            Some(id)
        );
        assert_eq!(
            registry.agent_id_for_path(&agent_path("/another_root/retained")),
            None
        );
        registry.begin_agent_subtree_deletion(&[parent]);
        assert!(!guard.commit_for_parent(parent));
        assert!(
            registry.agent_metadata_for_thread(id).unwrap().counted,
            "failed admission retains count until runtime cleanup finishes"
        );
        drop(guard);
        assert_eq!(
            registry.agent_metadata_for_thread(id).unwrap().counted,
            counted
        );
        registry.cancel_agent_subtree_deletion(&[parent]);
        drop(
            registry
                .reserve_registered_agent_count(metadata, Some(1))
                .unwrap(),
        );
        if !counted {
            drop(
                registry
                    .reserve_spawn_slot(Some(1))
                    .expect("increment rolled back once"),
            );
        }
    }
}

#[test]
fn registered_resume_guard_close_and_replacement_cannot_double_decrement_or_revive() {
    for counted in [false, true] {
        let registry = Arc::new(AgentRegistry::default());
        let id = ThreadId::new();
        let parent = ThreadId::new();
        let metadata = agent_metadata_at_path(id, "/root/retained");
        registry
            .rehydrate_live_agent_metadata(metadata.clone(), counted)
            .unwrap();
        let mut guard = registry
            .reserve_registered_agent_count(metadata.clone(), Some(1))
            .unwrap()
            .unwrap();
        registry.release_spawned_thread(id);
        assert!(!guard.commit_for_parent(parent));
        assert!(
            registry.register_agent_metadata(metadata.clone()).is_err(),
            "token prevents ABA"
        );
        drop(guard);
        let mut replacement = metadata;
        let replacement_id = ThreadId::new();
        replacement.agent_id = Some(replacement_id);
        registry
            .rehydrate_live_agent_metadata(replacement, true)
            .unwrap();
        assert!(
            registry
                .agent_metadata_for_thread(replacement_id)
                .unwrap()
                .counted
        );
        registry.begin_agent_subtree_deletion(&[replacement_id]);
        registry.finish_agent_subtree_deletion(&[replacement_id]);
        assert!(registry.agent_metadata_for_thread(replacement_id).is_none());
        drop(
            registry
                .reserve_spawn_slot(Some(1))
                .expect("neither old guard nor close leaks count"),
        );
    }
}

#[test]
fn agent_subtree_deletion_admission_rejects_inflight_and_deleted_ids() {
    let registry = AgentRegistry::default();
    let parent_id = ThreadId::new();
    let child_id = ThreadId::new();
    let thread_ids = [parent_id, child_id];

    assert_eq!(
        registry.begin_agent_subtree_deletion(&thread_ids),
        AgentSubtreeDeletionAdmission::Started
    );
    assert_eq!(
        registry.begin_agent_subtree_deletion(&thread_ids),
        AgentSubtreeDeletionAdmission::Conflict
    );
    registry.cancel_agent_subtree_deletion(&thread_ids);
    assert_eq!(
        registry.begin_agent_subtree_deletion(&thread_ids),
        AgentSubtreeDeletionAdmission::Started
    );
    registry.finish_agent_subtree_deletion(&thread_ids);
    assert_eq!(
        registry.begin_agent_subtree_deletion(&thread_ids),
        AgentSubtreeDeletionAdmission::AlreadyDeleted
    );
}

#[test]
fn agent_subtree_deletion_admission_reports_descendant_conflict() {
    let registry = AgentRegistry::default();
    let parent_id = ThreadId::new();
    let child_id = ThreadId::new();

    assert_eq!(
        registry.begin_agent_subtree_deletion(&[child_id]),
        AgentSubtreeDeletionAdmission::Started
    );
    assert_eq!(
        registry.begin_agent_subtree_deletion(&[parent_id, child_id]),
        AgentSubtreeDeletionAdmission::Conflict
    );
}

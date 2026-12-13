use super::*;
use pretty_assertions::assert_eq;
use protocol::AgentPath;
use protocol::ThreadId;
use protocol::error::ProtocolErr;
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
        registry
            .agent_metadata_for_thread(thread_id)
            .and_then(|metadata| metadata.agent_path),
        Some(agent_path("/worker"))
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
fn closing_parent_rolls_back_registered_child_count_promotion() {
    let registry = Arc::new(AgentRegistry::default());
    let parent_thread_id = ThreadId::new();
    let child_thread_id = ThreadId::new();
    let metadata = AgentMetadata {
        agent_id: Some(child_thread_id),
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

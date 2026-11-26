use super::*;
use crate::session::history_test_support::SessionStateHistoryTestSupport;
use crate::session::tests::make_session_configuration_for_tests;
use pretty_assertions::assert_eq;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::protocol::CreditsSnapshot;
use protocol::protocol::RateLimitWindow;

#[tokio::test]
async fn history_len_tracks_the_authoritative_raw_history() {
    let session_configuration = make_session_configuration_for_tests().await;
    let mut state = SessionState::new(session_configuration);
    assert_eq!(state.history_len(), 0);

    state.replace_history_for_test(
        vec![
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "first".to_string(),
                }],
                phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "second".to_string(),
                }],
                phase: None,
            },
        ],
        None,
    );
    assert_eq!(state.history_len(), state.clone_history().raw_items().len());
    assert_eq!(state.history_len(), 2);

    state.replace_history_with_compact_window_start(
        state.clone_history().raw_items().to_vec(),
        None,
        Some(1),
    );
    assert_eq!(
        state
            .clone_in_memory_history_snapshot()
            .compact_window_start,
        Some(1)
    );
    state.replace_history_for_test(
        vec![ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "compacted".to_string(),
            }],
            phase: None,
        }],
        None,
    );
    assert_eq!(state.history_len(), 1);
    assert_eq!(
        state
            .clone_in_memory_history_snapshot()
            .compact_window_start,
        None
    );
}

#[tokio::test]
// Verifies connector merging deduplicates repeated IDs.
async fn merge_connector_selection_deduplicates_entries() {
    let session_configuration = make_session_configuration_for_tests().await;
    let mut state = SessionState::new(session_configuration);
    let merged = state.merge_connector_selection([
        "calendar".to_string(),
        "calendar".to_string(),
        "drive".to_string(),
    ]);

    assert_eq!(
        merged,
        HashSet::from(["calendar".to_string(), "drive".to_string()])
    );
}

#[tokio::test]
// Verifies clearing connector selection removes all saved IDs.
async fn clear_connector_selection_removes_entries() {
    let session_configuration = make_session_configuration_for_tests().await;
    let mut state = SessionState::new(session_configuration);
    state.merge_connector_selection(["calendar".to_string()]);

    state.clear_connector_selection();

    assert_eq!(state.get_connector_selection(), HashSet::new());
}

#[tokio::test]
async fn set_rate_limits_defaults_limit_id_to_codex_when_missing() {
    let session_configuration = make_session_configuration_for_tests().await;
    let mut state = SessionState::new(session_configuration);

    state.set_rate_limits(RateLimitSnapshot {
        limit_id: None,
        limit_name: None,
        primary: Some(RateLimitWindow {
            used_percent: 12.0,
            window_minutes: Some(60),
            resets_at: Some(100),
        }),
        secondary: None,
        credits: None,
        plan_type: None,
        rate_limit_reached_type: None,
    });

    assert_eq!(
        state
            .latest_rate_limits
            .as_ref()
            .and_then(|v| v.limit_id.clone()),
        Some("codex".to_string())
    );
}

#[tokio::test]
async fn set_rate_limits_defaults_to_codex_when_limit_id_missing_after_other_bucket() {
    let session_configuration = make_session_configuration_for_tests().await;
    let mut state = SessionState::new(session_configuration);

    state.set_rate_limits(RateLimitSnapshot {
        limit_id: Some("codex_other".to_string()),
        limit_name: Some("codex_other".to_string()),
        primary: Some(RateLimitWindow {
            used_percent: 20.0,
            window_minutes: Some(60),
            resets_at: Some(200),
        }),
        secondary: None,
        credits: None,
        plan_type: None,
        rate_limit_reached_type: None,
    });
    state.set_rate_limits(RateLimitSnapshot {
        limit_id: None,
        limit_name: None,
        primary: Some(RateLimitWindow {
            used_percent: 30.0,
            window_minutes: Some(60),
            resets_at: Some(300),
        }),
        secondary: None,
        credits: None,
        plan_type: None,
        rate_limit_reached_type: None,
    });

    assert_eq!(
        state
            .latest_rate_limits
            .as_ref()
            .and_then(|v| v.limit_id.clone()),
        Some("codex".to_string())
    );
}

#[tokio::test]
async fn set_rate_limits_carries_credits_and_plan_type_from_codex_to_codex_other() {
    let session_configuration = make_session_configuration_for_tests().await;
    let mut state = SessionState::new(session_configuration);

    state.set_rate_limits(RateLimitSnapshot {
        limit_id: Some("codex".to_string()),
        limit_name: Some("codex".to_string()),
        primary: Some(RateLimitWindow {
            used_percent: 10.0,
            window_minutes: Some(60),
            resets_at: Some(100),
        }),
        secondary: None,
        credits: Some(CreditsSnapshot {
            has_credits: true,
            unlimited: false,
            balance: Some("50".to_string()),
        }),
        plan_type: Some(protocol::account::PlanType::Plus),
        rate_limit_reached_type: None,
    });

    state.set_rate_limits(RateLimitSnapshot {
        limit_id: Some("codex_other".to_string()),
        limit_name: None,
        primary: Some(RateLimitWindow {
            used_percent: 30.0,
            window_minutes: Some(120),
            resets_at: Some(200),
        }),
        secondary: None,
        credits: None,
        plan_type: None,
        rate_limit_reached_type: None,
    });

    assert_eq!(
        state.latest_rate_limits,
        Some(RateLimitSnapshot {
            limit_id: Some("codex_other".to_string()),
            limit_name: None,
            primary: Some(RateLimitWindow {
                used_percent: 30.0,
                window_minutes: Some(120),
                resets_at: Some(200),
            }),
            secondary: None,
            credits: Some(CreditsSnapshot {
                has_credits: true,
                unlimited: false,
                balance: Some("50".to_string()),
            }),
            plan_type: Some(protocol::account::PlanType::Plus),
            rate_limit_reached_type: None,
        })
    );
}

fn orphan_clamp_state_with_start(start: Option<usize>) -> SessionState {
    let session_configuration =
        futures::executor::block_on(make_session_configuration_for_tests());
    let mut state = SessionState::new(session_configuration);
    state.set_compact_window_start_for_test(start);
    state
}

/// A single mid-history removal strictly before the start shifts the start left
/// by one, keeping it on the same logical boundary.
#[test]
fn compact_window_start_shifts_left_for_removal_before_start() {
    let mut state = orphan_clamp_state_with_start(Some(4));
    state.shift_compact_window_start_for_removed_indices(&[2]);
    assert_eq!(state.compact_replacement_history_len(), Some(3));
}

/// A removal at or after the start leaves the start unchanged.
#[test]
fn compact_window_start_unchanged_for_removal_after_start() {
    let mut state = orphan_clamp_state_with_start(Some(2));
    state.shift_compact_window_start_for_removed_indices(&[5]);
    assert_eq!(state.compact_replacement_history_len(), Some(2));
}

/// A removal exactly at the start does not move it: only strictly-before
/// removals count.
#[test]
fn compact_window_start_unchanged_for_removal_at_start() {
    let mut state = orphan_clamp_state_with_start(Some(2));
    state.shift_compact_window_start_for_removed_indices(&[2]);
    assert_eq!(state.compact_replacement_history_len(), Some(2));
}

/// Multiple removals spanning the start shift it by only the count strictly
/// before it, not the total removal count.
#[test]
fn compact_window_start_shifts_by_only_pre_start_removals() {
    let mut state = orphan_clamp_state_with_start(Some(3));
    // Indices 1 and 2 are before the start; 3 (at start) and 5 (after) do not
    // count. Total removals is 4, but the start must drop by only 2.
    state.shift_compact_window_start_for_removed_indices(&[1, 2, 3, 5]);
    assert_eq!(state.compact_replacement_history_len(), Some(1));
}

/// The start never grows and a `None` start stays `None`.
#[test]
fn compact_window_start_never_grows_or_becomes_some() {
    let mut none_state = orphan_clamp_state_with_start(None);
    none_state.shift_compact_window_start_for_removed_indices(&[0, 1]);
    assert_eq!(none_state.compact_replacement_history_len(), None);

    let mut zero_state = orphan_clamp_state_with_start(Some(0));
    zero_state.shift_compact_window_start_for_removed_indices(&[0, 1, 2]);
    assert_eq!(zero_state.compact_replacement_history_len(), Some(0));
}

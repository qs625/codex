use pretty_assertions::assert_eq;
use tempfile::TempDir;

use crate::model::ExecutionStatus;
use crate::model::RolloutStatus;
use crate::raw_event::RawTraceEventPayload;
use crate::reducer::test_support::create_started_writer;
use crate::reducer::test_support::expect_replay_error;
use crate::reducer::test_support::start_turn;
use crate::replay_bundle;

#[test]
fn duplicate_thread_end_is_reducer_error() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    writer.append(RawTraceEventPayload::ThreadEnded {
        thread_id: "thread-root".to_string(),
        status: RolloutStatus::Completed,
    })?;
    writer.append(RawTraceEventPayload::ThreadEnded {
        thread_id: "thread-root".to_string(),
        status: RolloutStatus::Aborted,
    })?;

    expect_replay_error(&temp, "duplicate thread end for thread-root")
}

#[test]
fn duplicate_codex_turn_end_is_reducer_error() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    start_turn(&writer, "turn-1")?;
    writer.append(RawTraceEventPayload::CodexTurnEnded {
        codex_turn_id: "turn-1".to_string(),
        status: ExecutionStatus::Completed,
    })?;
    writer.append(RawTraceEventPayload::CodexTurnEnded {
        codex_turn_id: "turn-1".to_string(),
        status: ExecutionStatus::Cancelled,
    })?;

    expect_replay_error(&temp, "duplicate codex turn end for turn-1")
}

#[test]
fn rollout_end_converges_running_thread_and_turn() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    start_turn(&writer, "turn-1")?;
    let rollout_end = writer.append(RawTraceEventPayload::RolloutEnded {
        status: RolloutStatus::Aborted,
    })?;

    let rollout = replay_bundle(temp.path())?;
    assert_eq!(rollout.status, RolloutStatus::Aborted);
    assert_eq!(rollout.ended_at_unix_ms, Some(rollout_end.wall_time_unix_ms));

    let thread = &rollout.threads["thread-root"].execution;
    assert_eq!(thread.status, ExecutionStatus::Aborted);
    assert_eq!(thread.ended_seq, Some(rollout_end.seq));
    let turn = &rollout.codex_turns["turn-1"].execution;
    assert_eq!(turn.status, ExecutionStatus::Aborted);
    assert_eq!(turn.ended_seq, Some(rollout_end.seq));

    Ok(())
}

#[test]
fn rollout_end_does_not_overwrite_already_terminal_thread() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    writer.append(RawTraceEventPayload::ThreadEnded {
        thread_id: "thread-root".to_string(),
        status: RolloutStatus::Completed,
    })?;
    writer.append(RawTraceEventPayload::RolloutEnded {
        status: RolloutStatus::Aborted,
    })?;

    let rollout = replay_bundle(temp.path())?;
    assert_eq!(
        rollout.threads["thread-root"].execution.status,
        ExecutionStatus::Completed
    );
    assert_eq!(rollout.status, RolloutStatus::Aborted);
    Ok(())
}

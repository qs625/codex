use std::fs;

use pretty_assertions::assert_eq;
use tempfile::TempDir;

use crate::bundle::MANIFEST_FILE_NAME;
use crate::bundle::RAW_EVENT_LOG_FILE_NAME;
use crate::bundle::TRACE_MANIFEST_SCHEMA_VERSION;
use crate::raw_event::RAW_TRACE_EVENT_SCHEMA_VERSION;
use crate::raw_event::RawTraceEventPayload;
use crate::reducer::test_support::create_started_writer;
use crate::reducer::test_support::expect_replay_error;
use crate::reducer::test_support::start_turn;
use crate::replay_bundle;

#[test]
fn replay_rejects_unsupported_manifest_schema_version() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    start_turn(&writer, "turn-1")?;
    drop(writer);

    let manifest_path = temp.path().join(MANIFEST_FILE_NAME);
    let mut manifest: serde_json::Value = serde_json::from_str(&fs::read_to_string(&manifest_path)?)?;
    manifest["schema_version"] = serde_json::json!(TRACE_MANIFEST_SCHEMA_VERSION + 1);
    fs::write(&manifest_path, serde_json::to_string(&manifest)?)?;

    expect_replay_error(
        &temp,
        &format!(
            "unsupported trace manifest schema_version {}",
            TRACE_MANIFEST_SCHEMA_VERSION + 1
        ),
    )
}

#[test]
fn replay_rejects_unsupported_event_schema_version() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    writer.append(RawTraceEventPayload::RolloutEnded {
        status: crate::model::RolloutStatus::Completed,
    })?;
    drop(writer);

    let event_log_path = temp.path().join(RAW_EVENT_LOG_FILE_NAME);
    let mut events: Vec<serde_json::Value> = fs::read_to_string(&event_log_path)?
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<_, _>>()?;
    let last = events.last_mut().expect("at least one event");
    last["schema_version"] = serde_json::json!(RAW_TRACE_EVENT_SCHEMA_VERSION + 1);
    let body = events
        .iter()
        .map(serde_json::to_string)
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    fs::write(&event_log_path, format!("{body}\n"))?;

    expect_replay_error(
        &temp,
        &format!(
            "unsupported trace event schema_version {}",
            RAW_TRACE_EVENT_SCHEMA_VERSION + 1
        ),
    )
}

#[test]
fn replay_accepts_current_schema_versions() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    start_turn(&writer, "turn-1")?;

    let rollout = replay_bundle(temp.path())?;
    assert_eq!(rollout.schema_version, crate::bundle::REDUCED_TRACE_SCHEMA_VERSION);
    Ok(())
}

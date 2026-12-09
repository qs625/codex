//! Shared best-effort helpers for recording raw trace payloads and events.
//!
//! Trace recording must never fail the caller, but modules differ in how much
//! they want to surface a recording failure: model-facing hot paths stay
//! silent, while tool/code-cell boundaries log a warning. Both behaviours are
//! explicit here so callers pick one by name instead of inheriting whichever
//! copy they happened to paste.

use serde::Serialize;
use tracing::warn;

use crate::model::AgentThreadId;
use crate::model::TurnId;
use crate::payload::RawPayloadKind;
use crate::payload::RawPayloadRef;
use crate::raw_event::RawTraceEventContext;
use crate::raw_event::RawTraceEventPayload;
use crate::writer::TraceWriter;

/// Writes a JSON payload, discarding any failure silently.
pub(crate) fn write_json_payload_silent_best_effort(
    writer: &TraceWriter,
    kind: RawPayloadKind,
    payload: &impl Serialize,
) -> Option<RawPayloadRef> {
    writer.write_json_payload(kind, payload).ok()
}

/// Appends a turn-scoped event, discarding any failure silently.
pub(crate) fn append_event_silent_best_effort(
    writer: &TraceWriter,
    thread_id: &AgentThreadId,
    codex_turn_id: &TurnId,
    payload: RawTraceEventPayload,
) {
    let _ = writer.append_with_context(turn_event_context(thread_id, codex_turn_id), payload);
}

/// Writes a JSON payload, warning on failure.
pub(crate) fn write_json_payload_warn_best_effort(
    writer: &TraceWriter,
    kind: RawPayloadKind,
    payload: &impl Serialize,
) -> Option<RawPayloadRef> {
    match writer.write_json_payload(kind, payload) {
        Ok(payload_ref) => Some(payload_ref),
        Err(err) => {
            warn!("failed to write rollout trace payload: {err:#}");
            None
        }
    }
}

/// Appends a turn-scoped event, warning on failure.
pub(crate) fn append_event_warn_best_effort(
    writer: &TraceWriter,
    thread_id: &AgentThreadId,
    codex_turn_id: &TurnId,
    payload: RawTraceEventPayload,
) {
    if let Err(err) =
        writer.append_with_context(turn_event_context(thread_id, codex_turn_id), payload)
    {
        warn!("failed to append rollout trace event: {err:#}");
    }
}

fn turn_event_context(thread_id: &AgentThreadId, codex_turn_id: &TurnId) -> RawTraceEventContext {
    RawTraceEventContext {
        thread_id: Some(thread_id.clone()),
        codex_turn_id: Some(codex_turn_id.clone()),
    }
}

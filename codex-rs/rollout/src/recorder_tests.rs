#![allow(warnings, clippy::all)]

use super::*;
use crate::config::RolloutConfig;
use chrono::TimeZone;
use pretty_assertions::assert_eq;
use protocol::ThreadId;
use protocol::config_types::ReasoningSummary as ReasoningSummaryConfig;
use protocol::models::ResponseItem;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::AskForApproval;
use protocol::protocol::CompactedItem;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::items::TurnItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadLifecycleActiveFlag;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSource;
use protocol::protocol::TurnContextItem;
use protocol::protocol::UserMessageEvent;
use std::fs;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use tempfile::TempDir;
use uuid::Uuid;

fn test_config(codex_home: &Path) -> RolloutConfig {
    RolloutConfig {
        codex_home: codex_home.to_path_buf(),
        sqlite_home: codex_home.to_path_buf(),
        cwd: codex_home.to_path_buf(),
        model_provider_id: "test-provider".to_string(),
        generate_memories: true,
    }
}

fn writer_task() -> std::sync::Arc<RolloutWriterTask> {
    std::sync::Arc::new(RolloutWriterTask::new())
}

/// Reference algorithm from before the parser optimization. Keep the DOM clone,
/// summary-before-filter ordering and unconditional compacted reparse here.
fn original_dom_snapshot(text: &str, path: &Path) -> RolloutSnapshot {
    let mut items = Vec::new();
    let mut thread_id = None;
    let mut parse_errors = 0;
    let mut summary = HeadSummaryAccumulator::default();
    let mut leading_significant_seen = false;
    let mut session_meta_line = None;
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let mut value: Value = match serde_json::from_str(line) {
            Ok(value) => value,
            Err(_) => {
                summary.observe_nonempty_line(None);
                parse_errors += 1;
                continue;
            }
        };
        let compacted = value.get("type").and_then(Value::as_str) == Some("compacted");
        let parsed = serde_json::from_value::<RolloutLine>(value.clone());
        summary.observe_nonempty_line(parsed.as_ref().ok());
        if !leading_significant_seen {
            match parsed.as_ref().ok().map(|line| &line.item) {
                Some(RolloutItem::SessionMeta(meta)) => {
                    leading_significant_seen = true;
                    session_meta_line = Some(meta.clone());
                }
                Some(RolloutItem::ResponseItem(_)) => leading_significant_seen = true,
                _ => {}
            }
        }
        if strip_legacy_ghost_snapshot_rollout_line(&mut value) {
            continue;
        }
        let parsed = if compacted {
            serde_json::from_value::<RolloutLine>(value)
        } else {
            parsed
        };
        match parsed {
            Ok(line) => {
                if let RolloutItem::SessionMeta(meta) = &line.item
                    && thread_id.is_none()
                {
                    thread_id = Some(meta.meta.id);
                }
                items.push(line.item);
            }
            Err(_) => parse_errors += 1,
        }
    }
    RolloutSnapshot {
        items, thread_id, parse_errors, session_meta_line,
        thread_item: summary.into_thread_item(path.to_path_buf(), None),
        parse_counters: RolloutParseCounters::default(),
    }
}

#[tokio::test]
async fn rollout_parser_matches_original_dom_corpus() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("corpus.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": ".", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    }).to_string();
    let wrap = |kind: &str, payload: &str| format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"{kind}\",\"payload\":{payload}}}"
    );
    let message = r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"fixture"}]}"#;
    let ghost = r#"{"type":"ghost_snapshot","ghost_commit":{"id":"legacy"}}"#;
    let unknown = r#"{"type":"future_response_variant","future":{"nested":[1,2]}}"#;
    let compacted = |history: &str| wrap("compacted",
        &format!("{{\"message\":\"summary\",\"replacement_history\":[{history}]}}"));
    let mut numeric_meta: Value = serde_json::from_str(&meta)?;
    numeric_meta["payload"]["dynamic_tools"] = serde_json::json!([{
        "name": "numbers", "description": "numeric schema fixture",
        "inputSchema": {"enum": [0]}
    }]);
    let numeric_meta = numeric_meta.to_string().replace("\"enum\":[0]",
        "\"enum\":[-0.0,1e0,1.2345678901234567,18446744073709551615,-9223372036854775808,1e308,1e-308]");
    let duplicate_timestamp = meta.replacen("\"timestamp\":",
        "\"timestamp\":\"duplicate\",\"timestamp\":", 1);
    let duplicate_role = wrap("response_item", &message.replace(
        "\"role\":\"user\"", "\"role\":\"assistant\",\"role\":\"user\""));
    let duplicate_type = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"unknown\",\"type\":\"response_item\",\"payload\":{message}}}"
    );
    let cases = vec![
        vec![meta.clone(), wrap("response_item", message), compacted(message)],
        vec![wrap("response_item", ghost), meta.clone()],
        vec![meta.clone(), wrap("response_item", ghost), wrap("response_item", unknown)],
        vec![meta.clone(), compacted(&format!("{message},{ghost},{unknown}"))],
        vec![duplicate_timestamp, duplicate_role, duplicate_type],
        vec![numeric_meta],
        vec!["{broken".into(), "null".into(), wrap("future_rollout_variant", "{}"),
            wrap("response_item", r#"{"type":"message","content":false}"#), meta.clone()],
        vec![wrap("response_item", message), meta.clone(), meta.clone()],
        vec![format!(" \t{meta}\t "), "".into(), "  ".into(),
            wrap("event_msg", r#"{"type":"user_message","message":"preview","images":[]}"#)],
    ];
    for (index, lines) in cases.into_iter().enumerate() {
        let text = lines.join("\n") + "\n";
        fs::write(&path, &text)?;
        let expected = original_dom_snapshot(&text, &path);
        if index == 5 {
            assert_eq!(expected.parse_errors, 0, "numeric corpus must deserialize");
            let RolloutItem::SessionMeta(meta) = &expected.items[0] else {
                panic!("numeric corpus must retain session metadata");
            };
            assert_eq!(meta.meta.dynamic_tools.as_ref().unwrap()[0]
                .input_schema["enum"].as_array().unwrap().len(), 7,
                "numeric values must survive in a typed JSON schema");
        }
        let actual = RolloutRecorder::load_rollout_snapshot(&path).await?;
        assert_eq!(serde_json::to_value(&actual.items)?, serde_json::to_value(&expected.items)?,
            "items corpus case {index}");
        assert_eq!(actual.thread_id, expected.thread_id, "thread id case {index}");
        assert_eq!(actual.parse_errors, expected.parse_errors, "parse errors case {index}");
        assert_eq!(serde_json::to_value(&actual.session_meta_line)?,
            serde_json::to_value(&expected.session_meta_line)?, "leading meta case {index}");
        assert_eq!(actual.thread_item, expected.thread_item, "summary case {index}");
        let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
        assert_eq!(projected.thread_id, expected.thread_id, "projected identity {index}");
        assert_eq!(projected.thread_item, expected.thread_item, "projected summary {index}");
        assert_eq!(
            serde_json::to_value(&projected.session_meta_line)?,
            serde_json::to_value(&expected.session_meta_line)?,
            "projected leading meta {index}",
        );
        let folded = RolloutRecorder::fold_rollout_items(&path, Vec::new(), |items, item| {
            items.push(item);
        }).await?;
        assert_eq!(serde_json::to_value(&folded)?, serde_json::to_value(&expected.items)?,
            "full-typed fold corpus case {index}");
    }
    Ok(())
}

#[test]
fn loaded_resume_fast_path_recognises_canonical_discarded_items() {
    let ts = "2026-11-17T00:00:00Z";
    let line = |item_type: &str, payload: &str| {
        format!("{{\"timestamp\":\"{ts}\",\"type\":\"{item_type}\",\"payload\":{payload}}}")
    };

    for (item_type, payload) in [
        ("response_item", r#"{"type":"message","role":"assistant","content":[]}"#),
        ("turn_context", r#"{"cwd":"/tmp"}"#),
        ("compacted", r#"{"message":"summary","replacement_history":[]}"#),
        // Known non-config events are discarded past the head, so the fast path
        // skips them without lexing their payload.
        ("event_msg", r#"{"type":"token_count","info":null}"#),
        (
            "event_msg",
            r#"{"type":"thread_context_usage_updated","usage":{}}"#,
        ),
    ] {
        assert!(
            is_skippable_loaded_resume_item(&line(item_type, payload)),
            "{item_type} must be skipped without full parsing"
        );
    }

    for (item_type, payload) in [
        // The one retained event must still reach the typed parser.
        ("event_msg", r#"{"type":"thread_run_config_updated","runConfig":{}}"#),
        // An unknown discriminator must fall back so its parse error is kept.
        ("event_msg", r#"{"type":"future_event","x":1}"#),
        ("session_meta", r#"{"id":"00000000-0000-4000-8000-000000000123"}"#),
    ] {
        assert!(
            !is_skippable_loaded_resume_item(&line(item_type, payload)),
            "{item_type} must not be skipped by the fast path"
        );
    }
}

#[test]
fn loaded_resume_fast_path_declines_non_canonical_lines() {
    let ts = "2026-11-17T00:00:00Z";
    let cases = [
        // Non-canonical whitespace still has to reach the envelope fallback.
        format!("{{\"timestamp\": \"{ts}\", \"type\": \"response_item\", \"payload\": {{}}}}"),
        // A duplicate `type` key before the payload keeps the parser's
        // last-key behavior.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"type\":\"event_msg\",\"payload\":{{}}}}"
        ),
        // A duplicate `type` key *after* the payload must also fall back, or a
        // line that the parser collapses to `event_msg` would be dropped.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{}}}},\"type\":\"event_msg\"}}"
        ),
        // A duplicate `payload` key must fall back for the same reason.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{}},\"payload\":{{\"type\":\"thread_run_config_updated\"}}}}"
        ),
        // A duplicate `type` written with spaces must also fall back: the
        // check is structural, not a byte match on serde's compact output.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"x\":1}},\"type\" : \"event_msg\"}}"
        ),
        // Any top-level key after the payload means the payload is not last.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"x\":1}},\"extra\":1}}"
        ),
        // An unknown top-level key may affect the legacy DOM fallback.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{}},\"extra\":1}}"
        ),
        // A truncated write must still be counted as a parse error.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\""
        ),
        // Trailing data after the object must not be skipped silently.
        format!("{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{}}}}{{}}"),
        // An unknown item type may still deserialize through the legacy path.
        format!("{{\"timestamp\":\"{ts}\",\"type\":\"future_variant\",\"payload\":{{}}}}"),
        // A non-object payload must reach the normal parser for its error.
        format!("{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":null}}"),
        // Payload text that looks like an appended object falls back rather
        // than being skipped; that only costs speed, never semantics.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"text\":\"a }} {{ b\"}}}}"
        ),
        // Payload text containing `}{` must fall back rather than be skipped.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"text\":\"}}{{}}\"}}}}"
        ),
        // Whitespace before the closing braces also falls back.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"response_item\",\"payload\":{{\"text\":\"x\"}} }}"
        ),
        // Not a rollout envelope at all.
        "{broken".to_string(),
        "null".to_string(),
    ];

    for case in cases {
        assert!(
            !is_skippable_loaded_resume_item(&case),
            "non-canonical line must fall back to the envelope check: {case}"
        );
    }
}

#[test]
fn loaded_resume_envelope_fallback_skips_whitespace_variants() {
    let ts = "2026-11-17T00:00:00Z";
    // A spaced line is not canonical, but the envelope check still sees that it
    // cannot contribute past the head.
    let spaced =
        format!("{{\"timestamp\": \"{ts}\", \"type\": \"turn_context\", \"payload\": {{}}}}");
    assert!(!is_skippable_loaded_resume_item(&spaced));
    assert!(is_skippable_by_envelope(&spaced));
    // Event payloads must always reach the normal parser.
    let event = format!("{{\"timestamp\": \"{ts}\", \"type\": \"event_msg\", \"payload\": {{}}}}");
    assert!(!is_skippable_by_envelope(&event));
}

#[test]
fn loaded_resume_fast_path_skips_known_event_payloads_without_parsing() {
    let ts = "2026-11-17T00:00:00Z";
    // The payload body is invalid JSON, but its braces are balanced and the
    // discriminator is a known non-config event. Being skipped proves the fast
    // path never deserializes the payload body, which is the whole point for
    // multi-megabyte `token_count` / `thread_context_usage_updated` lines.
    for discriminator in ["token_count", "thread_context_usage_updated"] {
        let line = format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"{discriminator}\",\"blob\":this is not json}}}}"
        );
        assert!(
            serde_json::from_str::<RolloutLine>(&line).is_err(),
            "{discriminator}: fixture must be invalid JSON"
        );
        assert!(
            is_skippable_loaded_resume_item(&line),
            "{discriminator}: a known non-config event must be skipped without parsing"
        );
    }
}

#[test]
fn loaded_resume_fast_path_declines_event_edge_cases() {
    let ts = "2026-11-17T00:00:00Z";
    let cases = [
        // A top-level key after the payload means the payload is not last.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null}},\"extra\":1}}"
        ),
        // A duplicate `payload` key keeps the parser's last-key semantics.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\"}},\"payload\":{{\"type\":\"token_count\"}}}}"
        ),
        // Non-canonical whitespace falls back to the envelope scan.
        format!(
            "{{\"timestamp\": \"{ts}\", \"type\": \"event_msg\", \"payload\": {{\"type\":\"token_count\"}}}}"
        ),
        // An unknown discriminator must reach the typed parser.
        format!("{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"future_event\",\"x\":1}}}}"),
        // A nested `type` that is not the payload's first key must never be
        // mistaken for the discriminator.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"info\":{{\"type\":\"token_count\"}}}}}}"
        ),
        // The retained event must always fall back to the typed parser.
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{}}}}}}"
        ),
    ];
    for case in cases {
        assert!(
            !is_skippable_loaded_resume_item(&case),
            "event edge case must fall back to the typed parser: {case}"
        );
    }
}

#[tokio::test]
async fn loaded_resume_fast_path_keeps_last_run_config_among_skipped_events()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("resume.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let config = |model: &str| {
        serde_json::json!({
            "timestamp": timestamp, "type": "event_msg",
            "payload": {"type": "thread_run_config_updated",
                "runConfig": {"model": model, "modelProvider": "mock_provider",
                    "reasoningEffort": null, "serviceTier": null}}
        })
        .to_string()
    };
    // Large-ish skipped events interleaved with run configs. Only the last run
    // config may survive. Build the lines by hand so the payload's first key is
    // `type`, matching the canonical writer (`serde_json::json!` would sort the
    // keys and hide the discriminator behind a non-canonical layout).
    let big_event = |kind: &str, pad: usize| {
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"{kind}\",\"pad\":\"{}\"}}}}",
            "x".repeat(pad)
        )
    };
    let valid_token_count = |pad: usize| {
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null,\"rate_limits\":null,\"pad\":\"{}\"}}}}",
            "x".repeat(pad)
        )
    };
    // Push the scan past `HEAD_RECORD_LIMIT + USER_EVENT_SCAN_LIMIT` so the
    // fast path actually engages; before that every line goes through the typed
    // parser by design.
    let mut lines = vec![meta, user];
    for _ in 0..208 {
        lines.push(valid_token_count(8));
    }
    // From here on the fast path is active. These payload bodies are invalid
    // JSON, so the retained item set only stays correct if they are skipped
    // without parsing.
    lines.push(big_event("thread_context_usage_updated", 4096));
    lines.push(config("old"));
    for _ in 0..50 {
        lines.push(big_event("thread_context_usage_updated", 4096));
    }
    lines.push(config("latest"));
    lines.push(big_event("token_count", 4096));
    fs::write(&path, lines.join("\n"))?;

    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    assert_eq!(projected.parse_errors, 0);
    assert_eq!(projected.items.len(), 2);
    assert!(matches!(&projected.items[0], RolloutItem::SessionMeta(meta) if meta.meta.cwd == Path::new("/first")));
    assert!(matches!(
        &projected.items[1],
        RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event))
            if event.run_config.model == "latest"
    ));
    Ok(())
}

#[tokio::test]
async fn loaded_resume_fast_path_event_fallbacks_keep_parse_errors() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let cases = [
        // Known discriminator but a top-level key follows the payload: the typed
        // parser still accepts the line, so this is a retained-eligible event.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null}},\"extra\":1}}"
        ),
        // Unknown discriminator: must be counted as a parse error like before.
        format!("{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"future_event\",\"x\":1}}}}"),
        // Truncated write: must still be counted as a parse error.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\""
        ),
    ];
    for (index, line) in cases.into_iter().enumerate() {
        let path = home.path().join(format!("event-fallback-{index}.jsonl"));
        fs::write(&path, [meta.clone(), user.clone(), line].join("\n"))?;

        let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
        let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
        assert_eq!(
            projected.parse_errors, full.parse_errors,
            "case {index}: event fallbacks must keep parse-error accounting"
        );
    }
    Ok(())
}

/// A rollout written before the external-agent runtime was removed still
/// contains `external_tool_call_started` / `external_tool_call_completed` /
/// `external_terminal_status` events. Those discriminators no longer exist, so
/// the typed parser must treat each as a recoverable parse error: count it in
/// `parse_errors` without failing the whole load, and keep every other item in
/// the same rollout readable.
#[tokio::test]
async fn removed_external_agent_events_are_skipped_but_other_items_stay_readable()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("removed-external-events.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let assistant = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "agent_message", "message": "done", "phase": null}
    })
    .to_string();
    let removed_events = [
        format!("{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"external_tool_call_started\",\"thread_id\":\"00000000-0000-4000-8000-000000000123\",\"turn_id\":\"turn-1\",\"id\":\"external-1\",\"tool\":\"list_external_agents\",\"arguments\":{{}},\"status\":\"in_progress\",\"output\":null,\"lifecycle_at_ms\":1}}}}"),
        format!("{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"external_tool_call_completed\",\"thread_id\":\"00000000-0000-4000-8000-000000000123\",\"turn_id\":\"turn-1\",\"id\":\"external-1\",\"tool\":\"list_external_agents\",\"arguments\":{{}},\"status\":\"completed\",\"output\":{{}},\"lifecycle_at_ms\":2}}}}"),
        format!("{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"external_terminal_status\",\"thread_id\":\"00000000-0000-4000-8000-000000000123\",\"turn_id\":\"turn-1\",\"status\":\"shutdown\",\"message\":null,\"terminal_at_ms\":3}}}}"),
    ];
    let mut lines = vec![meta, user];
    lines.extend(removed_events);
    lines.push(assistant);
    fs::write(&path, lines.join("\n"))?;

    let snapshot = RolloutRecorder::load_rollout_snapshot(&path).await?;
    assert_eq!(
        snapshot.parse_errors,
        3,
        "each removed external event must be counted as a recoverable parse error"
    );
    // The surviving items are exactly the session meta, the user message, and
    // the trailing agent message; the removed events contribute no items.
    assert_eq!(
        snapshot
            .items
            .iter()
            .filter(|item| matches!(item, RolloutItem::EventMsg(_)))
            .count(),
        2,
        "user and agent messages must remain readable around the removed events"
    );
    assert!(
        snapshot.items.iter().any(|item| matches!(
            item,
            RolloutItem::EventMsg(EventMsg::UserMessage(event))
                if event.message == "hi"
        )),
        "the leading user message must survive"
    );
    assert!(
        snapshot.items.iter().any(|item| matches!(
            item,
            RolloutItem::EventMsg(EventMsg::AgentMessage(event))
                if event.message == "done"
        )),
        "the trailing agent message must survive"
    );

    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    assert_eq!(
        projected.parse_errors, snapshot.parse_errors,
        "the resume projection must agree on the recoverable parse-error count"
    );
    Ok(())
}


/// A duplicate `type` *inside* the payload whose later value is a valid
/// `thread_run_config_updated`: the typed parser's DOM fallback is last-key-wins
/// and would retain the run config, so the fast path must not drop it. This is
/// the real "retained semantics unchanged" guarantee for corrupted input; the
/// writer never emits duplicate keys, but the projection must still agree with
/// the full parser when it does.
#[tokio::test]
async fn loaded_resume_fast_path_preserves_run_config_from_duplicate_payload_type()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("duplicate-payload-type-valid.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    // First `type` is a known non-config event; a later duplicate `type` carries
    // a *valid* run config. Last-key-wins retention must survive.
    let duplicate_type = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"type\":\"thread_run_config_updated\",\"runConfig\":{{\"model\":\"collapsed\",\"modelProvider\":\"mock_provider\",\"reasoningEffort\":null,\"serviceTier\":null}}}}}}"
    );
    fs::write(&path, [meta, user, duplicate_type].join("\n"))?;

    let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    // The typed parser's DOM fallback retains the collapsed run config.
    assert!(matches!(
        full.items.last(),
        Some(RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)))
            if event.run_config.model == "collapsed"
    ));
    // The fast path must agree: it falls back to the typed parser rather than
    // dropping the line, so the same run config is retained.
    assert_eq!(
        serde_json::to_value(&projected.items)?,
        serde_json::to_value(
            full.items
                .iter()
                .filter(|item| matches!(
                    item,
                    RolloutItem::SessionMeta(_)
                        | RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_))
                ))
                .collect::<Vec<_>>()
        )?,
        "retained items must match the full parser"
    );
    assert!(matches!(
        projected.items.last(),
        Some(RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)))
            if event.run_config.model == "collapsed"
    ));
    Ok(())
}

#[tokio::test]
async fn loaded_resume_fast_path_matches_full_parse_on_malformed_tails() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let cases = [
        // Canonical prefix, truncated mid-payload.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\""
        ),
        // Canonical prefix, truncated right before the envelope closes.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"turn_context\",\"payload\":{{\"cwd\":\"/tmp\"}}"
        ),
        // Canonical prefix with trailing garbage after the envelope.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"compacted\",\"payload\":{{}}}}{{\"x\":1}}"
        ),
        // Trailing object that also happens to be brace-balanced.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"compacted\",\"payload\":{{}}}}{{\"x\":{{}}}}"
        ),
        // Trailing object separated by whitespace.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"compacted\",\"payload\":{{}}}} {{\"x\":{{}}}}"
        ),
        // Unbalanced payload braces.
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\",\"content\":[{{}}}}"
        ),
    ];

    for (index, malformed) in cases.into_iter().enumerate() {
        let path = home.path().join(format!("malformed-{index}.jsonl"));
        // The user message satisfies the summary head, so the trailing line is
        // reached by the loaded-resume fast path rather than the head scan.
        fs::write(&path, [meta.clone(), user.clone(), malformed].join("\n"))?;

        // The full parse is the oracle: the projection must agree with it on
        // the retained items and on how many lines it rejected.
        let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
        let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
        assert_eq!(
            projected.parse_errors, full.parse_errors,
            "case {index}: malformed tails must keep their parse-error accounting"
        );
        assert_eq!(
            serde_json::to_value(&projected.items)?,
            serde_json::to_value(&full.items[..1])?,
            "case {index}: retained items must match the full parse"
        );
    }
    Ok(())
}

#[tokio::test]
async fn loaded_resume_fast_path_matches_full_parse_on_duplicate_keys() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    // The DOM fallback lets the last key win, so this line is an `event_msg`
    // carrying the newest run config even though it starts as a response item.
    let duplicate_type_after_payload = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{\"model\":\"collapsed\",\"modelProvider\":\"mock_provider\",\"reasoningEffort\":null,\"serviceTier\":null}}}},\"type\":\"event_msg\"}}"
    );

    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();

    // A duplicate `type` whose tail is still brace-balanced: the last-key
    // fallback would keep the run config, so the fast path must decline.
    let duplicate_type_with_trailing_object = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{\"model\":\"balanced\",\"modelProvider\":\"mock_provider\",\"reasoningEffort\":null,\"serviceTier\":null}}}},\"type\":\"event_msg\",\"z\":{{}}}}"
    );

    for (index, line) in [
        duplicate_type_after_payload,
        duplicate_type_with_trailing_object,
    ]
    .into_iter()
    .enumerate()
    {
        let path = home.path().join(format!("duplicate-{index}.jsonl"));
        fs::write(&path, [meta.clone(), user.clone(), line].join("\n"))?;

        let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
        let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
        assert_eq!(
            projected.parse_errors, full.parse_errors,
            "case {index}: duplicate keys must keep parse-error accounting"
        );
        // The last-key fallback makes this a run config, so the projection must
        // keep it instead of dropping it as a discarded response item.
        assert_eq!(
            serde_json::to_value(&projected.items)?,
            serde_json::to_value(
                full.items
                    .iter()
                    .filter(|item| matches!(
                        item,
                        RolloutItem::SessionMeta(_)
                            | RolloutItem::EventMsg(
                                protocol::protocol::EventMsg::ThreadRunConfigUpdated(_)
                            )
                    ))
                    .collect::<Vec<_>>()
            )?,
            "case {index}: the collapsed run config must survive"
        );
        let expected_model = if index == 0 { "collapsed" } else { "balanced" };
        assert!(matches!(
            projected.items.last(),
            Some(RolloutItem::EventMsg(
                protocol::protocol::EventMsg::ThreadRunConfigUpdated(event)
            )) if event.run_config.model == expected_model
        ));
    }
    Ok(())
}

/// The fast path proves bracket structure, not JSON validity, so a
/// canonical-prefix line with a trailing comma is skipped instead of counted in
/// `parse_errors`. Pin that difference: it is the only known divergence, it
/// affects no retained item, and closing it would cost the whole speedup.
#[tokio::test]
async fn loaded_resume_fast_path_documents_its_only_parse_error_difference()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("trailing-comma.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let trailing_comma = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"response_item\",\"payload\":{{\"a\":1,}}}}"
    );
    fs::write(&path, [meta, user, trailing_comma].join("\n"))?;

    let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    assert_eq!(full.parse_errors, 1, "the typed parser rejects the line");
    assert_eq!(
        projected.parse_errors, 0,
        "the fast path skips it; this is the documented difference"
    );
    assert_eq!(
        serde_json::to_value(&projected.items)?,
        serde_json::to_value(&full.items[..1])?,
        "the skipped line contributes no item, so retained items still match"
    );
    Ok(())
}

/// The inert-line shortcut must be taken *and* must not change the head facts.
///
/// This is the projection-level counterpart to the helper unit test. If the
/// shortcut is disabled the projection still returns correct facts, so an
/// items-only assertion cannot tell the difference; the skip counter proves the
/// fast path ran, and the field-by-field comparison proves it did not corrupt
/// the summary.
///
/// Falsification: make `resume_head_line_is_inert` always return `false` and
/// this test fails on the `skips > 0` assertion.
#[tokio::test]
async fn loaded_resume_inert_lines_are_skipped_without_changing_head_facts() -> std::io::Result<()>
{
    let home = TempDir::new()?;
    let path = home.path().join("inert-head.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let uuid = Uuid::from_u128(0x1a2b3c);

    // Session meta deliberately carries no preview: only the later events can
    // supply `preview` / `first_user_message`, so dropping those events would
    // be visible.
    // Hand-written envelope key order: `serde_json::json!` sorts keys, which
    // would move `payload` off the canonical trailing position and defeat the
    // fast path this test is about.
    let meta_payload = serde_json::json!({
        "id": uuid, "timestamp": timestamp, "cwd": "/head-cwd",
        "originator": "fixture", "cli_version": "fixture", "source": "cli",
        "model_provider": "fixture-provider",
        "git": {
            "commit_hash": "abc123", "branch": "head-branch",
            "repository_url": "https://example.com/head.git"
        }
    });
    let meta = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"session_meta\",\"payload\":{meta_payload}}}"
    );
    // Inert turn_context lines built from a real item, so the only unusual
    // part is the payload size plus braces/quotes in `user_instructions`.
    // A naive brace scan would close the object early and lose the skip.
    let inert_turn_context = |turn: &str| {
        let mut item = compact_turn_context_item(turn);
        item.user_instructions = Some(format!("a }} b {{ c \" d \\ e {}", "p".repeat(20_000)));
        serde_json::to_string(&RolloutLine {
            timestamp: timestamp.to_string(),
            item: RolloutItem::TurnContext(item),
        })
        .expect("turn context line")
    };
    let user = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"user_message\",\"message\":\"head user message\",\"images\":[]}}}}"
    );
    let goal_event = EventMsg::ThreadGoalUpdated(protocol::protocol::ThreadGoalUpdatedEvent {
        thread_id: ThreadId::from_string(&uuid.to_string()).expect("thread id"),
        turn_id: None,
        goal: protocol::protocol::ThreadGoal {
            thread_id: ThreadId::from_string(&uuid.to_string()).expect("thread id"),
            objective: "head objective".to_string(),
            status: protocol::protocol::ThreadGoalStatus::Active,
            token_budget: None,
            tokens_used: 0,
            time_used_seconds: 0,
            created_at: 1,
            updated_at: 1,
        },
    });
    let goal = serde_json::to_string(&RolloutLine {
        timestamp: timestamp.to_string(),
        item: RolloutItem::EventMsg(goal_event),
    })
    .expect("goal line");

    let lines = [
        meta,
        inert_turn_context("t1"),
        inert_turn_context("t2"),
        user,
        goal,
    ];
    fs::write(&path, lines.join("\n"))?;

    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, false).await?;
    let skips = projected.parse_counters.inert_head_skips;
    let full = RolloutRecorder::load_rollout_snapshot(&path).await?;

    assert!(
        skips >= 2,
        "both inert turn_context lines must be skipped without decoding, got {skips}"
    );

    let projected_item = projected.thread_item.as_ref().expect("projected summary");
    let full_item = full.thread_item.as_ref().expect("full summary");
    assert_eq!(projected_item.preview, full_item.preview);
    assert_eq!(projected_item.preview.as_deref(), Some("head user message"));
    assert_eq!(
        projected_item.first_user_message,
        full_item.first_user_message
    );
    assert_eq!(
        projected_item.first_user_message.as_deref(),
        Some("head user message")
    );
    assert_eq!(projected_item.created_at, full_item.created_at);
    assert_eq!(projected_item.git_branch, full_item.git_branch);
    assert_eq!(projected_item.git_branch.as_deref(), Some("head-branch"));
    assert_eq!(projected_item.git_sha, full_item.git_sha);
    assert_eq!(projected_item.cwd, full_item.cwd);
    assert_eq!(projected_item.thread_id, full_item.thread_id);
    assert_eq!(projected.parse_errors, full.parse_errors);
    Ok(())
}

/// Direct cases for the two head-line helpers, independent of the projection.
///
/// The projection tests only prove end-to-end equivalence; these pin the
/// string-aware brace scan and the inert classification themselves, including
/// the escape and embedded-brace shapes a scalar rewrite could get wrong.
#[test]
fn resume_head_helpers_handle_string_edges() {
    use crate::list::payload_closes_envelope_in_string_aware_scan as closes;
    use crate::list::resume_head_line_is_inert as inert;

    let ts = "2026-11-17T00:00:00Z";
    let envelope = |ty: &str, payload: &str| {
        format!("{{\"timestamp\":\"{ts}\",\"type\":\"{ty}\",\"payload\":{{{payload}}}}}")
    };

    // Inert types.
    assert!(inert(&envelope("turn_context", "\"turn_id\":\"t1\"")));
    assert!(inert(&envelope("compacted", "\"message\":\"m\"")));
    // Head-observable events must not be skipped.
    assert!(!inert(&envelope(
        "event_msg",
        "\"type\":\"user_message\",\"message\":\"hi\""
    )));
    assert!(!inert(&envelope(
        "event_msg",
        "\"type\":\"thread_goal_updated\""
    )));
    assert!(!inert(&envelope(
        "event_msg",
        "\"type\":\"thread_run_config_updated\""
    )));
    // Known but non-head event is inert.
    assert!(inert(&envelope(
        "event_msg",
        "\"type\":\"token_count\",\"info\":null"
    )));
    // Unknown event keeps the typed parser's error accounting.
    assert!(!inert(&envelope("event_msg", "\"type\":\"future_event\"")));
    // A head-observable discriminator later in the line forces a fallback.
    assert!(!inert(&envelope(
        "event_msg",
        "\"type\":\"token_count\",\"note\":\"user_message\""
    )));
    // Non-canonical shapes fall back.
    assert!(!inert("{broken"));
    assert!(!inert(&format!(
        "{{\"timestamp\":\"{ts}\",\"type\":\"turn_context\",\"payload\":{{\"a\":1}}, \"x\":1}}"
    )));

    // Brace scan: the payload slice starts after `"payload":{` and its last byte
    // is the envelope's closing brace.
    // `closes` receives everything after `"payload":{`, so the payload's own
    // closing brace and the envelope's closing brace are both included.
    let body = |inner: &str| [inner, "}}"].concat();
    assert!(closes(body("\"a\":1").as_bytes()));
    assert!(closes(body("\"text\":\"a } b { c\"").as_bytes()));
    assert!(closes(body("\"text\":\"escaped \\\" quote\"").as_bytes()));
    assert!(closes(body("\"text\":\"backslash \\\\\"").as_bytes()));
    assert!(!closes(body("\"text\":\"unterminated").as_bytes()));
    // A nested object is still a well-formed payload.
    assert!(closes(body("\"a\":{\"b\":1}").as_bytes()));
    // A payload that closes early leaves data after it: not canonical.
    assert!(!closes(body("\"a\":1},\"x\":2").as_bytes()));
}

#[tokio::test]
async fn loaded_resume_projection_is_unchanged_by_the_fast_path() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("resume.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let config = |model: &str| serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "thread_run_config_updated",
            "runConfig": {"model": model, "modelProvider": "mock_provider",
                "reasoningEffort": null, "serviceTier": null}}
    }).to_string();
    let response = serde_json::json!({
        "timestamp": timestamp, "type": "response_item",
        "payload": {"type": "message", "role": "assistant",
            "content": [{"type": "output_text", "text": "hello"}]}
    })
    .to_string();
    let truncated = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"message\""
    );
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let lines = vec![
        meta,
        user,
        response.clone(),
        config("old"),
        response.clone(),
        config("latest"),
        truncated,
    ];
    fs::write(&path, lines.join("\n"))?;

    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    // Only the head metadata and the latest run config survive, and the
    // truncated tail is still reported as a parse error.
    assert_eq!(projected.items.len(), 2);
    assert!(matches!(&projected.items[0], RolloutItem::SessionMeta(meta) if meta.meta.cwd == Path::new("/first")));
    assert!(matches!(&projected.items[1], RolloutItem::EventMsg(protocol::protocol::EventMsg::ThreadRunConfigUpdated(event)) if event.run_config.model == "latest"));
    assert_eq!(projected.parse_errors, 1);
    Ok(())
}

#[tokio::test]
async fn loaded_resume_snapshot_preserves_first_cwd_and_last_run_config() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("resume.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = |cwd: &str| serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": cwd, "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    }).to_string();
    let config = |model: &str| serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "thread_run_config_updated",
            "runConfig": {"model": model, "modelProvider": "mock_provider",
                "reasoningEffort": null, "serviceTier": null}}
    }).to_string();
    let mut lines = vec![meta("/first"), config("old")];
    lines.extend(std::iter::repeat_n(config("intermediate"), 220));
    lines.push(meta("/wrong"));
    lines.push(config("latest").replacen("\"type\":\"event_msg\"", "\"type\":\"response_item\",\"type\":\"event_msg\"", 1));
    fs::write(&path, lines.join("\n"))?;
    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    assert_eq!(projected.items.len(), 2);
    assert!(matches!(&projected.items[0], RolloutItem::SessionMeta(meta) if meta.meta.cwd == Path::new("/first")));
    assert!(matches!(&projected.items[1], RolloutItem::EventMsg(protocol::protocol::EventMsg::ThreadRunConfigUpdated(event)) if event.run_config.model == "latest"));
    Ok(())
}

/// Skipping the tail scan must drop only the run config, never head facts.
///
/// `thread/read` passes `true` and needs the last `thread_run_config_updated`
/// even when it sits past the head. The warm `turn/start` path passes `false`
/// because it only consumes identity/summary facts, and paying a full
/// backward pass over a large rollout for a value nobody reads is the whole
/// cost this parameter removes. This test fails if the flag is ignored
/// (both modes equal) or if skipping the tail also perturbs the head.
#[tokio::test]
async fn loaded_resume_head_only_projection_drops_run_config_but_keeps_head_facts()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("head-only.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let config = |model: &str| serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "thread_run_config_updated",
            "runConfig": {"model": model, "modelProvider": "mock_provider",
                "reasoningEffort": null, "serviceTier": null}}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hello", "images": []}
    })
    .to_string();

    // The head ends at the first user message, so both run configs here sit
    // past the head: the flag alone decides whether one is returned.
    let mut lines = vec![meta, user, config("tail-config-one")];
    lines.extend(std::iter::repeat_n(
        format!(
            r#"{{"timestamp":"{timestamp}","type":"turn_context","payload":{{"cwd":"/first","padding":"{}"}}}}"#,
            "x".repeat(4096)
        ),
        600,
    ));
    lines.push(config("tail-config-latest"));
    fs::write(&path, lines.join("\n"))?;

    let with_config = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    let head_only = RolloutRecorder::load_loaded_resume_snapshot(&path, false).await?;

    let last_run_config = |snapshot: &RolloutSnapshot| {
        snapshot.items.iter().rev().find_map(|item| match item {
            RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)) => {
                Some(event.run_config.model.clone())
            }
            _ => None,
        })
    };
    assert_eq!(
        last_run_config(&with_config).as_deref(),
        Some("tail-config-latest"),
        "include_latest_run_config=true must return the last run config in the file"
    );
    assert_eq!(
        last_run_config(&head_only),
        None,
        "include_latest_run_config=false must not scan the tail for a run config"
    );
    assert!(
        !head_only
            .items
            .iter()
            .any(|item| matches!(item, RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_)))),
        "the head-only projection drops run configs that live past the head"
    );

    // Head facts are untouched by skipping the tail.
    assert_eq!(head_only.thread_id, with_config.thread_id);
    assert_eq!(
        serde_json::to_value(&head_only.session_meta_line)?,
        serde_json::to_value(&with_config.session_meta_line)?,
    );
    assert_eq!(head_only.thread_item, with_config.thread_item);
    assert_eq!(
        head_only.session_meta_line.as_ref().map(|meta| meta.meta.cwd.clone()),
        Some(PathBuf::from("/first")),
        "the first session cwd still comes from the head"
    );
    Ok(())
}

/// A run config inside the head is head output, not tail output.
///
/// `include_latest_run_config=false` skips the backward tail scan only, so the
/// head's own run config must survive while the newer tail one is dropped.
/// This pins that the head loop's collection is not accidentally removed when
/// someone later simplifies the projection.
#[tokio::test]
async fn loaded_resume_head_only_keeps_a_run_config_that_falls_inside_the_head()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("head-config.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000124",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let config = |model: &str| serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "thread_run_config_updated",
            "runConfig": {"model": model, "modelProvider": "mock_provider",
                "reasoningEffort": null, "serviceTier": null}}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hello", "images": []}
    })
    .to_string();

    // The run config precedes the first user message, so it lands inside the
    // head region. What actually stops the head here is `wants_more()` needing
    // `first_user_message` (see `HeadSummaryAccumulator`); the ordering only
    // guarantees the config is read before that point.
    let mut lines = vec![meta, config("head-config"), user];
    lines.extend(std::iter::repeat_n(
        format!(
            r#"{{"timestamp":"{timestamp}","type":"turn_context","payload":{{"cwd":"/first","padding":"{}"}}}}"#,
            "x".repeat(4096)
        ),
        600,
    ));
    lines.push(config("tail-config-latest"));
    fs::write(&path, lines.join("\n"))?;

    let with_tail = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    let head_only = RolloutRecorder::load_loaded_resume_snapshot(&path, false).await?;

    let run_configs = |snapshot: &RolloutSnapshot| {
        snapshot
            .items
            .iter()
            .filter_map(|item| match item {
                RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)) => {
                    Some(event.run_config.model.clone())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        run_configs(&head_only),
        vec!["head-config".to_string()],
        "skipping the tail must keep the run config the head already collected"
    );
    assert_eq!(
        run_configs(&with_tail),
        vec!["tail-config-latest".to_string()],
        "the tail run config supersedes the head one when the tail is scanned"
    );
    Ok(())
}

/// The tail scan reads backwards in multi-megabyte blocks and stitches lines
/// that straddle a block boundary. These cases pin that a stitched line is
/// parsed whole and that a segment whose run config is not near EOF is still
/// equivalent to the full parse.
#[tokio::test]
async fn loaded_resume_tail_scan_handles_block_boundaries_and_missing_config() -> std::io::Result<()>
{
    let home = TempDir::new()?;
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let config = |model: &str| {
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{\"model\":\"{model}\",\"modelProvider\":\"mock_provider\",\"reasoningEffort\":null,\"serviceTier\":null}}}}}}"
        )
    };
    // ~0.9 MiB canonical `token_count` events push the file past one 8 MiB
    // block so the scan has to stitch across a block boundary. They parse
    // cleanly in the full scan and are skippable in the projection.
    let big_event = |pad: usize| {
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null,\"rate_limits\":null,\"pad\":\"{}\"}}}}",
            "x".repeat(pad)
        )
    };

    for (case, tail_model) in [("with-config", Some("latest")), ("no-config", None)] {
        let path = home.path().join(format!("{case}.jsonl"));
        let mut lines = vec![meta.clone(), user.clone()];
        for i in 0..12 {
            lines.push(big_event(900_000));
            if i == 2 {
                lines.push(config("old"));
            }
        }
        if let Some(model) = tail_model {
            lines.push(config(model));
        }
        lines.push(big_event(900_000));
        fs::write(&path, lines.join("\n"))?;

        let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
        let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
        assert_eq!(projected.parse_errors, full.parse_errors, "case {case}");
        let expected_last = tail_model.unwrap_or("old");
        assert_eq!(projected.items.len(), 2, "case {case}");
        assert!(
            matches!(&projected.items[0], RolloutItem::SessionMeta(meta) if meta.meta.cwd == Path::new("/first")),
            "case {case}: first session meta survives"
        );
        assert!(
            matches!(
                &projected.items[1],
                RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event))
                    if event.run_config.model == expected_last
            ),
            "case {case}: last run config wins"
        );
        // The full parse retains every config; the projection keeps only the last.
        let mut expected = vec![full.items[0].clone()];
        expected.push(
            full.items
                .iter()
                .rev()
                .find(|item| {
                    matches!(
                        item,
                        RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_))
                    )
                })
                .unwrap()
                .clone(),
        );
        assert_eq!(
            serde_json::to_value(&projected.items)?,
            serde_json::to_value(&expected)?,
            "case {case}: retained items must match the full parse"
        );
    }
    Ok(())
}

/// A retained run config line that itself straddles the block boundary must
/// still be found and decoded whole: the tail scan stitches the two fragments
/// before classifying, so the "keep this line" path is exercised on a split
/// line, not only the "skip this line" path.
#[tokio::test]
async fn loaded_resume_tail_scan_finds_retained_config_split_across_blocks() -> std::io::Result<()>
{
    let home = TempDir::new()?;
    let path = home.path().join("split-config.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let big_event = |pad: usize| {
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null,\"rate_limits\":null,\"pad\":\"{}\"}}}}",
            "x".repeat(pad)
        )
    };
    // The config line must be longer than a block: `len - BLOCK` falls inside
    // it only when its own length exceeds `BLOCK` (the boundary is
    // `prefix + config + tail - BLOCK`, which is past the config start exactly
    // when `config + tail > BLOCK`). Pad it to ~9 MiB.
    let split_config = |pad: usize| {
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{\"model\":\"split\",\"modelProvider\":\"mock_provider\",\"reasoningEffort\":null,\"serviceTier\":null}},\"pad\":\"{}\"}}}}",
            "y".repeat(pad)
        )
    };
    // A short prefix, then a ~9 MiB config line, then a tiny tail. With an
    // 8 MiB block the boundary between the last block and the one before it
    // lands inside the config line, so its two halves must be stitched.
    let mut lines = vec![meta, user, big_event(900_000)];
    lines.push(split_config(9_000_000));
    lines.push(big_event(16));
    fs::write(&path, lines.join("\n"))?;

    let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    assert_eq!(projected.parse_errors, full.parse_errors);
    assert!(
        matches!(
            projected.items.last(),
            Some(RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)))
                if event.run_config.model == "split"
        ),
        "the split config line must be decoded whole"
    );
    // The whole projected shape must match the full parse: only the first
    // SessionMeta and the single retained config.
    let mut expected = vec![full.items[0].clone()];
    expected.push(
        full.items
            .iter()
            .rev()
            .find(|item| {
                matches!(
                    item,
                    RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_))
                )
            })
            .cloned()
            .unwrap(),
    );
    assert_eq!(
        serde_json::to_value(&projected.items)?,
        serde_json::to_value(&expected)?,
        "retained items must match the full parse"
    );
    Ok(())
}

/// A single line longer than a block must still be classified as one line: the
/// no-newline branch carries the whole block forward and only parses once the
/// line is complete.
#[tokio::test]
async fn loaded_resume_tail_scan_handles_single_line_longer_than_a_block() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("long-line.jsonl");
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let config = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{\"model\":\"latest\",\"modelProvider\":\"mock_provider\",\"reasoningEffort\":null,\"serviceTier\":null}}}}}}"
    );
    // A ~9 MiB skippable line, i.e. longer than the 8 MiB block, so reading it
    // from EOF finds no newline in the first block and must carry it forward.
    let huge_event = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null,\"rate_limits\":null,\"pad\":\"{}\"}}}}",
        "x".repeat(9 * 1024 * 1024)
    );
    fs::write(&path, [meta, user, config, huge_event].join("\n"))?;

    let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
    let projected = RolloutRecorder::load_loaded_resume_snapshot(&path, true).await?;
    assert_eq!(projected.parse_errors, full.parse_errors);
    assert!(
        matches!(
            projected.items.last(),
            Some(RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)))
                if event.run_config.model == "latest"
        ),
        "the config before the oversized line must still be found"
    );
    Ok(())
}

/// Invalid UTF-8 is handled by the region actually scanned, not the whole file.
///
/// The full scan decodes every line and fails on any bad byte. The projection
/// only decodes the tail blocks it walks, so a bad line deep in the unread middle
/// is tolerated, while a bad line in the scanned tail (here, after the last
/// config, so the reverse walk reaches it) still fails exactly like before.
#[tokio::test]
async fn loaded_resume_projection_scopes_invalid_utf8_to_the_scanned_region() -> std::io::Result<()>
{
    let home = TempDir::new()?;
    let timestamp = "2026-11-17T00:00:00Z";
    let meta = serde_json::json!({
        "timestamp": timestamp, "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": timestamp, "cwd": "/first", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    })
    .to_string();
    let user = serde_json::json!({
        "timestamp": timestamp, "type": "event_msg",
        "payload": {"type": "user_message", "message": "hi", "images": []}
    })
    .to_string();
    let config = format!(
        "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"thread_run_config_updated\",\"runConfig\":{{\"model\":\"latest\",\"modelProvider\":\"mock_provider\",\"reasoningEffort\":null,\"serviceTier\":null}}}}}}"
    );
    // ~1 MiB skippable lines push the bad bytes well beyond one 8 MiB block, so
    // they sit in a middle the projection never reads.
    let filler = |pad: usize| {
        format!(
            "{{\"timestamp\":\"{timestamp}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null,\"rate_limits\":null,\"pad\":\"{}\"}}}}",
            "x".repeat(pad)
        )
    };
    let build = |trailer: &[u8]| {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(format!("{meta}\n{user}\n").as_bytes());
        for _ in 0..20 {
            bytes.extend_from_slice(filler(900_000).as_bytes());
            bytes.push(b'\n');
        }
        bytes.extend_from_slice(&[0xff, 0xfe, b'\n']);
        for _ in 0..20 {
            bytes.extend_from_slice(filler(900_000).as_bytes());
            bytes.push(b'\n');
        }
        bytes.extend_from_slice(config.as_bytes());
        bytes.push(b'\n');
        bytes.extend_from_slice(trailer);
        bytes
    };

    // Bad bytes deep in the unread middle: the full scan fails, the projection
    // succeeds because it never decodes that region.
    let middle = home.path().join("bad-middle.jsonl");
    fs::write(&middle, build(b""))?;
    assert!(
        RolloutRecorder::load_rollout_snapshot(&middle)
            .await
            .is_err(),
        "the full scan decodes every line and must reject invalid UTF-8"
    );
    let projected = RolloutRecorder::load_loaded_resume_snapshot(&middle, true).await?;
    assert!(
        matches!(
            projected.items.last(),
            Some(RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)))
                if event.run_config.model == "latest"
        ),
        "the projection never reads the bad middle, so it still finds the config"
    );

    // Bad bytes in the scanned tail, after the last config: the reverse walk
    // decodes them before reaching the config, so the projection fails too.
    let tail = home.path().join("bad-tail.jsonl");
    fs::write(&tail, build(b"\xff\xfe\n"))?;
    assert!(
        RolloutRecorder::load_rollout_snapshot(&tail).await.is_err(),
        "the full scan fails on the same tail bytes"
    );
    assert!(
        RolloutRecorder::load_loaded_resume_snapshot(&tail, true)
            .await
            .is_err(),
        "invalid UTF-8 in the scanned tail must still fail, matching the full scan"
    );
    Ok(())
}

#[tokio::test]
async fn rollout_fold_preserves_read_failure_atomicity_and_line_semantics() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("fold.jsonl");
    for bytes in [b"".as_slice(), b" \r\n\t", "\u{2003}\u{2028}".as_bytes(), &[0xff, 0xfe]] {
        fs::write(&path, bytes)?;
        let calls = std::cell::Cell::new(0);
        let old = RolloutRecorder::load_rollout_items(&path).await.unwrap_err();
        let new = RolloutRecorder::fold_rollout_items(&path, (), |_, _| {
            calls.set(calls.get() + 1);
        }).await.unwrap_err();
        assert_eq!(old.kind(), new.kind());
        assert_eq!(old.to_string(), new.to_string());
        assert_eq!(calls.get(), 0);
    }
    let good = r#"{"timestamp":"ts","type":"compacted","payload":{"message":"summary","replacement_history":[]}}"#;
    for text in [format!(" \r\n{good}\r\n"), format!("{good}\r"), format!("{good}\n{{bad")] {
        fs::write(&path, &text)?;
        let old = RolloutRecorder::load_rollout_items(&path).await?.0;
        let new = RolloutRecorder::fold_rollout_items(&path, Vec::new(), std::vec::Vec::push).await?;
        assert_eq!(serde_json::to_value(old)?, serde_json::to_value(new)?);
    }
    let mut invalid_tail = good.as_bytes().to_vec();
    invalid_tail.extend_from_slice(b"\n\xff");
    fs::write(&path, invalid_tail)?;
    let calls = std::cell::Cell::new(0);
    assert!(RolloutRecorder::fold_rollout_items(&path, (), |_, _| calls.set(calls.get() + 1)).await.is_err());
    assert_eq!(calls.get(), 0, "whole-file UTF8 failure must precede prefix parsing");
    fs::remove_file(&path)?;
    assert_eq!(
        RolloutRecorder::load_rollout_items(&path).await.unwrap_err().kind(),
        RolloutRecorder::fold_rollout_items(&path, (), |_, _| {}).await.unwrap_err().kind());
    let container = home.path().join("container");
    fs::create_dir(&container)?;
    let base = layout::directory_base_segment_path(&container);
    fs::write(&base, good)?;
    let head = container.join("head.jsonl");
    fs::write(&head, good.replace("summary", "head"))?;
    for has_manifest in [false, true] {
        if has_manifest {
            fs::write(segment_manifest_path_for_rollout(&container),
                serde_json::json!({"version":1,
                    "thread_id":"00000000-0000-4000-8000-000000000123",
                    "head":"head.jsonl",
                    "segments":[base.file_name().unwrap().to_str().unwrap(),"head.jsonl"],
                    "updated_at":"2026-11-18T00:00:00Z"}).to_string())?;
        }
        let old = RolloutRecorder::load_rollout_items(&container).await?.0;
        let new = RolloutRecorder::fold_rollout_items(&container, Vec::new(), std::vec::Vec::push).await?;
        assert_eq!(serde_json::to_value(old)?, serde_json::to_value(new)?);
    }
    Ok(())
}

#[tokio::test]
async fn subscription_projection_matches_snapshot() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("subscriptions.jsonl");
    let mut meta = serde_json::json!({
        "timestamp": "ts", "type": "session_meta",
        "payload": {"id": "00000000-0000-4000-8000-000000000123",
            "timestamp": "ts", "cwd": ".", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"}
    });
    let missing = meta.to_string();
    let subscriptions = vec![protocol::subscriptions::PersistedSubscription::EventCommand {
        subscription_id: "fixture".into(),
        command: "tail -f log".into(),
        cwd: None,
        label: None,
    }];
    meta["payload"]["subscriptions"] = serde_json::json!(subscriptions);
    let active = meta.to_string();
    meta["payload"]["subscriptions"] = serde_json::json!([]);
    let empty = meta.to_string().replace(
        "\"type\":\"session_meta\"",
        "\"type\":\"response_item\",\"type\":\"session_meta\"",
    );
    for (lines, expected) in [
        (vec![missing.as_str(), "{malformed"], None),
        (vec![&active, &missing], Some(subscriptions)),
        (vec![&active, &empty, "{malformed", &missing], Some(Vec::new())),
    ] {
        tokio::fs::write(&path, lines.join("\n")).await?;
        let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
        let full = full.items.into_iter().rev().find_map(|item| match item {
            RolloutItem::SessionMeta(meta) => meta.meta.subscriptions,
            _ => None,
        });
        assert_eq!(full, expected);
        assert_eq!(RolloutRecorder::latest_subscriptions(&path).await?, expected);
    }
    Ok(())
}

// Regression: an old rollout whose `session_meta.subscriptions` still contains a
// `{"type":"schedule", ...}` entry must parse cleanly (0 errors), the line must
// be accepted (not dropped wholesale), the schedule entry ignored, and the
// latest EventCommand snapshot semantics preserved. Dropping the whole line
// would make `latest_subscriptions` fall back to an earlier snapshot and could
// revive a cancelled EventCommand on resume.
#[tokio::test]
async fn legacy_schedule_subscription_line_parses_without_dropping_snapshot()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("legacy-schedule.jsonl");
    let session_meta = |subscriptions: serde_json::Value| {
        serde_json::json!({
            "timestamp": "ts", "type": "session_meta",
            "payload": {
                "id": "00000000-0000-4000-8000-000000000321",
                "timestamp": "ts", "cwd": ".", "originator": "fixture",
                "cli_version": "fixture", "source": "cli",
                "subscriptions": subscriptions,
            }
        })
        .to_string()
    };
    // Earlier snapshot: an EventCommand that was later cancelled.
    let earlier = session_meta(serde_json::json!([{
        "type": "event_command",
        "subscription_id": "old-cancelled",
        "command": "tail -f old.log",
        "cwd": null,
        "label": "old",
    }]));
    // Later snapshot: a legacy schedule entry alongside a live EventCommand.
    // The schedule must be ignored but the snapshot must still be accepted.
    let later = session_meta(serde_json::json!([
        {
            "type": "schedule",
            "subscription_id": "legacy-schedule",
            "schedule": { "kind": "every_interval", "interval_ms": 60_000 },
            "label": "standup",
            "message": "Run standup checks",
        },
        {
            "type": "event_command",
            "subscription_id": "live",
            "command": "tail -f live.log",
            "cwd": null,
            "label": null,
        },
    ]));
    tokio::fs::write(&path, [earlier, later].join("\n")).await?;

    let (items, _thread_id, parse_errors) = RolloutRecorder::load_rollout_items(&path).await?;
    assert_eq!(parse_errors, 0, "legacy schedule line must not fail to parse");
    assert_eq!(
        items
            .iter()
            .filter(|item| matches!(item, RolloutItem::SessionMeta(_)))
            .count(),
        2,
        "both session_meta lines must be accepted",
    );
    // The later snapshot must win (not fall back to the earlier one). The legacy
    // schedule entry is carried through as a typed entry at this layer but
    // ignored by `restore_thread_subscriptions`; the live EventCommand is
    // preserved so resume does not revive the earlier cancelled command.
    assert_eq!(
        RolloutRecorder::latest_subscriptions(&path).await?,
        Some(vec![
            protocol::subscriptions::PersistedSubscription::Schedule {
                subscription_id: "legacy-schedule".into(),
                schedule: Some(serde_json::json!({
                    "kind": "every_interval",
                    "interval_ms": 60_000
                })),
                label: Some("standup".into()),
                message: Some("Run standup checks".into()),
            },
            protocol::subscriptions::PersistedSubscription::EventCommand {
                subscription_id: "live".into(),
                command: "tail -f live.log".into(),
                cwd: None,
                label: None,
            },
        ]),
        "latest snapshot must be the later one, not the earlier cancelled command",
    );
    Ok(())
}

#[tokio::test]
async fn session_meta_with_legacy_schedule_writes_and_reloads() -> std::io::Result<()> {
    // Writing a session_meta snapshot that still carries a legacy schedule
    // entry (metadata upsert / segmenting / durability flush) must succeed and
    // round-trip, instead of failing to serialize the whole snapshot.
    let home = TempDir::new()?;
    let path = home.path().join("write-legacy-schedule.jsonl");
    let meta = SessionMetaLine {
        meta: SessionMeta {
            id: protocol::ThreadId::from_string("00000000-0000-4000-8000-000000000654")
                .expect("thread id"),
            subscriptions: Some(vec![
                protocol::subscriptions::PersistedSubscription::Schedule {
                    subscription_id: "legacy-schedule".into(),
                    schedule: Some(serde_json::json!({
                        "kind": "every_interval",
                        "interval_ms": 60_000
                    })),
                    label: Some("standup".into()),
                    message: Some("Run standup checks".into()),
                },
            ]),
            ..SessionMeta::default()
        },
        git: None,
    };
    let line = serde_json::to_string(&RolloutLine {
        timestamp: "2026-01-27T12:34:56Z".to_string(),
        item: RolloutItem::SessionMeta(meta.clone()),
    })
    .expect("session_meta with legacy schedule must serialize");
    tokio::fs::write(&path, format!("{line}\n")).await?;

    let (items, _thread_id, parse_errors) = RolloutRecorder::load_rollout_items(&path).await?;
    assert_eq!(parse_errors, 0, "written legacy schedule line must parse back");
    let reloaded_meta = items
        .iter()
        .find_map(|item| match item {
            RolloutItem::SessionMeta(line) => Some(line.meta.subscriptions.clone()),
            _ => None,
        })
        .flatten()
        .expect("reloaded subscriptions");
    assert_eq!(
        reloaded_meta,
        meta.meta.subscriptions.unwrap(),
        "legacy schedule entry must round-trip unchanged"
    );
    Ok(())
}

#[tokio::test]
async fn subscription_projection_matches_snapshot_under_type_prefilter() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("subscriptions.jsonl");
    let subscriptions = vec![protocol::subscriptions::PersistedSubscription::EventCommand {
        subscription_id: "a".into(),
        command: "tail -f log".into(),
        cwd: None,
        label: None,
    }];
    let meta = |id: &str, subscriptions: Option<&serde_json::Value>| {
        let mut payload = serde_json::json!({
            "id": id, "timestamp": "ts", "cwd": ".", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"
        });
        if let Some(subscriptions) = subscriptions {
            payload["subscriptions"] = subscriptions.clone();
        }
        serde_json::json!({ "timestamp": "ts", "type": "session_meta", "payload": payload })
            .to_string()
    };
    let subs_json = serde_json::to_value(&subscriptions)?;
    let active = meta("00000000-0000-4000-8000-000000000123", Some(&subs_json));
    let cleared = meta("00000000-0000-4000-8000-000000000123", Some(&serde_json::json!([])));

    // A `\u`-escaped type name must still be parsed, not dropped by the
    // literal-substring prefilter: `session_meta` spelled with an escape for
    // one letter is the same key to the JSON parser.
    let escaped_type = active.replace(
        "\"type\":\"session_meta\"",
        "\"type\":\"session\\u005fmeta\"",
    );
    assert!(escaped_type.contains("\\u"));
    assert!(!escaped_type.contains("\"type\":\"session_meta\""));

    // A line that spells no selectable type name at all: the prefilter skips
    // it outright, and it must never be mistaken for a `session_meta`.
    let skipped_decoy = serde_json::json!({
        "timestamp": "ts", "type": "response_item",
        "payload": { "type": "message", "text": "unrelated text" }
    })
    .to_string();
    // A line that *does* contain the literal name only inside a string payload:
    // the prefilter keeps it, the full parse rejects the `response_item`, and it
    // still must not contribute subscriptions.
    let parsed_decoy = serde_json::json!({
        "timestamp": "ts", "type": "response_item",
        "payload": { "type": "message", "text": "session_meta" }
    })
    .to_string();

    for (lines, expected) in [
        (vec![skipped_decoy.as_str(), &active], Some(subscriptions.clone())),
        (vec![parsed_decoy.as_str(), &active], Some(subscriptions.clone())),
        // The `\u` fallback must actually parse the escaped type and select it;
        // if the prefilter wrongly skipped it, this would resolve to `None`.
        (vec![&escaped_type], Some(subscriptions.clone())),
        (vec![&active, &skipped_decoy, &cleared], Some(Vec::new())),
        (vec![&skipped_decoy], None),
        (vec![&parsed_decoy], None),
    ] {
        tokio::fs::write(&path, lines.join("\n")).await?;
        let snapshot = RolloutRecorder::load_rollout_snapshot(&path).await?;
        let full = snapshot.items.into_iter().rev().find_map(|item| match item {
            RolloutItem::SessionMeta(meta) => meta.meta.subscriptions,
            _ => None,
        });
        assert_eq!(full, expected, "full snapshot for {lines:?}");
        assert_eq!(
            RolloutRecorder::latest_subscriptions(&path).await?,
            expected,
            "projection for {lines:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn prepared_recovery_fold_matches_full_fold_selected_items() -> std::io::Result<()> {
    use protocol::items::{InjectedContextItem, InjectedContextKind, TurnItem};
    use protocol::protocol::{InitContextSnapshot, ItemCompletedEvent};

    let home = TempDir::new()?;
    let wrap = |item| serde_json::to_string(&RolloutLine {
        timestamp: "ts".to_string(),
        item,
    }).unwrap();
    let injected = |id: &str, kind| {
        let context = InjectedContextItem {
            id: id.to_string(),
            kind: Some(kind),
            injection_reason: None,
            title: "Prepared".to_string(),
            preview: "fixture".to_string(),
            sections: Vec::new(),
        };
        wrap(RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn".to_string(),
            item: TurnItem::InjectedContext(context),
            completed_at_ms: 1,
        })))
    };
    let first = injected("initial", InjectedContextKind::Initialization);
    // Different initialization IDs must survive: they terminate sibling search.
    let other = injected("other", InjectedContextKind::Initialization);
    let boundary = injected("boundary", InjectedContextKind::CompactionBoundary);
    let mut context = compact_turn_context_item("turn");
    context.init_context_snapshot = Some(InitContextSnapshot {
        developer_sections: vec!["large irrelevant context ".repeat(8192)],
        contextual_user_sections: vec!["user context ".repeat(8192)],
        prepared_display_item: None,
        assembly: None,
    });
    let large_context = wrap(RolloutItem::TurnContext(context));
    let malformed_context = large_context.replace("\"developer_sections\":[", "\"developer_sections\":false,\"ignored\":[");
    let compacted = r#"{"timestamp":"ts","type":"compacted","payload":{"message":"summary","replacement_history":[{"type":"ghost_snapshot","ghost":true},{"type":"future_response"}]}}"#.to_string();
    let duplicate_timestamp = first.replacen(
        "\"timestamp\":", "\"timestamp\":false,\"timestamp\":", 1);
    let related_last = first.replacen(
        "\"type\":\"event_msg\"", "\"type\":\"turn_context\",\"type\":\"event_msg\"", 1);
    let unrelated_last = first.replacen(
        "\"type\":\"event_msg\"", "\"type\":\"event_msg\",\"type\":\"turn_context\"", 1);
    let duplicate_payload = first.replacen(
        "\"payload\":", "\"payload\":false,\"payload\":", 1);
    let corpus = [
        vec![large_context, first.clone(), compacted, other.clone(), boundary.clone()],
        vec![malformed_context, duplicate_timestamp, related_last, unrelated_last, duplicate_payload],
        vec![
            "{bad".to_string(),
            format!("{first} trailing"),
            r#"{"timestamp":"ts","type":"turn_context","payload":{"broken":[}}"#.to_string(),
            r#"{"timestamp":"ts","type":"future_variant","payload":{}}"#.to_string(),
            r#"{"timestamp":"ts","type":"response_item","payload":{"type":"ghost_snapshot"}}"#.to_string(),
            r#"{"timestamp":"ts","type":"event_msg","payload":{"type":"item_completed","item":false}}"#.to_string(),
            r#"{"timestamp":"ts","type":"compacted","payload":{"message":false}}"#.to_string(),
            "null".to_string(),
            other,
        ],
        vec![
            r#"{"timestamp":"ts","type":"future_variant","payload":{"nested":[null,true,123]}}"#.to_string(),
        ],
    ];
    let mut expected_all = Vec::new();
    let mut actual_all = Vec::new();
    for (index, lines) in corpus.into_iter().enumerate() {
        let path = home.path().join(format!("segment-{index}.jsonl"));
        fs::write(&path, format!(" \r\n{}\r\n", lines.join("\n")))?;
        let expected = RolloutRecorder::fold_rollout_items(&path, Vec::new(), |items, item| {
            if matches!(&item, RolloutItem::Compacted(_))
                || matches!(&item, RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                    if matches!(&event.item, TurnItem::InjectedContext(_)))
            {
                items.push(item);
            }
        }).await?;
        let actual = RolloutRecorder::fold_prepared_recovery_items(
            &path, Vec::new(), std::vec::Vec::push,
        ).await?;
        assert_eq!(serde_json::to_value(&actual)?, serde_json::to_value(&expected)?,
            "selected items in segment {index}");
        if index == 0 {
            assert_eq!(actual.len(), 4, "retain all injected contexts and compacted");
        }
        expected_all.extend(expected);
        actual_all.extend(actual);
    }
    assert_eq!(serde_json::to_value(actual_all)?, serde_json::to_value(expected_all)?,
        "caller-controlled segment order");
    Ok(())
}

#[tokio::test]
async fn prepared_recovery_usage_shortcut_requires_a_valid_typed_event() -> std::io::Result<()> {
    let valid = concat!(
        r#"{"timestamp":"ts","type":"event_msg","payload":{"type":"thread_context_usage_updated","usage":{"totalBytes":9223372036854775807,"#,
        r#""categories":{"compact":0,"skillsMetadata":0,"concreteSkills":0,"toolsMetadata":0,"toolCalls":0,"userMessages":0,"llmMessages":0,"reasoning":0},"#,
        r#""loadedSkills":{"loadedCount":0,"skills":[]}},"unknown":"雪"}}"#,
    );
    assert!(is_canonical_prepared_recovery_usage_event(valid));
    for line in [
        format!("{valid} garbage"),
        valid.replace("9223372036854775807", "9223372036854775808"),
        valid.replace("\"usage\":", "\"usage\":null,\"usage\":"),
        valid.replace("\"usage\":", "\"missing_usage\":"),
        valid.replace("\"timestamp\":", "\"timestamp\":false,\"timestamp\":"),
        valid.replace("\"type\":\"event_msg\"", "\"type\":\"compacted\",\"type\":\"event_msg\""),
        valid.replace("\"payload\":", "\"payload\":false,\"payload\":"),
        valid.replace("\"usage\":", "\"type\":\"item_completed\",\"usage\":"),
        valid.replace("\"ts\"", &format!("\"{}\"", "雪".repeat(22))),
        valid.replace(",\"payload\":", ", \"payload\":"),
    ] {
        assert!(!is_canonical_prepared_recovery_usage_event(&line), "{line}");
    }
    Ok(())
}

#[tokio::test]
async fn prepared_recovery_fold_preserves_file_errors_before_callbacks() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("segment.jsonl");
    let good = r#"{"timestamp":"ts","type":"compacted","payload":{"message":"summary"}}"#;
    let mut bad_tail = good.as_bytes().to_vec();
    bad_tail.extend_from_slice(b"\n\xff");
    for bytes in [Vec::new(), b" \r\n\t".to_vec(), bad_tail] {
        fs::write(&path, bytes)?;
        let expected = RolloutRecorder::fold_rollout_items(&path, (), |_, _| {}).await.unwrap_err();
        let calls = std::cell::Cell::new(0);
        let actual = RolloutRecorder::fold_prepared_recovery_items(&path, (), |_, _| {
            calls.set(calls.get() + 1);
        }).await.unwrap_err();
        assert_eq!(actual.kind(), expected.kind());
        assert_eq!(actual.to_string(), expected.to_string());
        assert_eq!(calls.get(), 0);
    }
    fs::remove_file(&path)?;
    let old = RolloutRecorder::fold_rollout_items(&path, (), |_, _| {}).await.unwrap_err();
    let new = RolloutRecorder::fold_prepared_recovery_items(&path, (), |_, _| {}).await.unwrap_err();
    assert_eq!(old.kind(), new.kind());
    let container = home.path().join("container");
    fs::create_dir(&container)?;
    fs::write(layout::directory_base_segment_path(&container), good)?;
    let actual = RolloutRecorder::fold_prepared_recovery_items(
        &container, Vec::new(), std::vec::Vec::push,
    ).await?;
    assert_eq!(actual.len(), 1, "directory resolution matches existing reader");
    Ok(())
}

fn compact_turn_context_item(turn_id: &str) -> TurnContextItem {
    TurnContextItem {
        turn_id: Some(turn_id.to_string()),
        trace_id: None,
        cwd: PathBuf::from("/tmp"),
        current_date: None,
        timezone: None,
        approval_policy: AskForApproval::Never,
        sandbox_policy: SandboxPolicy::new_read_only_policy(),
        permission_profile: None,
        network: None,
        file_system_sandbox_policy: None,
        model: "test-model".to_string(),
        personality: None,
        collaboration_mode: None,
        effort: None,
        summary: ReasoningSummaryConfig::Auto,
        user_instructions: Some("fresh instructions".to_string()),
        developer_instructions: None,
        init_context_snapshot: None,
        final_output_json_schema: None,
        truncation_policy: None,
    }
}

fn write_session_file(root: &Path, ts: &str, uuid: Uuid) -> std::io::Result<PathBuf> {
    let day_dir = root.join("sessions/2025/01/03");
    fs::create_dir_all(&day_dir)?;
    let path = day_dir.join(format!("rollout-{ts}-{uuid}.jsonl"));
    let mut file = File::create(&path)?;
    let meta = serde_json::json!({
        "timestamp": ts,
        "type": "session_meta",
        "payload": {
            "id": uuid,
            "timestamp": ts,
            "cwd": ".",
            "originator": "test_originator",
            "cli_version": "test_version",
            "source": "cli",
            "model_provider": "test-provider",
        },
    });
    writeln!(file, "{meta}")?;
    let user_event = serde_json::json!({
        "timestamp": ts,
        "type": "event_msg",
        "payload": {
            "type": "user_message",
            "message": "Hello from user",
            "kind": "plain",
        },
    });
    writeln!(file, "{user_event}")?;
    set_session_file_mtime(&file, ts)?;
    Ok(path)
}

/// Listings now order by head mtime, so fixtures pin it to their timestamp.
fn set_session_file_mtime(file: &File, ts: &str) -> std::io::Result<()> {
    let naive = chrono::NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H-%M-%S")
        .map_err(std::io::Error::other)?;
    let modified: std::time::SystemTime = chrono::Utc.from_utc_datetime(&naive).into();
    file.set_times(std::fs::FileTimes::new().set_modified(modified))
}

fn write_session_file_without_preview(
    root: &Path,
    ts: &str,
    uuid: Uuid,
) -> std::io::Result<PathBuf> {
    let day_dir = root.join("sessions/2025/01/03");
    fs::create_dir_all(&day_dir)?;
    let path = day_dir.join(format!("rollout-{ts}-{uuid}.jsonl"));
    let mut file = File::create(&path)?;
    let meta = serde_json::json!({
        "timestamp": ts,
        "type": "session_meta",
        "payload": {
            "id": uuid,
            "timestamp": ts,
            "cwd": ".",
            "originator": "test_originator",
            "cli_version": "test_version",
            "source": "cli",
            "model_provider": "test-provider",
        },
    });
    writeln!(file, "{meta}")?;
    Ok(path)
}

#[tokio::test]
async fn state_db_init_backfills_before_returning() -> anyhow::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let uuid = Uuid::new_v4();
    let thread_id = ThreadId::from_string(&uuid.to_string())?;
    let rollout_path = home.path().join(format!(
        "sessions/2026/01/27/rollout-2026-01-27T12-34-56-{uuid}.jsonl"
    ));
    let parent = rollout_path
        .parent()
        .expect("rollout path should have parent");
    fs::create_dir_all(parent)?;

    let session_meta_line = SessionMetaLine {
        meta: SessionMeta {
            id: thread_id,
            forked_from_id: None,
            timestamp: "2026-01-27T12:34:56Z".to_string(),
            cwd: home.path().to_path_buf(),
            originator: "test".to_string(),
            cli_version: "test".to_string(),
            source: SessionSource::Cli,
            thread_source: None,
            root_thread_mode: None,
                agent_nickname: None,
            agent_role: None,
            model_provider: None,
            base_instructions: None,
            dynamic_tools: None,
            memory_mode: None,
            subscriptions: None,
        },
        git: None,
    };
    let lines = [
        RolloutLine {
            timestamp: "2026-01-27T12:34:56Z".to_string(),
            item: RolloutItem::SessionMeta(session_meta_line),
        },
        RolloutLine {
            timestamp: "2026-01-27T12:34:57Z".to_string(),
            item: RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "hello from startup backfill".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
        },
    ];
    let jsonl = lines
        .iter()
        .map(serde_json::to_string)
        .collect::<Result<Vec<_>, _>>()?
        .join("\n");
    fs::write(&rollout_path, format!("{jsonl}\n"))?;

    let runtime = crate::state_db::init(&test_config(home.path()))
        .await
        .expect("state db should initialize");

    let metadata = runtime
        .get_thread(thread_id)
        .await?
        .expect("thread should be backfilled before init returns");
    assert_eq!(metadata.rollout_path, rollout_path);
    let runtime = state::StateRuntime::init(home.path().to_path_buf(), "test-provider".to_string())
        .await
        .expect("state runtime should initialize");
    assert_eq!(
        runtime.get_backfill_state().await?.status,
        state::BackfillStatus::Complete
    );

    Ok(())
}

#[tokio::test]
async fn list_threads_includes_rollouts_without_preview() -> anyhow::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let uuid = Uuid::from_u128(4242);

    write_session_file_without_preview(home.path(), "2025-01-03T12-00-00", uuid)?;

    let page = RolloutRecorder::list_threads(
        /*state_db*/ None,
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;

    assert_eq!(page.items.len(), 1);
    assert_eq!(
        page.items[0].thread_id,
        Some(ThreadId::from_string(&uuid.to_string())?)
    );
    assert_eq!(page.items[0].preview, None);
    assert_eq!(page.items[0].first_user_message, None);

    Ok(())
}

#[tokio::test]
async fn load_rollout_items_skips_legacy_ghost_snapshot_lines() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    let mut file = File::create(&rollout_path)?;
    let thread_id = ThreadId::new();
    let ts = "2025-01-03T12:00:00Z";

    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": ts,
                "cwd": ".",
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "test-provider",
            },
        })
    )?;
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "response_item",
            "payload": {
                "type": "ghost_snapshot",
                "ghost_commit": {
                    "id": "deadbeef",
                    "preexisting_untracked_dirs": [],
                    "preexisting_untracked_files": [],
                },
            },
        })
    )?;
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "assistant",
                "content": [
                    {
                        "type": "output_text",
                        "text": "hello",
                    }
                ],
            },
        })
    )?;

    let snapshot = RolloutRecorder::load_rollout_snapshot(&rollout_path).await?;

    assert_eq!(snapshot.thread_id, Some(thread_id));
    assert_eq!(snapshot.parse_errors, 0);
    assert_eq!(
        snapshot
            .thread_item
            .as_ref()
            .and_then(|item| item.thread_id),
        Some(thread_id)
    );
    assert_eq!(
        snapshot.session_meta_line.as_ref().map(|line| line.meta.id),
        Some(thread_id)
    );
    assert_eq!(snapshot.items.len(), 2);
    assert!(matches!(snapshot.items[0], RolloutItem::SessionMeta(_)));
    assert!(matches!(
        snapshot.items[1],
        RolloutItem::ResponseItem(ResponseItem::Message { .. })
    ));

    Ok(())
}

#[tokio::test]
async fn rollout_snapshot_preserves_summary_budget_and_leading_meta_rules() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    let mut file = File::create(&rollout_path)?;
    let thread_id = ThreadId::new();
    let ts = "2025-01-03T12:00:00Z";
    let head_record_limit = 10;

    for _ in 0..head_record_limit {
        writeln!(file, "invalid json")?;
    }
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "event_msg",
            "payload": {
                "type": "user_message",
                "message": "ignored by bounded summary",
                "kind": "plain",
            },
        })
    )?;
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": ts,
                "cwd": ".",
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "test-provider",
            },
        })
    )?;

    let snapshot = RolloutRecorder::load_rollout_snapshot(&rollout_path).await?;

    assert_eq!(snapshot.parse_errors, head_record_limit);
    assert_eq!(snapshot.thread_id, Some(thread_id));
    assert!(snapshot.thread_item.is_none());
    assert_eq!(
        snapshot.session_meta_line.as_ref().map(|line| line.meta.id),
        Some(thread_id)
    );
    assert_eq!(snapshot.items.len(), 2);
    Ok(())
}

#[tokio::test]
async fn rollout_snapshot_preserves_conditional_user_event_scan_limit() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    let mut file = File::create(&rollout_path)?;
    let thread_id = ThreadId::new();
    let ts = "2025-01-03T12:00:00Z";

    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": ts,
                "cwd": ".",
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "test-provider",
            },
        })
    )?;
    for _ in 1..210 {
        writeln!(file, "invalid json")?;
    }
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "event_msg",
            "payload": {
                "type": "user_message",
                "message": "outside bounded summary",
                "kind": "plain",
            },
        })
    )?;

    let snapshot = RolloutRecorder::load_rollout_snapshot(&rollout_path).await?;
    let item = snapshot.thread_item.expect("session meta summary");

    assert_eq!(item.thread_id, Some(thread_id));
    assert_eq!(item.preview, None);
    assert_eq!(item.first_user_message, None);
    assert!(snapshot.items.iter().any(|item| {
        matches!(
            item,
            RolloutItem::EventMsg(EventMsg::UserMessage(event))
                if event.message == "outside bounded summary"
        )
    }));
    Ok(())
}

#[tokio::test]
async fn rollout_snapshot_rejects_response_before_session_meta() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    let mut file = File::create(&rollout_path)?;
    let thread_id = ThreadId::new();
    let ts = "2025-01-03T12:00:00Z";

    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "response_item",
            "payload": {
                "type": "message",
                "role": "assistant",
                "content": [{
                    "type": "output_text",
                    "text": "before metadata",
                }],
            },
        })
    )?;
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": ts,
                "cwd": ".",
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "test-provider",
            },
        })
    )?;

    let snapshot = RolloutRecorder::load_rollout_snapshot(&rollout_path).await?;

    assert_eq!(snapshot.thread_id, Some(thread_id));
    assert_eq!(
        snapshot
            .thread_item
            .as_ref()
            .and_then(|item| item.thread_id),
        Some(thread_id)
    );
    assert!(snapshot.session_meta_line.is_none());
    Ok(())
}

#[test]
fn plain_rollout_jsonl_uses_legacy_manifest_path() {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");

    assert_eq!(
        segment_manifest_path_for_rollout(&rollout_path),
        home.path().join("rollout.segments.json")
    );
}

#[tokio::test]
async fn load_rollout_items_preserves_legacy_guardian_assessment_lines() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    let mut file = File::create(&rollout_path)?;
    let thread_id = ThreadId::new();
    let ts = "2025-01-03T12:00:00Z";

    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": ts,
                "cwd": ".",
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "test-provider",
            },
        })
    )?;
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "event_msg",
            "payload": {
                "type": "guardian_assessment",
                "id": "guardian-1",
                "turn_id": "turn-1",
                "status": "in_progress",
                "action": {
                    "type": "command",
                    "source": "shell",
                    "command": "rm -rf /tmp/guardian",
                    "cwd": if cfg!(windows) { r"C:\tmp" } else { "/tmp" },
                },
            },
        })
    )?;

    let (items, loaded_thread_id, parse_errors) =
        RolloutRecorder::load_rollout_items(&rollout_path).await?;

    assert_eq!(loaded_thread_id, Some(thread_id));
    assert_eq!(parse_errors, 0);
    assert_eq!(items.len(), 2);
    let RolloutItem::EventMsg(EventMsg::GuardianAssessment(assessment)) = &items[1] else {
        panic!("expected guardian assessment rollout item");
    };
    assert_eq!(assessment.id, "guardian-1");
    assert_eq!(assessment.turn_id, "turn-1");
    assert_eq!(assessment.started_at_ms, 0);

    Ok(())
}

#[tokio::test]
async fn load_rollout_items_filters_legacy_ghost_snapshots_from_compaction_history()
-> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    let mut file = File::create(&rollout_path)?;
    let thread_id = ThreadId::new();
    let ts = "2025-01-03T12:00:00Z";

    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "session_meta",
            "payload": {
                "id": thread_id,
                "timestamp": ts,
                "cwd": ".",
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "test-provider",
            },
        })
    )?;
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": ts,
            "type": "compacted",
            "payload": {
                "message": "summary",
                "replacement_history": [
                    {
                        "type": "message",
                        "role": "assistant",
                        "content": [
                            {
                                "type": "output_text",
                                "text": "kept",
                            }
                        ],
                    },
                    {
                        "type": "ghost_snapshot",
                        "ghost_commit": {
                            "id": "deadbeef",
                            "preexisting_untracked_dirs": [],
                            "preexisting_untracked_files": [],
                        },
                    }
                ],
            },
        })
    )?;

    let (items, loaded_thread_id, parse_errors) =
        RolloutRecorder::load_rollout_items(&rollout_path).await?;

    assert_eq!(loaded_thread_id, Some(thread_id));
    assert_eq!(parse_errors, 0);
    assert_eq!(items.len(), 2);
    let RolloutItem::Compacted(compacted) = &items[1] else {
        panic!("expected compacted rollout item");
    };
    let replacement_history = compacted
        .replacement_history
        .as_ref()
        .expect("replacement history");
    assert_eq!(replacement_history.len(), 1);
    assert!(matches!(
        &replacement_history[0],
        ResponseItem::Message { .. }
    ));

    Ok(())
}

#[tokio::test]
async fn recorder_materializes_on_flush_with_pending_items() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ None,
            /*root_agent_path*/ None,
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;

    let rollout_path = recorder.rollout_path();
    assert!(
        !rollout_path.exists(),
        "rollout file should not exist before the first recordable item"
    );

    recorder
        .record_canonical_items(vec![RolloutItem::EventMsg(EventMsg::AgentMessage(
            AgentMessageEvent {
                message: "buffered-event".to_string(),
                phase: None,
                memory_citation: None,
            },
        ))])
        .await?;
    recorder.flush().await?;
    assert!(
        rollout_path.exists(),
        "flush with pending items should materialize the rollout"
    );

    recorder
        .record_canonical_items(vec![RolloutItem::EventMsg(EventMsg::UserMessage(
            UserMessageEvent {
                message: "first-user-message".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ))])
        .await?;
    recorder.flush().await?;

    recorder.persist().await?;
    // Second call verifies `persist()` is idempotent after materialization.
    recorder.persist().await?;
    assert!(rollout_path.exists(), "rollout file should be materialized");

    let text = std::fs::read_to_string(&rollout_path)?;
    assert!(
        text.contains("\"type\":\"session_meta\""),
        "expected session metadata in rollout"
    );
    let buffered_idx = text
        .find("buffered-event")
        .expect("buffered event in rollout");
    let user_idx = text
        .find("first-user-message")
        .expect("first user message in rollout");
    assert!(
        buffered_idx < user_idx,
        "buffered items should preserve ordering"
    );
    let text_after_second_persist = std::fs::read_to_string(&rollout_path)?;
    assert_eq!(text_after_second_persist, text);

    recorder.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn recorder_creates_flat_thread_dir_with_role_and_path_suffix() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ Some("project pm".to_string()),
            /*root_agent_path*/ Some("/self/owner_dev_2".to_string()),
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;

    let rollout_path = recorder.rollout_path();
    let container = rollout_path.parent().expect("container");
    assert_eq!(
        container.parent(),
        Some(home.path().join("sessions").as_path())
    );
    let expected = format!("rollout-{thread_id}__project-pm__self-owner_dev_2");
    assert_eq!(
        container.file_name().and_then(|name| name.to_str()),
        Some(expected.as_str())
    );
    recorder.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn new_thread_starts_at_compact_000000_with_manifest() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ None,
            /*root_agent_path*/ None,
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;
    let rollout_path = recorder.rollout_path();
    assert_eq!(
        rollout_path.file_name().and_then(|name| name.to_str()),
        Some("compact-000000.jsonl")
    );
    let container = rollout_path.parent().expect("container").to_path_buf();

    recorder
        .record_canonical_items(vec![RolloutItem::EventMsg(EventMsg::AgentMessage(
            AgentMessageEvent {
                message: "first".to_string(),
                phase: None,
                memory_citation: None,
            },
        ))])
        .await?;
    recorder.flush().await?;

    let manifest_path = container.join("segments.json");
    assert!(manifest_path.exists(), "manifest must exist after first write");
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path)?)?;
    assert_eq!(manifest["version"], 1);
    assert_eq!(manifest["thread_id"], thread_id.to_string());
    assert_eq!(manifest["head"], "compact-000000.jsonl");
    assert_eq!(manifest["segments"], serde_json::json!(["compact-000000.jsonl"]));
    assert_eq!(
        resolve_current_segment_path(&container).await?,
        rollout_path,
        "a new directory resolves to its base segment"
    );

    // First compact rotates to compact-000001 and updates the manifest.
    recorder
        .record_canonical_items(vec![
            RolloutItem::Compacted(CompactedItem {
                message: "checkpoint".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::TurnContext(compact_turn_context_item("compact-turn")),
        ])
        .await?;
    recorder.flush().await?;
    let head_path = recorder.rollout_path();
    assert_eq!(
        head_path.file_name().and_then(|name| name.to_str()),
        Some("compact-000001.jsonl")
    );
    let manifest: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&manifest_path)?)?;
    assert_eq!(manifest["head"], "compact-000001.jsonl");
    assert_eq!(
        manifest["segments"],
        serde_json::json!(["compact-000000.jsonl", "compact-000001.jsonl"])
    );

    recorder.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn legacy_rollout_jsonl_directory_stays_readable_and_compactable() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let thread_id = ThreadId::new();
    let container = home
        .path()
        .join("sessions")
        .join(format!("rollout-2026-11-17T00-00-00-{thread_id}"));
    fs::create_dir_all(&container)?;
    let base = container.join("rollout.jsonl");
    append_rollout_lines(
        &base,
        &[
            session_meta_rollout_line(test_session_meta(home.path(), thread_id, None)),
            RolloutLine {
                timestamp: "2026-11-17T00:00:01Z".to_string(),
                item: RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                    message: "legacy before compact".to_string(),
                    images: None,
                    local_images: Vec::new(),
                    skills: Vec::new(),
                    text_elements: Vec::new(),
                })),
            },
        ],
    )?;
    // No manifest: the legacy directory must resolve to its base segment.
    assert_eq!(
        resolve_current_segment_path(&container).await?,
        base,
        "legacy directory without a manifest resolves to rollout.jsonl"
    );

    let mut state = writer_state_on_base(home.path(), base.clone(), thread_id)?;
    let head = run_one_compaction(&mut state).await?;
    assert_eq!(
        head.file_name().and_then(|name| name.to_str()),
        Some("compact-000001.jsonl"),
        "legacy directory compacts to the shared segment naming"
    );
    assert_eq!(head_meta_id(&head).await?, thread_id);

    let manifest: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(
        container.join("segments.json"),
    )?)?;
    assert_eq!(
        manifest["segments"],
        serde_json::json!(["rollout.jsonl", "compact-000001.jsonl"]),
        "legacy base name is preserved in the manifest"
    );
    assert_eq!(manifest["head"], "compact-000001.jsonl");
    Ok(())
}

#[tokio::test]
async fn recorder_rotates_to_head_segment_on_compaction() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ None,
            /*root_agent_path*/ None,
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;
    let initial_path = recorder.rollout_path();
    assert_eq!(
        initial_path.file_name().and_then(|name| name.to_str()),
        Some("compact-000000.jsonl")
    );
    let session_dir = initial_path.parent().expect("session dir").to_path_buf();
    let sessions_root = home.path().join("sessions");
    assert_eq!(
        session_dir.parent(),
        Some(sessions_root.as_path()),
        "thread directories live directly under the sessions root"
    );
    assert!(
        session_dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("rollout-"))
    );

    recorder
        .record_canonical_items(vec![RolloutItem::EventMsg(EventMsg::UserMessage(
            UserMessageEvent {
                message: "before compact".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ))])
        .await?;
    recorder.flush().await?;

    recorder
        .record_canonical_items(vec![
            RolloutItem::Compacted(CompactedItem {
                message: "compacted checkpoint".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::TurnContext(compact_turn_context_item("compact-turn")),
        ])
        .await?;
    recorder.flush().await?;

    let head_path = recorder.rollout_path();
    assert_ne!(head_path, initial_path);
    assert!(initial_path.exists());
    assert!(head_path.exists());
    assert_eq!(
        resolve_current_segment_path(&initial_path).await?,
        head_path
    );

    let manifest_path = segment_manifest_path_for_rollout(&initial_path);
    assert_eq!(manifest_path, session_dir.join("segments.json"));
    let manifest_text = std::fs::read_to_string(manifest_path)?;
    assert!(manifest_text.contains("\"version\": 1"));
    assert!(manifest_text.contains("compact-000001.jsonl"));

    let (head_items, parsed_thread_id, _) = RolloutRecorder::load_rollout_items(&head_path).await?;
    assert_eq!(parsed_thread_id, Some(thread_id));
    assert!(matches!(
        head_items.first(),
        Some(RolloutItem::SessionMeta(_))
    ));
    assert!(matches!(
        head_items.get(1),
        Some(RolloutItem::Compacted(compacted)) if compacted.message == "compacted checkpoint"
    ));
    assert!(matches!(
        head_items.get(2),
        Some(RolloutItem::ResponseItem(ResponseItem::Message {
            role,
            content,
            ..
        })) if role == "assistant"
            && content.iter().any(|item| matches!(
                item,
                protocol::models::ContentItem::OutputText { text }
                    if text == "compacted checkpoint"
            ))
    ));
    assert!(
        head_items
            .iter()
            .any(|item| matches!(item, RolloutItem::Compacted(_)))
    );
    let compact_index = head_items
        .iter()
        .position(|item| matches!(item, RolloutItem::Compacted(_)))
        .expect("compacted checkpoint");
    let turn_context_index = head_items
        .iter()
        .position(|item| {
            matches!(
                item,
                RolloutItem::TurnContext(item)
                    if item.turn_id.as_deref() == Some("compact-turn")
                        && item.user_instructions.as_deref() == Some("fresh instructions")
            )
        })
        .expect("compact turn context");
    assert!(matches!(
        head_items.get(turn_context_index),
        Some(RolloutItem::TurnContext(item))
            if item.turn_id.as_deref() == Some("compact-turn")
                && item.user_instructions.as_deref() == Some("fresh instructions")
    ));
    assert!(
        turn_context_index > compact_index,
        "compact TurnContext should stay in the compact head suffix"
    );
    assert!(
        !std::fs::read_to_string(&head_path)?.contains("before compact"),
        "head segment should not contain pre-compact events"
    );
    let (base_items, base_thread_id, _) =
        RolloutRecorder::load_rollout_items(&initial_path).await?;
    assert_eq!(base_thread_id, Some(thread_id));
    assert!(
        base_items.iter().any(|item| matches!(
            item,
            RolloutItem::EventMsg(EventMsg::UserMessage(event))
                if event.message == "before compact"
        )),
        "direct base segment reads should keep reading the base segment"
    );
    assert!(
        !base_items
            .iter()
            .any(|item| matches!(item, RolloutItem::Compacted(_))),
        "direct base segment reads must not resolve to the compact head"
    );
    let (dir_items, dir_thread_id, _) = RolloutRecorder::load_rollout_items(&session_dir).await?;
    assert_eq!(dir_thread_id, Some(thread_id));
    assert_eq!(
        serde_json::to_value(&dir_items)?,
        serde_json::to_value(&head_items)?
    );

    let page = RolloutRecorder::list_threads(
        /*state_db*/ None,
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].thread_id, Some(thread_id));
    assert_eq!(page.items[0].path, head_path);

    recorder.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn compact_segment_is_not_published_before_following_checkpoint_items() -> std::io::Result<()>
{
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ None,
            /*root_agent_path*/ None,
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;
    recorder.persist().await?;
    let initial_path = recorder.rollout_path();
    recorder.shutdown().await?;

    let append_file = std::fs::OpenOptions::new()
        .append(true)
        .open(&initial_path)?;
    let current_rollout_path = std::sync::Arc::new(std::sync::Mutex::new(initial_path.clone()));
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(append_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        initial_path.clone(),
        std::sync::Arc::clone(&current_rollout_path),
        SegmentChain::new(initial_path.clone(), thread_id),
        writer_task(),
    );
    state.prepare_segment_for_compaction().await?;
    let compacted_item = RolloutItem::Compacted(CompactedItem {
        message: "interrupted compact checkpoint".to_string(),
        replacement_history: None,
        visible_replacement_history_len: None,
    });
    state
        .writer
        .as_mut()
        .expect("pending compact segment writer")
        .write_rollout_item(&compacted_item)
        .await?;
    state
        .pending_segment
        .as_mut()
        .expect("pending compact segment")
        .compact_written = true;
    state
        .writer
        .as_mut()
        .expect("pending compact segment writer")
        .file
        .flush()
        .await?;
    state.finalize_pending_segment_after_compaction().await?;

    assert_eq!(
        current_rollout_path
            .lock()
            .expect("current rollout path lock")
            .as_path(),
        initial_path.as_path(),
        "writing only Compacted must not publish the pending segment"
    );
    assert_eq!(
        resolve_current_segment_path(&initial_path).await?,
        initial_path,
        "a crash before the summary echo must leave reload on the pre-compact head"
    );

    state.add_items(vec![
        compacted_item,
        RolloutItem::TurnContext(compact_turn_context_item("retry-turn")),
    ]);
    state.write_pending_items_once().await?;

    let head_path = current_rollout_path
        .lock()
        .expect("current rollout path lock")
        .clone();
    assert_ne!(head_path, initial_path);
    assert_eq!(
        resolve_current_segment_path(&initial_path).await?,
        head_path
    );

    let (head_items, _, _) = RolloutRecorder::load_rollout_items(&head_path).await?;
    let compact_count = head_items
        .iter()
        .filter(|item| matches!(item, RolloutItem::Compacted(_)))
        .count();
    assert_eq!(
        compact_count, 1,
        "retry must not duplicate an already-written compact checkpoint"
    );
    assert!(matches!(
        head_items.get(2),
        Some(RolloutItem::ResponseItem(ResponseItem::Message {
            role,
            content,
            ..
        })) if role == "assistant"
            && content.iter().any(|item| matches!(
                item,
                protocol::models::ContentItem::OutputText { text }
                    if text == "interrupted compact checkpoint"
            ))
    ));
    assert!(matches!(
        head_items.last(),
        Some(RolloutItem::TurnContext(item)) if item.turn_id.as_deref() == Some("retry-turn")
    ));
    Ok(())
}

#[tokio::test]
async fn compact_boundary_failure_drains_written_checkpoint_before_retry() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ None,
            /*root_agent_path*/ None,
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;
    recorder.persist().await?;
    let initial_path = recorder.rollout_path();
    recorder.shutdown().await?;

    let append_file = std::fs::OpenOptions::new()
        .append(true)
        .open(&initial_path)?;
    let current_rollout_path = std::sync::Arc::new(std::sync::Mutex::new(initial_path.clone()));
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(append_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        initial_path.clone(),
        std::sync::Arc::clone(&current_rollout_path),
        SegmentChain::new(initial_path.clone(), thread_id),
        writer_task(),
    );
    state.add_items(vec![
        RolloutItem::Compacted(CompactedItem {
            message: "checkpoint-a".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(compact_turn_context_item("turn-a")),
        RolloutItem::Compacted(CompactedItem {
            message: "checkpoint-b".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(compact_turn_context_item("turn-b")),
    ]);
    let manifest_path = segment_manifest_path_for_rollout(&initial_path);
    // `persist()` now writes the initial manifest for a new thread; replace it
    // with a directory so the next manifest persist fails.
    fs::remove_file(&manifest_path)?;
    fs::create_dir(&manifest_path)?;

    state
        .write_pending_items_once()
        .await
        .expect_err("blocked manifest should fail at the second compact boundary");
    assert_eq!(state.pending_items.len(), 2);
    assert!(matches!(
        state.pending_items.first(),
        Some(RolloutItem::Compacted(item)) if item.message == "checkpoint-b"
    ));
    assert!(
        state.pending_segment.is_some(),
        "checkpoint A should remain staged for manifest retry"
    );

    fs::remove_dir(&manifest_path)?;
    state.write_pending_items_once().await?;
    assert!(state.pending_items.is_empty());
    assert!(state.pending_segment.is_none());

    let head_path = current_rollout_path
        .lock()
        .expect("current rollout path lock")
        .clone();
    let (head_items, _, _) = RolloutRecorder::load_rollout_items(&head_path).await?;
    assert!(head_items.iter().any(|item| matches!(
        item,
        RolloutItem::Compacted(compacted) if compacted.message == "checkpoint-b"
    )));
    assert!(!head_items.iter().any(|item| matches!(
        item,
        RolloutItem::Compacted(compacted) if compacted.message == "checkpoint-a"
    )));
    Ok(())
}

#[tokio::test]
async fn compact_boundary_prepare_failure_drains_written_prefix_before_retry()
-> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let thread_id = ThreadId::new();
    let rollout_path = home.path().join("rollout.jsonl");
    // A legacy rollout without a leading session_meta: the writer state has no
    // cached meta, so the first compaction boundary fails while preparing the
    // new segment.
    File::create(&rollout_path)?;
    let append_file = std::fs::OpenOptions::new()
        .append(true)
        .open(&rollout_path)?;
    let current_rollout_path = std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone()));
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(append_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::clone(&current_rollout_path),
        SegmentChain::new(rollout_path.clone(), thread_id),
        writer_task(),
    );
    state.add_items(vec![
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![protocol::models::ContentItem::InputText {
                text: "prefix-before-compact".to_string(),
            }],
            phase: None,
        }),
        RolloutItem::Compacted(CompactedItem {
            message: "checkpoint-after-prefix".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(compact_turn_context_item("after-compact")),
    ]);

    state
        .write_pending_items_once()
        .await
        .expect_err("missing session_meta must fail the compaction boundary");
    assert_eq!(state.pending_items.len(), 2);
    assert!(matches!(
        state.pending_items.first(),
        Some(RolloutItem::Compacted(item)) if item.message == "checkpoint-after-prefix"
    ));
    let old_segment = std::fs::read_to_string(&rollout_path)?;
    assert_eq!(
        old_segment.matches("prefix-before-compact").count(),
        1,
        "the already-written prefix stays only in the old segment"
    );

    // Repair the base segment with the metadata the next compaction needs.
    append_rollout_lines(
        &rollout_path,
        &[session_meta_rollout_line(test_session_meta(
            home.path(),
            thread_id,
            None,
        ))],
    )?;
    state.write_pending_items_once().await?;
    assert!(state.pending_items.is_empty());

    let old_segment = std::fs::read_to_string(&rollout_path)?;
    assert_eq!(
        old_segment.matches("prefix-before-compact").count(),
        1,
        "retry must not duplicate the prefix in the old segment"
    );
    let head_path = current_rollout_path
        .lock()
        .expect("current rollout path lock")
        .clone();
    assert_ne!(head_path, rollout_path, "retry must publish the compact segment");
    let (head_items, _, _) = RolloutRecorder::load_rollout_items(&head_path).await?;
    assert!(head_items.iter().any(|item| matches!(
        item,
        RolloutItem::Compacted(compacted) if compacted.message == "checkpoint-after-prefix"
    )));
    Ok(())
}

#[tokio::test]
async fn recorder_copies_latest_session_meta_to_compact_segment() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ None,
            /*root_agent_path*/ None,
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;
    let initial_path = recorder.rollout_path();
    recorder.persist().await?;

    let mut latest_meta = read_latest_session_meta_line(&initial_path, false).await?;
    latest_meta.meta.memory_mode = Some("disabled".to_string());
    append_rollout_item_to_path(&initial_path, &RolloutItem::SessionMeta(latest_meta)).await?;

    recorder
        .record_canonical_items(vec![RolloutItem::Compacted(CompactedItem {
            message: "compacted checkpoint".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        })])
        .await?;
    recorder.flush().await?;

    let head_path = recorder.rollout_path();
    let head_meta = read_latest_session_meta_line(&head_path, false).await?;
    assert_eq!(head_meta.meta.id, thread_id);
    assert_eq!(head_meta.meta.memory_mode.as_deref(), Some("disabled"));

    recorder.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn persist_reports_filesystem_error_and_retries_buffered_items() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let thread_id = ThreadId::new();
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            thread_id,
            /*forked_from_id*/ None,
            SessionSource::Exec,
            /*thread_source*/ None,
            /*root_thread_mode*/ None,
            /*root_agent_role*/ None,
            /*root_agent_path*/ None,
            BaseInstructions::default(),
            Vec::new(),
        ),
    )
    .await?;
    let rollout_path = recorder.rollout_path();

    recorder
        .record_canonical_items(vec![RolloutItem::EventMsg(EventMsg::AgentMessage(
            AgentMessageEvent {
                message: "buffered-before-persist".to_string(),
                phase: None,
                memory_citation: None,
            },
        ))])
        .await?;
    let sessions_blocker_path = home.path().join("sessions");
    File::create(&sessions_blocker_path)?;

    let err = recorder
        .persist()
        .await
        .expect_err("blocked sessions directory should fail persist");
    assert_ne!(err.kind(), std::io::ErrorKind::Interrupted);
    assert!(
        !rollout_path.exists(),
        "failed persist should keep the rollout deferred"
    );

    fs::remove_file(sessions_blocker_path)?;
    recorder.flush().await?;
    let text = std::fs::read_to_string(&rollout_path)?;
    assert!(
        text.contains("buffered-before-persist"),
        "retry should preserve items buffered before the failed persist"
    );

    recorder.shutdown().await?;
    Ok(())
}

#[tokio::test]
async fn writer_state_retries_write_error_before_reporting_flush_success() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    File::create(&rollout_path)?;
    let read_only_file = std::fs::OpenOptions::new().read(true).open(&rollout_path)?;
    let thread_id = ThreadId::new();
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(read_only_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone())),
        SegmentChain::new(rollout_path.clone(), thread_id),
        writer_task(),
    );
    state.add_items(vec![RolloutItem::EventMsg(EventMsg::AgentMessage(
        AgentMessageEvent {
            message: "queued-after-writer-error".to_string(),
            phase: None,
            memory_citation: None,
        },
    ))]);

    state.flush().await?;
    let text_after_retry = std::fs::read_to_string(&rollout_path)?;
    assert!(
        text_after_retry.contains("queued-after-writer-error"),
        "flush should retry after reopening and write buffered items"
    );
    Ok(())
}

#[tokio::test]
async fn writer_generation_changes_on_recovery_and_reopen() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    File::create(&rollout_path)?;
    let read_only_file = std::fs::OpenOptions::new().read(true).open(&rollout_path)?;
    let thread_id = ThreadId::new();
    let task = writer_task();
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(read_only_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone())),
        SegmentChain::new(rollout_path.clone(), thread_id),
        std::sync::Arc::clone(&task),
    );

    let before = task.generation();
    state.enter_recovery_mode(&IoError::other("simulated write failure"));
    let after_recovery = task.generation();
    assert_ne!(before, after_recovery);

    state.ensure_writer_open().await?;
    let after_reopen = task.generation();
    assert_ne!(after_recovery, after_reopen);
    Ok(())
}

#[tokio::test]
async fn ordinary_pending_items_preserve_payload_order_and_single_lines() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    let append_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&rollout_path)?;
    let thread_id = ThreadId::new();
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(append_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone())),
        SegmentChain::new(rollout_path.clone(), thread_id),
        writer_task(),
    );
    let first_message = format!("first-{}", "a".repeat(1024 * 1024));
    let second_message = format!("second-{}", "b".repeat(1024 * 1024));
    state.add_items(vec![
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: first_message.clone(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: second_message.clone(),
            phase: None,
            memory_citation: None,
        })),
    ]);

    state.write_pending_items_once().await?;

    assert!(state.pending_items.is_empty());
    let bytes = std::fs::read(&rollout_path)?;
    assert_eq!(bytes.last(), Some(&b'\n'));
    assert_eq!(bytes.iter().filter(|byte| **byte == b'\n').count(), 2);
    let (items, _, parse_errors) = RolloutRecorder::load_rollout_items(&rollout_path).await?;
    assert_eq!(parse_errors, 0);
    assert!(matches!(
        items.as_slice(),
        [
            RolloutItem::EventMsg(EventMsg::AgentMessage(first)),
            RolloutItem::EventMsg(EventMsg::AgentMessage(second)),
        ] if first.message == first_message && second.message == second_message
    ));
    Ok(())
}

#[tokio::test]
async fn ordinary_write_failure_retains_current_item_and_suffix_for_retry() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    File::create(&rollout_path)?;
    let read_only_file = std::fs::OpenOptions::new().read(true).open(&rollout_path)?;
    let thread_id = ThreadId::new();
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(read_only_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone())),
        SegmentChain::new(rollout_path.clone(), thread_id),
        writer_task(),
    );
    state.add_items(vec![
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "first-after-retry".to_string(),
            phase: None,
            memory_citation: None,
        })),
        RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
            message: "second-after-retry".to_string(),
            phase: None,
            memory_citation: None,
        })),
    ]);

    state
        .write_pending_items_once()
        .await
        .expect_err("read-only writer should reject the first item");
    assert_eq!(state.pending_items.len(), 2);
    state.writer = None;

    state.write_pending_once().await?;

    assert!(state.pending_items.is_empty());
    let text = std::fs::read_to_string(&rollout_path)?;
    assert_eq!(text.matches("first-after-retry").count(), 1);
    assert_eq!(text.matches("second-after-retry").count(), 1);
    assert!(
        text.find("first-after-retry")
            .zip(text.find("second-after-retry"))
            .is_some_and(|(first, second)| first < second)
    );
    Ok(())
}

#[tokio::test]
async fn list_threads_db_disabled_does_not_skip_paginated_items() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let newest = write_session_file(home.path(), "2025-01-03T12-00-00", Uuid::from_u128(9001))?;
    let middle = write_session_file(home.path(), "2025-01-02T12-00-00", Uuid::from_u128(9002))?;
    let _oldest = write_session_file(home.path(), "2025-01-01T12-00-00", Uuid::from_u128(9003))?;

    let default_provider = config.model_provider_id.clone();
    let page1 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(page1.items.len(), 1);
    assert_eq!(page1.items[0].path, newest);
    let cursor = page1.next_cursor.clone().expect("cursor should be present");

    let page2 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 1,
        Some(&cursor),
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].path, middle);
    Ok(())
}

#[tokio::test]
async fn list_threads_db_enabled_filters_missing_rollout_paths_without_deleting_rows() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let uuid = Uuid::from_u128(9010);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let stale_path = home.path().join(format!(
        "sessions/2099/01/01/rollout-2099-01-01T00-00-00-{uuid}.jsonl"
    ));

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc
        .with_ymd_and_hms(2025, 1, 3, 13, 0, 0)
        .single()
        .expect("valid datetime");
    let mut builder = state::ThreadMetadataBuilder::new(
        thread_id,
        stale_path.clone(),
        created_at,
        SessionSource::Cli,
    );
    builder.model_provider = Some(config.model_provider_id.clone());
    builder.cwd = home.path().to_path_buf();
    let mut metadata = builder.build(config.model_provider_id.as_str());
    metadata.first_user_message = Some("Hello from user".to_string());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");

    let default_provider = config.model_provider_id.clone();
    let page = RolloutRecorder::list_threads(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(page.items.len(), 0);
    let stored_path = runtime
        .find_rollout_path_by_id(thread_id, Some(false))
        .await
        .expect("state db lookup should succeed");
    // Listing is a read path: a missing rollout path filters the row out of
    // this page but must never delete the metadata row (and cascade into
    // child tables) on its own.
    assert_eq!(stored_path, Some(stale_path));
    Ok(())
}

#[tokio::test]
async fn list_threads_db_enabled_keeps_recent_row_with_missing_rollout_path()
-> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let uuid = Uuid::from_u128(9014);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let missing_path = home.path().join(format!(
        "sessions/2099/01/01/rollout-2099-01-01T00-00-00-{uuid}.jsonl"
    ));

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc::now();
    let mut builder = state::ThreadMetadataBuilder::new(
        thread_id,
        missing_path.clone(),
        created_at,
        SessionSource::Cli,
    );
    builder.model_provider = Some(config.model_provider_id.clone());
    builder.cwd = home.path().to_path_buf();
    let mut metadata = builder.build(config.model_provider_id.as_str());
    metadata.first_user_message = Some("Hello from user".to_string());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");

    let default_provider = config.model_provider_id.clone();
    let page = RolloutRecorder::list_threads(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    // The recent row is filtered from the page but its metadata row survives
    // so a rollout that is still being materialized is not destroyed.
    assert_eq!(page.items.len(), 0);
    let stored_path = runtime
        .find_rollout_path_by_id(thread_id, Some(false))
        .await
        .expect("state db lookup should succeed");
    assert_eq!(stored_path, Some(missing_path));
    Ok(())
}

#[tokio::test]
async fn list_threads_state_db_only_keeps_metadata_with_missing_rollout_path() -> std::io::Result<()>
{
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let uuid = Uuid::from_u128(9013);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let missing_path = home.path().join(format!(
        "sessions/2099/01/01/rollout-2099-01-01T00-00-00-{uuid}.jsonl"
    ));

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc
        .with_ymd_and_hms(2025, 1, 3, 13, 30, 0)
        .single()
        .expect("valid datetime");
    let mut builder = state::ThreadMetadataBuilder::new(
        thread_id,
        missing_path.clone(),
        created_at,
        SessionSource::Cli,
    );
    builder.model_provider = Some(config.model_provider_id.clone());
    builder.cwd = home.path().to_path_buf();
    let mut metadata = builder.build(config.model_provider_id.as_str());
    metadata.first_user_message = Some("Hello from db metadata".to_string());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");
    let lifecycle_status = ThreadLifecycleStatus::Active {
        active_flags: vec![ThreadLifecycleActiveFlag::Running],
    };
    runtime
        .set_thread_status(thread_id, Some(&lifecycle_status))
        .await
        .expect("thread status should persist");

    let page = RolloutRecorder::list_threads_from_state_db(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;

    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].thread_id, Some(thread_id));
    assert_eq!(page.items[0].path, missing_path);
    assert_eq!(page.items[0].thread_status, Some(lifecycle_status));
    let stored_path = runtime
        .find_rollout_path_by_id(thread_id, Some(false))
        .await
        .expect("state db lookup should succeed");
    assert_eq!(stored_path, Some(page.items[0].path.clone()));
    Ok(())
}

#[tokio::test]
async fn list_threads_db_enabled_repairs_stale_rollout_paths() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let uuid = Uuid::from_u128(9011);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let real_path = write_session_file(home.path(), "2025-01-03T13-00-00", uuid)?;
    let stale_path = home.path().join(format!(
        "sessions/2099/01/01/rollout-2099-01-01T00-00-00-{uuid}.jsonl"
    ));

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc
        .with_ymd_and_hms(2025, 1, 3, 13, 0, 0)
        .single()
        .expect("valid datetime");
    let mut builder =
        state::ThreadMetadataBuilder::new(thread_id, stale_path, created_at, SessionSource::Cli);
    builder.model_provider = Some(config.model_provider_id.clone());
    builder.cwd = home.path().to_path_buf();
    let mut metadata = builder.build(config.model_provider_id.as_str());
    metadata.first_user_message = Some("Hello from user".to_string());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");

    let default_provider = config.model_provider_id.clone();
    let page = RolloutRecorder::list_threads(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].path, real_path);

    let repaired_path = runtime
        .find_rollout_path_by_id(thread_id, Some(false))
        .await
        .expect("state db lookup should succeed");
    assert_eq!(repaired_path, Some(real_path));
    Ok(())
}

#[tokio::test]
async fn list_threads_state_db_only_skips_jsonl_repair_scan() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");

    let uuid = Uuid::from_u128(9012);
    let ts = "2025-01-03T14-00-00";
    let day_dir = home.path().join("sessions/2025/01/03");
    fs::create_dir_all(&day_dir)?;
    let path = day_dir.join(format!("rollout-{ts}-{uuid}.jsonl"));
    let mut file = File::create(&path)?;
    let meta = serde_json::json!({
        "timestamp": ts,
        "type": "session_meta",
        "payload": {
            "id": uuid,
            "timestamp": ts,
            "cwd": home.path().display().to_string(),
            "originator": "test_originator",
            "cli_version": "test_version",
            "source": "cli",
            "model_provider": "test-provider",
        },
    });
    writeln!(file, "{meta}")?;
    let user_event = serde_json::json!({
        "timestamp": ts,
        "type": "event_msg",
        "payload": {
            "type": "user_message",
            "message": "Hello from user",
            "kind": "plain",
        },
    });
    writeln!(file, "{user_event}")?;

    let cwd_filters = [home.path().to_path_buf()];
    let state_db_only_page = RolloutRecorder::list_threads_from_state_db(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ Some(cwd_filters.as_slice()),
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(state_db_only_page.items.len(), 0);

    let repaired_page = RolloutRecorder::list_threads(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ Some(cwd_filters.as_slice()),
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(repaired_page.items.len(), 1);

    let repaired_state_db_only_page = RolloutRecorder::list_threads_from_state_db(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ Some(cwd_filters.as_slice()),
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(repaired_state_db_only_page.items.len(), 1);
    Ok(())
}

#[tokio::test]
async fn list_threads_filesystem_asc_paginates_same_timestamp_ties() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let timestamp = "2025-01-03T17-00-00";
    let ids = [
        Uuid::from_u128(9021),
        Uuid::from_u128(9022),
        Uuid::from_u128(9023),
    ];
    for id in ids {
        write_session_file(home.path(), timestamp, id)?;
    }

    let default_provider = config.model_provider_id.clone();
    let page1 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 2,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Asc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    let page1_ids = page1
        .items
        .iter()
        .map(|item| item.thread_id)
        .collect::<Vec<_>>();
    assert_eq!(
        page1_ids,
        vec![
            Some(ThreadId::from_string(&ids[0].to_string()).expect("thread id")),
            Some(ThreadId::from_string(&ids[1].to_string()).expect("thread id")),
        ]
    );

    let page2 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 2,
        page1.next_cursor.as_ref(),
        ThreadSortKey::CreatedAt,
        SortDirection::Asc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    let page2_ids = page2
        .items
        .iter()
        .map(|item| item.thread_id)
        .collect::<Vec<_>>();
    assert_eq!(
        page2_ids,
        vec![Some(
            ThreadId::from_string(&ids[2].to_string()).expect("thread id")
        )]
    );
    assert_eq!(page2.next_cursor, None);
    Ok(())
}

#[tokio::test]
async fn list_threads_filesystem_asc_paginates_legacy_flat_segmented_heads() -> std::io::Result<()>
{
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let timestamp = "2025-01-03T17-00-00";
    let ids = [Uuid::from_u128(9031), Uuid::from_u128(9032)];
    let mut head_paths = Vec::new();
    for id in ids {
        let base_path = write_session_file(home.path(), timestamp, id)?;
        let base_stem = base_path.file_stem().expect("base stem").to_string_lossy();
        let head_path = base_path
            .parent()
            .expect("session parent")
            .join(format!("{base_stem}.compact-000001.jsonl"));
        std::fs::copy(&base_path, &head_path)?;
        let thread_id = ThreadId::from_string(&id.to_string()).expect("thread id");
        std::fs::write(
            segment_manifest_path_for_rollout(&base_path),
            serde_json::json!({
                "version": 1,
                "thread_id": thread_id,
                "head": head_path.file_name().expect("head file name").to_string_lossy(),
                "segments": [
                    base_path.file_name().expect("base file name").to_string_lossy(),
                    head_path.file_name().expect("head file name").to_string_lossy()
                ],
                "updated_at": "2025-01-03T17:00:00Z"
            })
            .to_string(),
        )?;
        head_paths.push(head_path);
    }

    let default_provider = config.model_provider_id.clone();
    let page1 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Asc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(page1.items.len(), 1);
    assert_eq!(page1.items[0].path, head_paths[0]);
    assert!(page1.next_cursor.is_some());

    let page2 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 1,
        page1.next_cursor.as_ref(),
        ThreadSortKey::CreatedAt,
        SortDirection::Asc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(page2.items.len(), 1);
    assert_eq!(page2.items[0].path, head_paths[1]);
    assert_eq!(page2.next_cursor, None);
    Ok(())
}

#[tokio::test]
async fn list_threads_filesystem_search_without_db_returns_unfiltered_filesystem_results()
-> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());
    let timestamp = "2025-01-03T18-00-00";
    let ids = [
        Uuid::from_u128(9031),
        Uuid::from_u128(9032),
        Uuid::from_u128(9033),
    ];
    for id in ids {
        write_session_file(home.path(), timestamp, id)?;
    }

    // Titles live only in SQLite now. With no state DB the filesystem search
    // fallback cannot filter by title, so it returns the unfiltered scan
    // (graceful degradation, never a panic) instead of reading a sidecar index.
    let default_provider = config.model_provider_id.clone();
    let page1 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 2,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        Some("Hello"),
    )
    .await?;
    let page1_ids = page1
        .items
        .iter()
        .map(|item| item.thread_id)
        .collect::<Vec<_>>();
    assert_eq!(
        page1_ids,
        vec![
            Some(ThreadId::from_string(&ids[2].to_string()).expect("thread id")),
            Some(ThreadId::from_string(&ids[1].to_string()).expect("thread id")),
        ]
    );

    let page2 = RolloutRecorder::list_threads(
        /*state_db_ctx*/ None,
        &config,
        /*page_size*/ 2,
        page1.next_cursor.as_ref(),
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        default_provider.as_str(),
        Some("Hello"),
    )
    .await?;
    let page2_ids = page2
        .items
        .iter()
        .map(|item| item.thread_id)
        .collect::<Vec<_>>();
    assert_eq!(
        page2_ids,
        vec![Some(
            ThreadId::from_string(&ids[0].to_string()).expect("thread id")
        )]
    );
    assert_eq!(page2.next_cursor, None);
    Ok(())
}

#[tokio::test]
async fn list_threads_default_filter_returns_filesystem_scan_results() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let uuid = Uuid::from_u128(9013);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let real_path = write_session_file(home.path(), "2025-01-03T13-00-00", uuid)?;
    let stale_cwd = home.path().join("stale-cwd");

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc
        .with_ymd_and_hms(2025, 1, 3, 13, 0, 0)
        .single()
        .expect("valid datetime");
    let mut builder =
        state::ThreadMetadataBuilder::new(thread_id, real_path, created_at, SessionSource::Cli);
    builder.model_provider = Some(config.model_provider_id.clone());
    builder.cwd = stale_cwd.clone();
    let mut metadata = builder.build(config.model_provider_id.as_str());
    metadata.first_user_message = Some("Hello from user".to_string());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");

    let cwd_filters = [stale_cwd];
    let state_db_only_page = RolloutRecorder::list_threads_from_state_db(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ Some(cwd_filters.as_slice()),
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(state_db_only_page.items.len(), 1);

    let scanned_page = RolloutRecorder::list_threads(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ Some(cwd_filters.as_slice()),
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(scanned_page.items.len(), 0);

    let repaired_state_db_only_page = RolloutRecorder::list_threads_from_state_db(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ Some(cwd_filters.as_slice()),
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;
    assert_eq!(repaired_state_db_only_page.items.len(), 0);
    Ok(())
}

#[tokio::test]
async fn list_threads_metadata_filter_overlays_state_db_list_metadata() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let uuid = Uuid::from_u128(9015);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let rollout_path = write_session_file(home.path(), "2025-01-03T16-00-00", uuid)?;

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc
        .with_ymd_and_hms(2025, 1, 3, 16, 0, 0)
        .single()
        .expect("valid datetime");
    let mut builder =
        state::ThreadMetadataBuilder::new(thread_id, rollout_path, created_at, SessionSource::Cli);
    builder.model_provider = Some(config.model_provider_id.clone());
    builder.cwd = home.path().to_path_buf();
    builder.git_branch = Some("sqlite-branch".to_string());
    builder.git_sha = Some("sqlite-sha".to_string());
    builder.git_origin_url = Some("https://example.com/repo.git".to_string());
    let mut metadata = builder.build(config.model_provider_id.as_str());
    metadata.first_user_message = Some("Hello from user".to_string());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");

    let page = RolloutRecorder::list_threads(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[SessionSource::Cli],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        config.model_provider_id.as_str(),
        /*search_term*/ None,
    )
    .await?;

    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].git_branch.as_deref(), Some("sqlite-branch"));
    assert_eq!(page.items[0].git_sha.as_deref(), Some("sqlite-sha"));
    assert_eq!(
        page.items[0].git_origin_url.as_deref(),
        Some("https://example.com/repo.git")
    );
    Ok(())
}

#[test]
fn fill_missing_thread_item_metadata_preserves_identity_and_prefers_state_git_fields() {
    let filesystem_thread_id = ThreadId::new();
    let state_thread_id = ThreadId::new();
    let filesystem_path = PathBuf::from("/tmp/filesystem-rollout.jsonl");
    let state_path = PathBuf::from("/tmp/state-rollout.jsonl");
    let mut item = ThreadItem {
        path: filesystem_path.clone(),
        agent_path: None,
        thread_id: Some(filesystem_thread_id),
        forked_from_id: None,
        first_user_message: Some("filesystem message".to_string()),
        preview: Some("filesystem preview".to_string()),
        title: None,
        cwd: None,
        git_branch: Some("filesystem-branch".to_string()),
        git_sha: Some("filesystem-sha".to_string()),
        git_origin_url: Some("https://example.com/filesystem.git".to_string()),
        source: None,
        thread_source: None,
        root_thread_mode: None,
        system_thread: None,
        agent_nickname: None,
        agent_role: None,
        thread_status: None,
        model_provider: None,
        cli_version: None,
        created_at: None,
        updated_at: None,
    };
    let state_item = ThreadItem {
        path: state_path,
        thread_id: Some(state_thread_id),
        forked_from_id: None,
        first_user_message: Some("state message".to_string()),
        preview: Some("state preview".to_string()),
        title: Some("state title".to_string()),
        cwd: Some(PathBuf::from("/tmp/state-cwd")),
        git_branch: Some("state-branch".to_string()),
        git_sha: Some("state-sha".to_string()),
        git_origin_url: Some("https://example.com/state.git".to_string()),
        source: Some(SessionSource::Exec),
        thread_source: Some(ThreadSource::User),
        root_thread_mode: Some(protocol::protocol::RootThreadMode::Chat),
        system_thread: None,
        agent_nickname: Some("state-agent".to_string()),
        agent_role: Some("state-role".to_string()),
        agent_path: Some("/root/state-agent".to_string()),
        thread_status: None,
        model_provider: Some("state-provider".to_string()),
        cli_version: Some("state-version".to_string()),
        created_at: Some("2025-01-03T16:00:00Z".to_string()),
        updated_at: Some("2025-01-03T16:01:02.003Z".to_string()),
    };

    fill_missing_thread_item_metadata(&mut item, state_item);

    assert_eq!(item.path, filesystem_path);
    assert_eq!(item.thread_id, Some(filesystem_thread_id));
    assert_eq!(
        item.first_user_message.as_deref(),
        Some("filesystem message")
    );
    assert_eq!(item.preview.as_deref(), Some("filesystem preview"));
    assert_eq!(item.title.as_deref(), Some("state title"));
    assert_eq!(item.cwd.as_deref(), Some(Path::new("/tmp/state-cwd")));
    assert_eq!(item.git_branch.as_deref(), Some("state-branch"));
    assert_eq!(item.git_sha.as_deref(), Some("state-sha"));
    assert_eq!(
        item.git_origin_url.as_deref(),
        Some("https://example.com/state.git")
    );
    assert_eq!(item.source, Some(SessionSource::Exec));
    assert_eq!(item.thread_source, Some(ThreadSource::User));
    assert_eq!(
        item.root_thread_mode,
        Some(protocol::protocol::RootThreadMode::Chat)
    );
    assert_eq!(item.agent_nickname.as_deref(), Some("state-agent"));
    assert_eq!(item.agent_role.as_deref(), Some("state-role"));
    assert_eq!(item.agent_path.as_deref(), Some("/root/state-agent"));
    assert_eq!(item.model_provider.as_deref(), Some("state-provider"));
    assert_eq!(item.cli_version.as_deref(), Some("state-version"));
    assert_eq!(item.created_at.as_deref(), Some("2025-01-03T16:00:00Z"));
    assert_eq!(item.updated_at.as_deref(), Some("2025-01-03T16:01:02.003Z"));
}

#[tokio::test]
async fn list_threads_search_repairs_stale_state_db_hits_before_returning() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let config = test_config(home.path());

    let uuid = Uuid::from_u128(9014);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let real_path = write_session_file(home.path(), "2025-01-03T15-00-00", uuid)?;

    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc
        .with_ymd_and_hms(2025, 1, 3, 15, 0, 0)
        .single()
        .expect("valid datetime");
    let mut builder =
        state::ThreadMetadataBuilder::new(thread_id, real_path, created_at, SessionSource::Cli);
    builder.model_provider = Some(config.model_provider_id.clone());
    builder.cwd = home.path().to_path_buf();
    let mut metadata = builder.build(config.model_provider_id.as_str());
    // Model a repairable legacy first-message fallback, not an initialized title.
    metadata.title = "needle stale first user".to_string();
    metadata.first_user_message = Some(metadata.title.clone());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");
    let stale_metadata = runtime
        .get_thread(thread_id)
        .await
        .expect("state db lookup should succeed")
        .expect("stale thread should exist");
    assert!(!stale_metadata.title_initialized);

    let stale_state_db_only_page = RolloutRecorder::list_threads_from_state_db(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        config.model_provider_id.as_str(),
        Some("needle"),
    )
    .await?;
    assert_eq!(stale_state_db_only_page.items.len(), 1);

    let scanned_page = RolloutRecorder::list_threads(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        config.model_provider_id.as_str(),
        Some("needle"),
    )
    .await?;
    assert_eq!(scanned_page.items.len(), 0);

    let repaired_state_db_only_page = RolloutRecorder::list_threads_from_state_db(
        Some(runtime.clone()),
        &config,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        config.model_provider_id.as_str(),
        Some("needle"),
    )
    .await?;
    assert_eq!(repaired_state_db_only_page.items.len(), 0);
    let repaired_metadata = runtime
        .get_thread(thread_id)
        .await
        .expect("state db lookup should succeed")
        .expect("repaired thread should exist");
    assert_eq!(
        repaired_metadata.first_user_message.as_deref(),
        Some("Hello from user")
    );
    assert_eq!(repaired_metadata.preview.as_deref(), Some("Hello from user"));
    Ok(())
}

// ---------------------------------------------------------------------------
// TurnContext init-context dedup on resume
// ---------------------------------------------------------------------------

fn dedup_section(kind: &str, text: &str) -> protocol::items::InjectedContextSection {
    protocol::items::InjectedContextSection {
        id: None,
        kind: kind.to_string(),
        channel: None,
        placement: None,
        order: None,
        label: kind.to_string(),
        text: text.to_string(),
        structured: None,
    }
}

fn dedup_prepared(id: &str, tag: &str, section_count: usize) -> protocol::items::InjectedContextItem {
    protocol::items::InjectedContextItem {
        id: id.to_string(),
        kind: Some(protocol::items::InjectedContextKind::Initialization),
        injection_reason: None,
        title: format!("title-{tag}"),
        preview: format!("preview-{tag}"),
        sections: (0..section_count)
            .map(|index| dedup_section("skills", &format!("{tag}-{index}")))
            .collect(),
    }
}

fn dedup_context(
    turn_id: &str,
    prepared: Option<protocol::items::InjectedContextItem>,
    assembly: Option<protocol::protocol::InjectedContextEnvelope>,
    legacy_developer_sections: Vec<String>,
) -> TurnContextItem {
    let mut context = compact_turn_context_item(turn_id);
    context.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
        developer_sections: legacy_developer_sections,
        contextual_user_sections: Vec::new(),
        prepared_display_item: prepared,
        assembly,
    });
    context
}

fn dedup_assembly(id: &str, section_count: usize, tag: &str) -> protocol::protocol::InjectedContextEnvelope {
    protocol::protocol::InjectedContextEnvelope {
        id: id.to_string(),
        injection_reason: None,
        sections: (0..section_count)
            .map(|index| dedup_section("skills", &format!("{tag}-{index}")))
            .collect(),
    }
}

/// Write a rollout containing the given turn contexts and return the parsed snapshot.
async fn snapshot_for_contexts(
    contexts: &[TurnContextItem],
) -> std::io::Result<(RolloutSnapshot, Vec<TurnContextItem>)> {
    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-00-00", Uuid::from_u128(7777))?;
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    for context in contexts {
        let line = RolloutLine {
            timestamp: "2025-01-03T13:00:01Z".to_string(),
            item: RolloutItem::TurnContext(context.clone()),
        };
        writeln!(file, "{}", serde_json::to_string(&line)?)?;
    }
    drop(file);
    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    Ok((snapshot, contexts.to_vec()))
}

/// Apply the same backward resolution the reader uses for the reference turn.
fn resolved_reference(
    items: &[RolloutItem],
    reference: &TurnContextItem,
) -> TurnContextItem {
    let mut resolved = reference.clone();
    let Some(snapshot) = resolved.init_context_snapshot.as_ref() else {
        return resolved;
    };
    let Some(prepared) = snapshot.prepared_display_item.as_ref() else {
        return resolved;
    };
    if !prepared.sections.is_empty() {
        return resolved;
    }
    let prepared_id = prepared.id.clone();
    let Some(reference_index) = reference.turn_id.as_deref().and_then(|turn_id| {
        items.iter().rposition(|item| {
            matches!(item, RolloutItem::TurnContext(context)
                if context.turn_id.as_deref() == Some(turn_id))
        })
    }) else {
        return resolved;
    };
    let found = items[..reference_index].iter().rev().find_map(|item| match item {
        RolloutItem::TurnContext(context) => {
            let snapshot = context.init_context_snapshot.as_ref()?;
            let display = snapshot.prepared_display_item.as_ref()?;
            (display.id == prepared_id && !display.sections.is_empty())
                .then(|| (display.clone(), snapshot.assembly.clone()))
        }
        _ => None,
    });
    if let Some((display, assembly)) = found
        && let Some(snapshot) = resolved.init_context_snapshot.as_mut()
    {
        snapshot.prepared_display_item = Some(display);
        snapshot.assembly = assembly;
    }
    resolved
}

fn assert_dedup_equivalent(snapshot: &RolloutSnapshot, original: &[TurnContextItem]) {
    let contexts = snapshot
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(contexts.len(), original.len(), "turn context count preserved");
    for (parsed, expected) in contexts.iter().zip(original) {
        // Identity fields must survive verbatim even when sections are dropped.
        assert_eq!(
            parsed.init_context_snapshot.as_ref().and_then(|snapshot| {
                snapshot.prepared_display_item.as_ref().map(|prepared| {
                    (
                        prepared.id.clone(),
                        prepared.kind.clone(),
                        prepared.title.clone(),
                        prepared.preview.clone(),
                    )
                })
            }),
            expected.init_context_snapshot.as_ref().and_then(|snapshot| {
                snapshot.prepared_display_item.as_ref().map(|prepared| {
                    (
                        prepared.id.clone(),
                        prepared.kind.clone(),
                        prepared.title.clone(),
                        prepared.preview.clone(),
                    )
                })
            }),
            "identity fields preserved"
        );
        assert_eq!(
            serde_json::to_value(resolved_reference(&snapshot.items, parsed)).unwrap(),
            serde_json::to_value(expected).unwrap(),
            "backward resolution restores the exact snapshot"
        );
    }
}

/// The byte shortcut must never change an outcome: forcing it off has to
/// produce the identical item list, on the same file.
#[tokio::test]
async fn byte_shortcut_disabled_produces_identical_items() -> std::io::Result<()> {
    let mut contexts = Vec::new();
    for turn in 0..6 {
        contexts.push(dedup_context(
            &format!("turn-{turn}"),
            Some(dedup_prepared("prepared-1", "v9", 9)),
            Some(dedup_assembly("prepared-1", 9, "v9")),
            Vec::new(),
        ));
    }
    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-10-00", Uuid::from_u128(7788))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        for context in &contexts {
            let line = RolloutLine {
                timestamp: "2025-01-03T13:10:01Z".to_string(),
                item: RolloutItem::TurnContext(context.clone()),
            };
            writeln!(file, "{}", serde_json::to_string(&line)?)?;
        }
    }

    set_byte_shrink_disabled(false);
    let with_shortcut = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    let shortcut_hits = with_shortcut.parse_counters.byte_shrink_hits;

    set_byte_shrink_disabled(true);
    let without_shortcut = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    let disabled_hits = without_shortcut.parse_counters.byte_shrink_hits;
    set_byte_shrink_disabled(false);

    assert!(
        shortcut_hits > 0,
        "the fixture must actually take the shortcut, otherwise this proves nothing"
    );
    assert_eq!(disabled_hits, 0, "the kill switch must disable the shortcut");
    assert_eq!(
        serde_json::to_value(&with_shortcut.items).unwrap(),
        serde_json::to_value(&without_shortcut.items).unwrap(),
        "the shortcut must not change any item"
    );
    assert_eq!(with_shortcut.parse_errors, without_shortcut.parse_errors);
    Ok(())
}

/// Equivalent content with different bytes must still shrink, and the shortcut
/// may only claim the cases it can prove.
///
/// Whitespace outside the snapshot leaves both the snapshot span and the tail
/// byte-identical, so the shortcut may take it. An escape *inside* the snapshot
/// changes the span, so the shortcut must decline and let the typed comparison
/// decide. Either way the resulting item must match the typed path.
#[tokio::test]
async fn byte_shortcut_declines_equivalent_but_differently_encoded_content(
) -> std::io::Result<()> {
    let base = dedup_context(
        "turn-a",
        Some(dedup_prepared("prepared-1", "v9", 3)),
        Some(dedup_assembly("prepared-1", 3, "v9")),
        Vec::new(),
    );
    let mut second = base.clone();
    second.turn_id = Some("turn-b".to_string());
    let second_line = RolloutLine {
        timestamp: "2025-01-03T13:11:01Z".to_string(),
        item: RolloutItem::TurnContext(second),
    };
    let canonical = serde_json::to_string(&second_line)?;
    // Whitespace before the payload object: outside the snapshot span.
    let outside = canonical.replacen("{\"timestamp\"", "{ \"timestamp\"", 1);
    // Escape inside a section text value: inside the snapshot span.
    let inside = canonical.replace("\"v9-0\"", "\"v9-\\u0030\"");

    for variant in [&outside, &inside] {
        let reparsed = serde_json::from_str::<RolloutLine>(variant)?;
        assert_eq!(
            serde_json::to_value(reparsed.item)?,
            serde_json::to_value(second_line.item.clone())?,
            "the re-encoding must describe the same value"
        );
        assert_ne!(variant.as_str(), canonical.as_str(), "must differ byte-wise");
    }

    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-11-00", Uuid::from_u128(7799))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        writeln!(
            file,
            "{}",
            serde_json::to_string(&RolloutLine {
                timestamp: "2025-01-03T13:11:00Z".to_string(),
                item: RolloutItem::TurnContext(base.clone()),
            })?
        )?;
        writeln!(file, "{inside}")?;
    }

    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    assert_eq!(
        snapshot.parse_counters.byte_shrink_hits,
        0,
        "an escape inside the snapshot changes its bytes, so the shortcut must decline"
    );
    let contexts: Vec<&TurnContextItem> = snapshot
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect();
    assert_eq!(contexts.len(), 2);
    assert!(
        contexts[1]
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .is_some_and(|prepared| prepared.sections.is_empty()),
        "the typed comparison must still shrink equivalent content"
    );

    // The whitespace-only variant leaves the span and tail identical, so the
    // shortcut may claim it; the outcome must still equal the typed path.
    let path2 = write_session_file(home.path(), "2025-01-03T13-11-30", Uuid::from_u128(7801))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path2)?;
        writeln!(
            file,
            "{}",
            serde_json::to_string(&RolloutLine {
                timestamp: "2025-01-03T13:11:30Z".to_string(),
                item: RolloutItem::TurnContext(base.clone()),
            })?
        )?;
        writeln!(file, "{outside}")?;
    }
    let with_shortcut = RolloutRecorder::load_rollout_snapshot(path2.as_path()).await?;
    let shortcut_hits = with_shortcut.parse_counters.byte_shrink_hits;
    set_byte_shrink_disabled(true);
    let typed_only = RolloutRecorder::load_rollout_snapshot(path2.as_path()).await?;
    set_byte_shrink_disabled(false);
    assert!(
        shortcut_hits > 0,
        "a whitespace-only difference must still be claimable"
    );
    assert_eq!(
        serde_json::to_value(&with_shortcut.items)?,
        serde_json::to_value(&typed_only.items)?,
        "the shortcut must agree with the typed comparison"
    );
    Ok(())
}

/// A `}`/`]`/`sections` inside a string must not move the snapshot boundary.
#[tokio::test]
async fn byte_shortcut_ignores_braces_and_marker_text_inside_strings(
) -> std::io::Result<()> {
    let mut first = dedup_context(
        "turn-a",
        Some(dedup_prepared("prepared-1", "v9", 2)),
        Some(dedup_assembly("prepared-1", 2, "v9")),
        Vec::new(),
    );
    if let Some(snapshot) = first.init_context_snapshot.as_mut()
        && let Some(prepared) = snapshot.prepared_display_item.as_mut()
    {
        prepared.sections[0].text =
            "brace } bracket ] quote \\\" marker \"sections\":[ tail".to_string();
    }
    let mut second = first.clone();
    second.turn_id = Some("turn-b".to_string());

    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-12-00", Uuid::from_u128(7800))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        for (ts, context) in [("2025-01-03T13:12:00Z", &first), ("2025-01-03T13:12:01Z", &second)] {
            writeln!(
                file,
                "{}",
                serde_json::to_string(&RolloutLine {
                    timestamp: ts.to_string(),
                    item: RolloutItem::TurnContext((*context).clone()),
                })?
            )?;
        }
    }

    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    assert!(
        snapshot.parse_counters.byte_shrink_hits > 0,
        "the identical second line must take the shortcut"
    );
    assert_dedup_equivalent(&snapshot, &[first, second]);
    Ok(())
}

/// A malformed marker must never be spliced into a wrong shrink.
///
/// Canonical JSON escapes quotes inside a string, so this shape can only arise
/// in a hand-edited line. What matters is that the shortcut cannot turn it into
/// a valid-looking record: it must decline and the line must behave exactly as
/// it did before, i.e. count as one parse error and produce no item.
///
/// This does not (and cannot) isolate the `{` guard: the spliced text is
/// already invalid JSON, so removing the guard would still end in a fallback.
/// The property under test is the end-to-end one.
#[tokio::test]
async fn byte_shortcut_never_turns_a_malformed_marker_into_a_shrink() -> std::io::Result<()> {
    let first = dedup_context(
        "turn-a",
        Some(dedup_prepared("prepared-1", "v9", 2)),
        Some(dedup_assembly("prepared-1", 2, "v9")),
        Vec::new(),
    );
    let good_line = serde_json::to_string(&RolloutLine {
        timestamp: "2025-01-03T13:14:00Z".to_string(),
        item: RolloutItem::TurnContext(first.clone()),
    })?;
    // Replace the real key with a string that merely mentions it, which leaves
    // the line malformed rather than merely differently encoded.
    let broken_line = good_line.replace(
        "\"init_context_snapshot\":{",
        "\"user_instructions\":\"init_context_snapshot\":{",
    );
    assert_ne!(broken_line, good_line, "the fixture must be modified");

    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-14-00", Uuid::from_u128(7802))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        writeln!(file, "{good_line}")?;
        writeln!(file, "{broken_line}")?;
    }

    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    assert_eq!(
        snapshot.parse_counters.byte_shrink_hits,
        0,
        "a malformed marker must never be claimed by the shortcut"
    );
    assert_eq!(
        snapshot.parse_errors, 1,
        "the malformed line must still be a parse error, exactly as before"
    );
    Ok(())
}

/// A changed field after the snapshot must not be claimed by the shortcut.
///
/// The shortcut locates the snapshot end from a byte-identical tail. When the
/// trailing fields differ, the tail differs, so it declines; the typed path
/// still shrinks the unchanged snapshot and keeps the current line's tail.
#[tokio::test]
async fn byte_shortcut_declines_when_the_trailing_fields_change() -> std::io::Result<()> {
    let first = dedup_context(
        "turn-a",
        Some(dedup_prepared("prepared-1", "v9", 2)),
        Some(dedup_assembly("prepared-1", 2, "v9")),
        Vec::new(),
    );
    let mut second = first.clone();
    second.turn_id = Some("turn-b".to_string());
    second.truncation_policy = Some(protocol::protocol::TruncationPolicy::Tokens(4321));

    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-15-00", Uuid::from_u128(7803))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        for (ts, context) in [
            ("2025-01-03T13:15:00Z", &first),
            ("2025-01-03T13:15:01Z", &second),
        ] {
            writeln!(
                file,
                "{}",
                serde_json::to_string(&RolloutLine {
                    timestamp: ts.to_string(),
                    item: RolloutItem::TurnContext((*context).clone()),
                })?
            )?;
        }
    }

    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    assert_eq!(
        snapshot.parse_counters.byte_shrink_hits,
        0,
        "a differing tail must make the shortcut decline"
    );
    let contexts: Vec<&TurnContextItem> = snapshot
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect();
    assert_eq!(contexts.len(), 2);
    assert!(
        contexts[1]
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .is_some_and(|prepared| prepared.sections.is_empty()),
        "the typed path must still shrink the unchanged snapshot"
    );
    assert_eq!(
        contexts[1].truncation_policy,
        Some(protocol::protocol::TruncationPolicy::Tokens(4321)),
        "the current line's trailing field must survive"
    );
    Ok(())
}

/// Degenerate shapes must decline instead of panicking.
#[tokio::test]
async fn byte_shortcut_declines_degenerate_snapshots() -> std::io::Result<()> {
    let cases: Vec<(&str, String)> = vec![
        (
            "null snapshot",
            r#"{"timestamp":"2025-01-03T13:13:00Z","type":"turn_context","payload":{"turn_id":"t1","cwd":"/tmp","approval_policy":"never","sandbox_policy":{"type":"danger-full-access"},"model":"m","summary":"auto","init_context_snapshot":null}}"#.to_string(),
        ),
        (
            "missing snapshot",
            r#"{"timestamp":"2025-01-03T13:13:01Z","type":"turn_context","payload":{"turn_id":"t2","cwd":"/tmp","approval_policy":"never","sandbox_policy":{"type":"danger-full-access"},"model":"m","summary":"auto"}}"#.to_string(),
        ),
        (
            "empty sections",
            r#"{"timestamp":"2025-01-03T13:13:02Z","type":"turn_context","payload":{"turn_id":"t3","cwd":"/tmp","approval_policy":"never","sandbox_policy":{"type":"danger-full-access"},"model":"m","summary":"auto","init_context_snapshot":{"prepared_display_item":{"id":"p1","title":"t","preview":"p","sections":[]}}}}"#.to_string(),
        ),
        (
            "truncated line",
            r#"{"timestamp":"2025-01-03T13:13:03Z","type":"turn_context","payload":{"turn_id":"t4","cwd":"/tmp","init_context_snapshot":{"prepared_display_item":{"id":"p1""#.to_string(),
        ),
    ];
    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-13-00", Uuid::from_u128(7811))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        for (_, line) in &cases {
            writeln!(file, "{line}")?;
        }
    }
    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    assert_eq!(
        snapshot.parse_counters.byte_shrink_hits, 0,
        "degenerate input never takes the shortcut"
    );
    // The truncated line is the only parse error; the other three parse fine.
    assert_eq!(snapshot.parse_errors, 1);
    Ok(())
}

/// An empty-sections record after a real baseline must not hijack the baseline.
///
/// `shrink_if_repeated` refuses to record an identity-only record, because that
/// would replace the last full baseline and silently disable the shortcut. The
/// shortcut must not do it either: a later full record must still be recognised
/// against the real baseline.
#[tokio::test]
async fn byte_shortcut_keeps_the_full_baseline_past_an_empty_record(
) -> std::io::Result<()> {
    let full = dedup_context(
        "turn-a",
        Some(dedup_prepared("prepared-1", "v9", 2)),
        Some(dedup_assembly("prepared-1", 2, "v9")),
        Vec::new(),
    );
    let mut empty = full.clone();
    empty.turn_id = Some("turn-b".to_string());
    if let Some(snapshot) = empty.init_context_snapshot.as_mut()
        && let Some(prepared) = snapshot.prepared_display_item.as_mut()
    {
        prepared.sections.clear();
    }
    if let Some(snapshot) = empty.init_context_snapshot.as_mut()
        && let Some(assembly) = snapshot.assembly.as_mut()
    {
        assembly.sections.clear();
    }
    let mut repeat = full.clone();
    repeat.turn_id = Some("turn-c".to_string());

    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-16-00", Uuid::from_u128(7804))?;
    {
        let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
        for (ts, context) in [
            ("2025-01-03T13:16:00Z", &full),
            ("2025-01-03T13:16:01Z", &empty),
            ("2025-01-03T13:16:02Z", &repeat),
        ] {
            writeln!(
                file,
                "{}",
                serde_json::to_string(&RolloutLine {
                    timestamp: ts.to_string(),
                    item: RolloutItem::TurnContext((*context).clone()),
                })?
            )?;
        }
    }

    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    assert!(
        snapshot.parse_counters.byte_shrink_hits > 0,
        "the later full record must still be claimed against the real baseline"
    );
    let contexts: Vec<&TurnContextItem> = snapshot
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect();
    assert_eq!(contexts.len(), 3);
    assert!(
        contexts[0]
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .is_some_and(|prepared| !prepared.sections.is_empty()),
        "the first full record must stay full"
    );
    assert!(
        contexts[2]
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .is_some_and(|prepared| prepared.sections.is_empty()),
        "the repeat must be shrunk"
    );
    Ok(())
}

#[tokio::test]
async fn turn_context_dedup_shrinks_long_runs_and_stays_equivalent() -> std::io::Result<()> {
    // Mirrors the measured 167MB session: a long run of one variant, then a
    // short run of an older variant, then the long run again.
    let mut contexts = Vec::new();
    for turn in 0..4 {
        contexts.push(dedup_context(
            &format!("turn-{turn}"),
            Some(dedup_prepared("prepared-1", "v9", 9)),
            Some(dedup_assembly("prepared-1", 9, "v9")),
            Vec::new(),
        ));
    }
    for turn in 4..5 {
        contexts.push(dedup_context(
            &format!("turn-{turn}"),
            Some(dedup_prepared("prepared-1", "v8", 8)),
            Some(dedup_assembly("prepared-1", 8, "v8")),
            Vec::new(),
        ));
    }
    for turn in 5..9 {
        contexts.push(dedup_context(
            &format!("turn-{turn}"),
            Some(dedup_prepared("prepared-1", "v9", 9)),
            Some(dedup_assembly("prepared-1", 9, "v9")),
            Vec::new(),
        ));
    }
    let (snapshot, original) = snapshot_for_contexts(&contexts).await?;
    assert_dedup_equivalent(&snapshot, &original);
    let full = snapshot
        .items
        .iter()
        .filter(|item| {
            matches!(item, RolloutItem::TurnContext(context)
                if context
                    .init_context_snapshot
                    .as_ref()
                    .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
                    .is_some_and(|prepared| !prepared.sections.is_empty()))
        })
        .count();
    // One full record per content run (v9, v8, v9) rather than one per turn.
    assert_eq!(full, 3, "long runs collapse to one full record each");
    Ok(())
}

#[tokio::test]
async fn turn_context_dedup_handles_alternating_content() -> std::io::Result<()> {
    // `A, B, A` is the case that breaks both wrong strategies: dedup by id
    // alone collapses A into B, and keeping only the first occurrence of each
    // content hash leaves the stale A as the nearest earlier full record.
    for pattern in [
        vec![("v9", 9), ("v8", 8), ("v9", 9)],
        vec![("v9", 9), ("v8", 8), ("v9", 9), ("v8", 8), ("v9", 9)],
        vec![("v8", 8), ("v8", 8), ("v9", 9), ("v9", 9), ("v9", 9)],
    ] {
        let contexts = pattern
            .iter()
            .enumerate()
            .map(|(index, (tag, count))| {
                dedup_context(
                    &format!("turn-{index}"),
                    Some(dedup_prepared("prepared-1", tag, *count)),
                    Some(dedup_assembly("prepared-1", *count, tag)),
                    Vec::new(),
                )
            })
            .collect::<Vec<_>>();
        let (snapshot, original) = snapshot_for_contexts(&contexts).await?;
        assert_dedup_equivalent(&snapshot, &original);
    }
    Ok(())
}

#[tokio::test]
async fn turn_context_dedup_leaves_legacy_snapshots_untouched() -> std::io::Result<()> {
    let contexts = vec![
        dedup_context(
            "turn-0",
            None,
            None,
            vec!["legacy developer text".to_string()],
        ),
        dedup_context(
            "turn-1",
            None,
            None,
            vec!["legacy developer text".to_string()],
        ),
    ];
    let (snapshot, original) = snapshot_for_contexts(&contexts).await?;
    let parsed = snapshot
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        parsed
            .iter()
            .map(|context| serde_json::to_value(context).unwrap())
            .collect::<Vec<_>>(),
        original
            .iter()
            .map(|context| serde_json::to_value(context).unwrap())
            .collect::<Vec<_>>(),
        "legacy snapshots are never shrunk"
    );
    Ok(())
}

fn full_context_fixture(turn_id: &str) -> TurnContextItem {
    let mut context = compact_turn_context_item(turn_id);
    context.trace_id = Some("trace-1".to_string());
    context.current_date = Some("2026-11-23".to_string());
    context.timezone = Some("Asia/Shanghai".to_string());
    context.network = Some(protocol::protocol::TurnContextNetworkItem {
        allowed_domains: vec!["example.com".to_string()],
        denied_domains: Vec::new(),
    });
    context.personality = Some(protocol::config_types::Personality::Pragmatic);
    context.user_instructions = Some("user instructions".to_string());
    context.developer_instructions = Some("developer instructions".to_string());
    context.truncation_policy = Some(protocol::protocol::TruncationPolicy::Tokens(1000));
    context.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
        developer_sections: vec!["dev-a".to_string(), "dev-b".to_string()],
        contextual_user_sections: vec!["user-a".to_string()],
        prepared_display_item: Some(dedup_prepared("prepared-1", "v1", 3)),
        assembly: Some(dedup_assembly("prepared-1", 3, "v1")),
    });
    context
}

fn rollout_line_json(context: &TurnContextItem) -> String {
    serde_json::to_string(&RolloutLine {
        timestamp: "2026-11-23T08:00:00Z".to_string(),
        item: RolloutItem::TurnContext(context.clone()),
    })
    .expect("serialize rollout line")
}

/// The shadow must reconstruct byte-identical output to the full parser for the
/// realistic wire shape; otherwise the fast path could silently diverge.
#[test]
fn turn_context_shadow_reconstruction_matches_full_parse() {
    for context in [
        full_context_fixture("turn-full"),
        // Legacy text-only snapshot: no prepared item, so the shadow still has to
        // accept it (the dedup path then declines to shrink).
        dedup_context(
            "turn-legacy",
            None,
            None,
            vec!["legacy developer".to_string()],
        ),
        // Minimal snapshot: no assembly envelope at all.
        dedup_context(
            "turn-no-assembly",
            Some(dedup_prepared("prepared-2", "v2", 2)),
            None,
            Vec::new(),
        ),
    ] {
        let line = rollout_line_json(&context);
        let shadow: TurnContextLineShadow =
            serde_json::from_str(&line).expect("shadow parses realistic line");
        let from_shadow = shadow.payload.into_shrunk();

        // The full parser followed by the shrink step is the reference shape.
        let parsed: RolloutLine = serde_json::from_str(&line).expect("full parse");
        let RolloutItem::TurnContext(mut expected) = parsed.item else {
            panic!("expected turn context");
        };
        if let Some(snapshot) = expected.init_context_snapshot.as_mut() {
            if let Some(prepared) = snapshot.prepared_display_item.as_mut() {
                prepared.sections.clear();
            }
            if let Some(assembly) = snapshot.assembly.as_mut() {
                assembly.sections.clear();
            }
        }
        assert_eq!(
            serde_json::to_value(&from_shadow).unwrap(),
            serde_json::to_value(&expected).unwrap(),
            "shadow reconstruction must equal full parse + shrink"
        );
    }
}

/// Removing a required field must make the shadow fail so the caller falls back
/// to the full parser, which keeps reporting the same parse error as before.
#[test]
fn turn_context_shadow_rejects_missing_required_field() {
    let line = rollout_line_json(&full_context_fixture("turn-required"));
    let mut value: serde_json::Value = serde_json::from_str(&line).unwrap();
    value["payload"]
        .as_object_mut()
        .expect("payload object")
        .remove("cwd");

    let stripped = serde_json::to_string(&value).unwrap();
    assert!(
        serde_json::from_str::<TurnContextLineShadow>(&stripped).is_err(),
        "shadow must reject a line missing a required field"
    );
    // The full parser rejects it too, so the fallback keeps the baseline error.
    assert!(
        serde_json::from_str::<RolloutLine>(&stripped).is_err(),
        "full parse must also reject the same line"
    );
}

/// Unknown fields must also fail the shadow: this is what turns a future
/// `TurnContextItem` field addition into a fallback instead of silent data loss.
#[test]
fn turn_context_shadow_rejects_unknown_field() {
    let line = rollout_line_json(&full_context_fixture("turn-unknown"));
    let mut value: serde_json::Value = serde_json::from_str(&line).unwrap();
    value["payload"]["future_field"] = serde_json::json!("unexpected");
    let extended = serde_json::to_string(&value).unwrap();
    assert!(
        serde_json::from_str::<TurnContextLineShadow>(&extended).is_err(),
        "deny_unknown_fields must reject a new field so the caller falls back"
    );
}

/// Typed-equal but raw-different neighbours must still shrink exactly like the
/// baseline: raw equality is only a fast path, never the decision.
#[tokio::test]
async fn turn_context_dedup_shrinks_typed_equal_but_raw_different() -> std::io::Result<()> {
    let context = full_context_fixture("turn-raw");
    let canonical = rollout_line_json(&context);
    // Re-indent only the `sections` arrays. Same typed value, different raw text.
    let raw_variant = canonical.replacen("[\"dev-a\"", "[ \"dev-a\"", 1);
    assert_ne!(
        canonical, raw_variant,
        "variant must differ in raw bytes only"
    );
    let typed_a: RolloutLine = serde_json::from_str(&canonical).unwrap();
    let typed_b: RolloutLine = serde_json::from_str(&raw_variant).unwrap();
    assert_eq!(
        serde_json::to_value(&typed_a).unwrap(),
        serde_json::to_value(&typed_b).unwrap(),
        "the two lines must be typed-equal"
    );

    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-03T13-00-00", Uuid::from_u128(8888))?;
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    writeln!(file, "{canonical}")?;
    writeln!(file, "{raw_variant}")?;
    drop(file);

    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    let contexts = snapshot
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(contexts.len(), 2);
    assert!(
        !contexts[0]
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .unwrap()
            .sections
            .is_empty(),
        "first record owns the full payload"
    );
    assert!(
        contexts[1]
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .unwrap()
            .sections
            .is_empty(),
        "typed-equal neighbour shrinks even though its raw sections text differs"
    );
    Ok(())
}

/// The fast path must actually be taken, not merely produce the right items.
///
/// Without this assertion, moving the fast path after the full parse — or
/// making it always return `None` — would leave every other test green while
/// silently deleting the whole speedup this change exists to deliver.
#[tokio::test]
async fn resume_fast_path_actually_short_circuits_repeated_snapshots() -> std::io::Result<()> {
    let context = full_context_fixture("turn-fast-path-hits");
    let canonical = rollout_line_json(&context);
    let raw_variant = canonical.replacen("[\"dev-a\"", "[ \"dev-a\"", 1);
    let typed_a: RolloutLine = serde_json::from_str(&canonical).unwrap();
    let typed_b: RolloutLine = serde_json::from_str(&raw_variant).unwrap();
    assert_eq!(
        serde_json::to_value(&typed_a).unwrap(),
        serde_json::to_value(&typed_b).unwrap(),
        "fixture must be typed-equal so the byte-identical rows below take the fast path"
    );

    let home = TempDir::new().expect("temp dir");
    let path = write_session_file(home.path(), "2025-01-04T13-00-00", Uuid::from_u128(9999))?;
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    // Three byte-identical rows: the first keeps the full payload and seeds the
    // baseline, the other two must be served by the pre-parse fast path.
    for _ in 0..3 {
        writeln!(file, "{canonical}")?;
    }
    drop(file);

    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path()).await?;
    let hits = snapshot.parse_counters.fast_shrink_hits;

    let contexts = snapshot
        .items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(contexts.len(), 3);
    assert_eq!(
        hits, 2,
        "two repeated rows must be shrunk before the full parse"
    );
    assert!(
        !contexts[0]
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .unwrap()
            .sections
            .is_empty(),
        "the first record owns the full payload"
    );
    for context in &contexts[1..] {
        assert!(
            context
                .init_context_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
                .unwrap()
                .sections
                .is_empty(),
            "repeated rows must be shrunk"
        );
    }
    Ok(())
}

fn restart_history_projection(items: &[RolloutItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            RolloutItem::EventMsg(EventMsg::UserMessage(event)) => {
                format!("user_message:{}", event.message)
            }
            RolloutItem::EventMsg(EventMsg::TurnStarted(event)) => {
                format!("turn_started:{}", event.turn_id)
            }
            RolloutItem::EventMsg(EventMsg::TurnAborted(event)) => {
                format!("turn_aborted:{:?}:{:?}", event.turn_id, event.reason)
            }
            RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_)) => {
                "thread_run_config_updated".to_string()
            }
            other => format!("unexpected:{other:?}"),
        })
        .collect()
}

#[tokio::test]
async fn restart_history_items_keep_only_needed_events_in_order() -> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let lines = [
        r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event_msg","payload":{"type":"user_message","message":"first"}}"#,
        r#"{"timestamp":"2025-01-03T12:00:01Z","type":"turn_context","payload":{"cwd":"."}}"#,
        r#"{"timestamp":"2025-01-03T12:00:02Z","type":"event_msg","payload":{"type":"task_started","turn_id":"turn-1"}}"#,
        r#"{"timestamp":"2025-01-03T12:00:03Z","type":"response_item","payload":{"type":"message","role":"assistant","content":[]}}"#,
        r#"{"timestamp":"2025-01-03T12:00:04Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":null}}"#,
        r#"{"timestamp":"2025-01-03T12:00:05Z","type":"event_msg","payload":{"type":"turn_aborted","turn_id":"turn-2","reason":"cancelled"}}"#,
        r#"{"timestamp":"2025-01-03T12:00:06Z","type":"event_msg","payload":{"type":"turn_aborted","turn_id":"turn-1","reason":"interrupted"}}"#,
        r#"{"timestamp":"2025-01-03T12:00:07Z","type":"event_msg","payload":{"type":"thread_run_config_updated","runConfig":{"model":"latest","modelProvider":"openai","reasoningEffort":null,"serviceTier":null}}}"#,
    ];
    fs::write(&path, lines.join("\n") + "\n")?;

    let items = RolloutRecorder::load_restart_history_items(&path).await?;
    assert_eq!(
        restart_history_projection(&items),
        vec![
            "user_message:first".to_string(),
            "turn_started:turn-1".to_string(),
            "turn_aborted:Some(\"turn-1\"):Interrupted".to_string(),
            "thread_run_config_updated".to_string(),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn restart_history_items_tolerate_malformed_lines() -> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let lines = [
        r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event_msg","payload":{"type":"user_message","message":"first"}}"#,
        r#"{not valid json"#,
        r#"{"timestamp":"2025-01-03T12:00:02Z","type":"event_msg","payload":{"type":"task_started","turn_id":"turn-1"}}"#,
    ];
    fs::write(&path, lines.join("\n") + "\n")?;

    let items = RolloutRecorder::load_restart_history_items(&path).await?;
    assert_eq!(
        restart_history_projection(&items),
        vec![
            "user_message:first".to_string(),
            "turn_started:turn-1".to_string(),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn restart_history_items_parse_escaped_event_type() -> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    // `event_msg` spelled with a `\u` escape for one letter. The literal-name
    // prefilter would drop it, so the `\u` fallback must keep and parse it.
    let escaped = r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event\u005fmsg","payload":{"type":"user_message","message":"first"}}"#;
    assert!(escaped.contains("\\u"));
    assert!(!escaped.contains("\"type\":\"event_msg\""));
    let plain = r#"{"timestamp":"2025-01-03T12:00:02Z","type":"event_msg","payload":{"type":"task_started","turn_id":"turn-1"}}"#;
    fs::write(&path, [escaped, plain].join("\n") + "\n")?;

    let items = RolloutRecorder::load_restart_history_items(&path).await?;
    assert_eq!(
        restart_history_projection(&items),
        vec![
            "user_message:first".to_string(),
            "turn_started:turn-1".to_string(),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn restart_history_incremental_scan_matches_full_scan_across_appends() -> std::io::Result<()>
{
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let first = [
        r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event_msg","payload":{"type":"user_message","message":"first"}}"#,
        r#"{not valid json"#,
    ];
    fs::write(&path, first.join("\n") + "\n")?;

    let first_chunk = RolloutRecorder::load_restart_history_items_from(&path, 0).await?;
    assert_eq!(first_chunk.consumed_offset, fs::metadata(&path)?.len());
    assert!(!first_chunk.has_unterminated_tail);
    assert_eq!(
        restart_history_projection(&first_chunk.complete_items),
        vec!["user_message:first"]
    );

    let appended = [
        r#"{"timestamp":"2025-01-03T12:00:01Z","type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":null}}"#,
        r#"{"timestamp":"2025-01-03T12:00:02Z","type":"event_msg","payload":{"type":"task_started","turn_id":"turn-1"}}"#,
        r#"{"timestamp":"2025-01-03T12:00:03Z","type":"event_msg","payload":{"type":"turn_aborted","turn_id":"turn-1","reason":"interrupted"}}"#,
    ];
    fs::OpenOptions::new()
        .append(true)
        .open(&path)?
        .write_all((appended.join("\n") + "\n").as_bytes())?;

    let second_chunk =
        RolloutRecorder::load_restart_history_items_from(&path, first_chunk.consumed_offset)
            .await?;
    let mut incremental = first_chunk.complete_items;
    incremental.extend(second_chunk.complete_items);
    let full = RolloutRecorder::load_restart_history_items(&path).await?;

    assert_eq!(restart_history_projection(&incremental), restart_history_projection(&full));
    assert_eq!(second_chunk.consumed_offset, fs::metadata(&path)?.len());
    Ok(())
}

#[tokio::test]
async fn restart_history_incremental_scan_reparses_unterminated_tail() -> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let complete = r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event_msg","payload":{"type":"user_message","message":"first"}}"#;
    let tail_line = r#"{"timestamp":"2025-01-03T12:00:01Z","type":"event_msg","payload":{"type":"task_started","turn_id":"turn-1"}}"#;
    fs::write(&path, format!("{complete}\n{tail_line}"))?;

    let first = RolloutRecorder::load_restart_history_items_from(&path, 0).await?;
    assert!(first.has_unterminated_tail);
    assert_eq!(first.consumed_offset, complete.len() as u64 + 1);
    assert_eq!(restart_history_projection(&first.complete_items), vec!["user_message:first"]);
    assert_eq!(
        restart_history_projection(&first.tail_items),
        vec!["turn_started:turn-1"]
    );

    fs::OpenOptions::new()
        .append(true)
        .open(&path)?
        .write_all(b"\n")?;
    let second =
        RolloutRecorder::load_restart_history_items_from(&path, first.consumed_offset).await?;
    assert!(!second.has_unterminated_tail);
    assert!(second.tail_items.is_empty());
    assert_eq!(
        restart_history_projection(&second.complete_items),
        vec!["turn_started:turn-1"]
    );
    Ok(())
}

#[tokio::test]
async fn restart_history_scan_skips_canonical_usage_and_compacted_lines() -> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let lines = [
        r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event_msg","payload":{"type":"thread_context_usage_updated","usage":{"totalBytes":1,"budgetUsedPercent":null,"categories":{"compact":0,"skillsMetadata":0,"concreteSkills":0,"toolsMetadata":0,"toolCalls":0,"userMessages":0,"llmMessages":0,"reasoning":0},"loadedSkills":{"loadedCount":0,"skills":[]}}}}"#,
        r#"{"timestamp":"2025-01-03T12:00:01Z","type":"compacted","payload":{"message":"summary","replacement_history":[{"type":"ghost_snapshot","ghost_commit":{"id":"legacy"}}]}}"#,
        r#"{"timestamp":"2025-01-03T12:00:02Z","type":"event_msg","payload":{"type":"user_message","message":"kept"}}"#,
    ];
    fs::write(&path, lines.join("\n") + "\n")?;

    let chunk = RolloutRecorder::load_restart_history_items_from(&path, 0).await?;
    assert_eq!(
        restart_history_projection(&chunk.complete_items),
        vec!["user_message:kept"]
    );
    Ok(())
}

#[tokio::test]
async fn restart_history_chunk_reports_empty_and_whitespace_only_files() -> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");

    fs::write(&path, "")?;
    let empty = RolloutRecorder::load_restart_history_items_from(&path, 0)
        .await
        .expect_err("an empty rollout must be rejected");
    assert_eq!(empty.kind(), std::io::ErrorKind::Other);
    assert!(empty.to_string().contains("empty session file"));

    fs::write(&path, "\n   \n\t\n")?;
    let whitespace = RolloutRecorder::load_restart_history_items_from(&path, 0)
        .await
        .expect_err("a whitespace-only rollout must be rejected");
    assert_eq!(whitespace.kind(), std::io::ErrorKind::Other);
    assert!(whitespace.to_string().contains("empty session file"));
    Ok(())
}

#[tokio::test]
async fn restart_history_incremental_scan_rejects_stale_offset_after_truncation()
-> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let first = r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event_msg","payload":{"type":"user_message","message":"first"}}"#;
    let second = r#"{"timestamp":"2025-01-03T12:00:01Z","type":"event_msg","payload":{"type":"task_started","turn_id":"turn-1"}}"#;
    fs::write(&path, format!("{first}\n{second}\n"))?;

    let first_chunk = RolloutRecorder::load_restart_history_items_from(&path, 0).await?;
    fs::write(&path, format!("{first}\n"))?;

    let err = RolloutRecorder::load_restart_history_items_from(&path, first_chunk.consumed_offset)
        .await
        .expect_err("a stale offset after truncation must not be silently accepted");
    assert_eq!(err.kind(), std::io::ErrorKind::UnexpectedEof);
    Ok(())
}

#[tokio::test]
async fn restart_history_scan_matches_full_scan_for_unterminated_final_line()
-> std::io::Result<()> {
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let first = r#"{"timestamp":"2025-01-03T12:00:00Z","type":"event_msg","payload":{"type":"user_message","message":"first"}}"#;
    let tail = r#"{"timestamp":"2025-01-03T12:00:01Z","type":"event_msg","payload":{"type":"task_started","turn_id":"turn-1"}}"#;
    fs::write(&path, format!("{first}\n{tail}"))?;

    let chunk = RolloutRecorder::load_restart_history_items_from(&path, 0).await?;
    assert!(chunk.has_unterminated_tail);
    assert_eq!(chunk.consumed_offset, first.len() as u64 + 1);

    let mut chunked = chunk.complete_items;
    chunked.extend(chunk.tail_items);
    let full = RolloutRecorder::load_restart_history_items(&path).await?;
    assert_eq!(
        restart_history_projection(&chunked),
        restart_history_projection(&full)
    );
    Ok(())
}

fn session_meta_line_for(id: ThreadId, subscriptions: Option<&[&str]>) -> String {
    let ts = "2026-11-17T00:00:00Z";
    let mut payload = serde_json::json!({
        "id": id.to_string(), "timestamp": ts, "cwd": ".", "originator": "fixture",
        "cli_version": "fixture", "source": "cli"
    });
    if let Some(subscriptions) = subscriptions {
        payload["subscriptions"] = serde_json::json!(subscriptions);
    }
    serde_json::json!({"timestamp": ts, "type": "session_meta", "payload": payload}).to_string()
}

const RESPONSE_LINE_FIXTURE: &str =
    r#"{"timestamp":"2026-11-17T00:00:01Z","type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"fixture"}]}}"#;

async fn resume_thread_id_of(path: &Path) -> std::io::Result<ThreadId> {
    resume_thread_id(path).await
}

#[tokio::test]
async fn resume_reads_thread_id_from_a_leading_session_meta() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("rollout.jsonl");
    let thread_id = ThreadId::new();
    let text = [
        session_meta_line_for(thread_id, None),
        RESPONSE_LINE_FIXTURE.to_string(),
    ]
    .join("\n")
        + "\n";
    fs::write(&path, &text)?;

    // The fast path must agree with the scan it replaces.
    let scanned = read_latest_session_meta_line(&path, true).await?;
    assert_eq!(resume_thread_id_of(&path).await?, scanned.meta.id);
    assert_eq!(resume_thread_id_of(&path).await?, thread_id);
    Ok(())
}

#[tokio::test]
async fn resume_tolerates_a_later_same_id_meta_appended_by_metadata_updates()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("rollout.jsonl");
    let thread_id = ThreadId::new();
    // Metadata updates (memory mode, subscriptions, external reconnect) append a
    // second session_meta that carries the same id, so first line == last line.
    let text = [
        session_meta_line_for(thread_id, None),
        RESPONSE_LINE_FIXTURE.to_string(),
        session_meta_line_for(thread_id, Some(&["event_command"])),
    ]
    .join("\n")
        + "\n";
    fs::write(&path, &text)?;

    assert_eq!(resume_thread_id_of(&path).await?, thread_id);
    let scanned = read_latest_session_meta_line(&path, true).await?;
    assert_eq!(scanned.meta.id, thread_id);
    Ok(())
}

#[tokio::test]
async fn resume_keeps_the_scan_result_for_forked_rollouts() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("rollout.jsonl");
    let fork_id = ThreadId::new();
    let parent_id = ThreadId::new();
    // Fork layout: the leading meta is the new thread and records forked_from_id;
    // the copied parent meta follows. The scan has always resolved this to the
    // parent, and the fast path must not change that.
    let forked_meta = session_meta_line_for(fork_id, None).replacen(
        "\"id\":",
        &format!("\"forked_from_id\":\"{parent_id}\",\"id\":"),
        1,
    );
    let text = [
        forked_meta,
        session_meta_line_for(parent_id, None),
        RESPONSE_LINE_FIXTURE.to_string(),
    ]
    .join("\n")
        + "\n";
    fs::write(&path, &text)?;

    let scanned = read_latest_session_meta_line(&path, true).await?;
    assert_eq!(scanned.meta.id, parent_id, "fixture must look like a fork");
    assert_eq!(resume_thread_id_of(&path).await?, parent_id);
    Ok(())
}

#[tokio::test]
async fn resume_falls_back_to_the_scan_for_legacy_files_without_a_leading_meta()
-> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("rollout.jsonl");
    let thread_id = ThreadId::new();
    // Legacy single-file rollout: content first, session_meta later.
    let text = [
        RESPONSE_LINE_FIXTURE.to_string(),
        r#"{"timestamp":"2026-11-17T00:00:02Z","type":"event_msg","payload":{"type":"user_message","message":"hi","images":[]}}"#.to_string(),
        session_meta_line_for(thread_id, None),
    ]
    .join("\n")
        + "\n";
    fs::write(&path, &text)?;

    assert_eq!(resume_thread_id_of(&path).await?, thread_id);
    assert_eq!(
        resume_thread_id_of(&path).await?,
        read_latest_session_meta_line(&path, true).await?.meta.id
    );
    Ok(())
}

#[tokio::test]
async fn resume_rejects_files_without_session_metadata_like_the_scan() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let empty = home.path().join("empty.jsonl");
    fs::write(&empty, "")?;
    let no_meta = home.path().join("no-meta.jsonl");
    fs::write(&no_meta, format!("{RESPONSE_LINE_FIXTURE}\n"))?;

    for path in [&empty, &no_meta] {
        let fast = resume_thread_id_of(path).await.unwrap_err();
        let scanned = read_latest_session_meta_line(path, true).await.unwrap_err();
        assert_eq!(fast.kind(), scanned.kind(), "{}", path.display());
        assert_eq!(fast.to_string(), scanned.to_string(), "{}", path.display());
        assert!(
            fast.to_string().contains("does not contain session metadata"),
            "unexpected error for {}: {fast}",
            path.display()
        );
    }
    Ok(())
}

#[tokio::test]
async fn resume_prefers_the_manifest_thread_id_over_the_file_contents() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let container = home.path().join("thread");
    fs::create_dir(&container)?;
    let manifest_thread_id = ThreadId::new();
    let file_thread_id = ThreadId::new();
    assert_ne!(manifest_thread_id, file_thread_id);
    let head = container.join("compact-000001.jsonl");
    fs::write(
        &head,
        format!("{}\n{RESPONSE_LINE_FIXTURE}\n", session_meta_line_for(file_thread_id, None)),
    )?;
    fs::write(
        segment_manifest_path_for_rollout(&container),
        serde_json::json!({
            "version": 1,
            "thread_id": manifest_thread_id.to_string(),
            "head": "compact-000001.jsonl",
            "segments": ["compact-000001.jsonl"],
            "updated_at": "2026-11-18T00:00:00Z"
        })
        .to_string(),
    )?;

    // Resolution and the recorded identity both follow the manifest.
    assert_eq!(
        resolve_current_segment_path(&container).await?,
        head
    );
    assert_eq!(resume_thread_id_of(&head).await?, file_thread_id);
    let chain = SegmentChain::new(container.clone(), file_thread_id);
    assert_eq!(chain.thread_id, manifest_thread_id);
    Ok(())
}

#[tokio::test]
async fn resume_falls_back_when_the_first_line_meta_is_unparsable() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("rollout.jsonl");
    let thread_id = ThreadId::new();
    let broken_meta = r#"{"timestamp":"2026-11-17T00:00:00Z","type":"session_meta","payload":{"id":"not-a-uuid"}}"#;
    let text = [
        broken_meta.to_string(),
        RESPONSE_LINE_FIXTURE.to_string(),
        session_meta_line_for(thread_id, None),
    ]
    .join("\n")
        + "\n";
    fs::write(&path, &text)?;

    assert_eq!(resume_thread_id_of(&path).await?, thread_id);
    Ok(())
}

#[tokio::test]
async fn latest_subscriptions_from_items_matches_file_scan() -> std::io::Result<()> {
    use protocol::subscriptions::PersistedSubscription;

    let home = TempDir::new()?;
    let path = home.path().join("subscriptions-items.jsonl");
    let thread_id = ThreadId::new();
    let schedule = |id: &str| PersistedSubscription::EventCommand {
        subscription_id: id.to_string(),
        command: "tail -f log".to_string(),
        cwd: None,
        label: None,
    };
    let meta = |subscriptions: Option<Vec<PersistedSubscription>>| {
        let ts = "2026-11-17T00:00:00Z";
        let mut payload = serde_json::json!({
            "id": thread_id.to_string(), "timestamp": ts, "cwd": ".", "originator": "fixture",
            "cli_version": "fixture", "source": "cli"
        });
        if let Some(subscriptions) = subscriptions {
            payload["subscriptions"] = serde_json::to_value(subscriptions).unwrap();
        }
        serde_json::json!({"timestamp": ts, "type": "session_meta", "payload": payload}).to_string()
    };

    let cases: Vec<(Vec<String>, Option<Vec<PersistedSubscription>>)> = vec![
        // No SessionMeta carries subscriptions at all.
        (vec![meta(None), RESPONSE_LINE_FIXTURE.to_string()], None),
        // Only the first one does.
        (
            vec![meta(Some(vec![schedule("a")])), meta(None)],
            Some(vec![schedule("a")]),
        ),
        // Last one wins over an earlier non-empty snapshot.
        (
            vec![
                meta(Some(vec![schedule("a")])),
                meta(None),
                meta(Some(vec![schedule("b")])),
            ],
            Some(vec![schedule("b")]),
        ),
        // An explicit empty snapshot is a real value and wins.
        (
            vec![
                meta(Some(vec![schedule("a")])),
                meta(Some(Vec::new())),
                meta(None),
            ],
            Some(Vec::new()),
        ),
        // A trailing SessionMeta without subscriptions must not clear the last one.
        (
            vec![
                meta(Some(Vec::new())),
                meta(Some(vec![schedule("c")])),
                meta(None),
            ],
            Some(vec![schedule("c")]),
        ),
    ];

    for (lines, expected) in cases {
        tokio::fs::write(&path, lines.join("\n") + "\n").await?;
        let items = RolloutRecorder::load_rollout_snapshot(&path).await?.items;
        assert_eq!(latest_subscriptions_from_rollout_items(&items), expected);
        assert_eq!(RolloutRecorder::latest_subscriptions(&path).await?, expected);
    }
    Ok(())
}

#[tokio::test]
async fn narrow_metadata_scan_still_classifies_skipped_and_typed_lines() -> std::io::Result<()> {
    // `d7ffc676e` made resume read only the leading meta, so the fallback scan
    // no longer runs on the common path. It is still the correctness backstop
    // for legacy shapes, so pin its classification counters here rather than
    // relying on an app-server trace that no longer reaches it.
    let home = TempDir::new()?;
    let path = home.path().join("narrow-scan.jsonl");
    let thread_id = ThreadId::new();
    let text = [
        session_meta_line_for(thread_id, None),
        RESPONSE_LINE_FIXTURE.to_string(),
        r#"{"timestamp":"2026-11-17T00:00:02Z","type":"event_msg","payload":{"type":"user_message","message":"hi","images":[]}}"#.to_string(),
        session_meta_line_for(thread_id, Some(&["event_command"])),
    ]
    .join("\n")
        + "\n";
    fs::write(&path, &text)?;

    let scanned = read_latest_session_meta_line(&path, /*skip_other_types*/ true).await?;
    assert_eq!(scanned.meta.id, thread_id);
    // Pin the classification itself: non-meta lines must be skipped by the
    // envelope prefilter while every `session_meta` still gets a typed decode.
    // Without this, a prefilter that skipped everything (or parsed everything)
    // would still produce the right id and silently lose the narrowing.
    let (skipped_other_types, typed_decode_attempts) = last_narrow_metadata_scan_counts();
    assert_eq!(
        skipped_other_types, 2,
        "the response_item and event_msg lines must be classified as skippable"
    );
    assert_eq!(
        typed_decode_attempts, 2,
        "both session_meta lines must still be typed-decoded"
    );
    // And the scan still agrees with the full parser on the final meta.
    let full = RolloutRecorder::load_rollout_snapshot(&path).await?;
    let last_meta = full.items.iter().rev().find_map(|item| match item {
        RolloutItem::SessionMeta(meta) => Some(meta.meta.id),
        _ => None,
    });
    assert_eq!(last_meta, Some(thread_id));
    Ok(())
}

// ---------------------------------------------------------------------------
// TurnContext init-context dedup on write
// ---------------------------------------------------------------------------

/// Write `contexts` through the real `JsonlWriter` (the write path under test)
/// and read the file back with the real reader.
async fn write_contexts_and_read(
    path: &Path,
    contexts: &[TurnContextItem],
) -> std::io::Result<Vec<RolloutItem>> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let mut writer = JsonlWriter::new(tokio::fs::File::from_std(file));
    for context in contexts {
        writer
            .write_rollout_item(&RolloutItem::TurnContext(context.clone()))
            .await?;
    }
    writer.file.flush().await?;
    let (items, _, parse_errors) = RolloutRecorder::load_rollout_items(path).await?;
    assert_eq!(parse_errors, 0);
    Ok(items)
}

/// The reference: write every record in full, then let the *read* path shrink.
/// `load_rollout_snapshot` does exactly that, so this is what a pre-change file
/// produced.
async fn full_write_then_read(
    path: &Path,
    contexts: &[TurnContextItem],
) -> std::io::Result<Vec<RolloutItem>> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    for context in contexts {
        let line = RolloutLine {
            timestamp: "2025-01-03T13:00:01Z".to_string(),
            item: RolloutItem::TurnContext(context.clone()),
        };
        writeln!(file, "{}", serde_json::to_string(&line)?)?;
    }
    drop(file);
    let (items, _, _) = RolloutRecorder::load_rollout_items(path).await?;
    Ok(items)
}

fn rollout_items_json(items: &[RolloutItem]) -> Vec<serde_json::Value> {
    items
        .iter()
        .map(|item| serde_json::to_value(item).expect("serialize rollout item"))
        .collect()
}

#[tokio::test]
async fn write_dedup_round_trips_identically_to_full_write_plus_read_dedup() -> std::io::Result<()>
{
    let mut contexts = Vec::new();
    // Five identical turns, then one content change, then more repeats, plus a
    // legacy text-only snapshot and a snapshot with no assembly envelope.
    for turn in 0..5 {
        contexts.push(dedup_context(
            &format!("turn-{turn}"),
            Some(dedup_prepared("prepared-1", "v9", 9)),
            Some(dedup_assembly("prepared-1", 9, "v9")),
            Vec::new(),
        ));
    }
    contexts.push(dedup_context(
        "turn-changed",
        Some(dedup_prepared("prepared-1", "v8", 8)),
        Some(dedup_assembly("prepared-1", 8, "v8")),
        Vec::new(),
    ));
    for turn in 0..3 {
        contexts.push(dedup_context(
            &format!("turn-again-{turn}"),
            Some(dedup_prepared("prepared-1", "v8", 8)),
            Some(dedup_assembly("prepared-1", 8, "v8")),
            Vec::new(),
        ));
    }
    contexts.push(dedup_context(
        "turn-legacy",
        None,
        None,
        vec!["legacy developer text".to_string()],
    ));
    contexts.push(dedup_context(
        "turn-legacy-2",
        None,
        None,
        vec!["legacy developer text".to_string()],
    ));
    contexts.push(dedup_context(
        "turn-no-assembly",
        Some(dedup_prepared("prepared-2", "v2", 2)),
        None,
        Vec::new(),
    ));

    let home = TempDir::new().expect("temp dir");
    let deduped_path = home.path().join("deduped.jsonl");
    let reference_path = home.path().join("reference.jsonl");
    let actual = write_contexts_and_read(&deduped_path, &contexts).await?;
    let expected = full_write_then_read(&reference_path, &contexts).await?;

    assert_eq!(
        rollout_items_json(&actual),
        rollout_items_json(&expected),
        "shrink-on-write must read back exactly like full-write plus read-side dedup"
    );
    // The file must actually be smaller: the repeated payloads are gone.
    assert!(
        fs::metadata(&deduped_path)?.len() < fs::metadata(&reference_path)?.len(),
        "deduped file must be smaller than the full-write file"
    );
    // Legacy snapshots keep their text sections verbatim in both files.
    let legacy_snapshots = actual
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => context.init_context_snapshot.as_ref(),
            _ => None,
        })
        .filter(|snapshot| snapshot.prepared_display_item.is_none())
        .count();
    assert_eq!(legacy_snapshots, 2);
    Ok(())
}

#[tokio::test]
async fn write_dedup_keeps_nearest_predecessor_for_alternating_content() -> std::io::Result<()> {
    for pattern in [
        vec![("v9", 9), ("v8", 8), ("v9", 9), ("v8", 8)],
        vec![("v8", 8), ("v8", 8), ("v9", 9), ("v9", 9), ("v9", 9)],
        vec![("v9", 9), ("v9", 9), ("v9", 9)],
    ] {
        let contexts = pattern
            .iter()
            .enumerate()
            .map(|(index, (tag, count))| {
                dedup_context(
                    &format!("turn-{index}"),
                    Some(dedup_prepared("prepared-1", tag, *count)),
                    Some(dedup_assembly("prepared-1", *count, tag)),
                    Vec::new(),
                )
            })
            .collect::<Vec<_>>();

        let home = TempDir::new().expect("temp dir");
        let deduped_path = home.path().join("deduped.jsonl");
        let reference_path = home.path().join("reference.jsonl");
        let actual = write_contexts_and_read(&deduped_path, &contexts).await?;
        let expected = full_write_then_read(&reference_path, &contexts).await?;
        assert_eq!(
            rollout_items_json(&actual),
            rollout_items_json(&expected),
            "alternating content must read back identically for {pattern:?}"
        );

        // Every turn's backward resolution must find the right predecessor.
        for (index, context) in contexts.iter().enumerate() {
            let reference = match &actual[index] {
                RolloutItem::TurnContext(context) => context,
                other => panic!("expected turn context, got {other:?}"),
            };
            assert_eq!(
                serde_json::to_value(resolved_reference(&actual, reference)).unwrap(),
                serde_json::to_value(context).unwrap(),
                "turn {index} must resolve to its own content, not a stale variant"
            );
        }
    }
    Ok(())
}

#[tokio::test]
async fn write_dedup_resets_baseline_at_segment_boundary() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("segment-boundary.jsonl");
    let thread_id = ThreadId::new();
    let repeated = dedup_context(
        "turn-repeated",
        Some(dedup_prepared("prepared-1", "v9", 9)),
        Some(dedup_assembly("prepared-1", 9, "v9")),
        Vec::new(),
    );

    // Segment rotation re-reads the head's session meta, so the first segment
    // needs one.
    fs::write(&rollout_path, session_meta_line_for(thread_id, None) + "\n")?;
    let append_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&rollout_path)?;
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(append_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone())),
        SegmentChain::new(rollout_path.clone(), thread_id),
        writer_task(),
    );

    // Shrink the first segment: turn 2 repeats turn 1, so it lands identity-only.
    state.add_items(vec![
        RolloutItem::TurnContext(repeated.clone()),
        RolloutItem::TurnContext(repeated.clone()),
    ]);
    state.write_pending_items_once().await?;
    let first_segment = std::fs::read_to_string(&rollout_path)?;
    let identity_only = first_segment
        .lines()
        .filter(|line| line.contains("\"prepared_display_item\""))
        .filter(|line| line.contains("\"sections\":[]"))
        .count();
    assert_eq!(
        identity_only, 1,
        "the second identical turn in the first segment is shrunk"
    );

    // Rotate to a new segment, then write the same content again.
    state.prepare_segment_for_compaction().await?;
    // `prepare_segment_for_compaction` repoints `rollout_path` at the new
    // segment but does not push it into `segment_chain` until the compaction
    // checkpoint finalizes. Read `rollout_path` (and require it to differ) so
    // this test really observes the new file instead of re-reading the old one.
    let head_path = state.rollout_path.clone();
    assert_ne!(
        head_path, rollout_path,
        "segment rotation must produce a distinct file"
    );
    state.add_items(vec![RolloutItem::TurnContext(repeated.clone())]);
    state.write_pending_items_once().await?;

    let new_segment = std::fs::read_to_string(&head_path)?;
    assert_eq!(
        new_segment
            .lines()
            .filter(|line| line.contains("\"type\":\"turn_context\""))
            .count(),
        1,
        "the new segment holds exactly the record written after rotation"
    );
    assert!(
        new_segment.contains("\"sections\":[{"),
        "the first record of a new segment must be written in full: {new_segment}"
    );

    // And the new segment alone resolves its own payload without reaching back.
    let (items, _, _) = RolloutRecorder::load_rollout_items(&head_path).await?;
    let resolved = resolved_reference(
        &items,
        match items.last() {
            Some(RolloutItem::TurnContext(context)) => context,
            other => panic!("expected turn context, got {other:?}"),
        },
    );
    assert_eq!(
        serde_json::to_value(&resolved).unwrap(),
        serde_json::to_value(&repeated).unwrap(),
        "the new segment owns a full record for its own turn"
    );
    Ok(())
}

#[tokio::test]
async fn write_dedup_retries_in_full_after_a_failed_write() -> std::io::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("retry.jsonl");
    File::create(&rollout_path)?;
    // A read-only handle makes the first write fail, exactly like the existing
    // recovery-path test.
    let read_only_file = std::fs::OpenOptions::new().read(true).open(&rollout_path)?;
    let thread_id = ThreadId::new();
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(read_only_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone())),
        SegmentChain::new(rollout_path.clone(), thread_id),
        writer_task(),
    );
    let repeated = dedup_context(
        "turn-retry",
        Some(dedup_prepared("prepared-1", "v9", 9)),
        Some(dedup_assembly("prepared-1", 9, "v9")),
        Vec::new(),
    );
    state.add_items(vec![
        RolloutItem::TurnContext(repeated.clone()),
        RolloutItem::TurnContext(repeated.clone()),
    ]);

    state.flush().await?;

    // Both records must be present, and the retried second record must be the
    // identity-only projection (not a full duplicate) because the first write
    // did reach the file and only then established the baseline.
    let text = std::fs::read_to_string(&rollout_path)?;
    assert_eq!(
        text.lines().count(),
        2,
        "both queued records must be written after retry"
    );
    let (items, _, parse_errors) = RolloutRecorder::load_rollout_items(&rollout_path).await?;
    assert_eq!(parse_errors, 0);
    let contexts = items
        .iter()
        .filter_map(|item| match item {
            RolloutItem::TurnContext(context) => Some(context),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(contexts.len(), 2);
    assert!(
        !contexts[0]
            .init_context_snapshot
            .as_ref()
            .unwrap()
            .prepared_display_item
            .as_ref()
            .unwrap()
            .sections
            .is_empty(),
        "the first record must own the payload"
    );
    assert!(
        contexts[1]
            .init_context_snapshot
            .as_ref()
            .unwrap()
            .prepared_display_item
            .as_ref()
            .unwrap()
            .sections
            .is_empty(),
        "the repeated record must be identity-only"
    );
    // Backward resolution still restores the full payload for the second turn.
    assert_eq!(
        serde_json::to_value(resolved_reference(&items, contexts[1])).unwrap(),
        serde_json::to_value(&repeated).unwrap(),
    );
    Ok(())
}

#[tokio::test]
async fn write_dedup_evicts_old_baselines_instead_of_growing_forever() -> std::io::Result<()> {
    // The writer holds one full payload per live baseline id, so the map must
    // stay bounded. Eviction is safe: the evicted id's next record is simply
    // written in full again.
    let mut contexts = Vec::new();
    for index in 0..(WRITE_DEDUP_BASELINE_IDS + 2) {
        contexts.push(dedup_context(
            &format!("turn-{index}"),
            Some(dedup_prepared(&format!("prepared-{index}"), "v9", 9)),
            Some(dedup_assembly(&format!("prepared-{index}"), 9, "v9")),
            Vec::new(),
        ));
    }
    // Revisit the first id: it must have been evicted, so this write is full.
    contexts.push(dedup_context(
        "turn-revisit",
        Some(dedup_prepared("prepared-0", "v9", 9)),
        Some(dedup_assembly("prepared-0", 9, "v9")),
        Vec::new(),
    ));

    let home = TempDir::new().expect("temp dir");
    let path = home.path().join("bounded.jsonl");
    let items = write_contexts_and_read(&path, &contexts).await?;
    // The read path shrinks repeats again, so count full records in the file.
    let file = std::fs::read_to_string(&path)?;
    let full_records = file
        .lines()
        .filter(|line| line.contains("\"type\":\"turn_context\""))
        .filter(|line| !line.contains("\"sections\":[]"))
        .count();
    assert_eq!(
        full_records,
        contexts.len(),
        "every distinct id plus the revisit is written in full"
    );
    // And the revisit still resolves to its own content.
    let last = match items.last() {
        Some(RolloutItem::TurnContext(context)) => context,
        other => panic!("expected turn context, got {other:?}"),
    };
    assert_eq!(
        serde_json::to_value(resolved_reference(&items, last)).unwrap(),
        serde_json::to_value(&contexts[contexts.len() - 1]).unwrap(),
    );
    Ok(())
}

#[test]
fn write_dedup_baseline_does_not_grow_when_one_id_keeps_changing() {
    // A single prepared id whose content changes on every turn produces a full
    // record each time. Only the first insert may enqueue the id: enqueuing it
    // again would let one hot id fill the eviction queue and evict itself or a
    // neighbour that is still in use.
    let mut dedup = TurnContextWriteDedup::default();
    for version in 0..6 {
        dedup.record_full_write(&dedup_context(
            &format!("turn-{version}"),
            Some(dedup_prepared("prepared-hot", &format!("v{version}"), 3)),
            Some(dedup_assembly("prepared-hot", 3, &format!("v{version}"))),
            Vec::new(),
        ));
    }
    assert_eq!(
        dedup.order.len(),
        1,
        "one id must enqueue exactly once no matter how often it is rewritten"
    );
    assert_eq!(dedup.last_by_id.len(), 1);

    // Adding a second id must not evict anything at this size.
    dedup.record_full_write(&dedup_context(
        "turn-other",
        Some(dedup_prepared("prepared-other", "v9", 3)),
        Some(dedup_assembly("prepared-other", 3, "v9")),
        Vec::new(),
    ));
    assert_eq!(dedup.order.len(), 2);
    assert_eq!(
        dedup.last_by_id.len(),
        2,
        "a hot id must not evict its neighbour"
    );
}

fn status_line(timestamp: &str, payload: &str) -> String {
    format!(r#"{{"timestamp":"{timestamp}","type":"event_msg","payload":{payload}}}"#)
}

fn filler_lines(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| {
            format!(
                r#"{{"timestamp":"2025-01-03T12:00:{:02}Z","type":"response_item","payload":{{"type":"message","role":"assistant","content":[]}}}}"#,
                index % 60
            )
        })
        .collect()
}

/// Debug form of the last status item a full scan finds. `RolloutItem` has no
/// `PartialEq`, so compare its debug rendering instead.
async fn full_scan_last_agent_status(path: &Path) -> std::io::Result<Option<String>> {
    let snapshot = RolloutRecorder::load_rollout_snapshot(path).await?;
    Ok(snapshot
        .items
        .into_iter()
        .filter(is_agent_status_item)
        .next_back()
        .map(|item| format!("{item:?}")))
}

async fn tail_scan_last_agent_status(path: &Path) -> std::io::Result<Option<String>> {
    Ok(RolloutRecorder::load_last_agent_status_event(path)
        .await?
        .map(|item| format!("{item:?}")))
}

/// The tail reader must return exactly the last status-bearing item a full scan
/// would find: when it is the final line, when it is followed by more filler,
/// when a non-status `event_msg` (e.g. token_count) is the final line, when the
/// file ends without a trailing newline, and when no status item exists at all.
#[tokio::test]
async fn last_agent_status_event_matches_full_scan() -> std::io::Result<()> {
    let filler = filler_lines(200);

    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let mut lines = filler.clone();
    lines.push(status_line(
        "2025-01-03T12:01:00Z",
        r#"{"type":"task_complete","turn_id":"turn-1","last_agent_message":"done"}"#,
    ));
    fs::write(&path, lines.join("\n") + "\n")?;
    assert!(matches!(
        RolloutRecorder::load_last_agent_status_event(&path).await?,
        Some(RolloutItem::EventMsg(EventMsg::TurnComplete(_)))
    ));
    assert_eq!(
        tail_scan_last_agent_status(&path).await?,
        full_scan_last_agent_status(&path).await?
    );

    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let mut lines = filler.clone();
    lines.push(status_line(
        "2025-01-03T12:01:00Z",
        r#"{"type":"task_started","turn_id":"turn-1"}"#,
    ));
    lines.extend(filler.clone());
    lines.push(status_line(
        "2025-01-03T12:02:00Z",
        r#"{"type":"task_complete","turn_id":"turn-2","last_agent_message":"final"}"#,
    ));
    lines.extend(filler.clone());
    fs::write(&path, lines.join("\n") + "\n")?;
    match RolloutRecorder::load_last_agent_status_event(&path).await? {
        Some(RolloutItem::EventMsg(EventMsg::TurnComplete(event))) => {
            assert_eq!(event.last_agent_message.as_deref(), Some("final"));
        }
        other => panic!("expected the last turn_complete, got {other:?}"),
    }
    assert_eq!(
        tail_scan_last_agent_status(&path).await?,
        full_scan_last_agent_status(&path).await?
    );

    // The final line is a non-status `event_msg` (token_count): the tail scan
    // must skip it and keep walking back to the earlier turn_complete. The file
    // also ends without a trailing newline.
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let mut lines = filler.clone();
    lines.push(status_line(
        "2025-01-03T12:01:00Z",
        r#"{"type":"task_complete","turn_id":"turn-1","last_agent_message":"done"}"#,
    ));
    lines.push(status_line(
        "2025-01-03T12:02:00Z",
        r#"{"type":"token_count","info":null}"#,
    ));
    fs::write(&path, lines.join("\n"))?;
    match RolloutRecorder::load_last_agent_status_event(&path).await? {
        Some(RolloutItem::EventMsg(EventMsg::TurnComplete(event))) => {
            assert_eq!(event.last_agent_message.as_deref(), Some("done"));
        }
        other => panic!("expected the earlier turn_complete, got {other:?}"),
    }
    assert_eq!(
        tail_scan_last_agent_status(&path).await?,
        full_scan_last_agent_status(&path).await?
    );

    // A status line that straddles the first (256 KiB) block boundary must be
    // reconstructed whole from the carry. The status line is ~200 KB and is
    // followed by ~200 KB of filler, so the first block (last 256 KiB) starts
    // inside the status line.
    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    let long_message = "x".repeat(200_000);
    let mut lines = filler_lines(50);
    lines.push(status_line(
        "2025-01-03T12:01:00Z",
        &format!(
            r#"{{"type":"task_complete","turn_id":"turn-1","last_agent_message":"{long_message}"}}"#
        ),
    ));
    lines.extend(filler_lines(1700));
    fs::write(&path, lines.join("\n") + "\n")?;
    let file_len = fs::metadata(&path)?.len();
    assert!(
        file_len > 256 * 1024,
        "cross-block fixture must exceed one block"
    );
    match RolloutRecorder::load_last_agent_status_event(&path).await? {
        Some(RolloutItem::EventMsg(EventMsg::TurnComplete(event))) => {
            assert_eq!(event.last_agent_message.as_deref(), Some(long_message.as_str()));
        }
        other => panic!("expected the cross-block turn_complete, got {other:?}"),
    }
    assert_eq!(
        tail_scan_last_agent_status(&path).await?,
        full_scan_last_agent_status(&path).await?
    );

    let tmp = TempDir::new()?;
    let path = tmp.path().join("rollout.jsonl");
    fs::write(&path, filler.join("\n") + "\n")?;
    assert!(
        RolloutRecorder::load_last_agent_status_event(&path)
            .await?
            .is_none()
    );
    assert_eq!(
        tail_scan_last_agent_status(&path).await?,
        full_scan_last_agent_status(&path).await?
    );
    Ok(())
}

/// A rollout line with the retired `ConversationArtifact` item type must load
/// without a parse error and must not surface the item.
#[tokio::test]
async fn retired_conversation_artifact_line_loads_and_is_dropped() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let ts = "2026-11-17T00:00:00Z";
    let thread_id = "00000000-0000-4000-8000-000000000123";
    let meta = format!(
        r#"{{"timestamp":"{ts}","type":"session_meta","payload":{{"id":"{thread_id}","timestamp":"{ts}","cwd":"/first","originator":"fixture","cli_version":"fixture","source":"cli"}}}}"#
    );
    let artifact_item = format!(
        r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"item_completed","thread_id":"{thread_id}","turn_id":"turn-1","item":{{"type":"ConversationArtifact","id":"artifact-1","title":"Inline page","mimeType":"text/html","content":"<main>Hello</main>"}},"completed_at_ms":1}}}}"#
    );
    let user_item = format!(
        r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"item_completed","thread_id":"{thread_id}","turn_id":"turn-1","item":{{"type":"UserMessage","id":"u1","content":[]}},"completed_at_ms":2}}}}"#
    );

    let path = home.path().join("retired-artifact.jsonl");
    fs::write(&path, [meta, artifact_item, user_item].join("\n") + "\n")?;

    let (items, loaded_thread_id, parse_errors) =
        RolloutRecorder::load_rollout_items(&path).await?;

    assert_eq!(
        parse_errors, 0,
        "retired artifact must not count as a parse error"
    );
    assert_eq!(
        loaded_thread_id.map(|id| id.to_string()),
        Some(thread_id.to_string())
    );
    assert_eq!(items.len(), 2, "meta + the user item only");
    assert!(
        !items.iter().any(|item| matches!(
            item,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if matches!(event.item, TurnItem::Skipped)
        )),
        "the retired artifact must not surface as a Skipped item"
    );
    assert!(items.iter().any(|item| matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
            if matches!(event.item, TurnItem::UserMessage(_))
    )));
    Ok(())
}

/// Writing a `Skipped` item must be a no-op: no `{"type":"Skipped"}` line may
/// ever reach the file (e.g. when a fork replays history that contains one).
#[tokio::test]
async fn skipped_item_is_never_written_to_rollout() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let path = home.path().join("skipped-write.jsonl");
    let skipped = RolloutItem::EventMsg(EventMsg::ItemCompleted(
        protocol::protocol::ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".into(),
            item: TurnItem::Skipped,
            completed_at_ms: 1,
        },
    ));

    append_rollout_item_to_path(&path, &skipped).await?;
    append_rollout_item_to_path(&path, &skipped).await?;

    // No file should even be created for a Skipped-only write.
    assert!(
        !path.exists(),
        "a Skipped item must not create or append to a rollout file"
    );
    Ok(())
}

/// A compaction with a nested `Skipped` replacement must serialize without a
/// `skipped` tag, so a fork that replays old history cannot write one back.
#[test]
fn compaction_with_skipped_replacement_serializes_without_skipped_tag() {
    let compaction = protocol::items::ContextCompactionItem {
        id: "compaction-1".into(),
        summary: None,
        replacement_history: vec![protocol::items::ContextCompactionReplacementItem::Skipped],
    };

    let json = serde_json::to_string(&compaction).expect("serialize compaction");
    assert!(
        !json.to_lowercase().contains("skipped"),
        "nested Skipped must not serialize: {json}"
    );
    // The array itself must still be present (an all-filtered history becomes
    // `replacementHistory: []`, not an omitted field).
    let value: serde_json::Value = serde_json::from_str(&json).expect("parse back");
    assert_eq!(
        value
            .get("replacementHistory")
            .and_then(serde_json::Value::as_array)
            .map(Vec::len),
        Some(0),
        "replacementHistory must stay an empty array: {json}"
    );
}

// ---------------------------------------------------------------------------
// Compact segment metadata ownership (forked threads must not inherit parent meta)
// ---------------------------------------------------------------------------

fn test_session_meta(home: &Path, id: ThreadId, forked_from_id: Option<ThreadId>) -> SessionMeta {
    SessionMeta {
        id,
        forked_from_id,
        timestamp: "2026-11-17T00:00:00Z".to_string(),
        cwd: home.to_path_buf(),
        originator: "test".to_string(),
        cli_version: "test".to_string(),
        source: SessionSource::Cli,
        thread_source: None,
        root_thread_mode: None,
        agent_nickname: None,
        agent_role: None,
        model_provider: None,
        base_instructions: None,
        dynamic_tools: None,
        memory_mode: None,
        subscriptions: None,
    }
}

fn session_meta_rollout_line(meta: SessionMeta) -> RolloutLine {
    RolloutLine {
        timestamp: "2026-11-17T00:00:00Z".to_string(),
        item: RolloutItem::SessionMeta(SessionMetaLine { meta, git: None }),
    }
}

fn append_rollout_lines(path: &Path, lines: &[RolloutLine]) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    for line in lines {
        writeln!(
            file,
            "{}",
            serde_json::to_string(line).expect("serialize line")
        )?;
    }
    Ok(())
}

/// Write a forked rollout container: the base `rollout.jsonl` starts with the
/// child's meta (carrying `forked_from_id`) and then a copy of the parent meta,
/// exactly like a real fork. Returns the container directory.
fn write_forked_base_rollout(
    home: &Path,
    container: &Path,
    child_id: ThreadId,
    parent_id: ThreadId,
) -> std::io::Result<()> {
    fs::create_dir_all(container)?;
    let base = layout::directory_base_segment_path(container);
    append_rollout_lines(
        &base,
        &[
            session_meta_rollout_line(test_session_meta(home, child_id, Some(parent_id))),
            session_meta_rollout_line(test_session_meta(home, parent_id, None)),
            RolloutLine {
                timestamp: "2026-11-17T00:00:01Z".to_string(),
                item: RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                    message: "before compact".to_string(),
                    images: None,
                    local_images: Vec::new(),
                    skills: Vec::new(),
                    text_elements: Vec::new(),
                })),
            },
        ],
    )?;
    Ok(())
}

/// Open the writer state on top of an existing container base segment.
fn writer_state_on_base(
    home: &Path,
    base: PathBuf,
    thread_id: ThreadId,
) -> std::io::Result<RolloutWriterState> {
    let append_file = std::fs::OpenOptions::new().append(true).open(&base)?;
    let current_rollout_path = std::sync::Arc::new(std::sync::Mutex::new(base.clone()));
    let chain_root = layout::directory_base_segment_path(base.parent().expect("container"));
    Ok(RolloutWriterState::new(
        Some(tokio::fs::File::from_std(append_file)),
        /*deferred_log_file_info*/ None,
        /*meta*/ None,
        home.to_path_buf(),
        base,
        current_rollout_path,
        SegmentChain::new(chain_root, thread_id),
        writer_task(),
    ))
}

/// Drive one compaction checkpoint (Compacted + TurnContext) and return the new
/// head segment path.
async fn run_one_compaction(state: &mut RolloutWriterState) -> std::io::Result<PathBuf> {
    state.add_items(vec![
        RolloutItem::Compacted(CompactedItem {
            message: "compacted checkpoint".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }),
        RolloutItem::TurnContext(compact_turn_context_item("compact-turn")),
    ]);
    state.write_pending_items_once().await?;
    Ok(state.rollout_path.clone())
}

/// Read the first `session_meta` line of `path` and return its id.
async fn head_meta_id(path: &Path) -> std::io::Result<ThreadId> {
    let text = fs::read_to_string(path)?;
    let first = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .ok_or_else(|| std::io::Error::other("empty segment"))?;
    let line: RolloutLine = serde_json::from_str(first).expect("parse leading line");
    match line.item {
        RolloutItem::SessionMeta(meta) => Ok(meta.meta.id),
        _ => Err(std::io::Error::other("first line is not session_meta")),
    }
}

/// A forked child's first compact must stamp the child's own meta, not the
/// copied parent meta that trails the base rollout.
#[tokio::test]
async fn forked_thread_first_compact_stamps_child_meta() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let child_id = ThreadId::new();
    let parent_id = ThreadId::new();
    let container = home
        .path()
        .join(format!("rollout-2026-11-17T00-00-00-{child_id}"));
    write_forked_base_rollout(home.path(), &container, child_id, parent_id)?;
    let base = layout::directory_base_segment_path(&container);

    let mut state = writer_state_on_base(home.path(), base.clone(), child_id)?;
    let head = run_one_compaction(&mut state).await?;

    assert_ne!(head, base, "compaction must rotate to a new segment");
    assert_eq!(
        head_meta_id(&head).await?,
        child_id,
        "compact segment must carry the child's own session_meta.id"
    );
    Ok(())
}

/// Repeated compactions keep stamping the child's own id.
#[tokio::test]
async fn forked_thread_repeated_compaction_keeps_child_meta() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let child_id = ThreadId::new();
    let parent_id = ThreadId::new();
    let container = home
        .path()
        .join(format!("rollout-2026-11-17T00-00-00-{child_id}"));
    write_forked_base_rollout(home.path(), &container, child_id, parent_id)?;
    let base = layout::directory_base_segment_path(&container);

    let mut state = writer_state_on_base(home.path(), base.clone(), child_id)?;
    let mut head = base;
    for _ in 0..3 {
        head = run_one_compaction(&mut state).await?;
        assert_eq!(
            head_meta_id(&head).await?,
            child_id,
            "every compact segment must carry the child's own id: {}",
            head.display()
        );
    }
    Ok(())
}

/// A non-forked thread's compaction still stamps its own meta (unchanged).
#[tokio::test]
async fn non_forked_compaction_stamps_own_meta() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let thread_id = ThreadId::new();
    let container = home
        .path()
        .join(format!("rollout-2026-11-17T00-00-00-{thread_id}"));
    fs::create_dir_all(&container)?;
    let base = layout::directory_base_segment_path(&container);
    append_rollout_lines(
        &base,
        &[session_meta_rollout_line(test_session_meta(
            home.path(),
            thread_id,
            None,
        ))],
    )?;

    let mut state = writer_state_on_base(home.path(), base.clone(), thread_id)?;
    let head = run_one_compaction(&mut state).await?;
    assert_eq!(head_meta_id(&head).await?, thread_id);
    Ok(())
}

/// Resuming an existing container (manifest present) and compacting must not
/// pull a foreign thread's meta from the head. The base is a fork layout whose
/// trailing meta is the parent; after resume the new compact must stay the child.
#[tokio::test]
async fn resume_then_compaction_does_not_inherit_foreign_meta() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let child_id = ThreadId::new();
    let parent_id = ThreadId::new();
    let container = home
        .path()
        .join(format!("rollout-2026-11-17T00-00-00-{child_id}"));
    write_forked_base_rollout(home.path(), &container, child_id, parent_id)?;
    let base = layout::directory_base_segment_path(&container);

    // First compact writes a head; then simulate resume by rebuilding the chain
    // from the persisted manifest and compacting again.
    {
        let mut state = writer_state_on_base(home.path(), base.clone(), child_id)?;
        run_one_compaction(&mut state).await?;
    }
    let resolved = resolve_current_segment_path(&container).await?;
    assert_eq!(head_meta_id(&resolved).await?, child_id);

    // Resume: SegmentChain::new loads the manifest (thread_id = child).
    let mut resumed = writer_state_on_base(home.path(), resolved.clone(), child_id)?;
    let head = run_one_compaction(&mut resumed).await?;
    assert_eq!(
        head_meta_id(&head).await?,
        child_id,
        "compaction after resume must keep the child's own id"
    );
    Ok(())
}

/// After a forked container is resumed through the real `RolloutRecorderParams::resume`
/// path and then compacts, the new segment still carries the child's own id.
#[tokio::test]
async fn real_resume_then_compaction_keeps_child_meta() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let config = test_config(home.path());
    let child_id = ThreadId::new();
    let parent_id = ThreadId::new();
    let container = home
        .path()
        .join(format!("rollout-2026-11-17T00-00-00-{child_id}"));
    write_forked_base_rollout(home.path(), &container, child_id, parent_id)?;
    let base = layout::directory_base_segment_path(&container);

    // Real resume: this resolves the head (fork base -> parent via resume_thread_id)
    // and opens the existing file. Then record a compaction through the recorder.
    let recorder =
        RolloutRecorder::new(&config, RolloutRecorderParams::resume(base.clone())).await?;
    recorder
        .record_canonical_items(vec![
            RolloutItem::Compacted(CompactedItem {
                message: "compacted checkpoint".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::TurnContext(compact_turn_context_item("compact-turn")),
        ])
        .await?;
    recorder.flush().await?;
    let head = recorder.rollout_path();
    assert_ne!(head, base, "compaction must rotate to a new segment");
    assert_eq!(
        head_meta_id(&head).await?,
        child_id,
        "real resume + compact must still stamp the child's own id"
    );
    recorder.shutdown().await?;
    Ok(())
}

/// A fork base may append a later same-id child metadata update (memory mode /
/// subscriptions). Compaction must take that update, not the trailing parent meta.
#[tokio::test]
async fn forked_compaction_prefers_latest_child_metadata_update() -> std::io::Result<()> {
    let home = TempDir::new()?;
    let child_id = ThreadId::new();
    let parent_id = ThreadId::new();
    let container = home
        .path()
        .join(format!("rollout-2026-11-17T00-00-00-{child_id}"));
    write_forked_base_rollout(home.path(), &container, child_id, parent_id)?;
    let base = layout::directory_base_segment_path(&container);

    // Append a child metadata update (same id) carrying memory_mode, as
    // thread-store does when memory mode changes.
    let mut updated = test_session_meta(home.path(), child_id, Some(parent_id));
    updated.memory_mode = Some("disabled".to_string());
    append_rollout_lines(&base, &[session_meta_rollout_line(updated)])?;

    let mut state = writer_state_on_base(home.path(), base.clone(), child_id)?;
    let head = run_one_compaction(&mut state).await?;

    assert_eq!(head_meta_id(&head).await?, child_id);
    // The stamped meta must carry the latest child update, not the parent record.
    let text = fs::read_to_string(&head)?;
    let first = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap();
    let line: RolloutLine = serde_json::from_str(first).unwrap();
    let RolloutItem::SessionMeta(meta) = line.item else {
        panic!("first line must be session_meta");
    };
    assert_eq!(meta.meta.id, child_id);
    assert_eq!(
        meta.meta.memory_mode.as_deref(),
        Some("disabled"),
        "compaction must preserve the latest same-id child metadata update"
    );
    Ok(())
}

#[tokio::test]
async fn seeded_initial_git_survives_first_write_failure_and_retry() -> std::io::Result<()> {
    use protocol::protocol::GitInfo;
    use protocol::protocol::GitSha;

    let home = TempDir::new().expect("temp dir");
    let rollout_path = home.path().join("rollout.jsonl");
    File::create(&rollout_path)?;
    let read_only_file = std::fs::OpenOptions::new().read(true).open(&rollout_path)?;
    let thread_id = ThreadId::new();
    let mut state = RolloutWriterState::new(
        Some(tokio::fs::File::from_std(read_only_file)),
        /*deferred_log_file_info*/ None,
        Some(SessionMeta {
            id: thread_id,
            forked_from_id: None,
            timestamp: "2025-01-03T12:00:00.000Z".to_string(),
            cwd: home.path().to_path_buf(),
            originator: "test".to_string(),
            cli_version: "test".to_string(),
            source: SessionSource::Exec,
            thread_source: None,
            root_thread_mode: None,
            agent_nickname: None,
            agent_role: None,
                model_provider: Some("test-provider".to_string()),
            base_instructions: None,
            dynamic_tools: None,
            memory_mode: None,
            subscriptions: None,
        }),
        home.path().to_path_buf(),
        rollout_path.clone(),
        std::sync::Arc::new(std::sync::Mutex::new(rollout_path.clone())),
        SegmentChain::new(rollout_path.clone(), thread_id),
        writer_task(),
    );
    let seeded = GitInfo {
        commit_hash: Some(GitSha::new("deadbeef")),
        branch: Some("seeded-branch".to_string()),
        repository_url: Some("https://example.com/seeded.git".to_string()),
    };
    state.initial_git = Some(Some(seeded));

    // First attempt fails: the read-only writer cannot append the session_meta.
    state
        .write_pending_once()
        .await
        .expect_err("read-only writer should reject the session_meta write");
    // The seeded snapshot must still be present so the retry reuses it instead of
    // re-collecting git.
    assert!(
        state.initial_git.is_some(),
        "initial_git must survive a failed first write"
    );

    // Retry with a fresh writable handle.
    state.writer = None;
    state.deferred_log_file_info = None;
    state.write_pending_once().await?;

    let text = std::fs::read_to_string(&rollout_path)?;
    assert!(
        text.contains("seeded-branch"),
        "retry must write the seeded git branch, got: {text}"
    );
    assert!(text.contains("deadbeef"), "retry must write the seeded commit");
    Ok(())
}

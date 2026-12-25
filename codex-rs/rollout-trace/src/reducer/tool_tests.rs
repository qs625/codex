use pretty_assertions::assert_eq;
use tempfile::TempDir;

use crate::model::ToolCallKind;
use crate::model::ToolCallSummary;
use crate::raw_event::RawToolCallRequester;
use crate::raw_event::RawTraceEventContext;
use crate::raw_event::RawTraceEventPayload;
use crate::reducer::test_support::create_started_writer;
use crate::reducer::test_support::start_thread;
use crate::reducer::test_support::start_turn_for_thread;
use crate::replay_bundle;

/// Model-visible call ids are only unique per thread: a forked child can
/// replay the parent's call ids, so the same call id in two threads must not
/// fail replay as a duplicate tool call.
#[test]
fn same_model_visible_call_id_is_allowed_in_different_threads() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let writer = create_started_writer(&temp)?;
    start_thread(&writer, "thread-child", "/root/child")?;
    start_turn_for_thread(&writer, "thread-root", "turn-root")?;
    start_turn_for_thread(&writer, "thread-child", "turn-child")?;

    for (thread_id, turn_id, tool_call_id) in [
        ("thread-root", "turn-root", "tool-root"),
        ("thread-child", "turn-child", "tool-child"),
    ] {
        writer.append_with_context(
            RawTraceEventContext {
                thread_id: Some(thread_id.to_string()),
                codex_turn_id: Some(turn_id.to_string()),
            },
            RawTraceEventPayload::ToolCallStarted {
                tool_call_id: tool_call_id.to_string(),
                model_visible_call_id: Some("call-shared".to_string()),
                code_mode_runtime_tool_id: None,
                requester: RawToolCallRequester::Model,
                kind: ToolCallKind::ExecCommand,
                summary: ToolCallSummary::Generic {
                    label: "exec_command".to_string(),
                    input_preview: None,
                    output_preview: None,
                },
                invocation_payload: None,
            },
        )?;
    }

    let rollout = replay_bundle(temp.path())?;
    assert_eq!(rollout.tool_calls.len(), 2);
    assert_eq!(rollout.tool_calls["tool-root"].thread_id, "thread-root");
    assert_eq!(rollout.tool_calls["tool-child"].thread_id, "thread-child");
    Ok(())
}

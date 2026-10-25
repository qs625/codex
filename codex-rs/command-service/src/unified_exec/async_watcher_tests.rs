use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use super::CommandNotificationFilter;
use super::DEFAULT_OUTPUT_NOTIFICATION_FLUSH_INTERVAL;
use super::HeadTailBuffer;
use super::MAX_OUTPUT_NOTIFICATION_BYTES;
use super::OutputNotificationAggregator;
use super::command_exit_notification_item;
use super::decode_utf8_incremental;
use super::exec_end_event_for_unified_exec;
use codex_utils_absolute_path::AbsolutePathBuf;
use protocol::exec_output::ExecToolCallOutput;
use protocol::exec_output::StreamOutput;
use protocol::models::CommandExecutionNotificationKind;
use protocol::models::ResponseItem;
use protocol::protocol::EventMsg;
use protocol::protocol::ExecCommandNotifyOn;
use protocol::protocol::ExecCommandStatus;

#[test]
fn utf8_decoder_preserves_code_points_across_chunks() {
    let mut pending = Vec::new();
    let bytes = "终".as_bytes();

    assert_eq!(decode_utf8_incremental(&mut pending, &bytes[..1]), "");
    assert_eq!(decode_utf8_incremental(&mut pending, &bytes[1..2]), "");
    assert_eq!(decode_utf8_incremental(&mut pending, &bytes[2..]), "终");
    assert!(pending.is_empty());
}

#[test]
fn utf8_decoder_replaces_invalid_bytes_without_losing_following_text() {
    let mut pending = Vec::new();

    assert_eq!(
        decode_utf8_incremental(&mut pending, &[0xff, b'o', b'k']),
        "\u{fffd}ok",
    );
    assert!(pending.is_empty());
}

#[test]
fn output_notification_aggregator_combines_fast_chunks() {
    let mut aggregator = OutputNotificationAggregator::default();

    aggregator.push(1, "first".to_string());
    aggregator.push(2, "second".to_string());

    let item = aggregator
        .take_item("call-1")
        .expect("pending output should flush");
    let ResponseItem::CommandExecutionNotification {
        id,
        command_item_id,
        kind,
        message,
        output,
        exit_code,
        ..
    } = item
    else {
        panic!("expected output notification item");
    };
    assert_eq!(id, Some("call-1:notification:output:1-2".to_string()));
    assert_eq!(command_item_id, "call-1");
    assert_eq!(kind, CommandExecutionNotificationKind::Output);
    assert_eq!(message, "Command call-1 produced new output.");
    assert_eq!(output, Some("firstsecond".to_string()));
    assert_eq!(exit_code, None);
    assert!(
        aggregator.take_item("call-1").is_none(),
        "flush should clear pending output"
    );
}

#[test]
fn exit_notification_uses_attempt_scoped_display_identity() {
    let item = command_exit_notification_item(
        "raw-call-attempt-display",
        Some("done".to_string()),
        0,
        123,
    );
    let ResponseItem::CommandExecutionNotification {
        id,
        command_item_id,
        ..
    } = item
    else {
        panic!("expected exit notification item");
    };
    assert_eq!(
        id,
        Some("raw-call-attempt-display:notification:exit".to_string())
    );
    assert_eq!(command_item_id, "raw-call-attempt-display");
}

#[test]
fn exec_end_event_moves_streams_and_clones_only_aggregated_output() {
    let stdout = "s".repeat(1024 * 1024);
    let stderr = "e".repeat(1024 * 1024);
    let aggregated = "a".repeat(1024 * 1024);
    let stdout_ptr = stdout.as_ptr();
    let stderr_ptr = stderr.as_ptr();
    let aggregated_ptr = aggregated.as_ptr();
    let output = ExecToolCallOutput {
        exit_code: 7,
        stdout: StreamOutput::new(stdout),
        stderr: StreamOutput::new(stderr),
        aggregated_output: StreamOutput::new(aggregated),
        duration: Duration::from_millis(123),
        timed_out: false,
    };

    let EventMsg::ExecCommandEnd(event) = exec_end_event_for_unified_exec(
        "call-1".to_string(),
        "turn-1".to_string(),
        vec!["printf".to_string()],
        AbsolutePathBuf::try_from("/tmp").expect("absolute cwd"),
        Some("42".to_string()),
        output,
        50,
        ExecCommandNotifyOn::Exit,
        ExecCommandStatus::Failed,
        456,
    ) else {
        panic!("expected exec end event");
    };

    assert_eq!(event.stdout.as_ptr(), stdout_ptr);
    assert_eq!(event.stderr.as_ptr(), stderr_ptr);
    assert_eq!(event.formatted_output.as_ptr(), aggregated_ptr);
    assert_ne!(event.aggregated_output.as_ptr(), aggregated_ptr);
    assert_eq!(event.aggregated_output, event.formatted_output);
    assert_eq!(event.exit_code, 7);
    assert_eq!(event.duration, Duration::from_millis(123));
    assert_eq!(event.status, ExecCommandStatus::Failed);
}

#[test]
fn output_notification_flush_interval_default_matches_api_contract() {
    assert_eq!(
        DEFAULT_OUTPUT_NOTIFICATION_FLUSH_INTERVAL,
        Duration::from_millis(command_service_api::DEFAULT_OUTPUT_NOTIFICATION_INTERVAL_MS)
    );
}

#[test]
fn output_notification_aggregator_keeps_single_sequence_ids() {
    let mut aggregator = OutputNotificationAggregator::default();

    aggregator.push(7, "only".to_string());

    let item = aggregator
        .take_item("call-1")
        .expect("pending output should flush");
    let ResponseItem::CommandExecutionNotification { id, output, .. } = item else {
        panic!("expected output notification item");
    };
    assert_eq!(id, Some("call-1:notification:output:7".to_string()));
    assert_eq!(output, Some("only".to_string()));
}

#[test]
fn output_notification_aggregator_flushes_at_size_limit() {
    let mut aggregator = OutputNotificationAggregator::default();

    aggregator.push(1, "a".repeat(MAX_OUTPUT_NOTIFICATION_BYTES - 1));
    assert!(!aggregator.should_flush_for_size());
    aggregator.push(2, "b".to_string());

    assert!(aggregator.should_flush_for_size());
    let item = aggregator
        .take_item("call-1")
        .expect("size-capped output should flush");
    let ResponseItem::CommandExecutionNotification { id, output, .. } = item else {
        panic!("expected output notification item");
    };
    assert_eq!(id, Some("call-1:notification:output:1-2".to_string()));
    assert_eq!(
        output.as_deref().map(str::len),
        Some(MAX_OUTPUT_NOTIFICATION_BYTES)
    );
}

#[test]
fn output_notification_aggregator_bounds_oversized_flushes() {
    let mut aggregator = OutputNotificationAggregator::default();

    aggregator.push(1, "a".repeat(MAX_OUTPUT_NOTIFICATION_BYTES - 1));
    aggregator.push(2, "bcdef".to_string());

    let item = aggregator
        .take_item("call-1")
        .expect("oversized output should flush");
    let ResponseItem::CommandExecutionNotification { output, .. } = item else {
        panic!("expected output notification item");
    };
    let output = output.expect("output should be present");

    assert!(output.len() <= MAX_OUTPUT_NOTIFICATION_BYTES);
    assert!(output.starts_with('a'));
    assert!(output.ends_with("bcdef"));
}

#[test]
fn exit_notification_item_uses_terminal_fallback_exit_code() {
    let item =
        super::command_exit_notification_item("call-1", Some("finished".to_string()), -1, 1234);
    let ResponseItem::CommandExecutionNotification {
        kind,
        message,
        output,
        exit_code,
        ..
    } = item
    else {
        panic!("expected exit notification item");
    };

    assert_eq!(kind, CommandExecutionNotificationKind::Exit);
    assert_eq!(message, "Command call-1 has exited with code -1.");
    assert_eq!(output, Some("finished".to_string()));
    assert_eq!(exit_code, Some(-1));
}

#[tokio::test]
async fn output_notify_exit_uses_only_unnotified_residual_output() {
    let transcript = Arc::new(Mutex::new(HeadTailBuffer::new(10)));
    let exit_notification_output = Arc::new(Mutex::new(HeadTailBuffer::new(10)));
    {
        let mut guard = transcript.lock().await;
        guard.push_chunk(b"already-notified".to_vec());
        guard.push_chunk(b"residual".to_vec());
    }
    {
        let mut guard = exit_notification_output.lock().await;
        guard.push_chunk(b"residual".to_vec());
    }

    let output = super::resolve_exit_notification_output(
        &transcript,
        &exit_notification_output,
        CommandNotificationFilter::Output,
        None,
    )
    .await
    .expect("residual output should produce notification output");

    assert_eq!(output, "residual");
}

#[tokio::test]
async fn exit_notify_exit_uses_bounded_full_transcript() {
    let transcript = Arc::new(Mutex::new(HeadTailBuffer::new(10)));
    let exit_notification_output = Arc::new(Mutex::new(HeadTailBuffer::default()));
    {
        let mut guard = transcript.lock().await;
        guard.push_chunk(b"0123456789".to_vec());
        guard.push_chunk(b"abcdef".to_vec());
    }

    let output = super::resolve_exit_notification_output(
        &transcript,
        &exit_notification_output,
        CommandNotificationFilter::Exit,
        None,
    )
    .await
    .expect("non-empty transcript should produce notification output");

    assert_eq!(output.len(), 10);
    assert!(output.starts_with("01234"));
    assert!(output.ends_with("bcdef"));
}

#[tokio::test]
async fn exit_notification_output_is_bounded_for_large_transcript() {
    let transcript = Arc::new(Mutex::new(HeadTailBuffer::new(
        MAX_OUTPUT_NOTIFICATION_BYTES * 2,
    )));
    let exit_notification_output = Arc::new(Mutex::new(HeadTailBuffer::default()));
    {
        let mut guard = transcript.lock().await;
        guard.push_chunk("a".repeat(MAX_OUTPUT_NOTIFICATION_BYTES * 2).into_bytes());
        guard.push_chunk(b"tail-marker".to_vec());
    }

    let output = super::resolve_exit_notification_output(
        &transcript,
        &exit_notification_output,
        CommandNotificationFilter::Exit,
        None,
    )
    .await
    .expect("large transcript should produce bounded notification output");

    assert!(output.len() <= MAX_OUTPUT_NOTIFICATION_BYTES);
    assert!(output.ends_with("tail-marker"));
}

#[test]
fn command_notification_output_bounding_handles_multibyte_boundaries() {
    let output =
        super::bound_command_notification_output("é".repeat(MAX_OUTPUT_NOTIFICATION_BYTES));

    assert!(output.len() <= MAX_OUTPUT_NOTIFICATION_BYTES);
    assert!(!output.is_empty());
}

#[tokio::test]
async fn exit_notification_output_is_none_for_empty_transcript() {
    let transcript = Arc::new(Mutex::new(HeadTailBuffer::default()));
    let exit_notification_output = Arc::new(Mutex::new(HeadTailBuffer::default()));

    let output = super::resolve_exit_notification_output(
        &transcript,
        &exit_notification_output,
        CommandNotificationFilter::Exit,
        None,
    )
    .await;

    assert_eq!(output, None);
}

#[tokio::test]
async fn failed_exit_notification_output_includes_failure_message() {
    let transcript = Arc::new(Mutex::new(HeadTailBuffer::new(32)));
    let exit_notification_output = Arc::new(Mutex::new(HeadTailBuffer::default()));
    {
        let mut guard = transcript.lock().await;
        guard.push_chunk(b"stdout before failure".to_vec());
    }

    let output = super::resolve_exit_notification_output(
        &transcript,
        &exit_notification_output,
        CommandNotificationFilter::Exit,
        Some("spawn failed"),
    )
    .await
    .expect("failure message should produce notification output");

    assert_eq!(output, "stdout before failure\nspawn failed");
}

#[tokio::test]
async fn failed_exit_notification_output_uses_failure_message_when_stdout_is_empty() {
    let transcript = Arc::new(Mutex::new(HeadTailBuffer::default()));
    let exit_notification_output = Arc::new(Mutex::new(HeadTailBuffer::default()));

    let output = super::resolve_exit_notification_output(
        &transcript,
        &exit_notification_output,
        CommandNotificationFilter::Exit,
        Some("spawn failed"),
    )
    .await
    .expect("failure message should produce notification output");

    assert_eq!(output, "spawn failed");
}

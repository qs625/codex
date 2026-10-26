use super::UnifiedExecProcessManager;
use super::RUNNING_COMMAND_CONTEXT_OUTPUT_TAIL_CHARS;
use super::latest_output_tail_from_bytes;
use super::take_last_chars;

#[test]
fn running_command_context_tail_keeps_latest_text() {
    assert_eq!(take_last_chars("abcdef", 3), "def");
    assert_eq!(take_last_chars("abcdef", 20), "abcdef");
}

#[test]
fn running_command_context_tail_reports_its_own_crop() {
    let output = "x"
        .repeat(RUNNING_COMMAND_CONTEXT_OUTPUT_TAIL_CHARS + 1)
        .into_bytes();
    let (tail, truncated) = latest_output_tail_from_bytes(&output);
    assert!(truncated);
    assert_eq!(
        tail.expect("tail").chars().count(),
        RUNNING_COMMAND_CONTEXT_OUTPUT_TAIL_CHARS
    );
}

#[tokio::test]
async fn unit_test_build_allocates_deterministic_process_ids() {
    let manager = UnifiedExecProcessManager::default();

    assert_eq!(manager.allocate_process_id().await, 1000);
    assert_eq!(manager.allocate_process_id().await, 1001);
}

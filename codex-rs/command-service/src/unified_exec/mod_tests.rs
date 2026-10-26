use super::UnifiedExecProcessManager;
use super::take_last_chars;

#[test]
fn running_command_context_tail_keeps_latest_text() {
    assert_eq!(take_last_chars("abcdef", 3), "def");
    assert_eq!(take_last_chars("abcdef", 20), "abcdef");
}

#[tokio::test]
async fn unit_test_build_allocates_deterministic_process_ids() {
    let manager = UnifiedExecProcessManager::default();

    assert_eq!(manager.allocate_process_id().await, 1000);
    assert_eq!(manager.allocate_process_id().await, 1001);
}

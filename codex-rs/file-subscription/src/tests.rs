use std::sync::Arc;

use crate::runtime::UnavailableFileSubscriptionThreadRuntime;
use extension_api::ExtensionRegistryBuilder;
use file_watcher::FileWatcher;

fn unavailable_runtime() -> Arc<UnavailableFileSubscriptionThreadRuntime> {
    Arc::new(UnavailableFileSubscriptionThreadRuntime)
}

#[test]
fn install_registers_lifecycle_only_after_schedule_moved_to_client() {
    let mut builder = ExtensionRegistryBuilder::<()>::new();
    crate::install(
        &mut builder,
        Arc::new(FileWatcher::noop()),
        unavailable_runtime(),
        None,
    );
    let registry = builder.build();
    assert_eq!(registry.thread_lifecycle_contributors().len(), 1);
    assert!(registry.tool_contributors().is_empty());
}

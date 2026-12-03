use std::sync::Arc;

use crate::extension::FsSubscriptionExtension;
use crate::extension::ThreadSubscriptionState;
use crate::registry::FsSubscriptionRegistry;
use crate::runtime::UnavailableFileSubscriptionThreadRuntime;
use extension_api::ExtensionData;
use extension_api::ToolContributor;
use file_watcher::FileWatcher;

fn make_thread_store(registry: Arc<FsSubscriptionRegistry>) -> ExtensionData {
    let thread_store = ExtensionData::new("thread");
    thread_store.insert(ThreadSubscriptionState {
        thread_id: protocol::ThreadId::new(),
        registry,
    });
    thread_store
}

fn unavailable_runtime() -> Arc<UnavailableFileSubscriptionThreadRuntime> {
    Arc::new(UnavailableFileSubscriptionThreadRuntime)
}

#[test]
fn extension_contributes_no_model_tools_after_schedule_moved_to_client() {
    let extension =
        FsSubscriptionExtension::new(Arc::new(FileWatcher::noop()), unavailable_runtime(), None);
    let registry = Arc::new(FsSubscriptionRegistry::new(
        Arc::new(FileWatcher::noop()),
        unavailable_runtime(),
        None,
    ));
    let thread_store = make_thread_store(registry);

    let tool_names = extension
        .tools(&ExtensionData::new("session"), &thread_store)
        .into_iter()
        .map(|tool| tool.tool_name().to_string())
        .collect::<Vec<_>>();

    assert!(tool_names.is_empty());
}

#[test]
fn old_process_exit_tools_are_not_contributed() {
    let extension =
        FsSubscriptionExtension::new(Arc::new(FileWatcher::noop()), unavailable_runtime(), None);
    let registry = Arc::new(FsSubscriptionRegistry::new(
        Arc::new(FileWatcher::noop()),
        unavailable_runtime(),
        None,
    ));
    let session_store = ExtensionData::new("session");
    let thread_store = make_thread_store(registry);

    let tool_names = extension
        .tools(&session_store, &thread_store)
        .into_iter()
        .map(|tool| tool.tool_name().to_string())
        .collect::<Vec<_>>();

    assert!(tool_names.is_empty());
}

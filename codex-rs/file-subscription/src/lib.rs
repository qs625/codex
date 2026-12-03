mod event_command_stdin;
mod extension;
mod registry;
mod runtime;
#[cfg(test)]
mod tests;
mod tools;

use std::sync::Arc;

use extension_api::ExtensionRegistryBuilder;
use file_watcher::FileWatcher;
use protocol::ThreadId;

pub use extension::FsSubscriptionExtension;
pub use extension::active_subscriptions_from_thread_store;
pub use runtime::FileSubscriptionThreadRuntime;
pub use runtime::SubscriptionRuntimeFuture;

pub trait SubscriptionActivityObserver: Send + Sync {
    fn active_subscription_count_changed(&self, thread_id: ThreadId, active_count: usize);
}

/// Installs the event subscription extension into the extension registry.
///
/// The extension no longer exposes any model-facing tool: schedule moved to the
/// client-owned `morpheus_browser` MCP server. File and event-command
/// subscriptions still run through this extension's registry lifecycle, and
/// when a subscribed event fires the runtime injects a new user turn into the
/// owning thread so the model can observe and respond to the change.
pub fn install<C>(
    registry: &mut ExtensionRegistryBuilder<C>,
    file_watcher: Arc<FileWatcher>,
    thread_runtime: Arc<dyn FileSubscriptionThreadRuntime>,
    activity_observer: Option<Arc<dyn SubscriptionActivityObserver>>,
) {
    let extension = Arc::new(FsSubscriptionExtension::new(
        file_watcher,
        thread_runtime,
        activity_observer,
    ));
    registry.thread_lifecycle_contributor(extension.clone());
    registry.tool_contributor(extension);
}

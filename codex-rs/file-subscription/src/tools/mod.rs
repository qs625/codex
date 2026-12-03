use std::sync::Arc;

use extension_api::ExtensionToolExecutor;
use protocol::ThreadId;

use crate::registry::FsSubscriptionRegistry;

/// Tools contributed by the event-subscription extension.
///
/// Schedule moved to the client-owned `morpheus_browser` MCP server, so this
/// extension no longer exposes any model-facing tool. File and event-command
/// subscriptions still run through the registry lifecycle, but their tools are
/// not registered here.
pub(crate) fn subscription_tools(
    _thread_id: ThreadId,
    _registry: Arc<FsSubscriptionRegistry>,
) -> Vec<Arc<dyn ExtensionToolExecutor>> {
    Vec::new()
}

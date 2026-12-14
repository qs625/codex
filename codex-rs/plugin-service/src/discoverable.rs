use std::collections::HashSet;

use plugin_service_api::PluginRuntime;
use plugin_service_api::PluginsConfigInput;
use tool_service_api::DiscoverablePluginInfo;

pub async fn list_tool_suggest_discoverable_plugins(
    plugin_runtime: &dyn PluginRuntime,
    plugins_input: &PluginsConfigInput,
    configured_plugin_ids: &HashSet<String>,
    disabled_plugin_ids: &HashSet<String>,
) -> anyhow::Result<Vec<DiscoverablePluginInfo>> {
    if !plugins_input.plugins_enabled {
        return Ok(Vec::new());
    }

    plugin_runtime
        .list_tool_suggest_discoverable_plugins(
            plugins_input,
            configured_plugin_ids,
            disabled_plugin_ids,
        )
        .await
        .map_err(anyhow::Error::msg)
}

#[cfg(test)]
#[path = "discoverable_tests.rs"]
mod tests;

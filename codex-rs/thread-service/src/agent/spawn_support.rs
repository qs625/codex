use crate::config::Config;
use crate::config::ConfigBuilder;
use crate::config::ConfigOverrides;
use config_service::LocalConfigLayerLoader;
use tool_service_api::FunctionCallError;

/// Reloads cwd-scoped config layers for a thread whose cwd changed on resume.
pub(crate) async fn reload_spawn_cwd_config(config: &Config) -> Result<Config, FunctionCallError> {
    let refreshed_config = ConfigBuilder::default()
        .codex_home(config.codex_home.to_path_buf())
        .harness_overrides(ConfigOverrides {
            cwd: Some(config.cwd.to_path_buf()),
            ..Default::default()
        })
        .config_layer_loader(std::sync::Arc::new(LocalConfigLayerLoader::default()))
        .build()
        .await
        .map_err(|err| {
            FunctionCallError::RespondToModel(format!(
                "failed to reload config for child cwd: {err}"
            ))
        })?;
    config
        .rebuild_preserving_session_layers(&refreshed_config)
        .await
        .map_err(|err| {
            FunctionCallError::RespondToModel(format!(
                "failed to rebase config for child cwd: {err}"
            ))
        })
}

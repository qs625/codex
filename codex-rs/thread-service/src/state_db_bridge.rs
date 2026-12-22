use utils_absolute_path::normalize_for_path_comparison;
use state_api::SharedStateDbRuntime;
use state_api::StateDbRuntime;
use state_api::ThreadMetadata;
use tracing::warn;

#[cfg(test)]
use crate::config::Config;

pub type StateDbHandle = SharedStateDbRuntime;

#[cfg(test)]
pub async fn init_state_db(config: &Config) -> Option<StateDbHandle> {
    match state::StateRuntime::init(config.sqlite_home.clone(), config.model_provider_id.clone())
        .await
    {
        Ok(runtime) => {
            let runtime: StateDbHandle = runtime;
            Some(runtime)
        }
        Err(err) => {
            warn!("state db init failed during test setup: {err}");
            None
        }
    }
}

pub async fn insert_thread_metadata_if_absent<T>(
    context: &T,
    mut metadata: ThreadMetadata,
    stage: &str,
) -> anyhow::Result<bool>
where
    T: StateDbRuntime + ?Sized,
{
    metadata.cwd =
        normalize_for_path_comparison(&metadata.cwd).unwrap_or_else(|_| metadata.cwd.clone());
    let thread_id = metadata.id;
    context
        .insert_thread_if_absent(metadata)
        .await
        .map_err(|err| {
            warn!("state db insert_thread_if_absent failed during {stage} for {thread_id}: {err}");
            err
        })
}

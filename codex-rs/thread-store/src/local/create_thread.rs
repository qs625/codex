use super::LocalThreadStore;
use super::helpers::local_thread_cwd;
use super::helpers::rollout_config_for_metadata;
use crate::CreateThreadParams;
use crate::ThreadStoreError;
use crate::ThreadStoreResult;
use rollout::RolloutRecorder;
use rollout::RolloutRecorderParams;

pub(super) async fn create_thread(
    store: &LocalThreadStore,
    params: CreateThreadParams,
) -> ThreadStoreResult<RolloutRecorder> {
    let cwd = local_thread_cwd(params.metadata.cwd.clone())?;
    let config = rollout_config_for_metadata(store, &params.metadata, cwd);
    let recorder = RolloutRecorder::new(
        &config,
        RolloutRecorderParams::new(
            params.thread_id,
            params.forked_from_id,
            params.source,
            params.thread_source,
            params.metadata.root_thread_mode,
            params.metadata.root_agent_role,
            params.metadata.root_agent_path,
            params.base_instructions,
            params.dynamic_tools,
        ),
    )
    .await
    .map_err(|err| ThreadStoreError::Internal {
        message: format!("failed to initialize local thread recorder: {err}"),
    })?;

    Ok(recorder)
}

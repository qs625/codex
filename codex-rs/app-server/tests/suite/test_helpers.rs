//! Shared runtime helpers for the app-server integration suite.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use app_test_support::McpProcess;
use pretty_assertions::assert_eq;
use state::StateRuntime;

pub(super) async fn init_mcp(codex_home: &Path, timeout: Duration) -> Result<McpProcess> {
    let mut mcp = McpProcess::new(codex_home).await?;
    tokio::time::timeout(timeout, mcp.initialize()).await??;
    Ok(mcp)
}

pub(super) async fn init_state_db(codex_home: &Path) -> Result<Arc<StateRuntime>> {
    let state_db = StateRuntime::init(codex_home.to_path_buf(), "mock_provider".into()).await?;
    state_db
        .mark_backfill_complete(/*last_watermark*/ None)
        .await?;
    Ok(state_db)
}

pub(super) fn assert_paths_match_on_disk(actual: &Path, expected: &Path) -> std::io::Result<()> {
    let actual = actual.canonicalize()?;
    let expected = expected.canonicalize()?;
    assert_eq!(actual, expected);
    Ok(())
}

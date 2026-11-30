use crate::config_manager::ConfigManager;
use codex_config_types::McpServerConfig;
use futures::StreamExt;
use futures::future::BoxFuture;
use futures::stream;
use protocol::ThreadId;
use protocol::error::CodexErr;
use protocol::protocol::McpServerRefreshConfig;
use protocol::protocol::Op;
use std::collections::HashMap;
use std::io;
use thread_service::ThreadService;
use thread_service::config::Config;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadConfigRefreshSnapshot;
use thread_service_api::LiveThreadInspectionRuntime;
use tracing::warn;

const MCP_REFRESH_PLANNING_CONCURRENCY: usize = 8;

/// Runtime capability needed to plan and queue MCP refreshes for live threads.
///
/// Implementations own MCP server planning. Live thread inspection and command
/// submission are supplied by the provider-neutral runtime surfaces.
pub(crate) trait McpRefreshRuntime: Send + Sync {
    fn configured_mcp_servers<'a>(
        &'a self,
        config: &'a Config,
    ) -> BoxFuture<'a, HashMap<String, McpServerConfig>>;
}

impl McpRefreshRuntime for ThreadService {
    fn configured_mcp_servers<'a>(
        &'a self,
        config: &'a Config,
    ) -> BoxFuture<'a, HashMap<String, McpServerConfig>> {
        Box::pin(async move {
            self.mcp_service()
                .configured_servers(self.plugin_runtime().as_ref(), config)
                .await
        })
    }
}

struct McpRefreshQueueItem {
    thread_id: ThreadId,
    config: McpServerRefreshConfig,
}

struct McpRefreshSnapshotGroup {
    snapshot: LiveThreadConfigRefreshSnapshot,
    threads: Vec<(usize, ThreadId)>,
}

enum McpRefreshPlanningFailureKind {
    Snapshot,
    Config,
}

struct McpRefreshPlanningFailure {
    thread_id: ThreadId,
    kind: McpRefreshPlanningFailureKind,
    error: io::Error,
}

pub(crate) async fn queue_strict_refresh<R>(
    runtime: &R,
    config_manager: &ConfigManager,
) -> io::Result<()>
where
    R: McpRefreshRuntime + LiveThreadInspectionRuntime + LiveThreadCommandRuntime + ?Sized,
{
    config_manager
        .load_latest_config(/*fallback_cwd*/ None)
        .await?;
    let refresh_plan = plan_refreshes(
        runtime,
        config_manager,
        runtime.list_live_thread_ids().await,
    )
    .await;
    let mut queue_items = Vec::with_capacity(refresh_plan.len());
    for result in refresh_plan {
        match result {
            Ok(item) => queue_items.push(item),
            Err(failure) => return Err(failure.error),
        }
    }
    for item in queue_items {
        queue_refresh_item(runtime, item).await?;
    }
    Ok(())
}

pub(crate) async fn queue_best_effort_refresh<R>(runtime: &R, config_manager: &ConfigManager)
where
    R: McpRefreshRuntime + LiveThreadInspectionRuntime + LiveThreadCommandRuntime + ?Sized,
{
    let refresh_plan = plan_refreshes(
        runtime,
        config_manager,
        runtime.list_live_thread_ids().await,
    )
    .await;
    for result in refresh_plan {
        match result {
            Ok(item) => {
                if let Err(err) = queue_refresh_item(runtime, item).await {
                    warn!("{err}");
                }
            }
            Err(McpRefreshPlanningFailure {
                thread_id,
                kind: McpRefreshPlanningFailureKind::Snapshot,
                error,
            }) => {
                warn!("failed to load thread {thread_id} for MCP refresh: {error}");
            }
            Err(McpRefreshPlanningFailure {
                thread_id,
                kind: McpRefreshPlanningFailureKind::Config,
                error,
            }) => {
                warn!("failed to build MCP refresh config for thread {thread_id}: {error}");
            }
        }
    }
}

/// Re-arm MCP servers for every live thread after the account credentials
/// changed (sign-in / token refresh).
///
/// A thread whose MCP child failed at startup (`Auth required`) otherwise keeps
/// that failure forever: the child is cached and every later caller replays the
/// same error. Queueing a refresh rebuilds the connection manager with the
/// freshly reloaded auth, so the next turn re-attempts the server (e.g.
/// `codex_apps`) instead of staying permanently unavailable. This reuses the
/// existing refresh path, so it stays a single owner (the live session) of the
/// child lifecycle and never spawns children from the client.
pub(crate) async fn queue_auth_recovery_refresh<R>(
    runtime: &R,
    config_manager: &ConfigManager,
) where
    R: McpRefreshRuntime + LiveThreadInspectionRuntime + LiveThreadCommandRuntime + ?Sized,
{
    queue_best_effort_refresh(runtime, config_manager).await;
}

async fn plan_refreshes<R>(
    runtime: &R,
    config_manager: &ConfigManager,
    thread_ids: Vec<ThreadId>,
) -> Vec<Result<McpRefreshQueueItem, McpRefreshPlanningFailure>>
where
    R: McpRefreshRuntime + LiveThreadInspectionRuntime + ?Sized,
{
    // Snapshot reads remain per thread because they are live runtime facts.
    let snapshots = stream::iter(thread_ids.into_iter().map(|thread_id| async move {
        (
            thread_id,
            live_thread_config_refresh_snapshot(runtime, thread_id).await,
        )
    }))
    .buffered(MCP_REFRESH_PLANNING_CONCURRENCY)
    .collect::<Vec<_>>()
    .await;

    let mut results = std::iter::repeat_with(|| None)
        .take(snapshots.len())
        .collect::<Vec<_>>();
    // Config rebuild and MCP planning depend only on the typed snapshot, so equal snapshots can
    // share one per-call plan while retaining their original thread positions.
    let mut groups: Vec<McpRefreshSnapshotGroup> = Vec::new();
    for (index, (thread_id, snapshot)) in snapshots.into_iter().enumerate() {
        match snapshot {
            Ok(snapshot) => {
                if let Some(group) = groups.iter_mut().find(|group| group.snapshot == snapshot) {
                    group.threads.push((index, thread_id));
                } else {
                    groups.push(McpRefreshSnapshotGroup {
                        snapshot,
                        threads: vec![(index, thread_id)],
                    });
                }
            }
            Err(error) => {
                results[index] = Some(Err(McpRefreshPlanningFailure {
                    thread_id,
                    kind: McpRefreshPlanningFailureKind::Snapshot,
                    error,
                }));
            }
        }
    }

    let planned_groups = stream::iter(groups.into_iter().map(|group| async move {
        let config = build_refresh_config(runtime, config_manager, &group.snapshot).await;
        (group.threads, config)
    }))
    .buffered(MCP_REFRESH_PLANNING_CONCURRENCY)
    .collect::<Vec<_>>()
    .await;
    for (threads, config) in planned_groups {
        match config {
            Ok(config) => {
                let ((last_index, last_thread_id), preceding_threads) = threads
                    .split_last()
                    .expect("every MCP refresh group should contain at least one thread");
                for &(index, thread_id) in preceding_threads {
                    results[index] = Some(Ok(McpRefreshQueueItem {
                        thread_id,
                        config: config.clone(),
                    }));
                }
                results[*last_index] = Some(Ok(McpRefreshQueueItem {
                    thread_id: *last_thread_id,
                    config,
                }));
            }
            Err(error) => {
                let error_kind = error.kind();
                let error_message = error.to_string();
                let mut threads = threads.into_iter();
                if let Some((index, thread_id)) = threads.next() {
                    results[index] = Some(Err(McpRefreshPlanningFailure {
                        thread_id,
                        kind: McpRefreshPlanningFailureKind::Config,
                        error,
                    }));
                }
                for (index, thread_id) in threads {
                    results[index] = Some(Err(McpRefreshPlanningFailure {
                        thread_id,
                        kind: McpRefreshPlanningFailureKind::Config,
                        error: io::Error::new(error_kind, error_message.clone()),
                    }));
                }
            }
        }
    }

    results
        .into_iter()
        .map(|result| result.expect("every MCP refresh input should produce a plan result"))
        .collect()
}

async fn live_thread_config_refresh_snapshot(
    runtime: &(impl LiveThreadInspectionRuntime + ?Sized),
    thread_id: ThreadId,
) -> io::Result<LiveThreadConfigRefreshSnapshot> {
    runtime
        .live_thread_config_refresh_snapshot(thread_id)
        .await
        .map_err(|err| io::Error::other(format!("failed to load thread {thread_id}: {err}")))
}

async fn build_refresh_config(
    runtime: &(impl McpRefreshRuntime + ?Sized),
    config_manager: &ConfigManager,
    refresh_snapshot: &LiveThreadConfigRefreshSnapshot,
) -> io::Result<McpServerRefreshConfig> {
    let config = config_manager
        .load_latest_config_for_thread_refresh_snapshot(refresh_snapshot)
        .await?;
    let mcp_servers = runtime.configured_mcp_servers(&config).await;
    Ok(McpServerRefreshConfig {
        mcp_servers: serde_json::to_value(mcp_servers).map_err(io::Error::other)?,
        mcp_oauth_credentials_store_mode: serde_json::to_value(
            config.mcp_oauth_credentials_store_mode,
        )
        .map_err(io::Error::other)?,
    })
}

async fn queue_refresh_item(
    runtime: &(impl LiveThreadCommandRuntime + ?Sized),
    item: McpRefreshQueueItem,
) -> io::Result<()> {
    queue_refresh(runtime, item.thread_id, item.config).await
}

async fn queue_refresh(
    runtime: &(impl LiveThreadCommandRuntime + ?Sized),
    thread_id: ThreadId,
    config: McpServerRefreshConfig,
) -> io::Result<()> {
    match runtime
        .submit_live_thread_op(thread_id, Op::RefreshMcpServers { config })
        .await
    {
        Ok(_) | Err(CodexErr::ThreadNotFound(_)) => Ok(()),
        Err(err) => Err(io::Error::other(format!(
            "failed to queue MCP refresh for thread {thread_id}: {err}"
        ))),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::extensions::FileSubscriptionThreadHost;
    use crate::extensions::thread_extensions;
    use codex_arg0::Arg0DispatchPaths;
    use codex_exec_server::EnvironmentManager;
    use codex_file_watcher::FileWatcher;
    use codex_login::AuthManager;
    use codex_login::CodexAuth;
    use codex_utils_absolute_path::AbsolutePathBuf;
    use config_service::CloudRequirementsLoader;
    use config_service::LoaderOverrides;
    use config_service::ThreadConfigContext;
    use config_service::ThreadConfigLoadError;
    use config_service::ThreadConfigLoadErrorCode;
    use config_service::ThreadConfigLoader;
    use config_service::ThreadConfigSource;
    use pretty_assertions::assert_eq;
    use protocol::error::Result as CodexResult;
    use protocol::protocol::SessionSource;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::Weak;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use tempfile::TempDir;
    use thread_service::config::ConfigOverrides;
    use tokio::time::Duration;

    #[tokio::test]
    async fn strict_refresh_reports_thread_planning_failures() -> anyhow::Result<()> {
        let (_temp_dir, thread_service, config_manager, _loader) = refresh_test_state().await?;

        let err = queue_strict_refresh(thread_service.as_ref(), &config_manager)
            .await
            .expect_err("strict refresh should fail");

        assert_eq!(err.to_string(), "failed to load refresh config");
        Ok(())
    }

    #[tokio::test]
    async fn best_effort_refresh_attempts_every_loaded_thread() -> anyhow::Result<()> {
        let (_temp_dir, thread_service, config_manager, loader) = refresh_test_state().await?;

        queue_best_effort_refresh(thread_service.as_ref(), &config_manager).await;

        assert_eq!(loader.good_loads.load(Ordering::Relaxed), 1);
        assert_eq!(loader.bad_loads.load(Ordering::Relaxed), 1);
        Ok(())
    }

    #[tokio::test]
    async fn strict_refresh_skips_threads_that_cannot_accept_refresh_op() -> anyhow::Result<()> {
        let temp_dir = TempDir::new()?;
        let refresh_cwd = temp_dir.path().join("refresh");
        let unused_bad_cwd = temp_dir.path().join("bad");
        std::fs::create_dir_all(&refresh_cwd)?;
        std::fs::create_dir_all(&unused_bad_cwd)?;
        let loader = Arc::new(CountingThreadConfigLoader {
            good_cwd: AbsolutePathBuf::try_from(refresh_cwd.clone())?,
            bad_cwd: AbsolutePathBuf::try_from(unused_bad_cwd)?,
            good_loads: AtomicUsize::new(0),
            bad_loads: AtomicUsize::new(0),
        });
        let config_manager = ConfigManager::new(
            temp_dir.path().to_path_buf(),
            Vec::new(),
            LoaderOverrides::without_managed_config_for_tests(),
            /*strict_config*/ false,
            CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            loader.clone(),
        );
        let native_thread_id = ThreadId::new();
        let external_thread_id = ThreadId::new();
        let refresh_snapshot = LiveThreadConfigRefreshSnapshot {
            cwd: AbsolutePathBuf::try_from(refresh_cwd)?,
            session_layers: Vec::new(),
        };
        let runtime = FakeRefreshRuntime {
            live_thread_ids: vec![native_thread_id, external_thread_id],
            refresh_snapshots: HashMap::from([
                (native_thread_id, refresh_snapshot.clone()),
                (external_thread_id, refresh_snapshot),
            ]),
            rejected_thread_id: external_thread_id,
            submitted_refreshes: Mutex::new(Vec::new()),
            snapshot_reads: AtomicUsize::new(0),
            planning_calls: AtomicUsize::new(0),
        };

        queue_strict_refresh(&runtime, &config_manager).await?;

        assert_eq!(runtime.snapshot_reads.load(Ordering::Relaxed), 2);
        assert_eq!(loader.good_loads.load(Ordering::Relaxed), 1);
        assert_eq!(runtime.planning_calls.load(Ordering::Relaxed), 1);
        assert_eq!(runtime.submitted_thread_ids(), vec![native_thread_id]);
        Ok(())
    }

    #[tokio::test]
    async fn strict_refresh_plans_all_threads_before_queueing_any_refresh() -> anyhow::Result<()> {
        let temp_dir = TempDir::new()?;
        let good_cwd = temp_dir.path().join("good");
        let bad_cwd = temp_dir.path().join("bad");
        std::fs::create_dir_all(&good_cwd)?;
        std::fs::create_dir_all(&bad_cwd)?;
        let loader = Arc::new(CountingThreadConfigLoader {
            good_cwd: AbsolutePathBuf::try_from(good_cwd.clone())?,
            bad_cwd: AbsolutePathBuf::try_from(bad_cwd.clone())?,
            good_loads: AtomicUsize::new(0),
            bad_loads: AtomicUsize::new(0),
        });
        let config_manager = ConfigManager::new(
            temp_dir.path().to_path_buf(),
            Vec::new(),
            LoaderOverrides::without_managed_config_for_tests(),
            /*strict_config*/ false,
            CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            loader,
        );
        let good_thread_id = ThreadId::new();
        let bad_thread_id = ThreadId::new();
        let runtime = FakeRefreshRuntime {
            live_thread_ids: vec![good_thread_id, bad_thread_id],
            refresh_snapshots: HashMap::from([
                (
                    good_thread_id,
                    LiveThreadConfigRefreshSnapshot {
                        cwd: AbsolutePathBuf::try_from(good_cwd)?,
                        session_layers: Vec::new(),
                    },
                ),
                (
                    bad_thread_id,
                    LiveThreadConfigRefreshSnapshot {
                        cwd: AbsolutePathBuf::try_from(bad_cwd)?,
                        session_layers: Vec::new(),
                    },
                ),
            ]),
            rejected_thread_id: ThreadId::new(),
            submitted_refreshes: Mutex::new(Vec::new()),
            snapshot_reads: AtomicUsize::new(0),
            planning_calls: AtomicUsize::new(0),
        };

        let err = queue_strict_refresh(&runtime, &config_manager)
            .await
            .expect_err("strict refresh should fail before queueing");

        assert_eq!(err.to_string(), "failed to load refresh config");
        assert_eq!(runtime.submitted_thread_ids(), Vec::<ThreadId>::new());
        Ok(())
    }

    #[tokio::test]
    async fn refresh_planning_is_bounded_concurrent_and_submission_stays_ordered()
    -> anyhow::Result<()> {
        const THREAD_COUNT: usize = 100;
        const LOAD_DELAY: Duration = Duration::from_millis(5);

        let temp_dir = TempDir::new()?;
        let loader = Arc::new(DelayedThreadConfigLoader {
            delay: LOAD_DELAY,
            current_loads: AtomicUsize::new(0),
            max_loads: AtomicUsize::new(0),
            total_loads: AtomicUsize::new(0),
        });
        let config_manager = ConfigManager::new(
            temp_dir.path().to_path_buf(),
            Vec::new(),
            LoaderOverrides::without_managed_config_for_tests(),
            /*strict_config*/ false,
            CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            loader.clone(),
        );
        let thread_ids = (0..THREAD_COUNT)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        let refresh_snapshots = thread_ids
            .iter()
            .copied()
            .enumerate()
            .map(|(index, thread_id)| {
                let refresh_cwd = temp_dir.path().join(format!("refresh-{index}"));
                std::fs::create_dir_all(&refresh_cwd)?;
                Ok((
                    thread_id,
                    LiveThreadConfigRefreshSnapshot {
                        cwd: AbsolutePathBuf::try_from(refresh_cwd)?,
                        session_layers: Vec::new(),
                    },
                ))
            })
            .collect::<anyhow::Result<HashMap<_, _>>>()?;
        let runtime = FakeRefreshRuntime {
            live_thread_ids: thread_ids.clone(),
            refresh_snapshots,
            rejected_thread_id: ThreadId::new(),
            submitted_refreshes: Mutex::new(Vec::new()),
            snapshot_reads: AtomicUsize::new(0),
            planning_calls: AtomicUsize::new(0),
        };

        queue_strict_refresh(&runtime, &config_manager).await?;

        assert_eq!(runtime.submitted_thread_ids(), thread_ids);
        assert_eq!(runtime.snapshot_reads.load(Ordering::SeqCst), THREAD_COUNT);
        assert_eq!(loader.total_loads.load(Ordering::SeqCst), THREAD_COUNT + 1);
        assert_eq!(runtime.planning_calls.load(Ordering::SeqCst), THREAD_COUNT);
        assert!(loader.max_loads.load(Ordering::SeqCst) > 1);
        assert!(loader.max_loads.load(Ordering::SeqCst) <= MCP_REFRESH_PLANNING_CONCURRENCY);
        Ok(())
    }

    #[tokio::test]
    async fn strict_refresh_handles_empty_and_single_thread_inputs() -> anyhow::Result<()> {
        let temp_dir = TempDir::new()?;
        let refresh_cwd = temp_dir.path().join("refresh");
        std::fs::create_dir_all(&refresh_cwd)?;
        let loader = Arc::new(CountingThreadConfigLoader {
            good_cwd: AbsolutePathBuf::try_from(refresh_cwd.clone())?,
            bad_cwd: AbsolutePathBuf::try_from(temp_dir.path().join("unused"))?,
            good_loads: AtomicUsize::new(0),
            bad_loads: AtomicUsize::new(0),
        });
        let config_manager = ConfigManager::new(
            temp_dir.path().to_path_buf(),
            Vec::new(),
            LoaderOverrides::without_managed_config_for_tests(),
            /*strict_config*/ false,
            CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            loader,
        );
        let mut runtime = FakeRefreshRuntime {
            live_thread_ids: Vec::new(),
            refresh_snapshots: HashMap::new(),
            rejected_thread_id: ThreadId::new(),
            submitted_refreshes: Mutex::new(Vec::new()),
            snapshot_reads: AtomicUsize::new(0),
            planning_calls: AtomicUsize::new(0),
        };

        queue_strict_refresh(&runtime, &config_manager).await?;
        assert!(runtime.submitted_thread_ids().is_empty());

        let thread_id = ThreadId::new();
        runtime.live_thread_ids.push(thread_id);
        runtime.refresh_snapshots.insert(
            thread_id,
            LiveThreadConfigRefreshSnapshot {
                cwd: AbsolutePathBuf::try_from(refresh_cwd)?,
                session_layers: Vec::new(),
            },
        );
        queue_strict_refresh(&runtime, &config_manager).await?;
        assert_eq!(runtime.submitted_thread_ids(), vec![thread_id]);
        Ok(())
    }

    #[tokio::test]
    async fn refresh_failures_preserve_input_order_and_best_effort_submission_order()
    -> anyhow::Result<()> {
        let temp_dir = TempDir::new()?;
        let good_cwd = temp_dir.path().join("good");
        let bad_cwd = temp_dir.path().join("bad");
        std::fs::create_dir_all(&good_cwd)?;
        std::fs::create_dir_all(&bad_cwd)?;
        let loader = Arc::new(CountingThreadConfigLoader {
            good_cwd: AbsolutePathBuf::try_from(good_cwd.clone())?,
            bad_cwd: AbsolutePathBuf::try_from(bad_cwd.clone())?,
            good_loads: AtomicUsize::new(0),
            bad_loads: AtomicUsize::new(0),
        });
        let config_manager = ConfigManager::new(
            temp_dir.path().to_path_buf(),
            Vec::new(),
            LoaderOverrides::without_managed_config_for_tests(),
            /*strict_config*/ false,
            CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            loader.clone(),
        );
        let missing_thread_id = ThreadId::new();
        let first_good_thread_id = ThreadId::new();
        let first_bad_thread_id = ThreadId::new();
        let second_bad_thread_id = ThreadId::new();
        let second_good_thread_id = ThreadId::new();
        let good_snapshot = LiveThreadConfigRefreshSnapshot {
            cwd: AbsolutePathBuf::try_from(good_cwd)?,
            session_layers: Vec::new(),
        };
        let bad_snapshot = LiveThreadConfigRefreshSnapshot {
            cwd: AbsolutePathBuf::try_from(bad_cwd)?,
            session_layers: Vec::new(),
        };
        let runtime = FakeRefreshRuntime {
            live_thread_ids: vec![
                missing_thread_id,
                first_good_thread_id,
                first_bad_thread_id,
                second_bad_thread_id,
                second_good_thread_id,
            ],
            refresh_snapshots: HashMap::from([
                (first_good_thread_id, good_snapshot.clone()),
                (first_bad_thread_id, bad_snapshot.clone()),
                (second_bad_thread_id, bad_snapshot),
                (second_good_thread_id, good_snapshot),
            ]),
            rejected_thread_id: ThreadId::new(),
            submitted_refreshes: Mutex::new(Vec::new()),
            snapshot_reads: AtomicUsize::new(0),
            planning_calls: AtomicUsize::new(0),
        };

        queue_best_effort_refresh(&runtime, &config_manager).await;

        assert_eq!(runtime.snapshot_reads.load(Ordering::Relaxed), 5);
        assert_eq!(loader.good_loads.load(Ordering::Relaxed), 1);
        assert_eq!(loader.bad_loads.load(Ordering::Relaxed), 1);
        assert_eq!(runtime.planning_calls.load(Ordering::Relaxed), 1);
        assert_eq!(
            runtime.submitted_thread_ids(),
            vec![first_good_thread_id, second_good_thread_id]
        );
        let submitted_refreshes = runtime.submitted_refreshes();
        assert_eq!(submitted_refreshes.len(), 2);
        assert_eq!(submitted_refreshes[0].1, submitted_refreshes[1].1);

        let second_missing_thread_id = ThreadId::new();
        let strict_runtime = FakeRefreshRuntime {
            live_thread_ids: vec![missing_thread_id, second_missing_thread_id],
            refresh_snapshots: HashMap::new(),
            rejected_thread_id: ThreadId::new(),
            submitted_refreshes: Mutex::new(Vec::new()),
            snapshot_reads: AtomicUsize::new(0),
            planning_calls: AtomicUsize::new(0),
        };
        let error = queue_strict_refresh(&strict_runtime, &config_manager)
            .await
            .expect_err("strict refresh should return the first planning failure");

        assert!(error.to_string().contains(&missing_thread_id.to_string()));
        assert!(
            !error
                .to_string()
                .contains(&second_missing_thread_id.to_string())
        );
        assert!(strict_runtime.submitted_thread_ids().is_empty());
        Ok(())
    }

    pub(crate) async fn native_listener_test_state(
    ) -> anyhow::Result<(TempDir, Arc<ThreadService>, ConfigManager)> {
        let (temp_dir, service, config_manager, _) = refresh_test_state_with_threads(false).await?;
        Ok((temp_dir, service, config_manager))
    }

    /// Like [`native_listener_test_state`], but with a caller-supplied skill
    /// service so a test can observe that service's cache directly.
    pub(crate) async fn native_listener_test_state_with_skill_service(
        skill_service: Arc<skill_service::SkillService>,
    ) -> anyhow::Result<(TempDir, Arc<ThreadService>, ConfigManager)> {
        let (temp_dir, service, config_manager, _) =
            refresh_test_state_with_threads_and_skill_service(false, Some(skill_service)).await?;
        Ok((temp_dir, service, config_manager))
    }

    async fn refresh_test_state() -> anyhow::Result<(
        TempDir,
        Arc<ThreadService>,
        ConfigManager,
        Arc<CountingThreadConfigLoader>,
    )> {
        refresh_test_state_with_threads(true).await
    }

    async fn refresh_test_state_with_threads(start_threads: bool) -> anyhow::Result<(
        TempDir,
        Arc<ThreadService>,
        ConfigManager,
        Arc<CountingThreadConfigLoader>,
    )> {
        refresh_test_state_with_threads_and_skill_service(start_threads, None).await
    }

    async fn refresh_test_state_with_threads_and_skill_service(
        start_threads: bool,
        skill_service: Option<Arc<skill_service::SkillService>>,
    ) -> anyhow::Result<(
        TempDir,
        Arc<ThreadService>,
        ConfigManager,
        Arc<CountingThreadConfigLoader>,
    )> {
        let temp_dir = TempDir::new()?;
        let good_cwd = temp_dir.path().join("good");
        let bad_cwd = temp_dir.path().join("bad");
        std::fs::create_dir_all(&good_cwd)?;
        std::fs::create_dir_all(&bad_cwd)?;

        let initial_config_manager =
            ConfigManager::without_managed_config_for_tests(temp_dir.path().to_path_buf());
        let good_config = initial_config_manager
            .load_for_cwd(
                /*request_overrides*/ None,
                ConfigOverrides::default(),
                Some(good_cwd.clone()),
            )
            .await?;
        let bad_config = initial_config_manager
            .load_for_cwd(
                /*request_overrides*/ None,
                ConfigOverrides::default(),
                Some(bad_cwd.clone()),
            )
            .await?;

        let auth_manager = AuthManager::from_auth_for_testing(CodexAuth::from_api_key("dummy"));
        let state_db = rollout::state_db::init(&good_config)
            .await
            .expect("refresh tests require state db");
        let thread_store = crate::thread_store_factory::thread_store_from_config(
            &good_config,
            Some(state_db.clone()),
        );
        let thread_watch_manager = crate::thread_status::ThreadWatchManager::new();
        let thread_service: Arc<ThreadService> =
            Arc::new_cyclic(|thread_service: &Weak<ThreadService>| {
                let agent_tool_runtime: Weak<dyn codex_tool_service::AgentToolRuntime> =
                    thread_service.clone();
                let workflow_thread_runtime: Weak<dyn codex_workflow::WorkflowThreadRuntime> =
                    thread_service.clone();
                let workflow_service = Arc::new(codex_workflow::WorkflowService::new(
                    good_config.codex_home.clone(),
                    workflow_thread_runtime,
                ));
                let approval_service = Arc::new(approval_service::ApprovalService);
                let mcp_service = Arc::new(mcp_service::McpService::new(approval_service.clone()));
                let tool_service = Arc::new(codex_tool_service::ToolService::new(
                    approval_service,
                    Arc::new(command_service::CommandService::new()),
                    Arc::new(goal_service::GoalService),
                    mcp_service.clone(),
                    Arc::new(permissions_service::PermissionsService),
                    workflow_service,
                    agent_tool_runtime,
                ));
                let auth_runtimes = thread_service::ThreadAuthRuntimes::from_auth_runtime(
                    auth_manager.clone(),
                    codex_login::model_provider_auth_manager(Some(auth_manager.clone())),
                );
                let file_subscription_host: Weak<dyn FileSubscriptionThreadHost> =
                    Weak::<ThreadService>::clone(thread_service);
                ThreadService::new_with_openai_file_uploader(
                    &good_config,
                    auth_runtimes,
                    SessionSource::Exec,
                    Arc::new(EnvironmentManager::default_for_tests()),
                    thread_extensions(
                        Arc::new(FileWatcher::noop()),
                        file_subscription_host,
                        thread_watch_manager.clone(),
                    ),
                    /*analytics_events_client*/ None,
                    thread_store,
                    Some(state_db.clone()),
                    Arc::new(thread_store::DefaultLiveThreadFactory),
                    "11111111-1111-4111-8111-111111111111".to_string(),
                    /*attestation_provider*/ None,
                    Arc::new(model_service::DefaultModelProviderFactory),
                    Arc::new(codex_code_mode::V8CodeModeRuntimeFactory),
                    Arc::new(command_service::CommandService::new()),
                    Arc::new(approval_service::ApprovalService),
                    Arc::new(goal_service::GoalService),
                    Arc::new(mcp_service::DefaultMcpAuthRuntime),
                    Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
                    Arc::new(codex_openai_files::ReqwestOpenAiFileUploader),
                    Arc::new(permissions_service::StarlarkExecPolicyLoader),
                    Arc::new(model_service::DefaultApiRuntimeFactory::default()),
                    Arc::new(codex_network_proxy::DefaultNetworkProxyRuntimeFactory),
                    Arc::new(codex_sandboxing::SandboxManager::new()),
                    Arc::new(codex_otel::OtelSessionTelemetryFactory),
                    Arc::new(hooks::HooksRuntimeFactory),
                    Arc::new(memory_service::FsMemoryToolDeveloperInstructionsProvider),
                    match skill_service.clone() {
                        Some(skill_service) => skill_service as skill_service_api::SharedSkillServiceApi,
                        None => Arc::new(
                            skill_service::SkillService::new_with_restriction_product(
                                good_config.codex_home.clone(),
                                good_config.bundled_skills_enabled(),
                                SessionSource::Exec.restriction_product(),
                            ),
                        ),
                    },
                    Arc::new(
                        plugin_service::PluginsManager::new_with_restriction_product(
                            good_config.codex_home.to_path_buf(),
                            SessionSource::Exec.restriction_product(),
                        ),
                    ),
                    tool_service,
                    mcp_service,
                )
            });
        if start_threads {
            thread_service.start_thread(good_config).await?;
            thread_service.start_thread(bad_config).await?;
        }

        let loader = Arc::new(CountingThreadConfigLoader {
            good_cwd: AbsolutePathBuf::try_from(good_cwd)?,
            bad_cwd: AbsolutePathBuf::try_from(bad_cwd)?,
            good_loads: AtomicUsize::new(0),
            bad_loads: AtomicUsize::new(0),
        });
        let config_manager = ConfigManager::new(
            temp_dir.path().to_path_buf(),
            Vec::new(),
            LoaderOverrides::without_managed_config_for_tests(),
            /*strict_config*/ false,
            CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            loader.clone(),
        );

        Ok((temp_dir, thread_service, config_manager, loader))
    }

    struct CountingThreadConfigLoader {
        good_cwd: AbsolutePathBuf,
        bad_cwd: AbsolutePathBuf,
        good_loads: AtomicUsize,
        bad_loads: AtomicUsize,
    }

    impl ThreadConfigLoader for CountingThreadConfigLoader {
        fn load(
            &self,
            context: ThreadConfigContext,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Vec<ThreadConfigSource>, ThreadConfigLoadError>>
                    + Send
                    + '_,
            >,
        > {
            Box::pin(async move {
                if context.cwd.as_ref() == Some(&self.good_cwd) {
                    self.good_loads.fetch_add(1, Ordering::Relaxed);
                }
                if context.cwd.as_ref() == Some(&self.bad_cwd) {
                    self.bad_loads.fetch_add(1, Ordering::Relaxed);
                    return Err(ThreadConfigLoadError::new(
                        ThreadConfigLoadErrorCode::Internal,
                        /*status_code*/ None,
                        "failed to load refresh config",
                    ));
                }
                Ok(Vec::new())
            })
        }
    }

    struct DelayedThreadConfigLoader {
        delay: Duration,
        current_loads: AtomicUsize,
        max_loads: AtomicUsize,
        total_loads: AtomicUsize,
    }

    impl ThreadConfigLoader for DelayedThreadConfigLoader {
        fn load(
            &self,
            _context: ThreadConfigContext,
        ) -> Pin<
            Box<
                dyn Future<Output = Result<Vec<ThreadConfigSource>, ThreadConfigLoadError>>
                    + Send
                    + '_,
            >,
        > {
            Box::pin(async move {
                self.total_loads.fetch_add(1, Ordering::SeqCst);
                let current = self.current_loads.fetch_add(1, Ordering::SeqCst) + 1;
                self.max_loads.fetch_max(current, Ordering::SeqCst);
                tokio::time::sleep(self.delay).await;
                self.current_loads.fetch_sub(1, Ordering::SeqCst);
                Ok(Vec::new())
            })
        }
    }

    struct FakeRefreshRuntime {
        live_thread_ids: Vec<ThreadId>,
        refresh_snapshots: HashMap<ThreadId, LiveThreadConfigRefreshSnapshot>,
        rejected_thread_id: ThreadId,
        submitted_refreshes: Mutex<Vec<(ThreadId, McpServerRefreshConfig)>>,
        snapshot_reads: AtomicUsize,
        planning_calls: AtomicUsize,
    }

    impl FakeRefreshRuntime {
        fn submitted_thread_ids(&self) -> Vec<ThreadId> {
            self.submitted_refreshes
                .lock()
                .expect("submitted refreshes")
                .iter()
                .map(|(thread_id, _)| *thread_id)
                .collect()
        }

        fn submitted_refreshes(&self) -> Vec<(ThreadId, McpServerRefreshConfig)> {
            self.submitted_refreshes
                .lock()
                .expect("submitted refreshes")
                .clone()
        }
    }

    impl McpRefreshRuntime for FakeRefreshRuntime {
        fn configured_mcp_servers<'a>(
            &'a self,
            _config: &'a Config,
        ) -> BoxFuture<'a, HashMap<String, McpServerConfig>> {
            self.planning_calls.fetch_add(1, Ordering::Relaxed);
            Box::pin(async { HashMap::new() })
        }
    }

    impl LiveThreadInspectionRuntime for FakeRefreshRuntime {
        fn list_live_thread_ids(&self) -> BoxFuture<'_, Vec<ThreadId>> {
            Box::pin(async { self.live_thread_ids.clone() })
        }

        fn is_live_thread_loaded(&self, thread_id: ThreadId) -> BoxFuture<'_, bool> {
            Box::pin(async move { self.live_thread_ids.contains(&thread_id) })
        }

        fn live_thread_info(
            &self,
            thread_id: ThreadId,
        ) -> BoxFuture<'_, CodexResult<thread_service_api::LiveThreadInfo>> {
            Box::pin(async move { Err(CodexErr::ThreadNotFound(thread_id)) })
        }

        fn live_thread_snapshot(
            &self,
            thread_id: ThreadId,
        ) -> BoxFuture<'_, CodexResult<thread_service_api::LiveThreadSnapshot>> {
            Box::pin(async move { Err(CodexErr::ThreadNotFound(thread_id)) })
        }

        fn live_thread_config_snapshot(
            &self,
            thread_id: ThreadId,
        ) -> BoxFuture<'_, CodexResult<thread_service_api::ThreadConfigSnapshot>> {
            Box::pin(async move { Err(CodexErr::ThreadNotFound(thread_id)) })
        }

        fn live_thread_config_refresh_snapshot(
            &self,
            thread_id: ThreadId,
        ) -> BoxFuture<'_, CodexResult<LiveThreadConfigRefreshSnapshot>> {
            self.snapshot_reads.fetch_add(1, Ordering::Relaxed);
            Box::pin(async move {
                self.refresh_snapshots
                    .get(&thread_id)
                    .cloned()
                    .ok_or(CodexErr::ThreadNotFound(thread_id))
            })
        }

        fn live_thread_feature_enabled(
            &self,
            thread_id: ThreadId,
            _feature: codex_features::Feature,
        ) -> BoxFuture<'_, CodexResult<bool>> {
            Box::pin(async move { Err(CodexErr::ThreadNotFound(thread_id)) })
        }
    }

    impl LiveThreadCommandRuntime for FakeRefreshRuntime {
        fn submit_live_thread_op(
            &self,
            thread_id: ThreadId,
            op: Op,
        ) -> BoxFuture<'_, CodexResult<String>> {
            Box::pin(async move {
                if thread_id == self.rejected_thread_id {
                    Err(CodexErr::ThreadNotFound(thread_id))
                } else {
                    let Op::RefreshMcpServers { config } = op else {
                        panic!("expected MCP refresh op");
                    };
                    self.submitted_refreshes
                        .lock()
                        .expect("submitted refreshes")
                        .push((thread_id, config));
                    Ok("queued".to_string())
                }
            })
        }

        fn submit_live_thread_op_with_trace(
            &self,
            thread_id: ThreadId,
            _op: Op,
            _trace: Option<protocol::protocol::W3cTraceContext>,
        ) -> BoxFuture<'_, CodexResult<String>> {
            Box::pin(async move { Err(CodexErr::ThreadNotFound(thread_id)) })
        }

        fn set_live_thread_app_server_client_info(
            &self,
            thread_id: ThreadId,
            _info: thread_service_api::AppServerClientInfo,
        ) -> BoxFuture<'_, CodexResult<()>> {
            Box::pin(async move { Err(CodexErr::ThreadNotFound(thread_id)) })
        }
    }
}

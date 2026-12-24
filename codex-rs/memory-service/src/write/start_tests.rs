use super::start_memories_startup_task;
use anyhow::Result;
use git_baseline::diff_since_latest_init;
use git_baseline::reset_git_repository;
use login::AuthCredentialsStoreMode;
use login::AuthManager;
use memory_service_api::MemoryConsolidationAgent;
use memory_service_api::MemoryRuntimeFuture;
use memory_service_api::MemoryStartupRuntime;
use memory_service_api::MemoryStartupSettings;
use memory_service_api::StageOnePromptRequest;
use memory_service_api::StageOneRequestContext;
use protocol::ThreadId;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::AgentStatus;
use protocol::protocol::SessionSource;
use protocol::protocol::TokenUsage;
use protocol::user_input::UserInput;
use state_api::SharedStateDbRuntime;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;
use tokio::sync::Notify;
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::time::Duration;

// Only the external agent is controlled. Claims, selection, filesystem writes,
// ownership checks and success persistence all run through the production start.
struct Runtime {
    db: SharedStateDbRuntime,
    prompts: mpsc::UnboundedSender<Vec<UserInput>>,
    completed: watch::Receiver<bool>,
    shutdown: Arc<Notify>,
}

impl MemoryStartupRuntime for Runtime {
    fn state_db(&self) -> Option<SharedStateDbRuntime> {
        Some(self.db.clone())
    }

    fn counter(&self, _: &str, _: i64, _: &[(&str, &str)]) {}
    fn histogram(&self, _: &str, _: i64, _: &[(&str, &str)]) {}
    fn start_timer(&self, _: &str) -> Option<otel::Timer> {
        None
    }

    fn stage_one_request_context<'a>(
        &'a self,
        model: &'a str,
        effort: ReasoningEffort,
    ) -> MemoryRuntimeFuture<'a, Result<StageOneRequestContext>> {
        Box::pin(async move {
            Ok(StageOneRequestContext {
                model_info: model_service::test_support::construct_model_info_offline_for_tests(
                    model,
                    &Default::default(),
                ),
                reasoning_effort: Some(effort),
                service_tier: None,
            })
        })
    }

    fn stream_stage_one_prompt<'a>(
        &'a self,
        _: StageOnePromptRequest,
        _: &'a StageOneRequestContext,
    ) -> MemoryRuntimeFuture<'a, Result<(String, Option<TokenUsage>)>> {
        Box::pin(async { panic!("seeded outputs must not trigger stage-one extraction") })
    }

    fn spawn_consolidation_agent<'a>(
        &'a self,
        prompt: Vec<UserInput>,
        _: String,
        _: ReasoningEffort,
    ) -> MemoryRuntimeFuture<'a, Result<Box<dyn MemoryConsolidationAgent>>> {
        Box::pin(async move {
            self.prompts.send(prompt)?;
            Ok(Box::new(Agent {
                id: ThreadId::new(),
                completed: self.completed.clone(),
                shutdown: self.shutdown.clone(),
            }) as Box<dyn MemoryConsolidationAgent>)
        })
    }
}

struct Agent {
    id: ThreadId,
    completed: watch::Receiver<bool>,
    shutdown: Arc<Notify>,
}

impl MemoryConsolidationAgent for Agent {
    fn thread_id(&self) -> ThreadId {
        self.id
    }

    fn agent_status<'a>(&'a self) -> MemoryRuntimeFuture<'a, AgentStatus> {
        Box::pin(async {
            if *self.completed.borrow() {
                AgentStatus::Completed(Some("phase2 complete".into()))
            } else {
                AgentStatus::Running
            }
        })
    }

    fn wait_until_terminated<'a>(&'a self) -> MemoryRuntimeFuture<'a, ()> {
        Box::pin(async {
            let mut completed = self.completed.clone();
            completed
                .wait_for(|done| *done)
                .await
                .expect("completion sender");
        })
    }

    fn total_token_usage<'a>(&'a self) -> MemoryRuntimeFuture<'a, Option<TokenUsage>> {
        Box::pin(async { None })
    }

    fn shutdown<'a>(self: Box<Self>) -> MemoryRuntimeFuture<'a, Result<()>> {
        Box::pin(async move {
            self.shutdown.notify_one();
            Ok(())
        })
    }
}

struct Fixture {
    home: TempDir,
    db: Arc<state::StateRuntime>,
}

impl Fixture {
    async fn new() -> Result<Self> {
        let home = TempDir::new()?;
        let db =
            state::StateRuntime::init(home.path().to_path_buf(), "test-provider".into()).await?;
        db.mark_backfill_complete(None).await?;
        Ok(Self { home, db })
    }

    async fn seed(&self, age_hours: i64, suffix: &str) -> Result<()> {
        let id = ThreadId::new();
        let updated = chrono::Utc::now() - chrono::Duration::hours(age_hours);
        let mut builder = state::ThreadMetadataBuilder::new(
            id,
            self.home.path().join(format!("rollout-{id}.jsonl")),
            updated,
            SessionSource::Cli,
        );
        builder.cwd = self.home.path().join(format!("workspace-{suffix}"));
        builder.git_branch = Some(format!("branch-rollout-{suffix}"));
        self.db
            .upsert_thread(&builder.build("test-provider"))
            .await?;
        let claim = self
            .db
            .try_claim_stage1_job(id, ThreadId::new(), updated.timestamp(), 3600, 64)
            .await?;
        let state::Stage1JobClaimOutcome::Claimed { ownership_token } = claim else {
            panic!("unexpected stage-one claim: {claim:?}");
        };
        assert!(
            self.db
                .mark_stage1_job_succeeded(
                    id,
                    &ownership_token,
                    updated.timestamp(),
                    &format!("raw memory {suffix}"),
                    &format!("rollout summary {suffix}"),
                    Some(&format!("rollout-{suffix}")),
                )
                .await?
        );
        Ok(())
    }

    async fn run(&self) -> Result<()> {
        let (prompts, mut received) = mpsc::unbounded_channel();
        let (complete, completed) = watch::channel(false);
        let shutdown = Arc::new(Notify::new());
        let runtime = Arc::new(Runtime {
            db: self.db.clone(),
            prompts,
            completed,
            shutdown: shutdown.clone(),
        });
        let auth = Arc::new(
            AuthManager::new(
                self.home.path().to_path_buf(),
                false,
                AuthCredentialsStoreMode::File,
                None,
            )
            .await,
        );
        let mut settings = MemoryStartupSettings {
            codex_home: self.home.path().to_path_buf().try_into()?,
            memories: Default::default(),
            chatgpt_base_url: "http://127.0.0.1:1".into(),
            ephemeral: false,
            memory_tool_enabled: true,
            session_source: SessionSource::Cli,
        };
        settings.memories.max_raw_memories_for_consolidation = 1;
        start_memories_startup_task(runtime, auth, ThreadId::new(), Arc::new(settings));
        let prompt = tokio::time::timeout(Duration::from_secs(10), received.recv())
            .await?
            .expect("startup must spawn a consolidation agent");
        let text = prompt
            .iter()
            .filter_map(|item| match item {
                UserInput::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Memory workspace diff:"), "{text}");
        assert!(text.contains("phase2_workspace_diff.md"), "{text}");
        let root = self.home.path().join("memories");
        assert!(root.join("phase2_workspace_diff.md").exists());
        assert!(diff_since_latest_init(&root).await?.has_changes());
        assert!(matches!(
            self.db
                .try_claim_global_phase2_job(ThreadId::new(), 3600)
                .await?,
            state::Phase2JobClaimOutcome::SkippedRunning
        ));
        complete.send(true)?;
        // Shutdown follows the production ownership recheck, reset and DB success.
        tokio::time::timeout(Duration::from_secs(10), shutdown.notified()).await?;
        assert!(!root.join("phase2_workspace_diff.md").exists());
        assert!(!diff_since_latest_init(&root).await?.has_changes());
        assert!(matches!(
            self.db
                .try_claim_global_phase2_job(ThreadId::new(), 3600)
                .await?,
            state::Phase2JobClaimOutcome::SkippedCooldown
        ));
        Ok(())
    }
}

#[tokio::test]
async fn startup_tracks_workspace_diff_across_runs() -> Result<()> {
    let fixture = Fixture::new().await?;
    fixture.seed(2, "A").await?;
    let root = fixture.home.path().join("memories");
    tokio::fs::create_dir_all(root.join("rollout_summaries")).await?;
    tokio::fs::write(
        root.join("raw_memories.md"),
        "# Raw Memories\n\nraw memory A\n",
    )
    .await?;
    tokio::fs::write(
        root.join("rollout_summaries/rollout-A.md"),
        "git_branch: branch-rollout-A\n\nrollout summary A\n",
    )
    .await?;
    reset_git_repository(&root).await?;
    fixture.seed(1, "B").await?;
    fixture.run().await?;
    let raw = tokio::fs::read_to_string(root.join("raw_memories.md")).await?;
    assert!(raw.contains("raw memory B"));
    assert!(!raw.contains("raw memory A"));
    let mut entries = tokio::fs::read_dir(root.join("rollout_summaries")).await?;
    let entry = entries.next_entry().await?.expect("B summary");
    assert!(
        entries.next_entry().await?.is_none(),
        "only B should remain"
    );
    let summary = tokio::fs::read_to_string(entry.path()).await?;
    assert!(summary.contains("rollout summary B"));
    assert!(summary.contains("git_branch: branch-rollout-B"));
    assert!(!summary.contains("rollout summary A"));
    Ok(())
}

async fn resources(root: &Path) -> Result<(std::path::PathBuf, std::path::PathBuf)> {
    let extension = root.join("memories/extensions/chronicle");
    tokio::fs::create_dir_all(extension.join("resources")).await?;
    tokio::fs::write(extension.join("instructions.md"), "instructions").await?;
    let now = chrono::Utc::now();
    let old = extension.join("resources").join(format!(
        "{}-abcd-10min-old.md",
        (now - chrono::Duration::days(8)).format("%Y-%m-%dT%H-%M-%S")
    ));
    let recent = extension.join("resources").join(format!(
        "{}-abcd-10min-recent.md",
        (now - chrono::Duration::days(6)).format("%Y-%m-%dT%H-%M-%S")
    ));
    tokio::fs::write(&old, "old resource").await?;
    tokio::fs::write(&recent, "recent resource").await?;
    Ok((old, recent))
}

#[tokio::test]
async fn startup_prunes_old_extension_resources() -> Result<()> {
    let fixture = Fixture::new().await?;
    fixture.seed(1, "input").await?;
    let (old, recent) = resources(fixture.home.path()).await?;
    fixture.run().await?;
    assert!(!old.exists());
    assert!(recent.exists());
    Ok(())
}

#[tokio::test]
async fn startup_prunes_old_extension_resources_without_stage1_input() -> Result<()> {
    let fixture = Fixture::new().await?;
    fixture.db.enqueue_global_consolidation(1).await?;
    let (old, recent) = resources(fixture.home.path()).await?;
    fixture.run().await?;
    assert!(!old.exists());
    assert!(recent.exists());
    assert!(
        fixture
            .db
            .get_phase2_input_selection(1, 30)
            .await?
            .is_empty()
    );
    Ok(())
}

struct FailingContextRuntime {
    db: SharedStateDbRuntime,
    context_requested: Arc<Notify>,
}

impl MemoryStartupRuntime for FailingContextRuntime {
    fn state_db(&self) -> Option<SharedStateDbRuntime> {
        Some(self.db.clone())
    }

    fn counter(&self, _: &str, _: i64, _: &[(&str, &str)]) {}
    fn histogram(&self, _: &str, _: i64, _: &[(&str, &str)]) {}
    fn start_timer(&self, _: &str) -> Option<otel::Timer> {
        None
    }

    fn stage_one_request_context<'a>(
        &'a self,
        _: &'a str,
        _: ReasoningEffort,
    ) -> MemoryRuntimeFuture<'a, Result<StageOneRequestContext>> {
        Box::pin(async {
            self.context_requested.notify_one();
            Err(anyhow::anyhow!("model info unavailable"))
        })
    }

    fn stream_stage_one_prompt<'a>(
        &'a self,
        _: StageOnePromptRequest,
        _: &'a StageOneRequestContext,
    ) -> MemoryRuntimeFuture<'a, Result<(String, Option<TokenUsage>)>> {
        Box::pin(async { panic!("stage-one prompt must not run without a context") })
    }

    fn spawn_consolidation_agent<'a>(
        &'a self,
        _: Vec<UserInput>,
        _: String,
        _: ReasoningEffort,
    ) -> MemoryRuntimeFuture<'a, Result<Box<dyn MemoryConsolidationAgent>>> {
        Box::pin(async { panic!("consolidation must not start without a stage-one context") })
    }
}

#[tokio::test]
async fn model_info_failure_disables_memory_startup_without_panicking() -> Result<()> {
    let fixture = Fixture::new().await?;
    fixture.seed(1, "input").await?;
    let auth = Arc::new(
        AuthManager::new(
            fixture.home.path().to_path_buf(),
            false,
            AuthCredentialsStoreMode::File,
            None,
        )
        .await,
    );
    let settings = MemoryStartupSettings {
        codex_home: fixture.home.path().to_path_buf().try_into()?,
        memories: Default::default(),
        chatgpt_base_url: "http://127.0.0.1:1".into(),
        ephemeral: false,
        memory_tool_enabled: true,
        session_source: SessionSource::Cli,
    };
    let context_requested = Arc::new(Notify::new());
    let runtime: Arc<dyn MemoryStartupRuntime> = Arc::new(FailingContextRuntime {
        db: fixture.db.clone(),
        context_requested: Arc::clone(&context_requested),
    });
    start_memories_startup_task(
        runtime,
        auth,
        ThreadId::new(),
        Arc::new(settings),
    );
    tokio::time::timeout(Duration::from_secs(10), context_requested.notified())
        .await
        .expect("memory startup must attempt to build the stage-one context");
    // Let phase 1 finish its early return, then verify phase 2 never claimed
    // the global job.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let claimed = fixture
        .db
        .try_claim_global_phase2_job(ThreadId::new(), 3600)
        .await?;
    assert!(
        matches!(claimed, state::Phase2JobClaimOutcome::Claimed { .. }),
        "phase-2 must never start when stage-one context is unavailable: {claimed:?}"
    );
    Ok(())
}

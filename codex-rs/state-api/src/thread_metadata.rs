use anyhow::Result;
use chrono::DateTime;
use chrono::Utc;
use protocol::ThreadId;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::AskForApproval;
use protocol::protocol::RootThreadMode;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadRunConfig;
use protocol::protocol::ThreadSource;
use protocol::subscriptions::PersistedSubscription;
use serde::Serialize;
use std::path::PathBuf;

/// The sort key to use when listing threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortKey {
    /// Sort by the thread's creation timestamp.
    CreatedAt,
    /// Sort by the thread's last update timestamp.
    UpdatedAt,
}

/// Sort direction to use when listing threads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

/// A pagination anchor used for keyset pagination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Anchor {
    /// The timestamp component of the anchor.
    pub ts: DateTime<Utc>,
    /// Stable tie-breaker for items sharing the same timestamp.
    pub id: Option<ThreadId>,
}

/// A single page of thread metadata results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadsPage {
    /// The thread metadata items in this page.
    pub items: Vec<ThreadMetadata>,
    /// The next anchor to use for pagination, if any.
    pub next_anchor: Option<Anchor>,
    /// The number of rows scanned to produce this page.
    pub num_scanned_rows: usize,
}

/// The outcome of extracting metadata from a rollout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractionOutcome {
    /// The extracted thread metadata.
    pub metadata: ThreadMetadata,
    /// The explicit thread memory mode from rollout metadata, if present.
    pub memory_mode: Option<String>,
    /// The number of rollout lines that failed to parse.
    pub parse_errors: usize,
}

/// Canonical thread metadata derived from rollout files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadMetadata {
    /// The thread identifier.
    pub id: ThreadId,
    /// The absolute rollout path on disk.
    pub rollout_path: PathBuf,
    /// The creation timestamp.
    pub created_at: DateTime<Utc>,
    /// The last update timestamp.
    pub updated_at: DateTime<Utc>,
    /// The session source (stringified enum).
    pub source: String,
    /// Optional analytics source classification for this thread.
    pub thread_source: Option<ThreadSource>,
    /// Product-level identity mode for root threads.
    pub root_thread_mode: Option<RootThreadMode>,
    /// Narrow system-owned root identity, when this thread was started as one.
    pub system_thread: Option<protocol::protocol::SystemThreadKind>,
    /// Optional random unique nickname assigned to an AgentControl-spawned sub-agent.
    pub agent_nickname: Option<String>,
    /// Optional role (agent_role) assigned to an AgentControl-spawned sub-agent.
    pub agent_role: Option<String>,
    /// One-line description of the thread's durable agent role.
    pub agent_role_description: Option<String>,
    /// Developer instructions of the thread's durable agent role.
    pub agent_role_instructions: Option<String>,
    /// Base instructions currently applied to this thread. `update_role` writes
    /// the pending role instructions separately; this value advances only after
    /// a successful compaction.
    pub applied_base_instructions: Option<String>,
    /// The model provider identifier.
    pub model_provider: String,
    /// The latest observed model for the thread.
    pub model: Option<String>,
    /// The latest observed reasoning effort for the thread.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Latest atomic thread run configuration override, when explicitly set.
    pub run_config: Option<ThreadRunConfig>,
    /// The working directory for the thread.
    pub cwd: PathBuf,
    /// Version of the CLI that created the thread.
    pub cli_version: String,
    /// A best-effort thread title.
    pub title: String,
    /// Whether the title has been durably initialized as the user-facing thread name.
    pub title_initialized: bool,
    /// Best available user-facing preview for discovery and list display.
    pub preview: Option<String>,
    /// The sandbox policy (stringified enum).
    pub sandbox_policy: String,
    /// The approval mode (stringified enum).
    pub approval_mode: String,
    /// The last observed token usage.
    pub tokens_used: i64,
    /// First user message observed for this thread, if any.
    pub first_user_message: Option<String>,
    /// The archive timestamp, if the thread is archived.
    pub archived_at: Option<DateTime<Utc>>,
    /// The git commit SHA, if known.
    pub git_sha: Option<String>,
    /// The git branch name, if known.
    pub git_branch: Option<String>,
    /// The git origin URL, if known.
    pub git_origin_url: Option<String>,
    /// Persisted event subscriptions for runtime restore, if a current-state snapshot exists.
    pub subscriptions: Option<Vec<PersistedSubscription>>,
    /// Persisted externally meaningful thread status observed for this thread.
    pub thread_status: Option<ThreadLifecycleStatus>,
}

/// Builder data required to construct [`ThreadMetadata`] without parsing filenames.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThreadMetadataBuilder {
    /// The thread identifier.
    pub id: ThreadId,
    /// The absolute rollout path on disk.
    pub rollout_path: PathBuf,
    /// The creation timestamp.
    pub created_at: DateTime<Utc>,
    /// The last update timestamp, if known.
    pub updated_at: Option<DateTime<Utc>>,
    /// The session source.
    pub source: SessionSource,
    /// Optional analytics source classification for this thread.
    pub thread_source: Option<ThreadSource>,
    /// Product-level identity mode for root threads.
    pub root_thread_mode: Option<RootThreadMode>,
    /// Narrow system-owned root identity, when this thread was started as one.
    pub system_thread: Option<protocol::protocol::SystemThreadKind>,
    /// Optional random unique nickname assigned to the session.
    pub agent_nickname: Option<String>,
    /// Optional role (agent_role) assigned to the session.
    pub agent_role: Option<String>,
    /// One-line description of the session's durable agent role.
    pub agent_role_description: Option<String>,
    /// Developer instructions of the session's durable agent role.
    pub agent_role_instructions: Option<String>,
    /// Base instructions currently applied to the session.
    pub applied_base_instructions: Option<String>,
    /// The model provider identifier, if known.
    pub model_provider: Option<String>,
    /// The working directory for the thread.
    pub cwd: PathBuf,
    /// Version of the CLI that created the thread.
    pub cli_version: Option<String>,
    /// The sandbox policy.
    pub sandbox_policy: SandboxPolicy,
    /// The approval mode.
    pub approval_mode: AskForApproval,
    /// The archive timestamp, if the thread is archived.
    pub archived_at: Option<DateTime<Utc>>,
    /// The git commit SHA, if known.
    pub git_sha: Option<String>,
    /// The git branch name, if known.
    pub git_branch: Option<String>,
    /// The git origin URL, if known.
    pub git_origin_url: Option<String>,
}

impl ThreadMetadataBuilder {
    /// Create a new builder with required fields and sensible defaults.
    pub fn new(
        id: ThreadId,
        rollout_path: PathBuf,
        created_at: DateTime<Utc>,
        source: SessionSource,
    ) -> Self {
        Self {
            id,
            rollout_path,
            created_at,
            updated_at: None,
            source,
            thread_source: None,
            root_thread_mode: None,
            system_thread: None,
            agent_nickname: None,
            agent_role: None,
            agent_role_description: None,
            agent_role_instructions: None,
            applied_base_instructions: None,
            model_provider: None,
            cwd: PathBuf::new(),
            cli_version: None,
            sandbox_policy: SandboxPolicy::new_read_only_policy(),
            approval_mode: AskForApproval::OnRequest,
            archived_at: None,
            git_sha: None,
            git_branch: None,
            git_origin_url: None,
        }
    }

    /// Build canonical thread metadata, filling missing values from defaults.
    pub fn build(&self, default_provider: &str) -> ThreadMetadata {
        let source = enum_to_string(&self.source);
        let sandbox_policy = enum_to_string(&self.sandbox_policy);
        let approval_mode = enum_to_string(&self.approval_mode);
        let created_at = canonicalize_datetime(self.created_at);
        let updated_at = self
            .updated_at
            .map(canonicalize_datetime)
            .unwrap_or(created_at);
        ThreadMetadata {
            id: self.id,
            rollout_path: self.rollout_path.clone(),
            created_at,
            updated_at,
            source,
            thread_source: self.thread_source,
            root_thread_mode: self.root_thread_mode,
            system_thread: self.system_thread,
            agent_nickname: self.agent_nickname.clone(),
            agent_role: self.agent_role.clone(),
            agent_role_description: self.agent_role_description.clone(),
            agent_role_instructions: self.agent_role_instructions.clone(),
            applied_base_instructions: self.applied_base_instructions.clone(),
            model_provider: self
                .model_provider
                .clone()
                .unwrap_or_else(|| default_provider.to_string()),
            model: None,
            reasoning_effort: None,
            run_config: None,
            cwd: self.cwd.clone(),
            cli_version: self.cli_version.clone().unwrap_or_default(),
            title: String::new(),
            title_initialized: false,
            preview: None,
            sandbox_policy,
            approval_mode,
            tokens_used: 0,
            first_user_message: None,
            archived_at: self.archived_at.map(canonicalize_datetime),
            git_sha: self.git_sha.clone(),
            git_branch: self.git_branch.clone(),
            git_origin_url: self.git_origin_url.clone(),
            subscriptions: None,
            thread_status: None,
        }
    }
}

impl ThreadMetadata {
    /// Return the durable user-facing title when it has been initialized.
    pub fn initialized_title(&self) -> Option<String> {
        self.title_initialized
            .then(|| self.title.trim())
            .filter(|title| !title.is_empty())
            .map(str::to_owned)
    }

    /// Preserve identity fields that may exist only in current-state metadata when an older
    /// rollout does not carry them.
    pub fn prefer_existing_identity(&mut self, existing: &Self) {
        if self.thread_source.is_none() {
            self.thread_source = existing.thread_source;
        }
        if self.root_thread_mode.is_none() {
            self.root_thread_mode = existing.root_thread_mode;
        }
        if self.system_thread.is_none() {
            self.system_thread = existing.system_thread;
        }
        if self.agent_nickname.is_none() {
            self.agent_nickname.clone_from(&existing.agent_nickname);
        }
        if self.agent_role.is_none() {
            self.agent_role.clone_from(&existing.agent_role);
        }
        if self.agent_role_description.is_none() {
            self.agent_role_description
                .clone_from(&existing.agent_role_description);
        }
        if self.agent_role_instructions.is_none() {
            self.agent_role_instructions
                .clone_from(&existing.agent_role_instructions);
        }
        if self.applied_base_instructions.is_none() {
            self.applied_base_instructions
                .clone_from(&existing.applied_base_instructions);
        }
    }

    /// Preserve existing non-null Git fields when rollout-derived metadata is reconciled.
    pub fn prefer_existing_git_info(&mut self, existing: &Self) {
        if existing.git_sha.is_some() {
            self.git_sha = existing.git_sha.clone();
        }
        if existing.git_branch.is_some() {
            self.git_branch = existing.git_branch.clone();
        }
        if existing.git_origin_url.is_some() {
            self.git_origin_url = existing.git_origin_url.clone();
        }
        if existing.subscriptions.is_some() {
            self.subscriptions = existing.subscriptions.clone();
        }
        if existing.thread_status.is_some() {
            self.thread_status = existing.thread_status.clone();
        }
    }

    /// Keep a reconciled run config when re-extracting an older rollout.
    ///
    /// `thread_metadata_sync` records `model` for both `TurnContext` and
    /// `ThreadRunConfigUpdated`, so a rollout whose run config disagrees with
    /// the model columns extracted from the same rollout has an older run
    /// config. Re-extracting such a rollout must not overwrite a run config
    /// that reconciliation already repaired against a newer live fact.
    ///
    /// The rule is deliberately narrow. It only defers to the stored run
    /// config when all of these hold:
    /// - the extracted run config disagrees with the model columns extracted
    ///   alongside it, so the rollout's run config is itself superseded;
    /// - the stored run config agrees with the stored model columns, so the
    ///   stored row is a reconciled one rather than a half-written row;
    /// - the extracted and stored models are the same fact, so the rollout has
    ///   not moved on to a newer model since the repair.
    ///
    /// The provider is not part of the trigger: `turn_context` carries no
    /// provider, so re-extraction can report a session-level provider that
    /// differs from the live provider a repair recorded. When the rule fires it
    /// restores the stored provider alongside the run config, keeping the row
    /// internally consistent.
    pub fn prefer_existing_reconciled_run_config(&mut self, existing: &Self) {
        let incoming_run_config_is_current = self.run_config.as_ref().is_some_and(|run_config| {
            self.model.as_deref() == Some(run_config.model.as_str())
                && self.model_provider == run_config.model_provider
                && self.reasoning_effort == run_config.reasoning_effort
        });
        let existing_run_config_is_reconciled =
            existing.run_config.as_ref().is_some_and(|run_config| {
                existing.model.as_deref() == Some(run_config.model.as_str())
                    && existing.model_provider == run_config.model_provider
                    && existing.reasoning_effort == run_config.reasoning_effort
            });
        // `existing_run_config_is_reconciled` already guarantees `existing.model`
        // is set; the explicit check keeps "both sides None" from counting.
        let same_model_fact = existing.model.is_some() && existing.model == self.model;
        if !incoming_run_config_is_current && existing_run_config_is_reconciled && same_model_fact {
            self.run_config = existing.run_config.clone();
            self.model_provider.clone_from(&existing.model_provider);
        }
    }

    /// Return the list of field names that differ between `self` and `other`.
    pub fn diff_fields(&self, other: &Self) -> Vec<&'static str> {
        let mut diffs = Vec::new();
        if self.id != other.id {
            diffs.push("id");
        }
        if self.rollout_path != other.rollout_path {
            diffs.push("rollout_path");
        }
        if self.created_at != other.created_at {
            diffs.push("created_at");
        }
        if self.updated_at != other.updated_at {
            diffs.push("updated_at");
        }
        if self.source != other.source {
            diffs.push("source");
        }
        if self.agent_nickname != other.agent_nickname {
            diffs.push("agent_nickname");
        }
        if self.agent_role != other.agent_role {
            diffs.push("agent_role");
        }
        if self.agent_role_description != other.agent_role_description {
            diffs.push("agent_role_description");
        }
        if self.agent_role_instructions != other.agent_role_instructions {
            diffs.push("agent_role_instructions");
        }
        if self.applied_base_instructions != other.applied_base_instructions {
            diffs.push("applied_base_instructions");
        }
        if self.model_provider != other.model_provider {
            diffs.push("model_provider");
        }
        if self.model != other.model {
            diffs.push("model");
        }
        if self.reasoning_effort != other.reasoning_effort {
            diffs.push("reasoning_effort");
        }
        if self.run_config != other.run_config {
            diffs.push("run_config");
        }
        if self.cwd != other.cwd {
            diffs.push("cwd");
        }
        if self.cli_version != other.cli_version {
            diffs.push("cli_version");
        }
        if self.title != other.title {
            diffs.push("title");
        }
        if self.preview != other.preview {
            diffs.push("preview");
        }
        if self.sandbox_policy != other.sandbox_policy {
            diffs.push("sandbox_policy");
        }
        if self.approval_mode != other.approval_mode {
            diffs.push("approval_mode");
        }
        if self.tokens_used != other.tokens_used {
            diffs.push("tokens_used");
        }
        if self.first_user_message != other.first_user_message {
            diffs.push("first_user_message");
        }
        if self.archived_at != other.archived_at {
            diffs.push("archived_at");
        }
        if self.git_sha != other.git_sha {
            diffs.push("git_sha");
        }
        if self.git_branch != other.git_branch {
            diffs.push("git_branch");
        }
        if self.git_origin_url != other.git_origin_url {
            diffs.push("git_origin_url");
        }
        if self.subscriptions != other.subscriptions {
            diffs.push("subscriptions");
        }
        if self.thread_status != other.thread_status {
            diffs.push("thread_status");
        }
        diffs
    }
}

/// Statistics about a backfill operation.
#[derive(Debug, Clone)]
pub struct BackfillStats {
    /// The number of rollout files scanned.
    pub scanned: usize,
    /// The number of rows upserted successfully.
    pub upserted: usize,
    /// The number of rows that failed to upsert.
    pub failed: usize,
}

fn canonicalize_datetime(dt: DateTime<Utc>) -> DateTime<Utc> {
    epoch_millis_to_datetime(datetime_to_epoch_millis(dt)).unwrap_or(dt)
}

fn datetime_to_epoch_millis(dt: DateTime<Utc>) -> i64 {
    dt.timestamp_millis()
}

#[doc(hidden)]
pub fn epoch_millis_to_datetime(value: i64) -> Result<DateTime<Utc>> {
    // Values older than 2020 if interpreted as milliseconds are legacy second-precision rows.
    // Convert them in memory so old state DBs keep ordering correctly after new writes use ms.
    const MIN_EPOCH_MILLIS: i64 = 1_577_836_800_000;
    let millis = if value < MIN_EPOCH_MILLIS {
        value.saturating_mul(1000)
    } else {
        value
    };
    DateTime::<Utc>::from_timestamp_millis(millis)
        .ok_or_else(|| anyhow::anyhow!("invalid unix timestamp millis: {value}"))
}

fn enum_to_string<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(value)) => value,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

#[cfg(test)]
mod run_config_precedence_tests {
    use super::*;

    fn metadata(model: &str, provider: &str, run_config: Option<(&str, &str)>) -> ThreadMetadata {
        let mut metadata = ThreadMetadataBuilder::new(
            ThreadId::new(),
            PathBuf::from("/tmp/rollout.jsonl"),
            Utc::now(),
            protocol::protocol::SessionSource::Cli,
        )
        .build(provider);
        metadata.model = Some(model.to_string());
        metadata.model_provider = provider.to_string();
        metadata.reasoning_effort = None;
        metadata.run_config = run_config.map(|(model, provider)| ThreadRunConfig {
            model: model.to_string(),
            model_provider: provider.to_string(),
            reasoning_effort: None,
            service_tier: None,
        });
        metadata
    }

    #[test]
    fn keeps_a_reconciled_run_config_when_the_rollout_one_is_superseded() {
        // Stored row is the reconciled one: same model fact, run config agrees.
        let existing = metadata(
            "live-model",
            "live-provider",
            Some(("live-model", "live-provider")),
        );
        // Re-extraction of the rollout: same model fact, but its older run config.
        let mut incoming = metadata(
            "live-model",
            "session-provider",
            Some(("stale-model", "stale-provider")),
        );

        incoming.prefer_existing_reconciled_run_config(&existing);

        assert_eq!(
            incoming.run_config, existing.run_config,
            "a superseded rollout run config must not replace the repaired column"
        );
        assert_eq!(
            incoming.model_provider, "live-provider",
            "the stored provider is restored so the row stays internally consistent"
        );
    }

    #[test]
    fn keeps_a_current_rollout_run_config() {
        let existing = metadata(
            "live-model",
            "live-provider",
            Some(("live-model", "live-provider")),
        );
        // The rollout's run config is the newest fact and agrees with its columns.
        let mut incoming = metadata(
            "newer-model",
            "newer-provider",
            Some(("newer-model", "newer-provider")),
        );

        incoming.prefer_existing_reconciled_run_config(&existing);

        assert_eq!(
            incoming
                .run_config
                .as_ref()
                .map(|run_config| run_config.model.as_str()),
            Some("newer-model"),
            "a current rollout run config must win"
        );
    }

    #[test]
    fn keeps_a_rollout_run_config_when_the_model_fact_advanced() {
        // Stored row is coherent, but the rollout has since moved to a newer model.
        let existing = metadata(
            "old-model",
            "old-provider",
            Some(("old-model", "old-provider")),
        );
        let mut incoming = metadata(
            "newer-model",
            "newer-provider",
            Some(("newer-run-config", "newer-provider")),
        );

        incoming.prefer_existing_reconciled_run_config(&existing);

        assert_eq!(
            incoming
                .run_config
                .as_ref()
                .map(|run_config| run_config.model.as_str()),
            Some("newer-run-config"),
            "a run config from a newer model fact must not be masked"
        );
    }
}

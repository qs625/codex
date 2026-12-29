use super::ErrorInfo;
use super::ThreadItem;
use super::ThreadLifecycleStatus;
use super::ThreadTokenUsage;
use super::TurnStatus;
use utils_absolute_path::AbsolutePathBuf;
use protocol::openai_models::ReasoningEffort;
use protocol::protocol::SessionSource as CoreSessionSource;
use protocol::protocol::SubAgentSource as CoreSubAgentSource;
use protocol::protocol::ThreadContextUsage as CoreThreadContextUsage;
use protocol::protocol::ThreadContextUsageCategoryBreakdown as CoreThreadContextUsageCategoryBreakdown;
use protocol::protocol::ThreadContextUsageLoadedSkills as CoreThreadContextUsageLoadedSkills;
use protocol::protocol::ThreadContextUsageSkill as CoreThreadContextUsageSkill;
use protocol::protocol::ThreadContextUsageToolBreakdown as CoreThreadContextUsageToolBreakdown;
use protocol::protocol::ThreadContextUsageToolBucket as CoreThreadContextUsageToolBucket;
use protocol::protocol::ThreadSkill as CoreThreadSkill;
use protocol::protocol::ThreadSkillKind as CoreThreadSkillKind;
use protocol::protocol::ThreadSource as CoreThreadSource;
#[cfg(feature = "schema-export")]
use schemars::JsonSchema;
#[cfg(feature = "schema-export")]
use schemars::r#gen::SchemaGenerator;
#[cfg(feature = "schema-export")]
use schemars::schema::Schema;
use serde::Deserialize;
use serde::Deserializer;
use serde::Serialize;
use serde::de;
use serde::ser::SerializeStruct;
#[cfg(feature = "schema-export")]
use std::borrow::Cow;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(feature = "schema-export")]
use ts_rs::TS;
#[cfg(feature = "schema-export")]
use ts_rs::TypeVisitor;

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
#[derive(Default)]
pub enum ThreadOrigin {
    Cli,
    #[serde(rename = "vscode")]
    #[cfg_attr(feature = "schema-export", ts(rename = "vscode"))]
    #[default]
    VsCode,
    Exec,
    AppServer,
    Custom(String),
    SubAgent(CoreSubAgentSource),
    #[serde(other)]
    Unknown,
}

/// Legacy API name retained for compatibility. New app-server protocol code
/// should use [`ThreadOrigin`] for Morpheus thread provenance.
pub type SessionSource = ThreadOrigin;

impl From<CoreSessionSource> for ThreadOrigin {
    fn from(value: CoreSessionSource) -> Self {
        match value {
            CoreSessionSource::Cli => ThreadOrigin::Cli,
            CoreSessionSource::VSCode => ThreadOrigin::VsCode,
            CoreSessionSource::Exec => ThreadOrigin::Exec,
            CoreSessionSource::Mcp => ThreadOrigin::AppServer,
            CoreSessionSource::Custom(source) => ThreadOrigin::Custom(source),
            // We do not want to render those at the app-server level.
            CoreSessionSource::Internal(_) => ThreadOrigin::Unknown,
            CoreSessionSource::SubAgent(sub) => ThreadOrigin::SubAgent(sub),
            CoreSessionSource::Unknown => ThreadOrigin::Unknown,
        }
    }
}

impl From<ThreadOrigin> for CoreSessionSource {
    fn from(value: ThreadOrigin) -> Self {
        match value {
            ThreadOrigin::Cli => CoreSessionSource::Cli,
            ThreadOrigin::VsCode => CoreSessionSource::VSCode,
            ThreadOrigin::Exec => CoreSessionSource::Exec,
            ThreadOrigin::AppServer => CoreSessionSource::Mcp,
            ThreadOrigin::Custom(source) => CoreSessionSource::Custom(source),
            ThreadOrigin::SubAgent(sub) => CoreSessionSource::SubAgent(sub),
            ThreadOrigin::Unknown => CoreSessionSource::Unknown,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "snake_case"))]
pub enum ThreadSource {
    User,
    Subagent,
    MemoryConsolidation,
}

impl From<CoreThreadSource> for ThreadSource {
    fn from(value: CoreThreadSource) -> Self {
        match value {
            CoreThreadSource::User => ThreadSource::User,
            CoreThreadSource::Subagent => ThreadSource::Subagent,
            CoreThreadSource::MemoryConsolidation => ThreadSource::MemoryConsolidation,
        }
    }
}

impl From<ThreadSource> for CoreThreadSource {
    fn from(value: ThreadSource) -> Self {
        match value {
            ThreadSource::User => CoreThreadSource::User,
            ThreadSource::Subagent => CoreThreadSource::Subagent,
            ThreadSource::MemoryConsolidation => CoreThreadSource::MemoryConsolidation,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct GitInfo {
    pub sha: Option<String>,
    pub branch: Option<String>,
    pub origin_url: Option<String>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum ThreadSkillKind {
    Explicit,
    Implicit,
    All,
}

impl From<CoreThreadSkillKind> for ThreadSkillKind {
    fn from(value: CoreThreadSkillKind) -> Self {
        match value {
            CoreThreadSkillKind::Explicit => Self::Explicit,
            CoreThreadSkillKind::Implicit => Self::Implicit,
            CoreThreadSkillKind::All => Self::All,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadSkill {
    pub name: String,
    pub path: String,
    pub kind: ThreadSkillKind,
}

impl From<CoreThreadSkill> for ThreadSkill {
    fn from(value: CoreThreadSkill) -> Self {
        Self {
            name: value.name,
            path: value.path,
            kind: value.kind.into(),
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadContextUsageCategoryBreakdown {
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub compact: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub skills_metadata: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub concrete_skills: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub tools_metadata: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub tool_calls: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub user_messages: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub llm_messages: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub reasoning: i64,
}

impl From<CoreThreadContextUsageCategoryBreakdown> for ThreadContextUsageCategoryBreakdown {
    fn from(value: CoreThreadContextUsageCategoryBreakdown) -> Self {
        Self {
            compact: value.compact,
            skills_metadata: value.skills_metadata,
            concrete_skills: value.concrete_skills,
            tools_metadata: value.tools_metadata,
            tool_calls: value.tool_calls,
            user_messages: value.user_messages,
            llm_messages: value.llm_messages,
            reasoning: value.reasoning,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadContextUsageSkill {
    pub name: String,
    pub path: String,
    pub kind: ThreadSkillKind,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub load_count: u32,
}

impl From<CoreThreadContextUsageSkill> for ThreadContextUsageSkill {
    fn from(value: CoreThreadContextUsageSkill) -> Self {
        Self {
            name: value.name,
            path: value.path,
            kind: value.kind.into(),
            load_count: value.load_count,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadContextUsageLoadedSkills {
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub loaded_count: u32,
    #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
    pub total_count: Option<u32>,
    pub skills: Vec<ThreadContextUsageSkill>,
}

impl From<CoreThreadContextUsageLoadedSkills> for ThreadContextUsageLoadedSkills {
    fn from(value: CoreThreadContextUsageLoadedSkills) -> Self {
        Self {
            loaded_count: value.loaded_count,
            total_count: value.total_count,
            skills: value.skills.into_iter().map(Into::into).collect(),
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Default, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadContextUsageToolBucket {
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub input: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub output: i64,
}

impl From<CoreThreadContextUsageToolBucket> for ThreadContextUsageToolBucket {
    fn from(value: CoreThreadContextUsageToolBucket) -> Self {
        Self {
            input: value.input,
            output: value.output,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Default, Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadContextUsageToolBreakdown {
    pub apply_patch: ThreadContextUsageToolBucket,
    pub file_operations: ThreadContextUsageToolBucket,
    pub commands: ThreadContextUsageToolBucket,
    pub inter_agent: ThreadContextUsageToolBucket,
    pub search_media: ThreadContextUsageToolBucket,
    pub other_tools: ThreadContextUsageToolBucket,
}

impl From<CoreThreadContextUsageToolBreakdown> for ThreadContextUsageToolBreakdown {
    fn from(value: CoreThreadContextUsageToolBreakdown) -> Self {
        Self {
            apply_patch: value.apply_patch.into(),
            file_operations: value.file_operations.into(),
            commands: value.commands.into(),
            inter_agent: value.inter_agent.into(),
            search_media: value.search_media.into(),
            other_tools: value.other_tools.into(),
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadContextUsage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
    pub budget_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
    pub budget_context_window: Option<i64>,
    /// Token count at which auto-compaction fires: `ceil(context_window * ratio)`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
    pub compact_trigger_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional))]
    pub reasoning_bytes_known: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional, type = "\"registeredTools\""))]
    pub tools_metadata_source: Option<String>,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub total_bytes: i64,
    #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
    pub budget_used_percent: Option<i64>,
    pub categories: ThreadContextUsageCategoryBreakdown,
    pub loaded_skills: ThreadContextUsageLoadedSkills,
    #[serde(default)]
    pub tool_breakdown: ThreadContextUsageToolBreakdown,
}

impl From<CoreThreadContextUsage> for ThreadContextUsage {
    fn from(value: CoreThreadContextUsage) -> Self {
        Self {
            budget_tokens: value.budget_tokens,
            budget_context_window: value.budget_context_window,
            compact_trigger_tokens: value.compact_trigger_tokens,
            reasoning_bytes_known: value.reasoning_bytes_known,
            tools_metadata_source: value.tools_metadata_source.map(|_| "registeredTools".to_string()),
            total_bytes: value.total_bytes,
            budget_used_percent: value.budget_used_percent,
            categories: value.categories.into(),
            loaded_skills: value.loaded_skills.into(),
            tool_breakdown: value.tool_breakdown.into(),
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadStats {
    /// Total number of context compactions observed in the persisted thread history.
    pub compaction_count: u32,
}

/// One unconsumed user input waiting for the next turn of a live thread.
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadPendingInputItem {
    /// Stable identity of the queued input.
    pub id: String,
    /// Backend-truncated single-line preview (first line, max 200 chars).
    pub preview: String,
    /// When the input entered the queue, in Unix milliseconds.
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub queued_at_ms: i64,
}

/// Unconsumed user input queued for the next turn of a live thread.
///
/// This is a live runtime projection of the session's next-turn queue, not
/// durable state: it is empty for cold threads and after a runtime restart, and
/// no durable schema backs it.
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadPendingInput {
    pub count: usize,
    pub items: Vec<ThreadPendingInputItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Thread {
    pub id: String,
    /// Legacy runtime attachment/thread-tree id. New clients should use
    /// `threadId`/`id` for Morpheus thread identity; this compatibility field
    /// only remains for older renderers and runtime attachment plumbing.
    pub session_id: String,
    /// Source thread id when this thread was created by forking another thread.
    pub forked_from_id: Option<String>,
    /// Usually the first user message in the thread, if available.
    pub preview: String,
    /// Whether the thread is ephemeral and should not be materialized on disk.
    pub ephemeral: bool,
    /// Model provider used for this thread (for example, 'openai').
    pub model_provider: String,
    /// Latest persisted model override for future turns, if known.
    pub model: Option<String>,
    /// Latest persisted reasoning effort override for future turns, if known.
    pub reasoning_effort: Option<ReasoningEffort>,
    /// Unix timestamp (in seconds) when the thread was created.
    pub created_at: i64,
    /// Unix timestamp (in seconds) when the thread was last updated.
    pub updated_at: i64,
    /// Current runtime lifecycle status for the thread.
    pub lifecycle_status: ThreadLifecycleStatus,
    /// [UNSTABLE] Path to the thread on disk.
    pub path: Option<PathBuf>,
    /// Working directory captured for the thread.
    pub cwd: AbsolutePathBuf,
    /// Version of the CLI that created the thread.
    pub cli_version: String,
    /// Origin of the thread (CLI, VSCode, codex exec, codex app-server, etc.).
    pub source: ThreadOrigin,
    /// Optional analytics source classification for this thread.
    pub thread_source: Option<ThreadSource>,
    /// Optional random unique nickname assigned to an AgentControl-spawned sub-agent.
    pub agent_nickname: Option<String>,
    /// Optional role (agent_role) assigned to an AgentControl-spawned sub-agent.
    pub agent_role: Option<String>,
    /// One-line description of the thread's durable agent role, when present.
    pub role_description: Option<String>,
    /// Optional Git metadata captured when the thread was created.
    pub git_info: Option<GitInfo>,
    /// Optional user-facing thread title.
    pub name: Option<String>,
    /// Aggregate thread-level skill usage observed so far.
    pub skills: Vec<ThreadSkill>,
    /// Restored aggregate thread token usage, when available.
    pub token_usage: Option<ThreadTokenUsage>,
    /// Restored aggregate thread context usage, when available.
    pub context_usage: Option<ThreadContextUsage>,
    pub cache_usage: Option<protocol::protocol::CacheUsageSnapshot>,
    /// Bounded thread-level historical statistics restored from persisted history.
    pub stats: Option<ThreadStats>,
    /// Populated only on responses that explicitly include display history, such as
    /// `thread/resume`, `thread/rollback`, `thread/fork`, and
    /// `thread/read` (when `includeTurns` is true).
    /// For `thread/start`, `thread/started`, and other metadata-only Thread payloads,
    /// the turns field will be an empty list.
    pub turns: Vec<Turn>,
    /// Current active subscription display facts restored from persisted activity events.
    /// These are intentionally kept out of `turns`, which represents ordinary
    /// conversation history.
    pub active_subscription_items: Option<Vec<ThreadItem>>,
    /// Current command display facts restored from persisted activity events.
    /// These are intentionally kept out of `turns`, which represents ordinary
    /// conversation history.
    pub active_command_items: Option<Vec<ThreadItem>>,
    /// Live-only projection of user input still waiting for the next turn.
    /// Empty/absent for cold or restarted threads; never backed by durable state.
    pub pending_input: Option<ThreadPendingInput>,
}

#[cfg(feature = "schema-export")]
#[derive(JsonSchema, TS)]
#[schemars(rename = "Thread")]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
struct ThreadExport {
    id: String,
    /// Canonical Morpheus thread identity. Written alongside legacy `id`.
    thread_id: String,
    /// Legacy runtime attachment/thread-tree id. New clients should use
    /// `runtimeSessionId`; this compatibility field remains for older renderers
    /// and runtime attachment plumbing.
    session_id: String,
    /// Canonical runtime attachment/thread-tree id. Written alongside legacy
    /// `sessionId`.
    runtime_session_id: String,
    /// Source thread id when this thread was created by forking another thread.
    forked_from_id: Option<String>,
    /// Usually the first user message in the thread, if available.
    preview: String,
    /// Whether the thread is ephemeral and should not be materialized on disk.
    ephemeral: bool,
    /// Model provider used for this thread (for example, 'openai').
    model_provider: String,
    /// Latest persisted model override for future turns, if known.
    model: Option<String>,
    /// Latest persisted reasoning effort override for future turns, if known.
    reasoning_effort: Option<ReasoningEffort>,
    /// Unix timestamp (in seconds) when the thread was created.
    #[ts(type = "number")]
    created_at: i64,
    /// Unix timestamp (in seconds) when the thread was last updated.
    #[ts(type = "number")]
    updated_at: i64,
    /// Current runtime lifecycle status for the thread.
    lifecycle_status: ThreadLifecycleStatus,
    /// [UNSTABLE] Path to the thread on disk.
    path: Option<PathBuf>,
    /// Working directory captured for the thread.
    cwd: AbsolutePathBuf,
    /// Version of the CLI that created the thread.
    cli_version: String,
    /// Origin of the thread (CLI, VSCode, codex exec, codex app-server, etc.).
    source: ThreadOrigin,
    /// Optional analytics source classification for this thread.
    thread_source: Option<ThreadSource>,
    /// Optional random unique nickname assigned to an AgentControl-spawned sub-agent.
    agent_nickname: Option<String>,
    /// Optional role (agent_role) assigned to an AgentControl-spawned sub-agent.
    agent_role: Option<String>,
    /// One-line description of the thread's durable agent role, when present.
    role_description: Option<String>,
    /// Optional Git metadata captured when the thread was created.
    git_info: Option<GitInfo>,
    /// Optional user-facing thread title.
    name: Option<String>,
    /// Aggregate thread-level skill usage observed so far.
    #[serde(default)]
    skills: Vec<ThreadSkill>,
    /// Restored aggregate thread token usage, when available.
    token_usage: Option<ThreadTokenUsage>,
    /// Restored aggregate thread context usage, when available.
    context_usage: Option<ThreadContextUsage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    cache_usage: Option<protocol::protocol::CacheUsageSnapshot>,
    /// Bounded thread-level historical statistics restored from persisted history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    stats: Option<ThreadStats>,
    /// Populated only on responses that explicitly include display history, such as
    /// `thread/resume`, `thread/rollback`, `thread/fork`, and
    /// `thread/read` (when `includeTurns` is true).
    /// For `thread/start`, `thread/started`, and other metadata-only Thread payloads,
    /// the turns field will be an empty list.
    turns: Vec<Turn>,
    /// Current active subscription display facts restored from persisted activity events.
    /// These are intentionally kept out of `turns`, which represents ordinary
    /// conversation history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    active_subscription_items: Option<Vec<ThreadItem>>,
    /// Current command display facts restored from persisted activity events.
    /// These are intentionally kept out of `turns`, which represents ordinary
    /// conversation history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    active_command_items: Option<Vec<ThreadItem>>,
    /// Live-only projection of user input still waiting for the next turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pending_input: Option<ThreadPendingInput>,
}

#[cfg(feature = "schema-export")]
impl JsonSchema for Thread {
    fn schema_name() -> String {
        "Thread".to_string()
    }

    fn schema_id() -> Cow<'static, str> {
        Cow::Borrowed("app_server_protocol::protocol::thread_data::Thread")
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        ThreadExport::json_schema(generator)
    }
}

#[cfg(feature = "schema-export")]
impl TS for Thread {
    type WithoutGenerics = Self;
    type OptionInnerType = Self;

    fn ident() -> String {
        "Thread".to_string()
    }

    fn name() -> String {
        "Thread".to_string()
    }

    fn decl() -> String {
        format!("type Thread = {};", ThreadExport::inline())
    }

    fn decl_concrete() -> String {
        Self::decl()
    }

    fn inline() -> String {
        Self::name()
    }

    fn inline_flattened() -> String {
        ThreadExport::inline_flattened()
    }

    fn visit_dependencies(v: &mut impl TypeVisitor)
    where
        Self: 'static,
    {
        ThreadExport::visit_dependencies(v);
    }

    fn output_path() -> Option<PathBuf> {
        Some(PathBuf::from("Thread.ts"))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadWire {
    id: Option<String>,
    thread_id: Option<String>,
    session_id: Option<String>,
    runtime_session_id: Option<String>,
    forked_from_id: Option<String>,
    preview: String,
    ephemeral: bool,
    model_provider: String,
    model: Option<String>,
    reasoning_effort: Option<ReasoningEffort>,
    created_at: i64,
    updated_at: i64,
    lifecycle_status: ThreadLifecycleStatus,
    path: Option<PathBuf>,
    cwd: AbsolutePathBuf,
    cli_version: String,
    source: ThreadOrigin,
    thread_source: Option<ThreadSource>,
    agent_nickname: Option<String>,
    agent_role: Option<String>,
    role_description: Option<String>,
    git_info: Option<GitInfo>,
    name: Option<String>,
    #[serde(default)]
    skills: Vec<ThreadSkill>,
    token_usage: Option<ThreadTokenUsage>,
    context_usage: Option<ThreadContextUsage>,
    #[serde(default)]
    cache_usage: Option<protocol::protocol::CacheUsageSnapshot>,
    #[serde(default)]
    stats: Option<ThreadStats>,
    turns: Vec<Turn>,
    #[serde(default)]
    active_subscription_items: Option<Vec<ThreadItem>>,
    #[serde(default)]
    active_command_items: Option<Vec<ThreadItem>>,
    #[serde(default)]
    pending_input: Option<ThreadPendingInput>,
}

impl<'de> Deserialize<'de> for Thread {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let wire = ThreadWire::deserialize(deserializer)?;
        let id = reconcile_identity_field(wire.id, wire.thread_id, "id", "threadId")?;
        let session_id = reconcile_identity_field(
            wire.session_id,
            wire.runtime_session_id,
            "sessionId",
            "runtimeSessionId",
        )?;

        Ok(Self {
            id,
            session_id,
            forked_from_id: wire.forked_from_id,
            preview: wire.preview,
            ephemeral: wire.ephemeral,
            model_provider: wire.model_provider,
            model: wire.model,
            reasoning_effort: wire.reasoning_effort,
            created_at: wire.created_at,
            updated_at: wire.updated_at,
            lifecycle_status: wire.lifecycle_status,
            path: wire.path,
            cwd: wire.cwd,
            cli_version: wire.cli_version,
            source: wire.source,
            thread_source: wire.thread_source,
            agent_nickname: wire.agent_nickname,
            agent_role: wire.agent_role,
            role_description: wire.role_description,
            git_info: wire.git_info,
            name: wire.name,
            skills: wire.skills,
            token_usage: wire.token_usage,
            context_usage: wire.context_usage,
            cache_usage: wire.cache_usage,
            stats: wire.stats,
            turns: wire.turns,
            active_subscription_items: wire.active_subscription_items,
            active_command_items: wire.active_command_items,
            pending_input: wire.pending_input,
        })
    }
}

fn reconcile_identity_field<E>(
    legacy: Option<String>,
    canonical: Option<String>,
    legacy_name: &'static str,
    canonical_name: &'static str,
) -> Result<String, E>
where
    E: de::Error,
{
    match (legacy, canonical) {
        (Some(legacy), Some(canonical)) if legacy == canonical => Ok(canonical),
        (Some(legacy), Some(canonical)) => Err(E::custom(format!(
            "conflicting {legacy_name} and {canonical_name} values: {legacy:?} != {canonical:?}"
        ))),
        (Some(legacy), None) => Ok(legacy),
        (None, Some(canonical)) => Ok(canonical),
        (None, None) => Err(E::missing_field(canonical_name)),
    }
}

impl Serialize for Thread {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let mut state = serializer.serialize_struct("Thread", 41)?;
        state.serialize_field("id", &self.id)?;
        state.serialize_field("threadId", &self.id)?;
        state.serialize_field("sessionId", &self.session_id)?;
        state.serialize_field("runtimeSessionId", &self.session_id)?;
        state.serialize_field("forkedFromId", &self.forked_from_id)?;
        state.serialize_field("preview", &self.preview)?;
        state.serialize_field("ephemeral", &self.ephemeral)?;
        state.serialize_field("modelProvider", &self.model_provider)?;
        state.serialize_field("model", &self.model)?;
        state.serialize_field("reasoningEffort", &self.reasoning_effort)?;
        state.serialize_field("createdAt", &self.created_at)?;
        state.serialize_field("updatedAt", &self.updated_at)?;
        state.serialize_field("lifecycleStatus", &self.lifecycle_status)?;
        state.serialize_field("path", &self.path)?;
        state.serialize_field("cwd", &self.cwd)?;
        state.serialize_field("cliVersion", &self.cli_version)?;
        state.serialize_field("source", &self.source)?;
        state.serialize_field("threadSource", &self.thread_source)?;
        state.serialize_field("agentNickname", &self.agent_nickname)?;
        state.serialize_field("agentRole", &self.agent_role)?;
        state.serialize_field("roleDescription", &self.role_description)?;
        state.serialize_field("gitInfo", &self.git_info)?;
        state.serialize_field("name", &self.name)?;
        state.serialize_field("skills", &self.skills)?;
        state.serialize_field("tokenUsage", &self.token_usage)?;
        state.serialize_field("contextUsage", &self.context_usage)?;
        if let Some(cache_usage) = &self.cache_usage {
            state.serialize_field("cacheUsage", cache_usage)?;
        }
        if let Some(stats) = &self.stats {
            state.serialize_field("stats", stats)?;
        }
        state.serialize_field("turns", &self.turns)?;
        if let Some(items) = &self.active_subscription_items {
            state.serialize_field("activeSubscriptionItems", items)?;
        }
        if let Some(items) = &self.active_command_items {
            state.serialize_field("activeCommandItems", items)?;
        }
        if let Some(pending_input) = &self.pending_input {
            state.serialize_field("pendingInput", pending_input)?;
        }
        state.end()
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct Turn {
    pub id: String,
    /// Thread items currently included in this turn payload.
    #[cfg_attr(feature = "schema-export", schemars(with = "Vec<ThreadItem>"))]
    #[cfg_attr(feature = "schema-export", ts(as = "Vec<ThreadItem>"))]
    pub items: TurnItems,
    /// Describes how much of `items` has been loaded for this turn.
    #[serde(default)]
    pub items_view: TurnItemsView,
    pub status: TurnStatus,
    /// Only populated when the Turn's status is failed.
    pub error: Option<TurnError>,
    /// Unix timestamp (in seconds) when the turn started.
    #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
    pub started_at: Option<i64>,
    /// Unix timestamp (in seconds) when the turn completed.
    #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
    pub completed_at: Option<i64>,
    /// Duration between turn start and completion in milliseconds, if known.
    #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
    pub duration_ms: Option<i64>,
}

/// Copy-on-write list of [`ThreadItem`]s for one [`Turn`].
///
/// `thread/read` reuses a cached turn projection across reads. Sharing the item
/// vector behind an `Arc` turns the cached response copy (`Vec<Turn>::clone`)
/// into per-turn pointer bumps instead of deep-copying every item, while any
/// request that must rewrite a turn (MCP image bounding, command exit
/// reconciliation, init-context restore) copies only the affected turn through
/// `Arc::make_mut`.
///
/// On the wire this is a plain JSON array, identical to `Vec<ThreadItem>`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TurnItems(Arc<Vec<ThreadItem>>);

impl TurnItems {
    /// Take ownership of the items, copying only if the buffer is still shared
    /// with a cached projection or another response.
    pub fn into_vec(self) -> Vec<ThreadItem> {
        Arc::unwrap_or_clone(self.0)
    }

    /// Whether two item lists point at the same backing buffer (no copy has
    /// happened yet). Used by tests to pin the copy-on-write behavior.
    #[doc(hidden)]
    pub fn shares_storage(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl From<Vec<ThreadItem>> for TurnItems {
    fn from(items: Vec<ThreadItem>) -> Self {
        Self(Arc::new(items))
    }
}

impl From<TurnItems> for Vec<ThreadItem> {
    fn from(items: TurnItems) -> Self {
        items.into_vec()
    }
}

impl std::ops::Deref for TurnItems {
    type Target = Vec<ThreadItem>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for TurnItems {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Arc::make_mut(&mut self.0)
    }
}

impl PartialEq<Vec<ThreadItem>> for TurnItems {
    fn eq(&self, other: &Vec<ThreadItem>) -> bool {
        self.0.as_slice() == other.as_slice()
    }
}

impl PartialEq<TurnItems> for Vec<ThreadItem> {
    fn eq(&self, other: &TurnItems) -> bool {
        self.as_slice() == other.0.as_slice()
    }
}

impl IntoIterator for TurnItems {
    type Item = ThreadItem;
    type IntoIter = std::vec::IntoIter<ThreadItem>;

    fn into_iter(self) -> Self::IntoIter {
        self.into_vec().into_iter()
    }
}

impl<'a> IntoIterator for &'a TurnItems {
    type Item = &'a ThreadItem;
    type IntoIter = std::slice::Iter<'a, ThreadItem>;

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl<'a> IntoIterator for &'a mut TurnItems {
    type Item = &'a mut ThreadItem;
    type IntoIter = std::slice::IterMut<'a, ThreadItem>;

    fn into_iter(self) -> Self::IntoIter {
        std::ops::DerefMut::deref_mut(self).iter_mut()
    }
}

impl Serialize for TurnItems {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        self.0.as_slice().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for TurnItems {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        Vec::<ThreadItem>::deserialize(deserializer).map(TurnItems::from)
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Default, Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum TurnItemsView {
    /// `items` was not loaded for this turn. The field is intentionally empty.
    NotLoaded,
    /// `items` contains only a display summary for this turn.
    Summary,
    /// `items` contains every ThreadItem available from persisted app-server history for this turn.
    #[default]
    Full,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnError {
    pub message: String,
    pub codex_error_info: Option<ErrorInfo>,
    #[serde(default)]
    pub additional_details: Option<String>,
}

impl fmt::Display for TurnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TurnError {}

#[cfg(test)]
mod context_usage_knownness_tests {
    use super::*;
    use utils_absolute_path::test_support::PathBufExt;

    #[test]
    fn legacy_and_explicit_knownness_survive_core_to_dto_roundtrip() {
        let legacy = serde_json::json!({
            "totalBytes": 0, "budgetUsedPercent": null,
            "categories": {
                "compact": 0, "skillsMetadata": 0, "concreteSkills": 0,
                "toolsMetadata": 0, "toolCalls": 0, "userMessages": 0,
                "llmMessages": 0, "reasoning": 0
            },
            "loadedSkills": { "loadedCount": 0, "totalCount": null, "skills": [] }
        });
        for known in [None, Some(false), Some(true)] {
            let mut core: CoreThreadContextUsage = serde_json::from_value(legacy.clone()).unwrap();
            assert_eq!(core.budget_tokens, None);
            assert_eq!(core.budget_context_window, None);
            assert_eq!(core.reasoning_bytes_known, None);
            core.reasoning_bytes_known = known;
            let dto = ThreadContextUsage::from(core);
            assert_eq!(dto.reasoning_bytes_known, known);
            let json = serde_json::to_value(&dto).unwrap();
            assert_eq!(json.get("reasoningBytesKnown").is_some(), known.is_some());
            let restored: ThreadContextUsage = serde_json::from_value(json).unwrap();
            assert_eq!(restored, dto);
        }
    }

    #[test]
    fn backend_compact_budget_serializes_exact_snapshot_without_rewriting_api_usage() {
        let mut core: CoreThreadContextUsage = serde_json::from_str(include_str!(
            "../../../../apps/root-worker-prototype/src/testFixtures/compactBudgetUsage.json"
        )).unwrap();
        let dto = ThreadContextUsage::from(core.clone());
        let wire = serde_json::to_value(dto).unwrap();
        assert_eq!(wire["budgetTokens"], 242375);
        assert_eq!(wire["budgetContextWindow"], 500000);
        assert_eq!(wire["budgetUsedPercent"], 48);
        let restored: CoreThreadContextUsage = serde_json::from_value(wire).unwrap();
        assert_eq!(restored, core);
        core.budget_tokens = None;
        core.budget_context_window = None;
        let legacy = serde_json::to_value(ThreadContextUsage::from(core)).unwrap();
        assert!(legacy.get("budgetTokens").is_none());
        assert!(legacy.get("budgetContextWindow").is_none());
    }

    fn sample_thread() -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "openai".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::NotLoaded,
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "test".to_string(),
            source: ThreadOrigin::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    #[test]
    fn pending_input_round_trips_and_omits_when_absent() {
        let mut thread = sample_thread();
        thread.pending_input = Some(ThreadPendingInput {
            count: 1,
            items: vec![ThreadPendingInputItem {
                id: "q-1".to_string(),
                preview: "queued".to_string(),
                queued_at_ms: 1_700_000_000_000,
            }],
        });
        let wire = serde_json::to_value(&thread).unwrap();
        assert_eq!(wire["pendingInput"]["count"], 1);
        assert_eq!(
            wire["pendingInput"]["items"][0]["queuedAtMs"],
            1_700_000_000_000_i64
        );
        let restored: Thread = serde_json::from_value(wire).unwrap();
        assert_eq!(restored, thread);

        // Absent field must stay absent on the wire and deserialize to `None`,
        // so older snapshots keep reading back unchanged.
        let wire = serde_json::to_value(sample_thread()).unwrap();
        assert!(wire.get("pendingInput").is_none());
        let restored: Thread = serde_json::from_value(wire).unwrap();
        assert_eq!(restored.pending_input, None);
    }

    fn turn_with(items: Vec<ThreadItem>) -> Turn {
        Turn {
            id: "turn-1".to_string(),
            items: items.into(),
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    fn plan(id: &str) -> ThreadItem {
        ThreadItem::Plan {
            id: id.to_string(),
            text: format!("plan {id}"),
        }
    }

    #[test]
    fn turn_items_clone_shares_storage_and_mutation_copies_once() {
        let turn = turn_with(vec![plan("a"), plan("b")]);
        let mut cloned = turn.clone();
        assert!(
            turn.items.shares_storage(&cloned.items),
            "cloning a Turn must share the item buffer, not deep-copy it"
        );

        // Any mutation of the clone must leave the original untouched and stop
        // sharing storage afterwards.
        cloned.items.push(plan("c"));
        assert!(!turn.items.shares_storage(&cloned.items));
        assert_eq!(turn.items.len(), 2);
        assert_eq!(cloned.items.len(), 3);

        // A second clone from the mutated turn shares the new buffer.
        let clone_of_clone = cloned.clone();
        assert!(cloned.items.shares_storage(&clone_of_clone.items));
        assert_eq!(clone_of_clone.items, cloned.items);
    }

    #[test]
    fn turn_items_into_vec_unwraps_last_reference_without_copy() {
        let turn = turn_with(vec![plan("a")]);
        let expected = turn.items.clone();
        let shared = turn.clone();
        assert!(shared.items.shares_storage(&expected));

        // While another owner exists the buffer must be copied out.
        let copied = expected.into_vec();
        assert_eq!(copied, shared.items.as_slice());

        // Dropping the other owner leaves the last reference unwrappable.
        let owned = shared.items.into_vec();
        assert_eq!(owned, vec![plan("a")]);
    }

    #[test]
    fn turn_items_serializes_as_plain_array_and_round_trips() {
        let turn = turn_with(vec![plan("a"), plan("b")]);
        let wire = serde_json::to_value(&turn).unwrap();
        assert!(wire["items"].is_array(), "items must serialize as an array");
        assert_eq!(wire["items"].as_array().unwrap().len(), 2);

        let restored: Turn = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(restored, turn);
        assert_eq!(
            serde_json::to_value(&restored).unwrap(),
            wire,
            "round-tripping a Turn must preserve its wire shape"
        );

        // Legacy payloads with a plain `items: []` array still deserialize.
        let legacy: Turn = serde_json::from_value(serde_json::json!({
            "id": "turn-legacy",
            "items": [],
            "status": "completed"
        }))
        .unwrap();
        assert!(legacy.items.is_empty());
        assert_eq!(legacy.items_view, TurnItemsView::Full);
    }

    #[test]
    fn turn_items_compare_by_value_against_vec() {
        let items = vec![plan("a"), plan("b")];
        let turn_items = TurnItems::from(items.clone());
        assert_eq!(turn_items, items);
        assert_eq!(items, turn_items);
        assert_ne!(turn_items, vec![plan("a")]);
    }

}

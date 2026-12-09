use std::collections::BTreeMap;

use utils_absolute_path::AbsolutePathBuf;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentsToml {
    /// Deprecated compatibility alias for MultiAgentV2 thread fanout.
    /// Prefer `features.multi_agent_v2.max_concurrent_threads_per_session`.
    /// When set, this value maps to spawned agent threads and the v2 session
    /// cap is normalized to this value plus the root thread.
    #[schemars(range(min = 1))]
    pub max_threads: Option<usize>,
    /// Maximum nesting depth allowed for spawned agent threads.
    /// Root sessions start at depth 0.
    #[schemars(range(min = 1))]
    pub max_depth: Option<i32>,
    /// Default maximum runtime in seconds for agent job workers.
    #[schemars(range(min = 1))]
    pub job_max_runtime_seconds: Option<u64>,
    /// Whether to record a model-visible message when an agent turn is interrupted.
    /// Defaults to true.
    pub interrupt_message: Option<bool>,

    /// How long a thread may stay unloaded-idle before app-server tears down
    /// its session (which also stops the MCP child processes that session
    /// owns). The timer only starts once the thread has no subscribers and no
    /// active turn.
    ///
    /// Defaults to 1800 seconds (30 minutes), which matches the previous
    /// hard-coded behavior. A lower value frees memory sooner but makes the
    /// next read of that thread pay a full session spawn again.
    ///
    /// `0` is rejected: "unload immediately" would make an idle thread
    /// unreachable in practice. Use a large value to approximate "never".
    #[schemars(range(min = 1))]
    pub thread_idle_unload_sec: Option<u64>,

    /// How long an MCP server child may go without serving a tool/resource
    /// request before the session releases it. The child is restarted on the
    /// next request, which pays the cold `initialize` + `tools/list` cost.
    ///
    /// Defaults to 0, which disables idle release: a server stays connected
    /// until its thread is unloaded (`thread_idle_unload_sec` already closes
    /// every MCP client for an abandoned thread). The window is mainly useful
    /// for deployments with many heavy, cold-starting MCP servers; set a
    /// positive value to re-enable it.
    pub mcp_idle_release_sec: Option<u64>,

    /// How often the session scans for idle MCP servers.
    ///
    /// Defaults to 60 seconds. It also sets how quickly an idle release is
    /// noticed. `mcp_child_idle` only logs state transitions, so this interval
    /// does not multiply log volume.
    #[schemars(range(min = 1))]
    pub mcp_idle_scan_sec: Option<u64>,

    /// Per-server override for `mcp_idle_release_sec`, keyed by MCP server
    /// name.
    ///
    /// Cold-start cost differs by orders of magnitude across servers (an
    /// in-process browser helper starts in ~5ms; a Node server that loads a
    /// full tool catalog can take seconds), so a single global window is
    /// either wasteful for cheap servers or too aggressive for expensive
    /// ones. A server missing from this map uses `mcp_idle_release_sec`.
    ///
    /// `0` disables idle release for that server only.
    pub mcp_idle_release_sec_by_server: Option<BTreeMap<String, u64>>,

    /// User-defined role declarations keyed by role name.
    ///
    /// Example:
    /// ```toml
    /// [agents.researcher]
    /// description = "Research-focused role."
    /// config_file = "./agents/researcher.toml"
    /// nickname_candidates = ["Herodotus", "Ibn Battuta"]
    /// ```
    #[serde(default, flatten)]
    pub roles: BTreeMap<String, AgentRoleToml>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub struct AgentRoleToml {
    /// Human-facing role documentation used in spawn tool guidance.
    /// Required unless supplied by the referenced agent role file.
    pub description: Option<String>,

    /// Path to a role-specific config layer.
    /// Relative paths are resolved relative to the `config.toml` that defines them.
    pub config_file: Option<AbsolutePathBuf>,

    /// Candidate nicknames for agents spawned with this role.
    pub nickname_candidates: Option<Vec<String>>,
}

#[derive(Serialize, Deserialize, Debug, Clone, JsonSchema, TS)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum RolloutItem {
    SessionMeta(SessionMetaLine),
    ResponseItem(ResponseItem),
    Compacted(CompactedItem),
    TurnContext(TurnContextItem),
    EventMsg(EventMsg),
}

#[derive(Serialize, Deserialize, Clone, Debug, JsonSchema, TS)]
pub struct CompactedItem {
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement_history: Option<Vec<ResponseItem>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_replacement_history_len: Option<usize>,
}

impl From<CompactedItem> for ResponseItem {
    fn from(value: CompactedItem) -> Self {
        ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: value.message,
            }],
            phase: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
pub struct TurnContextNetworkItem {
    pub allowed_domains: Vec<String>,
    pub denied_domains: Vec<String>,
}

#[derive(Default, Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
pub struct InitContextSnapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub developer_sections: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub contextual_user_sections: Vec<String>,
    /// Canonical display projection prepared from the same assembled
    /// ResponseItems. Older rollouts omit this and retain heuristic fallback.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared_display_item: Option<crate::items::InjectedContextItem>,
    /// Additive typed description of the exact assembly that produced the
    /// model-visible response items and the prepared display projection.
    /// Legacy snapshots omit this; callers must not infer it by parsing text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assembly: Option<InjectedContextEnvelope>,
}

impl InitContextSnapshot {
    pub fn is_empty(&self) -> bool {
        self.developer_sections.is_empty()
            && self.contextual_user_sections.is_empty()
            && self.prepared_display_item.is_none()
            && self.assembly.is_none()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InjectedContextEnvelope {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub injection_reason: Option<String>,
    pub sections: Vec<crate::items::InjectedContextSection>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum InitContextStructured {
    Tools { tools: Vec<InitContextToolFact> },
    Permissions(InitContextPermissionsFact),
    Apps(InitContextAppsFact),
    Skills(InitContextSkillsFact),
    Workflows(InitContextWorkflowsFact),
    AgentRole(InitContextAgentRoleFact),
    Environment(InitContextEnvironmentFact),
    RuntimeActivity(InitContextRuntimeActivityFact),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextPermissionsFact {
    pub approval_policy: String,
    pub sandbox_policy: String,
    pub network_access: bool,
    pub writable_roots: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub approvals_reviewer: Option<String>,
    pub exec_permission_approvals: bool,
    pub request_permissions_tool: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextAppsFact {
    pub available: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextSkillsFact {
    pub skills: Vec<InitContextSkillFact>,
    pub root_aliases: Vec<String>,
    pub total_count: usize,
    pub omitted_count: usize,
    pub truncated_description_chars: usize,
    pub truncated_description_count: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextSkillFact {
    pub name: String,
    pub description: String,
    pub path: String,
    pub scope: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextWorkflowFact {
    pub id: String,
    pub name: String,
    pub description: String,
    pub source: String,
    pub when_to_use: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextWorkflowsFact {
    pub workflows: Vec<InitContextWorkflowFact>,
    pub omitted_count: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextAgentRoleFact {
    /// Role name, when the thread recorded one. Threads whose role was set
    /// only through `update_role` carry a description and instructions but no
    /// role name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// One-line role description captured on the thread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextEnvironmentFact {
    pub environments: Vec<InitContextEnvironmentEntryFact>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<InitContextNetworkFact>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextEnvironmentEntryFact {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub cwd: String,
    pub shell: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextNetworkFact {
    pub allowed_domains: Vec<String>,
    pub denied_domains: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextRuntimeActivityFact {
    pub running_commands: Vec<InitContextRunningCommandFact>,
    pub active_subscription_count: usize,
    pub pending_poll_event_source_count: usize,
    pub pending_poll_event_item_count: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextRunningCommandFact {
    pub command_id: i32,
    pub call_id: String,
    pub label: String,
    pub tty: bool,
    pub notify_on: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_output_tail: Option<String>,
    pub output_truncated: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "camelCase")]
pub struct InitContextToolFact {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub namespace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub description: Option<String>,
    pub audit_json: Value,
    pub input_schema: InitContextToolInputSchema,
}

impl<'de> Deserialize<'de> for InitContextToolFact {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct WireToolFact {
            #[serde(default)]
            namespace: Option<String>,
            #[serde(default)]
            name: Option<String>,
            #[serde(default)]
            description: Option<String>,
            audit_json: Value,
            input_schema: InitContextToolInputSchema,
        }

        let wire = WireToolFact::deserialize(deserializer)?;
        let tool_type = wire.audit_json.get("type").and_then(Value::as_str);
        let audit_name = wire.audit_json.get("name").and_then(Value::as_str);
        let namespace = wire.namespace.or_else(|| match tool_type {
            Some("function" | "tool_search" | "custom") => Some("functions".to_string()),
            // A namespace specification is a provider container rather than a callable
            // nested tool. Its own name remains canonical without a duplicated prefix.
            Some("namespace") | None => None,
            Some(_) => Some("hosted".to_string()),
        });
        let name = wire
            .name
            .or_else(|| audit_name.or(tool_type).map(ToOwned::to_owned));
        let description = wire.description.or_else(|| {
            wire.audit_json
                .get("description")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned)
        });

        Ok(Self {
            namespace,
            name,
            description,
            audit_json: wire.audit_json,
            input_schema: wire.input_schema,
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, JsonSchema, TS)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum InitContextToolInputSchema {
    Complete { schema: Value, captured_bytes: usize },
    OmittedDueToSize { captured_bytes: usize, max_bytes: usize },
    Unavailable,
}

pub(crate) fn deserialize_known_init_context_structured<'de, D>(
    deserializer: D,
) -> Result<Option<InitContextStructured>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<Value>::deserialize(deserializer)?;
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(tag) = value.get("type").and_then(Value::as_str) else {
        return Ok(None);
    };
    const KNOWN: &[&str] = &[
        "tools", "permissions", "apps", "skills", "workflows", "agentRole",
        "environment", "runtimeActivity",
    ];
    if !KNOWN.contains(&tag) {
        return Ok(None);
    }
    if tag == "tools" {
        // The Value above preserves normalization and duplicate-key semantics.
        // Avoid buffering this owned payload through the outer tagged enum.
        #[derive(Deserialize)]
        struct ToolsPayload {
            tools: Vec<InitContextToolFact>,
        }
        return serde_json::from_value::<ToolsPayload>(value)
            .map(|payload| Some(InitContextStructured::Tools { tools: payload.tools }))
            .map_err(serde::de::Error::custom);
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod owned_tools_compat {
    use super::InitContextStructured;
    use crate::items::InjectedContextSection;
    use serde::Deserialize;

    include!("../test_fixtures/structured_tools_compat.rs");
}

#[cfg(test)]
mod init_context_assembly_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_snapshot_without_assembly_remains_readable() {
        let snapshot: InitContextSnapshot = serde_json::from_value(json!({
            "developer_sections": ["legacy"]
        }))
        .expect("legacy snapshot");
        assert_eq!(snapshot.developer_sections, vec!["legacy"]);
        assert!(snapshot.assembly.is_none());
    }

    #[test]
    fn unknown_structured_tag_is_ignored_without_dropping_section() {
        let section: crate::items::InjectedContextSection = serde_json::from_value(json!({
            "id": "assembly:0",
            "kind": "future",
            "channel": "developer",
            "placement": "initialContext",
            "order": 0,
            "label": "Future",
            "text": "exact bytes",
            "structured": {"type": "futureShape", "payload": {"keptElsewhere": true}}
        }))
        .expect("forward compatible section");
        assert_eq!(section.text, "exact bytes");
        assert!(section.structured.is_none());
    }

    #[test]
    fn malformed_known_structured_tag_is_rejected() {
        let error = serde_json::from_value::<crate::items::InjectedContextSection>(json!({
            "kind": "tools",
            "channel": "developer",
            "placement": "initialContext",
            "order": 0,
            "label": "Tools",
            "text": "[]",
            "structured": {"type": "tools", "tools": "not-an-array"}
        }))
        .expect_err("known malformed payload must fail");
        assert!(error.to_string().contains("sequence"));
    }

    #[test]
    fn known_tools_structured_payload_round_trips() {
        let section = crate::items::InjectedContextSection {
            id: Some("assembly:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("initialContext".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "[]".to_string(),
            structured: Some(InitContextStructured::Tools {
                tools: vec![InitContextToolFact {
                    namespace: Some("hosted".to_string()),
                    name: Some("opaque".to_string()),
                    description: None,
                    audit_json: json!({"type": "future_tool", "name": "opaque"}),
                    input_schema: InitContextToolInputSchema::Unavailable,
                }],
            }),
        };
        let encoded = serde_json::to_value(&section).expect("serialize known payload");
        let decoded: crate::items::InjectedContextSection =
            serde_json::from_value(encoded).expect("deserialize known payload");
        assert_eq!(decoded, section);
    }

    #[test]
    fn legacy_tool_fact_restores_missing_display_fields_without_rewriting_typed_facts() {
        let legacy: InitContextToolFact = serde_json::from_value(json!({
            "auditJson": {
                "type": "function",
                "name": "spawn_agent",
                "description": "Spawn an agent.",
                "parameters": {
                    "type": "object",
                    "properties": {"task_name": {"type": "string"}},
                    "required": ["task_name"]
                }
            },
            "inputSchema": {
                "status": "complete",
                "schema": {
                    "type": "object",
                    "properties": {"task_name": {"type": "string"}},
                    "required": ["task_name"]
                },
                "captured_bytes": 123
            }
        }))
        .expect("legacy tool fact");
        assert_eq!(legacy.namespace.as_deref(), Some("functions"));
        assert_eq!(legacy.name.as_deref(), Some("spawn_agent"));
        assert_eq!(legacy.description.as_deref(), Some("Spawn an agent."));
        assert_eq!(
            legacy.input_schema,
            InitContextToolInputSchema::Complete {
                schema: json!({
                    "type": "object",
                    "properties": {"task_name": {"type": "string"}},
                    "required": ["task_name"]
                }),
                captured_bytes: 123,
            }
        );

        let typed: InitContextToolFact = serde_json::from_value(json!({
            "namespace": "persisted",
            "name": "persisted_name",
            "description": "Persisted description.",
            "auditJson": {
                "type": "function",
                "name": "audit_name",
                "description": "Audit description."
            },
            "inputSchema": {"status": "unavailable"}
        }))
        .expect("typed tool fact");
        assert_eq!(typed.namespace.as_deref(), Some("persisted"));
        assert_eq!(typed.name.as_deref(), Some("persisted_name"));
        assert_eq!(
            typed.description.as_deref(),
            Some("Persisted description.")
        );
        assert_eq!(
            typed.input_schema,
            InitContextToolInputSchema::Unavailable
        );
    }

    #[test]
    fn legacy_namespace_and_hosted_tool_facts_restore_canonical_names() {
        let namespace: InitContextToolFact = serde_json::from_value(json!({
            "auditJson": {
                "type": "namespace",
                "name": "mcp__computer_use__",
                "description": "Computer Use tools.",
                "tools": [{"type": "function", "name": "computer_act"}]
            },
            "inputSchema": {"status": "unavailable"}
        }))
        .expect("legacy namespace fact");
        assert_eq!(namespace.namespace, None);
        assert_eq!(namespace.name.as_deref(), Some("mcp__computer_use__"));
        assert_eq!(
            namespace.description.as_deref(),
            Some("Computer Use tools.")
        );

        let hosted: InitContextToolFact = serde_json::from_value(json!({
            "auditJson": {"type": "web_search"},
            "inputSchema": {
                "status": "omittedDueToSize",
                "captured_bytes": 70000,
                "max_bytes": 65536
            }
        }))
        .expect("legacy hosted fact");
        assert_eq!(hosted.namespace.as_deref(), Some("hosted"));
        assert_eq!(hosted.name.as_deref(), Some("web_search"));
        assert_eq!(
            hosted.input_schema,
            InitContextToolInputSchema::OmittedDueToSize {
                captured_bytes: 70000,
                max_bytes: 65536,
            }
        );
    }

    #[test]
    fn known_agent_role_payload_round_trips_without_instruction_text() {
        let section = crate::items::InjectedContextSection {
            id: None,
            kind: "agentRole".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("initialContext".to_string()),
            order: Some(0),
            label: "Agent Role".to_string(),
            text: "# Agent Role: reviewer\n\nDo the review.".to_string(),
            structured: Some(InitContextStructured::AgentRole(
                InitContextAgentRoleFact {
                    name: Some("reviewer".to_string()),
                    description: Some("Reviews changes for correctness.".to_string()),
                },
            )),
        };
        let encoded = serde_json::to_value(&section).expect("serialize agent role");
        assert_eq!(
            encoded["structured"]["name"],
            serde_json::Value::String("reviewer".to_string())
        );
        assert_eq!(
            encoded["structured"]["description"],
            serde_json::Value::String("Reviews changes for correctness.".to_string())
        );
        assert!(encoded["structured"].get("instructions").is_none());
        let decoded: crate::items::InjectedContextSection =
            serde_json::from_value(encoded).expect("deserialize agent role");
        assert_eq!(decoded, section);
    }

    #[test]
    fn legacy_agent_role_payload_with_source_and_without_description_deserializes() {
        // Older rollouts carried a `source` file path and no description.
        let legacy = serde_json::json!({
            "kind": "agentRole",
            "label": "Agent Role",
            "text": "# Agent Role: reviewer\n\nDo the review.",
            "structured": {
                "type": "agentRole",
                "name": "reviewer",
                "source": "/roles/reviewer.agent.md",
            },
        });
        let decoded: crate::items::InjectedContextSection =
            serde_json::from_value(legacy).expect("deserialize legacy agent role");
        assert_eq!(
            decoded.structured,
            Some(InitContextStructured::AgentRole(
                InitContextAgentRoleFact {
                    name: Some("reviewer".to_string()),
                    description: None,
                }
            ))
        );
    }

    #[test]
    fn durable_only_agent_role_payload_omits_name() {
        let section = crate::items::InjectedContextSection {
            id: None,
            kind: "agentRole".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("initialContext".to_string()),
            order: Some(0),
            label: "Agent Role".to_string(),
            text: "# Agent Role: Owns the feature.\n\nOwn it.".to_string(),
            structured: Some(InitContextStructured::AgentRole(
                InitContextAgentRoleFact {
                    name: None,
                    description: Some("Owns the feature.".to_string()),
                },
            )),
        };
        let encoded = serde_json::to_value(&section).expect("serialize agent role");
        assert!(encoded["structured"].get("name").is_none());
        let decoded: crate::items::InjectedContextSection =
            serde_json::from_value(encoded).expect("deserialize agent role");
        assert_eq!(decoded, section);
    }
}

/// Persist once per real user turn after computing that turn's model-visible
/// context updates, and again after mid-turn compaction when replacement
/// history re-establishes full context, so resume/fork replay can recover the
/// latest durable baseline.
#[derive(Serialize, Deserialize, Clone, Debug, JsonSchema, TS)]
pub struct TurnContextItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    pub cwd: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
    pub approval_policy: AskForApproval,
    pub sandbox_policy: SandboxPolicy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_profile: Option<PermissionProfile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<TurnContextNetworkItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_system_sandbox_policy: Option<FileSystemSandboxPolicy>,
    pub model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub personality: Option<Personality>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collaboration_mode: Option<CollaborationMode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<ReasoningEffortConfig>,
    pub summary: ReasoningSummaryConfig,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_instructions: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub developer_instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init_context_snapshot: Option<InitContextSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub final_output_json_schema: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncation_policy: Option<TruncationPolicy>,
}

impl TurnContextItem {
    pub fn permission_profile(&self) -> PermissionProfile {
        self.permission_profile.clone().unwrap_or_else(|| {
            let file_system_sandbox_policy =
                self.file_system_sandbox_policy.clone().unwrap_or_else(|| {
                    FileSystemSandboxPolicy::from_legacy_sandbox_policy_for_cwd(
                        &self.sandbox_policy,
                        &self.cwd,
                    )
                });
            PermissionProfile::from_runtime_permissions_with_enforcement(
                SandboxEnforcement::from_legacy_sandbox_policy(&self.sandbox_policy),
                &file_system_sandbox_policy,
                NetworkSandboxPolicy::from(&self.sandbox_policy),
            )
        })
    }
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(tag = "mode", content = "limit", rename_all = "snake_case")]
pub enum TruncationPolicy {
    Bytes(usize),
    Tokens(usize),
}

impl From<crate::openai_models::TruncationPolicyConfig> for TruncationPolicy {
    fn from(config: crate::openai_models::TruncationPolicyConfig) -> Self {
        match config.mode {
            crate::openai_models::TruncationMode::Bytes => Self::Bytes(config.limit as usize),
            crate::openai_models::TruncationMode::Tokens => Self::Tokens(config.limit as usize),
        }
    }
}

impl TruncationPolicy {
    pub fn token_budget(&self) -> usize {
        match self {
            TruncationPolicy::Bytes(bytes) => {
                usize::try_from(utils_string::approx_tokens_from_byte_count(*bytes))
                    .unwrap_or(usize::MAX)
            }
            TruncationPolicy::Tokens(tokens) => *tokens,
        }
    }

    pub fn byte_budget(&self) -> usize {
        match self {
            TruncationPolicy::Bytes(bytes) => *bytes,
            TruncationPolicy::Tokens(tokens) => {
                utils_string::approx_bytes_for_tokens(*tokens)
            }
        }
    }
}

impl Mul<f64> for TruncationPolicy {
    type Output = Self;

    fn mul(self, multiplier: f64) -> Self::Output {
        match self {
            TruncationPolicy::Bytes(bytes) => {
                TruncationPolicy::Bytes((bytes as f64 * multiplier).ceil() as usize)
            }
            TruncationPolicy::Tokens(tokens) => {
                TruncationPolicy::Tokens((tokens as f64 * multiplier).ceil() as usize)
            }
        }
    }
}

#[derive(Serialize, Deserialize, Clone, JsonSchema)]
pub struct RolloutLine {
    pub timestamp: String,
    #[serde(flatten)]
    pub item: RolloutItem,
}

#[derive(Serialize, Deserialize, Clone, Debug, JsonSchema, TS)]
pub struct GitInfo {
    /// Current commit hash (SHA)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit_hash: Option<GitSha>,
    /// Current branch name
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// Repository URL (if available from remote)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository_url: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReviewDelivery {
    Inline,
    Detached,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(tag = "type")]
pub enum ReviewTarget {
    /// Review the working tree: staged, unstaged, and untracked files.
    UncommittedChanges,

    /// Review changes between the current branch and the given base branch.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    BaseBranch { branch: String },

    /// Review the changes introduced by a specific commit.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Commit {
        sha: String,
        /// Optional human-readable label (e.g., commit subject) for UIs.
        title: Option<String>,
    },

    /// Arbitrary instructions provided by the user.
    #[serde(rename_all = "camelCase")]
    #[ts(rename_all = "camelCase")]
    Custom { instructions: String },
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
/// Review request sent to the review session.
pub struct ReviewRequest {
    pub target: ReviewTarget,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub user_facing_hint: Option<String>,
}

/// Structured review result produced by a child review session.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
pub struct ReviewOutputEvent {
    pub findings: Vec<ReviewFinding>,
    pub overall_correctness: String,
    pub overall_explanation: String,
    pub overall_confidence_score: f32,
}

impl Default for ReviewOutputEvent {
    fn default() -> Self {
        Self {
            findings: Vec::new(),
            overall_correctness: String::default(),
            overall_explanation: String::default(),
            overall_confidence_score: 0.0,
        }
    }
}

/// A single review finding describing an observed issue or recommendation.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
pub struct ReviewFinding {
    pub title: String,
    pub body: String,
    pub confidence_score: f32,
    pub priority: i32,
    pub code_location: ReviewCodeLocation,
}

/// Location of the code related to a review finding.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
pub struct ReviewCodeLocation {
    pub absolute_file_path: PathBuf,
    pub line_range: ReviewLineRange,
}

/// Inclusive line range in a file associated with the finding.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
pub struct ReviewLineRange {
    pub start: u32,
    pub end: u32,
}

#[derive(
    Debug, Clone, Copy, Display, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum ExecCommandSource {
    #[default]
    Agent,
    UserShell,
    UnifiedExecStartup,
    UnifiedExecInteraction,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExecCommandStatus {
    Completed,
    Failed,
    Declined,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExecCommandNotifyOn {
    Output,
    Exit,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct ExecCommandBeginEvent {
    /// Identifier so this can be paired with the ExecCommandEnd event.
    pub call_id: String,
    /// Identifier for the underlying PTY process (when available).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub process_id: Option<String>,
    /// Turn ID that this command belongs to.
    pub turn_id: String,
    #[serde(default)]
    pub started_at_ms: i64,
    /// The command to be executed.
    pub command: Vec<String>,
    /// The command's working directory if not the default cwd for the agent.
    pub cwd: AbsolutePathBuf,
    pub parsed_cmd: Vec<ParsedCommand>,
    /// Where the command originated. Defaults to Agent for backward compatibility.
    #[serde(default)]
    pub source: ExecCommandSource,
    /// Raw input sent to a unified exec session (if this is an interaction event).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub interaction_input: Option<String>,
    /// Notification policy requested by exec_command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notify_on: Option<ExecCommandNotifyOn>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct ExecCommandEndEvent {
    /// Identifier for the ExecCommandBegin that finished.
    pub call_id: String,
    /// Identifier for the underlying PTY process (when available).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub process_id: Option<String>,
    /// Turn ID that this command belongs to.
    pub turn_id: String,
    #[serde(default)]
    pub completed_at_ms: i64,
    /// The command that was executed.
    pub command: Vec<String>,
    /// The command's working directory if not the default cwd for the agent.
    pub cwd: AbsolutePathBuf,
    pub parsed_cmd: Vec<ParsedCommand>,
    /// Where the command originated. Defaults to Agent for backward compatibility.
    #[serde(default)]
    pub source: ExecCommandSource,
    /// Raw input sent to a unified exec session (if this is an interaction event).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub interaction_input: Option<String>,
    /// Notification policy requested by exec_command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub notify_on: Option<ExecCommandNotifyOn>,

    /// Captured stdout
    pub stdout: String,
    /// Captured stderr
    pub stderr: String,
    /// Captured aggregated output
    #[serde(default)]
    pub aggregated_output: String,
    /// The command's exit code.
    pub exit_code: i32,
    /// The duration of the command execution.
    #[ts(type = "string")]
    pub duration: Duration,
    /// Formatted output from the command, as seen by the model.
    pub formatted_output: String,
    /// Completion status for this command execution.
    pub status: ExecCommandStatus,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct ViewImageToolCallEvent {
    /// Identifier for the originating tool call.
    pub call_id: String,
    /// Local filesystem path provided to the tool.
    pub path: AbsolutePathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum ExecOutputStream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
pub struct ExecCommandOutputDeltaEvent {
    /// Identifier for the ExecCommandBegin that produced this chunk.
    pub call_id: String,
    /// Identifier for the live PTY process, when the command remains
    /// attachable after the initial tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub process_id: Option<String>,
    /// Monotonic output sequence for this command when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sequence: Option<u64>,
    /// Whether this output delta also woke the model as a command notification.
    #[serde(default)]
    pub generates_notification: bool,
    /// Timestamp when this output notification was created.
    #[serde(default)]
    pub created_at_ms: i64,
    /// Which stream produced this chunk.
    pub stream: ExecOutputStream,
    /// Raw bytes from the stream (may not be valid UTF-8).
    #[serde(with = "base64_bytes_serde")]
    #[schemars(with = "String")]
    #[ts(type = "string")]
    pub chunk: Vec<u8>,
    /// Incrementally decoded display text for this byte chunk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub delta: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, JsonSchema, TS)]
pub struct TerminalInteractionEvent {
    /// Identifier for the ExecCommandBegin that produced this chunk.
    pub call_id: String,
    /// Process id associated with the running command.
    pub process_id: String,
    /// Stdin sent to the running session.
    pub stdin: String,
}

mod base64_bytes_serde {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::Deserialize;
    use serde::Deserializer;
    use serde::Serializer;
    use serde::de::Error as _;

    pub(crate) fn serialize<S>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&STANDARD.encode(bytes))
    }

    pub(crate) fn deserialize<'de, D>(deserializer: D) -> Result<Vec<u8>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = String::deserialize(deserializer)?;
        STANDARD.decode(encoded).map_err(D::Error::custom)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct DeprecationNoticeEvent {
    /// Concise summary of what is deprecated.
    pub summary: String,
    /// Optional extra guidance, such as migration steps or rationale.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct ThreadRolledBackEvent {
    /// Number of user turns that were removed from context.
    pub num_turns: u32,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct StreamErrorEvent {
    pub message: String,
    #[serde(default)]
    pub codex_error_info: Option<ErrorInfo>,
    /// Optional details about the underlying stream failure (often the same
    /// human-readable message that is surfaced as the terminal error if retries
    /// are exhausted).
    #[serde(default)]
    pub additional_details: Option<String>,
}

/// Source of the upcoming retry wait.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema, TS, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RetryAttemptSource {
    /// Local exponential backoff (base doubling with jitter).
    Backoff,
    /// A server-provided `Retry-After`, which takes priority over the local cap.
    RetryAfter,
}

/// Which layer scheduled the upcoming retry.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, JsonSchema, TS, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum RetryAttemptScope {
    /// Transport-level retry before the response stream started (connect,
    /// response headers, or the first SSE/WS event).
    Request,
    /// Retry after the response stream had started.
    #[default]
    Stream,
}

/// Typed projection of an upcoming automatic retry, emitted before the wait.
///
/// This is the authoritative source for the client retry card: attempt/limit,
/// the planned delay and when the next attempt fires, and whether the wait came
/// from local backoff or a server `Retry-After`. Clients must not infer any of
/// these fields themselves.
#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct RetryAttemptEvent {
    /// The turn this retry belongs to.
    pub turn_id: String,
    /// Which layer scheduled the retry. Defaults to `stream` so old rollouts
    /// and senders without the field keep their previous meaning.
    #[serde(default)]
    pub scope: RetryAttemptScope,
    /// 1-based ordinal of the upcoming retry (the first retry is 1).
    pub attempt: u64,
    /// Planned wait before the next attempt, in milliseconds.
    pub delay_ms: u64,
    /// Unix timestamp (milliseconds) at which the next attempt will fire.
    pub next_attempt_at_ms: i64,
    /// Where the wait came from.
    pub source: RetryAttemptSource,
    /// Base backoff delay in milliseconds (`DEFAULT_RETRY_BASE_DELAY`).
    pub base_delay_ms: u64,
    /// Backoff cap in milliseconds (`DEFAULT_RETRY_MAX_DELAY`).
    pub max_delay_ms: u64,
    /// Server `Retry-After` in milliseconds, when `source` is `RetryAfter`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
    /// Configured retry limit. `None` means no retry limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct PatchApplyBeginEvent {
    /// Identifier so this can be paired with the PatchApplyEnd event.
    pub call_id: String,
    /// Turn ID that this patch belongs to.
    /// Uses `#[serde(default)]` for backwards compatibility.
    #[serde(default)]
    pub turn_id: String,
    /// If true, there was no ApplyPatchApprovalRequest for this patch.
    pub auto_approved: bool,
    /// The changes to be applied.
    pub changes: HashMap<PathBuf, FileChange>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct PatchApplyUpdatedEvent {
    /// Identifier for the originating `apply_patch` tool call.
    pub call_id: String,
    #[serde(default)]
    pub turn_id: String,
    /// Structured file changes parsed from the model-generated patch input so far.
    pub changes: HashMap<PathBuf, FileChange>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct PatchApplyEndEvent {
    /// Identifier for the PatchApplyBegin that finished.
    pub call_id: String,
    /// Turn ID that this patch belongs to.
    /// Uses `#[serde(default)]` for backwards compatibility.
    #[serde(default)]
    pub turn_id: String,
    /// Captured stdout (summary printed by apply_patch).
    pub stdout: String,
    /// Captured stderr (parser errors, IO failures, etc.).
    pub stderr: String,
    /// Whether the patch was applied successfully.
    pub success: bool,
    /// The changes that were applied (mirrors PatchApplyBeginEvent::changes).
    #[serde(default)]
    pub changes: HashMap<PathBuf, FileChange>,
    /// Completion status for this patch application.
    pub status: PatchApplyStatus,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum PatchApplyStatus {
    Completed,
    Failed,
    Declined,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct TurnDiffEvent {
    pub unified_diff: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct McpStartupUpdateEvent {
    /// Server name being started.
    pub server: String,
    /// Current startup status.
    pub status: McpStartupStatus,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case", tag = "state")]
#[ts(rename_all = "snake_case", tag = "state")]
pub enum McpStartupStatus {
    Starting,
    Ready,
    Failed { error: String },
    Cancelled,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS, Default)]
pub struct McpStartupCompleteEvent {
    pub ready: Vec<String>,
    pub failed: Vec<McpStartupFailure>,
    pub cancelled: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, JsonSchema, TS)]
pub struct McpStartupFailure {
    pub server: String,
    pub error: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum McpAuthStatus {
    Unsupported,
    NotLoggedIn,
    BearerToken,
    OAuth,
}

impl fmt::Display for McpAuthStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            McpAuthStatus::Unsupported => "Unsupported",
            McpAuthStatus::NotLoggedIn => "Not logged in",
            McpAuthStatus::BearerToken => "Bearer token",
            McpAuthStatus::OAuth => "OAuth",
        };
        f.write_str(text)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "lowercase")]
#[ts(rename_all = "lowercase")]
pub enum Product {
    #[serde(alias = "CHATGPT")]
    Chatgpt,
    #[serde(alias = "CODEX")]
    Codex,
    #[serde(alias = "ATLAS")]
    Atlas,
}
impl Product {
    pub fn to_app_platform(self) -> &'static str {
        match self {
            Self::Chatgpt => "chat",
            Self::Codex => "codex",
            Self::Atlas => "atlas",
        }
    }

    pub fn from_session_source_name(value: &str) -> Option<Self> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "chatgpt" => Some(Self::Chatgpt),
            "codex" => Some(Self::Codex),
            "atlas" => Some(Self::Atlas),
            _ => None,
        }
    }

    pub fn matches_product_restriction(&self, products: &[Product]) -> bool {
        products.is_empty() || products.contains(self)
    }
}

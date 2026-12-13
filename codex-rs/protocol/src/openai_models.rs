//! Shared model metadata types exchanged between Codex services and clients.
//!
//! These types are serialized across core, TUI, app-server, and SDK boundaries, so field defaults
//! are used to preserve compatibility when older payloads omit newly introduced attributes.

use std::borrow::Cow;
use std::collections::HashMap;
use std::convert::Infallible;
use std::str::FromStr;

use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use strum_macros::Display;
use strum_macros::EnumIter;
use ts_rs::TS;

use crate::config_types::Personality;
use crate::config_types::ReasoningSummary;
use crate::config_types::ServiceTier;
use crate::config_types::Verbosity;

const PERSONALITY_PLACEHOLDER: &str = "{{ personality }}";
pub const SPEED_TIER_FAST: &str = "fast";

/// Report a personality fallback at INFO once per (model, personality) for the
/// process. The fallback itself is expected (the model has no personality
/// instructions); repeating it on every request would only be noise.
fn warn_personality_fallback_once(slug: &str, personality: Personality) {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::OnceLock;
    use std::sync::PoisonError;

    static SEEN: OnceLock<Mutex<HashSet<(String, Personality)>>> = OnceLock::new();
    let mut seen = SEEN
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if !seen.insert((slug.to_string(), personality)) {
        return;
    }
    tracing::info!(
        model = %slug,
        %personality,
        "Model personality requested but model_messages is missing, falling back to base instructions."
    );
}

/// See https://platform.openai.com/docs/guides/reasoning?api-mode=responses#get-started-with-reasoning
//
// This is an open string type, not a closed enum: the model catalog is owned by
// the server and can advertise new effort levels at any time. Unknown values are
// preserved verbatim so they round-trip back to the provider unchanged. The
// associated constants are the levels this client knows how to rank and label;
// they are application-side conveniences, never a parse-time whitelist.
#[derive(Debug, Clone, Serialize, PartialEq, Eq, Hash, JsonSchema, TS)]
#[serde(transparent)]
#[schemars(with = "String")]
#[ts(type = "string")]
pub struct ReasoningEffort(Cow<'static, str>);

// `Cow<'static, str>` cannot use the derived `Deserialize` impl: serde requires
// `'de: 'static` for borrowed data, which would make the type undecodable for
// ordinary payloads. Always own the incoming string instead.
impl<'de> Deserialize<'de> for ReasoningEffort {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        Ok(Self(Cow::Owned(String::deserialize(deserializer)?)))
    }
}

impl ReasoningEffort {
    pub const NONE: Self = Self(Cow::Borrowed("none"));
    pub const MINIMAL: Self = Self(Cow::Borrowed("minimal"));
    pub const LOW: Self = Self(Cow::Borrowed("low"));
    pub const MEDIUM: Self = Self(Cow::Borrowed("medium"));
    pub const HIGH: Self = Self(Cow::Borrowed("high"));
    pub const XHIGH: Self = Self(Cow::Borrowed("xhigh"));
    pub const MAX: Self = Self(Cow::Borrowed("max"));
    pub const ULTRA: Self = Self(Cow::Borrowed("ultra"));

    /// Levels with known ordering/labels, lowest to highest.
    pub const KNOWN: [Self; 8] = [
        Self::NONE,
        Self::MINIMAL,
        Self::LOW,
        Self::MEDIUM,
        Self::HIGH,
        Self::XHIGH,
        Self::MAX,
        Self::ULTRA,
    ];

    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }

    /// Rank used for nearest-effort mapping; `None` for levels this client does
    /// not know how to order.
    pub(crate) fn rank(&self) -> Option<i32> {
        match self.as_str() {
            "none" => Some(0),
            "minimal" => Some(1),
            "low" => Some(2),
            "medium" => Some(3),
            "high" => Some(4),
            "xhigh" => Some(5),
            "max" => Some(6),
            "ultra" => Some(7),
            _ => None,
        }
    }
}

impl Default for ReasoningEffort {
    fn default() -> Self {
        Self::MEDIUM
    }
}

impl std::fmt::Display for ReasoningEffort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::ops::Deref for ReasoningEffort {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl From<&str> for ReasoningEffort {
    fn from(value: &str) -> Self {
        Self(Cow::Owned(value.to_string()))
    }
}

impl From<String> for ReasoningEffort {
    fn from(value: String) -> Self {
        Self(Cow::Owned(value))
    }
}

/// Any string is a valid effort level: parsing never rejects an unknown level.
impl FromStr for ReasoningEffort {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(Self(Cow::Owned(s.to_string())))
    }
}

/// Canonical user-input modality tags advertised by a model.
#[derive(
    Debug,
    Serialize,
    Deserialize,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Display,
    JsonSchema,
    TS,
    EnumIter,
    Hash,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum InputModality {
    /// Plain text turns and tool payloads.
    Text,
    /// Image attachments included in user turns.
    Image,
    /// Audio input capability advertised by the remote model catalog.
    Audio,
}

/// Backward-compatible default when `input_modalities` is omitted on the wire.
///
/// Legacy payloads predate modality metadata, so we conservatively assume both text and images are
/// accepted unless a preset explicitly narrows support.
pub fn default_input_modalities() -> Vec<InputModality> {
    vec![InputModality::Text, InputModality::Image]
}

/// A reasoning effort option that can be surfaced for a model.
#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
pub struct ReasoningEffortPreset {
    /// Effort level that the model supports.
    pub effort: ReasoningEffort,
    /// Short human description shown next to the effort in UIs.
    pub description: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
pub struct ModelUpgrade {
    pub id: String,
    pub reasoning_effort_mapping: Option<HashMap<ReasoningEffort, ReasoningEffort>>,
    pub migration_config_key: String,
    pub model_link: Option<String>,
    pub upgrade_copy: Option<String>,
    pub migration_markdown: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
pub struct ModelAvailabilityNux {
    pub message: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
pub struct ModelServiceTier {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// Metadata describing a Codex-supported model.
#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
pub struct ModelPreset {
    /// Stable identifier for the preset.
    pub id: String,
    /// Model slug (e.g., "gpt-5").
    pub model: String,
    /// Display name shown in UIs.
    pub display_name: String,
    /// Short human description shown in UIs.
    pub description: String,
    /// Reasoning effort applied when none is explicitly chosen.
    pub default_reasoning_effort: ReasoningEffort,
    /// Supported reasoning effort options.
    pub supported_reasoning_efforts: Vec<ReasoningEffortPreset>,
    /// Whether this model supports personality-specific instructions.
    #[serde(default)]
    pub supports_personality: bool,
    /// Deprecated: use `service_tiers` instead.
    #[serde(default)]
    pub additional_speed_tiers: Vec<String>,
    /// Service tiers this model can run with.
    #[serde(default)]
    pub service_tiers: Vec<ModelServiceTier>,
    /// Whether this is the default model for new users.
    pub is_default: bool,
    /// recommended upgrade model
    pub upgrade: Option<ModelUpgrade>,
    /// Whether this preset should appear in the picker UI.
    pub show_in_picker: bool,
    /// Availability NUX shown when this preset becomes accessible to the user.
    pub availability_nux: Option<ModelAvailabilityNux>,
    /// whether this model is supported in the api
    pub supported_in_api: bool,
    /// Input modalities accepted when composing user turns for this preset.
    #[serde(default = "default_input_modalities")]
    pub input_modalities: Vec<InputModality>,
    /// Size of the model context window, in tokens.
    pub context_window: Option<i64>,
    /// Maximum context window supported by the model, in tokens.
    pub max_context_window: Option<i64>,
    /// Token usage threshold triggering auto-compaction for this model.
    pub auto_compact_token_limit: Option<i64>,
    /// Model-visible byte threshold triggering auto-compaction for this model.
    ///
    /// Token and byte budgets are not proportional (the bytes-per-token ratio
    /// varies with content), so an endpoint that enforces a byte limit needs its
    /// own threshold. Omitted means no byte-based trigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_compact_byte_limit: Option<i64>,
}

/// Visibility of a model in the picker or APIs.
#[derive(
    Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, TS, JsonSchema, EnumIter, Display,
)]
#[serde(rename_all = "lowercase")]
#[strum(serialize_all = "lowercase")]
pub enum ModelVisibility {
    List,
    Hide,
    None,
}

/// Shell execution capability for a model.
#[derive(
    Debug,
    Serialize,
    Deserialize,
    Clone,
    Copy,
    PartialEq,
    Eq,
    TS,
    JsonSchema,
    EnumIter,
    Display,
    Hash,
)]
#[serde(rename_all = "snake_case")]
#[strum(serialize_all = "snake_case")]
pub enum ConfigShellToolType {
    Default,
    Local,
    UnifiedExec,
    Disabled,
    ShellCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ApplyPatchToolType {
    Freeform,
}

#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash, TS, JsonSchema, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum WebSearchToolType {
    #[default]
    Text,
    TextAndImage,
}

/// Server-provided truncation policy metadata for a model.
#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TruncationMode {
    Bytes,
    Tokens,
}

#[derive(Debug, Serialize, Deserialize, Clone, Copy, PartialEq, Eq, TS, JsonSchema)]
pub struct TruncationPolicyConfig {
    pub mode: TruncationMode,
    pub limit: i64,
}

impl TruncationPolicyConfig {
    pub const fn bytes(limit: i64) -> Self {
        Self {
            mode: TruncationMode::Bytes,
            limit,
        }
    }

    pub const fn tokens(limit: i64) -> Self {
        Self {
            mode: TruncationMode::Tokens,
            limit,
        }
    }
}

const fn default_effective_context_window_percent() -> i64 {
    95
}

/// Model metadata returned by the Codex backend `/models` endpoint.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, TS, JsonSchema)]
pub struct ModelInfo {
    pub slug: String,
    pub display_name: String,
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning_level: Option<ReasoningEffort>,
    pub supported_reasoning_levels: Vec<ReasoningEffortPreset>,
    pub shell_type: ConfigShellToolType,
    pub visibility: ModelVisibility,
    pub supported_in_api: bool,
    pub priority: i32,
    #[serde(default)]
    pub additional_speed_tiers: Vec<String>,
    #[serde(default)]
    pub service_tiers: Vec<ModelServiceTier>,
    pub availability_nux: Option<ModelAvailabilityNux>,
    pub upgrade: Option<ModelInfoUpgrade>,
    pub base_instructions: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_messages: Option<ModelMessages>,
    pub supports_reasoning_summaries: bool,
    #[serde(default)]
    pub default_reasoning_summary: ReasoningSummary,
    pub support_verbosity: bool,
    pub default_verbosity: Option<Verbosity>,
    pub apply_patch_tool_type: Option<ApplyPatchToolType>,
    #[serde(default)]
    pub web_search_tool_type: WebSearchToolType,
    pub truncation_policy: TruncationPolicyConfig,
    pub supports_parallel_tool_calls: bool,
    #[serde(default)]
    pub supports_image_detail_original: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<i64>,
    /// Maximum context window allowed for config overrides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_context_window: Option<i64>,
    /// Absolute token threshold for automatic compaction. When omitted, core
    /// derives the threshold from `context_window` and the configured ratio.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_compact_token_limit: Option<i64>,
    /// Model-visible byte threshold for automatic compaction. When omitted, no
    /// byte-based trigger is applied, so endpoints without a byte limit keep
    /// their existing token-only behavior.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_compact_byte_limit: Option<i64>,
    /// Optional exact serialized request-body byte limit. When set, the model
    /// service refuses to send an oversized body so the turn can compact instead
    /// of hitting the provider's hard byte limit. Independent of the soft,
    /// history-only `auto_compact_byte_limit` estimate. Omitted keeps existing
    /// behaviour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_request_bytes: Option<i64>,
    /// Percentage of the context window considered usable for inputs, after
    /// reserving headroom for system prompts, tool overhead, and model output.
    #[serde(default = "default_effective_context_window_percent")]
    pub effective_context_window_percent: i64,
    pub experimental_supported_tools: Vec<String>,
    /// Input modalities accepted by the backend for this model.
    #[serde(default = "default_input_modalities")]
    pub input_modalities: Vec<InputModality>,
    /// Internal-only marker set by core when a model slug resolved to fallback metadata.
    #[serde(default, skip_serializing, skip_deserializing)]
    #[schemars(skip)]
    #[ts(skip)]
    pub used_fallback_model_metadata: bool,
    #[serde(default)]
    pub supports_search_tool: bool,
}

impl ModelInfo {
    pub fn resolved_context_window(&self) -> Option<i64> {
        self.context_window.or(self.max_context_window)
    }

    pub fn auto_compact_token_limit(&self) -> Option<i64> {
        self.auto_compact_token_limit
    }

    pub fn auto_compact_byte_limit(&self) -> Option<i64> {
        self.auto_compact_byte_limit
    }

    /// Configured serialized request-body byte limit, if any.
    pub fn max_request_bytes(&self) -> Option<usize> {
        self.max_request_bytes
            .and_then(|limit| usize::try_from(limit).ok())
            .filter(|limit| *limit > 0)
    }

    pub fn supports_personality(&self) -> bool {
        self.model_messages
            .as_ref()
            .is_some_and(ModelMessages::supports_personality)
    }

    pub fn get_model_instructions(&self, personality: Option<Personality>) -> String {
        if let Some(model_messages) = &self.model_messages
            && let Some(template) = &model_messages.instructions_template
        {
            // if we have a template, always use it
            let personality_message = model_messages
                .get_personality_message(personality)
                .unwrap_or_default();
            template.replace(PERSONALITY_PLACEHOLDER, personality_message.as_str())
        } else if let Some(personality) = personality {
            // A model without `model_messages` (most non-OpenAI providers) simply
            // does not support personality instructions; the request is served
            // with base instructions. That is an expected fallback, not a
            // failure, so report it at INFO once per (model, personality) rather
            // than WARN on every request.
            warn_personality_fallback_once(&self.slug, personality);
            self.base_instructions.clone()
        } else {
            self.base_instructions.clone()
        }
    }
}

/// A strongly-typed template for assembling model instructions and developer messages. If
/// instructions_* is populated and valid, it will override base_instructions.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, TS, JsonSchema)]
pub struct ModelMessages {
    pub instructions_template: Option<String>,
    pub instructions_variables: Option<ModelInstructionsVariables>,
}

impl ModelMessages {
    fn has_personality_placeholder(&self) -> bool {
        self.instructions_template
            .as_ref()
            .map(|spec| spec.contains(PERSONALITY_PLACEHOLDER))
            .unwrap_or(false)
    }

    fn supports_personality(&self) -> bool {
        self.has_personality_placeholder()
            && self
                .instructions_variables
                .as_ref()
                .is_some_and(ModelInstructionsVariables::is_complete)
    }

    pub fn get_personality_message(&self, personality: Option<Personality>) -> Option<String> {
        self.instructions_variables
            .as_ref()
            .and_then(|variables| variables.get_personality_message(personality))
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, TS, JsonSchema)]
pub struct ModelInstructionsVariables {
    pub personality_default: Option<String>,
    pub personality_friendly: Option<String>,
    pub personality_pragmatic: Option<String>,
}

impl ModelInstructionsVariables {
    pub fn is_complete(&self) -> bool {
        self.personality_default.is_some()
            && self.personality_friendly.is_some()
            && self.personality_pragmatic.is_some()
    }

    pub fn get_personality_message(&self, personality: Option<Personality>) -> Option<String> {
        if let Some(personality) = personality {
            match personality {
                Personality::None => Some(String::new()),
                Personality::Friendly => self.personality_friendly.clone(),
                Personality::Pragmatic => self.personality_pragmatic.clone(),
            }
        } else {
            self.personality_default.clone()
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, TS, JsonSchema)]
pub struct ModelInfoUpgrade {
    pub model: String,
    pub migration_markdown: String,
}

impl From<&ModelUpgrade> for ModelInfoUpgrade {
    fn from(upgrade: &ModelUpgrade) -> Self {
        ModelInfoUpgrade {
            model: upgrade.id.clone(),
            migration_markdown: upgrade.migration_markdown.clone().unwrap_or_default(),
        }
    }
}

/// Response wrapper for `/models`.
#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, TS, JsonSchema, Default)]
pub struct ModelsResponse {
    pub models: Vec<ModelInfo>,
}

// convert ModelInfo to ModelPreset
impl From<ModelInfo> for ModelPreset {
    fn from(info: ModelInfo) -> Self {
        let supports_personality = info.supports_personality();
        ModelPreset {
            id: info.slug.clone(),
            model: info.slug.clone(),
            display_name: info.display_name,
            description: info.description.unwrap_or_default(),
            default_reasoning_effort: info
                .default_reasoning_level
                .unwrap_or(ReasoningEffort::NONE),
            supported_reasoning_efforts: info.supported_reasoning_levels.clone(),
            supports_personality,
            additional_speed_tiers: info.additional_speed_tiers,
            service_tiers: info.service_tiers,
            is_default: false, // default is the highest priority available model
            upgrade: info.upgrade.as_ref().map(|upgrade| ModelUpgrade {
                id: upgrade.model.clone(),
                reasoning_effort_mapping: reasoning_effort_mapping_from_presets(
                    &info.supported_reasoning_levels,
                ),
                migration_config_key: info.slug.clone(),
                // todo(aibrahim): add the model link here.
                model_link: None,
                upgrade_copy: None,
                migration_markdown: Some(upgrade.migration_markdown.clone()),
            }),
            show_in_picker: info.visibility == ModelVisibility::List,
            availability_nux: info.availability_nux,
            supported_in_api: info.supported_in_api,
            input_modalities: info.input_modalities,
            context_window: info.context_window,
            max_context_window: info.max_context_window,
            auto_compact_token_limit: info.auto_compact_token_limit,
            auto_compact_byte_limit: info.auto_compact_byte_limit,
        }
    }
}

impl ModelPreset {
    pub fn supports_fast_mode(&self) -> bool {
        self.service_tiers
            .iter()
            .any(|tier| tier.id == ServiceTier::Fast.request_value())
            || self
                .additional_speed_tiers
                .iter()
                .any(|tier| tier == SPEED_TIER_FAST)
    }
}

impl ModelInfo {
    pub fn supports_service_tier(&self, service_tier: &str) -> bool {
        self.service_tiers
            .iter()
            .any(|tier| tier.id == service_tier)
    }
}

impl ModelPreset {
    /// Filter models based on authentication mode.
    ///
    /// In ChatGPT mode, all models are visible. Otherwise, only API-supported models are shown.
    pub fn filter_by_auth(models: Vec<ModelPreset>, chatgpt_mode: bool) -> Vec<ModelPreset> {
        models
            .into_iter()
            .filter(|model| chatgpt_mode || model.supported_in_api)
            .collect()
    }

    /// Recompute the single default preset using picker visibility.
    ///
    /// The first picker-visible model wins; if none are picker-visible, the first model wins.
    pub fn mark_default_by_picker_visibility(models: &mut [ModelPreset]) {
        for preset in models.iter_mut() {
            preset.is_default = false;
        }
        if let Some(default) = models.iter_mut().find(|preset| preset.show_in_picker) {
            default.is_default = true;
        } else if let Some(default) = models.first_mut() {
            default.is_default = true;
        }
    }
}

fn reasoning_effort_mapping_from_presets(
    presets: &[ReasoningEffortPreset],
) -> Option<HashMap<ReasoningEffort, ReasoningEffort>> {
    if presets.is_empty() {
        return None;
    }

    // Map every effort this client knows to the closest supported effort for the
    // new model. Unknown levels are not enumerated here; the map is best-effort
    // upgrade guidance, not the request path.
    let supported: Vec<ReasoningEffort> = presets.iter().map(|p| p.effort.clone()).collect();
    let mut map = HashMap::new();
    for effort in ReasoningEffort::KNOWN {
        let nearest = nearest_effort(effort.clone(), &supported);
        map.insert(effort, nearest);
    }
    Some(map)
}

fn nearest_effort(target: ReasoningEffort, supported: &[ReasoningEffort]) -> ReasoningEffort {
    let Some(target_rank) = target.rank() else {
        // Unknown target: keep it if the model supports it, else fall back to
        // the model's highest-ranked supported level (or the target unchanged).
        return if supported.contains(&target) {
            target
        } else {
            supported
                .iter()
                .filter_map(|candidate| candidate.rank().map(|rank| (rank, candidate)))
                .max_by_key(|(rank, _)| *rank)
                .map(|(_, candidate)| candidate.clone())
                .unwrap_or(target)
        };
    };
    supported
        .iter()
        .min_by_key(|candidate| match candidate.rank() {
            Some(rank) => (rank - target_rank).abs(),
            // Unknown candidates cannot be ordered; keep them farthest so a
            // known level wins when one is available.
            None => i32::MAX,
        })
        .cloned()
        .unwrap_or(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn test_model(spec: Option<ModelMessages>) -> ModelInfo {
        ModelInfo {
            slug: "test-model".to_string(),
            display_name: "Test Model".to_string(),
            description: None,
            default_reasoning_level: None,
            supported_reasoning_levels: vec![],
            shell_type: ConfigShellToolType::ShellCommand,
            visibility: ModelVisibility::List,
            supported_in_api: true,
            priority: 1,
            additional_speed_tiers: Vec::new(),
            service_tiers: Vec::new(),
            availability_nux: None,
            upgrade: None,
            base_instructions: "base".to_string(),
            model_messages: spec,
            supports_reasoning_summaries: false,
            default_reasoning_summary: ReasoningSummary::Auto,
            support_verbosity: false,
            default_verbosity: None,
            apply_patch_tool_type: None,
            web_search_tool_type: WebSearchToolType::Text,
            truncation_policy: TruncationPolicyConfig::bytes(/*limit*/ 10_000),
            supports_parallel_tool_calls: false,
            supports_image_detail_original: false,
            context_window: None,
            max_context_window: None,
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
            effective_context_window_percent: 95,
            experimental_supported_tools: vec![],
            input_modalities: default_input_modalities(),
            used_fallback_model_metadata: false,
            supports_search_tool: false,
        }
    }

    fn personality_variables() -> ModelInstructionsVariables {
        ModelInstructionsVariables {
            personality_default: Some("default".to_string()),
            personality_friendly: Some("friendly".to_string()),
            personality_pragmatic: Some("pragmatic".to_string()),
        }
    }

    #[test]
    fn reasoning_effort_from_str_accepts_known_values() {
        assert_eq!("high".parse(), Ok(ReasoningEffort::HIGH));
        assert_eq!("minimal".parse(), Ok(ReasoningEffort::MINIMAL));
        assert_eq!("max".parse(), Ok(ReasoningEffort::MAX));
        assert_eq!("ultra".parse(), Ok(ReasoningEffort::ULTRA));
    }

    #[test]
    fn max_request_bytes_accessor_ignores_non_positive_limits() {
        let mut model = test_model(/*spec*/ None);
        assert_eq!(model.max_request_bytes(), None);
        model.max_request_bytes = Some(0);
        assert_eq!(model.max_request_bytes(), None);
        model.max_request_bytes = Some(-1);
        assert_eq!(model.max_request_bytes(), None);
        model.max_request_bytes = Some(1024);
        assert_eq!(model.max_request_bytes(), Some(1024));
    }

    #[test]
    fn reasoning_effort_serializes_latest_values() {
        assert_eq!(
            serde_json::to_string(&ReasoningEffort::MAX).unwrap(),
            r#""max""#
        );
        assert_eq!(
            serde_json::to_string(&ReasoningEffort::ULTRA).unwrap(),
            r#""ultra""#
        );
    }

    #[test]
    fn models_response_decodes_latest_reasoning_efforts() {
        let response: ModelsResponse = serde_json::from_value(serde_json::json!({
            "models": [{
                "slug": "gpt-5.6-sol",
                "display_name": "GPT-5.6 Sol",
                "description": "Latest GPT-5.6 model",
                "default_reasoning_level": "max",
                "supported_reasoning_levels": [
                    {"effort": "max", "description": "Max reasoning"},
                    {"effort": "ultra", "description": "Ultra reasoning"}
                ],
                "shell_type": "shell_command",
                "visibility": "list",
                "minimal_client_version": [0, 1, 0],
                "supported_in_api": true,
                "priority": 0,
                "upgrade": null,
                "base_instructions": "base instructions",
                "supports_reasoning_summaries": false,
                "support_verbosity": false,
                "default_verbosity": null,
                "apply_patch_tool_type": null,
                "truncation_policy": {"mode": "bytes", "limit": 10000},
                "supports_parallel_tool_calls": false,
                "supports_image_detail_original": false,
                "context_window": 272000,
                "max_context_window": 272000,
                "experimental_supported_tools": []
            }]
        }))
        .expect("models response with latest reasoning efforts should decode");

        let model = &response.models[0];
        assert_eq!(model.default_reasoning_level, Some(ReasoningEffort::MAX));
        assert_eq!(
            model
                .supported_reasoning_levels
                .iter()
                .map(|preset| preset.effort.clone())
                .collect::<Vec<_>>(),
            vec![ReasoningEffort::MAX, ReasoningEffort::ULTRA]
        );
    }

    #[test]
    fn reasoning_effort_from_str_accepts_unknown_values_verbatim() {
        assert_eq!(
            "persistent"
                .parse::<ReasoningEffort>()
                .expect("any string parses"),
            ReasoningEffort::from("persistent")
        );
        assert_eq!(
            serde_json::to_string(&"persistent".parse::<ReasoningEffort>().unwrap()).unwrap(),
            r#""persistent""#
        );
    }

    #[test]
    fn models_response_decodes_astra_with_persistent_effort() {
        let response: ModelsResponse = serde_json::from_value(serde_json::json!({
            "models": [{
                "slug": "gpt-6.3-astra",
                "display_name": "GPT-6.3 Astra",
                "description": "Server catalog model with a new effort level",
                "default_reasoning_level": "persistent",
                "supported_reasoning_levels": [
                    {"effort": "low", "description": "Low reasoning"},
                    {"effort": "persistent", "description": "Persistent reasoning"}
                ],
                "shell_type": "shell_command",
                "visibility": "list",
                "minimal_client_version": [0, 1, 0],
                "supported_in_api": true,
                "priority": 0,
                "upgrade": null,
                "base_instructions": "base instructions",
                "supports_reasoning_summaries": false,
                "support_verbosity": false,
                "default_verbosity": null,
                "apply_patch_tool_type": null,
                "truncation_policy": {"mode": "bytes", "limit": 10000},
                "supports_parallel_tool_calls": false,
                "supports_image_detail_original": false,
                "context_window": 272000,
                "max_context_window": 272000,
                "experimental_supported_tools": []
            }]
        }))
        .expect("a catalog model with an unknown effort level must decode");

        let model = &response.models[0];
        assert_eq!(model.slug, "gpt-6.3-astra");
        assert_eq!(
            model.default_reasoning_level,
            Some(ReasoningEffort::from("persistent"))
        );
        assert_eq!(
            model
                .supported_reasoning_levels
                .iter()
                .map(|preset| preset.effort.as_str().to_string())
                .collect::<Vec<_>>(),
            vec!["low".to_string(), "persistent".to_string()]
        );
    }

    #[test]
    fn nearest_effort_keeps_unknown_targets_and_falls_back_to_highest_known() {
        let persistent = ReasoningEffort::from("persistent");

        // A supported unknown target is preserved verbatim.
        assert_eq!(
            nearest_effort(
                persistent.clone(),
                &[ReasoningEffort::LOW, persistent.clone()]
            ),
            persistent
        );
        // An unsupported unknown target falls back to the highest known level.
        assert_eq!(
            nearest_effort(persistent, &[ReasoningEffort::LOW, ReasoningEffort::HIGH]),
            ReasoningEffort::HIGH
        );
    }

    #[test]
    fn nearest_effort_prefers_known_candidates_over_unknown_ones() {
        // Unknown candidates sort last (i32::MAX), so a known candidate wins
        // even when the unknown one is textually closer to the target.
        assert_eq!(
            nearest_effort(
                ReasoningEffort::HIGH,
                &[ReasoningEffort::from("persistent"), ReasoningEffort::LOW]
            ),
            ReasoningEffort::LOW
        );
    }

    #[test]
    fn reasoning_effort_mapping_only_enumerates_known_levels() {
        let map = reasoning_effort_mapping_from_presets(&[ReasoningEffortPreset {
            effort: ReasoningEffort::from("persistent"),
            description: "Persistent reasoning".to_string(),
        }])
        .expect("non-empty presets produce a mapping");

        assert_eq!(map.len(), ReasoningEffort::KNOWN.len());
        assert!(!map.contains_key(&ReasoningEffort::from("persistent")));
        // Known targets still map to a supported level (the unknown candidate
        // is ranked last, so the fallback keeps it only when nothing is known).
        assert_eq!(map.get(&ReasoningEffort::MEDIUM), Some(&ReasoningEffort::from("persistent")));
    }

    #[test]
    fn get_model_instructions_uses_template_when_placeholder_present() {
        let model = test_model(Some(ModelMessages {
            instructions_template: Some("Hello {{ personality }}".to_string()),
            instructions_variables: Some(personality_variables()),
        }));

        let instructions = model.get_model_instructions(Some(Personality::Friendly));

        assert_eq!(instructions, "Hello friendly");
    }

    /// A model with no `model_messages` falls back to base instructions for any
    /// personality; this is the expected path (not an error) and its output must
    /// stay unchanged when the fallback is only logged at INFO.
    #[test]
    fn get_model_instructions_falls_back_to_base_without_model_messages() {
        let model = test_model(/*spec*/ None);
        let base = model.base_instructions.clone();

        assert_eq!(
            model.get_model_instructions(Some(Personality::Pragmatic)),
            base
        );
        assert_eq!(
            model.get_model_instructions(Some(Personality::Friendly)),
            base
        );
        assert_eq!(model.get_model_instructions(/*personality*/ None), base);
    }

    #[test]
    fn get_model_instructions_always_strips_placeholder() {
        let model = test_model(Some(ModelMessages {
            instructions_template: Some("Hello\n{{ personality }}".to_string()),
            instructions_variables: Some(ModelInstructionsVariables {
                personality_default: None,
                personality_friendly: Some("friendly".to_string()),
                personality_pragmatic: None,
            }),
        }));
        assert_eq!(
            model.get_model_instructions(Some(Personality::Friendly)),
            "Hello\nfriendly"
        );
        assert_eq!(
            model.get_model_instructions(Some(Personality::Pragmatic)),
            "Hello\n"
        );
        assert_eq!(
            model.get_model_instructions(Some(Personality::None)),
            "Hello\n"
        );
        assert_eq!(
            model.get_model_instructions(/*personality*/ None),
            "Hello\n"
        );

        let model_no_personality = test_model(Some(ModelMessages {
            instructions_template: Some("Hello\n{{ personality }}".to_string()),
            instructions_variables: Some(ModelInstructionsVariables {
                personality_default: None,
                personality_friendly: None,
                personality_pragmatic: None,
            }),
        }));
        assert_eq!(
            model_no_personality.get_model_instructions(Some(Personality::Friendly)),
            "Hello\n"
        );
        assert_eq!(
            model_no_personality.get_model_instructions(Some(Personality::Pragmatic)),
            "Hello\n"
        );
        assert_eq!(
            model_no_personality.get_model_instructions(Some(Personality::None)),
            "Hello\n"
        );
        assert_eq!(
            model_no_personality.get_model_instructions(/*personality*/ None),
            "Hello\n"
        );
    }

    #[test]
    fn get_model_instructions_falls_back_when_template_is_missing() {
        let model = test_model(Some(ModelMessages {
            instructions_template: None,
            instructions_variables: Some(ModelInstructionsVariables {
                personality_default: None,
                personality_friendly: None,
                personality_pragmatic: None,
            }),
        }));

        let instructions = model.get_model_instructions(Some(Personality::Friendly));

        assert_eq!(instructions, "base");
    }

    #[test]
    fn get_personality_message_returns_default_when_personality_is_none() {
        let personality_template = personality_variables();
        assert_eq!(
            personality_template.get_personality_message(/*personality*/ None),
            Some("default".to_string())
        );
    }

    #[test]
    fn get_personality_message() {
        let personality_variables = personality_variables();
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::Friendly)),
            Some("friendly".to_string())
        );
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::Pragmatic)),
            Some("pragmatic".to_string())
        );
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::None)),
            Some(String::new())
        );
        assert_eq!(
            personality_variables.get_personality_message(/*personality*/ None),
            Some("default".to_string())
        );

        let personality_variables = ModelInstructionsVariables {
            personality_default: Some("default".to_string()),
            personality_friendly: None,
            personality_pragmatic: None,
        };
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::Friendly)),
            None
        );
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::Pragmatic)),
            None
        );
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::None)),
            Some(String::new())
        );
        assert_eq!(
            personality_variables.get_personality_message(/*personality*/ None),
            Some("default".to_string())
        );

        let personality_variables = ModelInstructionsVariables {
            personality_default: None,
            personality_friendly: Some("friendly".to_string()),
            personality_pragmatic: Some("pragmatic".to_string()),
        };
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::Friendly)),
            Some("friendly".to_string())
        );
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::Pragmatic)),
            Some("pragmatic".to_string())
        );
        assert_eq!(
            personality_variables.get_personality_message(Some(Personality::None)),
            Some(String::new())
        );
        assert_eq!(
            personality_variables.get_personality_message(/*personality*/ None),
            None
        );
    }

    #[test]
    fn model_info_defaults_availability_nux_to_none_when_omitted() {
        let model: ModelInfo = serde_json::from_value(serde_json::json!({
            "slug": "test-model",
            "display_name": "Test Model",
            "description": null,
            "supported_reasoning_levels": [],
            "shell_type": "shell_command",
            "visibility": "list",
            "supported_in_api": true,
            "priority": 1,
            "upgrade": null,
            "base_instructions": "base",
            "model_messages": null,
            "supports_reasoning_summaries": false,
            "default_reasoning_summary": "auto",
            "support_verbosity": false,
            "default_verbosity": null,
            "apply_patch_tool_type": null,
            "truncation_policy": {
                "mode": "bytes",
                "limit": 10000
            },
            "supports_parallel_tool_calls": false,
            "supports_image_detail_original": false,
            "context_window": null,
            "auto_compact_token_limit": null,
            "effective_context_window_percent": 95,
            "experimental_supported_tools": [],
            "input_modalities": ["text", "image"]
        }))
        .expect("deserialize model info");

        assert_eq!(model.availability_nux, None);
        assert!(!model.supports_image_detail_original);
        assert_eq!(model.web_search_tool_type, WebSearchToolType::Text);
        assert!(!model.supports_search_tool);
    }

    #[test]
    fn models_response_accepts_audio_metadata_without_dropping_catalog_models() {
        let legacy = test_model(/*spec*/ None);
        let mut audio = serde_json::to_value(&legacy).expect("model fixture");
        audio["slug"] = serde_json::json!("audio-capable-model");
        audio["input_modalities"] = serde_json::json!(["text", "image", "audio"]);
        let response: ModelsResponse = serde_json::from_value(serde_json::json!({
            "models": [audio, legacy]
        }))
        .expect("catalog with audio metadata must remain usable");

        assert_eq!(response.models.len(), 2);
        assert_eq!(
            response.models[0].input_modalities,
            vec![InputModality::Text, InputModality::Image, InputModality::Audio]
        );
        assert_eq!(response.models[1].input_modalities, default_input_modalities());
        assert_eq!(
            serde_json::to_value(&response.models[0].input_modalities).expect("modalities"),
            serde_json::json!(["text", "image", "audio"])
        );
        assert!(serde_json::from_value::<InputModality>(serde_json::json!("unknown")).is_err());
    }

    #[test]
    fn resolved_context_window_prefers_context_window() {
        let model = ModelInfo {
            context_window: Some(273_000),
            max_context_window: Some(400_000),
            ..test_model(/*spec*/ None)
        };

        assert_eq!(model.resolved_context_window(), Some(273_000));
    }

    #[test]
    fn resolved_context_window_falls_back_to_max_context_window() {
        let model = ModelInfo {
            context_window: None,
            max_context_window: Some(400_000),
            ..test_model(/*spec*/ None)
        };

        assert_eq!(model.resolved_context_window(), Some(400_000));
        assert_eq!(model.auto_compact_token_limit(), None);
    }

    #[test]
    fn model_preset_preserves_availability_nux() {
        let preset = ModelPreset::from(ModelInfo {
            availability_nux: Some(ModelAvailabilityNux {
                message: "Try Spark.".to_string(),
            }),
            additional_speed_tiers: vec![SPEED_TIER_FAST.to_string()],
            service_tiers: Vec::new(),
            ..test_model(/*spec*/ None)
        });

        assert_eq!(
            preset.availability_nux,
            Some(ModelAvailabilityNux {
                message: "Try Spark.".to_string(),
            })
        );
        assert!(preset.supports_fast_mode());
    }

    #[test]
    fn model_preset_supports_fast_mode_from_service_tiers() {
        let preset = ModelPreset::from(ModelInfo {
            service_tiers: vec![ModelServiceTier {
                id: ServiceTier::Fast.request_value().to_string(),
                name: "Fast".to_string(),
                description: "Priority processing.".to_string(),
            }],
            ..test_model(/*spec*/ None)
        });

        assert!(preset.supports_fast_mode());
    }
}

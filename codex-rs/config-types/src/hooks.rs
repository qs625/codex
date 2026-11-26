//! Hook configuration TOML/JSON data transfer types.

use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value as JsonValue;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HooksFile {
    #[serde(default)]
    pub hooks: HookEventsToml,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HooksToml {
    #[serde(flatten)]
    pub events: HookEventsToml,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub state: BTreeMap<String, HookStateToml>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HookStateToml {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_hash: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HookEventsToml {
    #[serde(rename = "PreToolUse", default)]
    pub pre_tool_use: Vec<MatcherGroup>,
    #[serde(rename = "PermissionRequest", default)]
    pub permission_request: Vec<MatcherGroup>,
    #[serde(rename = "PostToolUse", default)]
    pub post_tool_use: Vec<MatcherGroup>,
    #[serde(rename = "PreCompact", default)]
    pub pre_compact: Vec<MatcherGroup>,
    #[serde(rename = "PostCompact", default)]
    pub post_compact: Vec<MatcherGroup>,
    #[serde(rename = "SessionStart", default)]
    pub session_start: Vec<MatcherGroup>,
    #[serde(rename = "UserPromptSubmit", default)]
    pub user_prompt_submit: Vec<MatcherGroup>,
    #[serde(rename = "Stop", default)]
    pub stop: Vec<MatcherGroup>,
}

impl HookEventsToml {
    pub fn is_empty(&self) -> bool {
        let Self {
            pre_tool_use,
            permission_request,
            post_tool_use,
            pre_compact,
            post_compact,
            session_start,
            user_prompt_submit,
            stop,
        } = self;
        pre_tool_use.is_empty()
            && permission_request.is_empty()
            && post_tool_use.is_empty()
            && pre_compact.is_empty()
            && post_compact.is_empty()
            && session_start.is_empty()
            && user_prompt_submit.is_empty()
            && stop.is_empty()
    }

    pub fn handler_count(&self) -> usize {
        let Self {
            pre_tool_use,
            permission_request,
            post_tool_use,
            pre_compact,
            post_compact,
            session_start,
            user_prompt_submit,
            stop,
        } = self;
        [
            pre_tool_use,
            permission_request,
            post_tool_use,
            pre_compact,
            post_compact,
            session_start,
            user_prompt_submit,
            stop,
        ]
        .into_iter()
        .flatten()
        .map(|group| group.hooks.len())
        .sum()
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct MatcherGroup {
    #[serde(default)]
    pub matcher: Option<String>,
    #[serde(default)]
    pub hooks: Vec<HookHandlerConfig>,
}

/// One hook handler that was skipped during a lenient parse.
///
/// `reason` is the underlying deserialization error (for example an unknown
/// `type` such as `mcp_tool`), kept verbatim so callers can surface exactly why
/// a handler was dropped instead of silently discarding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedHookHandler {
    pub event: String,
    pub handler_type: String,
    pub reason: String,
}

/// A hooks document parsed per-handler rather than all-or-nothing.
///
/// The strict [`HooksFile`] `Deserialize` fails the whole document as soon as a
/// single handler uses an unsupported `type`. This wrapper instead keeps every
/// handler that deserializes and records the rest in [`Self::skipped`], so one
/// unsupported handler (for example an upstream `mcp_tool`) no longer drops the
/// supported handlers in the same file.
///
/// It is deliberately *not* a `JsonSchema` type: the serialized shape of
/// [`HooksFile`] / [`HookHandlerConfig`] is unchanged, so the config schema and
/// round-trips are unaffected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HooksFileLenient {
    pub file: HooksFile,
    pub skipped: Vec<SkippedHookHandler>,
}

impl HooksFileLenient {
    /// Parse a hooks JSON document leniently.
    ///
    /// A JSON syntax error or a non-object document is returned as `Err` (a
    /// hooks document is always an object). Handler-level problems are collected
    /// in [`Self::skipped`].
    pub fn parse(contents: &str) -> Result<Self, serde_json::Error> {
        let value: JsonValue = serde_json::from_str(contents)?;
        if !value.is_object() {
            return Err(serde::de::Error::custom(
                "expected a hooks object with a `hooks` field",
            ));
        }
        Ok(Self::from_value(value))
    }

    /// Build from an already-parsed JSON value.
    ///
    /// Infallible: a non-object value yields an empty file, mirroring how an
    /// empty `hooks` object deserializes.
    pub fn from_value(value: JsonValue) -> Self {
        let mut skipped = Vec::new();
        let mut cleaned = serde_json::Map::new();
        if let Some(hooks) = value.get("hooks").and_then(JsonValue::as_object) {
            for (event, groups) in hooks {
                let Some(groups) = groups.as_array() else {
                    continue;
                };
                let mut cleaned_groups = Vec::new();
                for group in groups {
                    let Some(group) = group.as_object() else {
                        continue;
                    };
                    let Some(handlers) = group.get("hooks").and_then(JsonValue::as_array) else {
                        continue;
                    };
                    let mut kept = Vec::new();
                    for handler in handlers {
                        match serde_json::from_value::<HookHandlerConfig>(handler.clone()) {
                            Ok(_) => kept.push(handler.clone()),
                            Err(err) => skipped.push(SkippedHookHandler {
                                event: event.clone(),
                                handler_type: handler
                                    .get("type")
                                    .and_then(JsonValue::as_str)
                                    .unwrap_or("<missing type>")
                                    .to_string(),
                                reason: err.to_string(),
                            }),
                        }
                    }
                    if kept.is_empty() {
                        continue;
                    }
                    let mut cleaned_group = serde_json::Map::new();
                    if let Some(matcher) = group.get("matcher") {
                        cleaned_group.insert("matcher".to_string(), matcher.clone());
                    }
                    cleaned_group.insert("hooks".to_string(), JsonValue::Array(kept));
                    cleaned_groups.push(JsonValue::Object(cleaned_group));
                }
                if !cleaned_groups.is_empty() {
                    cleaned.insert(event.clone(), JsonValue::Array(cleaned_groups));
                }
            }
        }
        let cleaned_value = serde_json::json!({ "hooks": cleaned });
        // Every surviving handler already deserialized, so this cannot fail.
        let file = serde_json::from_value::<HooksFile>(cleaned_value)
            .expect("lenient hooks document with only supported handlers must deserialize");
        Self { file, skipped }
    }
}

impl<'de> Deserialize<'de> for HooksFileLenient {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        // Only objects are hooks documents. Rejecting other shapes keeps this
        // from shadowing the string/array variants of an untagged enum.
        let value = JsonValue::deserialize(deserializer)?;
        if !value.is_object() {
            return Err(serde::de::Error::custom(
                "expected a hooks object with a `hooks` field",
            ));
        }
        Ok(Self::from_value(value))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type")]
pub enum HookHandlerConfig {
    #[serde(rename = "command")]
    Command {
        command: String,
        #[serde(default, rename = "commandWindows", alias = "command_windows")]
        command_windows: Option<String>,
        #[serde(default, rename = "timeout")]
        timeout_sec: Option<u64>,
        #[serde(default)]
        r#async: bool,
        #[serde(default, rename = "statusMessage")]
        status_message: Option<String>,
    },
    #[serde(rename = "prompt")]
    Prompt {},
    #[serde(rename = "agent")]
    Agent {},
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedHooksRequirementsToml {
    pub managed_dir: Option<PathBuf>,
    pub windows_managed_dir: Option<PathBuf>,
    #[serde(flatten)]
    pub hooks: HookEventsToml,
}

impl ManagedHooksRequirementsToml {
    pub fn is_empty(&self) -> bool {
        let Self {
            managed_dir,
            windows_managed_dir,
            hooks,
        } = self;
        managed_dir.is_none() && windows_managed_dir.is_none() && hooks.is_empty()
    }

    pub fn handler_count(&self) -> usize {
        self.hooks.handler_count()
    }

    pub fn managed_dir_for_current_platform(&self) -> Option<&Path> {
        #[cfg(windows)]
        {
            self.windows_managed_dir.as_deref()
        }

        #[cfg(not(windows))]
        {
            self.managed_dir.as_deref()
        }
    }
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;

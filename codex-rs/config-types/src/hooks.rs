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
    /// empty `hooks` object deserializes. Groups that cannot deserialize (for
    /// example a non-string `matcher`) are dropped with a `skipped` entry rather
    /// than panicking.
    pub fn from_value(value: JsonValue) -> Self {
        let mut skipped = Vec::new();
        let mut cleaned = serde_json::Map::new();
        if let Some(hooks) = value.get("hooks").and_then(JsonValue::as_object) {
            for (event, groups) in hooks {
                let Some(groups) = groups.as_array() else {
                    skipped.push(SkippedHookHandler {
                        event: event.clone(),
                        handler_type: "<event>".to_string(),
                        reason: "event value is not an array of matcher groups".to_string(),
                    });
                    continue;
                };
                let mut cleaned_groups = Vec::new();
                for group in groups {
                    let Some(group) = group.as_object() else {
                        skipped.push(SkippedHookHandler {
                            event: event.clone(),
                            handler_type: "<matcher group>".to_string(),
                            reason: "matcher group is not an object".to_string(),
                        });
                        continue;
                    };
                    // `MatcherGroup.hooks` has `#[serde(default)]`, so a missing
                    // `hooks` key is a *valid* empty group and must be kept (as
                    // an empty group) to keep positional hook keys aligned. A
                    // present-but-non-array `hooks` is malformed; record it, but
                    // still keep the placeholder group for the same reason.
                    let handlers: &[JsonValue] = match group.get("hooks") {
                        None => &[],
                        Some(JsonValue::Array(handlers)) => handlers,
                        Some(_) => {
                            skipped.push(SkippedHookHandler {
                                event: event.clone(),
                                handler_type: "<matcher group>".to_string(),
                                reason: "matcher group `hooks` is not an array".to_string(),
                            });
                            &[]
                        }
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
                    // Clone the whole group and only replace `hooks`, so any
                    // other field on `MatcherGroup` is preserved (forward
                    // compatible) and the group count stays identical to the
                    // strict parser even when every handler was skipped (an
                    // empty group must not shift positional hook keys).
                    let mut cleaned_group = group.clone();
                    cleaned_group.insert("hooks".to_string(), JsonValue::Array(kept));
                    // Validate the group as a whole (e.g. a non-string
                    // `matcher`) so a malformed field drops just this group
                    // instead of panicking on the final document parse.
                    if let Err(err) = serde_json::from_value::<MatcherGroup>(JsonValue::Object(
                        cleaned_group.clone(),
                    )) {
                        skipped.push(SkippedHookHandler {
                            event: event.clone(),
                            handler_type: "<matcher group>".to_string(),
                            reason: err.to_string(),
                        });
                        continue;
                    }
                    cleaned_groups.push(JsonValue::Object(cleaned_group));
                }
                cleaned.insert(event.clone(), JsonValue::Array(cleaned_groups));
            }
        }
        let cleaned_value = serde_json::json!({ "hooks": cleaned });
        // Every surviving group already deserialized on its own, so this should
        // not fail; if it somehow does, degrade to an empty file with a recorded
        // reason rather than panicking on untrusted input.
        let file = match serde_json::from_value::<HooksFile>(cleaned_value) {
            Ok(file) => file,
            Err(err) => {
                skipped.push(SkippedHookHandler {
                    event: "<document>".to_string(),
                    handler_type: "<document>".to_string(),
                    reason: err.to_string(),
                });
                HooksFile::default()
            }
        };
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

/// Emit one warning per distinct skipped-handler key, deduplicated process-wide.
///
/// Hooks documents are re-parsed many times per process (a plugin manifest is
/// re-read on every plugin load, and a load runs on several hot paths), so an
/// un-deduplicated warning floods the log. Keying on a caller-chosen string
/// (for example `manifest path + event + handler type`, or `file path + event +
/// type`) means each distinct skip is reported once for the lifetime of the
/// process, while a genuinely new one still surfaces on first sight.
pub fn warn_skipped_hook_handler_once(key: &str, message: impl FnOnce() -> String) -> bool {
    log_once_at(tracing::Level::WARN, key, message)
}

/// Like [`warn_skipped_hook_handler_once`], but emits at DEBUG.
///
/// Use this for skipped handlers that are *known* but not this layer's
/// responsibility (for example an upstream `mcp_tool` handler whose declaring
/// host owns the MCP connection). A WARN would imply the codex side has a
/// missing implementation to fix, which is misleading. Deduplication is shared
/// with the WARN variant, so a given key is still reported at most once per
/// process.
pub fn debug_skipped_hook_handler_once(key: &str, message: impl FnOnce() -> String) -> bool {
    log_once_at(tracing::Level::DEBUG, key, message)
}

/// Returns `true` for a skipped handler `type` that is a *known* upstream type
/// whose runtime is owned by the declaring host rather than by codex.
///
/// `mcp_tool` is the only such type today. The bundled plugins (browser,
/// chrome, unified-computer-use) declare `{ "type": "mcp_tool", "tool":
/// "turn_ended" }` against `node_repl` / `cua_repl` so a host can notify a
/// running REPL that a turn ended and it should run its cleanup handlers. That
/// host — the Desktop app — launches the REPL worker and injects its
/// command/env; codex only parses the plugin manifest and does not own those MCP
/// connections. Skipping the handler is therefore correct behavior, not a
/// missing implementation, so callers should log it at DEBUG (see
/// [`debug_skipped_hook_handler_once`]) instead of WARN.
///
/// Every other skipped type is *not* host-owned and must keep warning, so a
/// genuinely unknown handler (e.g. a future `webhook`) still surfaces.
pub fn is_host_owned_skipped_hook_handler(handler_type: &str) -> bool {
    handler_type == "mcp_tool"
}

fn log_once_at(level: tracing::Level, key: &str, message: impl FnOnce() -> String) -> bool {
    if !skipped_hook_warning_is_new(key) {
        return false;
    }
    let message = message();
    match level {
        tracing::Level::ERROR => tracing::error!("{message}"),
        tracing::Level::WARN => tracing::warn!("{message}"),
        tracing::Level::INFO => tracing::info!("{message}"),
        tracing::Level::DEBUG => tracing::debug!("{message}"),
        tracing::Level::TRACE => tracing::trace!("{message}"),
    }
    true
}

/// Returns `true` the first time `key` is seen in this process, `false` after.
fn skipped_hook_warning_is_new(key: &str) -> bool {
    use std::collections::HashSet;
    use std::sync::Mutex;
    use std::sync::OnceLock;
    use std::sync::PoisonError;

    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let mut seen = SEEN
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    record_skipped_hook_warning_key(&mut seen, key)
}

/// Upper bound on the process-wide dedup set. Keys embed file/manifest paths,
/// so a long-lived process that keeps discovering new manifests would
/// otherwise grow this set without bound. Once the cap is reached new keys are
/// suppressed rather than evicted: repeating an old warning is worse than
/// missing a later one, and the first keys have already been reported.
const SKIPPED_HOOK_WARNING_SEEN_LIMIT: usize = 4096;

fn record_skipped_hook_warning_key(
    seen: &mut std::collections::HashSet<String>,
    key: &str,
) -> bool {
    if seen.contains(key) || seen.len() >= SKIPPED_HOOK_WARNING_SEEN_LIMIT {
        return false;
    }
    seen.insert(key.to_string());
    true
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

use pretty_assertions::assert_eq;

use std::collections::BTreeMap;

use super::HookEventsToml;
use super::HookHandlerConfig;
use super::HookStateToml;
use super::HooksFile;
use super::HooksFileLenient;
use super::HooksToml;
use super::ManagedHooksRequirementsToml;
use super::MatcherGroup;
use super::SKIPPED_HOOK_WARNING_SEEN_LIMIT;
use super::record_skipped_hook_warning_key;

/// A single unsupported handler must not drop the supported handlers in the
/// same document, and must be reported once in `skipped`.
#[test]
fn lenient_parse_keeps_command_and_skips_mcp_tool() {
    let parsed = HooksFileLenient::parse(
        r#"{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          { "type": "command", "command": "echo done" },
          { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" }
        ]
      }
    ]
  }
}"#,
    )
    .expect("document is valid JSON");

    assert_eq!(parsed.skipped.len(), 1);
    assert_eq!(parsed.skipped[0].event, "Stop");
    assert_eq!(parsed.skipped[0].handler_type, "mcp_tool");

    let stop = &parsed.file.hooks.stop;
    assert_eq!(stop.len(), 1);
    assert_eq!(stop[0].hooks.len(), 1, "the command handler must survive");
    assert_eq!(
        stop[0].hooks[0],
        HookHandlerConfig::Command {
            command: "echo done".to_string(),
            command_windows: None,
            timeout_sec: None,
            r#async: false,
            status_message: None,
        }
    );
}

/// An unknown event name must not affect hooks on known events in the same file.
#[test]
fn lenient_parse_ignores_unknown_event_without_touching_known_events() {
    let parsed = HooksFileLenient::parse(
        r#"{
  "hooks": {
    "Interrupt": [
      { "hooks": [ { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" } ] }
    ],
    "PreToolUse": [
      { "matcher": "^Bash$", "hooks": [ { "type": "command", "command": "pre" } ] }
    ]
  }
}"#,
    )
    .expect("document is valid JSON");

    // `Interrupt` is unknown, so its only handler is skipped as unsupported.
    assert_eq!(parsed.skipped.len(), 1);
    assert_eq!(parsed.skipped[0].event, "Interrupt");
    // The known event is unaffected.
    assert_eq!(parsed.file.hooks.pre_tool_use.len(), 1);
    assert_eq!(parsed.file.hooks.pre_tool_use[0].hooks.len(), 1);
    assert!(parsed.file.hooks.stop.is_empty());
}

/// A fully valid document must round-trip to the same `HooksFile` as the strict
/// parser, with no skipped handlers.
#[test]
fn lenient_parse_of_valid_document_matches_strict_parse() {
    let contents = r#"{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "^Bash$",
        "hooks": [
          { "type": "command", "command": "python3 /tmp/pre.py", "timeout": 10 }
        ]
      }
    ]
  }
}"#;
    let lenient = HooksFileLenient::parse(contents).expect("valid JSON");
    let strict: HooksFile = serde_json::from_str(contents).expect("strict parse");
    assert_eq!(lenient.file, strict);
    assert!(lenient.skipped.is_empty());
}

/// A document that is not a JSON object is rejected (so this type does not
/// shadow the path/array variants of the untagged manifest enum).
#[test]
fn lenient_parse_rejects_non_object_document() {
    assert!(HooksFileLenient::parse(r#""./hooks.json""#).is_err());
    assert!(HooksFileLenient::parse(r#"["a", "b"]"#).is_err());
    // Invalid JSON is also an error.
    assert!(HooksFileLenient::parse("{ not json").is_err());
}

/// A non-string `matcher` must not panic; the offending group is dropped with a
/// recorded reason while the rest of the document is kept.
#[test]
fn lenient_parse_non_string_matcher_does_not_panic() {
    let parsed = HooksFileLenient::parse(
        r#"{
  "hooks": {
    "Stop": [
      { "matcher": 5, "hooks": [ { "type": "command", "command": "x" } ] },
      { "matcher": "^ok$", "hooks": [ { "type": "command", "command": "y" } ] }
    ]
  }
}"#,
    )
    .expect("valid JSON must not panic on a bad matcher");

    // The malformed group is dropped and reported.
    assert_eq!(parsed.skipped.len(), 1);
    assert_eq!(parsed.skipped[0].event, "Stop");
    // The well-formed group survives.
    assert_eq!(parsed.file.hooks.stop.len(), 1);
    assert_eq!(parsed.file.hooks.stop[0].matcher.as_deref(), Some("^ok$"));
    assert_eq!(parsed.file.hooks.stop[0].hooks.len(), 1);
}

/// A completely legal document containing an empty matcher group must parse to
/// the same value as the strict parser, so positional hook keys do not shift.
#[test]
fn lenient_parse_preserves_empty_group_like_strict() {
    let contents = r#"{
  "hooks": {
    "PreToolUse": [
      { "matcher": "^Empty$", "hooks": [] },
      { "matcher": "^Bash$", "hooks": [ { "type": "command", "command": "pre" } ] }
    ]
  }
}"#;
    let lenient = HooksFileLenient::parse(contents).expect("valid JSON");
    let strict: HooksFile = serde_json::from_str(contents).expect("strict parse");

    assert!(lenient.skipped.is_empty());
    // Group count and order must match strict exactly.
    assert_eq!(lenient.file.hooks.pre_tool_use.len(), 2);
    assert_eq!(lenient.file, strict);
    // The second group's positional index must still be 1.
    assert_eq!(lenient.file.hooks.pre_tool_use[0].hooks.len(), 0);
    assert_eq!(lenient.file.hooks.pre_tool_use[1].hooks.len(), 1);
}

/// A group that omits the `hooks` key is a *valid* empty group (the field has
/// `#[serde(default)]`); it must be kept, not dropped, so positional hook keys
/// stay aligned with the strict parser.
#[test]
fn lenient_parse_missing_hooks_key_is_kept_like_strict() {
    let contents = r#"{
  "hooks": {
    "Stop": [
      { "matcher": "^x$" },
      { "hooks": [ { "type": "command", "command": "y" } ] }
    ]
  }
}"#;
    let lenient = HooksFileLenient::parse(contents).expect("valid JSON");
    let strict: HooksFile = serde_json::from_str(contents).expect("strict parse");

    assert!(lenient.skipped.is_empty());
    assert_eq!(lenient.file, strict);
    // Both groups are present; the second keeps index 1.
    assert_eq!(lenient.file.hooks.stop.len(), 2);
    assert_eq!(lenient.file.hooks.stop[0].hooks.len(), 0);
    assert_eq!(lenient.file.hooks.stop[1].hooks.len(), 1);
}

/// A group whose `hooks` value is present but not an array is malformed; it is
/// recorded, and the placeholder group is still kept so later groups keep their
/// indices.
#[test]
fn lenient_parse_records_malformed_group_but_keeps_placeholder() {
    let parsed = HooksFileLenient::parse(
        r#"{
  "hooks": {
    "Stop": [
      { "matcher": "^x$", "hooks": {} },
      { "hooks": [ { "type": "command", "command": "y" } ] }
    ]
  }
}"#,
    )
    .expect("valid JSON");

    assert_eq!(parsed.skipped.len(), 1);
    assert_eq!(parsed.skipped[0].event, "Stop");
    // Placeholder group kept (empty), so the real group is still at index 1.
    assert_eq!(parsed.file.hooks.stop.len(), 2);
    assert_eq!(parsed.file.hooks.stop[0].hooks.len(), 0);
    assert_eq!(parsed.file.hooks.stop[1].hooks.len(), 1);
}

#[test]
fn hooks_file_deserializes_existing_json_shape() {
    let parsed: HooksFile = serde_json::from_str(
        r#"{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "^Bash$",
        "hooks": [
          {
            "type": "command",
            "command": "python3 /tmp/pre.py",
            "timeout": 10,
            "statusMessage": "checking"
          }
        ]
      }
    ]
  }
}"#,
    )
    .expect("hooks.json should deserialize");

    assert_eq!(
        parsed,
        HooksFile {
            hooks: HookEventsToml {
                pre_tool_use: vec![MatcherGroup {
                    matcher: Some("^Bash$".to_string()),
                    hooks: vec![HookHandlerConfig::Command {
                        command: "python3 /tmp/pre.py".to_string(),
                        command_windows: None,
                        timeout_sec: Some(10),
                        r#async: false,
                        status_message: Some("checking".to_string()),
                    }],
                }],
                ..Default::default()
            },
        }
    );
}

#[test]
fn hook_events_deserialize_from_toml_arrays_of_tables() {
    let parsed: HookEventsToml = toml::from_str(
        r#"
[[PreToolUse]]
matcher = "^Bash$"

[[PreToolUse.hooks]]
type = "command"
command = "python3 /tmp/pre.py"
timeout = 10
statusMessage = "checking"
"#,
    )
    .expect("hook events TOML should deserialize");

    assert_eq!(
        parsed,
        HookEventsToml {
            pre_tool_use: vec![MatcherGroup {
                matcher: Some("^Bash$".to_string()),
                hooks: vec![HookHandlerConfig::Command {
                    command: "python3 /tmp/pre.py".to_string(),
                    command_windows: None,
                    timeout_sec: Some(10),
                    r#async: false,
                    status_message: Some("checking".to_string()),
                }],
            }],
            ..Default::default()
        }
    );
}

#[test]
fn hooks_toml_deserializes_inline_events_and_state_map() {
    let parsed: HooksToml = toml::from_str(
        r#"
[state."/tmp/hooks.json:pre_tool_use:0:0"]
enabled = false
trusted_hash = "sha256:abc123"

[[PreToolUse]]
matcher = "^Bash$"

[[PreToolUse.hooks]]
type = "command"
command = "python3 /tmp/pre.py"
"#,
    )
    .expect("hooks TOML should deserialize");

    assert_eq!(
        parsed,
        HooksToml {
            events: HookEventsToml {
                pre_tool_use: vec![MatcherGroup {
                    matcher: Some("^Bash$".to_string()),
                    hooks: vec![HookHandlerConfig::Command {
                        command: "python3 /tmp/pre.py".to_string(),
                        command_windows: None,
                        timeout_sec: None,
                        r#async: false,
                        status_message: None,
                    }],
                }],
                ..Default::default()
            },
            state: BTreeMap::from([(
                "/tmp/hooks.json:pre_tool_use:0:0".to_string(),
                HookStateToml {
                    enabled: Some(false),
                    trusted_hash: Some("sha256:abc123".to_string()),
                },
            )]),
        }
    );
}

#[test]
fn managed_hooks_requirements_flatten_hook_events() {
    let parsed: ManagedHooksRequirementsToml = toml::from_str(
        r#"
managed_dir = "/enterprise/place"

[[PreToolUse]]
matcher = "^Bash$"

[[PreToolUse.hooks]]
type = "command"
command = "python3 /enterprise/place/pre.py"
"#,
    )
    .expect("requirements hooks TOML should deserialize");

    assert_eq!(
        parsed,
        ManagedHooksRequirementsToml {
            managed_dir: Some(std::path::PathBuf::from("/enterprise/place")),
            windows_managed_dir: None,
            hooks: HookEventsToml {
                pre_tool_use: vec![MatcherGroup {
                    matcher: Some("^Bash$".to_string()),
                    hooks: vec![HookHandlerConfig::Command {
                        command: "python3 /enterprise/place/pre.py".to_string(),
                        command_windows: None,
                        timeout_sec: None,
                        r#async: false,
                        status_message: None,
                    }],
                }],
                ..Default::default()
            },
        }
    );
}

#[test]
fn hook_events_deserialize_windows_override_from_toml() {
    let parsed: HookEventsToml = toml::from_str(
        r#"
[[PreToolUse]]
matcher = "^Bash$"

[[PreToolUse.hooks]]
type = "command"
command = "bash /enterprise/hooks/pre.sh"
command_windows = "powershell -File C:\\enterprise\\hooks\\pre.ps1"
"#,
    )
    .expect("hook command Windows override TOML should deserialize");

    assert_eq!(
        parsed,
        HookEventsToml {
            pre_tool_use: vec![MatcherGroup {
                matcher: Some("^Bash$".to_string()),
                hooks: vec![HookHandlerConfig::Command {
                    command: "bash /enterprise/hooks/pre.sh".to_string(),
                    command_windows: Some(
                        r"powershell -File C:\enterprise\hooks\pre.ps1".to_string(),
                    ),
                    timeout_sec: None,
                    r#async: false,
                    status_message: None,
                }],
            }],
            ..Default::default()
        }
    );
}

#[test]
fn hook_events_deserialize_camel_case_windows_override_from_toml() {
    let parsed: HookEventsToml = toml::from_str(
        r#"
[[PreToolUse]]
matcher = "^Bash$"

[[PreToolUse.hooks]]
type = "command"
command = "bash /enterprise/hooks/pre.sh"
commandWindows = "powershell -File C:\\enterprise\\hooks\\pre.ps1"
"#,
    )
    .expect("camelCase hook command Windows override TOML should deserialize");

    assert_eq!(
        parsed,
        HookEventsToml {
            pre_tool_use: vec![MatcherGroup {
                matcher: Some("^Bash$".to_string()),
                hooks: vec![HookHandlerConfig::Command {
                    command: "bash /enterprise/hooks/pre.sh".to_string(),
                    command_windows: Some(
                        r"powershell -File C:\enterprise\hooks\pre.ps1".to_string(),
                    ),
                    timeout_sec: None,
                    r#async: false,
                    status_message: None,
                }],
            }],
            ..Default::default()
        }
    );
}

#[test]
fn skipped_hook_warning_dedups_within_seen_set() {
    let mut seen = std::collections::HashSet::new();
    assert!(record_skipped_hook_warning_key(&mut seen, "manifest-a:Stop:mcp_tool"));
    assert!(!record_skipped_hook_warning_key(
        &mut seen,
        "manifest-a:Stop:mcp_tool"
    ));
    assert_eq!(seen.len(), 1);
    assert!(record_skipped_hook_warning_key(&mut seen, "manifest-b:Stop:mcp_tool"));
    assert_eq!(seen.len(), 2);
}

#[test]
fn skipped_hook_warning_seen_set_is_capped() {
    let mut seen = std::collections::HashSet::new();
    for index in 0..SKIPPED_HOOK_WARNING_SEEN_LIMIT {
        assert!(
            record_skipped_hook_warning_key(&mut seen, &format!("key-{index}")),
            "key {index} should be recorded while under the cap"
        );
    }
    assert_eq!(seen.len(), SKIPPED_HOOK_WARNING_SEEN_LIMIT);
    assert!(
        !record_skipped_hook_warning_key(&mut seen, "key-over-cap"),
        "keys past the cap must be suppressed"
    );
    assert_eq!(
        seen.len(),
        SKIPPED_HOOK_WARNING_SEEN_LIMIT,
        "the set must not grow past the cap"
    );
    assert!(
        !record_skipped_hook_warning_key(&mut seen, "key-0"),
        "already-seen keys stay suppressed at the cap"
    );
}

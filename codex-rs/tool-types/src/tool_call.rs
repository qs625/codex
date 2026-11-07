use crate::FunctionCallError;
use crate::ToolName;
use crate::ToolPayload;
use protocol::models::ResponseItem;
use protocol::models::SearchToolCallParams;

// TODO: this is temporary and will disappear in the next PR as
// codex-extension-api becomes generic on Invocation.
#[derive(Clone, Debug)]
pub struct ToolCall {
    pub call_id: String,
    pub tool_name: ToolName,
    pub payload: ToolPayload,
}

/// Host-neutral metadata for one concrete tool invocation.
///
/// This is the portion of a runtime invocation that can be shared by tool
/// routers, nested runtimes, tracing, hooks, and future handler crates without
/// depending on `codex-core` session or turn state.
#[derive(Clone, Debug)]
pub struct ToolInvocationMetadata {
    pub call_id: String,
    pub tool_name: ToolName,
    pub source: ToolCallSource,
    pub payload: ToolPayload,
}

/// Identifies the runtime source that requested a tool invocation.
///
/// This stays in `tool-types` so tool dispatchers and nested runtimes can
/// share the contract without depending on `codex-core`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolCallSource {
    Direct,
    CodeMode {
        /// Runtime cell that issued the nested tool request.
        cell_id: String,
        /// Code-mode's per-cell tool invocation id. This is useful for
        /// debugging the JS/runtime bridge, but it is not the Codex tool call id
        /// because the runtime id only needs to be unique within one cell.
        runtime_tool_call_id: String,
    },
}

impl ToolCall {
    pub fn into_invocation_metadata(self, source: ToolCallSource) -> ToolInvocationMetadata {
        let Self {
            call_id,
            tool_name,
            payload,
        } = self;
        ToolInvocationMetadata {
            call_id,
            tool_name,
            source,
            payload,
        }
    }

    pub fn from_response_item(item: &ResponseItem) -> Result<Option<Self>, FunctionCallError> {
        match item {
            ResponseItem::FunctionCall {
                name,
                namespace,
                arguments,
                call_id,
                ..
            } => Ok(Some(Self {
                tool_name: ToolName::new(namespace.clone(), name.clone()),
                call_id: call_id.clone(),
                payload: ToolPayload::Function {
                    arguments: arguments.clone(),
                },
            })),
            ResponseItem::ToolSearchCall {
                call_id,
                execution,
                arguments,
                ..
            } if execution == "client" => {
                let call_id = call_id
                    .as_deref()
                    .filter(|call_id| !call_id.is_empty())
                    .ok_or_else(|| {
                        FunctionCallError::RespondToModel(
                            "tool_search call is missing a non-empty call id".to_string(),
                        )
                    })?
                    .to_string();
                let arguments: SearchToolCallParams = serde_json::from_value(arguments.clone())
                    .map_err(|err| {
                        FunctionCallError::RespondToModel(format!(
                            "failed to parse tool_search arguments: {err}"
                        ))
                    })?;
                Ok(Some(Self {
                    tool_name: ToolName::plain("tool_search"),
                    call_id,
                    payload: ToolPayload::ToolSearch { arguments },
                }))
            }
            ResponseItem::ToolSearchCall { .. } => Ok(None),
            ResponseItem::CustomToolCall {
                name,
                input,
                call_id,
                ..
            } => Ok(Some(Self {
                tool_name: ToolName::plain(name.clone()),
                call_id: call_id.clone(),
                payload: ToolPayload::Custom {
                    input: input.clone(),
                },
            })),
            _ => Ok(None),
        }
    }

    pub fn function_arguments(&self) -> Result<&str, FunctionCallError> {
        match &self.payload {
            ToolPayload::Function { arguments } => Ok(arguments),
            _ => Err(FunctionCallError::Fatal(format!(
                "tool {} invoked with incompatible payload",
                self.tool_name
            ))),
        }
    }

    /// Parses function arguments through a JSON value before deserializing `T`.
    ///
    /// Empty or whitespace-only arguments represent an empty object. Payload
    /// incompatibility remains fatal; JSON and typed argument errors are
    /// returned to the model without an additional error prefix.
    pub fn parse_json_arguments<T: for<'de> serde::Deserialize<'de>>(
        &self,
    ) -> Result<T, FunctionCallError> {
        let arguments = self.function_arguments()?;
        let value = if arguments.trim().is_empty() {
            serde_json::Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_str(arguments)
                .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))?
        };
        serde_json::from_value(value)
            .map_err(|err| FunctionCallError::RespondToModel(err.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct OptionalArgs {
        value: Option<u64>,
    }

    #[derive(Debug, PartialEq, serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct RequiredArgs {
        value: u64,
    }

    fn json_call(arguments: &str) -> ToolCall {
        ToolCall {
            call_id: "call-json".to_owned(),
            tool_name: ToolName::plain("example"),
            payload: ToolPayload::Function {
                arguments: arguments.to_owned(),
            },
        }
    }

    #[test]
    fn parse_json_arguments_empty_whitespace_and_objects() {
        for arguments in ["", " \t\r\n", "\u{2003}\u{00a0}", "{}"] {
            assert_eq!(
                json_call(arguments).parse_json_arguments::<OptionalArgs>(),
                Ok(OptionalArgs { value: None })
            );
            assert_eq!(
                json_call(arguments).parse_json_arguments::<RequiredArgs>(),
                Err(FunctionCallError::RespondToModel(
                    "missing field `value`".to_owned()
                ))
            );
        }
        assert_eq!(
            json_call(r#"{"value":7}"#).parse_json_arguments::<RequiredArgs>(),
            Ok(RequiredArgs { value: 7 })
        );
        assert_eq!(
            json_call(r#"{"value":null}"#).parse_json_arguments::<OptionalArgs>(),
            Ok(OptionalArgs { value: None })
        );
        assert_eq!(
            json_call(r#"{"value":1,"value":2}"#).parse_json_arguments::<RequiredArgs>(),
            Ok(RequiredArgs { value: 2 })
        );
    }

    #[test]
    fn parse_json_arguments_preserves_literal_syntax_errors() {
        for (arguments, expected) in [
            ("{", "EOF while parsing an object at line 1 column 1"),
            ("{}x", "trailing characters at line 1 column 3"),
            ("\u{2003}{}", "expected value at line 1 column 1"),
        ] {
            assert_eq!(
                json_call(arguments).parse_json_arguments::<RequiredArgs>(),
                Err(FunctionCallError::RespondToModel(expected.to_owned()))
            );
        }
    }

    #[test]
    fn parse_json_arguments_preserves_literal_typed_errors() {
        // Typed errors come from Value deserialization, without source locations.
        for (arguments, expected) in [
            (
                r#"{"value":true}"#,
                "invalid type: boolean `true`, expected u64",
            ),
            (r#"{"extra":1}"#, "unknown field `extra`, expected `value`"),
            ("null", "invalid type: null, expected struct RequiredArgs"),
            (
                "true",
                "invalid type: boolean `true`, expected struct RequiredArgs",
            ),
            (
                "[]",
                "invalid length 0, expected struct RequiredArgs with 1 element",
            ),
        ] {
            assert_eq!(
                json_call(arguments).parse_json_arguments::<RequiredArgs>(),
                Err(FunctionCallError::RespondToModel(expected.to_owned()))
            );
        }
    }

    #[test]
    fn parse_json_arguments_accepts_non_object_json_values() {
        for (arguments, expected) in [
            ("null", serde_json::Value::Null),
            ("[1,true]", serde_json::json!([1, true])),
            ("7", serde_json::json!(7)),
            (r#""text""#, serde_json::json!("text")),
        ] {
            assert_eq!(
                json_call(arguments).parse_json_arguments::<serde_json::Value>(),
                Ok(expected)
            );
        }
    }

    #[test]
    fn parse_json_arguments_rejects_payload_before_parsing() {
        for payload in [
            ToolPayload::Custom {
                input: "{".to_owned(),
            },
            ToolPayload::ToolSearch {
                arguments: SearchToolCallParams {
                    query: "query".to_owned(),
                    limit: None,
                },
            },
        ] {
            let call = ToolCall {
                payload,
                ..json_call("{")
            };
            assert_eq!(
                call.parse_json_arguments::<RequiredArgs>(),
                Err(FunctionCallError::Fatal(
                    "tool example invoked with incompatible payload".to_owned()
                ))
            );
        }
    }

    #[test]
    fn builds_function_tool_call_from_response_item() {
        let item = ResponseItem::FunctionCall {
            id: None,
            name: "exec_command".to_string(),
            namespace: Some("runtime.".to_string()),
            arguments: "{\"cmd\":\"pwd\"}".to_string(),
            call_id: "call-1".to_string(),
        };
        let call = ToolCall::from_response_item(&item)
            .expect("function call should parse")
            .expect("function call should produce tool call");

        assert_eq!(call.call_id, "call-1");
        assert_eq!(
            call.tool_name,
            ToolName::namespaced("runtime.", "exec_command")
        );
        let ToolPayload::Function { arguments } = call.payload else {
            panic!("expected function payload");
        };
        assert_eq!(arguments, "{\"cmd\":\"pwd\"}");
        assert!(matches!(
            item,
            ResponseItem::FunctionCall { call_id, .. } if call_id == "call-1"
        ));
    }

    #[test]
    fn builds_client_tool_search_call_from_response_item() {
        let item = ResponseItem::ToolSearchCall {
            id: None,
            call_id: Some("search-1".to_string()),
            status: None,
            execution: "client".to_string(),
            arguments: serde_json::json!({
                "query": "command tools",
                "limit": 3,
            }),
        };
        let call = ToolCall::from_response_item(&item)
            .expect("tool search call should parse")
            .expect("client tool search should produce tool call");

        assert_eq!(call.call_id, "search-1");
        assert_eq!(call.tool_name, ToolName::plain("tool_search"));
        let ToolPayload::ToolSearch { arguments } = call.payload else {
            panic!("expected tool search payload");
        };
        assert_eq!(arguments.query, "command tools");
        assert_eq!(arguments.limit, Some(3));
    }

    #[test]
    fn skips_non_client_tool_search_call() {
        let item = ResponseItem::ToolSearchCall {
            id: None,
            call_id: Some("search-1".to_string()),
            status: None,
            execution: "server".to_string(),
            arguments: serde_json::json!({
                "query": "command tools",
            }),
        };
        let call =
            ToolCall::from_response_item(&item).expect("non-client tool search should not error");

        assert!(call.is_none());
    }

    #[test]
    fn skips_server_tool_search_call_without_call_id() {
        let item = ResponseItem::ToolSearchCall {
            id: Some("server-search".to_string()),
            call_id: None,
            status: None,
            execution: "server".to_string(),
            arguments: serde_json::json!({
                "query": "command tools",
            }),
        };
        let call = ToolCall::from_response_item(&item)
            .expect("server tool search without call id should remain a non-client item");

        assert!(call.is_none());
    }

    #[test]
    fn builds_custom_tool_call_from_response_item() {
        let item = ResponseItem::CustomToolCall {
            id: None,
            status: None,
            call_id: "custom-1".to_string(),
            name: "code_mode".to_string(),
            input: "print(1)".to_string(),
        };
        let call = ToolCall::from_response_item(&item)
            .expect("custom tool call should parse")
            .expect("custom tool call should produce tool call");

        assert_eq!(call.call_id, "custom-1");
        assert_eq!(call.tool_name, ToolName::plain("code_mode"));
        let ToolPayload::Custom { input } = call.payload else {
            panic!("expected custom payload");
        };
        assert_eq!(input, "print(1)");
    }

    #[test]
    fn rejects_invalid_client_tool_search_calls_with_stable_errors() {
        for (call_id, expected) in [
            (
                None,
                "tool_search call is missing a non-empty call id".to_string(),
            ),
            (
                Some(String::new()),
                "tool_search call is missing a non-empty call id".to_string(),
            ),
        ] {
            let item = ResponseItem::ToolSearchCall {
                id: None,
                call_id,
                status: None,
                execution: "client".to_string(),
                arguments: serde_json::json!({"query": "command tools"}),
            };

            assert_eq!(
                ToolCall::from_response_item(&item).expect_err("missing call id should fail"),
                FunctionCallError::RespondToModel(expected)
            );
        }

        let malformed = ResponseItem::ToolSearchCall {
            id: None,
            call_id: Some("search-invalid".to_string()),
            status: None,
            execution: "client".to_string(),
            arguments: serde_json::json!({"limit": 3}),
        };
        assert_eq!(
            ToolCall::from_response_item(&malformed).expect_err("malformed arguments should fail"),
            FunctionCallError::RespondToModel(
                "failed to parse tool_search arguments: missing field `query`".to_string()
            )
        );
    }

    #[test]
    fn skips_rich_non_tool_items_without_consuming_sources() {
        let message_text = "message".repeat(1024);
        let message = ResponseItem::Message {
            id: Some("message-1".to_string()),
            role: "assistant".to_string(),
            content: vec![protocol::models::ContentItem::OutputText {
                text: message_text.clone(),
            }],
            phase: None,
        };
        assert!(
            ToolCall::from_response_item(&message)
                .expect("message classification should succeed")
                .is_none()
        );
        assert!(matches!(
            &message,
            ResponseItem::Message { content, .. }
                if matches!(
                    content.as_slice(),
                    [protocol::models::ContentItem::OutputText { text }]
                        if text == &message_text
                )
        ));

        let reasoning_text = "reasoning".repeat(1024);
        let reasoning = ResponseItem::Reasoning {
            id: "reasoning-1".to_string(),
            summary: vec![
                protocol::models::ReasoningItemReasoningSummary::SummaryText {
                    text: reasoning_text.clone(),
                },
            ],
            content: Some(vec![
                protocol::models::ReasoningItemContent::ReasoningText {
                    text: reasoning_text.clone(),
                },
            ]),
            encrypted_content: Some("encrypted".repeat(1024)),
        };
        assert!(
            ToolCall::from_response_item(&reasoning)
                .expect("reasoning classification should succeed")
                .is_none()
        );
        assert!(matches!(
            &reasoning,
            ResponseItem::Reasoning { summary, .. }
                if matches!(
                    summary.as_slice(),
                    [protocol::models::ReasoningItemReasoningSummary::SummaryText { text }]
                        if text == &reasoning_text
                )
        ));
    }
}

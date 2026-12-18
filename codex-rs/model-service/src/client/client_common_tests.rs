use super::*;
use crate::client::prompt::reserialize_shell_outputs;
use protocol::AgentPath;
use protocol::error::ModelInputItemKind;
use protocol::error::ModelInputItemReference;
use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::LocalShellAction;
use protocol::models::LocalShellExecAction;
use protocol::models::LocalShellStatus;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentOperation;
use tool_service_api::FreeformTool;
use tool_service_api::FreeformToolFormat;
use tool_service_api::JsonSchema;
use tool_service_api::ResponsesApiTool;
use tool_service_api::ToolSpec;

fn structured_shell_output_json(output: &str) -> String {
    serde_json::json!({
        "output": output,
        "metadata": {
            "exit_code": 7,
            "duration_seconds": 1.25,
        }
    })
    .to_string()
}

fn function_call(name: &str, call_id: &str) -> ResponseItem {
    ResponseItem::FunctionCall {
        id: None,
        name: name.to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: call_id.to_string(),
    }
}

fn function_output(call_id: &str, output: &str) -> ResponseItem {
    ResponseItem::FunctionCallOutput {
        call_id: call_id.to_string(),
        output: FunctionCallOutputPayload::from_text(output.to_string()),
    }
}

fn output_text(item: &ResponseItem) -> &str {
    let (ResponseItem::FunctionCallOutput { output, .. }
    | ResponseItem::CustomToolCallOutput { output, .. }) = item
    else {
        panic!("expected tool output");
    };
    let FunctionCallOutputBody::Text(text) = &output.body else {
        panic!("expected text output");
    };
    text
}

fn reserialized_shell_output(raw: &str) -> String {
    let mut items = vec![
        function_call("shell", "call"),
        function_output("call", raw),
    ];
    reserialize_shell_outputs(items.iter_mut());
    output_text(&items[1]).to_string()
}

fn freeform_apply_patch_tool() -> ToolSpec {
    ToolSpec::Freeform(FreeformTool {
        name: "apply_patch".to_string(),
        description: "apply patch".to_string(),
        format: FreeformToolFormat {
            r#type: "grammar".to_string(),
            syntax: "lark".to_string(),
            definition: "start: /.+/".to_string(),
        },
    })
}

fn function_apply_patch_tool() -> ToolSpec {
    ToolSpec::Function(ResponsesApiTool {
        name: "apply_patch".to_string(),
        description: "apply patch".to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(std::collections::BTreeMap::new(), None, None),
        output_schema: None,
    })
}

#[test]
fn formats_inter_agent_context_without_raw_json_envelope() {
    let communication = InterAgentCommunication::new(
        AgentPath::try_from("/root/worker").expect("author path"),
        AgentPath::root(),
        Vec::new(),
        "implementation is complete".to_string(),
        InterAgentOperation::SendMessage,
    )
    .with_trigger_turn(false);
    let prompt = Prompt {
        input: vec![ResponseItem::InterAgentCommunication {
            id: Some("collab-1".to_string()),
            communication,
        }],
        ..Prompt::default()
    };

    let formatted = prompt.get_formatted_input();
    let [
        ResponseItem::Message {
            role,
            content,
            phase,
            ..
        },
    ] = formatted.as_slice()
    else {
        panic!("inter-agent item should become one provider message");
    };
    assert_eq!(role, "user");
    assert_eq!(*phase, None);
    let [ContentItem::InputText { text }] = content.as_slice() else {
        panic!("inter-agent provider message should be text only");
    };
    assert!(text.contains("Author: /root/worker"));
    assert!(text.contains("Recipient: /"));
    assert!(text.contains("Operation: send_message"));
    assert!(text.contains("Content:\nimplementation is complete"));
    assert!(!text.trim_start().starts_with('{'));
    assert!(!text.contains("\"author\""));
    assert!(!text.contains("\"operation\""));
}

#[test]
fn formatted_responses_input_maps_call_and_output_to_one_transaction() {
    let prompt = Prompt {
        input: vec![
            ResponseItem::FunctionCall {
                id: None,
                name: "lookup".to_string(),
                namespace: None,
                arguments: "{}".to_string(),
                call_id: "call-1".to_string(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "call-1".to_string(),
                output: FunctionCallOutputPayload::from_text("done".to_string()),
            },
        ],
        ..Prompt::default()
    };

    let prepared = prompt.get_formatted_responses_input();

    assert_eq!(prepared.items.len(), 2);
    assert_eq!(prepared.sources.len(), 2);
    assert_eq!(prepared.sources[0], prepared.sources[1]);
    assert_eq!(
        prepared.sources[0],
        Some(ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: "call-1".to_string(),
        })
    );
}

#[test]
fn duplicate_call_ids_are_not_mapped_to_a_quarantine_target() {
    let prompt = Prompt {
        input: vec![
            ResponseItem::FunctionCall {
                id: None,
                name: "first".to_string(),
                namespace: None,
                arguments: "{}".to_string(),
                call_id: "duplicate".to_string(),
            },
            ResponseItem::CustomToolCall {
                id: None,
                status: None,
                call_id: "duplicate".to_string(),
                name: "second".to_string(),
                input: "{}".to_string(),
            },
        ],
        ..Prompt::default()
    };

    let prepared = prompt.get_formatted_responses_input();

    assert_eq!(prepared.sources, vec![None, None]);
}

#[test]
fn transaction_source_edge_cases_preserve_alignment_and_prompt_reuse() {
    let prompt = Prompt {
        input: vec![
            function_call("first", "duplicate"),
            function_output("duplicate", "between"),
            function_call("second", "duplicate"),
            function_call("third", "duplicate"),
            function_call("empty", ""),
            function_output("", "empty"),
            function_output("missing", "output only"),
            function_call("function", "kind-mismatch"),
            ResponseItem::CustomToolCallOutput {
                call_id: "kind-mismatch".to_string(),
                name: None,
                output: FunctionCallOutputPayload::from_text("wrong kind".to_string()),
            },
            ResponseItem::ToolSearchCall {
                id: None,
                call_id: None,
                status: None,
                execution: "search".to_string(),
                arguments: serde_json::json!({}),
            },
            ResponseItem::ToolSearchOutput {
                call_id: None,
                status: "completed".to_string(),
                execution: "search".to_string(),
                tools: Vec::new(),
            },
        ],
        ..Prompt::default()
    };

    let first = prompt.get_formatted_responses_input();
    let second = prompt.get_formatted_responses_input();
    let function_source = Some(ModelInputItemReference {
        kind: ModelInputItemKind::FunctionCall,
        call_id: "kind-mismatch".to_string(),
    });

    assert_eq!(
        first.sources,
        vec![
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            function_source,
            None,
            None,
            None,
        ]
    );
    assert_eq!(first.items, second.items);
    assert_eq!(first.sources, second.sources);
}

#[test]
fn quarantine_notice_is_bounded_and_does_not_include_raw_arguments() {
    let toxic = "x".repeat(2_000);
    let prompt = Prompt {
        input: vec![ResponseItem::ModelContextQuarantine {
            target: protocol::error::ModelContextQuarantineReference::ToolTransaction {
                kind: ModelInputItemKind::ToolSearchCall,
                call_id: "search-1".to_string(),
            },
            reason: toxic.clone(),
            error_code: Some("invalid_value".to_string()),
            error_param: Some("input[12].arguments.deep".to_string()),
        }],
        ..Prompt::default()
    };

    let formatted = prompt.get_formatted_input();
    let [ResponseItem::Message { content, .. }] = formatted.as_slice() else {
        panic!("quarantine should become one model-visible notice");
    };
    let [ContentItem::InputText { text }] = content.as_slice() else {
        panic!("quarantine notice should be plain input text");
    };
    assert!(text.contains("omitted one untrusted historical tool interaction"));
    assert!(!text.contains(&toxic));
    assert!(text.len() < 1_000);
}

#[test]
fn reserialize_shell_outputs_mutates_in_place_without_cloning_untouched_payload() {
    let large_text = "x".repeat(protocol::user_input::MAX_USER_INPUT_TEXT_CHARS);
    let mut items = vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText { text: large_text }],
            phase: None,
        },
        function_call("shell", "call-1"),
        function_output(
            "call-1",
            &structured_shell_output_json("Total output lines: 2\n\none\ntwo"),
        ),
    ];
    let ResponseItem::Message { content, .. } = &items[0] else {
        panic!("expected message");
    };
    let ContentItem::InputText { text } = &content[0] else {
        panic!("expected input text");
    };
    let original_ptr = text.as_ptr();

    reserialize_shell_outputs(items.iter_mut());

    let ResponseItem::Message { content, .. } = &items[0] else {
        panic!("expected message");
    };
    let ContentItem::InputText { text } = &content[0] else {
        panic!("expected input text");
    };
    assert_eq!(text.as_ptr(), original_ptr);
    assert_eq!(
        output_text(&items[2]),
        "Exit code: 7\nWall time: 1.25 seconds\nTotal output lines: 2\nOutput:\none\ntwo"
    );
}

#[test]
fn structured_shell_output_exact_bytes_cover_header_boundaries() {
    let cases = [
        (
            "",
            "Exit code: 7\nWall time: 1.25 seconds\nOutput:\n",
        ),
        (
            "one\n\"two\"\\three",
            "Exit code: 7\nWall time: 1.25 seconds\nOutput:\none\n\"two\"\\three",
        ),
        (
            "trailing\n",
            "Exit code: 7\nWall time: 1.25 seconds\nOutput:\ntrailing\n",
        ),
        (
            "Total output lines: 0\n",
            "Exit code: 7\nWall time: 1.25 seconds\nTotal output lines: 0\nOutput:\n",
        ),
        (
            "Total output lines: 1\n\n",
            "Exit code: 7\nWall time: 1.25 seconds\nTotal output lines: 1\nOutput:\n",
        ),
        (
            "Total output lines: 1\nbody",
            "Exit code: 7\nWall time: 1.25 seconds\nTotal output lines: 1\nOutput:\nbody",
        ),
        (
            "Total output lines: 2\n\nbody\n",
            "Exit code: 7\nWall time: 1.25 seconds\nTotal output lines: 2\nOutput:\nbody\n",
        ),
        (
            "Total output lines: bad\nbody",
            "Exit code: 7\nWall time: 1.25 seconds\nOutput:\nTotal output lines: bad\nbody",
        ),
        (
            "Total output lines: 4294967296\nbody",
            "Exit code: 7\nWall time: 1.25 seconds\nOutput:\nTotal output lines: 4294967296\nbody",
        ),
        (
            "Total output lines: 1",
            "Exit code: 7\nWall time: 1.25 seconds\nOutput:\nTotal output lines: 1",
        ),
    ];

    for (output, expected) in cases {
        let raw = structured_shell_output_json(output);
        assert_eq!(
            reserialized_shell_output(&raw),
            expected,
            "output={output:?}"
        );
    }
}

#[test]
fn structured_shell_output_exact_bytes_preserve_numeric_display_and_schema_failures() {
    let numeric_boundary = serde_json::json!({
        "output": "",
        "metadata": {
            "exit_code": i32::MIN,
            "duration_seconds": 0.0,
        }
    })
    .to_string();
    assert_eq!(
        reserialized_shell_output(&numeric_boundary),
        "Exit code: -2147483648\nWall time: 0 seconds\nOutput:\n"
    );

    for raw in [
        "{}",
        r#"{"metadata":{"exit_code":0,"duration_seconds":0}}"#,
        r#"{"output":""}"#,
        r#"{"output":7,"metadata":{"exit_code":0,"duration_seconds":0}}"#,
        r#"{"output":"","metadata":{"exit_code":"0","duration_seconds":0}}"#,
        r#"{"output":"","metadata":{"exit_code":0,"duration_seconds":"0"}}"#,
    ] {
        assert_eq!(reserialized_shell_output(raw), raw, "raw={raw}");
    }
}

#[test]
fn reserialize_shell_outputs_recognizes_all_supported_call_shapes() {
    let cases = vec![
        (
            function_call("shell", "function-shell"),
            function_output(
                "function-shell",
                &structured_shell_output_json("function shell"),
            ),
        ),
        (
            function_call("apply_patch", "function-patch"),
            function_output(
                "function-patch",
                &structured_shell_output_json("function patch"),
            ),
        ),
        (
            ResponseItem::LocalShellCall {
                id: Some("ignored-id".to_string()),
                call_id: Some("local-call-id".to_string()),
                status: LocalShellStatus::Completed,
                action: LocalShellAction::Exec(LocalShellExecAction {
                    command: vec!["echo".to_string()],
                    timeout_ms: None,
                    working_directory: None,
                    env: None,
                    user: None,
                }),
            },
            function_output(
                "local-call-id",
                &structured_shell_output_json("local call id"),
            ),
        ),
        (
            ResponseItem::LocalShellCall {
                id: Some("local-id-fallback".to_string()),
                call_id: None,
                status: LocalShellStatus::Completed,
                action: LocalShellAction::Exec(LocalShellExecAction {
                    command: vec!["echo".to_string()],
                    timeout_ms: None,
                    working_directory: None,
                    env: None,
                    user: None,
                }),
            },
            function_output(
                "local-id-fallback",
                &structured_shell_output_json("local id fallback"),
            ),
        ),
        (
            ResponseItem::CustomToolCall {
                id: None,
                status: Some("completed".to_string()),
                call_id: "custom-patch".to_string(),
                name: "apply_patch".to_string(),
                input: "*** Begin Patch".to_string(),
            },
            ResponseItem::CustomToolCallOutput {
                call_id: "custom-patch".to_string(),
                name: Some("apply_patch".to_string()),
                output: FunctionCallOutputPayload::from_text(structured_shell_output_json(
                    "custom patch",
                )),
            },
        ),
    ];

    for (call, output) in cases {
        let mut items = vec![call, output];
        reserialize_shell_outputs(items.iter_mut());
        assert!(output_text(&items[1]).starts_with("Exit code: 7\nWall time: 1.25 seconds"));
    }
}

#[test]
fn reserialize_shell_outputs_preserves_sequential_consumption_rules() {
    let valid = structured_shell_output_json("valid");
    let malformed = "{malformed";

    let mut output_before_call = vec![
        function_output("call", &valid),
        function_call("shell", "call"),
    ];
    reserialize_shell_outputs(output_before_call.iter_mut());
    assert_eq!(output_text(&output_before_call[0]), valid);

    let mut unrelated = vec![
        function_call("shell", "call"),
        function_output("other", &valid),
    ];
    reserialize_shell_outputs(unrelated.iter_mut());
    assert_eq!(output_text(&unrelated[1]), valid);

    let mut malformed_then_valid = vec![
        function_call("shell", "call"),
        function_output("call", malformed),
        function_output("call", &valid),
    ];
    reserialize_shell_outputs(malformed_then_valid.iter_mut());
    assert_eq!(output_text(&malformed_then_valid[1]), malformed);
    assert_eq!(output_text(&malformed_then_valid[2]), valid);

    let mut duplicate_valid = vec![
        function_call("shell", "call"),
        function_output("call", &valid),
        function_output("call", &valid),
    ];
    reserialize_shell_outputs(duplicate_valid.iter_mut());
    assert!(output_text(&duplicate_valid[1]).starts_with("Exit code: 7"));
    assert_eq!(output_text(&duplicate_valid[2]), valid);
}

#[test]
fn reserialize_shell_outputs_preserves_borrowed_id_state_boundaries() {
    let valid = structured_shell_output_json("valid");
    let mut items = vec![
        function_call("shell", "shared"),
        function_call("apply_patch", "shared"),
        function_output("shared", &valid),
        function_output("shared", &valid),
        function_call("shell", "shared"),
        ResponseItem::CustomToolCallOutput {
            call_id: "shared".to_string(),
            name: Some("apply_patch".to_string()),
            output: FunctionCallOutputPayload::from_text(valid.clone()),
        },
        ResponseItem::LocalShellCall {
            id: Some("fallback-id".to_string()),
            call_id: Some("preferred-id".to_string()),
            status: LocalShellStatus::Completed,
            action: LocalShellAction::Exec(LocalShellExecAction {
                command: vec!["echo".to_string()],
                timeout_ms: None,
                working_directory: None,
                env: None,
                user: None,
            }),
        },
        function_output("fallback-id", &valid),
        function_output("preferred-id", &valid),
        function_call("unsupported", "unsupported"),
        function_output("unsupported", &valid),
        function_call("shell", ""),
        function_output("", &valid),
    ];

    reserialize_shell_outputs(items.iter_mut());

    assert!(output_text(&items[2]).starts_with("Exit code: 7"));
    assert_eq!(output_text(&items[3]), valid);
    assert!(output_text(&items[5]).starts_with("Exit code: 7"));
    assert_eq!(output_text(&items[7]), valid);
    assert!(output_text(&items[8]).starts_with("Exit code: 7"));
    assert_eq!(output_text(&items[10]), valid);
    assert!(output_text(&items[12]).starts_with("Exit code: 7"));

    let prompt = Prompt {
        input: vec![
            function_call("apply_patch", "repeat"),
            function_output("repeat", &structured_shell_output_json("repeat")),
        ],
        tools: vec![freeform_apply_patch_tool()],
        ..Prompt::default()
    };
    let first = prompt.get_formatted_responses_input();
    let second = prompt.get_formatted_responses_input();
    assert_eq!(first.items, second.items);
    assert_eq!(first.sources, second.sources);
}

#[test]
fn formatted_responses_input_preserves_sources_and_freeform_gate() {
    let call = function_call("apply_patch", "call-1");
    let raw_output = structured_shell_output_json("patched");
    let output = function_output("call-1", &raw_output);
    let input = vec![call, output];

    let freeform = Prompt {
        input: input.clone(),
        tools: vec![freeform_apply_patch_tool()],
        ..Prompt::default()
    }
    .get_formatted_responses_input();
    let function_only = Prompt {
        input: input.clone(),
        tools: vec![function_apply_patch_tool()],
        ..Prompt::default()
    }
    .get_formatted_responses_input();
    let no_tools = Prompt {
        input,
        ..Prompt::default()
    }
    .get_formatted_responses_input();

    assert_eq!(freeform.items.len(), 2);
    assert_eq!(freeform.sources.len(), 2);
    assert_eq!(freeform.sources[0], freeform.sources[1]);
    assert_eq!(freeform.sources, function_only.sources);
    assert_eq!(freeform.sources, no_tools.sources);
    assert!(output_text(&freeform.items[1]).starts_with("Exit code: 7"));
    assert_eq!(output_text(&function_only.items[1]), raw_output);
    assert_eq!(output_text(&no_tools.items[1]), raw_output);
}

#[cfg(test)]
mod image_generation_provider_tests {
    use super::*;
    use crate::ModelClient;
    use crate::ModelTransportStateRegistry;
    use crate::client::AttemptInvocationBackend;
    use model_service_api::ApiRuntimeFactory;
    use model_service_api::ApiRuntimeFuture;
    use model_service_api::ApiError;
    use model_service_api::AuthProvider;
    use model_service_api::DisabledApiRuntimeFactory;
    use model_service_api::ImageGenerationClientRuntime;
    use model_service_api::ImageGenerationRequest;
    use model_service_api::ImageGenerationResult;
    use model_service_api::ModelAttemptInvocationContext;
    use model_service_api::ModelProviderInfo;
    use model_service_api::ModelProviderRequestSetup;
    use model_service_api::ModelVisibleImageIndex;
    use model_service_api::Provider as ApiProvider;
    use model_service_api::SharedAuthProvider;
    use model_service_api::WireApi;
    use protocol::SessionId;
    use protocol::ThreadId;
    use protocol::protocol::SessionSource;
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::sync::Mutex;

    #[derive(Default)]
    struct CapturedImageRequests {
        provider: Mutex<Option<ApiProvider>>,
        auth: Mutex<Option<SharedAuthProvider>>,
        requests: Mutex<Vec<(ImageGenerationRequest, String)>>,
    }

    struct RecordingImageFactory(Arc<CapturedImageRequests>);

    impl ApiRuntimeFactory for RecordingImageFactory {
        fn responses_websocket_connector(
            &self,
            provider: ApiProvider,
            auth: SharedAuthProvider,
        ) -> Box<dyn model_service_api::ResponsesWebsocketConnectorRuntime> {
            DisabledApiRuntimeFactory.responses_websocket_connector(provider, auth)
        }

        fn compact_client(
            &self,
            provider: ApiProvider,
            auth: SharedAuthProvider,
        ) -> Box<dyn model_service_api::CompactClientRuntime> {
            DisabledApiRuntimeFactory.compact_client(provider, auth)
        }

        fn memories_client(
            &self,
            provider: ApiProvider,
            auth: SharedAuthProvider,
        ) -> Box<dyn model_service_api::MemoriesClientRuntime> {
            DisabledApiRuntimeFactory.memories_client(provider, auth)
        }

        fn chat_completions_client(
            &self,
            provider: ApiProvider,
            auth: SharedAuthProvider,
        ) -> Box<dyn model_service_api::ChatCompletionsClientRuntime> {
            DisabledApiRuntimeFactory.chat_completions_client(provider, auth)
        }

        fn responses_client(
            &self,
            provider: ApiProvider,
            auth: SharedAuthProvider,
        ) -> Box<dyn model_service_api::ResponsesClientRuntime> {
            DisabledApiRuntimeFactory.responses_client(provider, auth)
        }

        fn image_generation_client(
            &self,
            provider: ApiProvider,
            auth: SharedAuthProvider,
        ) -> Box<dyn ImageGenerationClientRuntime> {
            *self.0.provider.lock().unwrap() = Some(provider);
            *self.0.auth.lock().unwrap() = Some(auth);
            Box::new(RecordingImageClient(Arc::clone(&self.0)))
        }

        fn arc_monitor_client(&self) -> Box<dyn model_service_api::ArcMonitorClientRuntime> {
            DisabledApiRuntimeFactory.arc_monitor_client()
        }
    }

    struct RecordingImageClient(Arc<CapturedImageRequests>);

    impl ImageGenerationClientRuntime for RecordingImageClient {
        fn generate(
            &self,
            request: ImageGenerationRequest,
            turn_id: String,
        ) -> ApiRuntimeFuture<'_, std::result::Result<ImageGenerationResult, ApiError>> {
            self.0.requests.lock().unwrap().push((request, turn_id));
            Box::pin(async {
                Ok(ImageGenerationResult {
                    base64: "Zm9v".to_string(),
                    output_format: "png".to_string(),
                })
            })
        }
    }

    fn provider(name: &str, base_url: &str, token: &str) -> ModelProviderInfo {
        ModelProviderInfo {
            name: name.to_string(),
            base_url: Some(base_url.to_string()),
            experimental_bearer_token: Some(token.to_string()),
            wire_api: WireApi::Responses,
            ..ModelProviderInfo::default()
        }
    }

    #[tokio::test]
    async fn image_generation_uses_configured_image_provider_not_llm_provider() {
        let captured = Arc::new(CapturedImageRequests::default());
        let llm_provider = provider(
            "Chat LLM",
            "https://chat.example.test/v1",
            "chat-key",
        );
        let image_provider = provider(
            "Images",
            "https://images.example.test/v1",
            "images-key",
        );
        let client = ModelClient::new_with_transport_registry(
            None,
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(RecordingImageFactory(Arc::clone(&captured))),
            Arc::new(crate::DefaultModelProviderFactory),
            llm_provider,
            Some(image_provider),
            SessionSource::Exec,
            None,
            HashMap::new(),
            false,
            false,
            None,
            None,
            Arc::new(ModelTransportStateRegistry::default()),
            "chat-llm".to_string(),
        );
        let setup = client.current_client_setup().await.unwrap();
        let capabilities = client.capabilities_for_client_setup(&setup);
        let session = client.new_session_with_setup(
            ModelProviderRequestSetup {
                auth: setup.auth,
                auth_source: setup.auth_source,
                api_provider: setup.api_provider,
                api_auth: setup.api_auth,
            },
            capabilities,
        );
        let context = session.attempt_invocation_context(
            AttemptInvocationBackend::Unavailable,
            ModelVisibleImageIndex::default(),
        );
        let result = context
            .generate_image(
                ImageGenerationRequest::Generate {
                    prompt: "a cat".to_string(),
                },
                "turn-1".to_string(),
            )
            .await
            .expect("image provider should serve the request");

        assert_eq!(result.base64, "Zm9v");
        let api_provider = captured.provider.lock().unwrap().clone().expect("provider captured");
        assert_eq!(api_provider.base_url, "https://images.example.test/v1");
        let auth = captured.auth.lock().unwrap().clone().expect("auth captured");
        let headers = auth.to_auth_headers();
        assert_eq!(
            headers
                .get(http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok()),
            Some("Bearer images-key")
        );
        assert_eq!(captured.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn image_generation_falls_back_to_model_transport_without_image_provider() {
        let captured = Arc::new(CapturedImageRequests::default());
        let llm_provider = provider(
            "Chat LLM",
            "https://chat.example.test/v1",
            "chat-key",
        );
        let client = ModelClient::new_with_transport_registry(
            None,
            SessionId::new(),
            ThreadId::new(),
            "test-installation".to_string(),
            Arc::new(RecordingImageFactory(Arc::clone(&captured))),
            Arc::new(crate::DefaultModelProviderFactory),
            llm_provider,
            None,
            SessionSource::Exec,
            None,
            HashMap::new(),
            false,
            false,
            None,
            None,
            Arc::new(ModelTransportStateRegistry::default()),
            "chat-llm".to_string(),
        );
        let setup = client.current_client_setup().await.unwrap();
        let api_provider = setup.api_provider.clone();
        let api_auth = Arc::clone(&setup.api_auth);
        let session = client.new_session();
        let context = session.attempt_invocation_context(
            AttemptInvocationBackend::Bound {
                api_provider,
                api_auth,
            },
            ModelVisibleImageIndex::default(),
        );
        context
            .generate_image(
                ImageGenerationRequest::Generate {
                    prompt: "a cat".to_string(),
                },
                "turn-1".to_string(),
            )
            .await
            .expect("legacy fallback should use the bound model provider");
        let provider = captured.provider.lock().unwrap().clone().expect("provider captured");
        assert_eq!(provider.base_url, "https://chat.example.test/v1");
    }
}

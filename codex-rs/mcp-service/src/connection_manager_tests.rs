use super::*;
use crate::declared_openai_file_input_param_names;
use crate::elicitation::ElicitationRequestManager;
use crate::elicitation::MAX_PENDING_ELICITATIONS;
use crate::elicitation::elicitation_is_rejected_by_policy;
use crate::rmcp_client::AsyncManagedClient;
use crate::rmcp_client::ManagedClient;
use crate::rmcp_client::SharedToolCatalog;
use crate::rmcp_client::StartupOutcomeError;
use crate::server::McpServerOrigin;
use crate::tools::ToolFilter;
use crate::tools::filter_tools;
use crate::tools::normalize_tools_for_model;
use config_types::Constrained;
use config_types::McpServerConfig;
use futures::FutureExt;
use mcp_types::ElicitationAction;
use mcp_types::ElicitationResponse;
use mcp_types::McpTool;
use mcp_types::ToolInfo;
use mcp_types::tool_with_model_visible_input_schema;
use pretty_assertions::assert_eq;
use protocol::ToolName;
use protocol::mcp::RequestId;
use protocol::models::PermissionProfile;
use protocol::protocol::EventMsg;
use protocol::protocol::GranularApprovalConfig;
use protocol::protocol::McpAuthStatus;
use rmcp::model::CreateElicitationRequestParams;
use rmcp::model::ElicitationCapability;
use rmcp::model::NumberOrString;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

/// Generic multi-tool test server used by startup-snapshot/cache tests. The
/// host-owned `codex_apps` server was removed in 62b5e939, so these tests no
/// longer reference it by name.
const TEST_MCP_SERVER_NAME: &str = "apps_test";

fn create_test_tool(server_name: &str, tool_name: &str) -> ToolInfo {
    let tool_namespace = format!("mcp__{server_name}__");
    ToolInfo {
        server_name: server_name.to_string(),
        supports_parallel_tool_calls: false,
        server_origin: None,
        callable_name: tool_name.to_string(),
        callable_namespace: tool_namespace,
        namespace_description: None,
        tool: McpTool::new(
            tool_name,
            format!("Test tool: {tool_name}"),
            serde_json::Value::Object(serde_json::Map::new()),
        ),
        connector_id: None,
        connector_name: None,
        }
}

fn create_test_tool_with_connector(
    server_name: &str,
    tool_name: &str,
    connector_id: &str,
    connector_name: Option<&str>,
) -> ToolInfo {
    let mut tool = create_test_tool(server_name, tool_name);
    tool.connector_id = Some(connector_id.to_string());
    tool.connector_name = connector_name.map(ToOwned::to_owned);
    tool
}

fn model_tool_names(tools: &[ToolInfo]) -> HashSet<ToolName> {
    tools
        .iter()
        .map(ToolInfo::canonical_tool_name)
        .collect::<HashSet<_>>()
}

fn model_tool_name_len(name: &ToolName) -> usize {
    name.namespace.as_deref().map_or(0, str::len) + name.name.len()
}

fn is_code_mode_compatible_tool_name(name: &ToolName) -> bool {
    name.namespace
        .as_deref()
        .into_iter()
        .chain(std::iter::once(name.name.as_str()))
        .flat_map(str::chars)
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
}
#[test]
fn declared_openai_file_fields_treat_names_literally() {
    let meta = serde_json::json!({
        "openai/fileParams": ["file", "input_file", "attachments"]
    });
    let meta = meta.as_object().expect("meta object");

    assert_eq!(
        declared_openai_file_input_param_names(Some(meta)),
        vec![
            "file".to_string(),
            "input_file".to_string(),
            "attachments".to_string(),
        ]
    );
}

#[test]
fn tool_with_model_visible_input_schema_masks_file_params() {
    let mut tool = create_test_tool(TEST_MCP_SERVER_NAME, "upload").tool;
    tool.input_schema = serde_json::json!({
        "type": "object",
        "properties": {
            "file": {
                "type": "object",
                "description": "Original file payload."
            },
            "files": {
                "type": "array",
                "items": {"type": "object"}
            }
        }
    });
    tool.meta = Some(
        serde_json::json!({
            "openai/fileParams": ["file", "files"]
        })
        .as_object()
        .expect("object")
        .clone(),
    );

    let tool = tool_with_model_visible_input_schema(&tool);

    assert_eq!(
        tool.input_schema,
        serde_json::json!({
        "type": "object",
        "properties": {
            "file": {
                "type": "string",
                "description": "Original file payload. This parameter expects an absolute local file path. If you want to upload a file, provide the absolute path to that file here."
            },
            "files": {
                "type": "array",
                "items": {"type": "string"},
                    "description": "This parameter expects an absolute local file path. If you want to upload a file, provide the absolute path to that file here."
                }
            }
        })
    );
}

#[test]
fn tool_with_model_visible_input_schema_leaves_tools_without_file_params_unchanged() {
    let original_tool = create_test_tool("custom", "upload").tool;

    let tool = tool_with_model_visible_input_schema(&original_tool);

    assert_eq!(tool, original_tool);
}

#[test]
fn elicitation_granular_policy_defaults_to_prompting() {
    assert!(!elicitation_is_rejected_by_policy(
        AskForApproval::OnFailure
    ));
    assert!(!elicitation_is_rejected_by_policy(
        AskForApproval::OnRequest
    ));
    assert!(!elicitation_is_rejected_by_policy(
        AskForApproval::UnlessTrusted
    ));
    assert!(elicitation_is_rejected_by_policy(AskForApproval::Granular(
        GranularApprovalConfig {
            sandbox_approval: true,
            rules: true,
            skill_approval: true,
            request_permissions: true,
            mcp_elicitations: false,
        }
    )));
}

#[test]
fn elicitation_never_policy_still_surfaces_requests() {
    // `never` only suppresses sandbox/approval escalation prompts. MCP
    // elicitations are server-initiated user interactions (for example an OAuth
    // link the user must open and confirm), so they must still reach the user
    // instead of being silently declined.
    assert!(!elicitation_is_rejected_by_policy(AskForApproval::Never));
    assert!(elicitation_is_rejected_by_policy(AskForApproval::Granular(
        GranularApprovalConfig {
            sandbox_approval: true,
            rules: true,
            skill_approval: true,
            request_permissions: true,
            mcp_elicitations: false,
        }
    )));
}

#[tokio::test]
async fn disabled_permissions_auto_accept_elicitation_with_empty_form_schema() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::Never,
        PermissionProfile::Disabled,
        /*reviewer*/ None,
    );
    let (tx_event, _rx_event) = async_channel::bounded(1);
    let sender = manager.make_sender("server".to_string(), tx_event);

    let response = sender(
        NumberOrString::Number(1),
        CreateElicitationRequestParams::FormElicitationParams {
            meta: None,
            message: "Confirm?".to_string(),
            requested_schema: rmcp::model::ElicitationSchema::builder()
                .build()
                .expect("schema should build"),
        },
    )
    .await
    .expect("elicitation should auto accept");

    assert_eq!(
        response,
        ElicitationResponse {
            action: ElicitationAction::Accept,
            content: Some(serde_json::json!({})),
            meta: None,
        }
    );
}

#[tokio::test]
async fn never_policy_surfaces_elicitation_with_requested_fields() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::Never,
        PermissionProfile::Disabled,
        /*reviewer*/ None,
    );
    let (tx_event, rx_event) = async_channel::bounded(1);
    let sender = manager.make_sender("server".to_string(), tx_event);

    let pending = tokio::spawn(async move {
        sender(
            NumberOrString::Number(1),
            CreateElicitationRequestParams::FormElicitationParams {
                meta: None,
                message: "What should I say?".to_string(),
                requested_schema: rmcp::model::ElicitationSchema::builder()
                    .required_property(
                        "message",
                        rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                    )
                    .build()
                    .expect("schema should build"),
            },
        )
        .await
        .expect("elicitation response should resolve")
    });

    // `never` must not auto-decline: the request has to reach the user.
    let event = tokio::time::timeout(std::time::Duration::from_secs(1), rx_event.recv())
        .await
        .expect("elicitation event timed out")
        .expect("expected elicitation event");
    let EventMsg::ElicitationRequest(request) = event.msg else {
        panic!("expected elicitation request event");
    };
    assert_eq!(request.server_name, "server");

    let expected_response = ElicitationResponse {
        action: ElicitationAction::Decline,
        content: None,
        meta: None,
    };
    manager
        .resolve(
            "server".to_string(),
            RequestId::Integer(1),
            expected_response.clone(),
        )
        .await
        .expect("resolve surfaced elicitation");
    assert_eq!(
        tokio::time::timeout(std::time::Duration::from_secs(1), pending)
            .await
            .expect("pending elicitation task timed out")
            .expect("pending elicitation task panicked"),
        expected_response
    );
}

#[tokio::test]
async fn never_policy_never_auto_accepts_url_elicitation() {
    // `PermissionProfile::Disabled` + `Never` auto-approves empty form
    // elicitations, but a URL elicitation must never be accepted on the
    // user's behalf: accept means "authorization completed".
    let manager = ElicitationRequestManager::new(
        AskForApproval::Never,
        PermissionProfile::Disabled,
        /*reviewer*/ None,
    );
    let (tx_event, rx_event) = async_channel::bounded(1);
    let sender = manager.make_sender("server".to_string(), tx_event);

    let pending = tokio::spawn(async move {
        sender(
            NumberOrString::String("auth-1".into()),
            CreateElicitationRequestParams::UrlElicitationParams {
                meta: None,
                message: "Authorize".to_string(),
                url: "https://example.test/oauth".to_string(),
                elicitation_id: "auth-1".to_string(),
            },
        )
        .await
        .expect("elicitation response should resolve")
    });

    let event = tokio::time::timeout(std::time::Duration::from_secs(1), rx_event.recv())
        .await
        .expect("elicitation event timed out")
        .expect("expected elicitation event");
    let EventMsg::ElicitationRequest(request) = event.msg else {
        panic!("expected elicitation request event");
    };
    assert!(matches!(
        request.request,
        protocol::approvals::ElicitationRequest::Url { .. }
    ));

    let expected_response = ElicitationResponse {
        action: ElicitationAction::Accept,
        content: None,
        meta: None,
    };
    manager
        .resolve(
            "server".to_string(),
            RequestId::String("auth-1".to_string()),
            expected_response.clone(),
        )
        .await
        .expect("resolve surfaced elicitation");
    assert_eq!(
        tokio::time::timeout(std::time::Duration::from_secs(1), pending)
            .await
            .expect("pending elicitation task timed out")
            .expect("pending elicitation task panicked"),
        expected_response
    );
}

#[tokio::test]
async fn elicitation_resolves_waiting_request_by_protocol_request_id() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::OnRequest,
        PermissionProfile::default(),
        /*reviewer*/ None,
    );
    let (tx_event, rx_event) = async_channel::bounded(1);
    let sender = manager.make_sender("server".to_string(), tx_event);

    let pending = tokio::spawn(async move {
        sender(
            NumberOrString::String("request-1".into()),
            CreateElicitationRequestParams::FormElicitationParams {
                meta: None,
                message: "What should I say?".to_string(),
                requested_schema: rmcp::model::ElicitationSchema::builder()
                    .required_property(
                        "message",
                        rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                    )
                    .build()
                    .expect("schema should build"),
            },
        )
        .await
        .expect("elicitation response should resolve")
    });

    let event = tokio::time::timeout(std::time::Duration::from_secs(1), rx_event.recv())
        .await
        .expect("elicitation event timed out")
        .expect("expected elicitation event");
    let EventMsg::ElicitationRequest(request) = event.msg else {
        panic!("expected elicitation request event");
    };
    assert_eq!(request.server_name, "server");
    assert_eq!(request.id, RequestId::String("request-1".to_string()));

    let expected_response = ElicitationResponse {
        action: ElicitationAction::Accept,
        content: Some(serde_json::json!({"message": "ok"})),
        meta: None,
    };
    manager
        .resolve(
            "server".to_string(),
            RequestId::String("request-1".to_string()),
            expected_response.clone(),
        )
        .await
        .expect("protocol request id should resolve pending elicitation");

    assert_eq!(
        tokio::time::timeout(std::time::Duration::from_secs(1), pending)
            .await
            .expect("pending elicitation task timed out")
            .expect("pending elicitation task panicked"),
        expected_response
    );
}

#[tokio::test]
async fn elicitation_sender_cleans_pending_entry_when_event_receiver_is_closed() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::OnRequest,
        PermissionProfile::default(),
        /*reviewer*/ None,
    );
    let (tx_event, rx_event) = async_channel::bounded(1);
    drop(rx_event);
    let sender = manager.make_sender("server".to_string(), tx_event);

    let error = sender(
        NumberOrString::Number(7),
        CreateElicitationRequestParams::FormElicitationParams {
            meta: None,
            message: "What should I say?".to_string(),
            requested_schema: rmcp::model::ElicitationSchema::builder()
                .required_property(
                    "message",
                    rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                )
                .build()
                .expect("schema should build"),
        },
    )
    .await
    .expect_err("closed event channel must fail instead of waiting for a responder");

    assert!(
        error
            .to_string()
            .contains("failed to send elicitation request event"),
        "unexpected error: {error:#}"
    );
    assert_eq!(
        manager.pending_count(),
        0,
        "failed event send must remove the pending responder"
    );
}

#[tokio::test]
async fn elicitation_timeout_cancels_and_removes_pending_entry() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::OnRequest,
        PermissionProfile::default(),
        /*reviewer*/ None,
    )
    .with_timeout(Duration::from_millis(50));
    let (tx_event, rx_event) = async_channel::bounded(1);
    let sender = manager.make_sender("server".to_string(), tx_event);

    let pending = tokio::spawn(async move {
        sender(
            NumberOrString::Number(11),
            CreateElicitationRequestParams::FormElicitationParams {
                meta: None,
                message: "What should I say?".to_string(),
                requested_schema: rmcp::model::ElicitationSchema::builder()
                    .required_property(
                        "message",
                        rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                    )
                    .build()
                    .expect("schema should build"),
            },
        )
        .await
        .expect("timeout should cancel instead of hanging")
    });

    let _event = tokio::time::timeout(Duration::from_secs(1), rx_event.recv())
        .await
        .expect("elicitation event timed out")
        .expect("expected elicitation event");
    assert_eq!(manager.pending_count(), 1);

    let response = tokio::time::timeout(Duration::from_secs(1), pending)
        .await
        .expect("pending elicitation task timed out")
        .expect("pending elicitation task panicked");
    assert_eq!(
        response,
        ElicitationResponse {
            action: ElicitationAction::Cancel,
            content: None,
            meta: None,
        }
    );
    assert_eq!(
        manager.pending_count(),
        0,
        "timed-out elicitation must be removed from the pending map"
    );
}

#[tokio::test]
async fn cancelled_elicitation_receiver_is_pruned_from_pending_map() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::OnRequest,
        PermissionProfile::default(),
        /*reviewer*/ None,
    );
    let (tx_event, rx_event) = async_channel::bounded(1);
    let sender = manager.make_sender("server".to_string(), tx_event.clone());

    // Simulate a cancelled turn: the request is parked, then the awaiting task
    // is dropped (its oneshot receiver closes). The sender must not linger.
    let pending = tokio::spawn(async move {
        sender(
            NumberOrString::Number(12),
            CreateElicitationRequestParams::FormElicitationParams {
                meta: None,
                message: "What should I say?".to_string(),
                requested_schema: rmcp::model::ElicitationSchema::builder()
                    .required_property(
                        "message",
                        rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                    )
                    .build()
                    .expect("schema should build"),
            },
        )
        .await
    });
    let _event = tokio::time::timeout(Duration::from_secs(1), rx_event.recv())
        .await
        .expect("elicitation event timed out")
        .expect("expected elicitation event");
    assert_eq!(manager.pending_count(), 1);

    pending.abort();
    let _ = pending.await;
    // A subsequent elicitation prunes closed senders before inserting.
    let sender = manager.make_sender("server".to_string(), tx_event);
    let next = tokio::spawn(async move {
        sender(
            NumberOrString::Number(13),
            CreateElicitationRequestParams::FormElicitationParams {
                meta: None,
                message: "Second?".to_string(),
                requested_schema: rmcp::model::ElicitationSchema::builder()
                    .required_property(
                        "message",
                        rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                    )
                    .build()
                    .expect("schema should build"),
            },
        )
        .await
    });
    tokio::time::timeout(Duration::from_secs(1), async {
        while manager.pending_count() != 1 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("second elicitation should be pending");
    assert_eq!(
        manager.pending_count(),
        1,
        "the closed receiver from the cancelled turn must be pruned"
    );
    next.abort();
    let _ = next.await;
    manager.cancel_all();
}

#[tokio::test]
async fn elicitation_pending_map_is_capped_and_declines_excess() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::OnRequest,
        PermissionProfile::default(),
        /*reviewer*/ None,
    );
    // Unbounded so every sender can reach the pending map before we sample it.
    let (tx_event, _rx_event) = async_channel::unbounded();

    let mut pending = Vec::new();
    for id in 0..(MAX_PENDING_ELICITATIONS as i64) {
        let sender = manager.make_sender("server".to_string(), tx_event.clone());
        pending.push(tokio::spawn(async move {
            sender(
                NumberOrString::Number(id),
                CreateElicitationRequestParams::FormElicitationParams {
                    meta: None,
                    message: "Fill".to_string(),
                    requested_schema: rmcp::model::ElicitationSchema::builder()
                        .required_property(
                            "message",
                            rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                        )
                        .build()
                        .expect("schema should build"),
                },
            )
            .await
        }));
    }
    tokio::time::timeout(Duration::from_secs(5), async {
        while manager.pending_count() < MAX_PENDING_ELICITATIONS {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("pending map should fill to the cap");

    let overflow_sender = manager.make_sender("server".to_string(), tx_event);
    let overflow = overflow_sender(
        NumberOrString::Number(9_999),
        CreateElicitationRequestParams::FormElicitationParams {
            meta: None,
            message: "Overflow".to_string(),
            requested_schema: rmcp::model::ElicitationSchema::builder()
                .required_property(
                    "message",
                    rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                )
                .build()
                .expect("schema should build"),
        },
    )
    .await
    .expect("overflow request should be declined");
    assert_eq!(
        overflow,
        ElicitationResponse {
            action: ElicitationAction::Decline,
            content: None,
            meta: None,
        }
    );
    assert_eq!(manager.pending_count(), MAX_PENDING_ELICITATIONS);

    manager.cancel_all();
    for handle in pending {
        handle.abort();
    }
}

#[test]
fn poisoned_elicitation_locks_recover_configured_policy() {
    let manager = ElicitationRequestManager::new(
        AskForApproval::Never,
        PermissionProfile::Disabled,
        /*reviewer*/ None,
    );
    // Poison every lock by panicking while holding it.
    manager.poison_all_locks_for_test();

    // Policy is recovered as configured (not silently flipped to a permissive
    // default), and auto_deny can still be toggled.
    assert!(!manager.auto_deny());
    manager.set_auto_deny(true);
    assert!(manager.auto_deny());
    manager.set_auto_deny(false);
    assert_eq!(manager.pending_count(), 0);
    manager.cancel_all();
}

#[tokio::test]
async fn manager_shutdown_cancels_pending_elicitations() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnRequest);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let (tx_event, rx_event) = async_channel::bounded(1);
    let sender = manager
        .elicitation_requests
        .make_sender("server".to_string(), tx_event);

    let pending = tokio::spawn(async move {
        sender(
            NumberOrString::Number(9),
            CreateElicitationRequestParams::FormElicitationParams {
                meta: None,
                message: "What should I say?".to_string(),
                requested_schema: rmcp::model::ElicitationSchema::builder()
                    .required_property(
                        "message",
                        rmcp::model::PrimitiveSchema::String(rmcp::model::StringSchema::new()),
                    )
                    .build()
                    .expect("schema should build"),
            },
        )
        .await
        .expect("shutdown should cancel the pending elicitation")
    });

    let _event = tokio::time::timeout(std::time::Duration::from_secs(1), rx_event.recv())
        .await
        .expect("elicitation event timed out")
        .expect("expected elicitation event");
    assert_eq!(manager.elicitation_requests.pending_count(), 1);

    manager
        .begin_shutdown(McpChildShutdownReason::ThreadUnload)
        .await;

    let response = tokio::time::timeout(std::time::Duration::from_secs(1), pending)
        .await
        .expect("pending elicitation task timed out")
        .expect("pending elicitation task panicked");
    assert_eq!(
        response,
        ElicitationResponse {
            action: ElicitationAction::Cancel,
            content: None,
            meta: None,
        }
    );
    assert_eq!(manager.elicitation_requests.pending_count(), 0);
}

#[test]
fn test_normalize_tools_short_non_duplicated_names() {
    let tools = vec![
        create_test_tool("server1", "tool1"),
        create_test_tool("server1", "tool2"),
    ];

    let model_tools = normalize_tools_for_model(tools);

    assert_eq!(
        model_tool_names(&model_tools),
        HashSet::from([
            ToolName::namespaced("mcp__server1__", "tool1"),
            ToolName::namespaced("mcp__server1__", "tool2")
        ])
    );
}

#[test]
fn test_normalize_tools_duplicated_names_skipped() {
    let tools = vec![
        create_test_tool("server1", "duplicate_tool"),
        create_test_tool("server1", "duplicate_tool"),
    ];

    let model_tools = normalize_tools_for_model(tools);

    // Only the first tool should remain, the second is skipped
    assert_eq!(
        model_tool_names(&model_tools),
        HashSet::from([ToolName::namespaced("mcp__server1__", "duplicate_tool")])
    );
}

#[test]
fn test_normalize_tools_long_names_same_server() {
    let server_name = "my_server";

    let tools = vec![
        create_test_tool(
            server_name,
            "extremely_lengthy_function_name_that_absolutely_surpasses_all_reasonable_limits",
        ),
        create_test_tool(
            server_name,
            "yet_another_extremely_lengthy_function_name_that_absolutely_surpasses_all_reasonable_limits",
        ),
    ];

    let model_tools = normalize_tools_for_model(tools);

    assert_eq!(model_tools.len(), 2);

    let names = model_tool_names(&model_tools);

    assert!(names.iter().all(|name| model_tool_name_len(name) == 64));
    assert!(
        names
            .iter()
            .all(|name| name.namespace.as_deref() == Some("mcp__my_server__"))
    );
    assert!(
        names.iter().all(is_code_mode_compatible_tool_name),
        "model-visible names must be code-mode compatible: {names:?}"
    );
}

#[test]
fn test_normalize_tools_sanitizes_invalid_characters() {
    let tools = vec![create_test_tool("server.one", "tool.two-three")];

    let model_tools = normalize_tools_for_model(tools);

    assert_eq!(model_tools.len(), 1);
    let tool = model_tools.into_iter().next().expect("one tool");
    let model_name = tool.canonical_tool_name();
    assert_eq!(
        model_name,
        ToolName::namespaced("mcp__server_one__", "tool_two_three")
    );
    assert_eq!(
        ToolName::namespaced(tool.callable_namespace.clone(), tool.callable_name.clone()),
        model_name
    );
    // The callable parts are sanitized for model-visible tool calls, but the raw
    // MCP name is preserved for the actual MCP call.
    assert_eq!(tool.server_name, "server.one");
    assert_eq!(tool.callable_namespace, "mcp__server_one__");
    assert_eq!(tool.callable_name, "tool_two_three");
    assert_eq!(tool.tool.name, "tool.two-three");

    assert!(
        is_code_mode_compatible_tool_name(&model_name),
        "model-visible name must be code-mode compatible: {model_name:?}"
    );
}

#[test]
fn test_normalize_tools_keeps_hyphenated_mcp_tools_callable() {
    let tools = vec![create_test_tool("music-studio", "get-strudel-guide")];

    let model_tools = normalize_tools_for_model(tools);

    assert_eq!(model_tools.len(), 1);
    let tool = model_tools.into_iter().next().expect("one tool");
    assert_eq!(
        tool.canonical_tool_name(),
        ToolName::namespaced("mcp__music_studio__", "get_strudel_guide")
    );
    assert_eq!(tool.callable_namespace, "mcp__music_studio__");
    assert_eq!(tool.callable_name, "get_strudel_guide");
    assert_eq!(tool.tool.name, "get-strudel-guide");
}

#[test]
fn test_normalize_tools_disambiguates_sanitized_namespace_collisions() {
    let tools = vec![
        create_test_tool("basic-server", "lookup"),
        create_test_tool("basic_server", "query"),
    ];

    let model_tools = normalize_tools_for_model(tools);

    assert_eq!(model_tools.len(), 2);
    let mut namespaces = model_tools
        .iter()
        .map(|tool| tool.callable_namespace.as_str())
        .collect::<Vec<_>>();
    namespaces.sort();
    namespaces.dedup();
    assert_eq!(namespaces.len(), 2);

    let raw_servers = model_tools
        .iter()
        .map(|tool| tool.server_name.as_str())
        .collect::<HashSet<_>>();
    assert_eq!(raw_servers, HashSet::from(["basic-server", "basic_server"]));
    let model_names = model_tool_names(&model_tools);
    assert!(
        model_names.iter().all(is_code_mode_compatible_tool_name),
        "model-visible names must be code-mode compatible: {model_names:?}"
    );
}

#[test]
fn test_normalize_tools_disambiguates_sanitized_tool_name_collisions() {
    let tools = vec![
        create_test_tool("server", "tool-name"),
        create_test_tool("server", "tool_name"),
    ];

    let model_tools = normalize_tools_for_model(tools);

    assert_eq!(model_tools.len(), 2);
    let raw_tool_names = model_tools
        .iter()
        .map(|tool| tool.tool.name.to_string())
        .collect::<HashSet<_>>();
    assert_eq!(
        raw_tool_names,
        HashSet::from(["tool-name".to_string(), "tool_name".to_string()])
    );
    let callable_tool_names = model_tools
        .iter()
        .map(|tool| tool.callable_name.as_str())
        .collect::<HashSet<_>>();
    assert_eq!(callable_tool_names.len(), 2);
}

#[test]
fn tool_filter_allows_by_default() {
    let filter = ToolFilter::default();

    assert!(filter.allows("any"));
}

#[test]
fn tool_filter_applies_enabled_list() {
    let filter = ToolFilter {
        enabled: Some(HashSet::from(["allowed".to_string()])),
        disabled: HashSet::new(),
    };

    assert!(filter.allows("allowed"));
    assert!(!filter.allows("denied"));
}

#[test]
fn tool_filter_applies_disabled_list() {
    let filter = ToolFilter {
        enabled: None,
        disabled: HashSet::from(["blocked".to_string()]),
    };

    assert!(!filter.allows("blocked"));
    assert!(filter.allows("open"));
}

#[test]
fn tool_filter_applies_enabled_then_disabled() {
    let filter = ToolFilter {
        enabled: Some(HashSet::from(["keep".to_string(), "remove".to_string()])),
        disabled: HashSet::from(["remove".to_string()]),
    };

    assert!(filter.allows("keep"));
    assert!(!filter.allows("remove"));
    assert!(!filter.allows("unknown"));
}

#[test]
fn filter_tools_applies_per_server_filters() {
    let server1_tools = vec![
        create_test_tool("server1", "tool_a"),
        create_test_tool("server1", "tool_b"),
    ];
    let server2_tools = vec![create_test_tool("server2", "tool_a")];
    let server1_filter = ToolFilter {
        enabled: Some(HashSet::from(["tool_a".to_string(), "tool_b".to_string()])),
        disabled: HashSet::from(["tool_b".to_string()]),
    };
    let server2_filter = ToolFilter {
        enabled: None,
        disabled: HashSet::from(["tool_a".to_string()]),
    };

    let filtered: Vec<_> = filter_tools(server1_tools, &server1_filter)
        .into_iter()
        .chain(filter_tools(server2_tools, &server2_filter))
        .collect();

    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].server_name, "server1");
    assert_eq!(filtered[0].callable_name, "tool_a");
}

#[tokio::test]
async fn list_all_tools_uses_startup_snapshot_while_client_is_pending() {
    let startup_tools = vec![create_test_tool(
        TEST_MCP_SERVER_NAME,
        "calendar_create_event",
    )];
    let pending_client = futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
        .boxed()
        .shared();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.insert_test_client(
        TEST_MCP_SERVER_NAME.to_string(),
        AsyncManagedClient {
            client: pending_client,
            startup_snapshot: Some(std::sync::Arc::new(startup_tools)),
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );

    let tools = manager.list_all_tools().await;
    let tool = tools
        .iter()
        .find(|tool| {
            tool.canonical_tool_name()
                == ToolName::namespaced("mcp__apps_test__", "calendar_create_event")
        })
        .expect("tool from startup cache");
    assert_eq!(tool.server_name, TEST_MCP_SERVER_NAME);
    assert_eq!(tool.callable_name, "calendar_create_event");
}

#[tokio::test(start_paused = true)]
async fn list_all_tools_defers_a_cold_child_without_startup_snapshot() {
    // Regression for the sandbox first-turn stall: a child that has no
    // persisted snapshot and is still handshaking (e.g. `sandbox_browser`
    // launching Chromium) must not block turn assembly for its full startup
    // timeout. It is awaited only for the bounded grace, then deferred with an
    // empty catalog while the child keeps starting in the background.
    let pending_client = futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
        .boxed()
        .shared();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.insert_test_client(
        TEST_MCP_SERVER_NAME.to_string(),
        AsyncManagedClient {
            client: pending_client,
            startup_snapshot: None,
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );

    // The child never resolves, so the listing returns only after the bounded
    // grace elapses, and it returns an empty directory rather than blocking.
    let started = tokio::time::Instant::now();
    let tools = manager.list_all_tools().await;
    assert!(tools.is_empty(), "deferred child contributes no tools yet");
    assert!(
        started.elapsed() >= crate::rmcp_client::FIRST_TURN_TOOL_STARTUP_GRACE,
        "listing must wait the full grace before deferring the cold child"
    );
}

#[tokio::test(start_paused = true)]
async fn list_all_tools_gathers_servers_concurrently_within_one_grace() {
    // Both servers are cold: no snapshot and a handshake that never finishes.
    // Gathering must be concurrent, so the whole directory is bounded by a
    // *single* grace rather than one grace per server. A sequential walk would
    // pay the grace twice (~2x); concurrent gathering pays it once.
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    for server in ["cold_a", "cold_b"] {
        let pending = futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
            .boxed()
            .shared();
        manager.insert_test_client(
            server.to_string(),
            AsyncManagedClient {
                client: pending,
                startup_snapshot: None,
                startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    cancel_token: CancellationToken::new(),
                child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            },
        );
    }

    let started = tokio::time::Instant::now();
    let tools = manager.list_all_tools().await;
    let elapsed = started.elapsed();
    assert!(
        elapsed >= crate::rmcp_client::FIRST_TURN_TOOL_STARTUP_GRACE,
        "listing must wait the grace for the cold servers"
    );
    // Concurrent gathering: two cold servers still cost a single grace, not
    // two. A sequential walk would take ~2x the grace and fail this bound.
    assert!(
        elapsed < crate::rmcp_client::FIRST_TURN_TOOL_STARTUP_GRACE * 2,
        "catalog gathering must be concurrent, not one grace per server; took {elapsed:?}"
    );
    assert!(
        tools.is_empty(),
        "both cold servers are deferred, contributing no tools yet"
    );
}

#[tokio::test]
async fn list_all_tools_does_not_block_when_startup_snapshot_cache_hit_is_empty() {
    let pending_client = futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
        .boxed()
        .shared();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.insert_test_client(
        TEST_MCP_SERVER_NAME.to_string(),
        AsyncManagedClient {
            client: pending_client,
            startup_snapshot: Some(std::sync::Arc::new(Vec::new())),
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );

    let timeout_result =
        tokio::time::timeout(Duration::from_millis(10), manager.list_all_tools()).await;
    let tools = timeout_result.expect("cache-hit startup snapshot should not block");
    assert!(tools.is_empty());
}

#[tokio::test]
async fn list_all_tools_uses_startup_snapshot_when_client_startup_fails() {
    let startup_tools = vec![create_test_tool(
        TEST_MCP_SERVER_NAME,
        "calendar_create_event",
    )];
    let failed_client = futures::future::ready::<Result<ManagedClient, StartupOutcomeError>>(Err(
        StartupOutcomeError::Failed {
            error: "startup failed".to_string(),
        },
    ))
    .boxed()
    .shared();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let startup_complete = Arc::new(std::sync::atomic::AtomicBool::new(true));
    manager.insert_test_client(
        TEST_MCP_SERVER_NAME.to_string(),
        AsyncManagedClient {
            client: failed_client,
            startup_snapshot: Some(std::sync::Arc::new(startup_tools)),
            startup_complete,
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );

    let tools = manager.list_all_tools().await;
    let tool = tools
        .iter()
        .find(|tool| {
            tool.canonical_tool_name()
                == ToolName::namespaced("mcp__apps_test__", "calendar_create_event")
        })
        .expect("tool from startup cache");
    assert_eq!(tool.server_name, TEST_MCP_SERVER_NAME);
    assert_eq!(tool.callable_name, "calendar_create_event");
}

#[tokio::test]
async fn list_all_tools_adds_server_metadata_to_cached_tools() {
    let server_name = "docs";
    let startup_tools = vec![create_test_tool(server_name, "search")];
    let pending_client = futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
        .boxed()
        .shared();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.server_metadata.insert(
        server_name.to_string(),
        McpServerMetadata {
            pollutes_memory: true,
            origin: Some(McpServerOrigin::StreamableHttp(
                "https://docs.example".to_string(),
            )),
            supports_parallel_tool_calls: true,
        },
    );
    manager.insert_test_client(
        server_name.to_string(),
        AsyncManagedClient {
            client: pending_client,
            startup_snapshot: Some(std::sync::Arc::new(startup_tools)),
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );

    let tools = manager.list_all_tools().await;
    assert_eq!(tools.len(), 1);
    let tool = &tools[0];
    assert_eq!(tool.server_name, server_name);
    assert!(tool.supports_parallel_tool_calls);
    assert_eq!(tool.server_origin.as_deref(), Some("https://docs.example"));
}

#[tokio::test]
async fn list_tools_for_server_matches_list_all_tools_filtered_to_that_server() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let pending_client = || {
        futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
            .boxed()
            .shared()
    };
    // codex_apps has two tools (with connector metadata), rea has one; the
    // apps section only ever consumes codex_apps, so listing one server must
    // match filtering `list_all_tools` down to that server. This fixture uses
    // names that do not collide across servers, so the comparison is exact.
    let apps_tools = vec![
        create_test_tool_with_connector(
            TEST_MCP_SERVER_NAME,
            "calendar_create_event",
            "calendar",
            Some("Google Calendar"),
        ),
        create_test_tool(TEST_MCP_SERVER_NAME, "calendar_list_events"),
    ];
    let rea_tools = vec![create_test_tool("rea", "reverse_engineer")];
    for (server, tools) in [(TEST_MCP_SERVER_NAME, apps_tools), ("rea", rea_tools)] {
        manager.insert_test_client(
            server.to_string(),
            AsyncManagedClient {
                client: pending_client(),
                startup_snapshot: Some(std::sync::Arc::new(tools)),
                startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    cancel_token: CancellationToken::new(),
                child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            },
        );
    }

    let all = manager.list_all_tools().await;
    let mut expected: Vec<_> = all
        .into_iter()
        .filter(|tool| tool.server_name == TEST_MCP_SERVER_NAME)
        .collect();
    let mut actual = manager
        .list_tools_for_server(TEST_MCP_SERVER_NAME)
        .await;
    // Normalization order can differ; compare as a set of serialized tools.
    let key = |tools: &mut Vec<ToolInfo>| {
        tools.sort_by_key(|tool| tool.callable_name.clone());
        tools
            .iter()
            .map(|tool| serde_json::to_value(tool).expect("serialize tool"))
            .collect::<Vec<_>>()
    };
    assert_eq!(key(&mut actual), key(&mut expected));
}

/// Even when a cross-server name collision makes `normalize_tools_for_model`
/// rename the apps tool, the single-server listing must keep the same tool
/// identity as the full-listing subset.
#[tokio::test]
async fn list_tools_for_server_keeps_tool_identity_under_cross_server_name_collision() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    // Force a collision: both servers claim the same callable namespace, so
    // normalization has to disambiguate the model-visible names.
    let shared_namespace = "mcp__rea__calendar";
    let mut apps_tool = create_test_tool_with_connector(
        TEST_MCP_SERVER_NAME,
        "calendar_create_event",
        "calendar",
        Some("Google Calendar"),
    );
    apps_tool.callable_namespace = shared_namespace.to_string();
    apps_tool.namespace_description = Some("Plan events".to_string());
    let mut other_tool = create_test_tool("rea", "calendar_create_event");
    other_tool.callable_namespace = shared_namespace.to_string();
    let pending_client = || {
        futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
            .boxed()
            .shared()
    };
    for (server, tools) in [
        (TEST_MCP_SERVER_NAME, vec![apps_tool]),
        ("rea", vec![other_tool]),
    ] {
        manager.insert_test_client(
            server.to_string(),
            AsyncManagedClient {
                client: pending_client(),
                startup_snapshot: Some(std::sync::Arc::new(tools)),
                startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    cancel_token: CancellationToken::new(),
                child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            },
        );
    }

    let full_subset: Vec<_> = manager
        .list_all_tools()
        .await
        .into_iter()
        .filter(|tool| tool.server_name == TEST_MCP_SERVER_NAME)
        .collect();
    let single = manager
        .list_tools_for_server(TEST_MCP_SERVER_NAME)
        .await;

    // The collision really does rename the single-server result: with only one
    // server the namespace is unique, while the full listing must disambiguate
    // both servers' identical namespace.
    assert_ne!(
        single[0].callable_namespace, full_subset[0].callable_namespace,
        "fixture must exercise a cross-server rename"
    );
}

/// Listing one server must start only that server, and the later full launch
/// must still start the rest without forking the already-started one again.
#[tokio::test]
async fn list_tools_for_server_starts_only_that_server_then_full_launch_starts_the_rest() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let apps_starter = ScriptedStarter::new(vec![create_test_tool(
        TEST_MCP_SERVER_NAME,
        "calendar_create_event",
    )]);
    let rea_starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted(TEST_MCP_SERVER_NAME, apps_starter.clone());
    manager.insert_unstarted("rea", rea_starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let apps_tools = manager
        .list_tools_for_server(TEST_MCP_SERVER_NAME)
        .await;
    assert_eq!(apps_tools.len(), 1);
    assert_eq!(
        apps_starter.start_count(),
        1,
        "the requested server must be started"
    );
    assert_eq!(
        rea_starter.start_count(),
        0,
        "unrelated servers must not be started by a single-server listing"
    );

    // The turn's tool set still needs every server, so the full launch must
    // start the remainder and reuse the child already started above.
    let all = manager.list_all_tools().await;
    assert_eq!(apps_starter.start_count(), 1, "started server is reused");
    assert_eq!(rea_starter.start_count(), 1, "the rest is launched once");
    let mut servers: Vec<_> = all.into_iter().map(|tool| tool.server_name).collect();
    servers.sort();
    assert_eq!(servers, vec!["apps_test", "rea"]);
}

/// A single-server listing that races the full launch must still fork each
/// child exactly once: both paths take the per-entry restart lock and re-check
/// `state.client` under it.
#[tokio::test]
async fn concurrent_single_server_and_full_listing_launch_each_server_once() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let apps_starter = ScriptedStarter::new(vec![create_test_tool(
        TEST_MCP_SERVER_NAME,
        "calendar_create_event",
    )]);
    let rea_starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted(TEST_MCP_SERVER_NAME, apps_starter.clone());
    manager.insert_unstarted("rea", rea_starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let (single, all) = tokio::join!(
        manager.list_tools_for_server(TEST_MCP_SERVER_NAME),
        manager.list_all_tools()
    );
    assert_eq!(single.len(), 1);
    assert_eq!(all.len(), 2);
    assert_eq!(
        apps_starter.start_count(),
        1,
        "the apps child must not be forked twice when the two paths race"
    );
    assert_eq!(rea_starter.start_count(), 1);
}

#[test]
fn elicitation_capability_uses_2025_06_18_shape_for_form_only_support() {
    let capability = Some(ElicitationCapability::default());
    assert_eq!(
        serde_json::to_value(capability).expect("serialize elicitation capability"),
        serde_json::json!({})
    );
}

#[test]
fn elicitation_capability_advertises_url_support_when_enabled() {
    let capability = Some(ElicitationCapability {
        form: Some(rmcp::model::FormElicitationCapability::default()),
        url: Some(rmcp::model::UrlElicitationCapability::default()),
    });
    assert_eq!(
        serde_json::to_value(capability).expect("serialize elicitation capability"),
        serde_json::json!({
            "form": {},
            "url": {},
        })
    );
}

#[test]
fn mcp_init_error_display_prompts_for_github_pat() {
    let server_name = "github";
    let entry = McpAuthStatusEntry {
        config: Some(McpServerConfig {
            transport: McpServerTransportConfig::StreamableHttp {
                url: "https://api.githubcopilot.com/mcp/".to_string(),
                bearer_token_env_var: None,
                http_headers: None,
                env_http_headers: None,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
            tool_exposure: Default::default(),
            disabled_reason: None,
            startup_timeout_sec: None,
            tool_timeout_sec: None,
            default_tools_approval_mode: None,
            enabled_tools: None,
            disabled_tools: None,
            scopes: None,
            oauth: None,
            oauth_resource: None,
            tools: HashMap::new(),
        }),
        auth_status: McpAuthStatus::Unsupported,
    };
    let err: StartupOutcomeError = anyhow::anyhow!("OAuth is unsupported").into();

    let display = mcp_init_error_display(server_name, Some(&entry), &err);

    let expected = format!(
        "GitHub MCP does not support OAuth. Log in by adding a personal access token (https://github.com/settings/personal-access-tokens) to your environment and config.toml:\n[mcp_servers.{server_name}]\nbearer_token_env_var = CODEX_GITHUB_PERSONAL_ACCESS_TOKEN"
    );

    assert_eq!(expected, display);
}

#[test]
fn mcp_init_error_display_prompts_for_login_when_auth_required() {
    let server_name = "example";
    let err: StartupOutcomeError = anyhow::anyhow!("Auth required for server").into();

    let display = mcp_init_error_display(server_name, /*entry*/ None, &err);

    let expected = format!(
        "The {server_name} MCP server is not logged in. Run `codex mcp login {server_name}`."
    );

    assert_eq!(expected, display);
}

#[test]
fn mcp_init_error_display_reports_generic_errors() {
    let server_name = "custom";
    let entry = McpAuthStatusEntry {
        config: Some(McpServerConfig {
            transport: McpServerTransportConfig::StreamableHttp {
                url: "https://example.com".to_string(),
                bearer_token_env_var: Some("TOKEN".to_string()),
                http_headers: None,
                env_http_headers: None,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
            tool_exposure: Default::default(),
            disabled_reason: None,
            startup_timeout_sec: None,
            tool_timeout_sec: None,
            default_tools_approval_mode: None,
            enabled_tools: None,
            disabled_tools: None,
            scopes: None,
            oauth: None,
            oauth_resource: None,
            tools: HashMap::new(),
        }),
        auth_status: McpAuthStatus::Unsupported,
    };
    let err: StartupOutcomeError = anyhow::anyhow!("boom").into();

    let display = mcp_init_error_display(server_name, Some(&entry), &err);

    let expected = format!("MCP client for `{server_name}` failed to start: {err:#}");

    assert_eq!(expected, display);
}

#[test]
fn mcp_init_error_display_includes_startup_timeout_hint() {
    let server_name = "slow";
    let err: StartupOutcomeError = anyhow::anyhow!("request timed out").into();

    let display = mcp_init_error_display(server_name, /*entry*/ None, &err);

    assert_eq!(
        "MCP client for `slow` timed out after 30 seconds. Add or adjust `startup_timeout_sec` in your config.toml:\n[mcp_servers.slow]\nstartup_timeout_sec = XX",
        display
    );
}

/// Shared fixture for the lifecycle-event tests: turns the provider-phase gate
/// on via a temp marker and restores the previous gate on drop.
struct LifecycleTraceGate {
    _home: tempfile::TempDir,
}

impl LifecycleTraceGate {
    fn enable() -> Self {
        let home = tempfile::tempdir().expect("tempdir");
        let flag = home.path().join("diagnostics/provider-phase-trace.flag");
        std::fs::create_dir_all(flag.parent().expect("flag parent")).expect("mkdir");
        std::fs::write(&flag, b"1").expect("write flag");
        model_service::initialize_provider_phase_trace(home.path());
        Self { _home: home }
    }
}

impl Drop for LifecycleTraceGate {
    fn drop(&mut self) {
        let home = tempfile::tempdir().expect("tempdir for reset");
        model_service::initialize_provider_phase_trace(home.path());
    }
}

fn trace_writer() -> (
    &'static std::sync::Mutex<Vec<u8>>,
    tracing::subscriber::DefaultGuard,
) {
    let buffer: &'static std::sync::Mutex<Vec<u8>> =
        Box::leak(Box::new(std::sync::Mutex::new(Vec::new())));
    struct Writer(&'static std::sync::Mutex<Vec<u8>>);
    impl std::io::Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().expect("buffer").extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let subscriber = tracing_subscriber::fmt()
        .with_level(true)
        .with_ansi(false)
        // INFO (not WARN) so INFO-level diagnostics are still captured.
        // Assertions target specific event names, so the extra INFO lines do
        // not weaken any check.
        .with_max_level(tracing::Level::INFO)
        .with_writer(move || Writer(buffer))
        .finish();
    (buffer, tracing::subscriber::set_default(subscriber))
}

fn trace_text(buffer: &'static std::sync::Mutex<Vec<u8>>) -> String {
    String::from_utf8(buffer.lock().expect("buffer").clone()).expect("utf8")
}

/// Poll the trace buffer until it contains `needle` or `timeout` elapses, then
/// return the text. Used instead of a fixed sleep so a slow or loaded machine
/// does not make the assertion flaky while still bounding the wait.
///
/// The subscriber installed by `trace_writer` is thread-local, so these tests
/// must run on the `#[tokio::test]` current-thread runtime; the detached
/// startup task then shares this thread and its output is captured.
async fn wait_for_trace(
    buffer: &'static std::sync::Mutex<Vec<u8>>,
    needle: &str,
    timeout: Duration,
) -> String {
    let deadline = Instant::now() + timeout;
    loop {
        let text = trace_text(buffer);
        if text.contains(needle) || Instant::now() >= deadline {
            return text;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn capture_trace<F: FnOnce()>(f: F) -> String {
    let (buffer, _guard) = trace_writer();
    f();
    trace_text(buffer)
}

async fn capture_trace_async<F: std::future::Future<Output = ()>>(f: F) -> String {
    let (buffer, _guard) = trace_writer();
    f.await;
    trace_text(buffer)
}

#[test]
#[serial_test::serial(provider_phase_trace)]
fn mcp_child_lifecycle_emits_start_and_shutdown_with_fields() {
    let _gate = LifecycleTraceGate::enable();

    let logs = capture_trace(|| {
        emit_mcp_child_lifecycle(
            McpChildLifecycleAction::Start,
            "rea",
            Some("01a20b8e-5d7e-7ac0-8eca-dbe88d760e37"),
            McpChildLifecycleReason::Start(McpChildStartReason::Initial),
        );
        emit_mcp_child_lifecycle(
            McpChildLifecycleAction::Shutdown,
            "rea",
            None,
            McpChildLifecycleReason::Shutdown(McpChildShutdownReason::ThreadUnload),
        );
    });

    assert!(
        logs.contains("event=\"mcp_child_lifecycle\"") && logs.contains("action=\"start\""),
        "missing start event: {logs}"
    );
    assert!(
        logs.contains("server=\"rea\""),
        "missing server field: {logs}"
    );
    assert!(
        logs.contains("thread_id=\"01a20b8e-5d7e-7ac0-8eca-dbe88d760e37\""),
        "missing thread_id field: {logs}"
    );
    assert!(
        logs.contains("action=\"shutdown\""),
        "missing shutdown event: {logs}"
    );
    assert!(
        logs.contains("reason=\"thread_unload\""),
        "shutdown must carry its reason so unload vs idle-release is separable: {logs}"
    );
    assert!(
        logs.contains("target=\"app_server.performance\"")
            || logs.contains("app_server.performance"),
        "missing performance target: {logs}"
    );
    // Start/shutdown are routine lifecycle diagnostics (no error): INFO, not
    // WARN. Only a failed launch carries a real error and stays WARN.
    for action in ["start", "shutdown"] {
        let line = logs
            .lines()
            .find(|line| line.contains(&format!("action=\"{action}\"")))
            .unwrap_or_else(|| panic!("missing {action} line: {logs}"));
        assert!(
            line.contains("INFO"),
            "non-failed lifecycle {action} must be INFO: {line}"
        );
        assert!(
            !line.contains("WARN"),
            "non-failed lifecycle {action} must not be WARN: {line}"
        );
    }
}

/// A failed launch must leave exactly one `action="failed"` event carrying the
/// server name and the cause. Before this, a startup that never became ready
/// was completely invisible: only the optimistic `start` was logged and the
/// error was buried in the protocol `McpStartupComplete` event.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn failed_launch_logs_one_failed_lifecycle_event_with_server_and_error() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.thread_id = Some("thread-fail".to_string());
    // A non-auth failure stays cached (auth failures now re-arm; that is covered
    // by the `catalog_*auth*` tests). This keeps the test about lifecycle
    // logging: exactly one failed event for one failed launch.
    let starter =
        FailingStarter::new("handshaking with MCP server failed: connection refused");
    manager.insert_unstarted(TEST_MCP_SERVER_NAME, starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    // Deliberately do NOT enable the phase-trace gate: a launch failure is
    // actionable and must be visible on a default install, not only when the
    // opt-in diagnostics flag is set. This is what makes the test fail if the
    // `Failed` event is gated behind `ProviderPhase::enabled()`.
    let home = tempfile::tempdir().expect("tempdir");
    model_service::initialize_provider_phase_trace(home.path());
    let (buffer, _guard) = trace_writer();
    let logs = {
        // Drive the full launch; the failing child's outcome is awaited by the
        // detached startup task, which is where the failure is logged.
        manager.list_all_tools().await;
        wait_for_trace(buffer, "action=\"failed\"", Duration::from_secs(2)).await
    };

    assert_eq!(starter.start_count(), 1, "the server is launched once");
    let failed_lines: Vec<&str> = logs
        .lines()
        .filter(|line| line.contains("action=\"failed\""))
        .collect();
    assert_eq!(
        failed_lines.len(),
        1,
        "exactly one failed event, not one per observer: {logs}"
    );
    // Assert every field on the same line, so a `server=` that leaked in from
    // some other warn (e.g. the "no tool catalog" one) cannot satisfy this.
    let failed_line = failed_lines[0];
    assert!(
        failed_line.contains("event=\"mcp_child_lifecycle\""),
        "failed line must be a lifecycle event: {failed_line}"
    );
    assert!(
        failed_line.contains(&format!("server=\"{TEST_MCP_SERVER_NAME}\"")),
        "failed line must name the server: {failed_line}"
    );
    assert!(
        failed_line.contains("thread_id=\"thread-fail\""),
        "failed line must carry the thread id: {failed_line}"
    );
    assert!(
        failed_line.contains("reason=\"failed\""),
        "failed line must carry its reason: {failed_line}"
    );
    assert!(
        failed_line.contains("connection refused"),
        "failed line must carry the cause: {failed_line}"
    );
    // A real launch failure carries an error and must stay WARN, unlike the
    // routine start/shutdown lifecycle events.
    assert!(
        failed_line.contains("WARN"),
        "failed lifecycle must stay WARN: {failed_line}"
    );
}

/// Re-observing the same failed child must not log the failure again. This is
/// the "repeated callers do not duplicate the event" contract: `ensure_client`
/// re-awaits the same dead client on every turn.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn repeated_observe_of_same_failed_child_does_not_relog() {
    let _gate = LifecycleTraceGate::enable();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    // Non-auth failure: it stays cached, so repeated observation must not
    // restart it or re-log. (Auth failures re-arm by design; that path is
    // covered by the `catalog_*auth*` tests.)
    let starter = FailingStarter::new("MCP startup failed: connection refused");
    manager.insert_unstarted("codex_apps", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let (buffer, _guard) = trace_writer();
    let logs = {
        manager.list_all_tools().await;
        wait_for_trace(buffer, "action=\"failed\"", Duration::from_secs(2)).await;
        // Two more callers observe the same already-failed child.
        assert!(
            !manager
                .wait_for_server_ready("codex_apps", Duration::from_secs(1))
                .await,
            "a failed child is not ready"
        );
        let _ = manager
            .required_startup_failures(&["codex_apps".to_string()])
            .await;
        let _ = manager
            .required_startup_failures(&["codex_apps".to_string()])
            .await;
        trace_text(buffer)
    };

    assert_eq!(
        starter.start_count(),
        1,
        "a failed child must not be restarted just by being observed"
    );
    assert_eq!(
        logs.matches("action=\"failed\"").count(),
        1,
        "the same failed child must be logged exactly once: {logs}"
    );
}

/// The `ensure_client` path (a caller restarting/awaiting a child on its own,
/// without the startup task having logged first) must itself emit exactly one
/// `action="failed"`. This exercises the emit branch that the startup-driven
/// tests do not: there the detached startup task logs first and sets the shared
/// flag, so `ensure_client` is suppressed.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn ensure_client_failure_logs_one_failed_event() {
    let _gate = LifecycleTraceGate::enable();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = FailingStarter::new("MCP startup failed: Auth required");
    manager.insert_unstarted("codex_apps", starter.clone());
    // Deliberately do NOT install a startup plan: `ensure_started` then returns
    // without launching, so the only path that forks the child and observes the
    // failure is `ensure_client`. This isolates the `ensure_client` emit branch;
    // if it were removed, this test would fail (no other path logs here).

    let (buffer, _guard) = trace_writer();
    let ready = manager
        .wait_for_server_ready("codex_apps", Duration::from_secs(2))
        .await;
    let logs = wait_for_trace(buffer, "action=\"failed\"", Duration::from_secs(2)).await;

    assert!(!ready, "a failed child is not ready");
    assert_eq!(
        starter.start_count(),
        1,
        "ensure_client must have launched the child itself"
    );
    assert_eq!(
        logs.matches("action=\"failed\"").count(),
        1,
        "ensure_client must log the failure exactly once: {logs}"
    );
    assert!(
        logs.lines()
            .any(|line| line.contains("action=\"failed\"") && line.contains("codex_apps")),
        "the failed event must name the server: {logs}"
    );
}

/// A starter whose first launch fails with `Auth required` and whose later
/// launches succeed. Used to prove an auth failure is recoverable (not cached
/// forever) while recording how many launches actually happened.
struct AuthThenOkStarter {
    error: String,
    tools: Vec<ToolInfo>,
    started: std::sync::atomic::AtomicUsize,
}

impl AuthThenOkStarter {
    fn new(error: impl Into<String>, tools: Vec<ToolInfo>) -> Arc<Self> {
        Arc::new(Self {
            error: error.into(),
            tools,
            started: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn start_count(&self) -> usize {
        self.started.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl ServerStarter for AuthThenOkStarter {
    fn start(&self, _cancel_token: CancellationToken) -> AsyncManagedClient {
        let attempt = self
            .started
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        if attempt == 0 {
            failing_client(format!("handshaking with MCP server failed: {}", self.error))
        } else {
            scripted_client(self.tools.clone())
        }
    }
}

/// `catalog()` (the per-turn tool path) must re-arm a child that failed with
/// `Auth required`: the first turn observes the failure, and the next turn
/// re-launches instead of replaying the cached error. This is the recovery
/// contract — without it the thread's codex_apps stays permanently unavailable.
#[tokio::test]
async fn catalog_rearms_child_after_auth_required_failure() {
    let tools = vec![create_test_tool(TEST_MCP_SERVER_NAME, "calendar_create_event")];
    let starter = AuthThenOkStarter::new("Auth required, when send initialize request", tools);
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.insert_unstarted(TEST_MCP_SERVER_NAME, starter.clone());
    manager.install_startup_plan(tx_event);

    // The first turn's launch fails with Auth required. `catalog()` (invoked by
    // the same `list_all_tools`) sees the cached auth failure and re-arms the
    // entry immediately, so the child recovers within this turn rather than
    // staying permanently dead.
    let first = manager.list_all_tools().await;
    assert_eq!(
        starter.start_count(),
        2,
        "an auth failure must be re-attempted, not cached forever"
    );
    assert!(
        first
            .iter()
            .any(|tool| tool.callable_name == "calendar_create_event"),
        "the recovered child's tools must be visible: {first:?}"
    );
}

/// Non-auth launch failures keep the existing behavior: they are NOT re-armed,
/// so the child is launched once and the cached error is replayed. This guards
/// against the auth-recovery change accidentally making every failure retry.
#[tokio::test]
async fn catalog_does_not_rearm_child_after_non_auth_failure() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = FailingStarter::new("MCP startup failed: boom");
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.insert_unstarted(TEST_MCP_SERVER_NAME, starter.clone());
    manager.install_startup_plan(tx_event);

    let _ = manager.list_all_tools().await;
    let _ = manager.list_all_tools().await;
    assert_eq!(
        starter.start_count(),
        1,
        "a non-auth failure must stay cached, not be retried every turn"
    );
}

/// Regression guard for the installed restart storm: an auth-failing child
/// must NOT relaunch on every `catalog()` call. `catalog()` runs on every turn
/// and tool refresh, so a per-call rearm relaunches every few seconds forever
/// (the storm). The budget is one-shot per manager instance: ten consecutive
/// auth-failing `list_all_tools` calls (each invoking `catalog()`) must produce
/// exactly ONE relaunch beyond the initial launch — never one per call.
///
/// This test is designed to go red on the stormy behavior: with a per-call
/// rearm, the start count would be 11 (1 initial + 10 rearms), not 2.
#[tokio::test]
async fn catalog_auth_failure_does_not_restorm_on_repeated_calls() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = FailingStarter::new("Auth required, when send initialize request");
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.insert_unstarted(TEST_MCP_SERVER_NAME, starter.clone());
    manager.install_startup_plan(tx_event);

    // Ten turns / tool refreshes, each invoking `catalog()` against a child that
    // keeps failing with Auth required.
    for _ in 0..10 {
        let _ = manager.list_all_tools().await;
    }
    assert_eq!(
        starter.start_count(),
        2,
        "auth failure must relaunch at most once per manager, not once per \
         catalog() call (storm = 11 launches here)"
    );
}

/// A cancelled launch is teardown, not a failure: it must not produce an
/// `action="failed"` event.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn cancelled_launch_does_not_log_failed_event() {
    let _gate = LifecycleTraceGate::enable();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = CancellingStarter::new();
    manager.insert_unstarted("codex_apps", starter.clone());
    let (tx_event, rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let (buffer, _guard) = trace_writer();
    manager.list_all_tools().await;
    // Positive anchor: wait until the startup task reports completion for the
    // cancelled server, so "no failed event" is proven *after* the launch path
    // actually ran, not merely because it had not been polled yet.
    let completion = tokio::time::timeout(Duration::from_secs(2), async {
        while let Ok(event) = rx_event.recv().await {
            if let EventMsg::McpStartupComplete(summary) = event.msg {
                return summary;
            }
        }
        panic!("startup event channel closed without McpStartupComplete");
    })
    .await
    .expect("startup must complete within the timeout");
    assert!(
        completion.cancelled.contains(&"codex_apps".to_string()),
        "the cancelled server must be reported as cancelled: {completion:?}"
    );
    let logs = trace_text(buffer);

    assert!(
        !logs.contains("action=\"failed\""),
        "a cancelled launch must not be logged as a failure: {logs}"
    );
}

/// With the gate off the hook must stay silent: it is opt-in diagnostics, and
/// emitting unconditionally would turn every session into a log flood.
#[test]
#[serial_test::serial(provider_phase_trace)]
fn mcp_child_lifecycle_is_silent_when_gate_is_off() {
    let home = tempfile::tempdir().expect("tempdir");
    model_service::initialize_provider_phase_trace(home.path());

    let logs = capture_trace(|| {
        emit_mcp_child_lifecycle(
            McpChildLifecycleAction::Start,
            "rea",
            Some("thread-1"),
            McpChildLifecycleReason::Start(McpChildStartReason::Initial),
        );
    });

    assert!(
        !logs.contains("mcp_child_lifecycle"),
        "gate off must not emit: {logs}"
    );
}

/// `begin_shutdown` must emit one shutdown event per server, forward the
/// caller's reason verbatim, and keep working when called twice (idempotent
/// drain).
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn begin_shutdown_emits_one_event_per_server_and_is_idempotent() {
    let _gate = LifecycleTraceGate::enable();
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.thread_id = Some("thread-abc".to_string());
    for server in ["rea", "other"] {
        manager.insert_test_client(
            server.to_string(),
            AsyncManagedClient {
                // `shutdown` awaits the shared client future, so it must resolve;
                // `Cancelled` is the outcome the shutdown path treats as a no-op.
                client: futures::future::ready::<Result<ManagedClient, StartupOutcomeError>>(Err(
                    StartupOutcomeError::Cancelled,
                ))
                .boxed()
                .shared(),
                startup_snapshot: None,
                startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    cancel_token: CancellationToken::new(),
                child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            },
        );
    }

    let logs = capture_trace_async(async {
        // Use a non-default reason so a hard-coded `ThreadUnload` inside
        // `begin_shutdown` would fail this test instead of passing silently.
        manager
            .begin_shutdown(McpChildShutdownReason::ConfigRefresh)
            .await;
        // Second call must be a no-op, not an error or a duplicate.
        manager
            .begin_shutdown(McpChildShutdownReason::ConfigRefresh)
            .await;
    })
    .await;

    assert_eq!(
        logs.matches("event=\"mcp_child_lifecycle\"").count(),
        2,
        "expected exactly two shutdown events: {logs}"
    );
    assert!(logs.contains("server=\"rea\""));
    assert!(logs.contains("server=\"other\""));
    assert!(logs.contains("thread_id=\"thread-abc\""));
    assert!(logs.contains("action=\"shutdown\""));
    assert!(
        logs.contains("reason=\"config_refresh\""),
        "begin_shutdown must forward the caller's reason, not hard-code one: {logs}"
    );
}

fn idle_fixture_manager() -> McpConnectionManager {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    for server in ["rea", "other"] {
        manager.insert_test_client(
            server.to_string(),
            AsyncManagedClient {
                client: futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
                    .boxed()
                    .shared(),
                startup_snapshot: None,
                startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                    cancel_token: CancellationToken::new(),
                child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
            },
        );
    }
    manager
}

/// A never-used server must still report an idle duration, and using one
/// server must reset only that server's idle clock.
#[test]
fn idle_since_last_use_tracks_use_per_server() {
    let manager = idle_fixture_manager();

    // Let some real time pass so the reset is observable, not a zero-delta tie.
    std::thread::sleep(Duration::from_millis(20));
    let before = manager.idle_since_last_use();
    assert_eq!(before.len(), 2, "every loaded server needs an idle entry");
    assert!(
        before["rea"] >= Duration::from_millis(20),
        "unused servers must accumulate idle time: {:?}",
        before["rea"]
    );

    manager.note_server_used("rea");
    let after = manager.idle_since_last_use();
    assert!(
        after["rea"] < before["rea"],
        "using a server must reset its idle clock: {:?} -> {:?}",
        before["rea"],
        after["rea"]
    );
    assert!(
        after["other"] >= before["other"],
        "an unused server's idle clock must keep growing"
    );
}

/// The idle snapshot is opt-in: with the marker off it must not emit, and it
/// must not accumulate state that changes later behaviour.
#[test]
#[serial_test::serial(provider_phase_trace)]
fn idle_snapshot_is_silent_when_gate_is_off() {
    let home = tempfile::tempdir().expect("tempdir");
    model_service::initialize_provider_phase_trace(home.path());

    let manager = idle_fixture_manager();
    let logs = capture_trace(|| manager.emit_idle_snapshot());

    assert!(
        !logs.contains("mcp_child_idle"),
        "gate off must not emit: {logs}"
    );
}

/// The first sighting of a child is already covered by the lifecycle/ready
/// events, so the idle snapshot stays silent for it.
#[test]
#[serial_test::serial(provider_phase_trace)]
fn idle_snapshot_is_silent_on_first_sighting() {
    let _gate = LifecycleTraceGate::enable();
    let manager = idle_fixture_manager();

    let logs = capture_trace(|| manager.emit_idle_snapshot());

    assert!(
        !logs.contains("mcp_child_idle"),
        "first sighting must not emit: {logs}"
    );
}

/// A steady idle fleet must not write anything, no matter how many scans run.
/// This is the regression guard for the 60s-per-server log flood.
#[test]
#[serial_test::serial(provider_phase_trace)]
fn idle_snapshot_is_silent_when_state_is_unchanged() {
    let _gate = LifecycleTraceGate::enable();
    let manager = idle_fixture_manager();

    let logs = capture_trace(|| {
        for _ in 0..20 {
            manager.emit_idle_snapshot();
        }
    });

    assert!(
        !logs.contains("mcp_child_idle"),
        "a steady fleet must not log per scan: {logs}"
    );
}

/// A `ready` flip is already recorded by `mcp_child_ready`, so the idle event
/// must stay silent for it. Logging it here too double-counted the same fact
/// once per server per new thread.
#[test]
#[serial_test::serial(provider_phase_trace)]
fn idle_snapshot_is_silent_on_ready_flip() {
    let _gate = LifecycleTraceGate::enable();
    let manager = idle_fixture_manager();

    // Record the initial (not-ready) sighting.
    manager.emit_idle_snapshot();

    let logs = capture_trace(|| {
        manager.servers["rea"]
            .live_client()
            .expect("live child")
            .startup_complete
            .store(true, std::sync::atomic::Ordering::Release);
        manager.emit_idle_snapshot();
        manager.emit_idle_snapshot();
    });

    assert!(
        !logs.contains("mcp_child_idle"),
        "a ready flip must not log an idle line: {logs}"
    );
}

/// A `ready` flip landing in the same policy-bearing sample as the
/// `past_threshold` baseline (`None -> Some(false)`) must also stay silent:
/// neither half of that sample is a release-window transition.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_is_silent_on_ready_flip_while_baselining_threshold() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    // The fixture's scripted client starts out ready; drop it back to
    // not-ready so this test can flip it inside the policy-bearing sample.
    manager.servers["rea"]
        .live_client()
        .expect("live child")
        .startup_complete
        .store(false, std::sync::atomic::Ordering::Release);
    // Turn assembly records the first (not-ready, threshold-unknown) sighting.
    manager.emit_idle_snapshot();

    let logs = capture_trace_async(async {
        manager.servers["rea"]
            .live_client()
            .expect("live child")
            .startup_complete
            .store(true, std::sync::atomic::Ordering::Release);
        assert!(manager.release_idle_servers(&policy).await.is_empty());
        assert!(manager.release_idle_servers(&policy).await.is_empty());
    })
    .await;

    assert!(
        !logs.contains("mcp_child_idle"),
        "a ready flip plus baseline must not log: {logs}"
    );
}

/// `past_threshold` must agree with the release decision, which clamps idle
/// time by the child's age. A stale idle clock on a young child is *not* past
/// the threshold, so it must neither log a crossing nor be released.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_stays_silent_for_young_child_past_idle_clock() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    // Baseline scan records the initial sighting silently.
    assert!(manager.release_idle_servers(&policy).await.is_empty());
    // Idle clock says 10 minutes, but the child was just spawned.
    set_stale_idle_with_young_child(&manager, "rea", Duration::from_secs(600));

    let logs = capture_trace_async(async {
        assert!(
            manager.release_idle_servers(&policy).await.is_empty(),
            "young child must not be released"
        );
    })
    .await;

    assert!(
        !logs.contains("mcp_child_idle"),
        "a clamped child has not crossed the threshold: {logs}"
    );
    assert!(!logs.contains("reason=\"idle_release\""), "{logs}");
}

/// A real threshold crossing is the other state change worth a line. Here both
/// the idle clock and the child age are backdated, so the release path agrees
/// and the log reports the crossing right before the `idle_release` shutdown.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_emits_once_on_threshold_cross() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    // Baseline scan records the initial (young, below-threshold) sighting.
    assert!(manager.release_idle_servers(&policy).await.is_empty());
    set_idle(&manager, "rea", Duration::from_secs(600));

    let logs = capture_trace_async(async {
        assert_eq!(
            manager.release_idle_servers(&policy).await,
            vec!["rea".to_string()]
        );
    })
    .await;

    assert_eq!(
        logs.matches("event=\"mcp_child_idle\"").count(),
        1,
        "threshold crossing must emit exactly once: {logs}"
    );
    assert!(logs.contains("past_threshold=true"), "{logs}");
    assert!(
        logs.contains("reason=\"idle_release\""),
        "the crossing must line up with the release: {logs}"
    );
}

/// A fresh thread reaches its first policy-bearing sample ~60s after startup
/// with `ready=true, past_threshold=Some(false)`: the child was simply never
/// used yet. That baseline must not be mistaken for a transition, otherwise
/// every new thread logs one line per server on a schedule.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_is_silent_on_first_policy_sample() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    // Turn assembly samples first, without a policy: records `None`.
    manager.emit_idle_snapshot();

    let logs = capture_trace_async(async {
        // The scan supplies a policy and computes `Some(false)` for a young,
        // never-used child.
        assert!(manager.release_idle_servers(&policy).await.is_empty());
    })
    .await;

    assert!(
        !logs.contains("mcp_child_idle"),
        "baselining past_threshold must not log: {logs}"
    );
}

/// After the baseline exists, a steady `false` must stay silent however many
/// scans run; only the real `false -> true` crossing is news.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_is_silent_across_repeated_false_samples() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    manager.emit_idle_snapshot();
    assert!(manager.release_idle_servers(&policy).await.is_empty());

    let logs = capture_trace_async(async {
        for _ in 0..20 {
            assert!(manager.release_idle_servers(&policy).await.is_empty());
        }
    })
    .await;

    assert!(
        !logs.contains("mcp_child_idle"),
        "a steady below-threshold child must not log per scan: {logs}"
    );
}

/// Using the child after it entered the release window must log exactly one
/// `true -> false` transition, and then stay quiet again.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_emits_once_when_use_leaves_release_window() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    // Establish a `false` baseline.
    manager.emit_idle_snapshot();
    assert!(manager.release_idle_servers(&policy).await.is_empty());

    // Put the child in the window but keep a request in flight, so the scan
    // records `true` without releasing it.
    let in_flight = manager.begin_request("rea").expect("known server").1;
    set_idle(&manager, "rea", Duration::from_secs(600));
    assert!(manager.release_idle_servers(&policy).await.is_empty());
    drop(in_flight);

    let logs = capture_trace_async(async {
        // A real use resets the idle clock; the next scan sees `false`.
        manager.note_server_used("rea");
        assert!(manager.release_idle_servers(&policy).await.is_empty());
        // Steady afterwards: no further lines.
        assert!(manager.release_idle_servers(&policy).await.is_empty());
    })
    .await;

    assert_eq!(
        logs.matches("event=\"mcp_child_idle\"").count(),
        1,
        "leaving the window must log exactly once: {logs}"
    );
    assert!(logs.contains("past_threshold=false"), "{logs}");
}

/// A released child is dropped from the remembered state, so the restarted
/// child re-baselines silently instead of emitting a spurious `false`.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_rebaselines_silently_after_release() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    manager.emit_idle_snapshot();
    assert!(manager.release_idle_servers(&policy).await.is_empty());
    set_idle(&manager, "rea", Duration::from_secs(600));
    assert_eq!(
        manager.release_idle_servers(&policy).await,
        vec!["rea".to_string()]
    );

    // Restart the child, then let the next scan re-baseline it.
    let entry = manager.servers.get("rea").expect("entry");
    entry.ensure_client().await.expect("restart");
    let logs = capture_trace_async(async {
        assert!(manager.release_idle_servers(&policy).await.is_empty());
    })
    .await;

    assert!(
        !logs.contains("mcp_child_idle"),
        "a restarted child must re-baseline silently: {logs}"
    );
}

/// A child whose very first observation is already past the threshold must
/// also stay silent: the first sighting is never a transition, whether the
/// baseline is `Some(false)` or `Some(true)`.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn idle_snapshot_is_silent_when_first_sighting_is_past_threshold() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    let policy = policy_with_default(Duration::from_secs(300));
    // Backdate both the idle clock and the child so the first policy-bearing
    // sample would compute `Some(true)`.
    set_idle(&manager, "rea", Duration::from_secs(600));
    // Keep a request in flight so the scan records `true` without releasing.
    let in_flight = manager.begin_request("rea").expect("known server").1;

    let logs = capture_trace_async(async {
        assert!(manager.release_idle_servers(&policy).await.is_empty());
    })
    .await;
    drop(in_flight);

    assert!(
        !logs.contains("mcp_child_idle"),
        "a first sighting past the threshold must stay silent: {logs}"
    );
}

/// The ready event must carry `thread_id` so startup cost and RSS can be
/// attributed to a thread without joining a second event.
#[test]
#[serial_test::serial(provider_phase_trace)]
fn mcp_child_ready_includes_thread_id() {
    let _gate = LifecycleTraceGate::enable();

    let logs = capture_trace(|| {
        crate::runtime::emit_mcp_child_ready(
            "probe",
            Some("thread-ready"),
            Some(4242),
            12.5,
            crate::runtime::McpChildStartupSegments {
                initialize_ms: 1.5,
                tools_list_ms: 9.0,
                cache_write_ms: 1.0,
                filter_ms: 0.5,
                tool_count: 214,
            },
        );
    });

    assert!(logs.contains("event=\"mcp_child_ready\""), "{logs}");
    assert!(logs.contains("thread_id=\"thread-ready\""), "{logs}");
    assert!(logs.contains("pid=4242"), "{logs}");
    assert!(logs.contains("initialize_ms=1.5"), "{logs}");
    assert!(logs.contains("tools_list_ms=9"), "{logs}");
    assert!(logs.contains("tool_count=214"), "{logs}");
}

/// Each shutdown cause must be distinguishable in the log, otherwise an
/// idle-release measurement cannot tell thread teardown from config refresh
/// or a throwaway connector probe.
#[test]
#[serial_test::serial(provider_phase_trace)]
fn shutdown_reason_is_recorded_per_cause() {
    let _gate = LifecycleTraceGate::enable();

    let logs = capture_trace(|| {
        for (reason, label) in [
            (McpChildShutdownReason::ThreadUnload, "thread_unload"),
            (McpChildShutdownReason::ConfigRefresh, "config_refresh"),
            (McpChildShutdownReason::ConnectorProbe, "connector_probe"),
        ] {
            emit_mcp_child_lifecycle(
                McpChildLifecycleAction::Shutdown,
                "rea",
                Some("thread-1"),
                McpChildLifecycleReason::Shutdown(reason),
            );
            assert_eq!(reason.as_str(), label);
        }
    });

    for label in ["thread_unload", "config_refresh", "connector_probe"] {
        assert!(
            logs.contains(&format!("reason=\"{label}\"")),
            "missing reason {label}: {logs}"
        );
    }
}

// ---------------------------------------------------------------------------
// Idle release
//
// These exercise the release/restart contract with a scripted starter instead
// of spawning real children: the point is the manager's bookkeeping
// (in-flight protection, catalog retention, per-server thresholds), not
// process spawning, which the startup tests already cover.
// ---------------------------------------------------------------------------

/// Records every `start` and returns clients that report a fixed tool set.
struct ScriptedStarter {
    tools: Vec<ToolInfo>,
    started: std::sync::atomic::AtomicUsize,
}

impl ScriptedStarter {
    fn new(tools: Vec<ToolInfo>) -> Arc<Self> {
        Arc::new(Self {
            tools,
            started: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn start_count(&self) -> usize {
        self.started.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl ServerStarter for ScriptedStarter {
    fn start(&self, _cancel_token: CancellationToken) -> AsyncManagedClient {
        self.started
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        scripted_client(self.tools.clone())
    }
}

/// A starter with a persisted catalog that must never be launched by the turn
/// tool path. It records launches so a test can prove the child was not forked.
struct CachedCatalogStarter {
    catalog: Vec<ToolInfo>,
    started: std::sync::atomic::AtomicUsize,
}

impl CachedCatalogStarter {
    fn new(catalog: Vec<ToolInfo>) -> Arc<Self> {
        Arc::new(Self {
            catalog,
            started: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn start_count(&self) -> usize {
        self.started.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl ServerStarter for CachedCatalogStarter {
    fn start(&self, _cancel_token: CancellationToken) -> AsyncManagedClient {
        self.started
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        scripted_client(self.catalog.clone())
    }

    fn cached_catalog(&self) -> Option<Arc<Vec<ToolInfo>>> {
        Some(Arc::new(self.catalog.clone()))
    }
}

/// A server with a persisted catalog must contribute its tools to the turn
/// directory without forking the child. This is the regression guard for the
/// on-demand start: a first turn that never calls the tool must not pay the
/// cold start of an expensive server (the ~290MB `rea` child).
#[tokio::test]
async fn cached_catalog_serves_tools_without_starting_the_child() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = CachedCatalogStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted("rea", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let tools = manager.list_all_tools().await;
    assert_eq!(
        starter.start_count(),
        0,
        "a cached catalog must not fork the child for a tool listing"
    );
    assert!(
        tools.iter().any(|tool| tool.server_name == "rea"
            && tool.callable_name == "search"),
        "the cached catalog's tools must still be visible to the model"
    );
    assert!(
        manager.servers["rea"].live_client().is_none(),
        "no child may be live after a snapshot-only listing"
    );
}

/// The snapshot shortcut must not swallow a real launch for a server without a
/// catalog: an uncached server is still started so its tools are discovered.
#[tokio::test]
async fn uncached_server_still_starts_on_the_tool_path() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("docs", "lookup")]);
    manager.insert_unstarted("docs", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let tools = manager.list_all_tools().await;
    assert_eq!(
        starter.start_count(),
        1,
        "an uncached server must still be launched to learn its tools"
    );
    assert!(tools.iter().any(|tool| tool.server_name == "docs"));
}

/// The first real tool call must still start a server that the turn directory
/// served from its snapshot. Otherwise the on-demand start would make the tool
/// visible but unusable.
#[tokio::test]
async fn snapshot_skipped_server_still_starts_on_first_tool_call() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = CachedCatalogStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted("rea", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    // The turn directory must not fork it.
    let _ = manager.list_all_tools().await;
    assert_eq!(starter.start_count(), 0);

    // A real call must start it and reach the client.
    let client = manager.servers["rea"]
        .ensure_client()
        .await
        .expect("the first tool call must start the skipped server");
    assert_eq!(starter.start_count(), 1);
    assert!(
        client
            .current_tools()
            .iter()
            .any(|tool| tool.tool.name == "search")
    );
}

/// A snapshot-served server must still report a terminal startup status. The
/// TUI settles its startup round only once every expected server is present and
/// none is `Starting`; staying silent would leave the round (and queued input)
/// stuck forever for a server that is deliberately not launched.
#[tokio::test]
async fn snapshot_skipped_server_reports_ready_so_the_startup_round_settles() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = CachedCatalogStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted("rea", starter.clone());
    let (tx_event, rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let _ = manager.list_all_tools().await;
    assert_eq!(starter.start_count(), 0, "no child may be forked");

    // The update stream must carry a terminal status for `rea`, not silence.
    let mut saw_ready = false;
    while let Ok(event) = rx_event.try_recv() {
        if let EventMsg::McpStartupUpdate(update) = event.msg
            && update.server == "rea"
            && matches!(update.status, protocol::protocol::McpStartupStatus::Ready)
        {
            saw_ready = true;
        }
    }
    assert!(
        saw_ready,
        "a snapshot-served server must report a terminal status so the client's \
         startup round can settle"
    );
}

/// A starter whose every child fails to reach a ready state, recording how many
/// launches it was asked to perform.
struct FailingStarter {
    error: String,
    started: std::sync::atomic::AtomicUsize,
}

impl FailingStarter {
    fn new(error: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            error: error.into(),
            started: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn start_count(&self) -> usize {
        self.started.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl ServerStarter for FailingStarter {
    fn start(&self, _cancel_token: CancellationToken) -> AsyncManagedClient {
        self.started
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        failing_client(self.error.clone())
    }
}

fn failing_client(error: String) -> AsyncManagedClient {
    let future = futures::future::ready::<Result<ManagedClient, StartupOutcomeError>>(Err(
        StartupOutcomeError::Failed { error },
    ))
    .boxed()
    .shared();
    AsyncManagedClient {
        client: future,
        startup_snapshot: None,
        startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        cancel_token: CancellationToken::new(),
        child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
    }
}

/// A starter whose every child reports `Cancelled`, i.e. teardown rather than a
/// startup failure.
struct CancellingStarter;

impl CancellingStarter {
    fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

impl ServerStarter for CancellingStarter {
    fn start(&self, _cancel_token: CancellationToken) -> AsyncManagedClient {
        let future = futures::future::ready::<Result<ManagedClient, StartupOutcomeError>>(Err(
            StartupOutcomeError::Cancelled,
        ))
        .boxed()
        .shared();
        AsyncManagedClient {
            client: future,
            startup_snapshot: None,
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        }
    }
}

fn scripted_client(tools: Vec<ToolInfo>) -> AsyncManagedClient {
    // The client future builds a transport but never `initialize`s it: these
    // tests only need a `ManagedClient` handle plus a tool catalog, and the
    // catalog lives in `ManagedClient::tools` so no server round-trip occurs.
    let future = async move {
        let rmcp = rmcp_client::RmcpClient::new_in_process_client(Arc::new(NoopTransport))
            .await
            .map_err(|error| StartupOutcomeError::Failed {
                error: error.to_string(),
            })?;
        Ok(ManagedClient {
            client: Arc::new(rmcp),
            server_name: "test-server".to_string(),
            catalog: Arc::new(SharedToolCatalog::new(Arc::new(tools))),
            tool_filter: ToolFilter::default(),
            tool_timeout: Some(Duration::from_secs(3)),
            refresh_timeout: Some(Duration::from_secs(3)),
            server_instructions: None,
            server_supports_sandbox_state_meta_capability: false,
            tools_cache: None,
        })
    };
    AsyncManagedClient {
        client: future.boxed().shared(),
        startup_snapshot: None,
        startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        cancel_token: CancellationToken::new(),
        child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
    }
}

/// A starter whose clients honour their launch token the way the real
/// `AsyncManagedClient` does: if the token is already cancelled at launch (or
/// is cancelled before the client future resolves), the client fails with
/// `Cancelled`.
///
/// This is what makes a "restart after release" test able to catch the
/// cancelled-root bug: a root poisoned by a prior shutdown would yield a
/// born-cancelled token and the restart would fail.
struct TokenAwareStarter {
    tools: Vec<ToolInfo>,
    started: std::sync::atomic::AtomicUsize,
}

impl TokenAwareStarter {
    fn new(tools: Vec<ToolInfo>) -> Arc<Self> {
        Arc::new(Self {
            tools,
            started: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    fn start_count(&self) -> usize {
        self.started.load(std::sync::atomic::Ordering::Acquire)
    }
}

impl ServerStarter for TokenAwareStarter {
    fn start(&self, cancel_token: CancellationToken) -> AsyncManagedClient {
        self.started
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        let tools = self.tools.clone();
        let token_for_client = cancel_token.clone();
        let client = async move {
            // `or_cancel` on the real client fails immediately for a token that
            // is already cancelled, which is exactly what a poisoned root does.
            if token_for_client.is_cancelled() {
                return Err(StartupOutcomeError::Cancelled);
            }
            Ok(ManagedClient {
                client: Arc::new(
                    rmcp_client::RmcpClient::new_in_process_client(Arc::new(NoopTransport))
                        .await
                        .map_err(|error| StartupOutcomeError::Failed {
                            error: error.to_string(),
                        })?,
                ),
                server_name: "test-server".to_string(),
                catalog: Arc::new(SharedToolCatalog::new(Arc::new(tools))),
                tool_filter: ToolFilter::default(),
                tool_timeout: Some(Duration::from_secs(3)),
                refresh_timeout: Some(Duration::from_secs(3)),
                server_instructions: None,
                server_supports_sandbox_state_meta_capability: false,
                tools_cache: None,
            })
        }
        .boxed()
        .shared();
        AsyncManagedClient {
            client,
            startup_snapshot: None,
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token,
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        }
    }
}

/// Opens a duplex pipe with no peer. Enough for `RmcpClient` construction;
/// nothing in these tests sends a request over it.
struct NoopTransport;

impl rmcp_client::InProcessTransportFactory for NoopTransport {
    fn open(
        &self,
    ) -> futures::future::BoxFuture<'static, std::io::Result<tokio::io::DuplexStream>> {
        Box::pin(async {
            let (client, server) = tokio::io::duplex(4096);
            // Keep the peer alive so the client stream does not EOF.
            tokio::spawn(async move {
                let mut server = server;
                use tokio::io::AsyncReadExt;
                let mut sink = [0u8; 1024];
                while server.read(&mut sink).await.map(|n| n > 0).unwrap_or(false) {}
            });
            Ok(client)
        })
    }
}

fn policy_with_default(threshold: Duration) -> McpIdleReleasePolicy {
    McpIdleReleasePolicy {
        default_threshold: threshold,
        per_server: HashMap::new(),
    }
}

/// Mark `server` as last used `idle` ago, bypassing the wall clock.
fn set_idle(manager: &McpConnectionManager, server: &str, idle: Duration) {
    let mut last_used = manager.last_used_at.lock().expect("last_used_at");
    last_used.insert(
        server.to_string(),
        Instant::now()
            .checked_sub(idle)
            .expect("idle duration within process uptime"),
    );
    // A child cannot have been idle longer than it existed; backdate it too so
    // the release clamp does not mask the case under test.
    manager.backdate_child(server, idle);
}

/// Mark `server` as last used `idle` ago but leave the child young.
///
/// This is the shape the release clamp defends: a stale idle clock (e.g. the
/// manager-age fallback after a restart that did not record a use) paired with
/// a freshly started child.
fn set_stale_idle_with_young_child(manager: &McpConnectionManager, server: &str, idle: Duration) {
    let mut last_used = manager.last_used_at.lock().expect("last_used_at");
    last_used.insert(
        server.to_string(),
        Instant::now()
            .checked_sub(idle)
            .expect("idle duration within process uptime"),
    );
}

fn release_fixture_manager() -> (McpConnectionManager, Arc<ScriptedStarter>) {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_restartable(
        "rea",
        scripted_client(vec![create_test_tool("rea", "search")]),
        starter.clone(),
    );
    (manager, starter)
}

/// Build a manager whose entry shares a single `cancel_root` with its starter,
/// mirroring production: the initial client and every restart derive from the
/// same root, and `shutdown` cancels only the per-launch child token.
fn release_fixture_manager_with_shared_root() -> (
    McpConnectionManager,
    Arc<TokenAwareStarter>,
    CancellationToken,
) {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = TokenAwareStarter::new(vec![create_test_tool("rea", "search")]);
    let root = CancellationToken::new();
    let initial = starter.start(root.child_token());
    manager.insert_restartable("rea", initial, starter.clone());
    // Give the entry the same root production uses, so the test exercises the
    // real "release then restart" token chain.
    manager.set_cancel_root_for_test("rea", root.clone());
    (manager, starter, root)
}

/// A child idle past its threshold is released and labelled `idle_release`.
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn release_idle_servers_releases_past_threshold_with_idle_reason() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, _starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(600));

    let logs = capture_trace_async(async {
        let released = manager
            .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
            .await;
        assert_eq!(released, vec!["rea".to_string()]);
    })
    .await;

    assert!(
        logs.contains("reason=\"idle_release\""),
        "release must be labelled idle_release, not confused with unload: {logs}"
    );
}

/// A child that has not reached the threshold is left running.
#[tokio::test]
async fn release_idle_servers_keeps_children_below_threshold() {
    let (manager, _starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(10));

    let released = manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;

    assert!(released.is_empty(), "below-threshold child must survive");
    assert!(manager.servers["rea"].live_client().is_some());
}

/// Per-server overrides win over the default, so a cheap server can be
/// released sooner than an expensive one under the same global default.
#[tokio::test]
async fn release_idle_servers_honors_per_server_threshold() {
    let (manager, _starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(120));

    let policy = McpIdleReleasePolicy {
        default_threshold: Duration::from_secs(1800),
        per_server: HashMap::from([("rea".to_string(), Duration::from_secs(60))]),
    };
    let released = manager.release_idle_servers(&policy).await;
    assert_eq!(released, vec!["rea".to_string()]);
}

/// A server with a zero threshold is never released, even if idle forever.
#[tokio::test]
async fn release_idle_servers_skips_disabled_servers() {
    let (manager, _starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(100_000));

    let policy = McpIdleReleasePolicy {
        default_threshold: Duration::from_secs(60),
        per_server: HashMap::from([("rea".to_string(), Duration::ZERO)]),
    };
    let released = manager.release_idle_servers(&policy).await;

    assert!(released.is_empty());
    assert!(manager.servers["rea"].live_client().is_some());
}

/// A zero default threshold (the shipped default) must not release any server,
/// even one idle far past the old 30-minute window. `thread_idle_unload_sec`
/// still closes clients when the whole thread is unloaded.
#[tokio::test]
async fn release_idle_servers_default_policy_releases_nothing() {
    let (manager, _starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(100_000));

    let released = manager
        .release_idle_servers(&policy_with_default(Duration::ZERO))
        .await;

    assert!(released.is_empty(), "default policy must not release");
    assert!(manager.servers["rea"].live_client().is_some());
}

/// After release the tool catalog survives, and the next request restarts the
/// child through the same starter with the same tools. This is what keeps turn
/// assembly from losing tools (and immediately reconnecting) after a release.
#[tokio::test]
async fn release_keeps_catalog_and_next_request_restarts_with_same_tools() {
    let (manager, starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(600));

    manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;
    assert!(manager.servers["rea"].live_client().is_none());

    // Catalog is retained from the released child.
    let tools_after_release = manager.list_all_tools().await;
    assert_eq!(
        tools_after_release
            .iter()
            .map(|tool| tool.callable_name.as_str())
            .collect::<Vec<_>>(),
        vec!["search"],
        "released child must still expose its tools to turn assembly"
    );
    assert_eq!(
        starter.start_count(),
        0,
        "listing must not restart the child"
    );

    // A real request restarts it.
    let entry = manager.servers.get("rea").expect("entry");
    let client = entry.ensure_client().await.expect("restart succeeds");
    assert_eq!(
        client
            .current_tools()
            .iter()
            .map(|tool| tool.callable_name.as_str())
            .collect::<Vec<_>>(),
        vec!["search"]
    );
    assert_eq!(starter.start_count(), 1);
}

/// A restart after an idle release must record a start event, labelled as a
/// restart rather than a first launch.
///
/// Without this, a released-then-restarted child shows only a `shutdown` line,
/// so `action=start` counts under-report real spawns and cannot be used to
/// validate "a read started no child".
#[tokio::test]
#[serial_test::serial(provider_phase_trace)]
async fn restart_after_release_emits_start_with_restart_reason() {
    let _gate = LifecycleTraceGate::enable();
    let (manager, starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(600));

    manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;
    assert!(manager.servers["rea"].live_client().is_none());

    let logs = capture_trace_async(async {
        manager.servers["rea"]
            .ensure_client()
            .await
            .expect("restart succeeds");
    })
    .await;

    assert_eq!(starter.start_count(), 1);
    assert!(
        logs.contains("action=\"start\""),
        "a restart must emit a start event: {logs}"
    );
    assert!(
        logs.contains("reason=\"restart\""),
        "a restart must be distinguishable from a first launch: {logs}"
    );
}

/// The core lazy-startup contract: constructing a manager must not fork any
/// child, and the first MCP call must.
///
/// `insert_unstarted` and the production `new()` both build entries through
/// `ServerEntry::unstarted`, so this pins the exact state a real manager
/// installs. Without it, "construction forks nothing" would only be covered by
/// the end-to-end test, which needs an external binary and can be skipped.
#[tokio::test]
async fn construction_does_not_start_servers_until_first_mcp_call() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("lazy", "echo")]);
    manager.insert_unstarted("lazy", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    // Construction only. Nothing may have forked yet, and no child may be live.
    assert_eq!(
        starter.start_count(),
        0,
        "constructing the manager must not start the MCP child"
    );
    assert!(
        manager.servers["lazy"].live_client().is_none(),
        "an unstarted entry must have no live client before the first call"
    );

    // The first MCP call is what actually launches the child.
    let _ = manager.list_all_tools().await;
    assert!(
        starter.start_count() > 0,
        "the first MCP call must start the child"
    );
}

/// A manager whose servers have never been launched must start them on the
/// first `list_all_tools`, not silently return an empty catalog.
///
/// This is the regression guard for lazy startup: `catalog()` alone returns
/// `None` for an unstarted entry, so without an explicit startup trigger the
/// first turn would see no MCP tools at all.
#[tokio::test]
async fn list_all_tools_launches_never_started_servers() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted("rea", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    // Precondition that distinguishes lazy from eager construction: nothing is
    // live before the first MCP call.
    assert!(
        manager.servers["rea"].live_client().is_none(),
        "unstarted entry must not have a client yet"
    );
    assert_eq!(starter.start_count(), 0);

    let tools = manager.list_all_tools().await;
    assert_eq!(
        tools
            .iter()
            .map(|tool| tool.callable_name.as_str())
            .collect::<Vec<_>>(),
        vec!["search"],
        "the first listing must launch the server and return its tools"
    );
    assert_eq!(starter.start_count(), 1);
    assert!(
        manager.servers["rea"].live_client().is_some(),
        "listing must leave a live client behind"
    );

    // A second listing must reuse the launch instead of forking again.
    let _ = manager.list_all_tools().await;
    assert_eq!(starter.start_count(), 1, "startup must run exactly once");
}

/// A resource read on a never-started manager must launch its server too.
#[tokio::test]
async fn read_resource_launches_never_started_server() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted("rea", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    assert_eq!(starter.start_count(), 0);
    let _ = manager
        .read_resource(
            "rea",
            ReadResourceRequestParams {
                uri: "file:///tmp/x".to_string(),
            },
        )
        .await;
    assert_eq!(
        starter.start_count(),
        1,
        "a resource read must launch the server"
    );
}

/// Two concurrent first uses must share one launch.
///
/// The restart-lock re-check inside `launch_all_servers` is the only thing
/// preventing a double fork when `ensure_started` and `ensure_client` race.
/// A serial pair of calls would not catch a regression there.
#[tokio::test]
async fn concurrent_first_use_launches_each_server_once() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted("rea", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let (listing, request) = tokio::join!(manager.list_all_tools(), async {
        manager
            .read_resource(
                "rea",
                ReadResourceRequestParams {
                    uri: "file:///tmp/x".to_string(),
                },
            )
            .await
    });
    assert_eq!(listing.len(), 1);
    let _ = request;
    assert_eq!(
        starter.start_count(),
        1,
        "concurrent first use must fork the child exactly once"
    );
}

/// A first launch that is cancelled mid-flight must leave the manager able to
/// launch for real on the next call.
///
/// Turn assembly awaits `list_all_tools` under `or_cancel`, so a cancelled
/// first launch is a real case. If "already attempted" were treated as
/// "finished", every later turn would see an empty catalog forever.
#[tokio::test]
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "test parks a launch by holding the per-entry restart lock across an await, matching production serialization"
    )]
async fn cancelled_first_launch_is_retried_on_next_use() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    manager.insert_unstarted("rea", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    // Park the launch inside `launch_all_servers` by holding the per-entry
    // restart lock it must take before starting the child.
    let restart = Arc::clone(&manager.servers["rea"].restart);
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let holder = tokio::spawn(async move {
        let held = restart.lock().await;
        let _ = release_rx.await;
        drop(held);
    });
    // Give the holder the lock before racing it.
    tokio::time::sleep(Duration::from_millis(20)).await;

    let cancelled = tokio::time::timeout(Duration::from_millis(50), manager.list_all_tools()).await;
    assert!(cancelled.is_err(), "first launch must still be in flight");
    assert_eq!(starter.start_count(), 0, "the parked launch never forked");

    // Releasing the lock and calling again must complete the launch rather than
    // short-circuit on a stale "already attempted" flag.
    let _ = release_tx.send(());
    holder.await.expect("lock holder exits");
    let tools = tokio::time::timeout(Duration::from_secs(5), manager.list_all_tools())
        .await
        .expect("a retried launch must not hang");
    assert_eq!(
        tools
            .iter()
            .map(|tool| tool.callable_name.as_str())
            .collect::<Vec<_>>(),
        vec!["search"],
        "the retried launch must return the server's tools"
    );
    assert_eq!(starter.start_count(), 1);
}

/// End-to-end: with the real shared-root token chain, a release followed by a
/// request must restart successfully. This is the regression test for the bug
/// where `shutdown` cancelled the root, making every later restart fail.
#[tokio::test]
async fn release_then_request_restarts_after_root_survives_shutdown() {
    let (manager, starter, root) = release_fixture_manager_with_shared_root();
    set_idle(&manager, "rea", Duration::from_secs(600));

    let released = manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;
    assert_eq!(released, vec!["rea".to_string()]);
    assert!(
        !root.is_cancelled(),
        "releasing one child must not cancel the shared root"
    );

    let client = manager.servers["rea"]
        .ensure_client()
        .await
        .expect("restart must succeed after a release");
    assert_eq!(client.current_tools().len(), 1);
    assert_eq!(starter.start_count(), 2, "initial + one restart");
}

/// The root still propagates a real teardown: cancelling it must make the next
/// launch fail, proving the fix does not orphan the session-shutdown path.
#[tokio::test]
async fn cancelled_root_still_stops_restart() {
    let (manager, _starter, root) = release_fixture_manager_with_shared_root();
    root.cancel();

    let result = manager.servers["rea"].ensure_client().await;
    assert!(
        matches!(result, Err(StartupOutcomeError::Cancelled)),
        "a cancelled root must still abort restarts"
    );
}

/// An in-flight request keeps the child alive even if its idle clock is past
/// the threshold, so a long tool call is never cut off by the release scan.
#[tokio::test]
async fn in_flight_request_is_not_released_across_threshold() {
    let (manager, _starter) = release_fixture_manager();
    set_idle(&manager, "rea", Duration::from_secs(600));

    let (_entry, _guard) = manager.begin_request("rea").expect("known server");

    let released = manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;

    assert!(
        released.is_empty(),
        "an in-flight call must survive a release scan"
    );
    assert!(manager.servers["rea"].live_client().is_some());
}

/// A stale idle clock must not release a freshly started child: after a
/// restart that did not record a use, `last_used_at` can look older than the
/// child itself. Without the `min(idle, child_age)` clamp the next scan would
/// immediately release the new child, thrashing an expensive server.
#[tokio::test]
async fn stale_idle_clock_does_not_release_a_young_child() {
    let (manager, _starter) = release_fixture_manager();
    // Idle clock says 10 minutes, but the child was just spawned.
    set_stale_idle_with_young_child(&manager, "rea", Duration::from_secs(600));

    let released = manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;

    assert!(
        released.is_empty(),
        "a child younger than the threshold must not be released"
    );
    assert!(manager.servers["rea"].live_client().is_some());
}

/// Once the child is actually older than the threshold, the same stale clock
/// does release it — the clamp only defers, it does not disable release.
#[tokio::test]
async fn aged_child_is_released_even_with_matching_idle_clock() {
    let (manager, _starter) = release_fixture_manager();
    set_stale_idle_with_young_child(&manager, "rea", Duration::from_secs(600));
    manager.backdate_child("rea", Duration::from_secs(600));

    let released = manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;

    assert_eq!(released, vec!["rea".to_string()]);
}

/// A release that cannot shut its child down cleanly still clears the slot and
/// leaves no in-flight residue, so the next request recovers instead of
/// blocking the turn.
#[tokio::test]
async fn failed_release_does_not_block_next_request_or_leak_in_flight() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("rea", "search")]);
    // Initial child fails to start; release must still free the slot.
    let broken = AsyncManagedClient {
        client: futures::future::ready(Err(StartupOutcomeError::Failed {
            error: "synthetic startup failure".to_string(),
        }))
        .boxed()
        .shared(),
        startup_snapshot: None,
        startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        cancel_token: CancellationToken::new(),
        child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
    };
    manager.insert_restartable("rea", broken, starter.clone());
    set_idle(&manager, "rea", Duration::from_secs(600));

    let released = manager
        .release_idle_servers(&policy_with_default(Duration::from_secs(300)))
        .await;
    assert_eq!(released, vec!["rea".to_string()]);

    assert_eq!(
        manager.servers["rea"]
            .in_flight
            .load(std::sync::atomic::Ordering::Acquire),
        0,
        "release must not leak an in-flight count"
    );

    let client = manager.servers["rea"]
        .ensure_client()
        .await
        .expect("restart after failed release succeeds");
    assert_eq!(starter.start_count(), 1);
    assert_eq!(client.current_tools().len(), 1);
}

/// A `rea`-shaped cache must seed the startup snapshot with exactly the catalog
/// that was written, so the first turn sees the same tools it would have got
/// from a real fetch. `rea`'s catalog is plain (no connector allow-list).
#[test]
#[serial_test::serial(mcp_tools_cache_memo)]
fn rea_shaped_cache_seeds_snapshot_byte_identically() {
    crate::mcp_tools_cache::reset_cache_memo();
    let home = tempfile::tempdir().unwrap();
    let cache = crate::mcp_tools_cache::ServerToolsCache {
        context: crate::mcp_tools_cache::McpToolsCacheContext {
            codex_home: home.path().to_path_buf(),
            cache_dir: "cache/mcp_server_tools",
            key_material: "rea-key".to_string(),
        },
        schema_version: crate::mcp_server_tools_cache::MCP_TOOLS_CACHE_SCHEMA_VERSION,
    };
    let fetched = vec![
        create_test_tool("rea", "inspect_macho"),
        create_test_tool("rea", "procedure_pseudo_code"),
    ];
    cache.write(&fetched);

    let snapshot = cache.startup_snapshot().expect("written cache must seed");
    assert_eq!(
        serde_json::to_vec(&fetched).unwrap(),
        serde_json::to_vec(&snapshot).unwrap(),
        "startup snapshot must match the fetched catalog byte for byte"
    );
    assert_eq!(
        snapshot
            .iter()
            .map(|tool| tool.callable_name.clone())
            .collect::<Vec<_>>(),
        vec![
            "inspect_macho".to_string(),
            "procedure_pseudo_code".to_string()
        ]
    );
}

fn ready_client_with_instructions(instructions: Option<&str>) -> AsyncManagedClient {
    let instructions = instructions.map(str::to_string);
    let future = async move {
        let rmcp = rmcp_client::RmcpClient::new_in_process_client(Arc::new(NoopTransport))
            .await
            .map_err(|error| StartupOutcomeError::Failed {
                error: error.to_string(),
            })?;
        Ok(ManagedClient {
            client: Arc::new(rmcp),
            server_name: "ready".to_string(),
            catalog: Arc::new(SharedToolCatalog::new(Arc::new(Vec::new()))),
            tool_filter: ToolFilter::default(),
            tool_timeout: Some(Duration::from_secs(3)),
            refresh_timeout: Some(Duration::from_secs(3)),
            server_instructions: instructions,
            server_supports_sandbox_state_meta_capability: false,
            tools_cache: None,
        })
    };
    AsyncManagedClient {
        client: future.boxed().shared(),
        startup_snapshot: None,
        startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(true)),
        startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        cancel_token: CancellationToken::new(),
        child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
    }
}

#[test]
fn ready_server_instructions_empty_without_servers() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let manager = McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    assert!(manager.settled_server_instructions().is_empty());
}

#[tokio::test]
async fn ready_server_instructions_omits_servers_without_instructions() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.insert_test_client("with".to_string(), ready_client_with_instructions(Some("Use me.")));
    manager.insert_test_client("without".to_string(), ready_client_with_instructions(None));
    manager.insert_test_client(
        "blank".to_string(),
        ready_client_with_instructions(Some("   ")),
    );
    assert_eq!(
        manager.settled_server_instructions(),
        vec![("with".to_string(), "Use me.".to_string())]
    );
}

#[tokio::test]
async fn ready_server_instructions_are_sorted_by_server_name() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    manager.insert_test_client("zeta".to_string(), ready_client_with_instructions(Some("z")));
    manager.insert_test_client("alpha".to_string(), ready_client_with_instructions(Some("a")));
    manager.insert_test_client("mid".to_string(), ready_client_with_instructions(Some("m")));
    assert_eq!(
        manager
            .settled_server_instructions()
            .into_iter()
            .map(|(name, _)| name)
            .collect::<Vec<_>>(),
        vec!["alpha".to_string(), "mid".to_string(), "zeta".to_string()]
    );
}

#[tokio::test]
async fn ready_server_instructions_skips_still_initializing_servers() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let pending_client = futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
        .boxed()
        .shared();
    manager.insert_test_client(
        "pending".to_string(),
        AsyncManagedClient {
            client: pending_client,
            startup_snapshot: None,
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token: CancellationToken::new(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );
    manager.insert_test_client("ready".to_string(), ready_client_with_instructions(Some("r")));
    assert_eq!(
        manager.settled_server_instructions(),
        vec![("ready".to_string(), "r".to_string())]
    );
}

#[test]
fn paginated_next_cursor_rejects_duplicate_and_over_limit() {
    assert_eq!(
        paginated_next_cursor("resources/list", 1, None, None).unwrap(),
        None::<String>
    );
    assert_eq!(
        paginated_next_cursor("resources/list", 1, None, Some("next".to_string())).unwrap(),
        Some("next".to_string())
    );
    let duplicate =
        paginated_next_cursor("resources/list", 2, Some("same"), Some("same".to_string()))
            .expect_err("duplicate cursor must be rejected");
    assert!(duplicate.to_string().contains("duplicate cursor"));

    let over_limit = paginated_next_cursor(
        "resources/templates/list",
        MAX_RESOURCE_LIST_PAGES,
        Some("previous"),
        Some("fresh".to_string()),
    )
    .expect_err("listing past the page cap must be rejected");
    assert!(over_limit.to_string().contains("exceeded"));
}

/// A stalled MCP child must not hold a manager shutdown open: every client is
/// cancelled up front, shut down concurrently, and the whole wait is bounded by
/// `MCP_CLIENT_SHUTDOWN_TIMEOUT` even when one child never answers.
#[tokio::test(start_paused = true)]
async fn begin_shutdown_cancels_all_clients_and_bounds_a_stalled_child() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let stalled_cancel = CancellationToken::new();
    manager.insert_test_client(
        "stalled".to_string(),
        AsyncManagedClient {
            client: futures::future::pending::<Result<ManagedClient, StartupOutcomeError>>()
                .boxed()
                .shared(),
            startup_snapshot: None,
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token: stalled_cancel.clone(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );
    let ready_cancel = CancellationToken::new();
    manager.insert_test_client(
        "ready".to_string(),
        AsyncManagedClient {
            client: futures::future::ready::<Result<ManagedClient, StartupOutcomeError>>(Err(
                StartupOutcomeError::Cancelled,
            ))
            .boxed()
            .shared(),
            startup_snapshot: None,
            startup_complete: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            startup_failed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            cancel_token: ready_cancel.clone(),
            child_pid: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        },
    );

    let started = tokio::time::Instant::now();
    tokio::time::timeout(
        MCP_CLIENT_SHUTDOWN_TIMEOUT + Duration::from_secs(1),
        manager.begin_shutdown(McpChildShutdownReason::ConfigRefresh),
    )
    .await
    .expect("manager shutdown must be bounded even when a child never answers");
    assert!(
        started.elapsed() >= MCP_CLIENT_SHUTDOWN_TIMEOUT,
        "the stalled child must be waited for until the deadline"
    );
    assert!(
        started.elapsed() < MCP_CLIENT_SHUTDOWN_TIMEOUT + Duration::from_secs(1),
        "the stalled child must not extend the wait past the deadline"
    );
    assert!(
        stalled_cancel.is_cancelled(),
        "every client's cancel token must be cancelled before awaiting shutdown"
    );
    assert!(
        ready_cancel.is_cancelled(),
        "every client's cancel token must be cancelled before awaiting shutdown"
    );
}

/// A snapshot taken before shutdown shares the manager's closed flag and cancel
/// roots. Once the manager shuts down, that stale snapshot must not be able to
/// restart a child or report servers as available.
#[tokio::test]
async fn snapshot_is_invalidated_by_manager_shutdown() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);
    let starter = ScriptedStarter::new(vec![create_test_tool("docs", "lookup")]);
    manager.insert_unstarted("docs", starter.clone());
    let (tx_event, _rx_event) = async_channel::unbounded();
    manager.install_startup_plan(tx_event);

    let snapshot = McpConnectionRuntime::snapshot(&manager);
    assert!(snapshot.has_servers());

    manager
        .shutdown(McpChildShutdownReason::ConfigRefresh)
        .await;

    assert!(
        !snapshot.has_servers(),
        "a stale snapshot must not report servers after manager shutdown"
    );
    assert!(
        snapshot.list_all_tools().await.is_empty(),
        "a stale snapshot must not list tools after manager shutdown"
    );
    assert!(
        snapshot.list_tools_for_server("docs").await.is_empty(),
        "a stale snapshot must not serve tools after manager shutdown"
    );
    assert_eq!(
        snapshot.server_origin("docs"),
        None,
        "a stale snapshot must not expose server metadata after manager shutdown"
    );
    assert!(
        !snapshot.server_pollutes_memory("docs"),
        "a stale snapshot must not expose server metadata after manager shutdown"
    );
    assert_eq!(
        starter.start_count(),
        0,
        "a stale snapshot must not restart a child after manager shutdown"
    );
}

#[tokio::test]
async fn list_all_tools_reflects_tools_list_changed_notification() {
    let approval_policy = Constrained::allow_any(AskForApproval::OnFailure);
    let permission_profile = Constrained::allow_any(PermissionProfile::default());
    let mut manager =
        McpConnectionManager::new_uninitialized(&approval_policy, &permission_profile);

    let state = Arc::new(crate::mcp_test_support::LocalServerState::new(vec![
        "first_tool".to_string(),
    ]));
    let (client, transport) = crate::mcp_test_support::start_managed_client(
        "docs",
        Arc::clone(&state),
        None,
    )
    .await;
    manager.insert_test_client("docs", client);

    let first = manager.list_all_tools().await;
    assert!(
        first
            .iter()
            .any(|tool| tool.callable_name == "first_tool"),
        "initial catalog must expose the startup tools"
    );

    state
        .notify_tools_changed(vec!["second_tool".to_string()])
        .await;

    // The notification is delivered asynchronously; retry the turn-assembly
    // path until the refreshed catalog is visible, bounded so a lost
    // notification fails the test instead of hanging.
    let mut refreshed = Vec::new();
    for _ in 0..200 {
        refreshed = manager.list_all_tools().await;
        if refreshed
            .iter()
            .any(|tool| tool.callable_name == "second_tool")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        refreshed
            .iter()
            .any(|tool| tool.callable_name == "second_tool"),
        "list_all_tools must return the refreshed tools after list_changed"
    );
    assert!(
        refreshed
            .iter()
            .all(|tool| tool.callable_name != "first_tool"),
        "the removed tool must disappear from the model-visible catalog"
    );

    manager
        .shutdown(McpChildShutdownReason::ConfigRefresh)
        .await;
    transport.stop_tasks().await;
}

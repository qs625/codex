use super::*;
use crate::JsonSchema;
use crate::ResponsesApiNamespace;
use crate::ResponsesApiNamespaceTool;
use crate::ResponsesApiTool;
use crate::ToolSpec;
use crate::ToolSearchSourceInfo;
use pretty_assertions::assert_eq;
use protocol::models::SearchToolCallParams;
use std::collections::BTreeMap;

#[test]
fn search_index_matches_underscore_terms_with_space_query() {
    let runtime = ToolSearchRuntime::new(vec![
        search_info(
            "name quasar_ping_beacon namespace orbit_ops",
            ToolSpec::Function(function_tool("quasar_ping_beacon", "Ping")),
        ),
        search_info(
            "name calendar_timezone_option_99 namespace calendar",
            ToolSpec::Function(function_tool("calendar_timezone_option_99", "Timezone")),
        ),
    ]);

    assert_eq!(
        result_names(&runtime, "quasar ping beacon", Some(1)),
        vec!["quasar_ping_beacon"]
    );
    assert_eq!(
        result_names(&runtime, "calendar_timezone_option_99", Some(1)),
        vec!["calendar_timezone_option_99"]
    );
}

#[test]
fn search_index_matches_description_and_schema_terms() {
    let runtime = ToolSearchRuntime::new(vec![
        search_info(
            "description Extract text from uploaded documents",
            ToolSpec::Function(function_tool("extract_text", "Extract text")),
        ),
        search_info(
            "schema starts_at title",
            ToolSpec::Function(function_tool("create_event", "Create event")),
        ),
        search_info(
            "description Delete archived records",
            ToolSpec::Function(function_tool("delete_records", "Delete records")),
        ),
    ]);

    assert_eq!(
        result_names(&runtime, "uploaded document", Some(1)),
        vec!["extract_text"]
    );
    assert_eq!(
        result_names(&runtime, "starts_at", Some(1)),
        vec!["create_event"]
    );
}

#[test]
fn mixed_search_results_coalesce_namespaces() {
    let runtime = ToolSearchRuntime::new(vec![
        search_info(
            "calendar create event",
            namespace_spec(
                "mcp__calendar__",
                "Calendar tools",
                vec![function_tool("create_event", "Create events")],
            ),
        ),
        search_info(
            "automation update recurring",
            namespace_spec(
                "codex_app",
                "App tools",
                vec![function_tool(
                    "automation_update",
                    "Create, update, view, or delete recurring automations.",
                )],
            ),
        ),
        search_info(
            "calendar list events",
            namespace_spec(
                "mcp__calendar__",
                "Calendar tools",
                vec![function_tool("list_events", "List events")],
            ),
        ),
    ]);

    let tools = runtime
        .search_output_tools([
            &runtime.entries[0],
            &runtime.entries[2],
            &runtime.entries[1],
        ])
        .expect("search output should coalesce");

    assert_eq!(
        tools,
        vec![
            crate::LoadableToolSpec::Namespace(ResponsesApiNamespace {
                name: "mcp__calendar__".to_string(),
                description: "Calendar tools".to_string(),
                tools: vec![
                    ResponsesApiNamespaceTool::Function(loadable_function_tool(
                        "create_event",
                        "Create events",
                    )),
                    ResponsesApiNamespaceTool::Function(loadable_function_tool(
                        "list_events",
                        "List events",
                    )),
                ],
            }),
            crate::LoadableToolSpec::Namespace(ResponsesApiNamespace {
                name: "codex_app".to_string(),
                description: "App tools".to_string(),
                tools: vec![ResponsesApiNamespaceTool::Function(loadable_function_tool(
                    "automation_update",
                    "Create, update, view, or delete recurring automations.",
                ))],
            }),
        ]
    );
}

fn result_names(runtime: &ToolSearchRuntime, query: &str, limit: Option<usize>) -> Vec<String> {
    runtime
        .handle_search(SearchToolCallParams {
            query: query.to_string(),
            limit,
            server: None,
        })
        .expect("search should succeed")
        .tools
        .into_iter()
        .map(|tool| match tool {
            crate::LoadableToolSpec::Function(tool) => tool.name,
            crate::LoadableToolSpec::Namespace(namespace) => namespace.name,
        })
        .collect()
}

fn search_info(search_text: &str, spec: ToolSpec) -> ToolSearchInfo {
    ToolSearchInfo::from_spec(search_text.to_string(), spec, None)
        .expect("spec should produce search info")
}

fn namespace_spec(name: &str, description: &str, tools: Vec<ResponsesApiTool>) -> ToolSpec {
    ToolSpec::Namespace(ResponsesApiNamespace {
        name: name.to_string(),
        description: description.to_string(),
        tools: tools
            .into_iter()
            .map(ResponsesApiNamespaceTool::Function)
            .collect(),
    })
}

fn function_tool(name: &str, description: &str) -> ResponsesApiTool {
    ResponsesApiTool {
        name: name.to_string(),
        description: description.to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(BTreeMap::new(), /*required*/ None, Some(false.into())),
        output_schema: Some(serde_json::json!({})),
    }
}

fn loadable_function_tool(name: &str, description: &str) -> ResponsesApiTool {
    ResponsesApiTool {
        defer_loading: Some(true),
        output_schema: None,
        ..function_tool(name, description)
    }
}

fn server_search_info(
    search_text: &str,
    spec: ToolSpec,
    server: &str,
    description: Option<&str>,
) -> ToolSearchInfo {
    ToolSearchInfo::from_spec(
        search_text.to_string(),
        spec,
        Some(ToolSearchSourceInfo {
            name: server.to_string(),
            description: description.map(str::to_string),
            server: Some(server.to_string()),
        }),
    )
    .expect("spec should produce search info")
}

#[test]
fn server_mode_loads_every_tool_of_one_server() {
    let runtime = ToolSearchRuntime::new(vec![
        server_search_info(
            "rea compare",
            namespace_spec(
                "mcp__rea__",
                "REA tools",
                vec![
                    function_tool("compare_web_captures", "Compare captures"),
                    function_tool("open_binary", "Open a binary"),
                ],
            ),
            "rea",
            Some("REA instructions"),
        ),
        server_search_info(
            "other tool",
            namespace_spec("mcp__other__", "Other tools", vec![function_tool("x", "X")]),
            "other",
            None,
        ),
    ]);

    let output = runtime
        .handle_search(SearchToolCallParams {
            query: String::new(),
            limit: None,
            server: Some("rea".to_string()),
        })
        .expect("server load should succeed");

    assert_eq!(output.tools.len(), 1, "one namespace spec per server");
    let crate::LoadableToolSpec::Namespace(namespace) = &output.tools[0] else {
        panic!("expected namespace spec");
    };
    assert_eq!(namespace.name, "mcp__rea__");
    let names: Vec<_> = namespace
        .tools
        .iter()
        .map(|tool| match tool {
            ResponsesApiNamespaceTool::Function(tool) => tool.name.clone(),
        })
        .collect();
    assert_eq!(names, vec!["compare_web_captures", "open_binary"]);
}

#[test]
fn server_mode_preserves_each_namespace_when_server_spans_several() {
    // codex_apps exposes one namespace per connector (mcp__codex_apps__<connector>).
    // Loading the whole server must return one namespace per connector with its
    // own correct name, not one namespace holding every connector's tools.
    let runtime = ToolSearchRuntime::new(vec![
        server_search_info(
            "calendar",
            namespace_spec(
                "mcp__codex_apps__calendar",
                "Calendar tools",
                vec![function_tool("create_event", "Create event")],
            ),
            "codex_apps",
            None,
        ),
        server_search_info(
            "gmail",
            namespace_spec(
                "mcp__codex_apps__gmail",
                "Gmail tools",
                vec![function_tool("send_email", "Send email")],
            ),
            "codex_apps",
            None,
        ),
        server_search_info(
            "calendar create",
            namespace_spec(
                "mcp__codex_apps__calendar",
                "Calendar tools",
                vec![function_tool("list_events", "List events")],
            ),
            "codex_apps",
            None,
        ),
    ]);

    let output = runtime
        .handle_search(SearchToolCallParams {
            query: String::new(),
            limit: None,
            server: Some("codex_apps".to_string()),
        })
        .expect("server load should succeed");

    assert_eq!(output.tools.len(), 2, "one namespace per connector");
    let mut by_name: Vec<(String, Vec<String>)> = output
        .tools
        .iter()
        .map(|spec| match spec {
            crate::LoadableToolSpec::Namespace(namespace) => {
                let names = namespace
                    .tools
                    .iter()
                    .map(|tool| match tool {
                        ResponsesApiNamespaceTool::Function(tool) => tool.name.clone(),
                    })
                    .collect();
                (namespace.name.clone(), names)
            }
            crate::LoadableToolSpec::Function(_) => panic!("expected namespace spec"),
        })
        .collect();
    by_name.sort();
    assert_eq!(
        by_name,
        vec![
            (
                "mcp__codex_apps__calendar".to_string(),
                vec!["create_event".to_string(), "list_events".to_string()],
            ),
            (
                "mcp__codex_apps__gmail".to_string(),
                vec!["send_email".to_string()],
            ),
        ],
    );
}

#[test]
fn server_mode_takes_precedence_over_query() {
    let runtime = ToolSearchRuntime::new(vec![server_search_info(
        "rea compare",
        namespace_spec(
            "mcp__rea__",
            "REA tools",
            vec![function_tool("compare_web_captures", "Compare captures")],
        ),
        "rea",
        None,
    )]);

    let output = runtime
        .handle_search(SearchToolCallParams {
            query: "compare".to_string(),
            limit: Some(1),
            server: Some("rea".to_string()),
        })
        .expect("server load should succeed");

    assert_eq!(output.tools.len(), 1);
}

#[test]
fn server_mode_unknown_server_errors() {
    let runtime = ToolSearchRuntime::new(vec![server_search_info(
        "rea compare",
        namespace_spec("mcp__rea__", "REA tools", vec![function_tool("x", "X")]),
        "rea",
        None,
    )]);

    let err = runtime
        .handle_search(SearchToolCallParams {
            query: String::new(),
            limit: None,
            server: Some("missing".to_string()),
        })
        .expect_err("unknown server must error");
    assert!(matches!(err, FunctionCallError::RespondToModel(_)));
}

#[test]
fn empty_query_and_server_errors() {
    let runtime = ToolSearchRuntime::new(Vec::new());
    let err = runtime
        .handle_search(SearchToolCallParams {
            query: "   ".to_string(),
            limit: None,
            server: None,
        })
        .expect_err("empty call must error");
    assert!(matches!(err, FunctionCallError::RespondToModel(_)));
}

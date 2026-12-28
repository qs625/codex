//! Real Core HTTP transport to owned, unparented Electron webpage targets.
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};

use config_types::OAuthCredentialsStoreMode;
use exec_server::Environment;
use rmcp_client::RmcpClient;
use futures::FutureExt;
use rmcp::model::{ClientCapabilities, Implementation, InitializeRequestParams, ProtocolVersion};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdout, Command};

async fn line(lines: &mut Lines<BufReader<ChildStdout>>) -> Value {
    loop {
        let text = tokio::time::timeout(Duration::from_secs(15), lines.next_line())
            .await.unwrap().unwrap().expect("Evaluate fixture exited");
        if let Ok(value) = serde_json::from_str(&text) { return value; }
    }
}

async fn client(endpoint: &str) -> RmcpClient {
    let client = RmcpClient::new_streamable_http_client(
        "morpheus_browser", endpoint, None, None, None, OAuthCredentialsStoreMode::File,
        Environment::default_for_tests().get_http_client(), None,
    ).await.unwrap();
    client.initialize(InitializeRequestParams {
        meta: None, capabilities: ClientCapabilities::default(),
        client_info: Implementation {
            name: "evaluate-regression".into(), version: "1".into(),
            title: None, description: None, icons: None, website_url: None,
        }, protocol_version: ProtocolVersion::V_2025_06_18,
    }, Some(Duration::from_secs(5)),
    Box::new(|_, _| async { anyhow::bail!("unexpected elicitation") }.boxed()),
    None, None).await.unwrap();
    client
}

async fn call(client: &RmcpClient, thread: &str, args: Value) -> Value {
    let result = client.call_tool("browser".into(), Some(args),
        mcp_types::with_mcp_tool_call_thread_id_meta(None, thread),
        Some(Duration::from_secs(5))).await.unwrap();
    let content = serde_json::to_value(&result.content).unwrap();
    let text = content[0]["text"].as_str().unwrap();
    let data = result.structured_content.unwrap();
    if data["error"].is_object() { assert!(text.starts_with("### Error\n")); }
    if data.get("resultText").is_some() { assert!(text.contains("### Result\n")); }
    if data.get("snapshotId").is_some() { assert!(text.contains("### Snapshot\n")); }
    data
}

async fn evaluate(client: &RmcpClient, thread: &str, tab: &str, code: &str) -> Value {
    call(client, thread, json!({"action":"evaluate","tabId":tab,"code":code})).await
}

fn value(result: Value) -> Value {
    assert!(result.get("error").is_none(), "{result}");
    assert_eq!(result["resultType"], "json");
    serde_json::from_str(result["resultText"].as_str().unwrap()).unwrap()
}

#[tokio::test]
#[ignore = "requires development Electron; never connects to installed app or CDP"]
async fn real_owned_evaluate_bounds_termination_and_isolation() {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/root-worker-prototype/electron/browserMcpEvaluate.fixture.cjs")
        .canonicalize().unwrap();
    let mut command = Command::new(std::env::var("MORPHEUS_TEST_ELECTRON").unwrap());
    command.arg(fixture);
    // Only this isolated development process ignores AppKit crash restoration.
    // Do not change the user's saved state or global NSUserDefaults.
    #[cfg(target_os = "macos")]
    command.args(["-ApplePersistenceIgnoreState", "YES"]);
    let mut child = command.env_remove("ELECTRON_RUN_AS_NODE")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
        .kill_on_drop(true).spawn().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();
    let ready = line(&mut stdout).await;
    let endpoint = ready["endpoint"].as_str().unwrap();
    let url = ready["pageUrl"].as_str().unwrap();
    let a = client(endpoint).await;
    let b = client(endpoint).await;
    let a2 = client(endpoint).await;
    let catalog = a.list_tools(None, Some(Duration::from_secs(5))).await.unwrap();
    // One server publishes both tools; select Browser by name rather than
    // position so ordering or extra tools never break this assertion.
    assert_eq!(catalog.tools.len(), 3);
    let tool_names: Vec<&str> = catalog.tools.iter().map(|tool| tool.name.as_ref()).collect();
    assert!(tool_names.contains(&"browser"), "missing browser tool: {tool_names:?}");
    assert!(
        tool_names.contains(&"manage_project_tasks"),
        "missing manage_project_tasks tool: {tool_names:?}"
    );
    assert!(
        tool_names.contains(&"request_user_input"),
        "missing request_user_input tool: {tool_names:?}"
    );
    let browser_tool = catalog
        .tools
        .iter()
        .find(|tool| tool.name == "browser")
        .expect("browser tool is listed");
    let tool = serde_json::to_value(browser_tool).unwrap();
    assert_eq!(tool["name"], "browser");
    assert!(tool["inputSchema"]["properties"]["action"]["enum"].as_array().unwrap().contains(&json!("evaluate")));
    assert_eq!(tool["inputSchema"]["properties"]["code"]["maxLength"], 16384);
    assert_eq!(tool["inputSchema"]["properties"]["maxChars"]["maximum"], 20000);
    assert_eq!(tool["inputSchema"]["additionalProperties"], false);
    let opened_a = call(&a, "thread-A", json!({"action":"open","url":url})).await;
    let opened_b = call(&b, "thread-B", json!({"action":"open","url":url})).await;
    let aid = opened_a["tabId"].as_str().unwrap();
    let bid = opened_b["tabId"].as_str().unwrap();
    assert_ne!(aid, bid);
    assert_eq!(call(&a, "thread-A", json!({"action":"snapshot","tabId":aid,"code":"() => 1"})).await["error"]["code"], "invalid_arguments");
    let globals = value(evaluate(&a, "thread-A", aid,
        "() => ({process:typeof process, require:typeof require, desktop:typeof codexDesktop, ipc:typeof ipcRenderer, electron:typeof Electron, width:innerWidth})").await);
    for name in ["process", "require", "desktop", "ipc", "electron"] { assert_eq!(globals[name], "undefined"); }
    // Zero viewport is an honest observation, not an evaluate failure or fix.
    assert!(globals["width"].as_u64().is_some());
    assert_eq!(value(evaluate(&a, "thread-A", aid,
        "async () => { await Promise.resolve(); document.querySelector('h1').textContent='A private'; return document.querySelector('h1').textContent; }").await), "A private");
    assert_eq!(value(evaluate(&b, "thread-B", bid, "() => document.querySelector('h1').textContent").await), "Original");
    for tab in [bid, "app-renderer", "unknown"] {
        let rejected = evaluate(&a, "thread-A", tab, "() => { document.title='HACKED'; return 1; }").await;
        assert_eq!(rejected["error"]["code"], "tab_not_found");
    }
    for extra in [json!({"threadId":"thread-B"}), json!({"targetId":"app-renderer"})] {
        let mut args = json!({"action":"evaluate","tabId":aid,"code":"() => 1"});
        args.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        assert_eq!(call(&a, "thread-A", args).await["error"]["code"], "invalid_arguments");
    }
    for (code, expected) in [
        ("() => { throw new Error('controlled'); }", "script_error"),
        ("not a function", "script_error"), ("123", "invalid_code"),
        ("() => { const x={}; x.self=x; return x; }", "serialization_error"),
        ("() => 1n", "serialization_error"),
        ("() => (() => 1)", "serialization_error"),
        ("() => Symbol('x')", "serialization_error"),
    ] {
        assert_eq!(evaluate(&a, "thread-A", aid, code).await["error"]["code"], expected);
    }
    let undefined = evaluate(&a, "thread-A", aid, "() => undefined").await;
    assert_eq!(undefined["resultType"], "undefined");
    assert_eq!(undefined["resultText"], "undefined");
    let huge = call(&a, "thread-A", json!({"action":"evaluate","tabId":aid,"code":"() => 'x'.repeat(100000)","maxChars":100})).await;
    assert_eq!(huge["truncated"], true);
    assert_eq!(huge["resultText"].as_str().unwrap().len(), 100);
    let exception = call(&a, "thread-A", json!({"action":"evaluate","tabId":aid,"code":"() => {throw new Error('x'.repeat(100000));}","maxChars":100})).await;
    assert!(exception["error"]["message"].as_str().unwrap().len() <= 100);
    assert_eq!(call(&a, "thread-A", json!({"action":"evaluate","tabId":aid,"code":"x".repeat(16385)})).await["error"]["code"], "invalid_arguments");

    for code in ["() => { while(true) {} }", "async () => new Promise(() => {})"] {
        let started = Instant::now();
        let timed_out = evaluate(&a, "thread-A", aid, code).await;
        assert_eq!(timed_out["error"]["code"], "script_timeout", "{timed_out}");
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(value(evaluate(&b, "thread-B", bid, "() => document.querySelector('h1').textContent").await), "Original");
        assert!(call(&b, "thread-B", json!({"action":"snapshot","tabId":bid})).await.get("snapshotId").is_some());
        assert_eq!(value(evaluate(&a, "thread-A", aid, "() => 42").await), 42);
    }

    child.stdin.as_mut().unwrap().write_all(format!("debug {aid}\n").as_bytes()).await.unwrap();
    assert_eq!(line(&mut stdout).await["attached"], true);
    assert_eq!(evaluate(&a, "thread-A", aid, "() => 1").await["error"]["code"], "debugger_busy");
    child.stdin.as_mut().unwrap().write_all(b"geometry\n").await.unwrap();
    let geometry = line(&mut stdout).await;
    assert_eq!(geometry["remoteDebugging"], false);
    assert_eq!(geometry["appTitle"], "App renderer fixture");
    assert!(geometry["tabs"].as_array().unwrap().iter().any(|tab| tab["id"] == aid && tab["debuggerAttached"] == true));
    eprintln!("Controlled renderer IDs: {}", geometry["tabs"]);
    child.stdin.as_mut().unwrap().write_all(format!("undebug {aid}\n").as_bytes()).await.unwrap();
    assert_eq!(line(&mut stdout).await["attached"], false);

    // Explicit scoped cancellation over the same real HTTP MCP server.
    let http = reqwest::Client::new();
    let pending = http.post(endpoint).header("Accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc":"2.0","id":"cancel-eval","method":"tools/call","params":{
            "name":"browser","_meta":{"threadId":"thread-A"},"arguments":{
                "action":"evaluate","tabId":aid,"code":"async () => {console.log('R317_CANCEL_READY'); await new Promise(() => {});}"
            }}})).send();
    let cancel = async {
        assert_eq!(line(&mut stdout).await["barrier"], "R317_CANCEL_READY");
        assert_eq!(evaluate(&a2, "thread-A", aid, "() => 0").await["error"]["code"], "busy");
        http.post(endpoint).header("Accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc":"2.0","method":"notifications/cancelled","params":{
                "requestId":"cancel-eval","_meta":{"threadId":"thread-A"}}})).send().await.unwrap()
    };
    let (response, notification) = tokio::join!(pending, cancel);
    assert!(notification.status().is_success());
    let response = response.unwrap();
    assert!(response.status().is_success());
    assert_eq!(response.json::<Value>().await.unwrap()["result"]["structuredContent"]["error"]["code"], "cancelled");
    assert_eq!(value(evaluate(&b, "thread-B", bid, "() => 7").await), 7);
    assert_eq!(value(evaluate(&a, "thread-A", aid, "() => 8").await), 8);

    for (barrier, command, expected) in [
        ("R317_NAV_READY", "navigate", "navigation_changed"),
        ("R317_CLOSE_READY", "close", "tab_closed"),
    ] {
        let code = format!("async () => {{console.log('{barrier}'); await new Promise(() => {{}}); document.title='OLD CODE';}}");
        let pending = evaluate(&a, "thread-A", aid, &code);
        let change = async {
            assert_eq!(line(&mut stdout).await["barrier"], barrier);
            child.stdin.as_mut().unwrap().write_all(format!("{command} {aid}\n").as_bytes()).await.unwrap();
        };
        let (result, _) = tokio::join!(pending, change);
        assert_eq!(result["error"]["code"], expected);
        let changed = line(&mut stdout).await;
        assert_eq!(changed[if command == "navigate" { "navigated" } else { "closed" }], aid);
        if command == "navigate" {
            assert_eq!(value(evaluate(&a, "thread-A", aid, "() => document.title").await), "Evaluate fixture");
        } else {
            assert_eq!(changed["cleanup"]["destroyed"], true);
            // Measure cleanup after the real in-flight HTTP call has settled,
            // not merely when native destruction precedes its terminal result.
            child.stdin.as_mut().unwrap().write_all(b"cleanup\n").await.unwrap();
            let settled = line(&mut stdout).await;
            assert_eq!(settled["cleanup"]["destroyed"], true);
            assert_eq!(settled["cleanup"]["evaluateListeners"], 0);
            assert_eq!(settled["cleanup"]["ownershipListeners"], 0);
            assert_eq!(evaluate(&a, "thread-A", aid, "() => 1").await["error"]["code"], "tab_not_found");
        }
    }
    assert_eq!(value(evaluate(&b, "thread-B", bid, "() => document.title").await), "Evaluate fixture");
    child.stdin.as_mut().unwrap().write_all(b"geometry\n").await.unwrap();
    let geometry = line(&mut stdout).await;
    assert!(geometry["tabs"].as_array().unwrap().iter().all(|tab| tab["debuggerAttached"] == false));
    assert_eq!(geometry["appTitle"], "App renderer fixture");
    drop(child.stdin.take());
    let shutdown = line(&mut stdout).await;
    assert_eq!(shutdown["shutdown"], true);
    assert_eq!(shutdown["contentsDestroyed"], true);
    assert!(tokio::time::timeout(Duration::from_secs(5), child.wait()).await.unwrap().unwrap().success());
}

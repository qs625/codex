//! Real Core MCP HTTP transport against isolated Electron webContents.
//! Run with MORPHEUS_TEST_ELECTRON pointing at a development Electron binary.
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use std::time::Instant;

use config_types::OAuthCredentialsStoreMode;
use exec_server::Environment;
use rmcp_client::RmcpClient;
use futures::FutureExt;
use rmcp::model::{ClientCapabilities, Implementation, InitializeRequestParams, ProtocolVersion};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};

async fn line(lines: &mut Lines<BufReader<ChildStdout>>) -> Value {
    loop {
        let text = tokio::time::timeout(Duration::from_secs(15), lines.next_line())
            .await.unwrap().unwrap().expect("Electron fixture exited before response");
        if let Ok(value) = serde_json::from_str::<Value>(&text) {
            return value;
        }
    }
}

async fn client(url: &str) -> RmcpClient {
    let client = RmcpClient::new_streamable_http_client(
        "morpheus_browser", url, None, None, None, OAuthCredentialsStoreMode::File,
        Environment::default_for_tests().get_http_client(), None,
    ).await.unwrap();
    client.initialize(
        InitializeRequestParams {
            meta: None,
            capabilities: ClientCapabilities::default(),
            client_info: Implementation {
                name: "desktop-browser-regression".into(), version: "1".into(),
                title: None, description: None, icons: None, website_url: None,
            },
            protocol_version: ProtocolVersion::V_2025_06_18,
        },
        Some(Duration::from_secs(5)),
        Box::new(|_, _| async { anyhow::bail!("unexpected elicitation") }.boxed()),
        None,
        None,
    ).await.unwrap();
    client
}

async fn call(client: &RmcpClient, thread: &str, arguments: Value) -> rmcp::model::CallToolResult {
    // This is the exact metadata builder used by tool_call_execution in Core.
    let meta = mcp_types::with_mcp_tool_call_thread_id_meta(None, thread);
    let result = client.call_tool("browser".into(), Some(arguments), meta, Some(Duration::from_secs(5))).await.unwrap();
    let content = serde_json::to_value(&result.content).unwrap();
    let text = content[0]["text"].as_str().unwrap();
    let data = result.structured_content.as_ref().unwrap();
    if data["error"].is_object() { assert!(text.starts_with("### Error\n")); }
    if data.get("tabs").is_some() { assert!(text.contains("### Open tabs\n")); }
    if data.get("snapshotId").is_some() {
        assert!(text.contains("### Snapshot\n"));
        assert!(text.contains(&format!("Snapshot ID: {}", data["snapshotId"])));
        for item in data["elements"].as_array().unwrap() {
            assert!(text.contains(&format!("  ref: {}", item["ref"])));
        }
    }
    if data.get("observation") == Some(&json!("snapshot_required")) {
        assert!(text.contains("Previous snapshot refs are invalid"));
        assert!(!text.contains("### Snapshot\n"));
    }
    result
}

fn data(result: rmcp::model::CallToolResult) -> Value {
    assert_ne!(result.is_error, Some(true), "{result:?}");
    result.structured_content.unwrap()
}

fn element(snapshot: &Value, name: &str) -> String {
    snapshot["elements"].as_array().unwrap().iter()
        .find(|item| item["name"] == name && (item["role"] == "textbox" || item["role"] == "button"))
        .unwrap()["ref"].as_str().unwrap().to_owned()
}

async fn token_active(process: &mut Child, stdout: &mut Lines<BufReader<ChildStdout>>, url: &str) -> bool {
    process.stdin.as_mut().unwrap().write_all(format!("token {url}\n").as_bytes()).await.unwrap();
    line(stdout).await["active"].as_bool().unwrap()
}

#[tokio::test]
#[ignore = "requires a development Electron binary; never attaches to installed app"]
async fn real_backend_http_two_thread_browser_isolation() {
    let electron = std::env::var("MORPHEUS_TEST_ELECTRON").expect("set MORPHEUS_TEST_ELECTRON");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/root-worker-prototype/electron/browserMcp.fixture.cjs");
    let mut command = Command::new(electron);
    command.arg(fixture.canonicalize().unwrap());
    #[cfg(target_os = "macos")]
    command.args(["-ApplePersistenceIgnoreState", "YES"]);
    let mut process: Child = command
        .env_remove("ELECTRON_RUN_AS_NODE")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
        .kill_on_drop(true).spawn().unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap()).lines();
    let ready = line(&mut stdout).await;
    let endpoint = ready["endpoint"].as_str().unwrap();
    let url = ready["pageUrl"].as_str().unwrap();
    let host_before = ready["host"].clone();
    assert_eq!(host_before["selectedThread"], "telebot-selected");
    let a = client(endpoint).await;
    let b = client(endpoint).await;
    let a_parallel = client(endpoint).await;
    let catalog = a.list_tools(None, Some(Duration::from_secs(5))).await.unwrap();
    // The client publishes Browser and project-task tools from one server;
    // assert by name so tool order or extra tools never break this check.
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
    assert_eq!(data(call(&a, "thread-A", json!({"action":"list"})).await)["tabs"], json!([]));
    assert_eq!(call(&a, "thread-A", json!({"action":"close","tabId":"ui-tab"})).await.structured_content.unwrap()["error"]["code"], "tab_not_found");
    let (a_open, b_open) = tokio::join!(
        call(&a, "thread-A", json!({"action":"open","url":url})),
        call(&b, "thread-B", json!({"action":"open","url":url})),
    );
    let a_open = data(a_open);
    let b_open = data(b_open);
    let aid = a_open["tabId"].as_str().unwrap();
    let bid = b_open["tabId"].as_str().unwrap();
    assert_ne!(aid, bid);
    assert_eq!(a_open["url"], url);
    assert_eq!(a_open["title"], "MCP fixture");
    assert_eq!(a_open["reused"], false);
    assert_eq!(data(call(&a, "thread-A", json!({"action":"open","url":url})).await)["reused"], true);

    // Re-observe A; B's independent snapshot refs remain valid.
    let a_snapshot = data(call(&a, "thread-A", json!({"action":"snapshot","tabId":aid})).await);
    let b_fill = data(call(&b, "thread-B", json!({
        "action":"fill","tabId":bid,"snapshotId":b_open["snapshotId"],
        "ref":element(&b_open, "Name"),"text":"B private",
    })).await);
    let a_fill = data(call(&a, "thread-A", json!({
        "action":"fill","tabId":aid,"snapshotId":a_snapshot["snapshotId"],
        "ref":element(&a_snapshot, "Name"),"text":"A private",
    })).await);
    assert_eq!(a_fill["observation"], "snapshot_required");
    assert!(a_fill.get("snapshotId").is_none());
    assert_eq!(b_fill["observation"], "snapshot_required");
    assert_eq!(call(&a, "thread-A", json!({
        "action":"click","tabId":aid,"snapshotId":a_snapshot["snapshotId"],"ref":element(&a_snapshot,"Apply"),
    })).await.structured_content.unwrap()["error"]["code"], "stale_reference");
    let a_fill = data(call(&a, "thread-A", json!({"action":"snapshot","tabId":aid})).await);
    let b_fill = data(call(&b, "thread-B", json!({"action":"snapshot","tabId":bid})).await);
    for action in ["snapshot", "navigate", "click", "fill", "press", "scroll", "screenshot", "close"] {
        let mut args = json!({"action":action,"tabId":bid});
        match action {
            "navigate" => { args["url"] = json!(url); }
            "click" | "fill" | "press" => {
                args["snapshotId"] = b_fill["snapshotId"].clone();
                args["ref"] = json!(element(&b_fill, "Apply"));
                if action == "fill" { args["text"] = json!("bad"); }
                if action == "press" { args["key"] = json!("Enter"); }
            }
            "scroll" => { args["direction"] = json!("down"); }
            _ => {}
        }
        let rejected = call(&a, "thread-A", args).await;
        assert_eq!(rejected.is_error, Some(true));
        assert_eq!(rejected.structured_content.unwrap()["error"]["code"], "tab_not_found");
    }
    let stale = call(&a, "thread-A", json!({
        "action":"click","tabId":aid,"snapshotId":b_fill["snapshotId"],"ref":element(&b_fill, "Apply"),
    })).await;
    assert_eq!(stale.structured_content.unwrap()["error"]["code"], "stale_reference");
    let (a_clicked, b_clicked) = tokio::join!(
        call(&a, "thread-A", json!({"action":"click","tabId":aid,"snapshotId":a_fill["snapshotId"],"ref":element(&a_fill,"Apply")})),
        call(&b, "thread-B", json!({"action":"click","tabId":bid,"snapshotId":b_fill["snapshotId"],"ref":element(&b_fill,"Apply")})),
    );
    assert!(data(a_clicked)["text"].as_str().unwrap().contains("A private"));
    assert!(data(b_clicked)["text"].as_str().unwrap().contains("B private"));
    let fresh = data(call(&b, "thread-B", json!({"action":"snapshot","tabId":bid})).await);
    for (name, expected) in [("Disabled", "element_disabled"), ("Covered", "element_obscured")] {
        let result = call(&b, "thread-B", json!({"action":"click","tabId":bid,"snapshotId":fresh["snapshotId"],"ref":element(&fresh,name)})).await;
        assert_eq!(result.structured_content.unwrap()["error"]["code"], expected);
    }
    process.stdin.as_mut().unwrap().write_all(format!("debug {bid}\n").as_bytes()).await.unwrap();
    assert_eq!(line(&mut stdout).await["debug"], "debug");
    let debugger_busy = call(&b, "thread-B", json!({
        "action":"press","tabId":bid,"snapshotId":fresh["snapshotId"],"ref":element(&fresh,"Name"),"key":"Enter",
    })).await;
    assert_eq!(debugger_busy.structured_content.unwrap()["error"]["code"], "debugger_busy");
    process.stdin.as_mut().unwrap().write_all(format!("undebug {bid}\n").as_bytes()).await.unwrap();
    assert_eq!(line(&mut stdout).await["debug"], "undebug");
    let entered = data(call(&b, "thread-B", json!({
        "action":"press","tabId":bid,"snapshotId":fresh["snapshotId"],"ref":element(&fresh,"Name"),"key":"Enter",
    })).await);
    assert!(entered["text"].as_str().unwrap().contains("Enter: B private"));
    let tabbed = data(call(&b, "thread-B", json!({
        "action":"press","tabId":bid,"snapshotId":entered["snapshotId"],"ref":element(&entered,"Name"),"key":"Tab",
    })).await);
    assert_eq!(tabbed["performed"], true);
    assert_eq!(tabbed["focusedRef"], element(&tabbed, "Apply"));
    let scrolled = data(call(&b, "thread-B", json!({"action":"scroll","tabId":bid,"direction":"down","pixels":500})).await);
    assert!(scrolled["scrollY"].as_f64().unwrap() > 0.0);
    let bounded = data(call(&b, "thread-B", json!({"action":"snapshot","tabId":bid,"query":"Enter","depth":2,"maxChars":100})).await);
    assert_eq!(bounded["truncated"], true);
    assert!(bounded["text"].as_str().unwrap().len() <= 100);
    let image = call(&b, "thread-B", json!({"action":"screenshot","tabId":bid})).await;
    assert_ne!(image.is_error, Some(true));
    assert!(serde_json::to_value(image.content).unwrap().as_array().unwrap().iter().any(|item| item["type"] == "image"));
    data(call(&a, "thread-A", json!({"action":"navigate","tabId":aid,"url":format!("{url}?new")})).await);
    let stale = call(&a, "thread-A", json!({"action":"click","tabId":aid,"snapshotId":a_fill["snapshotId"],"ref":element(&a_fill,"Apply")})).await;
    assert_eq!(stale.structured_content.unwrap()["error"]["code"], "stale_reference");
    let started = Instant::now();
    let short_timeout = a.call_tool("browser".into(),
        Some(json!({"action":"open","url":format!("{url}slow")})),
        mcp_types::with_mcp_tool_call_thread_id_meta(None, "thread-A"),
        Some(Duration::from_millis(100))).await;
    assert!(short_timeout.is_err());
    assert_eq!(line(&mut stdout).await["started"], "slow");
    let busy = call(&a, "thread-A", json!({"action":"snapshot","tabId":aid})).await;
    if busy.is_error == Some(true) {
        assert_eq!(busy.structured_content.unwrap()["error"]["code"], "busy");
    } else {
        assert_eq!(data(busy)["tabId"], aid);
    }
    // B remains operable while A's real load is pending.
    data(call(&b, "thread-B", json!({"action":"snapshot","tabId":bid})).await);
    let stopped = line(&mut stdout).await;
    assert_eq!(stopped["aborted"], "open");
    eprintln!("short client timeout to actual navigation stop: {:?}", started.elapsed());
    assert!(started.elapsed() < Duration::from_secs(3));
    // The fixture's real navigation is stopped and rolled back on disconnect
    // or its 1000ms server deadline, not presumed stopped at the client timeout.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(data(call(&a, "thread-A", json!({"action":"list"})).await)["tabs"].as_array().unwrap().len(), 1);
    // The HTTP transport serializes a client's POSTs. Use another real Core
    // connection carrying the same thread identity to exercise server busy.
    let slow = call(&a, "thread-A", json!({"action":"open","url":format!("{url}slow")}));
    let concurrent = async {
        assert_eq!(line(&mut stdout).await["started"], "slow");
        let (same_thread, other_thread) = tokio::join!(
            call(&a_parallel, "thread-A", json!({"action":"snapshot","tabId":aid})),
            call(&b, "thread-B", json!({"action":"snapshot","tabId":bid})),
        );
        assert_eq!(data(other_thread)["tabId"], bid);
        same_thread
    };
    let (timed_out, busy) = tokio::join!(slow, concurrent);
    assert_eq!(busy.structured_content.unwrap()["error"]["code"], "busy");
    assert_eq!(timed_out.structured_content.unwrap()["error"]["code"], "timeout");
    assert_eq!(line(&mut stdout).await["aborted"], "open");
    tokio::time::sleep(Duration::from_millis(100)).await;
    let closed = data(call(&a, "thread-A", json!({"action":"close","tabId":aid})).await);
    assert_eq!(closed["closed"], true);
    assert_eq!(call(&a, "thread-A", json!({"action":"snapshot","tabId":aid})).await.structured_content.unwrap()["error"]["code"], "tab_not_found");
    assert_eq!(data(call(&b, "thread-B", json!({"action":"list"})).await)["tabs"].as_array().unwrap().len(), 1);
    // The user's UI close path uses the same real tab lifecycle, without MCP close.
    let ui_tab = data(call(&a, "thread-A", json!({"action":"open","url":format!("{url}?ui-close")})).await);
    let old_id = ui_tab["tabId"].as_str().unwrap();
    let other = data(call(&b, "thread-B", json!({"action":"snapshot","tabId":bid})).await);
    process.stdin.as_mut().unwrap().write_all(format!("close {old_id}\n").as_bytes()).await.unwrap();
    let ui_closed = line(&mut stdout).await;
    assert_eq!(ui_closed["cleanup"]["destroyed"], true);
    assert_eq!(ui_closed["cleanup"]["evaluateListeners"], 0);
    assert_eq!(ui_closed["cleanup"]["ownershipListeners"], 0);
    for action in ["snapshot", "click", "fill", "evaluate", "navigate", "screenshot", "close"] {
        let mut args = json!({"action":action,"tabId":old_id});
        match action {
            "click" | "fill" => {
                args["snapshotId"] = ui_tab["snapshotId"].clone();
                args["ref"] = json!(element(&ui_tab, "Name"));
                if action == "fill" { args["text"] = json!("stale"); }
            }
            "evaluate" => { args["code"] = json!("() => 1"); }
            "navigate" => { args["url"] = json!(url); }
            _ => {}
        }
        assert_eq!(call(&a, "thread-A", args).await.structured_content.unwrap()["error"]["code"], "tab_not_found");
    }
    // Other tab's existing refs survive; same URL creates a distinct identity.
    assert_eq!(data(call(&b, "thread-B", json!({
        "action":"click","tabId":bid,"snapshotId":other["snapshotId"],"ref":element(&other,"Apply"),
    })).await)["performed"], true);
    let replacement = data(call(&a, "thread-A", json!({"action":"open","url":format!("{url}?ui-close")})).await);
    assert_ne!(replacement["tabId"], old_id);
    assert_eq!(call(&a, "thread-A", json!({
        "action":"click","tabId":replacement["tabId"],"snapshotId":ui_tab["snapshotId"],"ref":element(&ui_tab,"Name"),
    })).await.structured_content.unwrap()["error"]["code"], "stale_reference");
    // Explicit local inputs share the production controller and preview registry,
    // never a temporary HTTP server for local HTML/assets.
    let local_a = data(call(&a, "thread-A", json!({"action":"open","url":ready["localPath"]})).await);
    let local_b = data(call(&b, "thread-B", json!({"action":"open","url":ready["localUrl"]})).await);
    let la = local_a["tabId"].as_str().unwrap();
    let lb = local_b["tabId"].as_str().unwrap();
    let first_url = local_a["url"].as_str().unwrap();
    let other_url = local_b["url"].as_str().unwrap();
    assert_ne!(first_url, other_url);
    assert_eq!(local_a["title"], "Local HTML");
    assert!(local_a["text"].as_str().unwrap().contains("本地 Preview"));
    assert_eq!(data(call(&a, "thread-A", json!({"action":"open","url":ready["localUrl"]})).await)["tabId"], la);
    data(call(&a, "thread-A", json!({
        "action":"evaluate","tabId":la,"code":"() => { history.replaceState(null, '', '?mode=2#two'); return null; }",
    })).await);
    assert!(token_active(&mut process, &mut stdout, first_url).await);
    let original_again = data(call(&a, "thread-A", json!({"action":"open","url":ready["localUrl"]})).await);
    assert_ne!(original_again["tabId"], la);
    assert_eq!(original_again["reused"], false);
    data(call(&a, "thread-A", json!({"action":"close","tabId":original_again["tabId"]})).await);
    let local_dom = data(call(&a, "thread-A", json!({
        "action":"evaluate","tabId":la,
        "code":"() => ({color:getComputedStyle(document.querySelector('h1')).color,width:document.querySelector('img').naturalWidth,node:typeof process})",
    })).await);
    let dom: Value = serde_json::from_str(local_dom["resultText"].as_str().unwrap()).unwrap();
    assert_eq!(dom["color"], "rgb(12, 34, 56)");
    assert_eq!(dom["width"], 3);
    assert_eq!(dom["node"], "undefined");
    assert_eq!(call(&a, "thread-A", json!({"action":"evaluate","tabId":lb,"code":"() => 1"})).await.structured_content.unwrap()["error"]["code"], "tab_not_found");
    for (target, expected) in [
        (format!("{}/missing.html", ready["localRoot"].as_str().unwrap()), "local_file_not_found"),
        (ready["localRoot"].as_str().unwrap().to_owned(), "local_file_not_file"),
        (ready["unsupportedPath"].as_str().unwrap().to_owned(), "unsupported_local_file"),
    ] {
        assert_eq!(call(&a, "thread-A", json!({"action":"navigate","tabId":la,"url":target})).await.structured_content.unwrap()["error"]["code"], expected);
        assert!(token_active(&mut process, &mut stdout, first_url).await);
    }
    let second = data(call(&a, "thread-A", json!({"action":"navigate","tabId":la,"url":ready["secondPath"]})).await);
    assert_eq!(second["title"], "Second HTML");
    assert!(!token_active(&mut process, &mut stdout, first_url).await);
    let second_url = second["url"].as_str().unwrap();
    data(call(&a, "thread-A", json!({"action":"navigate","tabId":la,"url":url})).await);
    assert!(!token_active(&mut process, &mut stdout, second_url).await);
    // Remote content cannot acquire file access or borrow the other tab's token.
    for target in [ready["localUrl"].as_str().unwrap(), other_url] {
        let code = format!("() => {{ location.href = {}; return null; }}", serde_json::to_string(target).unwrap());
        let _ = call(&a, "thread-A", json!({"action":"evaluate","tabId":la,"code":code})).await;
        assert_eq!(data(call(&a, "thread-A", json!({"action":"snapshot","tabId":la})).await)["title"], "MCP fixture");
    }
    let reopened = data(call(&a, "thread-A", json!({"action":"navigate","tabId":la,"url":ready["localUrl"]})).await);
    process.stdin.as_mut().unwrap().write_all(format!("close {la}\n").as_bytes()).await.unwrap();
    assert_eq!(line(&mut stdout).await["cleanup"]["destroyed"], true);
    assert!(!token_active(&mut process, &mut stdout, reopened["url"].as_str().unwrap()).await);
    assert!(token_active(&mut process, &mut stdout, other_url).await);
    assert_eq!(call(&a, "thread-A", json!({"action":"snapshot","tabId":la})).await.structured_content.unwrap()["error"]["code"], "tab_not_found");
    assert_eq!(data(call(&b, "thread-B", json!({"action":"snapshot","tabId":lb})).await)["title"], "Local HTML");
    data(call(&b, "thread-B", json!({"action":"close","tabId":lb})).await);
    assert!(!token_active(&mut process, &mut stdout, other_url).await);
    process.stdin.as_mut().unwrap().write_all(b"restart\n").await.unwrap();
    let restarted = line(&mut stdout).await;
    let c = client(restarted["endpoint"].as_str().unwrap()).await;
    assert_eq!(data(call(&c, "thread-B", json!({"action":"list"})).await)["tabs"].as_array().unwrap().len(), 1);
    process.stdin.as_mut().unwrap().write_all(b"host\n").await.unwrap();
    assert_eq!(line(&mut stdout).await["host"], host_before);
    drop(process.stdin.take());
    assert!(tokio::time::timeout(Duration::from_secs(10), process.wait()).await.unwrap().unwrap().success());
}

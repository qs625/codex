//! Real Core MCP HTTP transport against isolated Electron webContents.
//! Run with MORPHEUS_TEST_ELECTRON pointing at a development Electron binary.
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;
use std::time::Instant;

use codex_config_types::OAuthCredentialsStoreMode;
use codex_exec_server::Environment;
use codex_rmcp_client::RmcpClient;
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
    ).await.unwrap();
    client
}

async fn call(client: &RmcpClient, thread: &str, arguments: Value) -> rmcp::model::CallToolResult {
    // This is the exact metadata builder used by tool_call_execution in Core.
    let meta = mcp_types::with_mcp_tool_call_thread_id_meta(None, thread);
    client.call_tool("browser".into(), Some(arguments), meta, Some(Duration::from_secs(5))).await.unwrap()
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

#[tokio::test]
#[ignore = "requires a development Electron binary; never attaches to installed app"]
async fn real_backend_http_two_thread_browser_isolation() {
    let electron = std::env::var("MORPHEUS_TEST_ELECTRON").expect("set MORPHEUS_TEST_ELECTRON");
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/root-worker-prototype/electron/browserMcp.fixture.cjs");
    let mut process: Child = Command::new(electron).arg(fixture)
        .env_remove("ELECTRON_RUN_AS_NODE")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit())
        .kill_on_drop(true).spawn().unwrap();
    let mut stdout = BufReader::new(process.stdout.take().unwrap()).lines();
    let ready = line(&mut stdout).await;
    let endpoint = ready["endpoint"].as_str().unwrap();
    let url = ready["pageUrl"].as_str().unwrap();
    let a = client(endpoint).await;
    let b = client(endpoint).await;
    let a_parallel = client(endpoint).await;
    let catalog = a.list_tools(None, Some(Duration::from_secs(5))).await.unwrap();
    assert_eq!(catalog.tools.len(), 1);
    assert_eq!(catalog.tools[0].name, "browser");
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
    process.stdin.as_mut().unwrap().write_all(b"restart\n").await.unwrap();
    let restarted = line(&mut stdout).await;
    let c = client(restarted["endpoint"].as_str().unwrap()).await;
    assert_eq!(data(call(&c, "thread-B", json!({"action":"list"})).await)["tabs"].as_array().unwrap().len(), 1);
    drop(process.stdin.take());
    assert!(tokio::time::timeout(Duration::from_secs(10), process.wait()).await.unwrap().unwrap().success());
}

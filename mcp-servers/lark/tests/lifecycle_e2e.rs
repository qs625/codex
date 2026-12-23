//! Process-level checks for the HTTP listener safety guard and graceful
//! shutdown wiring in `morpheus-lark-mcp`.

use std::process::Stdio;
use std::time::Duration;

use tokio::io::AsyncBufReadExt;
use tokio::io::BufReader;
use tokio::process::Command;

const BIN: &str = env!("CARGO_BIN_EXE_morpheus-lark-mcp");

fn temp_home(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "lark-lifecycle-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default()
    ));
    if let Err(err) = std::fs::create_dir_all(&dir) {
        panic!("create temp home {}: {err}", dir.display());
    }
    dir
}

#[tokio::test]
async fn http_server_refuses_non_loopback_listen_address() {
    let home = temp_home("reject");
    let output = tokio::time::timeout(
        Duration::from_secs(15),
        Command::new(BIN)
            .args(["--listen", "0.0.0.0:0"])
            .env("LARK_MCP_HOME", &home)
            .env_remove("LARK_MCP_STDIO")
            .env_remove("LARK_MCP_LISTEN")
            .stdin(Stdio::null())
            .output(),
    )
    .await
    .expect("binary exits promptly on a rejected address")
    .expect("spawn binary");

    assert!(!output.status.success(), "non-loopback bind must fail");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("non-loopback"),
        "expected non-loopback rejection in stderr, got: {stderr}"
    );
    let _ = std::fs::remove_dir_all(&home);
}

#[cfg(unix)]
#[tokio::test]
async fn sigterm_cancels_http_server_and_exits_cleanly() {
    let home = temp_home("sigterm");
    let mut child = Command::new(BIN)
        .args(["--listen", "127.0.0.1:0"])
        .env("LARK_MCP_HOME", &home)
        .env("RUST_LOG", "info")
        .env_remove("LARK_MCP_STDIO")
        .env_remove("LARK_MCP_LISTEN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .expect("spawn binary");
    let pid = child.id().expect("child pid");
    let stderr = child.stderr.take().expect("child stderr");
    let mut reader = BufReader::new(stderr).lines();

    let mut lines = Vec::new();
    let ready = tokio::time::timeout(Duration::from_secs(15), async {
        while let Ok(Some(line)) = reader.next_line().await {
            let listening = line.contains("lark MCP HTTP service listening");
            lines.push(line);
            if listening {
                return true;
            }
        }
        false
    })
    .await
    .expect("server reports listening before timeout");
    assert!(ready, "server did not report listening; stderr: {lines:?}");

    let kill = std::process::Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .status()
        .expect("send SIGTERM");
    assert!(kill.success(), "kill -TERM failed");

    let status = tokio::time::timeout(Duration::from_secs(15), child.wait())
        .await
        .expect("server exits after SIGTERM")
        .expect("wait child");
    while let Ok(Some(line)) = reader.next_line().await {
        lines.push(line);
    }
    assert!(status.success(), "clean shutdown must exit 0: {status:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.contains("received shutdown signal")),
        "expected graceful shutdown log, got: {lines:?}"
    );
    let _ = std::fs::remove_dir_all(&home);
}

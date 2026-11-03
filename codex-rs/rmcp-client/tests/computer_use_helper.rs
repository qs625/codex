#![cfg(target_os = "macos")]

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use codex_config_types::Constrained;
use codex_config_types::McpServerConfig;
use codex_config_types::McpServerTransportConfig;
use codex_config_types::OAuthCredentialsStoreMode;
use codex_rmcp_client::ElicitationAction;
use codex_rmcp_client::ElicitationResponse;
use codex_rmcp_client::LocalStdioServerLauncher;
use codex_rmcp_client::RmcpClient;
use futures::FutureExt as _;
use mcp_types::McpClientElicitationSupport;
use mcp_types::McpConfig;
use mcp_types::RuntimeMcpRegistrations;
use mcp_types::effective_mcp_servers;
use plugin_service_api::PluginCapabilitySummary;
use protocol::protocol::AskForApproval;
use rmcp::model::ClientCapabilities;
use rmcp::model::ElicitationCapability;
use rmcp::model::FormElicitationCapability;
use rmcp::model::Implementation;
use rmcp::model::InitializeRequestParams;
use rmcp::model::ProtocolVersion;
use serde_json::json;
use serial_test::serial;
use tempfile::TempDir;

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

struct PackagedHelper {
    env: HashMap<OsString, OsString>,
    executable: PathBuf,
    stable_app_path: PathBuf,
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("rmcp-client crate should have codex-rs parent")
        .parent()
        .expect("codex-rs should have repository parent")
        .to_path_buf()
}

fn init_params() -> InitializeRequestParams {
    InitializeRequestParams {
        meta: None,
        capabilities: ClientCapabilities {
            experimental: None,
            extensions: None,
            roots: None,
            sampling: None,
            elicitation: Some(ElicitationCapability {
                form: Some(FormElicitationCapability {
                    schema_validation: None,
                }),
                url: None,
            }),
            tasks: None,
        },
        client_info: Implementation {
            name: "codex-computer-use-helper-test".into(),
            version: "0.0.0-test".into(),
            title: Some("Codex Computer Use helper test".into()),
            description: None,
            icons: None,
            website_url: None,
        },
        protocol_version: ProtocolVersion::V_2025_06_18,
    }
}

fn packaged_helper(
    root: &TempDir,
    repo_root: &std::path::Path,
) -> anyhow::Result<PackagedHelper> {
    #[cfg(unix)]
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))?;
    let helper_bundle = root.path().join("Root Worker Computer Use.app");
    let executable_dir = helper_bundle.join("Contents").join("MacOS");
    let contents_dir = helper_bundle.join("Contents");
    let helper_executable = executable_dir.join("Root Worker Computer Use");
    std::fs::create_dir_all(&executable_dir)?;
    std::fs::write(
        contents_dir.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key>
  <string>com.openai.root-worker-prototype.computer-use.dev</string>
  <key>CFBundleExecutable</key>
  <string>Root Worker Computer Use</string>
</dict>
</plist>
"#,
    )?;
    let source = repo_root
        .join("apps/root-worker-prototype/electron/computerUseMacNative.swift");
    let status = std::process::Command::new("swiftc")
        .arg(source)
        .args([
            "-O",
            "-framework",
            "AppKit",
            "-framework",
            "ApplicationServices",
            "-framework",
            "ScreenCaptureKit",
            "-framework",
            "Security",
            "-o",
        ])
        .arg(&helper_executable)
        .status()?;
    anyhow::ensure!(status.success(), "Swift Computer Use helper build failed");
    #[cfg(unix)]
    {
        std::fs::set_permissions(&helper_executable, std::fs::Permissions::from_mode(0o755))?;
    }
    let status = std::process::Command::new("codesign")
        .args([
            "--force",
            "--sign",
            "-",
            "--identifier",
            "com.openai.root-worker-prototype.computer-use.dev",
        ])
        .arg(&helper_bundle)
        .status()?;
    anyhow::ensure!(
        status.success(),
        "Swift Computer Use helper bundle signing failed"
    );
    let status = std::process::Command::new("codesign")
        .args([
            "--verify",
            "--deep",
            "--strict",
            "--test-requirement",
            r#"=identifier "com.openai.root-worker-prototype.computer-use.dev""#,
        ])
        .arg(&helper_bundle)
        .status()?;
    anyhow::ensure!(
        status.success(),
        "Swift Computer Use helper bundle verification failed"
    );

    let mut env = HashMap::new();
    if let Some(path) = std::env::var_os("PATH") {
        env.insert(OsString::from("PATH"), path);
    }
    env.insert(
        OsString::from("MORPHEUS_COMPUTER_USE_HELPER_MODE"),
        OsString::from("packaged-helper-app"),
    );
    env.insert(
        OsString::from("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_ID"),
        OsString::from("com.openai.root-worker-prototype.computer-use.dev"),
    );
    env.insert(
        OsString::from("MORPHEUS_COMPUTER_USE_HELPER_BUNDLE_PATH"),
        helper_bundle.clone().into_os_string(),
    );
    env.insert(
        OsString::from("MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE"),
        helper_executable.clone().into_os_string(),
    );
    env.insert(
        OsString::from("MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH"),
        helper_bundle.clone().into_os_string(),
    );
    Ok(PackagedHelper {
        env,
        executable: helper_executable,
        stable_app_path: helper_bundle,
    })
}

struct EnvVarGuard {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvVarGuard {
    fn set(key: &'static str, value: &std::ffi::OsStr) -> Self {
        let previous = std::env::var_os(key);
        unsafe {
            std::env::set_var(key, value);
        }
        Self { key, previous }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        unsafe {
            match &self.previous {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }
}

fn computer_use_config_missing_overlay_env() -> McpConfig {
    let mut configured_mcp_servers = HashMap::new();
    configured_mcp_servers.insert(
        "computer_use".to_string(),
        McpServerConfig {
            transport: McpServerTransportConfig::Stdio {
                command: "sh".to_string(),
                args: vec![
                    "-c".to_string(),
                    r#"exec "$MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE" mcp-server"#.to_string(),
                ],
                env: None,
                env_vars: vec![
                    "MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE".into(),
                    "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH".into(),
                ],
                cwd: None,
            },
            experimental_environment: None,
            enabled: true,
            required: false,
            supports_parallel_tool_calls: false,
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
        },
    );
    McpConfig {
        chatgpt_base_url: "https://chatgpt.com".to_string(),
        apps_mcp_path_override: None,
        codex_home: PathBuf::from("/tmp/morpheus-rmcp-test"),
        mcp_oauth_credentials_store_mode: OAuthCredentialsStoreMode::default(),
        mcp_oauth_callback_port: None,
        mcp_oauth_callback_url: None,
        skill_mcp_dependency_install_enabled: true,
        approval_policy: Constrained::allow_any(AskForApproval::OnFailure),
        codex_linux_sandbox_exe: None,
        use_legacy_landlock: false,
        apps_enabled: false,
        client_elicitation_support: McpClientElicitationSupport::Disabled,
        configured_mcp_servers,
        runtime_mcp_registrations: RuntimeMcpRegistrations::default(),
        plugin_capability_summaries: Vec::<PluginCapabilitySummary>::new(),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn rmcp_client_can_list_and_call_computer_use_helper() -> anyhow::Result<()> {
    let repo_root = repo_root();
    let helper_env = tempfile::tempdir()?;
    let helper = packaged_helper(&helper_env, &repo_root)?;
    let client = RmcpClient::new_stdio_client(
        helper.executable.clone().into_os_string(),
        vec![OsString::from("mcp-server")],
        Some(helper.env),
        &[],
        Some(repo_root.clone()),
        Arc::new(LocalStdioServerLauncher::new(repo_root)),
    )
    .await?;

    client
        .initialize(
            init_params(),
            Some(Duration::from_secs(5)),
            Box::new(|_, _| {
                async {
                    Ok(ElicitationResponse {
                        action: ElicitationAction::Accept,
                        content: Some(json!({})),
                        meta: None,
                    })
                }
                .boxed()
            }),
        )
        .await?;

    let tools = client
        .list_tools(/*params*/ None, Some(Duration::from_secs(5)))
        .await?;
    assert_eq!(tools.tools.len(), 5);
    assert_eq!(
        tools
            .tools
            .iter()
            .map(|tool| tool.name.as_ref())
            .collect::<Vec<_>>(),
        [
            "computer.inventory",
            "computer.observe",
            "computer.start",
            "computer.act",
            "computer.stop",
        ]
    );
    let inventory = tools
        .tools
        .iter()
        .find(|tool| tool.name == "computer.inventory")
        .expect("computer.inventory should be exposed");
    let inventory_schema = serde_json::to_value(&inventory.input_schema)?;
    assert_eq!(
        inventory_schema["properties"]["windowId"]["type"],
        json!("integer")
    );
    let act = tools
        .tools
        .iter()
        .find(|tool| tool.name == "computer.act")
        .expect("computer.act should be exposed");
    let act_schema = serde_json::to_value(&act.input_schema)?;
    assert_eq!(act_schema["required"], json!(["scopeRef"]));
    assert_eq!(act_schema["properties"]["scopeRef"]["type"], json!("string"));
    assert!(act_schema["properties"].get("targetRef").is_none());
    assert!(act_schema["properties"].get("observationId").is_none());
    assert!(act_schema.get("oneOf").is_none());
    assert_eq!(act_schema["properties"]["actions"]["minItems"], json!(1));
    assert_eq!(act_schema["properties"]["actions"]["maxItems"], json!(16));
    let act_annotations = act
        .annotations
        .as_ref()
        .expect("computer.act should carry host approval annotations");
    assert_eq!(act_annotations.destructive_hint, Some(true));
    assert_eq!(act_annotations.open_world_hint, Some(true));
    assert_eq!(act_annotations.read_only_hint, Some(false));

    let result = client
        .call_tool(
            "computer.inventory".to_string(),
            Some(json!({})),
            None,
            Some(Duration::from_secs(5)),
        )
        .await?;
    let structured = result
        .structured_content
        .expect("inventory should return structured content");
    assert_eq!(structured["ok"], json!(true));
    assert_eq!(
        structured["inventory"]["targetCapabilityTtlMs"],
        json!(60_000)
    );
    assert!(structured["inventory"]["apps"].is_array());
    assert!(structured["inventory"]["accessibilityTrusted"].is_boolean());
    assert!(structured["inventory"]["screenRecordingGranted"].is_boolean());

    client.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
#[serial(computer_use_helper_executable_env)]
async fn rmcp_client_can_launch_computer_use_helper_through_env_vars_allowlist()
-> anyhow::Result<()> {
    let repo_root = repo_root();
    let helper_env = tempfile::tempdir()?;
    let helper = packaged_helper(&helper_env, &repo_root)?;
    let _guard = EnvVarGuard::set(
        "MORPHEUS_COMPUTER_USE_HELPER_EXECUTABLE",
        helper.executable.as_os_str(),
    );
    let _stable_guard = EnvVarGuard::set(
        "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
        helper.stable_app_path.as_os_str(),
    );
    let _overlay_guard = EnvVarGuard::set(
        "MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH",
        helper_env.path().join("overlay.sock").as_os_str(),
    );
    let effective = effective_mcp_servers(&computer_use_config_missing_overlay_env(), None);
    let computer_use = effective
        .get("computer_use")
        .expect("computer_use server should be present")
        .configured_config()
        .expect("computer_use server should retain configured launch");
    let McpServerTransportConfig::Stdio {
        command,
        args,
        env_vars,
        cwd,
        ..
    } = &computer_use.transport
    else {
        panic!("computer_use should use stdio transport");
    };
    let client = RmcpClient::new_stdio_client(
        OsString::from(command.as_str()),
        args.iter()
            .map(|arg| OsString::from(arg.as_str()))
            .collect(),
        /*env*/ None,
        env_vars,
        cwd.clone().or_else(|| Some(repo_root.clone())),
        Arc::new(LocalStdioServerLauncher::new(repo_root)),
    )
    .await?;

    client
        .initialize(
            init_params(),
            Some(Duration::from_secs(5)),
            Box::new(|_, _| {
                async {
                    Ok(ElicitationResponse {
                        action: ElicitationAction::Accept,
                        content: Some(json!({})),
                        meta: None,
                    })
                }
                .boxed()
            }),
        )
        .await?;

    assert_eq!(
        client
            .list_tools(/*params*/ None, Some(Duration::from_secs(5)))
            .await?
            .tools
            .len(),
        5
    );

    let result = client
        .call_tool(
            "computer.inventory".to_string(),
            Some(json!({})),
            None,
            Some(Duration::from_secs(5)),
        )
        .await?;
    let structured = result
        .structured_content
        .expect("inventory should return structured content");
    assert_eq!(
        structured["inventory"]["targetCapabilityTtlMs"],
        json!(60_000)
    );
    assert!(structured["inventory"]["apps"].is_array());
    assert!(structured["permissions"]["accessibilityTrusted"].is_boolean());

    client.shutdown().await;
    Ok(())
}

use anyhow::Result;
use app_server_protocol::AppConfig;
use app_server_protocol::AppToolApproval;
use app_server_protocol::AppsConfig;
use app_server_protocol::AskForApproval;
use app_server_protocol::ConfigBatchWriteParams;
use app_server_protocol::ConfigEdit;
use app_server_protocol::ConfigLayerSource;
use app_server_protocol::ConfigReadParams;
use app_server_protocol::ConfigReadResponse;
use app_server_protocol::ConfigValueWriteParams;
use app_server_protocol::ConfigWriteResponse;
use app_server_protocol::ForcedChatgptWorkspaceIds;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::MergeStrategy;
use app_server_protocol::RequestId;
use app_server_protocol::SandboxMode;
use app_server_protocol::ToolsV2;
use app_server_protocol::WriteStatus;
use app_test_support::McpProcess;
use app_test_support::test_path_buf_with_windows;
use app_test_support::test_tmp_path_buf;
use app_test_support::to_response;
use utils_absolute_path::AbsolutePathBuf;
use pretty_assertions::assert_eq;
use protocol::config_types::TrustLevel;
use protocol::config_types::WebSearchContextSize;
use protocol::config_types::WebSearchLocation;
use protocol::config_types::WebSearchToolConfig;
use protocol::openai_models::ReasoningEffort;
use serde::de::DeserializeOwned;
use serde_json::json;
use tempfile::TempDir;
use thread_service::config::set_project_trust_level;
use tokio::time::timeout;

use super::test_helpers::init_mcp;

// CI can spend tens of seconds starting app-server subprocesses or
// processing config RPCs under load.
const DEFAULT_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

fn write_config(codex_home: &TempDir, contents: &str) -> Result<()> {
    Ok(std::fs::write(
        codex_home.path().join("config.toml"),
        contents,
    )?)
}

async fn read_response<T>(mcp: &mut McpProcess, request_id: i64) -> Result<T>
where
    T: DeserializeOwned,
{
    let resp: JSONRPCResponse = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_response_message(RequestId::Integer(request_id)),
    )
    .await??;
    to_response(resp)
}

async fn read_config(
    mcp: &mut McpProcess,
    include_layers: bool,
    cwd: Option<String>,
) -> Result<ConfigReadResponse> {
    let request_id = mcp
        .send_config_read_request(ConfigReadParams {
            include_layers,
            cwd,
        })
        .await?;
    read_response(mcp, request_id).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(unix)]
async fn config_workspace_uses_native_thread_context_and_keeps_original_target() -> Result<()> {
    use app_server_protocol::{
        ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceScope,
        ConfigWorkspaceWriteParams, ThreadStartParams, ThreadStartResponse,
    };
    let home = TempDir::new()?;
    write_config(&home, "model='gpt-user'\n")?;
    let workspace_a = TempDir::new()?;
    let workspace_b = TempDir::new()?;
    for (workspace, model) in [(&workspace_a, "A"), (&workspace_b, "B")] {
        std::fs::create_dir(workspace.path().join(".git"))?;
        std::fs::create_dir(workspace.path().join(".morpheus"))?;
        std::fs::write(workspace.path().join(".morpheus/config.toml"), format!("model='{model}'\n"))?;
        set_project_trust_level(home.path(), workspace.path(), TrustLevel::Trusted)?;
    }
    let mut mcp = init_mcp(home.path(), DEFAULT_READ_TIMEOUT).await?;
    let mut ids = Vec::new();
    for workspace in [&workspace_a, &workspace_b] {
        let request = mcp.send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().canonicalize()?.to_string_lossy().into_owned()),
            ..Default::default()
        }).await?;
        let response: ThreadStartResponse = read_response(&mut mcp, request).await?;
        ids.push(response.thread.id);
    }
    let request = mcp.send_config_workspace_read_request(ConfigWorkspaceReadParams {
        thread_id: Some(ids[0].clone()), scope: ConfigWorkspaceScope::Thread,
    }).await?;
    let a: ConfigWorkspaceReadResponse = read_response(&mut mcp, request).await?;
    assert_eq!(a.context.unavailable_reason, None);
    assert_eq!(a.context.cwd.as_ref().unwrap().as_path(), workspace_a.path().canonicalize()?);
    assert_eq!(a.values.get("model"), Some(&json!("A")));
    assert_eq!(a.inherited_values.get("model"), Some(&json!("gpt-user")));
    let request = mcp.send_config_workspace_read_request(ConfigWorkspaceReadParams {
        thread_id: Some(ids[1].clone()), scope: ConfigWorkspaceScope::Thread,
    }).await?;
    let b: ConfigWorkspaceReadResponse = read_response(&mut mcp, request).await?;
    assert_eq!(b.values.get("model"), Some(&json!("B")));
    let request = mcp.send_config_workspace_write_request(ConfigWorkspaceWriteParams {
        scope: ConfigWorkspaceScope::Thread, context: a.context, target: a.target.unwrap(),
        fields: std::collections::BTreeMap::from([("model".into(), json!("saved-A"))]),
        providers: vec![], models: vec![], catalog_models: vec![],
    }).await?;
    let written: ConfigWriteResponse = read_response(&mut mcp, request).await?;
    assert_eq!(written.file_path.as_path(), workspace_a.path().canonicalize()?.join(".morpheus/config.toml"));
    assert!(std::fs::read_to_string(workspace_a.path().join(".morpheus/config.toml"))?.contains("saved-A"));
    assert_eq!(std::fs::read_to_string(workspace_b.path().join(".morpheus/config.toml"))?, "model='B'\n");
    let request = mcp.send_config_workspace_read_request(ConfigWorkspaceReadParams {
        thread_id: None, scope: ConfigWorkspaceScope::Thread,
    }).await?;
    let no_thread: ConfigWorkspaceReadResponse = read_response(&mut mcp, request).await?;
    assert!(no_thread.target.is_none());
    assert!(no_thread.instructions.unavailable_reason.is_some());
    assert!(no_thread.skills.unavailable_reason.is_some());
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg(unix)]
async fn config_workspace_image_provider_is_readable_and_writable_only_in_user_scope() -> Result<()> {
    use app_server_protocol::{
        ConfigWorkspaceReadParams, ConfigWorkspaceReadResponse, ConfigWorkspaceScope,
        ConfigWorkspaceWriteParams, ThreadStartParams, ThreadStartResponse,
    };
    let home = TempDir::new()?;
    write_config(
        &home,
        r#"
[model_providers.images]
name = "Images"
base_url = "https://images.example.test/v1"
"#,
    )?;
    let workspace = TempDir::new()?;
    std::fs::create_dir(workspace.path().join(".git"))?;
    std::fs::create_dir(workspace.path().join(".morpheus"))?;
    std::fs::write(workspace.path().join(".morpheus/config.toml"), "model='A'\n")?;
    set_project_trust_level(home.path(), workspace.path(), TrustLevel::Trusted)?;
    let mut mcp = init_mcp(home.path(), DEFAULT_READ_TIMEOUT).await?;

    let request = mcp
        .send_config_workspace_read_request(ConfigWorkspaceReadParams {
            thread_id: None,
            scope: ConfigWorkspaceScope::User,
        })
        .await?;
    let user: ConfigWorkspaceReadResponse = read_response(&mut mcp, request).await?;
    assert_eq!(user.values.get("image_provider"), None);
    assert_eq!(user.effective_values.get("image_provider"), None);

    let request = mcp
        .send_config_workspace_write_request(ConfigWorkspaceWriteParams {
            scope: ConfigWorkspaceScope::User,
            context: user.context,
            target: user.target.unwrap(),
            fields: std::collections::BTreeMap::from([("image_provider".into(), json!("images"))]),
            providers: vec![],
            models: vec![],
            catalog_models: vec![],
        })
        .await?;
    let written: ConfigWriteResponse = read_response(&mut mcp, request).await?;
    assert_eq!(written.status, WriteStatus::Ok);
    let saved: toml::Value = toml::from_str(&std::fs::read_to_string(home.path().join("config.toml"))?)?;
    assert_eq!(saved["image_provider"].as_str(), Some("images"));
    assert!(saved.get("model_provider").is_none());

    let request = mcp
        .send_config_workspace_read_request(ConfigWorkspaceReadParams {
            thread_id: None,
            scope: ConfigWorkspaceScope::User,
        })
        .await?;
    let user: ConfigWorkspaceReadResponse = read_response(&mut mcp, request).await?;
    assert_eq!(user.values.get("image_provider"), Some(&json!("images")));
    assert_eq!(user.effective_values.get("image_provider"), Some(&json!("images")));
    assert!(user.origins.contains_key("image_provider"));

    let request = mcp
        .send_thread_start_request(ThreadStartParams {
            cwd: Some(workspace.path().canonicalize()?.to_string_lossy().into_owned()),
            ..Default::default()
        })
        .await?;
    let thread: ThreadStartResponse = read_response(&mut mcp, request).await?;
    let request = mcp
        .send_config_workspace_read_request(ConfigWorkspaceReadParams {
            thread_id: Some(thread.thread.id),
            scope: ConfigWorkspaceScope::Thread,
        })
        .await?;
    let thread_read: ConfigWorkspaceReadResponse = read_response(&mut mcp, request).await?;
    let write_id = mcp
        .send_config_workspace_write_request(ConfigWorkspaceWriteParams {
            scope: ConfigWorkspaceScope::Thread,
            context: thread_read.context,
            target: thread_read.target.unwrap(),
            fields: std::collections::BTreeMap::from([("image_provider".into(), json!("images"))]),
            providers: vec![],
            models: vec![],
            catalog_models: vec![],
        })
        .await?;
    let err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(write_id)),
    )
    .await??;
    let code = err
        .error
        .data
        .as_ref()
        .and_then(|d| d.get("config_write_error_code"))
        .and_then(|v| v.as_str());
    assert_eq!(code, Some("configValidationError"));
    assert_eq!(
        std::fs::read_to_string(workspace.path().join(".morpheus/config.toml"))?,
        "model='A'\n"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_returns_effective_and_layers() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        r#"
model = "gpt-user"
sandbox_mode = "workspace-write"
"#,
    )?;
    let codex_home_path = codex_home.path().canonicalize()?;
    let user_file = AbsolutePathBuf::try_from(codex_home_path.join("config.toml"))?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse {
        config,
        origins,
        layers,
    } = read_config(&mut mcp, true, None).await?;

    assert_eq!(config.model.as_deref(), Some("gpt-user"));
    assert_eq!(
        origins.get("model").expect("origin").name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );
    let layers = layers.expect("layers present");
    assert_layers_user_then_optional_system(&layers, user_file)?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_includes_tools() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        r#"
model = "gpt-user"

[tools.web_search]
context_size = "low"
allowed_domains = ["example.com"]
"#,
    )?;
    let codex_home_path = codex_home.path().canonicalize()?;
    let user_file = AbsolutePathBuf::try_from(codex_home_path.join("config.toml"))?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse {
        config,
        origins,
        layers,
    } = read_config(&mut mcp, true, None).await?;

    let tools = config.tools.expect("tools present");
    assert_eq!(
        tools,
        ToolsV2 {
            web_search: Some(WebSearchToolConfig {
                context_size: Some(WebSearchContextSize::Low),
                allowed_domains: Some(vec!["example.com".to_string()]),
                location: None,
            }),
        }
    );
    assert_eq!(
        origins
            .get("tools.web_search.context_size")
            .expect("origin")
            .name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );
    assert_eq!(
        origins
            .get("tools.web_search.allowed_domains.0")
            .expect("origin")
            .name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );
    let layers = layers.expect("layers present");
    assert_layers_user_then_optional_system(&layers, user_file)?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_accepts_legacy_forced_chatgpt_workspace_id() -> Result<()> {
    const WORKSPACE_ID: &str = "123e4567-e89b-42d3-a456-426614174000";

    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        &format!(
            r#"
forced_chatgpt_workspace_id = "{WORKSPACE_ID}"
"#
        ),
    )?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse { config, .. } = read_config(&mut mcp, false, None).await?;

    assert_eq!(
        config.forced_chatgpt_workspace_id,
        Some(ForcedChatgptWorkspaceIds::Single(WORKSPACE_ID.to_string()))
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_accepts_forced_chatgpt_workspace_id_list() -> Result<()> {
    const WORKSPACE_ID_A: &str = "123e4567-e89b-42d3-a456-426614174000";
    const WORKSPACE_ID_B: &str = "123e4567-e89b-42d3-a456-426614174001";

    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        &format!(
            r#"
forced_chatgpt_workspace_id = ["{WORKSPACE_ID_A}", "{WORKSPACE_ID_B}"]
"#
        ),
    )?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse { config, .. } = read_config(&mut mcp, false, None).await?;

    assert_eq!(
        config.forced_chatgpt_workspace_id,
        Some(ForcedChatgptWorkspaceIds::Multiple(vec![
            WORKSPACE_ID_A.to_string(),
            WORKSPACE_ID_B.to_string(),
        ]))
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_includes_nested_web_search_tool_config() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        r#"
web_search = "live"

[tools.web_search]
context_size = "high"
allowed_domains = ["example.com"]
location = { country = "US", city = "New York", timezone = "America/New_York" }
"#,
    )?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse { config, .. } = read_config(&mut mcp, false, None).await?;

    assert_eq!(
        config.tools.expect("tools present").web_search,
        Some(WebSearchToolConfig {
            context_size: Some(WebSearchContextSize::High),
            allowed_domains: Some(vec!["example.com".to_string()]),
            location: Some(WebSearchLocation {
                country: Some("US".to_string()),
                region: None,
                city: Some("New York".to_string()),
                timezone: Some("America/New_York".to_string()),
            }),
        }),
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_ignores_bool_web_search_tool_config() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        r#"
[tools]
web_search = true
"#,
    )?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse { config, .. } = read_config(&mut mcp, false, None).await?;

    assert_eq!(config.tools.expect("tools present").web_search, None,);

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_includes_apps() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        r#"
[apps.app1]
enabled = false
destructive_enabled = false
default_tools_approval_mode = "prompt"
"#,
    )?;
    let codex_home_path = codex_home.path().canonicalize()?;
    let user_file = AbsolutePathBuf::try_from(codex_home_path.join("config.toml"))?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse {
        config,
        origins,
        layers,
    } = read_config(&mut mcp, true, None).await?;

    assert_eq!(
        config.apps,
        Some(AppsConfig {
            default: None,
            apps: std::collections::HashMap::from([(
                "app1".to_string(),
                AppConfig {
                    enabled: false,
                    destructive_enabled: Some(false),
                    open_world_enabled: None,
                    default_tools_approval_mode: Some(AppToolApproval::Prompt),
                    default_tools_enabled: None,
                    tools: None,
                },
            )]),
        })
    );
    assert_eq!(
        origins.get("apps.app1.enabled").expect("origin").name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );
    assert_eq!(
        origins
            .get("apps.app1.destructive_enabled")
            .expect("origin")
            .name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );
    assert_eq!(
        origins
            .get("apps.app1.default_tools_approval_mode")
            .expect("origin")
            .name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );

    let layers = layers.expect("layers present");
    assert_layers_user_then_optional_system(&layers, user_file)?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_includes_desktop_settings() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        r#"
[desktop]
appearanceTheme = "dark"
selected-avatar-id = "codex"

[desktop.workspace]
collapsed = true
width = 320
"#,
    )?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse { config, .. } = read_config(&mut mcp, false, None).await?;

    let desktop = config.desktop.expect("desktop settings present");
    assert_eq!(desktop.get("appearanceTheme"), Some(&json!("dark")));
    assert_eq!(desktop.get("selected-avatar-id"), Some(&json!("codex")));
    assert_eq!(
        desktop.get("workspace"),
        Some(&json!({
            "collapsed": true,
            "width": 320,
        }))
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_includes_project_layers_for_cwd() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(&codex_home, r#"model = "gpt-user""#)?;

    let workspace = TempDir::new()?;
    let project_config_dir = workspace.path().join(".morpheus");
    std::fs::create_dir_all(&project_config_dir)?;
    std::fs::write(
        project_config_dir.join("config.toml"),
        r#"
model_reasoning_effort = "high"
"#,
    )?;
    set_project_trust_level(codex_home.path(), workspace.path(), TrustLevel::Trusted)?;
    let project_config = AbsolutePathBuf::try_from(project_config_dir)?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;
    let ConfigReadResponse {
        config, origins, ..
    } = read_config(
        &mut mcp,
        true,
        Some(workspace.path().to_string_lossy().into_owned()),
    )
    .await?;

    assert_eq!(config.model_reasoning_effort, Some(ReasoningEffort::HIGH));
    assert_eq!(
        origins.get("model_reasoning_effort").expect("origin").name,
        ConfigLayerSource::Project {
            dot_codex_folder: project_config
        }
    );

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_includes_system_layer_and_overrides() -> Result<()> {
    let codex_home = TempDir::new()?;
    let user_dir = test_path_buf_with_windows("/user", Some(r"C:\Users\user"));
    let system_dir = test_path_buf_with_windows("/system", Some(r"C:\System"));
    write_config(
        &codex_home,
        &format!(
            r#"
model = "gpt-user"
approval_policy = "on-request"
sandbox_mode = "workspace-write"

[sandbox_workspace_write]
writable_roots = [{}]
network_access = true
"#,
            serde_json::json!(user_dir)
        ),
    )?;
    let codex_home_path = codex_home.path().canonicalize()?;
    let user_file = AbsolutePathBuf::try_from(codex_home_path.join("config.toml"))?;

    let managed_path = codex_home.path().join("managed_config.toml");
    let managed_file = AbsolutePathBuf::try_from(managed_path.clone())?;
    std::fs::write(
        &managed_path,
        format!(
            r#"
model = "gpt-system"
approval_policy = "never"

[sandbox_workspace_write]
writable_roots = [{}]
"#,
            serde_json::json!(system_dir.clone())
        ),
    )?;

    let managed_path_str = managed_path.display().to_string();

    let mut mcp = McpProcess::new_with_env(
        codex_home.path(),
        &[(
            "CODEX_APP_SERVER_MANAGED_CONFIG_PATH",
            Some(&managed_path_str),
        )],
    )
    .await?;
    timeout(DEFAULT_READ_TIMEOUT, mcp.initialize()).await??;

    let ConfigReadResponse {
        config,
        origins,
        layers,
    } = read_config(&mut mcp, true, None).await?;

    assert_eq!(config.model.as_deref(), Some("gpt-system"));
    assert_eq!(
        origins.get("model").expect("origin").name,
        ConfigLayerSource::LegacyManagedConfigTomlFromFile {
            file: managed_file.clone(),
        }
    );

    assert_eq!(config.approval_policy, Some(AskForApproval::Never));
    assert_eq!(
        origins.get("approval_policy").expect("origin").name,
        ConfigLayerSource::LegacyManagedConfigTomlFromFile {
            file: managed_file.clone(),
        }
    );

    assert_eq!(config.sandbox_mode, Some(SandboxMode::WorkspaceWrite));
    assert_eq!(
        origins.get("sandbox_mode").expect("origin").name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );

    let sandbox = config
        .sandbox_workspace_write
        .as_ref()
        .expect("sandbox workspace write");
    assert_eq!(sandbox.writable_roots, vec![system_dir]);
    assert_eq!(
        origins
            .get("sandbox_workspace_write.writable_roots.0")
            .expect("origin")
            .name,
        ConfigLayerSource::LegacyManagedConfigTomlFromFile {
            file: managed_file.clone(),
        }
    );

    assert!(sandbox.network_access);
    assert_eq!(
        origins
            .get("sandbox_workspace_write.network_access")
            .expect("origin")
            .name,
        ConfigLayerSource::User {
            file: user_file.clone(),
            profile: None,
        }
    );

    let layers = layers.expect("layers present");
    assert_layers_managed_user_then_optional_system(&layers, managed_file, user_file)?;

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_value_write_replaces_value() -> Result<()> {
    let temp_dir = TempDir::new()?;
    let codex_home = temp_dir.path().canonicalize()?;
    write_config(
        &temp_dir,
        r#"
model = "gpt-old"
"#,
    )?;

    let mut mcp = init_mcp(&codex_home, DEFAULT_READ_TIMEOUT).await?;

    let read = read_config(&mut mcp, false, None).await?;
    let expected_version = read.origins.get("model").map(|m| m.version.clone());

    let write_id = mcp
        .send_config_value_write_request(ConfigValueWriteParams {
            file_path: None,
            key_path: "model".to_string(),
            value: json!("gpt-new"),
            merge_strategy: MergeStrategy::Replace,
            expected_version,
        })
        .await?;
    let write: ConfigWriteResponse = read_response(&mut mcp, write_id).await?;
    let expected_file_path = AbsolutePathBuf::resolve_path_against_base("config.toml", codex_home);

    assert_eq!(write.status, WriteStatus::Ok);
    assert_eq!(write.file_path, expected_file_path);
    assert!(write.overridden_metadata.is_none());

    let verify = read_config(&mut mcp, false, None).await?;
    assert_eq!(verify.config.model.as_deref(), Some("gpt-new"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_value_write_updates_desktop_settings() -> Result<()> {
    let temp_dir = TempDir::new()?;
    let codex_home = temp_dir.path().canonicalize()?;
    write_config(&temp_dir, "")?;

    let mut mcp = init_mcp(&codex_home, DEFAULT_READ_TIMEOUT).await?;

    let write_id = mcp
        .send_config_value_write_request(ConfigValueWriteParams {
            file_path: None,
            key_path: "desktop.appearanceTheme".to_string(),
            value: json!("dark"),
            merge_strategy: MergeStrategy::Replace,
            expected_version: None,
        })
        .await?;
    let write: ConfigWriteResponse = read_response(&mut mcp, write_id).await?;
    assert_eq!(write.status, WriteStatus::Ok);

    let read = read_config(&mut mcp, false, None).await?;
    let desktop = read.config.desktop.expect("desktop settings present");
    assert_eq!(desktop.get("appearanceTheme"), Some(&json!("dark")));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_read_after_pipelined_write_sees_written_value() -> Result<()> {
    let temp_dir = TempDir::new()?;
    let codex_home = temp_dir.path().canonicalize()?;
    write_config(
        &temp_dir,
        r#"
model = "gpt-old"
"#,
    )?;

    let mut mcp = init_mcp(&codex_home, DEFAULT_READ_TIMEOUT).await?;

    let write_id = mcp
        .send_config_value_write_request(ConfigValueWriteParams {
            file_path: None,
            key_path: "model".to_string(),
            value: json!("gpt-new"),
            merge_strategy: MergeStrategy::Replace,
            expected_version: None,
        })
        .await?;
    let read_id = mcp
        .send_config_read_request(ConfigReadParams {
            include_layers: false,
            cwd: None,
        })
        .await?;

    let write: ConfigWriteResponse = read_response(&mut mcp, write_id).await?;
    assert_eq!(write.status, WriteStatus::Ok);

    let read: ConfigReadResponse = read_response(&mut mcp, read_id).await?;
    assert_eq!(read.config.model.as_deref(), Some("gpt-new"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_value_write_rejects_version_conflict() -> Result<()> {
    let codex_home = TempDir::new()?;
    write_config(
        &codex_home,
        r#"
model = "gpt-old"
"#,
    )?;

    let mut mcp = init_mcp(codex_home.path(), DEFAULT_READ_TIMEOUT).await?;

    let write_id = mcp
        .send_config_value_write_request(ConfigValueWriteParams {
            file_path: Some(codex_home.path().join("config.toml").display().to_string()),
            key_path: "model".to_string(),
            value: json!("gpt-new"),
            merge_strategy: MergeStrategy::Replace,
            expected_version: Some("sha256:stale".to_string()),
        })
        .await?;

    let err: JSONRPCError = timeout(
        DEFAULT_READ_TIMEOUT,
        mcp.read_stream_until_error_message(RequestId::Integer(write_id)),
    )
    .await??;
    let code = err
        .error
        .data
        .as_ref()
        .and_then(|d| d.get("config_write_error_code"))
        .and_then(|v| v.as_str());
    assert_eq!(code, Some("configVersionConflict"));

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_batch_write_applies_multiple_edits() -> Result<()> {
    let tmp_dir = TempDir::new()?;
    let codex_home = tmp_dir.path().canonicalize()?;
    write_config(&tmp_dir, "")?;

    let mut mcp = init_mcp(&codex_home, DEFAULT_READ_TIMEOUT).await?;

    let writable_root = test_tmp_path_buf();
    let batch_id = mcp
        .send_config_batch_write_request(ConfigBatchWriteParams {
            file_path: Some(codex_home.join("config.toml").display().to_string()),
            edits: vec![
                ConfigEdit {
                    key_path: "sandbox_mode".to_string(),
                    value: json!("workspace-write"),
                    merge_strategy: MergeStrategy::Replace,
                },
                ConfigEdit {
                    key_path: "sandbox_workspace_write".to_string(),
                    value: json!({
                        "writable_roots": [writable_root.clone()],
                        "network_access": false
                    }),
                    merge_strategy: MergeStrategy::Replace,
                },
            ],
            expected_version: None,
            reload_user_config: false,
        })
        .await?;
    let batch_write: ConfigWriteResponse = read_response(&mut mcp, batch_id).await?;
    assert_eq!(batch_write.status, WriteStatus::Ok);
    let expected_file_path = AbsolutePathBuf::resolve_path_against_base("config.toml", codex_home);
    assert_eq!(batch_write.file_path, expected_file_path);

    let read = read_config(&mut mcp, false, None).await?;
    assert_eq!(read.config.sandbox_mode, Some(SandboxMode::WorkspaceWrite));
    let sandbox = read
        .config
        .sandbox_workspace_write
        .as_ref()
        .expect("sandbox workspace write");
    assert_eq!(sandbox.writable_roots, vec![writable_root]);
    assert!(!sandbox.network_access);

    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn config_batch_write_updates_multiple_desktop_settings() -> Result<()> {
    let tmp_dir = TempDir::new()?;
    let codex_home = tmp_dir.path().canonicalize()?;
    write_config(&tmp_dir, "")?;

    let mut mcp = init_mcp(&codex_home, DEFAULT_READ_TIMEOUT).await?;

    let batch_id = mcp
        .send_config_batch_write_request(ConfigBatchWriteParams {
            file_path: Some(codex_home.join("config.toml").display().to_string()),
            edits: vec![
                ConfigEdit {
                    key_path: "desktop.selected-avatar-id".to_string(),
                    value: json!("codex"),
                    merge_strategy: MergeStrategy::Replace,
                },
                ConfigEdit {
                    key_path: "desktop.workspace".to_string(),
                    value: json!({
                        "collapsed": true,
                        "width": 320,
                    }),
                    merge_strategy: MergeStrategy::Replace,
                },
            ],
            expected_version: None,
            reload_user_config: false,
        })
        .await?;
    let batch_write: ConfigWriteResponse = read_response(&mut mcp, batch_id).await?;
    assert_eq!(batch_write.status, WriteStatus::Ok);

    let read = read_config(&mut mcp, false, None).await?;
    let desktop = read.config.desktop.expect("desktop settings present");
    assert_eq!(desktop.get("selected-avatar-id"), Some(&json!("codex")));
    assert_eq!(
        desktop.get("workspace"),
        Some(&json!({
            "collapsed": true,
            "width": 320,
        }))
    );

    Ok(())
}

fn assert_layers_user_then_optional_system(
    layers: &[app_server_protocol::ConfigLayer],
    user_file: AbsolutePathBuf,
) -> Result<()> {
    let mut first_index = 0;
    if matches!(
        layers.first().map(|layer| &layer.name),
        Some(ConfigLayerSource::LegacyManagedConfigTomlFromMdm)
    ) {
        first_index = 1;
    }
    assert_eq!(layers.len(), first_index + 2);
    assert_eq!(
        layers[first_index].name,
        ConfigLayerSource::User {
            file: user_file,
            profile: None
        }
    );
    assert!(matches!(
        layers[first_index + 1].name,
        ConfigLayerSource::System { .. }
    ));
    Ok(())
}

fn assert_layers_managed_user_then_optional_system(
    layers: &[app_server_protocol::ConfigLayer],
    managed_file: AbsolutePathBuf,
    user_file: AbsolutePathBuf,
) -> Result<()> {
    let mut first_index = 0;
    if matches!(
        layers.first().map(|layer| &layer.name),
        Some(ConfigLayerSource::LegacyManagedConfigTomlFromMdm)
    ) {
        first_index = 1;
    }
    assert_eq!(layers.len(), first_index + 3);
    assert_eq!(
        layers[first_index].name,
        ConfigLayerSource::LegacyManagedConfigTomlFromFile { file: managed_file }
    );
    assert_eq!(
        layers[first_index + 1].name,
        ConfigLayerSource::User {
            file: user_file,
            profile: None
        }
    );
    assert!(matches!(
        layers[first_index + 2].name,
        ConfigLayerSource::System { .. }
    ));
    Ok(())
}

#![allow(clippy::expect_used)]
use auth_types::CODEX_API_KEY_ENV_VAR;
use std::path::Path;
use tempfile::TempDir;
use wiremock::MockServer;

pub struct TestCodexExecBuilder {
    home: TempDir,
    cwd: TempDir,
}

impl TestCodexExecBuilder {
    pub fn cmd(&self) -> assert_cmd::Command {
        let mut cmd = assert_cmd::Command::new(
            utils_cargo_bin::cargo_bin("codex-exec")
                .expect("should find binary for codex-exec"),
        );
        cmd.current_dir(self.cwd.path())
            .env("MORPHEUS_HOME", self.home.path())
            .env("CODEX_SQLITE_HOME", self.home.path())
            .env(CODEX_API_KEY_ENV_VAR, "dummy");
        cmd
    }
    pub fn cmd_with_server(&self, server: &MockServer) -> assert_cmd::Command {
        let mut cmd = self.cmd();
        for arg in mock_provider_args(server) {
            cmd.arg("-c").arg(arg);
        }
        cmd
    }

    pub fn cwd_path(&self) -> &Path {
        self.cwd.path()
    }
    pub fn home_path(&self) -> &Path {
        self.home.path()
    }
}

/// Config overrides that point `codex-exec` at the SSE-only mock server.
///
/// The mock server only implements the HTTP/SSE Responses endpoint, so the
/// test provider must declare `supports_websockets = false`. The built-in
/// `openai` provider enables websockets by default, which made every request
/// try `ws://.../v1/responses` first and fail on the mock's 404.
pub fn mock_provider_args(server: &MockServer) -> Vec<String> {
    let base = format!("{}/v1", server.uri());
    vec![
        format!("model={}", toml_string_literal("gpt-5.2-codex")),
        format!("model_provider={}", toml_string_literal("mock")),
        format!(
            "model_providers.mock={}",
            format_args!(
                "{{ name = {}, base_url = {}, wire_api = \"responses\", supports_websockets = false }}",
                toml_string_literal("Mock provider for exec tests"),
                toml_string_literal(&base),
            )
        ),
    ]
}

fn toml_string_literal(value: &str) -> String {
    serde_json::to_string(value).expect("serialize TOML string literal")
}

pub fn test_codex_exec() -> TestCodexExecBuilder {
    TestCodexExecBuilder {
        home: TempDir::new().expect("create temp home"),
        cwd: TempDir::new().expect("create temp cwd"),
    }
}

pub mod auth;
pub mod auth_env_telemetry;
#[cfg(feature = "model-provider-auth")]
mod model_provider_auth;
pub mod token_data;

mod device_code_auth;
mod pkce;
mod server;

pub use config_types::AuthCredentialsStoreMode;
pub use device_code_auth::DeviceCode;
pub use device_code_auth::complete_device_code_login;
pub use device_code_auth::complete_device_code_login_with_gate;
pub use device_code_auth::request_device_code;
#[cfg(any(test, feature = "test-support"))]
pub use device_code_auth::run_device_code_login;
pub use server::ServerOptions;
pub use server::ShutdownHandle;
pub use server::LoginPersistGate;
pub use server::run_login_server;
pub use server::run_login_server_with_gate;

pub use auth::AuthConfig;
pub use auth::AuthDotJson;
pub use auth::AuthManager;
pub use auth::AuthManagerConfig;
pub use auth::CLIENT_ID;
pub use auth::CODEX_API_KEY_ENV_VAR;
pub use auth::AuthMethod;
pub use auth::ExternalAuth;
pub use auth::ExternalAuthRefreshContext;
pub use auth::ExternalAuthRefreshError;
pub use auth::ExternalAuthRefreshReason;
pub use auth::ExternalAuthTokens;
pub use auth::OPENAI_API_KEY_ENV_VAR;
pub use auth::REFRESH_TOKEN_URL_OVERRIDE_ENV_VAR;
#[cfg(any(test, feature = "test-support"))]
pub use auth::REVOKE_TOKEN_URL_OVERRIDE_ENV_VAR;
pub use auth::RefreshTokenError;
pub use auth::REFRESH_TOKEN_UNKNOWN_MESSAGE;
pub use auth::UnauthorizedRecovery;
pub use auth::default_client;
pub use auth::enforce_login_restrictions;
#[cfg(any(test, feature = "test-support"))]
pub use auth::load_auth_dot_json;
pub use auth::login_with_api_key;
pub use auth::logout;
pub use auth::logout_with_revoke;
pub use auth::read_openai_api_key_from_env;
pub use auth::save_auth;
pub use auth_env_telemetry::AuthEnvTelemetry;
pub use auth_env_telemetry::collect_auth_env_telemetry;
#[cfg(feature = "model-provider-auth")]
pub use model_provider_auth::model_provider_auth_manager;
pub use token_data::TokenData;

#![deny(clippy::print_stdout, clippy::print_stderr)]

mod certs;
mod config;
mod connect_policy;
mod http_proxy;
mod listener;
mod mitm;
mod network_policy;
mod policy;
mod proxy;
mod reasons;
mod responses;
mod runtime;
mod socks5;
mod state;
mod timeouts;
mod tunnel;
mod upstream;

pub use network_proxy_api::ALL_PROXY_ENV_KEYS;
pub use network_proxy_api::ALLOW_LOCAL_BINDING_ENV_KEY;
#[cfg(target_os = "macos")]
pub use network_proxy_api::CODEX_PROXY_GIT_SSH_COMMAND_MARKER;
pub use network_proxy_api::DEFAULT_NO_PROXY_VALUE;
pub use network_proxy_api::NO_PROXY_ENV_KEYS;
pub use network_proxy_api::NetworkProxyConstraintError;
pub use network_proxy_api::NetworkProxyConstraints;
pub use network_proxy_api::NetworkProxyRuntime;
pub use network_proxy_api::NetworkProxyRuntimeFactory;
pub use network_proxy_api::NetworkProxyRuntimeSnapshot;
pub use network_proxy_api::NetworkProxyStartRequest;
pub use network_proxy_api::PROXY_ACTIVE_ENV_KEY;
pub use network_proxy_api::PROXY_ENV_KEYS;
#[cfg(target_os = "macos")]
pub use network_proxy_api::PROXY_GIT_SSH_COMMAND_ENV_KEY;
pub use network_proxy_api::PROXY_URL_ENV_KEYS;
pub use network_proxy_api::PartialNetworkConfig;
pub use network_proxy_api::PartialNetworkProxyConfig;
pub use network_proxy_api::SharedNetworkProxyRuntime;
pub use network_proxy_api::SharedNetworkProxyRuntimeFactory;
pub use network_proxy_api::SharedStartedNetworkProxyRuntime;
pub use network_proxy_api::StartedNetworkProxyRuntime;
pub use network_proxy_api::has_proxy_url_env_vars;
pub use network_proxy_api::host_and_port_from_network_addr;
pub use network_proxy_api::proxy_url_env_value;
pub use network_proxy_api::validate_policy_against_constraints;
pub use config::NetworkDomainPermission;
pub use config::NetworkDomainPermissionEntry;
pub use config::NetworkDomainPermissions;
pub use config::NetworkMode;
pub use config::NetworkProxyConfig;
pub use config::NetworkUnixSocketPermission;
pub use config::NetworkUnixSocketPermissions;
pub use network_policy::NetworkDecision;
pub use network_policy::NetworkDecisionSource;
pub use network_policy::NetworkPolicyDecider;
pub use network_policy::NetworkPolicyDecision;
pub use network_policy::NetworkPolicyRequest;
pub use network_policy::NetworkProtocol;
pub use policy::normalize_host;
pub use proxy::Args;
pub use proxy::DefaultNetworkProxyRuntimeFactory;
pub use proxy::NetworkProxy;
pub use proxy::StartedNetworkProxy;
pub use runtime::BlockedRequest;
pub use runtime::BlockedRequestArgs;
pub use runtime::BlockedRequestObserver;
#[cfg(any(test, feature = "test-support"))]
pub use runtime::ConfigReloader;
#[cfg(any(test, feature = "test-support"))]
pub use runtime::ConfigState;
#[cfg(any(test, feature = "test-support"))]
pub use runtime::NetworkProxyState;
pub use state::NetworkProxyAuditMetadata;
#[cfg(any(test, feature = "test-support"))]
pub use state::build_config_state;

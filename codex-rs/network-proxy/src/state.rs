use crate::config::NetworkProxyConfig;
use crate::mitm::MitmState;
use crate::mitm::MitmUpstreamConfig;
use crate::policy::compile_allowlist_globset;
use crate::policy::compile_denylist_globset;
use crate::runtime::ConfigState;
use codex_network_proxy_api::NetworkProxyConstraints;
use codex_network_proxy_api::validate_non_global_wildcard_domain_patterns;
use std::sync::Arc;

pub use crate::runtime::BlockedRequest;
pub use crate::runtime::BlockedRequestArgs;
pub use crate::runtime::NetworkProxyAuditMetadata;
pub use crate::runtime::NetworkProxyState;
#[cfg(test)]
pub(crate) use crate::runtime::network_proxy_state_for_policy;

pub fn build_config_state(
    config: NetworkProxyConfig,
    constraints: NetworkProxyConstraints,
) -> anyhow::Result<ConfigState> {
    crate::config::validate_unix_socket_allowlist_paths(&config)?;
    let allowed_domains = config.network.allowed_domains().unwrap_or_default();
    let denied_domains = config.network.denied_domains().unwrap_or_default();
    validate_non_global_wildcard_domain_patterns("network.denied_domains", &denied_domains)
        .map_err(anyhow::Error::from)?;
    let deny_set = compile_denylist_globset(&denied_domains)?;
    let allow_set = compile_allowlist_globset(&allowed_domains)?;
    let mitm = if config.network.mitm {
        Some(Arc::new(MitmState::new(MitmUpstreamConfig {
            allow_upstream_proxy: config.network.allow_upstream_proxy,
            allow_local_binding: config.network.allow_local_binding,
        })?))
    } else {
        None
    };
    Ok(ConfigState {
        config,
        allow_set,
        deny_set,
        mitm,
        constraints,
        blocked: std::collections::VecDeque::new(),
        blocked_total: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use codex_network_proxy_api::NetworkProxyConstraintError;

    #[test]
    fn config_validation_keeps_socket_domain_glob_error_order() {
        let mut config = NetworkProxyConfig::default();
        config
            .network
            .set_allow_unix_sockets(vec!["relative.sock".to_string()]);
        config
            .network
            .set_denied_domains(vec!["*".to_string(), "[".to_string()]);
        let error = build_config_state(config.clone(), NetworkProxyConstraints::default())
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "invalid network.allow_unix_sockets[0]");

        config.network.set_allow_unix_sockets(Vec::new());
        let error = build_config_state(config.clone(), NetworkProxyConstraints::default())
            .err()
            .unwrap();
        assert_eq!(
            error.downcast_ref::<NetworkProxyConstraintError>(),
            Some(&NetworkProxyConstraintError::InvalidValue {
                field_name: "network.denied_domains",
                candidate: "*".to_string(),
                allowed: "exact hosts or scoped wildcards like *.example.com or **.example.com"
                    .to_string(),
            })
        );

        config.network.set_denied_domains(vec!["[".to_string()]);
        let error = build_config_state(config, NetworkProxyConstraints::default())
            .err()
            .unwrap();
        assert_eq!(error.to_string(), "invalid glob pattern: [");
        assert!(
            error
                .downcast_ref::<NetworkProxyConstraintError>()
                .is_none()
        );
    }
}

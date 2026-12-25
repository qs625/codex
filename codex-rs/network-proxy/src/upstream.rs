use crate::connect_policy::TargetCheckedTcpConnector;
use crate::state::NetworkProxyState;
use crate::timeouts::UPSTREAM_CONNECT_TIMEOUT;
use crate::timeouts::UPSTREAM_RESPONSE_TIMEOUT;
use rama_core::Layer;
use rama_core::Service;
use rama_core::error::BoxError;
use rama_core::error::ErrorExt as _;
use rama_core::error::OpaqueError;
use rama_core::extensions::ExtensionsMut;
use rama_core::extensions::ExtensionsRef;
use rama_core::service::BoxService;
use rama_http::Body;
use rama_http::Request;
use rama_http::Response;
use rama_http::layer::version_adapter::RequestVersionAdapter;
use rama_http_backend::client::HttpClientService;
use rama_http_backend::client::HttpConnector;
use rama_http_backend::client::proxy::layer::HttpProxyConnectorLayer;
use rama_net::address::Host;
use rama_net::address::ProxyAddress;
use rama_net::client::EstablishedClientConnection;
use rama_net::http::RequestContext;
use rama_tls_rustls::client::TlsConnectorDataBuilder;
use rama_tls_rustls::client::TlsConnectorLayer;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tracing::info;
use tracing::warn;

#[cfg(target_os = "macos")]
use rama_unix::client::UnixConnector;

#[derive(Clone, Default)]
struct ProxyConfig {
    http: Option<ProxyAddress>,
    https: Option<ProxyAddress>,
    all: Option<ProxyAddress>,
    no_proxy: Option<String>,
}

impl ProxyConfig {
    fn from_env(self_addrs: &[SocketAddr]) -> Self {
        let lookup = |key: &str| std::env::var(key).ok();
        let http = read_proxy_env(&["HTTP_PROXY", "http_proxy"], &lookup, self_addrs);
        let https = read_proxy_env(&["HTTPS_PROXY", "https_proxy"], &lookup, self_addrs);
        let all = read_proxy_env(&["ALL_PROXY", "all_proxy"], &lookup, self_addrs);
        let no_proxy = read_no_proxy_env();
        Self {
            http,
            https,
            all,
            no_proxy,
        }
    }

    fn proxy_for_protocol(
        &self,
        is_secure: bool,
        target_host: Option<&str>,
        target_port: Option<u16>,
    ) -> Option<ProxyAddress> {
        if target_host.is_some_and(|host| {
            self.no_proxy
                .as_deref()
                .is_some_and(|no_proxy| host_matches_no_proxy(host, target_port, no_proxy))
        }) {
            return None;
        }
        if is_secure {
            self.https
                .clone()
                .or_else(|| self.http.clone())
                .or_else(|| self.all.clone())
        } else {
            self.http.clone().or_else(|| self.all.clone())
        }
    }
}

fn read_no_proxy_env() -> Option<String> {
    for key in ["NO_PROXY", "no_proxy"] {
        let Ok(value) = std::env::var(key) else {
            continue;
        };
        let value = value.trim();
        if !value.is_empty() {
            return Some(value.to_string());
        }
    }
    None
}

/// Minimal `NO_PROXY` matcher consistent with common HTTP clients: comma-separated entries that
/// are `*`, exact hosts, domain suffixes (`.example.com` or `example.com`), `host:port`, IP
/// literals, or IPv4 CIDR blocks.
fn host_matches_no_proxy(host: &str, port: Option<u16>, no_proxy: &str) -> bool {
    let normalized = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let host = normalized
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(normalized.as_str());
    for raw_entry in no_proxy.split(',') {
        let entry = raw_entry.trim().to_ascii_lowercase();
        if entry.is_empty() {
            continue;
        }
        if entry == "*" {
            return true;
        }
        let (entry_host, entry_port) = match entry.rsplit_once(':') {
            // Keep IPv6 literals (which contain `:`) intact; only treat a trailing numeric segment
            // after a single colon as a port.
            Some((h, p))
                if !h.contains(':') && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) =>
            {
                (h.to_string(), p.parse::<u16>().ok())
            }
            Some((h, p))
                if h.starts_with('[')
                    && h.ends_with(']')
                    && !p.is_empty()
                    && p.chars().all(|c| c.is_ascii_digit()) =>
            {
                (h.to_string(), p.parse::<u16>().ok())
            }
            _ => (entry.clone(), None),
        };
        if let Some(entry_port) = entry_port
            && port != Some(entry_port)
        {
            continue;
        }
        if entry_host.contains('/') {
            if let (Ok(ip), Some((base, prefix))) = (
                host.parse::<std::net::Ipv4Addr>(),
                entry_host.split_once('/').and_then(|(base, prefix)| {
                    Some((
                        base.parse::<std::net::Ipv4Addr>().ok()?,
                        prefix.parse::<u8>().ok()?,
                    ))
                }),
            ) && prefix <= 32
            {
                let mask = if prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - prefix)
                };
                if (u32::from(ip) & mask) == (u32::from(base) & mask) {
                    return true;
                }
            }
            continue;
        }
        let suffix = entry_host.strip_prefix('.').unwrap_or(&entry_host);
        let suffix = suffix
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or(suffix);
        if host == suffix || host.ends_with(&format!(".{suffix}")) {
            return true;
        }
    }
    false
}

fn read_proxy_env(
    keys: &[&str],
    lookup: &impl Fn(&str) -> Option<String>,
    self_addrs: &[SocketAddr],
) -> Option<ProxyAddress> {
    for key in keys {
        let Some(value) = lookup(key) else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match ProxyAddress::try_from(value) {
            Ok(proxy) => {
                if !proxy
                    .protocol
                    .as_ref()
                    .map(rama_net::Protocol::is_http)
                    .unwrap_or(true)
                {
                    warn!("ignoring {key}: non-http proxy protocol");
                } else if is_self_proxy(&proxy, self_addrs) {
                    // The upstream proxy points back at this proxy's own listener.
                    // Following it would recurse into ourselves until fds run out.
                    let address = &proxy.address;
                    warn!("ignoring {key}: upstream proxy {address} points at this proxy itself");
                } else {
                    return Some(proxy);
                }
            }
            Err(err) => {
                warn!("ignoring {key}: invalid proxy address ({err})");
            }
        }
    }
    None
}

/// Returns true when `proxy` resolves to one of this proxy's own listening
/// addresses, which would otherwise create a self-referential upstream loop.
fn is_self_proxy(proxy: &ProxyAddress, self_addrs: &[SocketAddr]) -> bool {
    let port = proxy.address.port;
    let host_ip = match &proxy.address.host {
        Host::Address(ip) => Some(*ip),
        Host::Name(_) => None,
    };
    let host_is_loopback = match &proxy.address.host {
        Host::Address(ip) => ip.is_loopback(),
        Host::Name(domain) => domain.as_str().eq_ignore_ascii_case("localhost"),
    };
    self_addrs.iter().any(|addr| {
        if addr.port() != port {
            return false;
        }
        match host_ip {
            Some(ip) => {
                ip == addr.ip()
                    || addr.ip().is_unspecified()
                    || (ip.is_loopback() && addr.ip().is_loopback())
            }
            None => host_is_loopback && (addr.ip().is_loopback() || addr.ip().is_unspecified()),
        }
    })
}

pub(crate) fn proxy_for_connect(
    state: &NetworkProxyState,
    target_host: &str,
    target_port: u16,
) -> Option<ProxyAddress> {
    ProxyConfig::from_env(&state.listener_addrs()).proxy_for_protocol(
        /*is_secure*/ true,
        Some(target_host),
        Some(target_port),
    )
}

#[derive(Clone)]
pub(crate) struct UpstreamClient {
    connector: BoxService<
        Request<Body>,
        EstablishedClientConnection<HttpClientService<Body>, Request<Body>>,
        BoxError,
    >,
    proxy_config: ProxyConfig,
}

impl UpstreamClient {
    pub(crate) fn direct(state: Arc<NetworkProxyState>) -> Self {
        Self::new(
            ProxyConfig::default(),
            TargetCheckedTcpConnector::new(state),
        )
    }

    pub(crate) fn from_env_proxy(state: Arc<NetworkProxyState>) -> Self {
        Self::new(
            ProxyConfig::from_env(&state.listener_addrs()),
            TargetCheckedTcpConnector::new(state),
        )
    }

    pub(crate) fn direct_with_allow_local_binding(allow_local_binding: bool) -> Self {
        Self::new(
            ProxyConfig::default(),
            TargetCheckedTcpConnector::from_allow_local_binding(allow_local_binding),
        )
    }

    pub(crate) fn from_env_proxy_with_allow_local_binding(
        allow_local_binding: bool,
        self_addrs: &[SocketAddr],
    ) -> Self {
        Self::new(
            ProxyConfig::from_env(self_addrs),
            TargetCheckedTcpConnector::from_allow_local_binding(allow_local_binding),
        )
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn unix_socket(path: &str) -> Self {
        let connector = build_unix_connector(path);
        Self {
            connector,
            proxy_config: ProxyConfig::default(),
        }
    }

    fn new(proxy_config: ProxyConfig, transport: TargetCheckedTcpConnector) -> Self {
        let connector = build_http_connector(transport);
        Self {
            connector,
            proxy_config,
        }
    }
}

impl Service<Request<Body>> for UpstreamClient {
    type Output = Response;
    type Error = OpaqueError;

    async fn serve(&self, mut req: Request<Body>) -> Result<Self::Output, Self::Error> {
        let request_context = RequestContext::try_from(&req).ok();
        let authority = request_context
            .as_ref()
            .map(|ctx| ctx.host_with_port().to_string())
            .unwrap_or_else(|| "<unknown>".to_string());
        let authority_with_port = request_context.as_ref().map(|ctx| ctx.host_with_port());
        let target_host = authority_with_port.as_ref().map(|a| a.host.to_string());
        let proxy = self.proxy_config.proxy_for_protocol(
            request_context
                .as_ref()
                .map(|ctx| ctx.protocol.is_secure())
                .unwrap_or(false),
            target_host.as_deref(),
            authority_with_port.as_ref().map(|a| a.port),
        );
        match proxy.as_ref() {
            Some(proxy) => info!(
                "HTTP upstream route selected (target={authority}, route=upstream_proxy, proxy={})",
                proxy.address
            ),
            None => info!("HTTP upstream route selected (target={authority}, route=direct)"),
        }
        if let Some(proxy) = proxy {
            req.extensions_mut().insert(proxy);
        }

        let uri = req.uri().clone();
        let connect_started_at = Instant::now();
        let EstablishedClientConnection {
            input: mut req,
            conn: http_connection,
        } = match tokio::time::timeout(UPSTREAM_CONNECT_TIMEOUT, self.connector.serve(req)).await {
            Err(_) => {
                warn!(
                    "HTTP upstream connection timed out (target={authority}, elapsed_ms={})",
                    connect_started_at.elapsed().as_millis()
                );
                return Err(OpaqueError::from_display(format!(
                    "HTTP upstream connection timed out for {authority}"
                )));
            }
            Ok(Ok(connection)) => {
                info!(
                    "HTTP upstream connection established (target={authority}, elapsed_ms={})",
                    connect_started_at.elapsed().as_millis()
                );
                connection
            }
            Ok(Err(err)) => {
                warn!(
                    "HTTP upstream connection failed (target={authority}, elapsed_ms={})",
                    connect_started_at.elapsed().as_millis()
                );
                return Err(OpaqueError::from_boxed(err));
            }
        };

        req.extensions_mut()
            .extend(http_connection.extensions().clone());

        let request_started_at = Instant::now();
        match tokio::time::timeout(UPSTREAM_RESPONSE_TIMEOUT, http_connection.serve(req)).await {
            Err(_) => {
                warn!(
                    "HTTP upstream response headers timed out (target={authority}, elapsed_ms={})",
                    request_started_at.elapsed().as_millis()
                );
                Err(OpaqueError::from_display(format!(
                    "HTTP upstream response timed out for {uri}"
                )))
            }
            Ok(Ok(resp)) => {
                info!(
                    "HTTP upstream response headers received (target={authority}, elapsed_ms={})",
                    request_started_at.elapsed().as_millis()
                );
                Ok(resp)
            }
            Ok(Err(err)) => {
                warn!(
                    "HTTP upstream response headers failed (target={authority}, elapsed_ms={})",
                    request_started_at.elapsed().as_millis()
                );
                Err(OpaqueError::from_boxed(err)
                    .context(format!("http request failure for uri: {uri}")))
            }
        }
    }
}

fn build_http_connector(
    transport: TargetCheckedTcpConnector,
) -> BoxService<
    Request<Body>,
    EstablishedClientConnection<HttpClientService<Body>, Request<Body>>,
    BoxError,
> {
    let proxy = HttpProxyConnectorLayer::optional().into_layer(transport);
    let tls_config = TlsConnectorDataBuilder::new()
        .with_alpn_protocols_http_auto()
        .build();
    let tls = TlsConnectorLayer::auto()
        .with_connector_data(tls_config)
        .into_layer(proxy);
    let tls = RequestVersionAdapter::new(tls);
    let connector = HttpConnector::new(tls);
    connector.boxed()
}

#[cfg(target_os = "macos")]
fn build_unix_connector(
    path: &str,
) -> BoxService<
    Request<Body>,
    EstablishedClientConnection<HttpClientService<Body>, Request<Body>>,
    BoxError,
> {
    let transport = UnixConnector::fixed(path);
    let connector = HttpConnector::new(transport);
    connector.boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_proxy_matches_exact_suffix_wildcard_port_and_cidr() {
        assert!(host_matches_no_proxy("example.com", Some(443), "*"));
        assert!(host_matches_no_proxy(
            "example.com",
            Some(443),
            "example.com"
        ));
        assert!(host_matches_no_proxy(
            "api.example.com",
            Some(443),
            ".example.com"
        ));
        assert!(host_matches_no_proxy(
            "api.example.com",
            Some(443),
            "example.com"
        ));
        assert!(!host_matches_no_proxy(
            "notexample.com",
            Some(443),
            "example.com"
        ));
        assert!(host_matches_no_proxy(
            "example.com",
            Some(8080),
            "example.com:8080"
        ));
        assert!(!host_matches_no_proxy(
            "example.com",
            Some(443),
            "example.com:8080"
        ));
        assert!(host_matches_no_proxy("10.1.2.3", Some(80), "10.0.0.0/8"));
        assert!(!host_matches_no_proxy("11.1.2.3", Some(80), "10.0.0.0/8"));
        assert!(host_matches_no_proxy("::1", Some(80), "[::1]"));
        assert!(!host_matches_no_proxy(
            "example.com",
            Some(443),
            "other.com, api.test"
        ));
    }

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    #[test]
    fn self_proxy_detects_own_listener_port() {
        let proxy: ProxyAddress = "http://127.0.0.1:3128".parse().expect("valid proxy");
        assert!(is_self_proxy(&proxy, &[addr(3128), addr(8081)]));
    }

    #[test]
    fn self_proxy_accepts_different_port_or_host() {
        let other_port: ProxyAddress = "http://127.0.0.1:9999".parse().expect("valid proxy");
        assert!(!is_self_proxy(&other_port, &[addr(3128), addr(8081)]));

        let loopback: ProxyAddress = "http://127.0.0.1:3128".parse().expect("valid proxy");
        let localhost: ProxyAddress = "http://localhost:3128".parse().expect("valid proxy");
        assert!(is_self_proxy(&localhost, &[addr(3128)]));

        let remote: ProxyAddress = "http://10.1.2.3:3128".parse().expect("valid proxy");
        assert!(!is_self_proxy(&remote, &[addr(3128)]));

        let wildcard_listener = SocketAddr::from(([0, 0, 0, 0], 3128));
        assert!(
            is_self_proxy(&loopback, &[wildcard_listener]),
            "a wildcard listener owns the same port on loopback"
        );
    }

    #[test]
    fn read_proxy_env_skips_self_referential_upstream() {
        let lookup = |key: &str| match key {
            "HTTP_PROXY" => Some("http://127.0.0.1:3128".to_string()),
            "ALL_PROXY" => Some("http://127.0.0.1:9999".to_string()),
            _ => None,
        };
        let self_addrs = [addr(3128)];
        let http = read_proxy_env(&["HTTP_PROXY", "http_proxy"], &lookup, &self_addrs);
        assert!(
            http.is_none(),
            "self-referential HTTP_PROXY must be ignored"
        );

        let all = read_proxy_env(&["ALL_PROXY", "all_proxy"], &lookup, &self_addrs);
        assert!(
            all.is_some(),
            "unrelated upstream proxy should still be used"
        );
    }
}

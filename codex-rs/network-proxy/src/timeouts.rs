use std::time::Duration;

/// Maximum time allowed to establish an upstream TCP connection, including the
/// TLS handshake when the upstream is HTTPS.
pub(crate) const UPSTREAM_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum time allowed to receive upstream response headers for a forwarded
/// HTTP request (plain HTTP proxy and MITM inner requests).
pub(crate) const UPSTREAM_RESPONSE_TIMEOUT: Duration = Duration::from_secs(120);

/// Maximum time a CONNECT tunnel may stay idle (no bytes forwarded in either
/// direction) before the proxy closes it.
pub(crate) const TUNNEL_IDLE_TIMEOUT: Duration = Duration::from_secs(300);

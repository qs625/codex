//! Shared proxy-host classification for sandbox network policies.

use std::net::IpAddr;

/// Returns whether a parsed URL host (as returned by `url::Url::host_str()`)
/// is a loopback endpoint.
///
/// `url::Url::host_str()` returns IPv6 literals with brackets (`"[::1]"`), and
/// `Host::parse` preserves that form, so both bracketed and bare IPv6 literals
/// are accepted. Any loopback IPv4 address (`127.0.0.0/8`) is accepted too.
pub fn is_loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let host = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    host.parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::is_loopback_host;

    #[test]
    fn recognizes_loopback_hosts_including_bracketed_ipv6() {
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("LOCALHOST"));
        assert!(is_loopback_host("127.0.0.1"));
        assert!(is_loopback_host("127.0.0.2"));
        assert!(is_loopback_host("::1"));
        assert!(is_loopback_host("[::1]"));
        assert!(!is_loopback_host("example.com"));
        assert!(!is_loopback_host("10.0.0.1"));
        assert!(!is_loopback_host("[2001:db8::1]"));
        assert!(!is_loopback_host(""));
    }
}

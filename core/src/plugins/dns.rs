use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Returns true strictly for globally routable public IP addresses.
/// Blocks loopback, RFC1918 private, link-local, CGNAT (100.64/10), multicast,
/// unspecified, broadcast, documentation, and IPv4-mapped IPv6 private ranges
/// to prevent SSRF and DNS rebinding attacks.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_public_v4(mapped);
            }
            if let Some(compat) = v6.to_ipv4() {
                return is_public_v4(compat);
            }
            is_public_v6(v6)
        }
    }
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _d] = ip.octets();
    if ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_unspecified()
        || ip.is_documentation()
    {
        return false;
    }
    // 0.0.0.0/8 ("this network")
    if a == 0 {
        return false;
    }
    // 100.64.0.0/10 (Carrier-Grade NAT / Tailscale)
    if a == 100 && (64..=127).contains(&b) {
        return false;
    }
    // 192.0.0.0/24 (IETF protocol assignments)
    if a == 192 && b == 0 && c == 0 {
        return false;
    }
    // 192.88.99.0/24 (6to4 relay anycast, deprecated)
    if a == 192 && b == 88 && c == 99 {
        return false;
    }
    // 198.18.0.0/15 (Benchmarking)
    if a == 198 && (b == 18 || b == 19) {
        return false;
    }
    // 240.0.0.0/4 (Reserved)
    if a >= 240 {
        return false;
    }
    true
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    if ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() {
        return false;
    }
    let segs = ip.segments();
    let seg0 = segs[0];
    let seg1 = segs[1];
    // Unique local fc00::/7
    if (seg0 & 0xfe00) == 0xfc00 {
        return false;
    }
    // Link-local fe80::/10
    if (seg0 & 0xffc0) == 0xfe80 {
        return false;
    }
    // Deprecated site-local fec0::/10
    if (seg0 & 0xffc0) == 0xfec0 {
        return false;
    }
    // Discard-only 0100::/64
    if seg0 == 0x0100 && seg1 == 0 && segs[2] == 0 && segs[3] == 0 {
        return false;
    }
    // NAT64 well-known 64:ff9b::/96 and local-use 64:ff9b:1::/48
    if seg0 == 0x0064 && seg1 == 0xff9b {
        return false;
    }
    // SIIT IPv4-translated ::ffff:0:0:0/96
    if seg0 == 0 && seg1 == 0 && segs[2] == 0 && segs[3] == 0 && segs[4] == 0xffff && segs[5] == 0 {
        return false;
    }
    // 6to4 2002::/16 (embeds arbitrary IPv4)
    if seg0 == 0x2002 {
        return false;
    }
    // Teredo 2001::/32, Benchmarking 2001:2::/48, Documentation 2001:db8::/32
    if seg0 == 0x2001 && (seg1 == 0x0000 || seg1 == 0x0002 || seg1 == 0x0db8) {
        return false;
    }
    true
}

pub fn domain_allowed(host: &str, allowed_domains: &[String]) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    allowed_domains.iter().any(|d| d == &lower)
}

/// Resolve hostname and validate that EVERY returned address is a public IP,
/// without domain-list filtering (for general outbound URLs like streams/LX scripts).
pub async fn resolve_public_addrs_any_domain(
    host: &str,
    port: u16,
) -> Result<Vec<SocketAddr>, String> {
    let clean = host.trim().trim_start_matches('[').trim_end_matches(']');
    if clean.is_empty() {
        return Err("PERMISSION_DENIED".into());
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        if !is_public_ip(ip) {
            return Err("PERMISSION_DENIED".into());
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((clean, port))
        .await
        .map_err(|_| "NETWORK_REQUEST_FAILED".to_string())?
        .collect();
    if addrs.is_empty() || addrs.iter().any(|a| !is_public_ip(a.ip())) {
        return Err("PERMISSION_DENIED".into());
    }
    Ok(addrs)
}

/// Returns true for IP addresses safe for proxied audio streaming:
/// allows globally routable public IPs plus Clash/Surge/Mihomo Fake-IP (`198.18.0.0/15`)
/// and Tailscale/CGNAT (`100.64.0.0/10`), while still blocking loopback, RFC1918 private,
/// link-local/cloud metadata, and other non-routable ranges.
pub fn is_safe_stream_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_safe_stream_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_safe_stream_v4(mapped);
            }
            if let Some(compat) = v6.to_ipv4() {
                return is_safe_stream_v4(compat);
            }
            is_public_v6(v6)
        }
    }
}

fn is_safe_stream_v4(ip: Ipv4Addr) -> bool {
    let [a, b, _c, _d] = ip.octets();
    // Allow Clash/Surge/Mihomo Fake-IP (198.18.0.0/15) and Tailscale/CGNAT (100.64.0.0/10)
    if (a == 198 && (b == 18 || b == 19)) || (a == 100 && (64..=127).contains(&b)) {
        return true;
    }
    is_public_v4(ip)
}

/// Resolve hostname for audio streaming and validate that EVERY returned address passes
/// `is_safe_stream_ip` (allowing Fake-IP/CGNAT while blocking loopback, RFC1918, and link-local/metadata).
pub async fn resolve_stream_addrs(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let clean = host.trim().trim_start_matches('[').trim_end_matches(']');
    if clean.is_empty() {
        return Err("PERMISSION_DENIED".into());
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        if !is_safe_stream_ip(ip) {
            return Err("PERMISSION_DENIED".into());
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((clean, port))
        .await
        .map_err(|_| "NETWORK_REQUEST_FAILED".to_string())?
        .collect();
    if addrs.is_empty() || addrs.iter().any(|a| !is_safe_stream_ip(a.ip())) {
        return Err("PERMISSION_DENIED".into());
    }
    Ok(addrs)
}

/// Resolve hostname and validate that EVERY returned address is a public IP.
/// The caller pins these exact addresses to the HTTP socket so there is no second DNS lookup.
pub async fn resolve_public_addrs(
    host: &str,
    port: u16,
    allowed_domains: &[String],
) -> Result<Vec<SocketAddr>, String> {
    if !domain_allowed(host, allowed_domains) {
        return Err("PERMISSION_DENIED".into());
    }
    resolve_public_addrs_any_domain(host, port).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_private_loopback_cgnat_and_mapped_ipv6() {
        assert!(!is_public_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("172.16.5.1".parse().unwrap()));
        assert!(!is_public_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_public_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_public_ip("100.64.0.1".parse().unwrap()));
        assert!(!is_public_ip("192.88.99.1".parse().unwrap()));
        assert!(!is_public_ip("::1".parse().unwrap()));
        assert!(!is_public_ip("::127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("fe80::1".parse().unwrap()));
        assert!(!is_public_ip("fec0::1".parse().unwrap()));
        assert!(!is_public_ip("fd00::1".parse().unwrap()));
        assert!(!is_public_ip("64:ff9b::127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("2002:7f00:0001::1".parse().unwrap()));
        assert!(!is_public_ip("2001:0::1".parse().unwrap()));
        assert!(!is_public_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_public_ip("::ffff:10.0.0.1".parse().unwrap()));

        assert!(is_public_ip("1.1.1.1".parse().unwrap()));
        assert!(is_public_ip("8.8.8.8".parse().unwrap()));
        assert!(is_public_ip("2606:4700:4700::1111".parse().unwrap()));
    }

    #[test]
    fn stream_ip_allows_fake_ip_and_cgnat_while_blocking_private_and_loopback() {
        assert!(is_safe_stream_ip("198.18.0.1".parse().unwrap()));
        assert!(is_safe_stream_ip("198.19.255.254".parse().unwrap()));
        assert!(is_safe_stream_ip("100.64.0.1".parse().unwrap()));
        assert!(is_safe_stream_ip("100.127.255.254".parse().unwrap()));
        assert!(is_safe_stream_ip("1.1.1.1".parse().unwrap()));
        assert!(is_safe_stream_ip("2606:4700:4700::1111".parse().unwrap()));

        assert!(!is_safe_stream_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_safe_stream_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_safe_stream_ip("172.16.0.1".parse().unwrap()));
        assert!(!is_safe_stream_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_safe_stream_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_safe_stream_ip("::1".parse().unwrap()));
        assert!(!is_safe_stream_ip("fe80::1".parse().unwrap()));
        assert!(!is_safe_stream_ip("fc00::1".parse().unwrap()));
        assert!(!is_safe_stream_ip("fd12::1".parse().unwrap()));
        assert!(!is_safe_stream_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_safe_stream_ip(
            "::ffff:169.254.169.254".parse().unwrap()
        ));
    }
}

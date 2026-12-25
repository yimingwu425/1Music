use futures_util::StreamExt;
use reqwest::redirect::Policy;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

const MAX_SANDBOX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_SANDBOX_REDIRECTS: usize = 4;

/// Returns true for IP addresses safe for sandboxed LX music source HTTP requests.
/// Blocks loopback (127/8, ::1), RFC1918 private (10/8, 172.16/12, 192.168/16),
/// link-local/metadata (169.254/16, fe80::/10), and IPv6 ULA (fc00::/7), while
/// permitting Clash/Surge/Mihomo Fake-IP TUN (198.18.0.0/15) and Tailscale/CGNAT
/// (100.64.0.0/10).
fn is_safe_sandbox_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_safe_sandbox_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_safe_sandbox_v4(mapped);
            }
            if let Some(compat) = v6.to_ipv4() {
                return is_safe_sandbox_v4(compat);
            }
            is_safe_sandbox_v6(v6)
        }
    }
}

fn is_safe_sandbox_v4(ip: Ipv4Addr) -> bool {
    let [a, _b, _c, _d] = ip.octets();
    if ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_unspecified()
    {
        return false;
    }
    // 0.0.0.0/8 ("this network") and 240.0.0.0/4 (reserved)
    if a == 0 || a >= 240 {
        return false;
    }
    true
}

fn is_safe_sandbox_v6(ip: Ipv6Addr) -> bool {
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
    true
}

fn is_blocked_literal_host(url: &url::Url) -> bool {
    match url.host() {
        None => true,
        Some(url::Host::Ipv4(v4)) => !is_safe_sandbox_v4(v4),
        Some(url::Host::Ipv6(v6)) => !is_safe_sandbox_ip(IpAddr::V6(v6)),
        Some(url::Host::Domain(domain)) => {
            let clean = domain.trim().trim_end_matches('.').to_ascii_lowercase();
            if clean.is_empty()
                || clean == "localhost"
                || clean.ends_with(".localhost")
                || clean.ends_with(".local")
                || clean.ends_with(".internal")
            {
                return true;
            }
            if let Ok(ip) = clean.parse::<IpAddr>() {
                return !is_safe_sandbox_ip(ip);
            }
            false
        }
    }
}

fn has_system_proxy() -> bool {
    [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ]
    .iter()
    .any(|key| {
        std::env::var(key)
            .ok()
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    })
}

async fn resolve_sandbox_addrs(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let clean = host.trim().trim_start_matches('[').trim_end_matches(']');
    if clean.is_empty() {
        return Err("missing host".into());
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        if !is_safe_sandbox_ip(ip) {
            return Err("private/local host blocked".into());
        }
        return Ok(vec![SocketAddr::new(ip, port)]);
    }
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((clean, port))
        .await
        .map_err(|e| e.to_string())?
        .collect();
    if addrs.is_empty() || addrs.iter().any(|a| !is_safe_sandbox_ip(a.ip())) {
        return Err("private/local host blocked".into());
    }
    Ok(addrs)
}

#[derive(Debug, Deserialize)]
struct JsHttpOptions {
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    timeout: Option<u64>,
    #[serde(default)]
    headers: Option<HashMap<String, JsonValue>>,
    #[serde(default)]
    body: Option<JsonValue>,
    #[serde(default)]
    form: Option<HashMap<String, JsonValue>>,
    #[serde(default, rename = "formData")]
    form_data: Option<HashMap<String, JsonValue>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct JsHttpResult {
    status_code: u16,
    status_message: String,
    headers: HashMap<String, String>,
    body: String,
    error: Option<String>,
}

fn error_result(msg: impl Into<String>) -> String {
    serde_json::to_string(&JsHttpResult {
        status_code: 0,
        status_message: String::new(),
        headers: HashMap::new(),
        body: String::new(),
        error: Some(msg.into()),
    })
    .unwrap_or_default()
}

pub(super) async fn execute_http_request(
    _client: Client,
    raw_url: String,
    options_json: String,
) -> String {
    let parsed_opts: JsHttpOptions = serde_json::from_str(&options_json).unwrap_or(JsHttpOptions {
        method: None,
        timeout: None,
        headers: None,
        body: None,
        form: None,
        form_data: None,
    });

    let Ok(mut url) = url::Url::parse(&raw_url) else {
        return error_result(format!("invalid URL: {raw_url}"));
    };
    if !matches!(url.scheme(), "http" | "https") {
        tracing::debug!(url = %raw_url, "sandbox blocked non-http(s) request");
        return error_result(format!("unsupported URL scheme: {raw_url}"));
    }

    let method = parsed_opts
        .method
        .as_deref()
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let mut req_method =
        reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let timeout_ms = parsed_opts.timeout.unwrap_or(5_000).clamp(1_000, 6_000);

    let mut header_pairs: Vec<(String, String)> = Vec::new();
    let mut has_ua = false;
    if let Some(hdrs) = parsed_opts.headers {
        for (k, v) in hdrs {
            if k.eq_ignore_ascii_case("user-agent") {
                has_ua = true;
            }
            let val_str = match v {
                JsonValue::String(s) => s,
                other => other.to_string(),
            };
            header_pairs.push((k, val_str));
        }
    }
    if !has_ua {
        header_pairs.push((
            "User-Agent".to_string(),
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36".to_string(),
        ));
    }

    let form_pairs: Option<Vec<(String, String)>> =
        parsed_opts.form.or(parsed_opts.form_data).map(|form| {
            form.into_iter()
                .map(|(k, v)| {
                    let s = match v {
                        JsonValue::String(st) => st,
                        other => other.to_string(),
                    };
                    (k, s)
                })
                .collect()
        });

    let use_system_proxy = has_system_proxy();

    for hop in 0..=MAX_SANDBOX_REDIRECTS {
        if !matches!(url.scheme(), "http" | "https") {
            return error_result("unsupported redirect URL scheme");
        }
        if is_blocked_literal_host(&url) {
            tracing::warn!(url = %url, "sandbox blocked non-public literal host");
            return error_result("private/local host blocked in sandbox");
        }
        let Some(host) = url.host_str() else {
            return error_result("missing host in URL");
        };
        let clean_host = host.trim_start_matches('[').trim_end_matches(']');
        let port = url.port_or_known_default().unwrap_or(443);

        let hop_client = if use_system_proxy {
            match Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(3))
                .timeout(Duration::from_millis(timeout_ms))
                .build()
            {
                Ok(c) => c,
                Err(e) => return error_result(e.to_string()),
            }
        } else {
            let pinned = match resolve_sandbox_addrs(clean_host, port).await {
                Ok(addrs) => addrs,
                Err(reason) => {
                    tracing::warn!(url = %url, reason = %reason, "sandbox blocked non-public SSRF target");
                    return error_result("private/local host blocked in sandbox");
                }
            };
            match Client::builder()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(3))
                .timeout(Duration::from_millis(timeout_ms))
                .resolve_to_addrs(clean_host, &pinned)
                .build()
            {
                Ok(c) => c,
                Err(e) => return error_result(e.to_string()),
            }
        };

        let mut builder = hop_client.request(req_method.clone(), url.clone());
        for (k, v) in &header_pairs {
            builder = builder.header(k.as_str(), v.as_str());
        }
        if hop == 0 {
            if let Some(ref pairs) = form_pairs {
                builder = builder.form(pairs);
            } else if let Some(ref body) = parsed_opts.body {
                match body {
                    JsonValue::String(s) => {
                        builder = builder.body(s.clone());
                    }
                    other => {
                        builder = builder.json(other);
                    }
                }
            }
        }

        let resp = match builder.send().await {
            Ok(r) => r,
            Err(e) => return error_result(e.to_string()),
        };

        let status = resp.status();
        if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_SANDBOX_REDIRECTS {
                return error_result("too many redirects");
            }
            let Some(loc) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
            else {
                return error_result("invalid redirect location");
            };
            let Ok(next) = url.join(loc) else {
                return error_result("invalid redirect URL");
            };
            if status.as_u16() == 303 {
                req_method = reqwest::Method::GET;
            }
            url = next;
            continue;
        }

        let mut headers = HashMap::new();
        for (k, v) in resp.headers() {
            if let Ok(vs) = v.to_str() {
                headers.insert(k.as_str().to_ascii_lowercase(), vs.to_string());
            }
        }

        let mut body_bytes = Vec::new();
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            match chunk {
                Ok(c) => {
                    if body_bytes.len() + c.len() > MAX_SANDBOX_HTTP_BODY_BYTES {
                        let remain = MAX_SANDBOX_HTTP_BODY_BYTES - body_bytes.len();
                        body_bytes.extend_from_slice(&c[..remain]);
                        break;
                    }
                    body_bytes.extend_from_slice(&c);
                }
                Err(e) => {
                    return serde_json::to_string(&JsHttpResult {
                        status_code: status.as_u16(),
                        status_message: String::new(),
                        headers,
                        body: String::new(),
                        error: Some(e.to_string()),
                    })
                    .unwrap_or_default();
                }
            }
        }

        return serde_json::to_string(&JsHttpResult {
            status_code: status.as_u16(),
            status_message: status.canonical_reason().unwrap_or("").to_string(),
            headers,
            body: String::from_utf8_lossy(&body_bytes).into_owned(),
            error: None,
        })
        .unwrap_or_default();
    }

    error_result("too many redirects")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_fake_ip_and_cgnat_while_blocking_private_loopback_and_metadata() {
        // Allowed: Clash/Surge/Mihomo Fake-IP TUN and Tailscale/CGNAT + public IPs
        assert!(is_safe_sandbox_ip("198.18.0.1".parse().unwrap()));
        assert!(is_safe_sandbox_ip("198.19.255.254".parse().unwrap()));
        assert!(is_safe_sandbox_ip("100.64.0.1".parse().unwrap()));
        assert!(is_safe_sandbox_ip("100.127.255.1".parse().unwrap()));
        assert!(is_safe_sandbox_ip("1.1.1.1".parse().unwrap()));
        assert!(is_safe_sandbox_ip("2606:4700:4700::1111".parse().unwrap()));

        // Blocked: loopback, RFC1918 private, link-local/metadata, ULA, IPv4-mapped private
        assert!(!is_safe_sandbox_ip("127.0.0.1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("10.0.0.1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("172.16.0.1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("192.168.1.1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("169.254.169.254".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("::1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("fe80::1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("fc00::1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("fd12:3456::1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("::ffff:127.0.0.1".parse().unwrap()));
        assert!(!is_safe_sandbox_ip("::ffff:192.168.0.1".parse().unwrap()));
    }

    #[test]
    fn literal_host_check_blocks_local_targets_and_allows_public_and_fake_ip() {
        assert!(is_blocked_literal_host(
            &url::Url::parse("http://localhost:8080/api").unwrap()
        ));
        assert!(is_blocked_literal_host(
            &url::Url::parse("http://127.0.0.1/secret").unwrap()
        ));
        assert!(is_blocked_literal_host(
            &url::Url::parse("http://169.254.169.254/latest/meta-data").unwrap()
        ));
        assert!(is_blocked_literal_host(
            &url::Url::parse("http://[::1]:3000/").unwrap()
        ));
        assert!(!is_blocked_literal_host(
            &url::Url::parse("https://api.example.com/url").unwrap()
        ));
        assert!(!is_blocked_literal_host(
            &url::Url::parse("http://198.18.0.5/url").unwrap()
        ));
    }
}

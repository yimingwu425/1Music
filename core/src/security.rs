use axum::extract::{Request, State};
use axum::http::header::{self, HeaderName, HeaderValue};
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::json;
use std::net::IpAddr;
use std::sync::Arc;
use tower_http::cors::{AllowOrigin, CorsLayer};
use url::{Host, Url};

/// Strict Content-Security-Policy applied to both Tauri config and HTTP responses
/// from the embedded local server.
///
/// - `script-src 'self'` blocks inline scripts and third-party JS injection.
/// - `media-src 'self' blob:` works because audio playback is proxied through `/api/stream/{token}`.
/// - `img-src` allows remote album cover art from music CDNs.
pub const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' https: http: data: blob:; media-src 'self' blob:; connect-src 'self' http://127.0.0.1:* http://localhost:*; font-src 'self' data:; object-src 'none'; base-uri 'self'; frame-ancestors 'none'; form-action 'self'";

#[derive(Clone, Debug, Default)]
pub struct OpenApiSecurity {
    pub token: Option<String>,
    pub allowed_origins: Arc<Vec<String>>,
}

/// Generate a cryptographically random 192-bit hex token for local API auth.
pub fn generate_session_token() -> String {
    let mut bytes = [0u8; 24];
    if getrandom::getrandom(&mut bytes).is_ok() {
        hex::encode(bytes)
    } else {
        format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        )
    }
}

/// Normalize an HTTP(S)/Tauri origin string (e.g., strips trailing `/` and normalizes host case).
pub fn normalize_origin(raw: &str) -> Option<String> {
    let parsed = Url::parse(raw.trim()).ok()?;
    match parsed.scheme() {
        "http" | "https" => Some(parsed.origin().ascii_serialization()),
        "tauri" => parsed
            .host_str()
            .map(|h| format!("tauri://{}", h.to_ascii_lowercase())),
        _ => None,
    }
}

/// Returns `true` only for loopback HTTP(S) origins and Tauri's internal origins.
pub fn is_allowed_local_origin(origin: &str) -> bool {
    let Ok(parsed) = Url::parse(origin) else {
        return false;
    };
    let scheme = parsed.scheme();
    if scheme == "tauri" {
        return matches!(parsed.host(), Some(Host::Domain("localhost")));
    }
    if scheme != "http" && scheme != "https" {
        return false;
    }
    match parsed.host() {
        Some(Host::Domain(domain)) => {
            domain.eq_ignore_ascii_case("localhost")
                || domain.eq_ignore_ascii_case("tauri.localhost")
        }
        Some(Host::Ipv4(ip)) => ip.is_loopback(),
        Some(Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Returns `true` if the HTTP `Host` header targets loopback (`127.0.0.1`, `localhost`, `[::1]`)
/// or Tauri's local host, protecting against DNS rebinding attacks.
pub fn is_allowed_loopback_host(host_header: &str) -> bool {
    let trimmed = host_header.trim();
    if trimmed.is_empty() {
        return false;
    }
    // Strip optional `:port` while preserving bracketed IPv6 literals like `[::1]:18473`.
    let host_only = if let Some(rest) = trimmed.strip_prefix('[') {
        let Some((ipv6, suffix)) = rest.split_once(']') else {
            return false;
        };
        if !suffix.is_empty() {
            let Some(port) = suffix.strip_prefix(':') else {
                return false;
            };
            if port.parse::<u16>().is_err() {
                return false;
            }
        }
        ipv6
    } else if let Some((h, port)) = trimmed.rsplit_once(':') {
        if port.parse::<u16>().is_err() {
            return false;
        }
        h
    } else {
        trimmed
    };

    if host_only.eq_ignore_ascii_case("localhost")
        || host_only.eq_ignore_ascii_case("tauri.localhost")
    {
        return true;
    }
    host_only
        .parse::<IpAddr>()
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

pub fn is_origin_permitted(origin: &str, extra_allowed: &[String]) -> bool {
    if is_allowed_local_origin(origin) {
        return true;
    }
    let normalized = normalize_origin(origin);
    extra_allowed.iter().any(|allowed| {
        allowed == origin
            || normalized
                .as_deref()
                .zip(normalize_origin(allowed).as_deref())
                .map(|(a, b)| a == b)
                .unwrap_or(false)
    })
}

pub fn build_cors_layer(extra_allowed: Arc<Vec<String>>) -> CorsLayer {
    let x_api_token = HeaderName::from_static("x-api-token");
    let last_event_id = HeaderName::from_static("last-event-id");
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(move |origin: &HeaderValue, _| {
            origin
                .to_str()
                .map(|s| is_origin_permitted(s, &extra_allowed))
                .unwrap_or(false)
        }))
        .allow_methods([
            Method::GET,
            Method::HEAD,
            Method::POST,
            Method::PUT,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            header::CONTENT_TYPE,
            header::AUTHORIZATION,
            header::CACHE_CONTROL,
            header::RANGE,
            x_api_token,
            last_event_id,
        ])
        .expose_headers([
            header::CONTENT_RANGE,
            header::CONTENT_LENGTH,
            header::ACCEPT_RANGES,
            header::CONTENT_TYPE,
        ])
}

/// Attach CSP and standard hardening headers to HTTP responses from the main server.
pub async fn security_headers_middleware(req: Request, next: Next) -> Response {
    let is_stream = req.uri().path().starts_with("/api/stream/");
    let mut resp = next.run(req).await;
    let headers = resp.headers_mut();
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(CONTENT_SECURITY_POLICY),
    );
    if !is_stream {
        headers.insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );
    }
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    resp
}

/// Block untrusted origins, cross-site browser requests, and DNS rebinding on the local control API.
pub async fn local_origin_guard_middleware(req: Request, next: Next) -> Response {
    if req.method() == Method::OPTIONS || req.uri().path() == "/api/health" {
        return next.run(req).await;
    }

    if let Some(host) = req.headers().get(header::HOST) {
        let host_ok = host.to_str().map(is_allowed_loopback_host).unwrap_or(false);
        if !host_ok {
            tracing::warn!(
                path = %req.uri().path(),
                host = ?host,
                "blocked non-loopback Host header on local API (DNS rebinding guard)"
            );
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "forbidden host" })),
            )
                .into_response();
        }
    }

    let mut trusted_origin_verified = false;
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        let allowed = origin
            .to_str()
            .map(is_allowed_local_origin)
            .unwrap_or(false);
        if !allowed {
            tracing::warn!(
                path = %req.uri().path(),
                origin = ?origin,
                "blocked cross-origin request to local API"
            );
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "forbidden origin" })),
            )
                .into_response();
        }
        trusted_origin_verified = true;
    }

    if !trusted_origin_verified {
        if let Some(sec_fetch_site) = req
            .headers()
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
        {
            if sec_fetch_site.eq_ignore_ascii_case("cross-site") {
                tracing::warn!(
                    path = %req.uri().path(),
                    sec_fetch_site,
                    "blocked cross-site browser request to local API"
                );
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "cross-site request blocked" })),
                )
                    .into_response();
            }
        }
    }

    next.run(req).await
}

pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn extract_query_token(query: Option<&str>) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "token" && !v.is_empty() {
                return Some(
                    percent_encoding::percent_decode_str(v)
                        .decode_utf8_lossy()
                        .into_owned(),
                );
            }
        }
    }
    None
}

fn extract_bearer_token(auth_header: &str) -> Option<String> {
    let (scheme, rest) = auth_header.trim().split_once(char::is_whitespace)?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn extract_request_token(req: &Request) -> Option<String> {
    if let Some(auth) = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(token) = extract_bearer_token(auth) {
            return Some(token);
        }
    }

    if let Some(token) = req
        .headers()
        .get("x-api-token")
        .and_then(|v| v.to_str().ok())
    {
        let trimmed = token.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    extract_query_token(req.uri().query())
}

/// Guard the LX-compatible Open API with Host validation, Origin validation, and optional token auth.
pub async fn openapi_guard_middleware(
    State(sec): State<OpenApiSecurity>,
    req: Request,
    next: Next,
) -> Response {
    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }

    if let Some(host) = req.headers().get(header::HOST) {
        let host_ok = host.to_str().map(is_allowed_loopback_host).unwrap_or(false);
        if !host_ok {
            tracing::warn!(
                path = %req.uri().path(),
                host = ?host,
                "blocked non-loopback Host header on Open API (DNS rebinding guard)"
            );
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "forbidden host" })),
            )
                .into_response();
        }
    }

    let mut trusted_origin_verified = false;
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        let allowed = origin
            .to_str()
            .map(|s| is_origin_permitted(s, &sec.allowed_origins))
            .unwrap_or(false);
        if !allowed {
            tracing::warn!(
                path = %req.uri().path(),
                origin = ?origin,
                "blocked untrusted origin on Open API"
            );
            return (
                StatusCode::FORBIDDEN,
                Json(json!({ "error": "forbidden origin" })),
            )
                .into_response();
        }
        trusted_origin_verified = true;
    }

    if !trusted_origin_verified {
        if let Some(sec_fetch_site) = req
            .headers()
            .get("sec-fetch-site")
            .and_then(|v| v.to_str().ok())
        {
            if sec_fetch_site.eq_ignore_ascii_case("cross-site") {
                tracing::warn!(
                    path = %req.uri().path(),
                    sec_fetch_site,
                    "blocked cross-site request on Open API"
                );
                return (
                    StatusCode::FORBIDDEN,
                    Json(json!({ "error": "cross-site request blocked" })),
                )
                    .into_response();
            }
        }
    }

    if let Some(ref expected) = sec.token {
        let provided = extract_request_token(&req);
        let valid = provided
            .as_deref()
            .map(|tok| constant_time_eq(tok.as_bytes(), expected.as_bytes()))
            .unwrap_or(false);
        if !valid {
            tracing::warn!(
                path = %req.uri().path(),
                "rejected unauthorized Open API request"
            );
            return (
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "unauthorized: valid Open API token required" })),
            )
                .into_response();
        }
    }

    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_loopback_and_tauri_origins() {
        assert!(is_allowed_local_origin("http://127.0.0.1:18473"));
        assert!(is_allowed_local_origin("http://127.0.0.1"));
        assert!(is_allowed_local_origin("http://localhost:5173"));
        assert!(is_allowed_local_origin("https://localhost:5173"));
        assert!(is_allowed_local_origin("http://[::1]:23330"));
        assert!(is_allowed_local_origin("tauri://localhost"));
        assert!(is_allowed_local_origin("http://tauri.localhost"));
        assert!(is_allowed_local_origin("https://tauri.localhost"));

        assert!(!is_allowed_local_origin("https://evil.example"));
        assert!(!is_allowed_local_origin("http://127.0.0.1.evil.example"));
        assert!(!is_allowed_local_origin("http://localhost.evil.example"));
        assert!(!is_allowed_local_origin("http://192.168.1.10:8080"));
        assert!(!is_allowed_local_origin("null"));
        assert!(!is_allowed_local_origin("file:///etc/passwd"));
    }

    #[test]
    fn validates_loopback_host_header_against_dns_rebinding() {
        assert!(is_allowed_loopback_host("127.0.0.1"));
        assert!(is_allowed_loopback_host("127.0.0.1:18473"));
        assert!(is_allowed_loopback_host("localhost:5173"));
        assert!(is_allowed_loopback_host("[::1]:23330"));
        assert!(is_allowed_loopback_host("[::1]"));
        assert!(is_allowed_loopback_host("tauri.localhost"));

        assert!(!is_allowed_loopback_host("rebind.evil.example:18473"));
        assert!(!is_allowed_loopback_host("127.0.0.1.evil.example:18473"));
        assert!(!is_allowed_loopback_host("192.168.1.5:18473"));
        assert!(!is_allowed_loopback_host(""));
    }

    #[test]
    fn normalizes_extra_allowed_origins() {
        let extra = vec!["https://MyApp.example/".to_string()];
        assert!(is_origin_permitted("https://myapp.example", &extra));
        assert!(!is_origin_permitted("https://other.example", &extra));
    }

    #[test]
    fn extracts_case_insensitive_bearer_token() {
        assert_eq!(extract_bearer_token("Bearer abc"), Some("abc".into()));
        assert_eq!(extract_bearer_token("BEARER  xyz "), Some("xyz".into()));
        assert_eq!(extract_bearer_token("bearer tok123"), Some("tok123".into()));
        assert_eq!(extract_bearer_token("Basic abc"), None);
        assert_eq!(extract_bearer_token("Bearer "), None);
    }

    #[test]
    fn constant_time_comparison_behaves_correctly() {
        assert!(constant_time_eq(b"secret-123", b"secret-123"));
        assert!(!constant_time_eq(b"secret-123", b"secret-124"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }

    #[test]
    fn query_token_extraction_works() {
        assert_eq!(
            extract_query_token(Some("filter=status&token=abc123")),
            Some("abc123".to_string())
        );
        assert_eq!(extract_query_token(Some("filter=status")), None);
        assert_eq!(extract_query_token(Some("token=")), None);
        assert_eq!(extract_query_token(None), None);
    }
}

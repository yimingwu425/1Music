use crate::local_library::serve_local_audio_file_with_method;
use crate::plugins::dns::{is_safe_stream_ip, resolve_stream_addrs};
use crate::sync_util::RwLockExt;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use reqwest::redirect::Policy;
use reqwest::Client;
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use uuid::Uuid;

const MAX_PROXY_ENTRIES: usize = 32;
const MAX_STREAM_REDIRECTS: usize = 5;

const FORBIDDEN_STREAM_HEADERS: &[&str] = &[
    "host",
    "cookie",
    "authorization",
    "proxy-authorization",
    "connection",
    "transfer-encoding",
    "content-length",
    "x-api-token",
    "x-forwarded-for",
    "x-real-ip",
];

#[derive(Debug, Clone)]
pub enum ProxyTarget {
    Remote {
        upstream_url: String,
        content_type: Option<String>,
        referer: Option<String>,
        headers: HashMap<String, String>,
        strict_ssrf: bool,
    },
    LocalFile {
        path: PathBuf,
    },
}

#[derive(Default)]
struct ProxyStore {
    entries: HashMap<String, ProxyTarget>,
    order: VecDeque<String>,
}

pub struct StreamProxy {
    client: Client,
    no_redirect_client: Client,
    store: RwLock<ProxyStore>,
}

impl StreamProxy {
    pub fn new(client: Client) -> Arc<Self> {
        let no_redirect_client = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(8))
            .read_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(8)
            .build()
            .unwrap_or_else(|_| client.clone());
        Arc::new(Self {
            client,
            no_redirect_client,
            store: RwLock::new(ProxyStore::default()),
        })
    }

    pub fn register(
        &self,
        upstream_url: String,
        content_type: Option<String>,
        referer: Option<String>,
    ) -> String {
        self.register_with_headers(upstream_url, content_type, referer, HashMap::new(), false)
    }

    pub fn register_with_headers(
        &self,
        upstream_url: String,
        content_type: Option<String>,
        referer: Option<String>,
        headers: HashMap<String, String>,
        strict_ssrf: bool,
    ) -> String {
        self.insert_target(ProxyTarget::Remote {
            upstream_url,
            content_type,
            referer,
            headers,
            strict_ssrf,
        })
    }

    pub fn register_local_file(&self, path: PathBuf) -> String {
        self.insert_target(ProxyTarget::LocalFile { path })
    }

    fn insert_target(&self, target: ProxyTarget) -> String {
        let token = Uuid::new_v4().simple().to_string();
        let mut store = self.store.write_or_recover();
        while store.entries.len() >= MAX_PROXY_ENTRIES {
            if let Some(oldest) = store.order.pop_front() {
                store.entries.remove(&oldest);
            } else {
                break;
            }
        }
        store.entries.insert(token.clone(), target);
        store.order.push_back(token.clone());
        token
    }

    pub fn get(&self, token: &str) -> Option<ProxyTarget> {
        self.store.read_or_recover().entries.get(token).cloned()
    }
}

const DEFAULT_STREAM_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

const TRUSTED_OFFICIAL_CDN_SUFFIXES: &[&str] = &[
    ".126.net",
    ".music.163.com",
    ".qqmusic.qq.com",
    ".tc.qq.com",
    ".kuwo.cn",
    ".kugou.com",
    ".migu.cn",
    ".bilivideo.com",
    ".gtimg.cn",
    ".googlevideo.com",
    ".ytimg.com",
];

fn is_trusted_official_cdn_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    TRUSTED_OFFICIAL_CDN_SUFFIXES
        .iter()
        .any(|suffix| lower.ends_with(suffix) && lower.len() > suffix.len())
}

fn has_system_proxy_env() -> bool {
    const VARS: &[&str] = &[
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ];
    VARS.iter().any(|k| {
        std::env::var(k)
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    })
}

fn is_obviously_unsafe_host(host: &str) -> bool {
    let clean = host
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_ascii_lowercase();
    if clean.is_empty()
        || clean == "localhost"
        || clean.ends_with(".localhost")
        || clean.ends_with(".local")
        || clean.ends_with(".internal")
    {
        return true;
    }
    if let Ok(ip) = clean.parse::<IpAddr>() {
        return !is_safe_stream_ip(ip);
    }
    false
}

pub fn sniff_audio_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 4 && &bytes[0..4] == b"fLaC" {
        return Some("audio/flac");
    }
    if bytes.len() >= 3 && &bytes[0..3] == b"ID3" {
        return Some("audio/mpeg");
    }
    if bytes.len() >= 2 && bytes[0] == 0xFF && (bytes[1] & 0xE0) == 0xE0 {
        return Some("audio/mpeg");
    }
    if bytes.len() >= 8 && &bytes[4..8] == b"ftyp" {
        return Some("audio/mp4");
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"OggS" {
        return Some("audio/ogg");
    }
    if bytes.len() >= 4 && &bytes[0..4] == b"RIFF" {
        return Some("audio/wav");
    }
    if bytes.len() >= 4 && bytes[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return Some("audio/webm");
    }
    None
}

fn is_audio_content_type(ct: &str) -> bool {
    ct.trim().to_ascii_lowercase().starts_with("audio/")
}

fn mime_from_url_extension(url: &str) -> Option<&'static str> {
    let parsed = url::Url::parse(url).ok()?;
    let path = parsed.path().to_ascii_lowercase();
    if path.ends_with(".flac") {
        Some("audio/flac")
    } else if path.ends_with(".mp3") {
        Some("audio/mpeg")
    } else if path.ends_with(".m4a") || path.ends_with(".mp4") {
        Some("audio/mp4")
    } else if path.ends_with(".aac") {
        Some("audio/aac")
    } else if path.ends_with(".ogg") || path.ends_with(".opus") {
        Some("audio/ogg")
    } else if path.ends_with(".wav") {
        Some("audio/wav")
    } else if path.ends_with(".webm") {
        Some("audio/webm")
    } else {
        None
    }
}

fn apply_stream_headers(
    mut req: reqwest::RequestBuilder,
    headers: &HashMap<String, String>,
    referer: Option<&str>,
    range_header: Option<&str>,
) -> reqwest::RequestBuilder {
    let has_ua = headers.keys().any(|k| k.eq_ignore_ascii_case("user-agent"));
    if !has_ua {
        req = req.header("User-Agent", DEFAULT_STREAM_UA);
    }
    let has_referer = headers.keys().any(|k| k.eq_ignore_ascii_case("referer"));
    for (k, v) in headers {
        let lower = k.to_ascii_lowercase();
        if !FORBIDDEN_STREAM_HEADERS.contains(&lower.as_str()) {
            req = req.header(k.as_str(), v.as_str());
        }
    }
    if !has_referer {
        if let Some(r) = referer {
            req = req.header("Referer", r);
        }
    }
    if let Some(range) = range_header {
        req = req.header("Range", range);
    }
    req
}

async fn send_pinned_public_stream(
    no_redirect_client: &Client,
    method: reqwest::Method,
    initial_url: &str,
    headers: &HashMap<String, String>,
    referer: Option<&str>,
    range_header: Option<&str>,
) -> Result<reqwest::Response, (StatusCode, String)> {
    let mut url = url::Url::parse(initial_url).map_err(|_| {
        (
            StatusCode::BAD_REQUEST,
            "invalid upstream stream url".into(),
        )
    })?;
    let proxy_active = has_system_proxy_env();

    for hop in 0..=MAX_STREAM_REDIRECTS {
        if !matches!(url.scheme(), "https" | "http") {
            return Err((StatusCode::FORBIDDEN, "unsupported stream scheme".into()));
        }
        let host = url
            .host_str()
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "missing stream host".into()))?;
        if is_obviously_unsafe_host(host) {
            return Err((
                StatusCode::FORBIDDEN,
                "stream host blocked by SSRF guard".into(),
            ));
        }

        // Use proxy-aware stream client (no total timeout, hop-by-hop redirect validation)
        // for trusted music CDNs (both HTTPS & HTTP) and whenever a system proxy is active.
        let resp = if is_trusted_official_cdn_host(host) || proxy_active {
            let req = apply_stream_headers(
                no_redirect_client.request(method.clone(), url.clone()),
                headers,
                referer,
                range_header,
            );
            req.send().await.map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("upstream stream error: {}", e.without_url()),
                )
            })?
        } else {
            let port = url.port_or_known_default().unwrap_or(443);
            let pinned = resolve_stream_addrs(host, port).await.map_err(|_| {
                (
                    StatusCode::FORBIDDEN,
                    "stream host blocked by SSRF guard".into(),
                )
            })?;

            let pinned_client = Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .read_timeout(Duration::from_secs(30))
                .resolve_to_addrs(host, &pinned)
                .build()
                .map_err(|e| {
                    (
                        StatusCode::BAD_GATEWAY,
                        format!("stream client error: {}", e.without_url()),
                    )
                })?;

            let req = apply_stream_headers(
                pinned_client.request(method.clone(), url.clone()),
                headers,
                referer,
                range_header,
            );

            req.send().await.map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("upstream stream error: {}", e.without_url()),
                )
            })?
        };

        if matches!(resp.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
            if hop >= MAX_STREAM_REDIRECTS {
                return Err((StatusCode::BAD_GATEWAY, "too many stream redirects".into()));
            }
            let loc = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| (StatusCode::BAD_GATEWAY, "invalid stream redirect".into()))?;
            url = url.join(loc).map_err(|_| {
                (
                    StatusCode::BAD_GATEWAY,
                    "invalid stream redirect target".into(),
                )
            })?;
            continue;
        }
        return Ok(resp);
    }

    Err((StatusCode::BAD_GATEWAY, "too many stream redirects".into()))
}

pub async fn stream_handler(
    State(proxy): State<Arc<StreamProxy>>,
    Path(token): Path<String>,
    method: Method,
    req_headers: HeaderMap,
) -> Response {
    let Some(target) = proxy.get(&token) else {
        tracing::warn!(token = %token, "stream proxy token expired or unknown");
        return (StatusCode::NOT_FOUND, "stream token expired").into_response();
    };

    match target {
        ProxyTarget::LocalFile { path } => {
            serve_local_audio_file_with_method(&path, &method, &req_headers).await
        }
        ProxyTarget::Remote {
            upstream_url,
            content_type,
            referer,
            headers,
            strict_ssrf,
        } => {
            let is_head = method == Method::HEAD;
            let upstream_method = if is_head {
                reqwest::Method::HEAD
            } else {
                reqwest::Method::GET
            };
            let range_str = req_headers.get(header::RANGE).and_then(|v| v.to_str().ok());

            let upstream = if strict_ssrf {
                match send_pinned_public_stream(
                    &proxy.no_redirect_client,
                    upstream_method,
                    &upstream_url,
                    &headers,
                    referer.as_deref(),
                    range_str,
                )
                .await
                {
                    Ok(r) => r,
                    Err((status, msg)) => {
                        tracing::warn!(token = %token, error = %msg, "strict stream proxy blocked/failed");
                        return (status, msg).into_response();
                    }
                }
            } else {
                let req = apply_stream_headers(
                    proxy.client.request(upstream_method, &upstream_url),
                    &headers,
                    referer.as_deref(),
                    range_str,
                );

                match req.send().await {
                    Ok(r) => r,
                    Err(e) => {
                        let safe_err = e.without_url();
                        tracing::warn!(token = %token, error = %safe_err, "upstream audio stream proxy error");
                        return (
                            StatusCode::BAD_GATEWAY,
                            format!("upstream stream error: {safe_err}"),
                        )
                            .into_response();
                    }
                }
            };

            let status = StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::OK);
            let mut resp_headers = HeaderMap::new();

            let upstream_accepts_bytes = upstream
                .headers()
                .get(header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.trim().eq_ignore_ascii_case("bytes"))
                .unwrap_or(false);
            if status == StatusCode::PARTIAL_CONTENT || upstream_accepts_bytes {
                resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            }

            for key in [
                header::CONTENT_TYPE,
                header::CONTENT_LENGTH,
                header::CONTENT_RANGE,
            ] {
                if let Some(val) = upstream.headers().get(&key) {
                    if let Ok(hv) = HeaderValue::from_bytes(val.as_bytes()) {
                        resp_headers.insert(key, hv);
                    }
                }
            }

            if is_head {
                if status.is_success() {
                    let upstream_ct_is_audio = resp_headers
                        .get(header::CONTENT_TYPE)
                        .and_then(|v| v.to_str().ok())
                        .map(is_audio_content_type)
                        .unwrap_or(false);
                    if !upstream_ct_is_audio {
                        let registered = content_type
                            .as_deref()
                            .filter(|ct| is_audio_content_type(ct));
                        let chosen = registered
                            .or_else(|| mime_from_url_extension(&upstream_url))
                            .unwrap_or("audio/mpeg");
                        if let Ok(hv) = HeaderValue::from_str(chosen) {
                            resp_headers.insert(header::CONTENT_TYPE, hv);
                        }
                    }
                }
                return (status, resp_headers, Body::empty()).into_response();
            }

            // Peek the first non-empty chunk so we can sniff real audio magic bytes when
            // upstream CDNs send non-audio Content-Type (e.g. application/x-www-form-urlencoded).
            let mut upstream_stream = upstream.bytes_stream();
            let mut first_chunk: Option<Bytes> = None;
            while let Some(item) = upstream_stream.next().await {
                match item {
                    Ok(chunk) if chunk.is_empty() => continue,
                    Ok(chunk) => {
                        first_chunk = Some(chunk);
                        break;
                    }
                    Err(e) => {
                        let safe_err = e.without_url();
                        tracing::warn!(token = %token, error = %safe_err, "upstream audio stream read error");
                        return (
                            StatusCode::BAD_GATEWAY,
                            format!("upstream stream error: {safe_err}"),
                        )
                            .into_response();
                    }
                }
            }

            if status.is_success() {
                let upstream_ct_is_audio = resp_headers
                    .get(header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(is_audio_content_type)
                    .unwrap_or(false);
                if !upstream_ct_is_audio {
                    let sniffed = first_chunk.as_deref().and_then(sniff_audio_mime);
                    let registered = content_type
                        .as_deref()
                        .filter(|ct| is_audio_content_type(ct));
                    let chosen = sniffed.or(registered).unwrap_or("audio/mpeg");
                    if let Ok(hv) = HeaderValue::from_str(chosen) {
                        resp_headers.insert(header::CONTENT_TYPE, hv);
                    }
                }
            }

            let body = match first_chunk {
                Some(chunk) => {
                    let combined =
                        futures_util::stream::once(async move { Ok::<_, reqwest::Error>(chunk) })
                            .chain(upstream_stream);
                    Body::from_stream(combined)
                }
                None => Body::empty(),
            };
            (status, resp_headers, body).into_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::security_headers_middleware;
    use axum::middleware;
    use axum::routing::get;
    use axum::Router;

    #[test]
    fn sniffs_common_audio_magic_bytes() {
        assert_eq!(
            sniff_audio_mime(b"fLaC\x00\x00\x00\x22"),
            Some("audio/flac")
        );
        assert_eq!(sniff_audio_mime(b"ID3\x03\x00\x00"), Some("audio/mpeg"));
        assert_eq!(
            sniff_audio_mime(&[0xFF, 0xFB, 0x90, 0x00]),
            Some("audio/mpeg")
        );
        assert_eq!(
            sniff_audio_mime(b"\x00\x00\x00\x20ftypM4A "),
            Some("audio/mp4")
        );
        assert_eq!(sniff_audio_mime(b"OggS\x00\x02"), Some("audio/ogg"));
        assert_eq!(
            sniff_audio_mime(b"RIFF\x24\x00\x00\x00WAVE"),
            Some("audio/wav")
        );
        assert_eq!(
            sniff_audio_mime(&[0x1A, 0x45, 0xDF, 0xA3, 0x01]),
            Some("audio/webm")
        );
        assert_eq!(sniff_audio_mime(b"<html>not audio</html>"), None);
    }

    #[tokio::test]
    async fn overrides_non_audio_mime_via_magic_sniff_preserves_bytes_and_omits_nosniff() {
        let flac_payload = b"fLaC\x00\x00\x00\x22test-flac-audio-bytes-payload".to_vec();
        let mp3_payload = b"ID3\x03\x00\x00\x00\x00\x00\x00test-mp3-bytes".to_vec();

        let flac_body = flac_payload.clone();
        let mp3_body = mp3_payload.clone();
        let upstream_router = Router::new()
            .route(
                "/flac",
                get({
                    let body = flac_body.clone();
                    move || {
                        let b = body.clone();
                        async move {
                            let mut h = HeaderMap::new();
                            h.insert(
                                header::CONTENT_TYPE,
                                HeaderValue::from_static("application/x-www-form-urlencoded"),
                            );
                            (StatusCode::OK, h, b)
                        }
                    }
                })
                .head(|| async {
                    let mut h = HeaderMap::new();
                    h.insert(
                        header::CONTENT_TYPE,
                        HeaderValue::from_static("application/octet-stream"),
                    );
                    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                    (StatusCode::OK, h, Body::empty())
                }),
            )
            .route(
                "/mp3",
                get(move || {
                    let b = mp3_body.clone();
                    async move {
                        let mut h = HeaderMap::new();
                        h.insert(
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("application/octet-stream"),
                        );
                        (StatusCode::OK, h, b)
                    }
                }),
            );

        let up_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up_addr = up_listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(up_listener, upstream_router).await.unwrap();
        });

        let test_client = Client::builder().no_proxy().build().unwrap();
        let proxy = StreamProxy::new(test_client.clone());
        let flac_token = proxy.register(format!("http://{up_addr}/flac"), None, None);
        let mp3_token = proxy.register(format!("http://{up_addr}/mp3"), None, None);

        let proxy_router = Router::new()
            .route(
                "/api/stream/{token}",
                get(stream_handler).head(stream_handler),
            )
            .with_state(proxy)
            .layer(middleware::from_fn(security_headers_middleware));

        let px_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let px_addr = px_listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(px_listener, proxy_router).await.unwrap();
        });

        // FLAC served with application/x-www-form-urlencoded -> sniffed as audio/flac, no nosniff, no forged Accept-Ranges
        let resp = test_client
            .get(format!("http://{px_addr}/api/stream/{flac_token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("audio/flac")
        );
        assert!(resp.headers().get(header::X_CONTENT_TYPE_OPTIONS).is_none());
        assert!(resp.headers().get(header::ACCEPT_RANGES).is_none());
        let got_bytes = resp.bytes().await.unwrap();
        assert_eq!(&got_bytes[..], &flac_payload[..]);

        // HEAD returns headers without body and preserves Accept-Ranges when upstream sends it
        let head_resp = test_client
            .head(format!("http://{px_addr}/api/stream/{flac_token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(head_resp.status(), StatusCode::OK);
        assert_eq!(
            head_resp
                .headers()
                .get(header::ACCEPT_RANGES)
                .and_then(|v| v.to_str().ok()),
            Some("bytes")
        );
        assert!(head_resp
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|ct| ct.starts_with("audio/"))
            .unwrap_or(false));
        assert!(head_resp.bytes().await.unwrap().is_empty());

        // MP3 served with application/octet-stream -> sniffed as audio/mpeg
        let mp3_resp = test_client
            .get(format!("http://{px_addr}/api/stream/{mp3_token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(mp3_resp.status(), StatusCode::OK);
        assert_eq!(
            mp3_resp
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("audio/mpeg")
        );
        let got_mp3 = mp3_resp.bytes().await.unwrap();
        assert_eq!(&got_mp3[..], &mp3_payload[..]);
    }
}

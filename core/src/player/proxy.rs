use crate::local_library::serve_local_audio_file;
use crate::plugins::dns::resolve_public_addrs_any_domain;
use crate::sync_util::RwLockExt;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use reqwest::redirect::Policy;
use reqwest::Client;
use std::collections::{HashMap, VecDeque};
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
    store: RwLock<ProxyStore>,
}

impl StreamProxy {
    pub fn new(client: Client) -> Arc<Self> {
        Arc::new(Self {
            client,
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
    ".googlevideo.com",
    ".ytimg.com",
];

fn is_trusted_official_cdn_host(host: &str) -> bool {
    let lower = host.trim().to_ascii_lowercase();
    TRUSTED_OFFICIAL_CDN_SUFFIXES
        .iter()
        .any(|suffix| lower.ends_with(suffix) && lower.len() > suffix.len())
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
    shared_client: &Client,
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

    // Fast proxy-aware path for verified HTTPS official streaming CDNs (NetEase / QQ Music / YouTube Music).
    // Honors system HTTP/SOCKS/TUN proxies while restricting redirects strictly to HTTPS + allowlisted CDN hosts.
    if url.scheme() == "https"
        && url
            .host_str()
            .map(is_trusted_official_cdn_host)
            .unwrap_or(false)
    {
        let req = apply_stream_headers(
            shared_client.get(url.clone()),
            headers,
            referer,
            range_header,
        );
        return req.send().await.map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("upstream stream error: {}", e.without_url()),
            )
        });
    }

    for hop in 0..=MAX_STREAM_REDIRECTS {
        if !matches!(url.scheme(), "https" | "http") {
            return Err((StatusCode::FORBIDDEN, "unsupported stream scheme".into()));
        }
        let host = url
            .host_str()
            .ok_or_else(|| (StatusCode::BAD_REQUEST, "missing stream host".into()))?;
        let port = url.port_or_known_default().unwrap_or(443);
        let pinned = resolve_public_addrs_any_domain(host, port)
            .await
            .map_err(|_| {
                (
                    StatusCode::FORBIDDEN,
                    "stream host blocked by SSRF guard".into(),
                )
            })?;

        let pinned_client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .resolve_to_addrs(host, &pinned)
            .build()
            .map_err(|e| {
                (
                    StatusCode::BAD_GATEWAY,
                    format!("stream client error: {}", e.without_url()),
                )
            })?;

        let req = apply_stream_headers(
            pinned_client.get(url.clone()),
            headers,
            referer,
            range_header,
        );

        let resp = req.send().await.map_err(|e| {
            (
                StatusCode::BAD_GATEWAY,
                format!("upstream stream error: {}", e.without_url()),
            )
        })?;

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
    req_headers: HeaderMap,
) -> Response {
    let Some(target) = proxy.get(&token) else {
        tracing::warn!(token = %token, "stream proxy token expired or unknown");
        return (StatusCode::NOT_FOUND, "stream token expired").into_response();
    };

    match target {
        ProxyTarget::LocalFile { path } => serve_local_audio_file(&path, &req_headers).await,
        ProxyTarget::Remote {
            upstream_url,
            content_type,
            referer,
            headers,
            strict_ssrf,
        } => {
            let range_str = req_headers.get(header::RANGE).and_then(|v| v.to_str().ok());

            let upstream = if strict_ssrf {
                match send_pinned_public_stream(
                    &proxy.client,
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
                    proxy.client.get(&upstream_url),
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
            resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));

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
            if !resp_headers.contains_key(header::CONTENT_TYPE) {
                let fallback = content_type.as_deref().unwrap_or("audio/mpeg");
                if let Ok(hv) = HeaderValue::from_str(fallback) {
                    resp_headers.insert(header::CONTENT_TYPE, hv);
                }
            }

            let body = Body::from_stream(upstream.bytes_stream());
            (status, resp_headers, body).into_response()
        }
    }
}

use crate::local_library::serve_local_audio_file;
use crate::sync_util::RwLockExt;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use reqwest::Client;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub enum ProxyTarget {
    Remote {
        upstream_url: String,
        content_type: Option<String>,
        referer: Option<String>,
        headers: HashMap<String, String>,
    },
    LocalFile {
        path: PathBuf,
    },
}

pub struct StreamProxy {
    client: Client,
    entries: RwLock<HashMap<String, ProxyTarget>>,
}

impl StreamProxy {
    pub fn new(client: Client) -> Arc<Self> {
        Arc::new(Self {
            client,
            entries: RwLock::new(HashMap::new()),
        })
    }

    pub fn register(
        &self,
        upstream_url: String,
        content_type: Option<String>,
        referer: Option<String>,
    ) -> String {
        self.register_with_headers(upstream_url, content_type, referer, HashMap::new())
    }

    pub fn register_with_headers(
        &self,
        upstream_url: String,
        content_type: Option<String>,
        referer: Option<String>,
        headers: HashMap<String, String>,
    ) -> String {
        self.insert_target(ProxyTarget::Remote {
            upstream_url,
            content_type,
            referer,
            headers,
        })
    }

    pub fn register_local_file(&self, path: PathBuf) -> String {
        self.insert_target(ProxyTarget::LocalFile { path })
    }

    fn insert_target(&self, target: ProxyTarget) -> String {
        let token = Uuid::new_v4().simple().to_string();
        let mut map = self.entries.write_or_recover();
        if map.len() > 32 {
            if let Some(oldest) = map.keys().next().cloned() {
                map.remove(&oldest);
            }
        }
        map.insert(token.clone(), target);
        token
    }

    pub fn get(&self, token: &str) -> Option<ProxyTarget> {
        self.entries.read_or_recover().get(token).cloned()
    }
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
        } => {
            let mut req = proxy.client.get(&upstream_url).header(
                "User-Agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
            );

            for (k, v) in &headers {
                if !k.eq_ignore_ascii_case("host") && !k.eq_ignore_ascii_case("cookie") {
                    req = req.header(k.as_str(), v.as_str());
                }
            }
            if let Some(ref referer) = referer {
                req = req.header("Referer", referer);
            }
            if let Some(range) = req_headers.get(header::RANGE) {
                if let Ok(r) = range.to_str() {
                    req = req.header("Range", r);
                }
            }

            let upstream = match req.send().await {
                Ok(r) => r,
                Err(e) => {
                    tracing::warn!(token = %token, error = %e, "upstream audio stream proxy error");
                    return (
                        StatusCode::BAD_GATEWAY,
                        format!("upstream stream error: {e}"),
                    )
                        .into_response();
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

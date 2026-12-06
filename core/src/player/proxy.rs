use crate::sync_util::RwLockExt;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct ProxyEntry {
    pub upstream_url: String,
    pub content_type: Option<String>,
    pub referer: Option<String>,
}

pub struct StreamProxy {
    client: Client,
    entries: RwLock<HashMap<String, ProxyEntry>>,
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
        let token = Uuid::new_v4().simple().to_string();
        let mut map = self.entries.write_or_recover();
        // Keep proxy map bounded (last 32 tracks)
        if map.len() > 32 {
            if let Some(oldest) = map.keys().next().cloned() {
                map.remove(&oldest);
            }
        }
        map.insert(
            token.clone(),
            ProxyEntry {
                upstream_url,
                content_type,
                referer,
            },
        );
        token
    }

    pub fn get(&self, token: &str) -> Option<ProxyEntry> {
        self.entries.read_or_recover().get(token).cloned()
    }
}

pub async fn stream_handler(
    State(proxy): State<Arc<StreamProxy>>,
    Path(token): Path<String>,
    req_headers: HeaderMap,
) -> Response {
    let Some(entry) = proxy.get(&token) else {
        tracing::warn!(token = %token, "stream proxy token expired or unknown");
        return (StatusCode::NOT_FOUND, "stream token expired").into_response();
    };

    let mut req = proxy
        .client
        .get(&entry.upstream_url)
        .header(
            "User-Agent",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        );

    if let Some(ref referer) = entry.referer {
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
        let fallback = entry.content_type.as_deref().unwrap_or("audio/mpeg");
        if let Ok(hv) = HeaderValue::from_str(fallback) {
            resp_headers.insert(header::CONTENT_TYPE, hv);
        }
    }

    let body = Body::from_stream(upstream.bytes_stream());
    (status, resp_headers, body).into_response()
}

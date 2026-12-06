use crate::plugins::dns::{domain_allowed, resolve_public_addrs};
use crate::plugins::manifest::PluginManifest;
use futures_util::StreamExt;
use reqwest::redirect::Policy;
use reqwest::{Client, Method};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use url::Url;

const MAX_REQUESTS_PER_CALL: usize = 32;
const MAX_REQUEST_BODY_BYTES: usize = 32 * 1024;
const DEFAULT_RESPONSE_LIMIT: usize = 64 * 1024;
const MAX_RESPONSE_LIMIT: usize = 96 * 1024;
const MAX_REDIRECTS: usize = 3;

const FORBIDDEN_HEADERS: &[&str] = &[
    "cookie",
    "host",
    "connection",
    "keep-alive",
    "proxy-authorization",
    "proxy-connection",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "content-length",
];

/// Per-invocation host HTTP broker enforcing domain allowlists, DNS public-IP pinning,
/// bounded bodies, redirect re-validation, and opaque credential injection.
pub struct PluginHttpBroker {
    manifest: PluginManifest,
    credential_token: Option<String>,
    request_count: AtomicUsize,
}

impl PluginHttpBroker {
    pub fn new(manifest: PluginManifest, credential_token: Option<String>) -> Self {
        Self {
            manifest,
            credential_token,
            request_count: AtomicUsize::new(0),
        }
    }

    pub async fn execute_request(&self, req_val: &Value) -> Result<Value, String> {
        let count = self.request_count.fetch_add(1, Ordering::SeqCst) + 1;
        if count > MAX_REQUESTS_PER_CALL {
            return Err("PLUGIN_HOST_CALL_LIMIT".into());
        }

        let raw_url = req_val
            .get("url")
            .and_then(|v| v.as_str())
            .ok_or_else(|| "INVALID_REQUEST".to_string())?;
        let mut url = Url::parse(raw_url).map_err(|_| "INVALID_URL".to_string())?;
        let method_str = req_val
            .get("method")
            .and_then(|v| v.as_str())
            .unwrap_or("GET")
            .to_ascii_uppercase();
        let mut method = match method_str.as_str() {
            "GET" => Method::GET,
            "POST" => Method::POST,
            "PUT" => Method::PUT,
            "DELETE" => Method::DELETE,
            _ => return Err("UNSUPPORTED_METHOD".into()),
        };

        let body = req_val
            .get("body")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        if body.len() > MAX_REQUEST_BODY_BYTES {
            return Err("REQUEST_BODY_TOO_LARGE".into());
        }

        let max_response_bytes = req_val
            .get("maxResponseBytes")
            .and_then(|v| v.as_u64())
            .map(|n| (n as usize).clamp(1, MAX_RESPONSE_LIMIT))
            .unwrap_or(DEFAULT_RESPONSE_LIMIT);

        let wants_credential = match req_val.get("credential").and_then(|v| v.as_str()) {
            Some("active") => true,
            Some(_) => return Err("INVALID_CREDENTIAL_REF".into()),
            None => false,
        };

        let mut custom_headers: Vec<(String, String)> = Vec::new();
        if let Some(obj) = req_val.get("headers").and_then(|v| v.as_object()) {
            if obj.len() > 32 {
                return Err("TOO_MANY_HEADERS".into());
            }
            for (k, v) in obj {
                let lower = k.to_ascii_lowercase();
                if FORBIDDEN_HEADERS.contains(&lower.as_str()) {
                    return Err("FORBIDDEN_HEADER".into());
                }
                let val_str = v.as_str().ok_or_else(|| "INVALID_HEADER".to_string())?;
                if val_str.len() > 4096 || val_str.contains('\r') || val_str.contains('\n') {
                    return Err("INVALID_HEADER_VALUE".into());
                }
                custom_headers.push((k.clone(), val_str.to_string()));
            }
        }

        for hop in 0..=MAX_REDIRECTS {
            self.authorize_url(&url, wants_credential)?;
            let host = url.host_str().ok_or_else(|| "INVALID_URL".to_string())?;
            let port = url.port_or_known_default().unwrap_or(443);
            let pinned_addrs =
                resolve_public_addrs(host, port, &self.manifest.network_domains).await?;

            // Build ephemeral client pinned to the exact validated public IPs (defeats DNS rebinding)
            let client = Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .connect_timeout(Duration::from_secs(3))
                .read_timeout(Duration::from_secs(3))
                .timeout(Duration::from_secs(5))
                .resolve_to_addrs(host, &pinned_addrs)
                .build()
                .map_err(|_| "NETWORK_REQUEST_FAILED".to_string())?;

            let injected_auth_header = if wants_credential {
                let auth = self
                    .manifest
                    .authentication
                    .as_ref()
                    .ok_or_else(|| "PERMISSION_DENIED".to_string())?;
                if !domain_allowed(host, &auth.domains) {
                    return Err("PERMISSION_DENIED".into());
                }
                let token = self
                    .credential_token
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "AUTHENTICATION_REQUIRED".to_string())?;
                let header_name = auth.header.as_deref().unwrap_or("Authorization").trim();
                let lower_hdr = header_name.to_ascii_lowercase();
                if lower_hdr != "authorization" && FORBIDDEN_HEADERS.contains(&lower_hdr.as_str()) {
                    return Err("FORBIDDEN_HEADER".into());
                }
                let prefix = auth.prefix.as_deref().unwrap_or("Bearer ");
                Some((
                    header_name.to_string(),
                    lower_hdr,
                    format!("{prefix}{token}"),
                ))
            } else {
                None
            };

            let mut builder = client
                .request(method.clone(), url.clone())
                .header("User-Agent", "1Music-PluginHost/1");
            for (k, v) in &custom_headers {
                if let Some((_, ref auth_lower, _)) = injected_auth_header {
                    if k.eq_ignore_ascii_case(auth_lower) {
                        return Err("FORBIDDEN_HEADER".into());
                    }
                }
                builder = builder.header(k.as_str(), v.as_str());
            }

            if let Some((hdr_name, _, hdr_val)) = injected_auth_header {
                builder = builder.header(hdr_name.as_str(), hdr_val);
            }

            if matches!(method, Method::POST | Method::PUT | Method::DELETE) && !body.is_empty() {
                builder = builder.body(body.clone());
            }

            let resp = builder
                .send()
                .await
                .map_err(|_| "NETWORK_REQUEST_FAILED".to_string())?;
            let status = resp.status().as_u16();

            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if hop >= MAX_REDIRECTS || wants_credential {
                    return Err("TOO_MANY_REDIRECTS".into());
                }
                let loc = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .ok_or_else(|| "INVALID_REDIRECT".to_string())?;
                let next = url.join(loc).map_err(|_| "INVALID_REDIRECT".to_string())?;
                if next.host_str() != url.host_str() {
                    custom_headers.clear();
                }
                if status == 303 || (method == Method::POST && matches!(status, 301 | 302)) {
                    method = Method::GET;
                }
                url = next;
                continue;
            }

            let mut resp_headers: HashMap<String, String> = HashMap::new();
            for (name, val) in resp.headers() {
                let lower = name.as_str().to_ascii_lowercase();
                if lower == "set-cookie" {
                    continue;
                }
                if let Ok(s) = val.to_str() {
                    resp_headers.insert(lower, s.to_string());
                }
            }

            let mut buf = Vec::with_capacity(4096);
            let mut stream = resp.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let bytes = chunk.map_err(|_| "NETWORK_REQUEST_FAILED".to_string())?;
                if buf.len() + bytes.len() > max_response_bytes {
                    return Err("RESPONSE_TOO_LARGE".into());
                }
                buf.extend_from_slice(&bytes);
            }
            let text = String::from_utf8_lossy(&buf).into_owned();
            return Ok(json!({
                "status": status,
                "headers": resp_headers,
                "body": text,
            }));
        }

        Err("TOO_MANY_REDIRECTS".into())
    }

    fn authorize_url(&self, url: &Url, wants_credential: bool) -> Result<(), String> {
        if url.scheme() != "https" {
            return Err("PERMISSION_DENIED".into());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("PERMISSION_DENIED".into());
        }
        if let Some(port) = url.port() {
            if port != 443 {
                return Err("PERMISSION_DENIED".into());
            }
        }
        let host = url.host_str().ok_or_else(|| "INVALID_URL".to_string())?;
        if !domain_allowed(host, &self.manifest.network_domains) {
            return Err("PERMISSION_DENIED".into());
        }
        if wants_credential {
            let auth = self
                .manifest
                .authentication
                .as_ref()
                .ok_or_else(|| "PERMISSION_DENIED".to_string())?;
            if !domain_allowed(host, &auth.domains) {
                return Err("PERMISSION_DENIED".into());
            }
        }
        Ok(())
    }
}

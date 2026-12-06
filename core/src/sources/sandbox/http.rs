use crate::plugins::dns::resolve_public_addrs_any_domain;
use futures_util::StreamExt;
use reqwest::redirect::Policy;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::time::Duration;

const MAX_SANDBOX_HTTP_BODY_BYTES: usize = 4 * 1024 * 1024;
const MAX_SANDBOX_REDIRECTS: usize = 4;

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
    let req_method = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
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

    for hop in 0..=MAX_SANDBOX_REDIRECTS {
        if !matches!(url.scheme(), "http" | "https") {
            return error_result("unsupported redirect URL scheme");
        }
        let Some(host) = url.host_str() else {
            return error_result("missing host in URL");
        };
        let port = url.port_or_known_default().unwrap_or(443);
        let pinned = match resolve_public_addrs_any_domain(host, port).await {
            Ok(addrs) => addrs,
            Err(_) => {
                tracing::warn!(url = %url, "sandbox blocked non-public SSRF target");
                return error_result("private/local host blocked in sandbox");
            }
        };

        let pinned_client = match Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_millis(timeout_ms))
            .resolve_to_addrs(host, &pinned)
            .build()
        {
            Ok(c) => c,
            Err(e) => return error_result(e.to_string()),
        };

        let mut builder = pinned_client.request(req_method.clone(), url.clone());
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

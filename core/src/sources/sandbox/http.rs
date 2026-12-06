use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::time::Duration;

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

fn is_blocked_sandbox_url(raw: &str) -> Option<&'static str> {
    let parsed = url::Url::parse(raw).ok()?;
    match parsed.host() {
        Some(url::Host::Domain(domain)) => {
            let lc = domain.to_ascii_lowercase();
            if lc == "localhost"
                || lc.ends_with(".localhost")
                || lc == "tauri.localhost"
                || lc == "metadata.google.internal"
            {
                return Some("loopback/local host blocked in sandbox");
            }
            None
        }
        Some(url::Host::Ipv4(ip)) => {
            if ip.is_loopback() || ip.is_unspecified() || ip.is_link_local() {
                return Some("loopback/link-local IPv4 blocked in sandbox");
            }
            None
        }
        Some(url::Host::Ipv6(ip)) => {
            let seg0 = ip.segments()[0];
            let is_link_local = (seg0 & 0xffc0) == 0xfe80;
            if ip.is_loopback() || ip.is_unspecified() || is_link_local {
                return Some("loopback/link-local IPv6 blocked in sandbox");
            }
            None
        }
        None => Some("missing host in URL"),
    }
}

pub(super) async fn execute_http_request(
    client: Client,
    url: String,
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

    if !url.starts_with("http://") && !url.starts_with("https://") {
        tracing::debug!(url = %url, "sandbox blocked non-http(s) request");
        return serde_json::to_string(&JsHttpResult {
            status_code: 0,
            status_message: String::new(),
            headers: HashMap::new(),
            body: String::new(),
            error: Some(format!("unsupported URL scheme: {url}")),
        })
        .unwrap_or_default();
    }

    if let Some(reason) = is_blocked_sandbox_url(&url) {
        tracing::warn!(url = %url, reason, "sandbox blocked local/metadata SSRF target");
        return serde_json::to_string(&JsHttpResult {
            status_code: 0,
            status_message: String::new(),
            headers: HashMap::new(),
            body: String::new(),
            error: Some(reason.to_string()),
        })
        .unwrap_or_default();
    }

    let method = parsed_opts
        .method
        .as_deref()
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let req_method = reqwest::Method::from_bytes(method.as_bytes()).unwrap_or(reqwest::Method::GET);
    let timeout_ms = parsed_opts.timeout.unwrap_or(5_000).clamp(1_000, 6_000);

    let mut builder = client
        .request(req_method, &url)
        .timeout(Duration::from_millis(timeout_ms));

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
            builder = builder.header(&k, val_str);
        }
    }
    if !has_ua {
        builder = builder.header(
            "User-Agent",
            "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
        );
    }

    if let Some(form) = parsed_opts.form.or(parsed_opts.form_data) {
        let pairs: Vec<(String, String)> = form
            .into_iter()
            .map(|(k, v)| {
                let s = match v {
                    JsonValue::String(st) => st,
                    other => other.to_string(),
                };
                (k, s)
            })
            .collect();
        builder = builder.form(&pairs);
    } else if let Some(body) = parsed_opts.body {
        match body {
            JsonValue::String(s) => {
                builder = builder.body(s);
            }
            other => {
                builder = builder.json(&other);
            }
        }
    }

    let result = match builder.send().await {
        Ok(resp) => {
            let status = resp.status();
            let mut headers = HashMap::new();
            for (k, v) in resp.headers() {
                if let Ok(vs) = v.to_str() {
                    headers.insert(k.as_str().to_ascii_lowercase(), vs.to_string());
                }
            }
            match resp.text().await {
                Ok(text) => JsHttpResult {
                    status_code: status.as_u16(),
                    status_message: status.canonical_reason().unwrap_or("").to_string(),
                    headers,
                    body: text,
                    error: None,
                },
                Err(e) => JsHttpResult {
                    status_code: status.as_u16(),
                    status_message: String::new(),
                    headers,
                    body: String::new(),
                    error: Some(e.to_string()),
                },
            }
        }
        Err(e) => JsHttpResult {
            status_code: 0,
            status_message: String::new(),
            headers: HashMap::new(),
            body: String::new(),
            error: Some(e.to_string()),
        },
    };

    serde_json::to_string(&result).unwrap_or_default()
}

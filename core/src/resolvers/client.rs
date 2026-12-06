use crate::models::{now_millis, Quality, ResolverConfig, ResolverTestResult, Track};
use crate::resolvers::protocol::{
    build_resolver_url, parse_audio_url_from_body, redact_credentials, validate_audio_url,
    RESOLVER_RESPONSE_PREVIEW_CHARS,
};
use crate::sync_util::MutexExt;
use futures_util::StreamExt;
use reqwest::Client;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

const MAX_BODY_BYTES: usize = 64 * 1024;
const POSITIVE_CACHE_TTL_MS: i64 = 120_000;
const NEGATIVE_CACHE_TTL_MS: i64 = 30_000;
const COOLDOWN_MS: i64 = 60_000;
const MAX_CACHE_ENTRIES: usize = 128;

#[derive(Debug, Clone)]
struct CacheEntry {
    url: Option<String>,
    expires_at: i64,
}

/// Bounded, cookie-free HTTP client for third-party resolvers (Meting / CHKSZ / UNM).
/// Implements MeloX's exact resource boundaries:
/// - 3s connect / 5s read / 8s total timeout, no retries, no shared cookies
/// - In-flight concurrent request coalescing (singleflight)
/// - 2-minute positive cache / 30-second negative cache / 60-second failure cooldown
/// - 64 KiB body cap + immediate header-only pass-through for direct audio streams
pub struct ResolverApiClient {
    http: Client,
    cache: Mutex<HashMap<String, CacheEntry>>,
    cooldowns: Mutex<HashMap<String, i64>>,
    in_flight: Mutex<HashMap<String, Arc<Notify>>>,
}

impl Default for ResolverApiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl ResolverApiClient {
    pub fn new() -> Self {
        let http = Client::builder()
            .connect_timeout(Duration::from_secs(3))
            .read_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(8))
            .pool_max_idle_per_host(4)
            .build()
            .expect("build resolver http client");
        Self {
            http,
            cache: Mutex::new(HashMap::new()),
            cooldowns: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashMap::new()),
        }
    }

    pub fn invalidate_all(&self) {
        self.cache.lock_or_recover().clear();
        self.cooldowns.lock_or_recover().clear();
    }

    fn config_identity(cfg: &ResolverConfig) -> String {
        let mut h = Sha256::new();
        h.update(cfg.kind.as_str().as_bytes());
        h.update(b"|");
        h.update(cfg.endpoint.trim().as_bytes());
        h.update(b"|");
        h.update(cfg.credential.trim().as_bytes());
        h.update(b"|");
        h.update(cfg.unm_servers.trim().as_bytes());
        hex::encode(&h.finalize()[..8])
    }

    pub async fn resolve(
        &self,
        cfg: &ResolverConfig,
        track: &Track,
        quality: Quality,
    ) -> Option<String> {
        if !cfg.enabled {
            return None;
        }
        let url = build_resolver_url(cfg, track, quality)?;
        let identity = Self::config_identity(cfg);
        let cache_key = format!(
            "{}:{}:{}:{}",
            identity,
            track.source.as_str(),
            track.songmid,
            quality.as_str()
        );

        // Fast-path cache & cooldown check
        let now = now_millis();
        if let Some(hit) = self.check_cache(&cache_key, now) {
            return hit;
        }
        if self.is_cooling_down(&identity, now) {
            return None;
        }

        // Coalesce identical concurrent requests
        let wait_notify = {
            let mut map = self.in_flight.lock_or_recover();
            if let Some(existing) = map.get(&cache_key) {
                Some(existing.clone())
            } else {
                map.insert(cache_key.clone(), Arc::new(Notify::new()));
                None
            }
        };

        if let Some(notify) = wait_notify {
            let _ = tokio::time::timeout(Duration::from_secs(9), notify.notified()).await;
            return self.check_cache(&cache_key, now_millis()).flatten();
        }

        // We own the singleflight execution
        let result = self.fetch_and_classify(cfg, &identity, url).await;
        let ttl = if result.is_some() {
            POSITIVE_CACHE_TTL_MS
        } else {
            NEGATIVE_CACHE_TTL_MS
        };
        {
            let mut cache = self.cache.lock_or_recover();
            if cache.len() >= MAX_CACHE_ENTRIES {
                let now_ts = now_millis();
                cache.retain(|_, v| v.expires_at > now_ts);
                if cache.len() >= MAX_CACHE_ENTRIES {
                    if let Some(k) = cache.keys().next().cloned() {
                        cache.remove(&k);
                    }
                }
            }
            cache.insert(
                cache_key.clone(),
                CacheEntry {
                    url: result.clone(),
                    expires_at: now_millis() + ttl,
                },
            );
        }

        if let Some(notify) = self.in_flight.lock_or_recover().remove(&cache_key) {
            notify.notify_waiters();
        }
        result
    }

    /// Explicit resolver test: always performs a fresh request bypassing cache & cooldown,
    /// returns redacted diagnostic preview without logging response bodies.
    pub async fn test(
        &self,
        cfg: &ResolverConfig,
        track: &Track,
        quality: Quality,
    ) -> ResolverTestResult {
        let started = Instant::now();
        let Some(url) = build_resolver_url(cfg, track, quality) else {
            return ResolverTestResult {
                ok: false,
                request_error: Some("Invalid or incomplete resolver configuration".into()),
                elapsed_ms: started.elapsed().as_millis() as u64,
                ..Default::default()
            };
        };

        let resp = match self
            .http
            .get(url)
            .header("User-Agent", "1Music-Desktop")
            .header(
                "Accept",
                "application/json, text/plain, audio/*;q=0.9, */*;q=0.1",
            )
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                let redacted = redact_credentials(&err.to_string(), cfg);
                return ResolverTestResult {
                    ok: false,
                    request_error: Some(redacted.chars().take(RESOLVER_RESPONSE_PREVIEW_CHARS).collect()),
                    elapsed_ms: started.elapsed().as_millis() as u64,
                    ..Default::default()
                };
            }
        };

        let mut res = read_bounded_response(resp).await;
        res.elapsed_ms = started.elapsed().as_millis() as u64;
        if let Some(body) = res.response_body.take() {
            let redacted = redact_credentials(&body, cfg);
            let char_count = redacted.chars().count();
            res.response_truncated =
                res.response_truncated || char_count > RESOLVER_RESPONSE_PREVIEW_CHARS;
            res.response_body = Some(
                redacted
                    .chars()
                    .take(RESOLVER_RESPONSE_PREVIEW_CHARS)
                    .collect(),
            );
        }
        res.ok = res.url.is_some();
        res
    }

    async fn fetch_and_classify(
        &self,
        cfg: &ResolverConfig,
        identity: &str,
        url: url::Url,
    ) -> Option<String> {
        let resp = match self
            .http
            .get(url)
            .header("User-Agent", "1Music-Desktop")
            .header(
                "Accept",
                "application/json, text/plain, audio/*;q=0.9, */*;q=0.1",
            )
            .send()
            .await
        {
            Ok(r) => r,
            Err(err) => {
                self.set_cooldown(identity);
                tracing::debug!(
                    resolver = cfg.kind.label(),
                    error = %redact_credentials(&err.to_string(), cfg),
                    "third-party resolver request failed; cooling down 60s"
                );
                return None;
            }
        };

        let status = resp.status().as_u16();
        if !resp.status().is_success() {
            if matches!(status, 401 | 403 | 429) || status >= 500 {
                self.set_cooldown(identity);
            }
            tracing::debug!(
                resolver = cfg.kind.label(),
                status,
                "third-party resolver returned non-2xx"
            );
            return None;
        }
        read_bounded_response(resp).await.url
    }

    fn check_cache(&self, key: &str, now: i64) -> Option<Option<String>> {
        let cache = self.cache.lock_or_recover();
        cache
            .get(key)
            .filter(|entry| now < entry.expires_at)
            .map(|entry| entry.url.clone())
    }

    fn is_cooling_down(&self, identity: &str, now: i64) -> bool {
        self.cooldowns
            .lock_or_recover()
            .get(identity)
            .copied()
            .unwrap_or(0)
            > now
    }

    fn set_cooldown(&self, identity: &str) {
        self.cooldowns
            .lock_or_recover()
            .insert(identity.to_string(), now_millis() + COOLDOWN_MS);
    }
}

async fn read_bounded_response(resp: reqwest::Response) -> ResolverTestResult {
    let status = resp.status().as_u16();
    let is_success = resp.status().is_success();
    let final_url = resp.url().to_string();
    let mime = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
        .unwrap_or_default();

    let mut out = ResolverTestResult {
        http_status: Some(status),
        content_type: (!mime.is_empty()).then(|| mime.clone()),
        ..Default::default()
    };

    // Direct or redirected audio response: accept final URL immediately without downloading audio bytes
    if mime.starts_with("audio/")
        || matches!(
            mime.as_str(),
            "application/octet-stream"
                | "application/vnd.apple.mpegurl"
                | "application/x-mpegurl"
                | "video/mp4"
        )
    {
        if is_success {
            out.url = validate_audio_url(&final_url);
            out.ok = out.url.is_some();
        }
        return out;
    }

    if mime.starts_with("image/") {
        return out;
    }

    // Bounded stream read (<= 64 KiB)
    let mut buf = Vec::with_capacity(4096);
    let mut truncated = false;
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        match chunk {
            Ok(bytes) => {
                if buf.len() + bytes.len() > MAX_BODY_BYTES {
                    let take = MAX_BODY_BYTES.saturating_sub(buf.len());
                    buf.extend_from_slice(&bytes[..take]);
                    truncated = true;
                    break;
                }
                buf.extend_from_slice(&bytes);
            }
            Err(err) => {
                out.request_error = Some(err.to_string());
                return out;
            }
        }
    }

    if truncated {
        out.response_truncated = true;
        out.response_body = Some(String::from_utf8_lossy(&buf).into_owned());
        return out;
    }

    let text = String::from_utf8_lossy(&buf).into_owned();
    let parsed_url = if is_success {
        parse_audio_url_from_body(&text)
    } else {
        None
    };
    out.ok = parsed_url.is_some();
    if parsed_url.is_none() {
        out.response_body = Some(if text.trim().is_empty() {
            "<empty response>".to_string()
        } else {
            text
        });
    }
    out.url = parsed_url;
    out
}

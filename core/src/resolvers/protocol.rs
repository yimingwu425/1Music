use crate::models::{Platform, Quality, ResolverConfig, ResolverKind, Track};
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use serde_json::Value;
use url::Url;

pub const DEFAULT_TEST_SONG_ID: &str = "22676167";
pub const RESOLVER_RESPONSE_PREVIEW_CHARS: usize = 4_096;

/// Build the configured HTTP resolver URL for a given track and quality.
/// Matches MeloX `ResolverProtocol.kt` contracts:
/// - Meting: configured path as entered + `server`, `type=url`, `id`, `br`, `level`, optional `auth`
/// - CHKSZ: server root or `/api` + `163_music` / `qq_music` / `kugou_music`, `id`/`mid`/`hash`, `apikey`
/// - UNM: `/match?id=...&server=...` (NetEase only)
pub fn build_resolver_url(cfg: &ResolverConfig, track: &Track, quality: Quality) -> Option<Url> {
    let endpoint = cfg.endpoint.trim();
    if endpoint.is_empty() {
        return None;
    }
    let mut base = Url::parse(endpoint).ok()?;
    if !matches!(base.scheme(), "http" | "https") {
        return None;
    }

    match cfg.kind {
        ResolverKind::Meting => {
            let server = match track.source {
                Platform::Wy => "netease",
                Platform::Tx => "tencent",
                Platform::Kg => "kugou",
                _ => return None,
            };
            let id = match track.source {
                Platform::Kg => track.hash.as_deref().unwrap_or(&track.songmid),
                _ => &track.songmid,
            };
            if id.is_empty() {
                return None;
            }
            let (br, level) = match quality {
                Quality::Flac24Bit => ("999000", "hires"),
                Quality::Flac => ("999000", "lossless"),
                Quality::Mp3320k => ("320000", "exhigh"),
                Quality::Mp3128k => ("128000", "standard"),
            };
            {
                let mut pairs = base.query_pairs_mut();
                pairs.append_pair("server", server);
                pairs.append_pair("type", "url");
                pairs.append_pair("id", id);
                pairs.append_pair("br", br);
                pairs.append_pair("level", level);
                if !cfg.credential.trim().is_empty() {
                    pairs.append_pair("auth", cfg.credential.trim());
                }
            }
            Some(base)
        }
        ResolverKind::Chksz => {
            if cfg.credential.trim().is_empty() {
                return None;
            }
            let (path_seg, id_param, id_val) = match track.source {
                Platform::Wy => ("163_music", "ids", track.songmid.as_str()),
                Platform::Tx => ("qq_music", "mid", track.songmid.as_str()),
                Platform::Kg => (
                    "kugou_music",
                    "hash",
                    track.hash.as_deref().unwrap_or(&track.songmid),
                ),
                _ => return None,
            };
            if id_val.is_empty() {
                return None;
            }
            let clean_path = base.path().trim_end_matches('/');
            let new_path = if clean_path.ends_with("/api") {
                format!("{clean_path}/{path_seg}")
            } else if clean_path.is_empty() {
                format!("/api/{path_seg}")
            } else {
                format!("{clean_path}/{path_seg}")
            };
            base.set_path(&new_path);
            let level = match quality {
                Quality::Flac24Bit => "hires",
                Quality::Flac => "lossless",
                Quality::Mp3320k => "exhigh",
                Quality::Mp3128k => "standard",
            };
            {
                let mut pairs = base.query_pairs_mut();
                pairs.append_pair(id_param, id_val);
                pairs.append_pair("level", level);
                pairs.append_pair("type", "json");
                pairs.append_pair("apikey", cfg.credential.trim());
            }
            Some(base)
        }
        ResolverKind::Unm => {
            if track.source != Platform::Wy || track.songmid.is_empty() {
                return None;
            }
            let clean_path = base.path().trim_end_matches('/');
            if !clean_path.ends_with("/match") {
                base.set_path(&format!("{clean_path}/match"));
            }
            {
                let mut pairs = base.query_pairs_mut();
                pairs.append_pair("id", &track.songmid);
                let servers = cfg.unm_servers.trim();
                if !servers.is_empty() {
                    pairs.append_pair("server", servers);
                }
                if !cfg.credential.trim().is_empty() {
                    pairs.append_pair("token", cfg.credential.trim());
                }
            }
            Some(base)
        }
    }
}

/// Validates that a URL looks like an audio playback URL and not artwork or an error page.
pub fn validate_audio_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 4096 {
        return None;
    }
    let parsed = Url::parse(trimmed).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let path_lower = parsed.path().to_ascii_lowercase();
    for bad_ext in [
        ".jpg", ".jpeg", ".png", ".webp", ".gif", ".svg", ".ico", ".html", ".htm", ".css", ".js",
    ] {
        if path_lower.ends_with(bad_ext) {
            return None;
        }
    }
    Some(trimmed.to_string())
}

/// Parses an explicit audio URL from known Meting/CHKSZ/UNM JSON or plain-URL containers.
pub fn parse_audio_url_from_body(body: &str) -> Option<String> {
    let trimmed = body.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return None;
    }
    // Reject obvious HTML error pages
    let head = trimmed
        .chars()
        .take(64)
        .collect::<String>()
        .to_ascii_lowercase();
    if head.starts_with("<!doctype") || head.starts_with("<html") || head.starts_with("<body") {
        return None;
    }
    if (trimmed.starts_with("http://") || trimmed.starts_with("https://"))
        && !trimmed.contains(char::is_whitespace)
    {
        return validate_audio_url(trimmed);
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    extract_url_from_json(&val)
}

fn extract_url_from_json(val: &Value) -> Option<String> {
    match val {
        Value::String(s) => validate_audio_url(s),
        Value::Array(arr) => {
            for item in arr {
                if let Some(u) = extract_url_from_json(item) {
                    return Some(u);
                }
            }
            None
        }
        Value::Object(map) => {
            // Check explicit audio URL keys first (never pick pic/cover/artwork fields)
            for key in ["url", "play_url", "playUrl", "audio_url", "audioUrl", "src"] {
                if let Some(s) = map.get(key).and_then(|v| v.as_str()) {
                    if let Some(u) = validate_audio_url(s) {
                        return Some(u);
                    }
                }
            }
            // Descend into known wrapper containers
            for container in ["data", "result", "song", "music"] {
                if let Some(child) = map.get(container) {
                    if let Some(u) = extract_url_from_json(child) {
                        return Some(u);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// Redact configured credentials and sensitive query parameter values from test output previews.
pub fn redact_credentials(text: &str, cfg: &ResolverConfig) -> String {
    let mut secrets: Vec<String> = Vec::new();
    if !cfg.credential.trim().is_empty() {
        secrets.push(cfg.credential.trim().to_string());
    }
    if let Ok(parsed) = Url::parse(cfg.endpoint.trim()) {
        if !parsed.username().is_empty() {
            secrets.push(parsed.username().to_string());
        }
        if let Some(pw) = parsed.password() {
            if !pw.is_empty() {
                secrets.push(pw.to_string());
            }
        }
        const SENSITIVE_KEYS: [&str; 7] = [
            "auth",
            "apikey",
            "api_key",
            "token",
            "access_token",
            "key",
            "secret",
        ];
        for (k, v) in parsed.query_pairs() {
            if SENSITIVE_KEYS.contains(&k.to_ascii_lowercase().as_str()) && !v.is_empty() {
                secrets.push(v.into_owned());
            }
        }
    }
    secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
    secrets.dedup();

    let mut out = text.to_string();
    for secret in secrets {
        let encoded = utf8_percent_encode(&secret, NON_ALPHANUMERIC).to_string();
        let form_encoded: String =
            url::form_urlencoded::byte_serialize(secret.as_bytes()).collect();
        for variant in [&secret, &encoded, &form_encoded] {
            if !variant.is_empty() {
                out = out.replace(variant.as_str(), "[redacted]");
            }
        }
    }
    out
}

pub fn make_test_track(song_id: &str) -> Track {
    let clean_id = song_id.trim();
    let id = if clean_id.is_empty() {
        DEFAULT_TEST_SONG_ID
    } else {
        clean_id
    };
    Track {
        id: format!("wy_{id}"),
        source: Platform::Wy,
        songmid: id.to_string(),
        name: "Flower Dance".to_string(),
        singer: "DJ OKAWARI".to_string(),
        album_name: "A Cup of Coffee".to_string(),
        album_id: String::new(),
        interval: "04:26".to_string(),
        duration_secs: 266.0,
        pic_url: None,
        qualities: Vec::new(),
        hash: None,
        copyright_id: None,
        str_media_mid: None,
        song_id: Some(id.to_string()),
        lrc_url: None,
        local_path: None,
        plugin_id: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_meting_chksz_and_unm_urls() {
        let track = make_test_track(DEFAULT_TEST_SONG_ID);

        let meting = ResolverConfig {
            kind: ResolverKind::Meting,
            enabled: true,
            endpoint: "https://example.com/api.php".into(),
            credential: "tok123".into(),
            unm_servers: String::new(),
        };
        let u = build_resolver_url(&meting, &track, Quality::Flac).unwrap();
        assert_eq!(u.path(), "/api.php");
        assert!(u.query().unwrap().contains("server=netease"));
        assert!(u.query().unwrap().contains("type=url"));
        assert!(u.query().unwrap().contains("id=22676167"));
        assert!(u.query().unwrap().contains("auth=tok123"));

        let chksz = ResolverConfig {
            kind: ResolverKind::Chksz,
            enabled: true,
            endpoint: "https://api.chksz.com".into(),
            credential: "secretKey".into(),
            unm_servers: String::new(),
        };
        let u2 = build_resolver_url(&chksz, &track, Quality::Flac24Bit).unwrap();
        assert_eq!(u2.path(), "/api/163_music");
        assert!(u2.query().unwrap().contains("apikey=secretKey"));

        let unm = ResolverConfig {
            kind: ResolverKind::Unm,
            enabled: true,
            endpoint: "https://unm.example.com".into(),
            credential: String::new(),
            unm_servers: "kuwo,qq".into(),
        };
        let u3 = build_resolver_url(&unm, &track, Quality::Mp3320k).unwrap();
        assert_eq!(u3.path(), "/match");
        assert!(u3.query().unwrap().contains("id=22676167"));
    }

    #[test]
    fn parses_valid_audio_urls_and_rejects_artwork_and_html() {
        assert_eq!(
            parse_audio_url_from_body(r#"{"data":[{"url":"https://cdn.example.com/a.flac"}]}"#)
                .as_deref(),
            Some("https://cdn.example.com/a.flac")
        );
        assert!(
            parse_audio_url_from_body(r#"{"pic":"https://cdn.example.com/cover.jpg"}"#).is_none()
        );
        assert!(parse_audio_url_from_body("<html><body>403 Forbidden</body></html>").is_none());
    }

    #[test]
    fn redacts_credentials_from_preview() {
        let cfg = ResolverConfig {
            kind: ResolverKind::Chksz,
            enabled: true,
            endpoint: "https://api.chksz.com?token=urlSecret".into(),
            credential: "myApiKey123".into(),
            unm_servers: String::new(),
        };
        let out = redact_credentials("error for myApiKey123 and urlSecret", &cfg);
        assert!(!out.contains("myApiKey123"));
        assert!(!out.contains("urlSecret"));
        assert!(out.contains("[redacted]"));
    }
}

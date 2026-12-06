//! Official YouTube Music (`ytm`) InnerTube account login (SAPISIDHASH), library, catalog, search, and direct playback.

use crate::models::{
    format_play_time, CollectionDetail, CollectionSummary, Platform, Quality, QualityInfo, Track,
};
use crate::streaming::OfficialAudio;
use reqwest::Client;
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const YTM_ORIGIN: &str = "https://music.youtube.com";
const WEB_REMIX_VERSION: &str = "1.20260114.03.00";
const DESKTOP_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

#[derive(Clone, Default)]
pub struct YtmCredentials {
    pub cookie: String,
    pub sapisid: String,
    pub visitor_data: String,
    pub data_sync_id: String,
}

impl std::fmt::Debug for YtmCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YtmCredentials")
            .field("cookie", &"[REDACTED]")
            .field("sapisid", &"[REDACTED]")
            .field("visitor_data", &(!self.visitor_data.is_empty()))
            .field("data_sync_id", &(!self.data_sync_id.is_empty()))
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct YtmProfile {
    pub user_id: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub extra_label: String,
}

fn strip_cookie_prefix(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.len() >= 7 && trimmed[..7].eq_ignore_ascii_case("cookie:") {
        trimmed[7..].trim()
    } else {
        trimmed
    }
}

pub fn parse_cookie_map(raw: &str) -> BTreeMap<String, String> {
    let cleaned = strip_cookie_prefix(raw);
    let mut map = BTreeMap::new();
    for part in cleaned.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            if key.is_empty()
                || val.is_empty()
                || key.bytes().any(|b| !(0x20..0x7f).contains(&b))
                || val.bytes().any(|b| !(0x20..0x7f).contains(&b))
            {
                continue;
            }
            map.insert(key.to_string(), val.to_string());
        }
    }
    map
}

pub fn extract_sapisid(raw_cookie: &str) -> Option<String> {
    let map = parse_cookie_map(raw_cookie);
    map.get("__Secure-3PAPISID")
        .or_else(|| map.get("SAPISID"))
        .or_else(|| map.get("__Secure-1PAPISID"))
        .cloned()
        .filter(|s| !s.is_empty())
}

pub fn build_sapisidhash(secret: &str, origin: &str, ts_secs: u64) -> String {
    let input = format!("{ts_secs} {secret} {origin}");
    let digest = hex::encode(Sha1::digest(input.as_bytes()));
    format!("SAPISIDHASH {ts_secs}_{digest}")
}

fn validate_optional_header_field(val: Option<&str>, name: &str) -> Result<String, String> {
    let cleaned = val.unwrap_or("").trim();
    if cleaned.is_empty() {
        return Ok(String::new());
    }
    if cleaned.len() > 1024 || cleaned.bytes().any(|b| !(0x20..0x7f).contains(&b)) {
        return Err(format!("invalid {name} value"));
    }
    reqwest::header::HeaderValue::from_str(cleaned)
        .map_err(|_| format!("invalid {name} header value"))?;
    Ok(cleaned.to_string())
}

pub fn parse_credentials(
    raw_cookie: &str,
    visitor_data: Option<&str>,
    data_sync_id: Option<&str>,
) -> Result<YtmCredentials, String> {
    if raw_cookie.len() > 32 * 1024 {
        return Err("Cookie 长度超出限制 / Cookie exceeds 32 KiB limit".into());
    }
    let map = parse_cookie_map(raw_cookie);
    let sapisid = map
        .get("__Secure-3PAPISID")
        .or_else(|| map.get("SAPISID"))
        .or_else(|| map.get("__Secure-1PAPISID"))
        .cloned()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            "YouTube Music Cookie 缺少 SAPISID / __Secure-3PAPISID / Missing SAPISID in YouTube Music cookie"
                .to_string()
        })?;
    let cookie = map
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ");
    reqwest::header::HeaderValue::from_str(&cookie).map_err(|_| {
        "Cookie 包含非法请求头字符 / Cookie contains invalid header bytes".to_string()
    })?;
    let visitor_data = validate_optional_header_field(visitor_data, "visitorData")?;
    let data_sync_id = validate_optional_header_field(data_sync_id, "dataSyncId")?;

    Ok(YtmCredentials {
        cookie,
        sapisid,
        visitor_data,
        data_sync_id,
    })
}

fn page_id_from_sync_id(data_sync_id: &str) -> Option<String> {
    let first = data_sync_id.split("||").next()?.trim();
    if first.is_empty() {
        None
    } else {
        Some(first.to_string())
    }
}

pub async fn fetch_visitor_data(client: &Client, cookie_opt: Option<&str>) -> String {
    let mut req = client
        .get("https://music.youtube.com/sw.js_data")
        .timeout(Duration::from_secs(6))
        .header("User-Agent", DESKTOP_UA)
        .header("Referer", "https://music.youtube.com/");
    if let Some(c) = cookie_opt.filter(|s| !s.trim().is_empty()) {
        req = req.header("Cookie", c);
    }
    let Ok(resp) = req.send().await else {
        return String::new();
    };
    let Ok(text) = resp.text().await else {
        return String::new();
    };
    let trimmed = text
        .strip_prefix(")]}'")
        .map(str::trim_start)
        .unwrap_or(&text);
    let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
        return String::new();
    };
    if let Some(arr) = val.get(0).and_then(|v| v.get(2)).and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = item.as_str() {
                if s.starts_with("Cg") && s.len() >= 10 {
                    return s.to_string();
                }
            }
        }
    }
    String::new()
}

async fn web_remix_post(
    client: &Client,
    endpoint: &str,
    mut body: serde_json::Map<String, Value>,
    creds_opt: Option<&YtmCredentials>,
) -> Result<Value, String> {
    let visitor = creds_opt
        .map(|c| c.visitor_data.as_str())
        .unwrap_or("")
        .trim();
    // Important: never send gl="CN" (YouTube InnerTube returns INVALID_ARGUMENT)
    let mut client_ctx = json!({
        "clientName": "WEB_REMIX",
        "clientVersion": WEB_REMIX_VERSION,
        "gl": "US",
        "hl": "en-US",
    });
    if !visitor.is_empty() {
        client_ctx["visitorData"] = Value::String(visitor.to_string());
    }
    body.insert("context".into(), json!({ "client": client_ctx }));

    let url = format!("https://music.youtube.com/youtubei/v1/{endpoint}?prettyPrint=false");
    let mut req = client
        .post(&url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", DESKTOP_UA)
        .header("Origin", YTM_ORIGIN)
        .header("X-Origin", YTM_ORIGIN)
        .header("Referer", "https://music.youtube.com/")
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", WEB_REMIX_VERSION)
        .header("Content-Type", "application/json");

    if !visitor.is_empty() {
        req = req.header("X-Goog-Visitor-Id", visitor);
    }

    if let Some(creds) = creds_opt {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let auth = build_sapisidhash(&creds.sapisid, YTM_ORIGIN, ts);
        req = req
            .header("Cookie", &creds.cookie)
            .header("Authorization", auth)
            .header("X-Goog-AuthUser", "0")
            .header("X-Youtube-Bootstrap-Logged-In", "true");
        if let Some(pid) = page_id_from_sync_id(&creds.data_sync_id) {
            req = req.header("X-Goog-PageId", pid);
        }
    }

    let resp = req
        .json(&Value::Object(body))
        .send()
        .await
        .map_err(|e| format!("YouTube Music {endpoint} failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "YouTube Music {endpoint} HTTP {}",
            resp.status().as_u16()
        ));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("YouTube Music {endpoint} JSON error: {e}"))
}

pub async fn fetch_profile(client: &Client, creds: &YtmCredentials) -> Result<YtmProfile, String> {
    let val = web_remix_post(
        client,
        "account/account_menu",
        serde_json::Map::new(),
        Some(creds),
    )
    .await?;
    let header = val
        .pointer("/actions/0/openPopupAction/popup/multiPageMenuRenderer/header/activeAccountHeaderRenderer")
        .ok_or_else(|| {
            "YouTube Music Cookie 未处于登录状态或已过期 / YouTube Music session expired".to_string()
        })?;

    let nickname = extract_runs_text(header.get("accountName"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "YouTube Music User".to_string());
    let email = extract_runs_text(header.get("email")).unwrap_or_default();
    let handle = extract_runs_text(header.get("channelHandle")).unwrap_or_default();
    let avatar_url = header
        .pointer("/accountPhoto/thumbnails")
        .and_then(|v| v.as_array())
        .and_then(|arr| arr.last())
        .and_then(|t| t.get("url"))
        .and_then(|v| v.as_str())
        .map(str::to_string);

    let extra_label = if !handle.is_empty() {
        handle.clone()
    } else if !email.is_empty() {
        email.clone()
    } else {
        "YouTube Music".to_string()
    };
    let user_id = if !email.is_empty() {
        email
    } else if !handle.is_empty() {
        handle
    } else {
        nickname.clone()
    };

    Ok(YtmProfile {
        user_id,
        nickname,
        avatar_url,
        extra_label,
    })
}

pub async fn fetch_user_playlists(
    client: &Client,
    creds: &YtmCredentials,
) -> Result<Vec<CollectionSummary>, String> {
    let mut body = serde_json::Map::new();
    body.insert(
        "browseId".into(),
        Value::String("FEmusic_liked_playlists".into()),
    );
    let val = web_remix_post(client, "browse", body, Some(creds)).await?;

    let mut out = vec![CollectionSummary {
        id: "LM".into(),
        source: "ytm".into(),
        kind: "playlist".into(),
        title: "Liked Music".into(),
        subtitle: "YouTube Music · 我喜欢的音乐".into(),
        cover_url: None,
        track_count: None,
        play_count: None,
        plugin_id: None,
    }];
    let mut seen = HashSet::new();
    seen.insert("LM".to_string());

    let mut collected = Vec::new();
    collect_two_row_items(&val, "playlist", &mut collected);
    for item in collected {
        if seen.insert(item.id.clone()) {
            out.push(item);
        }
    }
    Ok(out)
}

pub async fn fetch_home_playlists(
    client: &Client,
    creds_opt: Option<&YtmCredentials>,
) -> Vec<CollectionSummary> {
    let mut body = serde_json::Map::new();
    body.insert("browseId".into(), Value::String("FEmusic_home".into()));
    let Ok(val) = web_remix_post(client, "browse", body, creds_opt).await else {
        return Vec::new();
    };
    let mut items = Vec::new();
    collect_two_row_items(&val, "playlist", &mut items);
    items.truncate(14);
    items
}

pub async fn fetch_charts(
    client: &Client,
    creds_opt: Option<&YtmCredentials>,
) -> Vec<CollectionSummary> {
    let mut body = serde_json::Map::new();
    body.insert("browseId".into(), Value::String("FEmusic_charts".into()));
    body.insert("params".into(), Value::String("ggMGCgQIgAQ%3D".into()));
    let Ok(val) = web_remix_post(client, "browse", body, creds_opt).await else {
        return Vec::new();
    };
    let mut items = Vec::new();
    collect_two_row_items(&val, "ranking", &mut items);
    items.truncate(12);
    items
}

pub async fn fetch_playlist_detail(
    client: &Client,
    creds_opt: Option<&YtmCredentials>,
    playlist_id: &str,
    kind: &str,
) -> Result<CollectionDetail, String> {
    let trimmed = playlist_id.trim();
    if trimmed.is_empty() {
        return Err("empty YouTube Music playlist id".into());
    }
    let browse_id = if trimmed.starts_with("VL")
        || trimmed.starts_with("MPRE")
        || trimmed.starts_with("FEmusic_")
    {
        trimmed.to_string()
    } else {
        format!("VL{trimmed}")
    };

    let mut body = serde_json::Map::new();
    body.insert("browseId".into(), Value::String(browse_id));
    let val = web_remix_post(client, "browse", body, creds_opt).await?;

    let mut title = String::new();
    let mut subtitle = String::from("YouTube Music");
    let mut description = String::new();
    let mut cover_url = None;

    if let Some(hdr) = find_first_object_by_key(&val, "musicResponsiveHeaderRenderer")
        .or_else(|| find_first_object_by_key(&val, "musicDetailHeaderRenderer"))
    {
        if let Some(t) = extract_runs_text(hdr.get("title")) {
            title = t;
        }
        if let Some(s) = extract_runs_text(hdr.get("subtitle")) {
            if !s.is_empty() {
                subtitle = s;
            }
        }
        if let Some(d) = extract_runs_text(
            hdr.pointer("/description/musicDescriptionShelfRenderer/description")
                .or_else(|| hdr.get("description")),
        ) {
            description = d;
        }
        cover_url = extract_best_thumbnail(hdr.get("thumbnail"));
    }
    if title.is_empty() {
        title = if trimmed == "LM" {
            "Liked Music".to_string()
        } else {
            "YouTube Music Playlist".to_string()
        };
    }

    let mut tracks = Vec::new();
    let mut seen_ids = HashSet::new();
    collect_responsive_tracks(&val, &mut tracks, &mut seen_ids);

    Ok(CollectionDetail {
        summary: CollectionSummary {
            id: trimmed.to_string(),
            source: "ytm".into(),
            kind: kind.to_string(),
            title,
            subtitle,
            cover_url,
            track_count: Some(tracks.len() as u32),
            play_count: None,
            plugin_id: None,
        },
        description,
        tracks,
    })
}

pub async fn search_songs(
    client: &Client,
    creds_opt: Option<&YtmCredentials>,
    query: &str,
    limit: u32,
) -> Result<Vec<Track>, String> {
    let mut body = serde_json::Map::new();
    body.insert("query".into(), Value::String(query.to_string()));
    // Songs filter parameter in YouTube Music InnerTube
    body.insert(
        "params".into(),
        Value::String("EgWKAQIIAWoKEAkQBRAKEAMQBA%3D%3D".into()),
    );
    let val = web_remix_post(client, "search", body, creds_opt).await?;

    let mut tracks = Vec::new();
    let mut seen = HashSet::new();
    collect_responsive_tracks(&val, &mut tracks, &mut seen);
    tracks.truncate(limit.clamp(1, 30) as usize);
    Ok(tracks)
}

struct PlayerClientProfile {
    name: &'static str,
    client_id: &'static str,
    version: &'static str,
    user_agent: &'static str,
    extra_client_fields: fn(&mut serde_json::Map<String, Value>),
    use_auth: bool,
}

fn fill_android_vr(m: &mut serde_json::Map<String, Value>) {
    m.insert("osName".into(), json!("Android"));
    m.insert("osVersion".into(), json!("12L"));
    m.insert("deviceMake".into(), json!("Oculus"));
    m.insert("deviceModel".into(), json!("Quest 3"));
    m.insert("androidSdkVersion".into(), json!(32));
}

fn fill_ios(m: &mut serde_json::Map<String, Value>) {
    m.insert("osName".into(), json!("iOS"));
    m.insert("osVersion".into(), json!("18.2.22C152"));
    m.insert("deviceMake".into(), json!("Apple"));
    m.insert("deviceModel".into(), json!("iPhone16,2"));
}

fn fill_visionos(m: &mut serde_json::Map<String, Value>) {
    m.insert("osName".into(), json!("visionOS"));
    m.insert("osVersion".into(), json!("1.3.21O771"));
    m.insert("deviceMake".into(), json!("Apple"));
    m.insert("deviceModel".into(), json!("RealityDevice14,1"));
}

fn fill_web_remix(_m: &mut serde_json::Map<String, Value>) {}

const PLAYER_PROFILES: &[PlayerClientProfile] = &[
    PlayerClientProfile {
        name: "ANDROID_VR",
        client_id: "28",
        version: "1.65.10",
        user_agent: "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
        extra_client_fields: fill_android_vr,
        use_auth: false,
    },
    PlayerClientProfile {
        name: "IOS",
        client_id: "5",
        version: "21.03.1",
        user_agent: "com.google.ios.youtube/21.03.1 (iPhone16,2; U; CPU iOS 18_2 like Mac OS X;)",
        extra_client_fields: fill_ios,
        use_auth: false,
    },
    PlayerClientProfile {
        name: "VISIONOS",
        client_id: "101",
        version: "0.1",
        user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15",
        extra_client_fields: fill_visionos,
        use_auth: false,
    },
    PlayerClientProfile {
        name: "WEB_REMIX",
        client_id: "67",
        version: WEB_REMIX_VERSION,
        user_agent: DESKTOP_UA,
        extra_client_fields: fill_web_remix,
        use_auth: true,
    },
];

pub async fn resolve_official_playback(
    client: &Client,
    creds_opt: Option<&YtmCredentials>,
    anon_visitor_data: Option<&str>,
    track: &Track,
    preferred_quality: Quality,
) -> Result<OfficialAudio, String> {
    let video_id = track.songmid.trim();
    if video_id.is_empty() {
        return Err("missing YouTube Music videoId".into());
    }

    let visitor = creds_opt
        .map(|c| c.visitor_data.as_str())
        .filter(|s| !s.is_empty())
        .or_else(|| anon_visitor_data.filter(|s| !s.is_empty()));

    let target_bitrate: u64 = match preferred_quality {
        Quality::Flac24Bit | Quality::Flac | Quality::Mp3320k => 256_000,
        Quality::Mp3128k => 128_000,
    };
    let mut last_err = String::new();

    for profile in PLAYER_PROFILES {
        let mut client_obj = serde_json::Map::new();
        client_obj.insert("clientName".into(), json!(profile.name));
        client_obj.insert("clientVersion".into(), json!(profile.version));
        client_obj.insert("gl".into(), json!("US"));
        client_obj.insert("hl".into(), json!("en-US"));
        (profile.extra_client_fields)(&mut client_obj);
        if let Some(vd) = visitor {
            client_obj.insert("visitorData".into(), json!(vd));
        }

        let payload = json!({
            "videoId": video_id,
            "contentCheckOk": true,
            "racyCheckOk": true,
            "context": { "client": Value::Object(client_obj) },
        });

        let mut req = client
            .post("https://music.youtube.com/youtubei/v1/player?prettyPrint=false")
            .timeout(Duration::from_secs(10))
            .header("User-Agent", profile.user_agent)
            .header("X-YouTube-Client-Name", profile.client_id)
            .header("X-YouTube-Client-Version", profile.version)
            .header("Content-Type", "application/json");

        if let Some(vd) = visitor {
            req = req.header("X-Goog-Visitor-Id", vd);
        }

        if profile.use_auth {
            req = req
                .header("Origin", YTM_ORIGIN)
                .header("X-Origin", YTM_ORIGIN)
                .header("Referer", "https://music.youtube.com/");
            if let Some(creds) = creds_opt {
                let ts = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let auth = build_sapisidhash(&creds.sapisid, YTM_ORIGIN, ts);
                req = req
                    .header("Cookie", &creds.cookie)
                    .header("Authorization", auth)
                    .header("X-Goog-AuthUser", "0")
                    .header("X-Youtube-Bootstrap-Logged-In", "true");
                if let Some(pid) = page_id_from_sync_id(&creds.data_sync_id) {
                    req = req.header("X-Goog-PageId", pid);
                }
            }
        }

        let resp = match req.json(&payload).send().await {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("{} request failed: {}", profile.name, e.without_url());
                continue;
            }
        };
        let Ok(val) = resp.json::<Value>().await else {
            last_err = format!("{} invalid JSON", profile.name);
            continue;
        };

        let status = val
            .pointer("/playabilityStatus/status")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if status != "OK" {
            let reason = val
                .pointer("/playabilityStatus/reason")
                .and_then(|v| v.as_str())
                .unwrap_or(status);
            last_err = format!("{} playability={reason}", profile.name);
            continue;
        }

        let formats = val
            .pointer("/streamingData/adaptiveFormats")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();

        if let Some((url, mime, bitrate)) = pick_best_audio_format(&formats, target_bitrate) {
            let resolved_q = if bitrate >= 200_000 {
                Quality::Mp3320k
            } else {
                Quality::Mp3128k
            };
            let mut headers = HashMap::new();
            headers.insert("User-Agent".into(), profile.user_agent.into());
            // Only attach web Origin/Referer for WEB_REMIX; native mobile/VR streams reject web Origin
            if profile.use_auth {
                headers.insert("Origin".into(), YTM_ORIGIN.into());
                headers.insert("Referer".into(), "https://music.youtube.com/".into());
            }
            return Ok(OfficialAudio {
                url,
                quality: resolved_q,
                content_type: Some(mime),
                headers,
                source_label: "YouTube Music 官方直连".into(),
            });
        }
        last_err = format!("{} had no direct audio stream URL", profile.name);
    }

    Err(if last_err.is_empty() {
        "YouTube Music 暂无可用直连音频流".into()
    } else {
        last_err
    })
}

pub fn pick_best_audio_format(
    formats: &[Value],
    target_bitrate: u64,
) -> Option<(String, String, u64)> {
    // Tuple: (url, mime, bitrate, is_non_default_dub)
    let mut mp4_candidates: Vec<(String, String, u64, bool)> = Vec::new();
    let mut other_candidates: Vec<(String, String, u64, bool)> = Vec::new();

    for f in formats {
        let Some(url) = f
            .get("url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        else {
            continue;
        };
        let mime_full = f.get("mimeType").and_then(|v| v.as_str()).unwrap_or("");
        if !mime_full.starts_with("audio/") {
            continue;
        }
        if f.pointer("/audioTrack/isAutoDubbed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            continue;
        }
        let is_non_default_dub = f
            .pointer("/audioTrack/audioIsDefault")
            .and_then(|v| v.as_bool())
            == Some(false);
        let mime = mime_full
            .split(';')
            .next()
            .unwrap_or("audio/mp4")
            .trim()
            .to_string();
        let bitrate = f
            .get("bitrate")
            .or_else(|| f.get("averageBitrate"))
            .and_then(|v| v.as_u64())
            .unwrap_or(128_000);

        if mime == "audio/mp4" {
            mp4_candidates.push((url.to_string(), mime, bitrate, is_non_default_dub));
        } else {
            other_candidates.push((url.to_string(), mime, bitrate, is_non_default_dub));
        }
    }

    // Prefer audio/mp4 (AAC) for universal WKWebView + Chromium playback, then fall back to webm/opus
    let pool = if !mp4_candidates.is_empty() {
        &mut mp4_candidates
    } else {
        &mut other_candidates
    };
    if pool.is_empty() {
        return None;
    }
    // Prefer default audio track over non-default language dubs, then closest bitrate
    pool.sort_by_key(|(_, _, br, non_default)| (*non_default, br.abs_diff(target_bitrate)));
    pool.first()
        .map(|(url, mime, br, _)| (url.clone(), mime.clone(), *br))
}

fn extract_runs_text(val: Option<&Value>) -> Option<String> {
    let v = val?;
    if let Some(s) = v.as_str() {
        return Some(s.trim().to_string());
    }
    if let Some(runs) = v.get("runs").and_then(|r| r.as_array()) {
        let joined: String = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(|t| t.as_str()))
            .collect();
        let trimmed = joined.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    v.get("simpleText")
        .and_then(|s| s.as_str())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn extract_best_thumbnail(val: Option<&Value>) -> Option<String> {
    let v = val?;
    let thumbs = v
        .pointer("/musicThumbnailRenderer/thumbnail/thumbnails")
        .or_else(|| v.pointer("/croppedSquareThumbnailRenderer/thumbnail/thumbnails"))
        .or_else(|| v.get("thumbnails"))
        .and_then(|t| t.as_array())?;
    thumbs
        .last()
        .and_then(|t| t.get("url"))
        .and_then(|u| u.as_str())
        .filter(|s| s.starts_with("http"))
        .map(str::to_string)
}

fn find_first_object_by_key<'a>(val: &'a Value, key: &str) -> Option<&'a Value> {
    match val {
        Value::Object(map) => {
            if let Some(found) = map.get(key) {
                return Some(found);
            }
            for child in map.values() {
                if let Some(found) = find_first_object_by_key(child, key) {
                    return Some(found);
                }
            }
            None
        }
        Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_first_object_by_key(item, key) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn collect_two_row_items(val: &Value, kind: &str, out: &mut Vec<CollectionSummary>) {
    match val {
        Value::Object(map) => {
            if let Some(item) = map.get("musicTwoRowItemRenderer") {
                if let Some(summary) = parse_two_row_item(item, kind) {
                    if !out.iter().any(|existing| existing.id == summary.id) {
                        out.push(summary);
                    }
                }
            }
            for child in map.values() {
                collect_two_row_items(child, kind, out);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_two_row_items(child, kind, out);
            }
        }
        _ => {}
    }
}

fn parse_two_row_item(item: &Value, kind: &str) -> Option<CollectionSummary> {
    let browse_id = item
        .pointer("/navigationEndpoint/browseEndpoint/browseId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    // Only keep playlists / albums / charts (skip artist channels UC... or podcasts)
    let id = if let Some(stripped) = browse_id.strip_prefix("VL") {
        stripped.to_string()
    } else if browse_id.starts_with("MPRE")
        || browse_id.starts_with("OLAK")
        || browse_id.starts_with("RDCLAK")
        || browse_id.starts_with("PL")
    {
        browse_id.to_string()
    } else {
        return None;
    };
    let title = extract_runs_text(item.get("title")).filter(|s| !s.is_empty())?;
    let subtitle = extract_runs_text(item.get("subtitle"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "YouTube Music".to_string());
    let cover_url = extract_best_thumbnail(item.get("thumbnailRenderer"));

    Some(CollectionSummary {
        id,
        source: "ytm".into(),
        kind: kind.to_string(),
        title,
        subtitle,
        cover_url,
        track_count: None,
        play_count: None,
        plugin_id: None,
    })
}

fn collect_responsive_tracks(val: &Value, out: &mut Vec<Track>, seen: &mut HashSet<String>) {
    match val {
        Value::Object(map) => {
            if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                if let Some(track) = parse_responsive_track(item) {
                    if seen.insert(track.songmid.clone()) {
                        out.push(track);
                    }
                }
            }
            for child in map.values() {
                collect_responsive_tracks(child, out, seen);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_responsive_tracks(child, out, seen);
            }
        }
        _ => {}
    }
}

fn parse_responsive_track(item: &Value) -> Option<Track> {
    let video_id = item
        .pointer("/playlistItemData/videoId")
        .or_else(|| {
            item.pointer(
                "/overlay/musicItemThumbnailOverlayRenderer/content/musicPlayButtonRenderer/playNavigationEndpoint/watchEndpoint/videoId",
            )
        })
        .or_else(|| {
            item.pointer(
                "/flexColumns/0/musicResponsiveListItemFlexColumnRenderer/text/runs/0/navigationEndpoint/watchEndpoint/videoId",
            )
        })
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();

    let flex = item.get("flexColumns").and_then(|v| v.as_array())?;
    let title = flex
        .first()
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text"))
        .and_then(|t| extract_runs_text(Some(t)))
        .filter(|s| !s.is_empty())?;

    let meta_runs = flex
        .get(1)
        .and_then(|c| c.pointer("/musicResponsiveListItemFlexColumnRenderer/text/runs"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut singers = Vec::new();
    let mut album_name = String::new();
    let mut duration_str = String::new();
    for run in &meta_runs {
        let text = run
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if text.is_empty() || text == "•" || text == "&" || text == "," || text == "Song" {
            continue;
        }
        if parse_mmss(text).is_some() {
            duration_str = text.to_string();
            continue;
        }
        let page_type = run
            .pointer("/navigationEndpoint/browseEndpoint/browseEndpointContextSupportedConfigs/browseEndpointContextMusicConfig/pageType")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        if page_type == "MUSIC_PAGE_TYPE_ALBUM" {
            album_name = text.to_string();
        } else if page_type == "MUSIC_PAGE_TYPE_ARTIST" || singers.is_empty() {
            singers.push(text.to_string());
        }
    }

    if duration_str.is_empty() {
        if let Some(fixed) = item.get("fixedColumns").and_then(|v| v.as_array()) {
            if let Some(t) = fixed
                .first()
                .and_then(|c| c.pointer("/musicResponsiveListItemFixedColumnRenderer/text"))
                .and_then(|t| extract_runs_text(Some(t)))
            {
                duration_str = t;
            }
        }
    }

    let duration_secs = parse_mmss(&duration_str).unwrap_or(0.0);
    let pic_url = extract_best_thumbnail(item.get("thumbnail"));
    let singer = if singers.is_empty() {
        "YouTube Music".to_string()
    } else {
        singers.join("、")
    };

    Some(Track {
        id: format!("ytm_{video_id}"),
        source: Platform::Ytm,
        songmid: video_id.clone(),
        name: title,
        singer,
        album_name,
        album_id: String::new(),
        interval: format_play_time(duration_secs),
        duration_secs,
        pic_url,
        qualities: vec![
            QualityInfo {
                quality: Quality::Mp3320k,
                size: None,
                hash: None,
            },
            QualityInfo {
                quality: Quality::Mp3128k,
                size: None,
                hash: None,
            },
        ],
        hash: None,
        copyright_id: None,
        str_media_mid: None,
        song_id: Some(video_id),
        lrc_url: None,
        local_path: None,
        plugin_id: None,
    })
}

fn parse_mmss(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.trim().split(':').collect();
    if parts.len() == 2 {
        let m: u64 = parts[0].parse().ok()?;
        let s: u64 = parts[1].parse().ok()?;
        if s < 60 {
            let secs = m.checked_mul(60)?.checked_add(s)?;
            return Some(secs as f64);
        }
    } else if parts.len() == 3 {
        let h: u64 = parts[0].parse().ok()?;
        let m: u64 = parts[1].parse().ok()?;
        let s: u64 = parts[2].parse().ok()?;
        if m < 60 && s < 60 {
            let secs = h
                .checked_mul(3600)?
                .checked_add(m.checked_mul(60)?)?
                .checked_add(s)?;
            return Some(secs as f64);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sapisidhash_format_is_valid() {
        let header = build_sapisidhash("secret123", YTM_ORIGIN, 1_700_000_000);
        assert!(header.starts_with("SAPISIDHASH 1700000000_"));
        assert_eq!(header.len(), "SAPISIDHASH 1700000000_".len() + 40);
    }

    #[test]
    fn extracts_sapisid_in_priority_order() {
        assert_eq!(
            extract_sapisid("SAPISID=old; __Secure-3PAPISID=pref").as_deref(),
            Some("pref")
        );
        assert_eq!(
            extract_sapisid("__Secure-1PAPISID=only1").as_deref(),
            Some("only1")
        );
        assert!(extract_sapisid("SID=abc").is_none());
    }

    #[test]
    fn prefers_audio_mp4_and_skips_auto_dubbed() {
        let formats = vec![
            json!({
                "url": "https://cdn.example/dub.m4a",
                "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                "bitrate": 256000,
                "audioTrack": { "isAutoDubbed": true }
            }),
            json!({
                "url": "https://cdn.example/opus.webm",
                "mimeType": "audio/webm; codecs=\"opus\"",
                "bitrate": 160000
            }),
            json!({
                "url": "https://cdn.example/aac.m4a",
                "mimeType": "audio/mp4; codecs=\"mp4a.40.2\"",
                "bitrate": 130000
            }),
        ];
        let picked = pick_best_audio_format(&formats, 256_000).unwrap();
        assert_eq!(picked.0, "https://cdn.example/aac.m4a");
        assert_eq!(picked.1, "audio/mp4");
    }
}

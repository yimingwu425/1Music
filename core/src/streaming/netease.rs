//! Official NetEase Cloud Music (`wy`) account login, library, catalog, and authenticated playback.

use crate::models::{
    format_play_time, format_size, now_millis, CollectionDetail, CollectionSummary, LyricBundle,
    Platform, Quality, QualityInfo, Track,
};
use crate::platforms::wy::{eapi_decrypt, eapi_encrypt};
use crate::streaming::qr;
use crate::streaming::OfficialAudio;
use reqwest::Client;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::OnceLock;
use std::time::Duration;

const DESKTOP_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const PC_EAPI_UA: &str = "Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Safari/537.36 Chrome/91.0.4472.164 NeteaseMusicDesktop/3.1.23.204814";
const EAPI_HOST: &str = "interface.music.163.com";
const EAPI_PC_HOST: &str = "interfacepc.music.163.com";

#[derive(Debug, Clone)]
pub struct NeteaseProfile {
    pub user_id: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub vip_label: String,
}

#[derive(Clone)]
pub enum NeteaseQrPoll {
    Waiting,
    Scanned,
    Expired,
    Rejected(String),
    Authorized { cookie: String },
}

impl std::fmt::Debug for NeteaseQrPoll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Waiting => write!(f, "Waiting"),
            Self::Scanned => write!(f, "Scanned"),
            Self::Expired => write!(f, "Expired"),
            Self::Rejected(m) => f.debug_tuple("Rejected").field(m).finish(),
            Self::Authorized { .. } => write!(f, "Authorized {{ cookie: [REDACTED] }}"),
        }
    }
}

const COOKIE_ATTR_NAMES: &[&str] = &[
    "path", "domain", "expires", "max-age", "samesite", "secure", "httponly", "priority",
];

fn upgrade_https(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        url.to_string()
    }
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
                || COOKIE_ATTR_NAMES.contains(&key.to_ascii_lowercase().as_str())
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

pub fn normalize_cookie(raw: &str) -> Result<String, String> {
    if raw.len() > 32 * 1024 {
        return Err("Cookie 长度超出限制 / Cookie exceeds 32 KiB limit".into());
    }
    let map = parse_cookie_map(raw);
    if !map.contains_key("MUSIC_U") {
        return Err("网易云 Cookie 缺少 MUSIC_U 字段 / Missing MUSIC_U in NetEase cookie".into());
    }
    let joined = map
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ");
    reqwest::header::HeaderValue::from_str(&joined).map_err(|_| {
        "Cookie 包含非法请求头字符 / Cookie contains invalid header bytes".to_string()
    })?;
    Ok(joined)
}

fn derive_stable_device_id(hostname: &str, username: &str, home: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"1Music-NetEase-DeviceId-v1\0");
    hasher.update(hostname.trim().as_bytes());
    hasher.update(b"\0");
    hasher.update(username.trim().as_bytes());
    hasher.update(b"\0");
    hasher.update(home.trim().as_bytes());
    let digest = hasher.finalize();
    hex::encode_upper(&digest[..26])
}

fn stable_device_id() -> &'static str {
    static DEVICE_ID: OnceLock<String> = OnceLock::new();
    DEVICE_ID.get_or_init(|| {
        let hostname = std::env::var("HOSTNAME")
            .or_else(|_| std::env::var("COMPUTERNAME"))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                std::fs::read_to_string("/etc/hostname")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| "1music-host".to_string());
        let username = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "1music-user".to_string());
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "1music-home".to_string());
        derive_stable_device_id(&hostname, &username, &home)
    })
}

fn build_eapi_cookie_header(
    header_map: &BTreeMap<String, String>,
    cookie_opt: Option<&str>,
) -> String {
    let mut merged = cookie_opt
        .filter(|c| !c.trim().is_empty())
        .map(parse_cookie_map)
        .unwrap_or_default();
    for (k, v) in header_map {
        // Always refresh per-request client metadata, while preserving stored auth/tracking cookies
        // (MUSIC_U, __csrf, NMTID, MUSIC_A_T, etc.)
        if matches!(
            k.as_str(),
            "osver"
                | "deviceId"
                | "os"
                | "appver"
                | "versioncode"
                | "mobilename"
                | "buildver"
                | "resolution"
                | "channel"
                | "requestId"
        ) {
            merged.insert(k.clone(), v.clone());
        } else {
            merged.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    merged
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn parse_eapi_json(bytes: &[u8]) -> Result<Value, String> {
    if let Ok(val) = serde_json::from_slice::<Value>(bytes) {
        return Ok(val);
    }
    let decrypted = eapi_decrypt(bytes)?;
    serde_json::from_slice::<Value>(&decrypted)
        .map_err(|e| format!("NetEase JSON parse error: {e}"))
}

async fn eapi_post_host_with_cookies(
    client: &Client,
    host: &str,
    uri: &str,
    data: Value,
    cookie_opt: Option<&str>,
) -> Result<(Value, BTreeMap<String, String>), String> {
    let eapi_path = uri.replacen("/api/", "/eapi/", 1);
    let url = format!("https://{host}{eapi_path}");

    let mut header_map = BTreeMap::new();
    header_map.insert(
        "osver".to_string(),
        "Microsoft-Windows-10-Professional-build-22631-64bit".to_string(),
    );
    header_map.insert("deviceId".to_string(), stable_device_id().to_string());
    header_map.insert("os".to_string(), "pc".to_string());
    header_map.insert("appver".to_string(), "3.1.23.204814".to_string());
    header_map.insert("versioncode".to_string(), "140".to_string());
    header_map.insert("mobilename".to_string(), String::new());
    header_map.insert("buildver".to_string(), "1740000000".to_string());
    header_map.insert("resolution".to_string(), "1920x1080".to_string());
    header_map.insert("channel".to_string(), "netease".to_string());
    let req_suffix = rand::random::<u32>() % 10000;
    header_map.insert(
        "requestId".to_string(),
        format!("{}_{req_suffix:04}", now_millis()),
    );

    if let Some(raw_cookie) = cookie_opt.filter(|c| !c.trim().is_empty()) {
        let cmap = parse_cookie_map(raw_cookie);
        if let Some(music_u) = cmap.get("MUSIC_U") {
            header_map.insert("MUSIC_U".to_string(), music_u.clone());
        }
        if let Some(nmtid) = cmap.get("NMTID") {
            header_map.insert("NMTID".to_string(), nmtid.clone());
        }
        header_map.insert(
            "__csrf".to_string(),
            cmap.get("__csrf").cloned().unwrap_or_default(),
        );
    } else {
        header_map.insert("__csrf".to_string(), String::new());
    }

    let mut payload_obj = match data {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    let mut header_json = Map::new();
    for (k, v) in &header_map {
        header_json.insert(k.clone(), Value::String(v.clone()));
    }
    payload_obj.insert("header".into(), Value::Object(header_json));
    payload_obj.insert("e_r".into(), Value::Bool(false));

    let cookie_header = build_eapi_cookie_header(&header_map, cookie_opt);

    let params = eapi_encrypt(uri, &Value::Object(payload_obj))?;
    let resp = client
        .post(&url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", PC_EAPI_UA)
        .header("Cookie", cookie_header)
        .form(&[("params", params)])
        .send()
        .await
        .map_err(|e| format!("NetEase request failed: {}", e.without_url()))?;

    if !resp.status().is_success() {
        return Err(format!("NetEase HTTP {}", resp.status().as_u16()));
    }

    let mut set_cookies = BTreeMap::new();
    for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(first) = s.split(';').next() {
                if let Some((k, v)) = first.split_once('=') {
                    let k = k.trim();
                    let v = v.trim();
                    if !k.is_empty()
                        && !v.is_empty()
                        && !COOKIE_ATTR_NAMES.contains(&k.to_ascii_lowercase().as_str())
                        && !k.bytes().any(|b| !(0x20..0x7f).contains(&b))
                        && !v.bytes().any(|b| !(0x20..0x7f).contains(&b))
                    {
                        set_cookies.insert(k.to_string(), v.to_string());
                    }
                }
            }
        }
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("NetEase body read error: {}", e.without_url()))?;
    let val = parse_eapi_json(&bytes)?;
    Ok((val, set_cookies))
}

async fn eapi_post(
    client: &Client,
    uri: &str,
    data: Value,
    cookie_opt: Option<&str>,
) -> Result<Value, String> {
    let (val, _) = eapi_post_host_with_cookies(client, EAPI_HOST, uri, data, cookie_opt).await?;
    Ok(val)
}

pub async fn start_qr_login(client: &Client) -> Result<(String, String, String), String> {
    let (val, _) = eapi_post_host_with_cookies(
        client,
        EAPI_PC_HOST,
        "/api/login/qrcode/unikey",
        json!({ "type": 3 }),
        None,
    )
    .await?;

    let unikey = val
        .get("unikey")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let unikey = match unikey {
        Some(k) => k,
        None => {
            let msg = val
                .get("message")
                .or_else(|| val.get("msg"))
                .and_then(|v| v.as_str())
                .unwrap_or("NetEase did not return QR unikey");
            return Err(msg.to_string());
        }
    };

    let qr_url = format!("https://music.163.com/login?codekey={unikey}");
    let qr_image_data_url = qr::encode_svg_data_url(&qr_url)?;
    Ok((unikey, qr_url, qr_image_data_url))
}

pub async fn poll_qr_login(client: &Client, unikey: &str) -> Result<NeteaseQrPoll, String> {
    let (body, mut cookie_map) = eapi_post_host_with_cookies(
        client,
        EAPI_PC_HOST,
        "/api/login/qrcode/client/login",
        json!({ "key": unikey, "type": 3 }),
        None,
    )
    .await?;

    let code = body.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
    let msg = body
        .get("message")
        .or_else(|| body.get("msg"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    match code {
        800 => Ok(NeteaseQrPoll::Expired),
        801 => Ok(NeteaseQrPoll::Waiting),
        802 => Ok(NeteaseQrPoll::Scanned),
        803 => {
            if let Some(extra) = body.get("cookie").and_then(|v| v.as_str()) {
                for (k, v) in parse_cookie_map(extra) {
                    cookie_map.entry(k).or_insert(v);
                }
            }
            if !cookie_map.contains_key("MUSIC_U") {
                return Err("NetEase QR authorized without MUSIC_U cookie".into());
            }
            let cookie = cookie_map
                .into_iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");
            Ok(NeteaseQrPoll::Authorized { cookie })
        }
        c if c >= 8000 => Ok(NeteaseQrPoll::Rejected(if msg.is_empty() {
            format!("登录被风控拒绝 (code {c})")
        } else {
            msg
        })),
        other => Ok(NeteaseQrPoll::Rejected(if msg.is_empty() {
            format!("未知状态 (code {other})")
        } else {
            msg
        })),
    }
}

pub async fn fetch_profile(client: &Client, cookie: &str) -> Result<NeteaseProfile, String> {
    let val = eapi_post(client, "/api/w/nuser/account/get", json!({}), Some(cookie)).await?;
    let profile = val
        .get("profile")
        .filter(|v| v.is_object())
        .ok_or_else(|| {
            "网易云登录状态已失效或 Cookie 无效 / NetEase session expired".to_string()
        })?;
    let user_id = profile
        .get("userId")
        .and_then(|v| v.as_i64())
        .or_else(|| val.pointer("/account/id").and_then(|v| v.as_i64()))
        .map(|id| id.to_string())
        .filter(|s| !s.is_empty() && s != "0")
        .ok_or_else(|| "网易云账号信息无效 / Invalid NetEase account".to_string())?;
    let nickname = profile
        .get("nickname")
        .and_then(|v| v.as_str())
        .unwrap_or("网易云用户")
        .trim()
        .to_string();
    let avatar_url = profile
        .get("avatarUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.replace("http://", "https://"));
    let vip_type = profile
        .get("vipType")
        .and_then(|v| v.as_i64())
        .or_else(|| val.pointer("/account/vipType").and_then(|v| v.as_i64()))
        .unwrap_or(0);
    let vip_label = format_vip_label(vip_type);

    Ok(NeteaseProfile {
        user_id,
        nickname,
        avatar_url,
        vip_label,
    })
}

pub fn format_vip_label(vip_type: i64) -> String {
    if vip_type >= 11 {
        "黑胶 VIP".to_string()
    } else if vip_type > 0 {
        "VIP 会员".to_string()
    } else {
        "普通会员".to_string()
    }
}

fn check_auth_code(val: &Value) -> Result<(), String> {
    if let Some(code) = val.get("code").and_then(|v| v.as_i64()) {
        if code == 301 || code == 302 {
            return Err("网易云登录状态已失效，请重新登录 / NetEase session expired".into());
        }
    }
    Ok(())
}

pub async fn fetch_user_playlists(
    client: &Client,
    cookie: &str,
    user_id: &str,
) -> Result<Vec<CollectionSummary>, String> {
    let uid: i64 = user_id
        .trim()
        .parse()
        .map_err(|_| "invalid NetEase user id".to_string())?;
    let val = eapi_post(
        client,
        "/api/user/playlist",
        json!({
            "uid": uid,
            "limit": 100,
            "offset": 0,
            "includeVideo": true,
        }),
        Some(cookie),
    )
    .await?;
    check_auth_code(&val)?;

    let list = val
        .get("playlist")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::with_capacity(list.len());
    for item in list {
        let Some(id) = item.get("id").and_then(|v| v.as_i64()) else {
            continue;
        };
        let title = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let special_type = item
            .get("specialType")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let creator = item
            .pointer("/creator/nickname")
            .and_then(|v| v.as_str())
            .unwrap_or("网易云歌单");
        let subtitle = if special_type == 5 {
            format!("我喜欢的音乐 · {creator}")
        } else {
            creator.to_string()
        };
        let cover_url = item
            .get("coverImgUrl")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.replace("http://", "https://"));
        let track_count = item
            .get("trackCount")
            .and_then(|v| v.as_u64())
            .map(|n| n as u32);
        let play_count = item.get("playCount").and_then(|v| v.as_u64());
        out.push(CollectionSummary {
            id: id.to_string(),
            source: "wy".into(),
            kind: "playlist".into(),
            title,
            subtitle,
            cover_url,
            track_count,
            play_count,
            plugin_id: None,
        });
    }
    Ok(out)
}

pub async fn fetch_daily_recommend(client: &Client, cookie: &str) -> Result<Vec<Track>, String> {
    let val = eapi_post(
        client,
        "/api/v3/discovery/recommend/songs",
        json!({
            "offset": 0,
            "total": true,
            "limit": 50,
        }),
        Some(cookie),
    )
    .await?;
    check_auth_code(&val)?;

    let songs = val
        .pointer("/data/dailySongs")
        .or_else(|| val.get("recommend"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    Ok(songs.iter().filter_map(parse_wy_track).collect())
}

pub async fn fetch_playlist_detail(
    client: &Client,
    cookie_opt: Option<&str>,
    playlist_id: &str,
    kind: &str,
) -> Result<CollectionDetail, String> {
    let id_num: i64 = playlist_id
        .trim()
        .parse()
        .map_err(|_| "invalid NetEase playlist id".to_string())?;
    let val = eapi_post(
        client,
        "/api/v6/playlist/detail",
        json!({
            "id": id_num,
            "n": 1000,
            "s": 8,
        }),
        cookie_opt,
    )
    .await?;

    let pl = val
        .get("playlist")
        .ok_or_else(|| "playlist not found".to_string())?;
    let title = pl
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("歌单")
        .to_string();
    let description = pl
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let subtitle = pl
        .pointer("/creator/nickname")
        .and_then(|v| v.as_str())
        .unwrap_or("网易云音乐")
        .to_string();
    let cover_url = pl
        .get("coverImgUrl")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.replace("http://", "https://"));
    let play_count = pl.get("playCount").and_then(|v| v.as_u64());

    let raw_tracks = pl
        .get("tracks")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut tracks: Vec<Track> = raw_tracks.iter().filter_map(parse_wy_track).collect();

    // Hydrate missing trackIds in batches of <= 100 (capped at 300 total for responsiveness)
    let mut seen: HashSet<String> = tracks.iter().map(|t| t.songmid.clone()).collect();
    let missing_ids: Vec<i64> = pl
        .get("trackIds")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.get("id").and_then(|v| v.as_i64()))
                .filter(|id| !seen.contains(&id.to_string()))
                .take(300usize.saturating_sub(tracks.len()))
                .collect()
        })
        .unwrap_or_default();

    for chunk in missing_ids.chunks(100) {
        let c_param: Vec<Value> = chunk.iter().map(|&id| json!({ "id": id })).collect();
        if let Ok(c_str) = serde_json::to_string(&c_param) {
            if let Ok(detail) = eapi_post(
                client,
                "/api/v3/song/detail",
                json!({ "c": c_str }),
                cookie_opt,
            )
            .await
            {
                if let Some(songs) = detail.get("songs").and_then(|v| v.as_array()) {
                    for item in songs {
                        if let Some(track) = parse_wy_track(item) {
                            if seen.insert(track.songmid.clone()) {
                                tracks.push(track);
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(CollectionDetail {
        summary: CollectionSummary {
            id: playlist_id.to_string(),
            source: "wy".into(),
            kind: kind.to_string(),
            title,
            subtitle,
            cover_url,
            track_count: Some(tracks.len() as u32),
            play_count,
            plugin_id: None,
        },
        description,
        tracks,
    })
}

pub async fn resolve_official_playback(
    client: &Client,
    cookie: &str,
    track: &Track,
    preferred_quality: Quality,
) -> Result<OfficialAudio, String> {
    let song_id_str = track.song_id.as_deref().unwrap_or(&track.songmid).trim();
    let song_id_num: i64 = song_id_str
        .parse()
        .map_err(|_| "invalid NetEase song id".to_string())?;

    let levels: &[(&str, Quality)] = match preferred_quality {
        Quality::Flac24Bit => &[
            ("hires", Quality::Flac24Bit),
            ("lossless", Quality::Flac),
            ("exhigh", Quality::Mp3320k),
            ("standard", Quality::Mp3128k),
        ],
        Quality::Flac => &[
            ("lossless", Quality::Flac),
            ("exhigh", Quality::Mp3320k),
            ("standard", Quality::Mp3128k),
        ],
        Quality::Mp3320k => &[("exhigh", Quality::Mp3320k), ("standard", Quality::Mp3128k)],
        Quality::Mp3128k => &[("standard", Quality::Mp3128k)],
    };

    let mut saw_trial = false;
    let mut last_err = String::new();

    for &(level, fallback_q) in levels {
        let resp = eapi_post(
            client,
            "/api/song/enhance/player/url/v1",
            json!({
                "ids": format!("[{song_id_num}]"),
                "level": level,
                "encodeType": "flac",
            }),
            Some(cookie),
        )
        .await;

        let val = match resp {
            Ok(v) => v,
            Err(e) => {
                last_err = e;
                continue;
            }
        };

        let Some(entry) = val
            .get("data")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
        else {
            last_err = "NetEase returned empty audio data".into();
            continue;
        };

        if is_trial_entry(entry, track.duration_secs) {
            saw_trial = true;
            last_err = "NetEase returned VIP trial clip".into();
            continue;
        }

        let Some(raw_url) = entry
            .get("url")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
        else {
            last_err = "NetEase returned no playable stream URL".into();
            continue;
        };

        let actual_q = match entry.get("level").and_then(|v| v.as_str()).unwrap_or(level) {
            "hires" | "jyeffect" | "sky" | "jymaster" => Quality::Flac24Bit,
            "lossless" => Quality::Flac,
            "exhigh" => Quality::Mp3320k,
            "standard" | "higher" => Quality::Mp3128k,
            _ => fallback_q,
        };
        let audio_type = entry
            .get("type")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let content_type = match audio_type.as_str() {
            "flac" => Some("audio/flac".to_string()),
            "mp3" => Some("audio/mpeg".to_string()),
            "m4a" | "mp4" => Some("audio/mp4".to_string()),
            _ => None,
        };

        let mut headers = HashMap::new();
        headers.insert("Referer".into(), "https://music.163.com/".into());
        headers.insert("User-Agent".into(), DESKTOP_UA.into());

        return Ok(OfficialAudio {
            url: upgrade_https(raw_url),
            quality: actual_q,
            content_type,
            headers,
            source_label: "网易云官方直连".into(),
        });
    }

    if saw_trial {
        Err("当前网易云账号仅可试听片段（需 VIP 或切换至本地第三方源模式）".into())
    } else if last_err.is_empty() {
        Err("网易云官方流媒体无可用播放地址".into())
    } else {
        Err(last_err)
    }
}

pub fn is_trial_entry(entry: &Value, expected_duration_secs: f64) -> bool {
    if let Some(fti) = entry.get("freeTrialInfo") {
        if fti.is_object() && !fti.as_object().map(|m| m.is_empty()).unwrap_or(true) {
            return true;
        }
    }
    if let Some(ftp) = entry.get("freeTrialPrivilege") {
        if ftp.get("listenType").and_then(|v| v.as_i64()).unwrap_or(0) > 0 {
            return true;
        }
    }
    if let Some(ms) = entry.get("time").and_then(|v| v.as_u64()) {
        if ms > 0 {
            if expected_duration_secs > 90.0 && ms <= 62_000 {
                return true;
            }
            if expected_duration_secs > 60.0 && ms <= 35_000 {
                return true;
            }
        }
    }
    false
}

pub async fn fetch_official_lyrics(
    client: &Client,
    cookie_opt: Option<&str>,
    song_id: &str,
) -> LyricBundle {
    let id_val: Value = song_id
        .trim()
        .parse::<i64>()
        .map(Value::from)
        .unwrap_or_else(|_| Value::String(song_id.to_string()));
    if let Ok(val) = eapi_post(
        client,
        "/api/song/lyric/v1",
        json!({
            "id": id_val,
            "cp": false,
            "tv": 0,
            "lv": 0,
            "rv": 0,
            "kv": 0,
            "yv": 0,
            "ytv": 0,
            "yrv": 0,
        }),
        cookie_opt,
    )
    .await
    {
        let bundle = extract_lyric_bundle(&val);
        if !bundle.lyric.trim().is_empty() {
            return bundle;
        }
    }

    // Public fallback endpoint
    let url = format!(
        "https://music.163.com/api/song/lyric?id={}&lv=-1&tv=-1&rv=-1&kv=-1&yv=-1&ytv=-1&yrv=-1",
        percent_encoding::utf8_percent_encode(song_id.trim(), percent_encoding::NON_ALPHANUMERIC)
    );
    if let Ok(resp) = client
        .get(&url)
        .timeout(Duration::from_secs(6))
        .header("User-Agent", DESKTOP_UA)
        .header("Referer", "https://music.163.com/")
        .send()
        .await
    {
        if let Ok(val) = resp.json::<Value>().await {
            return extract_lyric_bundle(&val);
        }
    }
    LyricBundle::default()
}

fn extract_lyric_bundle(val: &Value) -> LyricBundle {
    let lyric = val
        .pointer("/lrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let tlyric = val
        .pointer("/tlyric/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let rlyric = val
        .pointer("/romalrc/lyric")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    LyricBundle {
        lyric,
        tlyric,
        rlyric,
        lxlyric: String::new(),
    }
}

pub fn parse_wy_track(item: &Value) -> Option<Track> {
    let id_num = item.get("id").and_then(|v| v.as_i64())?;
    let songmid = id_num.to_string();
    let name = item
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    let singer = item
        .get("ar")
        .or_else(|| item.get("artists"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|a| a.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join("、")
        })
        .unwrap_or_default();
    let album_obj = item.get("al").or_else(|| item.get("album"));
    let album_name = album_obj
        .and_then(|a| a.get("name"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let album_id = album_obj
        .and_then(|a| a.get("id"))
        .and_then(|v| v.as_i64())
        .map(|n| n.to_string())
        .unwrap_or_default();
    let pic_url = album_obj
        .and_then(|a| a.get("picUrl"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.replace("http://", "https://"));
    let duration_secs = item
        .get("dt")
        .or_else(|| item.get("duration"))
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
        / 1000.0;

    let mut qualities = Vec::new();
    if let Some(hr) = item.get("hr").filter(|v| v.is_object()) {
        let size = hr.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        qualities.push(QualityInfo {
            quality: Quality::Flac24Bit,
            size: (size > 0).then(|| format_size(size)),
            hash: None,
        });
    }
    if let Some(sq) = item.get("sq").filter(|v| v.is_object()) {
        let size = sq.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        qualities.push(QualityInfo {
            quality: Quality::Flac,
            size: (size > 0).then(|| format_size(size)),
            hash: None,
        });
    }
    if let Some(h) = item.get("h").filter(|v| v.is_object()) {
        let size = h.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        qualities.push(QualityInfo {
            quality: Quality::Mp3320k,
            size: (size > 0).then(|| format_size(size)),
            hash: None,
        });
    }
    if qualities.is_empty() {
        qualities.push(QualityInfo {
            quality: Quality::Mp3320k,
            size: None,
            hash: None,
        });
    }

    Some(Track {
        id: format!("wy_{songmid}"),
        source: Platform::Wy,
        songmid: songmid.clone(),
        name,
        singer,
        album_name,
        album_id,
        interval: format_play_time(duration_secs),
        duration_secs,
        pic_url,
        qualities,
        hash: None,
        copyright_id: None,
        str_media_mid: None,
        song_id: Some(songmid),
        lrc_url: None,
        local_path: None,
        plugin_id: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_cookie_and_requires_music_u() {
        assert!(normalize_cookie("__csrf=abc").is_err());
        let ok =
            normalize_cookie("cookie: __csrf=xyz; MUSIC_U=deadbeef; Path=/; NMTID=123").unwrap();
        assert!(ok.contains("MUSIC_U=deadbeef"));
        assert!(ok.contains("__csrf=xyz"));
        assert!(!ok.contains("Path="));
    }

    #[test]
    fn detects_vip_trial_entries_without_blocking_vip_full_streams() {
        // Explicit freeTrialInfo -> trial
        assert!(is_trial_entry(
            &json!({
                "url": "https://example.com/clip.mp3",
                "freeTrialInfo": { "start": 0, "end": 30 }
            }),
            240.0
        ));
        // 30s clip on a 4-minute track -> trial
        assert!(is_trial_entry(
            &json!({
                "url": "https://example.com/clip.mp3",
                "freeTrialInfo": null,
                "time": 30000
            }),
            240.0
        ));
        // 45s / 60s trial clip on a 4-minute track -> trial
        assert!(is_trial_entry(
            &json!({
                "url": "https://example.com/clip45.mp3",
                "freeTrialInfo": null,
                "time": 45000
            }),
            240.0
        ));
        assert!(is_trial_entry(
            &json!({
                "url": "https://example.com/clip60.mp3",
                "freeTrialInfo": null,
                "time": 60000
            }),
            240.0
        ));
        // Legitimate 60s short interlude track -> NOT trial
        assert!(!is_trial_entry(
            &json!({
                "url": "https://example.com/interlude.mp3",
                "freeTrialInfo": null,
                "time": 60000
            }),
            62.0
        ));
        // Black Vinyl VIP receiving full track has resConsumable=true & freeTrialInfo=null -> MUST allow!
        assert!(!is_trial_entry(
            &json!({
                "url": "https://example.com/full.flac",
                "freeTrialInfo": null,
                "time": 240000,
                "freeTrialPrivilege": { "resConsumable": true, "userConsumable": false, "listenType": 0 }
            }),
            240.0
        ));
    }

    #[test]
    fn stable_device_id_is_deterministic_52_hex() {
        let a = derive_stable_device_id("macbook", "alice", "/Users/alice");
        let b = derive_stable_device_id("macbook", "alice", "/Users/alice");
        let c = derive_stable_device_id("macbook", "bob", "/Users/bob");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 52);
        assert!(a
            .chars()
            .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_lowercase()));
        assert_eq!(stable_device_id().len(), 52);
    }

    #[test]
    fn preserves_all_stored_cookies_in_eapi_header() {
        let mut hdr = BTreeMap::new();
        hdr.insert("deviceId".into(), "DEV123".into());
        hdr.insert("os".into(), "pc".into());
        hdr.insert("MUSIC_U".into(), "mu_tok".into());
        hdr.insert("__csrf".into(), "csrf_tok".into());

        let cookie = build_eapi_cookie_header(
            &hdr,
            Some("MUSIC_U=mu_tok; __csrf=csrf_tok; NMTID=nm_999; MUSIC_A_T=at_888; WEVNSM=1.0.0"),
        );
        assert!(cookie.contains("MUSIC_U=mu_tok"));
        assert!(cookie.contains("__csrf=csrf_tok"));
        assert!(cookie.contains("NMTID=nm_999"));
        assert!(cookie.contains("MUSIC_A_T=at_888"));
        assert!(cookie.contains("WEVNSM=1.0.0"));
        assert!(cookie.contains("deviceId=DEV123"));
    }

    #[test]
    fn distinguishes_netease_vip_tiers() {
        assert_eq!(format_vip_label(11), "黑胶 VIP");
        assert_eq!(format_vip_label(12), "黑胶 VIP");
        assert_eq!(format_vip_label(1), "VIP 会员");
        assert_eq!(format_vip_label(5), "VIP 会员");
        assert_eq!(format_vip_label(0), "普通会员");
    }
}

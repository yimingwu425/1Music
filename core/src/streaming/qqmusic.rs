//! Official QQ Music (`tx`) QQ/WeChat QR login, Cookie login, library, catalog, and `UrlGetVkey` playback.

use crate::models::{
    format_play_time, format_size, now_millis, CollectionDetail, CollectionSummary, Platform,
    Quality, QualityInfo, Track,
};
use crate::streaming::OfficialAudio;
use base64::Engine as _;
use regex::Regex;
use reqwest::redirect::Policy;
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;
use std::time::Duration;
use url::Url;

const DESKTOP_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const ANDROID_QQMUSIC_UA: &str = "QQMusic 14090008(android 15)";

#[derive(Clone)]
pub struct QqCredentials {
    pub uin: String,
    pub music_key: String,
    pub raw_cookie: String,
    pub is_wechat: bool,
    pub openid: String,
    pub encrypt_uin: String,
}

impl std::fmt::Debug for QqCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QqCredentials")
            .field("uin", &self.uin)
            .field("music_key", &"[REDACTED]")
            .field("raw_cookie", &"[REDACTED]")
            .field("is_wechat", &self.is_wechat)
            .field("has_openid", &(!self.openid.is_empty()))
            .field("has_encrypt_uin", &(!self.encrypt_uin.is_empty()))
            .finish()
    }
}

#[derive(Debug, Clone)]
pub struct QqProfile {
    pub user_id: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub extra_label: String,
}

#[derive(Clone)]
pub enum QqQrPoll {
    Waiting,
    Scanned,
    Expired,
    Rejected(String),
    Authorized {
        cookie: String,
        extra_json: String,
        uin: String,
    },
}

impl std::fmt::Debug for QqQrPoll {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Waiting => write!(f, "Waiting"),
            Self::Scanned => write!(f, "Scanned"),
            Self::Expired => write!(f, "Expired"),
            Self::Rejected(m) => f.debug_tuple("Rejected").field(m).finish(),
            Self::Authorized { uin, .. } => f
                .debug_struct("Authorized")
                .field("uin", uin)
                .field("cookie", &"[REDACTED]")
                .finish(),
        }
    }
}

fn upgrade_https(url: &str) -> String {
    if let Some(rest) = url.strip_prefix("http://") {
        format!("https://{rest}")
    } else {
        url.to_string()
    }
}

fn is_ip_host_url(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| {
            u.host_str().map(|host| {
                let trimmed = host.trim_start_matches('[').trim_end_matches(']');
                trimmed.parse::<std::net::IpAddr>().is_ok()
            })
        })
        .unwrap_or(false)
}

fn upgrade_https_unless_ip(url: &str) -> String {
    if !url.starts_with("http://") || is_ip_host_url(url) {
        url.to_string()
    } else {
        upgrade_https(url)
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

fn is_safe_cookie_value(val: &str) -> bool {
    !val.is_empty() && !val.contains(';') && val.bytes().all(|b| (0x20..0x7f).contains(&b))
}

/// Strip leading `'o'`/`'O'` and leading `'0'`s from a QQ UIN, preserving `"0"` only if all zeros.
pub fn normalize_uin(raw: &str) -> String {
    let trimmed = raw.trim();
    let without_o = trimmed
        .strip_prefix('o')
        .or_else(|| trimmed.strip_prefix('O'))
        .unwrap_or(trimmed);
    let digits: String = without_o.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return String::new();
    }
    let stripped = digits.trim_start_matches('0');
    if stripped.is_empty() {
        "0".to_string()
    } else {
        stripped.to_string()
    }
}

pub fn hash33(input: &str, seed: u32) -> u32 {
    let mut h = seed;
    for b in input.bytes() {
        h = h.wrapping_add(h.wrapping_shl(5)).wrapping_add(u32::from(b));
    }
    h & 0x7FFF_FFFF
}

pub fn parse_qq_cookie(raw: &str) -> Result<QqCredentials, String> {
    parse_qq_cookie_with_extra(raw, None)
}

pub fn parse_qq_cookie_with_extra(
    raw: &str,
    extra_json: Option<&str>,
) -> Result<QqCredentials, String> {
    if raw.len() > 32 * 1024 {
        return Err("Cookie 长度超出限制 / Cookie exceeds 32 KiB limit".into());
    }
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

    let extra: Value = extra_json
        .and_then(|s| serde_json::from_str::<Value>(s).ok())
        .unwrap_or_else(|| json!({}));
    let extra_str = |k: &str| -> String {
        extra
            .get(k)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };

    let mut uin = String::new();
    let mut saw_zero_uin = false;
    for key in ["qqmusic_uin", "uin", "wxuin", "p_uin"] {
        if let Some(val) = map.get(key) {
            let normalized = normalize_uin(val);
            if normalized == "0" {
                saw_zero_uin = true;
            } else if !normalized.is_empty() {
                uin = normalized;
                break;
            }
        }
    }
    if uin.is_empty() && saw_zero_uin {
        uin = "0".to_string();
    }

    let music_key = map
        .get("qm_keyst")
        .or_else(|| map.get("qqmusic_key"))
        .or_else(|| map.get("music_key"))
        .cloned()
        .unwrap_or_default();

    if uin.is_empty() || music_key.is_empty() {
        return Err(
            "QQ 音乐 Cookie 缺少 uin/qqmusic_uin 或 qm_keyst/qqmusic_key / Missing uin or qm_keyst in QQ Music cookie"
                .into(),
        );
    }

    let extra_channel = extra_str("channel");
    let is_wechat = map.get("login_type").map(|s| s == "2").unwrap_or(false)
        || music_key.starts_with("W_X_")
        || map.contains_key("wxuin")
        || map.contains_key("wxopenid")
        || extra_channel == "wx_qr"
        || extra_channel == "wechat_qr";

    let openid = map
        .get("openid")
        .or_else(|| map.get("wxopenid"))
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extra_str("openid"));
    let unionid = map
        .get("unionid")
        .or_else(|| map.get("wxunionid"))
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extra_str("unionid"));
    let encrypt_uin = map
        .get("encryptUin")
        .or_else(|| map.get("euin"))
        .cloned()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extra_str("encryptUin"));

    map.insert("uin".into(), uin.clone());
    map.insert("qqmusic_uin".into(), uin.clone());
    map.entry("qm_keyst".into())
        .or_insert_with(|| music_key.clone());
    map.entry("qqmusic_key".into())
        .or_insert_with(|| music_key.clone());
    map.entry("login_type".into())
        .or_insert_with(|| if is_wechat { "2" } else { "1" }.to_string());
    if is_safe_cookie_value(&openid) {
        map.entry("openid".into()).or_insert_with(|| openid.clone());
        if is_wechat {
            map.entry("wxopenid".into())
                .or_insert_with(|| openid.clone());
        }
    }
    if is_safe_cookie_value(&unionid) {
        map.entry("unionid".into())
            .or_insert_with(|| unionid.clone());
    }
    if is_safe_cookie_value(&encrypt_uin) {
        map.entry("encryptUin".into())
            .or_insert_with(|| encrypt_uin.clone());
    }
    if is_wechat {
        map.entry("wxuin".into()).or_insert_with(|| uin.clone());
    }

    let raw_cookie = map
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ");

    reqwest::header::HeaderValue::from_str(&raw_cookie).map_err(|_| {
        "Cookie 包含非法请求头字符 / Cookie contains invalid header bytes".to_string()
    })?;

    Ok(QqCredentials {
        uin,
        music_key,
        raw_cookie,
        is_wechat,
        openid,
        encrypt_uin,
    })
}

fn no_redirect_client() -> Result<&'static Client, String> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .connect_timeout(Duration::from_secs(6))
                .timeout(Duration::from_secs(12))
                .redirect(Policy::none())
                .build()
                .map_err(|e| format!("build QQ auth client: {}", e.without_url()))
        })
        .as_ref()
        .map_err(|e| e.clone())
}

fn ptuicb_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"ptuiCB\('([^']*)','([^']*)','([^']*)','([^']*)','([^']*)'")
            .expect("valid ptuicb regex")
    })
}

fn wx_qr_uuid_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"/connect/qrcode/([A-Za-z0-9_-]+)").expect("valid wx uuid regex"))
}

fn wx_errcode_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"wx_errcode\s*=\s*(\d+)").expect("valid wx errcode regex"))
}

fn wx_code_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r#"wx_code\s*=\s*['"]([^'"]+)['"]"#).expect("valid wx code regex"))
}

fn collect_set_cookies(
    headers: &reqwest::header::HeaderMap,
    target: &mut BTreeMap<String, String>,
) {
    for val in headers.get_all(reqwest::header::SET_COOKIE) {
        if let Ok(s) = val.to_str() {
            if let Some(first) = s.split(';').next() {
                if let Some((k, v)) = first.split_once('=') {
                    let k = k.trim();
                    let v = v.trim();
                    if !k.is_empty() && !v.is_empty() {
                        target.insert(k.to_string(), v.to_string());
                    }
                }
            }
        }
    }
}

fn format_cookie_header(map: &BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Start QQ QR login; returns `(qr_image_data_url, qrsig)`.
pub async fn start_qq_qr() -> Result<(String, String), String> {
    let client = no_redirect_client()?;
    let t = (now_millis() as u64).saturating_mul(1_000_000);
    let url = format!(
        "https://ssl.ptlogin2.qq.com/ptqrshow?appid=716027609&e=2&l=M&s=3&d=72&v=4&t={t}&daid=383&pt_3rd_aid=100497308"
    );
    let resp = client
        .get(&url)
        .header("User-Agent", DESKTOP_UA)
        .header("Referer", "https://xui.ptlogin2.qq.com/")
        .send()
        .await
        .map_err(|e| format!("QQ QR fetch failed: {}", e.without_url()))?;

    let mut cookies = BTreeMap::new();
    collect_set_cookies(resp.headers(), &mut cookies);
    let qrsig = cookies
        .get("qrsig")
        .cloned()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "QQ QR response missing qrsig cookie".to_string())?;

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("QQ QR bytes failed: {}", e.without_url()))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
    Ok((format!("data:image/png;base64,{b64}"), qrsig))
}

/// Poll QQ QR login and complete OAuth -> QQ Music musicu exchange when confirmed.
pub async fn poll_qq_qr(qrsig: &str) -> Result<QqQrPoll, String> {
    let client = no_redirect_client()?;
    let token = hash33(qrsig, 0);
    let now = now_millis();
    let url = format!(
        "https://ssl.ptlogin2.qq.com/ptqrlogin?u1=https%3A%2F%2Fgraph.qq.com%2Foauth2.0%2Flogin_jump&ptqrtoken={token}&ptredirect=0&h=1&t=1&g=1&from_ui=1&ptlang=2052&action=0-0-{now}&js_ver=20102616&js_type=1&pt_uistyle=40&aid=716027609&daid=383&pt_3rd_aid=100497308&has_onekey=1"
    );
    let resp = client
        .get(&url)
        .header("User-Agent", DESKTOP_UA)
        .header("Referer", "https://xui.ptlogin2.qq.com/")
        .header("Cookie", format!("qrsig={qrsig}"))
        .send()
        .await
        .map_err(|e| format!("QQ QR poll failed: {}", e.without_url()))?;

    let mut graph_cookies = BTreeMap::new();
    collect_set_cookies(resp.headers(), &mut graph_cookies);
    let body = resp
        .text()
        .await
        .map_err(|e| format!("QQ QR poll body failed: {}", e.without_url()))?;

    let Some(caps) = ptuicb_regex().captures(&body) else {
        return Ok(QqQrPoll::Waiting);
    };
    let code = caps.get(1).map(|m| m.as_str()).unwrap_or("");
    let callback_url = caps.get(3).map(|m| m.as_str()).unwrap_or("");
    let message = caps.get(5).map(|m| m.as_str()).unwrap_or("");

    match code {
        "66" => Ok(QqQrPoll::Waiting),
        "67" => Ok(QqQrPoll::Scanned),
        "65" => Ok(QqQrPoll::Expired),
        "68" => Ok(QqQrPoll::Rejected(if message.is_empty() {
            "用户取消登录".into()
        } else {
            message.to_string()
        })),
        "0" => {
            let parsed =
                Url::parse(callback_url).map_err(|e| format!("invalid QQ callback URL: {e}"))?;
            let cb_host = parsed.host_str().unwrap_or("");
            if parsed.scheme() != "https"
                || !matches!(
                    cb_host,
                    "ptlogin2.graph.qq.com" | "ssl.ptlogin2.graph.qq.com"
                )
            {
                return Err("QQ callback URL host rejected".into());
            }

            let mut uin = String::new();
            let mut sigx = String::new();
            for (k, v) in parsed.query_pairs() {
                if k == "uin" {
                    uin = v.to_string();
                } else if k == "ptsigx" {
                    sigx = v.to_string();
                }
            }
            if uin.is_empty() || !uin.bytes().all(|b| b.is_ascii_digit()) || sigx.is_empty() {
                return Err("QQ callback URL missing valid uin or ptsigx".into());
            }

            // Step 3: check_sig -> capture p_skey (properly URL-encoded params on validated host)
            let sig_url = Url::parse_with_params(
                &format!("https://{cb_host}/check_sig"),
                &[
                    ("uin", uin.as_str()),
                    ("pttype", "1"),
                    ("service", "ptqrlogin"),
                    ("nodirect", "0"),
                    ("ptsigx", sigx.as_str()),
                    ("s_url", "https://graph.qq.com/oauth2.0/login_jump"),
                    ("ptlang", "2052"),
                    ("ptredirect", "100"),
                    ("aid", "716027609"),
                    ("daid", "383"),
                    ("j_later", "0"),
                    ("low_login_hour", "0"),
                    ("regmaster", "0"),
                    ("pt_login_type", "3"),
                    ("pt_aid", "0"),
                    ("pt_aaid", "16"),
                    ("pt_light", "0"),
                    ("pt_3rd_aid", "100497308"),
                ],
            )
            .map_err(|e| format!("build QQ check_sig URL: {e}"))?;

            let sig_resp = client
                .get(sig_url)
                .header("User-Agent", DESKTOP_UA)
                .header("Cookie", format_cookie_header(&graph_cookies))
                .send()
                .await
                .map_err(|e| format!("QQ check_sig failed: {}", e.without_url()))?;
            collect_set_cookies(sig_resp.headers(), &mut graph_cookies);

            let p_skey = graph_cookies
                .get("p_skey")
                .or_else(|| graph_cookies.get("skey"))
                .cloned()
                .ok_or_else(|| "QQ check_sig missing p_skey".to_string())?;
            let gtk = hash33(&p_skey, 5381);
            let auth_time = (now_millis() / 1000) * 1000;
            let ui_uuid = uuid::Uuid::new_v4().to_string();

            // Step 4: graph.qq.com/oauth2.0/authorize -> 302 Location with code
            let auth_resp = client
                .post("https://graph.qq.com/oauth2.0/authorize")
                .header("User-Agent", DESKTOP_UA)
                .header("Referer", "https://graph.qq.com/oauth2.0/login_jump")
                .header("Cookie", format_cookie_header(&graph_cookies))
                .form(&[
                    ("response_type", "code".to_string()),
                    ("client_id", "100497308".to_string()),
                    (
                        "redirect_uri",
                        "https://y.qq.com/portal/wx_redirect.html?login_type=1&surl=https%3A%2F%2Fy.qq.com%2F"
                            .to_string(),
                    ),
                    ("scope", "get_user_info,get_app_friends".to_string()),
                    ("state", "state".to_string()),
                    ("switch", String::new()),
                    ("from_ptlogin", "1".to_string()),
                    ("src", "1".to_string()),
                    ("update_auth", "1".to_string()),
                    ("openapi", "1010_1030".to_string()),
                    ("g_tk", gtk.to_string()),
                    ("auth_time", auth_time.to_string()),
                    ("ui", ui_uuid),
                ])
                .send()
                .await
                .map_err(|e| format!("QQ OAuth authorize failed: {}", e.without_url()))?;

            let auth_status = auth_resp.status();
            let location = match auth_resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
            {
                Some(loc) => loc,
                None => {
                    let snippet: String = auth_resp
                        .text()
                        .await
                        .unwrap_or_default()
                        .chars()
                        .take(200)
                        .collect();
                    return Err(format!(
                        "QQ OAuth authorize did not return redirect Location (HTTP {}, body: {})",
                        auth_status.as_u16(),
                        snippet.trim()
                    ));
                }
            };
            let loc_url =
                Url::parse(&location).map_err(|e| format!("invalid QQ OAuth redirect URL: {e}"))?;
            if loc_url.scheme() != "https" || loc_url.host_str() != Some("y.qq.com") {
                return Err("QQ OAuth redirect host rejected".into());
            }
            let oauth_code = loc_url
                .query_pairs()
                .find(|(k, _)| k == "code")
                .map(|(_, v)| v.to_string())
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "QQ OAuth redirect missing code".to_string())?;

            // Step 5: Exchange code with signed QQ Music musics.fcg
            exchange_qq_oauth_code(client, &oauth_code).await
        }
        _ => Ok(QqQrPoll::Waiting),
    }
}

async fn exchange_qq_oauth_code(client: &Client, code: &str) -> Result<QqQrPoll, String> {
    let payload = json!({
        "comm": {
            "g_tk": 5381,
            "platform": "yqq",
            "ct": 24,
            "cv": 0,
            "tmeLoginType": 2,
        },
        "req_0": {
            "module": "QQConnectLogin.LoginServer",
            "method": "QQLogin",
            "param": { "code": code },
        }
    });
    let val = signed_musicu_post(client, None, DESKTOP_UA, &payload)
        .await
        .map_err(|e| format!("QQ Music token exchange failed: {e}"))?;
    let data = val
        .pointer("/req_0/data")
        .ok_or_else(|| "QQ Music exchange missing req_0.data".to_string())?;
    build_authorized_from_login_data(data, "qq_qr")
}

/// Start WeChat QR login for QQ Music; returns `(qr_image_data_url, wx_uuid)`.
pub async fn start_wx_qr(client: &Client) -> Result<(String, String), String> {
    let page_url = "https://open.weixin.qq.com/connect/qrconnect?appid=wx48db31d50e334801&redirect_uri=https%3A%2F%2Fy.qq.com%2Fportal%2Fwx_redirect.html%3Flogin_type%3D2%26surl%3Dhttps%3A%2F%2Fy.qq.com%2F&response_type=code&scope=snsapi_login&state=STATE";
    let html = client
        .get(page_url)
        .timeout(Duration::from_secs(8))
        .header("User-Agent", DESKTOP_UA)
        .send()
        .await
        .map_err(|e| format!("WeChat QR page fetch failed: {}", e.without_url()))?
        .text()
        .await
        .map_err(|e| format!("WeChat QR page body failed: {}", e.without_url()))?;

    let wx_uuid = wx_qr_uuid_regex()
        .captures(&html)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .ok_or_else(|| "WeChat QR page did not contain qrcode UUID".to_string())?;

    let img_url = format!("https://open.weixin.qq.com/connect/qrcode/{wx_uuid}");
    let img_bytes = client
        .get(&img_url)
        .timeout(Duration::from_secs(8))
        .header("User-Agent", DESKTOP_UA)
        .header("Referer", "https://open.weixin.qq.com/")
        .send()
        .await
        .map_err(|e| format!("WeChat QR image fetch failed: {}", e.without_url()))?
        .bytes()
        .await
        .map_err(|e| format!("WeChat QR image bytes failed: {}", e.without_url()))?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(&img_bytes);
    Ok((format!("data:image/jpeg;base64,{b64}"), wx_uuid))
}

pub async fn poll_wx_qr(
    client: &Client,
    wx_uuid: &str,
    was_scanned: bool,
) -> Result<QqQrPoll, String> {
    let mut url = format!(
        "https://long.open.weixin.qq.com/connect/l/qrconnect?uuid={wx_uuid}&_={}",
        now_millis()
    );
    if was_scanned {
        url.push_str("&last=404");
    }

    let resp = match client
        .get(&url)
        .timeout(Duration::from_secs(12))
        .header("User-Agent", DESKTOP_UA)
        .header("Referer", "https://open.weixin.qq.com/")
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) if e.is_timeout() => {
            return Ok(if was_scanned {
                QqQrPoll::Scanned
            } else {
                QqQrPoll::Waiting
            });
        }
        Err(e) => return Err(format!("WeChat QR poll failed: {}", e.without_url())),
    };

    let body = resp.text().await.unwrap_or_default();
    let code = wx_errcode_regex()
        .captures(&body)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .unwrap_or("408");

    match code {
        "408" => Ok(if was_scanned {
            QqQrPoll::Scanned
        } else {
            QqQrPoll::Waiting
        }),
        "404" => Ok(QqQrPoll::Scanned),
        "402" => Ok(QqQrPoll::Expired),
        "403" => Ok(QqQrPoll::Rejected("用户取消微信授权".into())),
        "405" => {
            let wx_code = wx_code_regex()
                .captures(&body)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_string())
                .ok_or_else(|| "WeChat QR confirmed without wx_code".to_string())?;
            exchange_wx_code(client, &wx_code).await
        }
        _ => Ok(QqQrPoll::Waiting),
    }
}

async fn exchange_wx_code(client: &Client, code: &str) -> Result<QqQrPoll, String> {
    let payload = json!({
        "comm": {
            "tmeAppID": "qqmusic",
            "tmeLoginType": "1",
            "g_tk": 5381,
            "platform": "yqq",
            "ct": 24,
            "cv": 0,
        },
        "req": {
            "module": "music.login.LoginServer",
            "method": "Login",
            "param": {
                "strAppid": "wx48db31d50e334801",
                "code": code,
            }
        }
    });
    let val = signed_musicu_post(client, None, DESKTOP_UA, &payload)
        .await
        .map_err(|e| format!("QQ Music WeChat login exchange failed: {e}"))?;
    let data = val
        .pointer("/req/data")
        .ok_or_else(|| "QQ Music WeChat exchange missing req.data".to_string())?;
    build_authorized_from_login_data(data, "wx_qr")
}

fn build_authorized_from_login_data(data: &Value, channel: &str) -> Result<QqQrPoll, String> {
    let music_id = data
        .get("str_musicid")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .or_else(|| {
            data.get("musicid")
                .and_then(|v| v.as_i64())
                .map(|n| n.to_string())
        })
        .unwrap_or_default();
    let uin = normalize_uin(&music_id);
    let music_key = data
        .get("musickey")
        .or_else(|| data.get("music_key"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    if uin.is_empty() || music_key.is_empty() {
        return Err("QQ Music login exchange did not return musicid/musickey".into());
    }

    let is_wechat = channel == "wx_qr";
    let login_type = if is_wechat { "2" } else { "1" };
    let openid = data
        .get("openid")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let unionid = data
        .get("unionid")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");
    let encrypt_uin = data
        .get("encryptUin")
        .or_else(|| data.get("euin"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("");

    let mut cookie_map = BTreeMap::new();
    cookie_map.insert("uin".to_string(), uin.clone());
    cookie_map.insert("qqmusic_uin".to_string(), uin.clone());
    cookie_map.insert("qm_keyst".to_string(), music_key.clone());
    cookie_map.insert("qqmusic_key".to_string(), music_key);
    cookie_map.insert("login_type".to_string(), login_type.to_string());
    if is_safe_cookie_value(openid) {
        cookie_map.insert("openid".to_string(), openid.to_string());
        if is_wechat {
            cookie_map.insert("wxopenid".to_string(), openid.to_string());
        }
    }
    if is_safe_cookie_value(unionid) {
        cookie_map.insert("unionid".to_string(), unionid.to_string());
    }
    if is_safe_cookie_value(encrypt_uin) {
        cookie_map.insert("encryptUin".to_string(), encrypt_uin.to_string());
    }
    if is_wechat {
        let wxuin = data
            .get("wxuin")
            .and_then(|v| {
                v.as_str()
                    .map(normalize_uin)
                    .or_else(|| v.as_i64().map(|n| n.to_string()))
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| uin.clone());
        cookie_map.insert("wxuin".to_string(), wxuin);
    }

    let cookie = format_cookie_header(&cookie_map);
    let extra_json = json!({
        "channel": channel,
        "openid": openid,
        "unionid": unionid,
        "encryptUin": encrypt_uin,
        "expiredAt": data.get("expired_at").and_then(|v| v.as_i64()).unwrap_or(0),
    })
    .to_string();

    Ok(QqQrPoll::Authorized {
        cookie,
        extra_json,
        uin,
    })
}

pub async fn fetch_profile(client: &Client, creds: &QqCredentials) -> Result<QqProfile, String> {
    let gtk = hash33(&creds.music_key, 5381);
    let url = format!(
        "https://c6.y.qq.com/rsc/fcgi-bin/fcg_get_profile_homepage.fcg?g_tk={gtk}&format=json&inCharset=utf-8&outCharset=utf-8&notice=0&cid=205360838&needNewCode=0&loginUin={}&hostUin=0&userid={}&reqfrom=1",
        creds.uin, creds.uin
    );
    let resp = client
        .get(&url)
        .timeout(Duration::from_secs(8))
        .header("User-Agent", DESKTOP_UA)
        .header("Referer", "https://y.qq.com/")
        .header("Cookie", &creds.raw_cookie)
        .send()
        .await
        .map_err(|e| format!("QQ Music profile request failed: {}", e.without_url()))?;
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("QQ Music profile JSON error: {}", e.without_url()))?;
    let code = val.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
    if code != 0 {
        return Err("QQ 音乐登录态已失效或 Cookie 无效 / QQ Music session expired".into());
    }
    let creator = val.pointer("/data/creator");
    let nickname = creator
        .and_then(|c| c.get("nick"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("QQ 音乐用户")
        .to_string();
    let avatar_url = creator
        .and_then(|c| c.get("headpic"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(|s| s.replace("http://", "https://"));

    Ok(QqProfile {
        user_id: creds.uin.clone(),
        nickname,
        avatar_url,
        extra_label: format!("UIN {}", creds.uin),
    })
}

async fn signed_musicu_post(
    client: &Client,
    creds_opt: Option<&QqCredentials>,
    user_agent: &str,
    body: &Value,
) -> Result<Value, String> {
    let body_str =
        serde_json::to_string(body).map_err(|e| format!("QQ Music JSON serialize error: {e}"))?;
    let sign = crate::platforms::tx::zzc_sign(&body_str);
    let url = format!("https://u.y.qq.com/cgi-bin/musics.fcg?sign={sign}");
    let mut req = client
        .post(&url)
        .timeout(Duration::from_secs(10))
        .header("User-Agent", user_agent)
        .header("Referer", "https://y.qq.com/")
        .header("Content-Type", "application/json")
        .body(body_str);
    if let Some(c) = creds_opt {
        req = req.header("Cookie", &c.raw_cookie);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("QQ Music musicu failed: {}", e.without_url()))?;
    if !resp.status().is_success() {
        return Err(format!("QQ Music musicu HTTP {}", resp.status().as_u16()));
    }
    resp.json::<Value>()
        .await
        .map_err(|e| format!("QQ Music musicu JSON error: {}", e.without_url()))
}

async fn musicu_post(
    client: &Client,
    creds_opt: Option<&QqCredentials>,
    body: Value,
) -> Result<Value, String> {
    signed_musicu_post(client, creds_opt, DESKTOP_UA, &body).await
}

fn build_auth_comm(creds: &QqCredentials) -> Value {
    let tme_login_type = if creds.is_wechat { 1 } else { 2 };
    let mut comm = json!({
        "ct": 24,
        "cv": 0,
        "g_tk": hash33(&creds.music_key, 5381),
        "uin": creds.uin,
        "authst": creds.music_key,
        "tmeAppID": "qqmusic",
        "tmeLoginType": tme_login_type,
        "format": "json",
        "platform": "yqq.json",
    });
    if !creds.openid.is_empty() {
        comm["openid"] = json!(creds.openid);
    }
    comm
}

fn is_qq_auth_expired_code(code: i64) -> bool {
    matches!(code, 1000 | 2000 | 100001 | -1000)
}

fn parse_user_playlists_from_responses(
    musicu_val: &Value,
    homepage_val: Option<&Value>,
    fav_val: Option<&Value>,
) -> Result<Vec<CollectionSummary>, String> {
    let top_code = musicu_val.get("code").and_then(|v| v.as_i64()).unwrap_or(0);
    let req_code = musicu_val
        .pointer("/req_0/code")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    if is_qq_auth_expired_code(top_code) || is_qq_auth_expired_code(req_code) {
        return Err("QQ 音乐登录态已失效，请重新登录 / QQ Music session expired".into());
    }

    let mut out: Vec<CollectionSummary> = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let created_list = musicu_val
        .pointer("/req_0/data/v_playlist")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    for item in created_list {
        let dir_id = item
            .get("dirId")
            .or_else(|| item.get("dirid"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        let is_liked = dir_id == 201;
        let raw_tid = item
            .get("tid")
            .or_else(|| item.get("diss_id"))
            .and_then(|v| {
                v.as_i64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_str().map(str::to_string))
            })
            .unwrap_or_default();
        let id = if !raw_tid.is_empty() && raw_tid != "0" {
            raw_tid
        } else if is_liked {
            "dir:201".to_string()
        } else {
            continue;
        };
        let mut title = item
            .get("dirName")
            .or_else(|| item.get("diss_name"))
            .or_else(|| item.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            if is_liked {
                title = "我喜欢".to_string();
            } else {
                continue;
            }
        }
        let cover_url = item
            .get("picUrl")
            .or_else(|| item.get("diss_cover"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(upgrade_https);
        let track_count = item
            .get("songNum")
            .or_else(|| item.get("song_cnt"))
            .and_then(|v| v.as_u64())
            .map(|n| n as u32);
        let play_count = item.get("listenNum").and_then(|v| v.as_u64());
        if seen.insert(id.clone()) {
            out.push(CollectionSummary {
                id,
                source: "tx".into(),
                kind: "playlist".into(),
                title,
                subtitle: if is_liked {
                    "我喜欢的音乐 · QQ 音乐".into()
                } else {
                    "QQ 音乐歌单".into()
                },
                cover_url,
                track_count,
                play_count,
                plugin_id: None,
            });
        }
    }

    // Also inspect any subscribed/collected playlists returned inside musicu response
    for key in ["v_collect", "v_fav", "disslist", "cdlist"] {
        if let Some(arr) = musicu_val
            .pointer(&format!("/req_0/data/{key}"))
            .and_then(|v| v.as_array())
        {
            for item in arr {
                if let Some(summary) = parse_subscribed_playlist_item(item) {
                    if seen.insert(summary.id.clone()) {
                        out.push(summary);
                    }
                }
            }
        }
    }

    // Merge Liked Songs real tid & created playlists from profile homepage if available
    if let Some(hp) = homepage_val {
        let hp_code = hp.get("code").and_then(|v| v.as_i64()).unwrap_or(-1);
        if is_qq_auth_expired_code(hp_code) && out.is_empty() {
            return Err("QQ 音乐登录态已失效，请重新登录 / QQ Music session expired".into());
        }
        if hp_code == 0 {
            if let Some(liked) = hp
                .pointer("/data/mymusic")
                .and_then(|v| v.as_array())
                .and_then(|arr| arr.first())
            {
                let liked_id = liked
                    .get("id")
                    .and_then(|v| {
                        v.as_i64()
                            .map(|n| n.to_string())
                            .or_else(|| v.as_str().map(str::to_string))
                    })
                    .filter(|s| !s.is_empty() && s != "0");
                let liked_title = liked
                    .get("title")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("我喜欢")
                    .to_string();
                let liked_cover = liked
                    .get("picurl")
                    .or_else(|| liked.get("laypic"))
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(upgrade_https);
                let liked_count = liked.get("num0").and_then(|v| v.as_u64()).map(|n| n as u32);
                if let Some(real_id) = liked_id {
                    if let Some(existing) = out.iter_mut().find(|p| p.id == "dir:201") {
                        existing.id = real_id.clone();
                        if existing.cover_url.is_none() {
                            existing.cover_url = liked_cover;
                        }
                        if existing.track_count.is_none() {
                            existing.track_count = liked_count;
                        }
                        seen.insert(real_id);
                    } else if seen.insert(real_id.clone()) {
                        out.insert(
                            0,
                            CollectionSummary {
                                id: real_id,
                                source: "tx".into(),
                                kind: "playlist".into(),
                                title: liked_title,
                                subtitle: "我喜欢的音乐 · QQ 音乐".into(),
                                cover_url: liked_cover,
                                track_count: liked_count,
                                play_count: None,
                                plugin_id: None,
                            },
                        );
                    }
                }
            }

            if let Some(mydiss) = hp.pointer("/data/mydiss/list").and_then(|v| v.as_array()) {
                for item in mydiss {
                    let id = item
                        .get("dissid")
                        .and_then(|v| {
                            v.as_i64()
                                .map(|n| n.to_string())
                                .or_else(|| v.as_str().map(str::to_string))
                        })
                        .unwrap_or_default();
                    let title = item
                        .get("title")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    if id.is_empty() || id == "0" || title.is_empty() || !seen.insert(id.clone()) {
                        continue;
                    }
                    let cover_url = item
                        .get("picurl")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(upgrade_https);
                    out.push(CollectionSummary {
                        id,
                        source: "tx".into(),
                        kind: "playlist".into(),
                        title,
                        subtitle: "QQ 音乐歌单".into(),
                        cover_url,
                        track_count: None,
                        play_count: None,
                        plugin_id: None,
                    });
                }
            }
        }
    }

    // Merge subscribed/collected playlists from fcg_get_profile_order_asset.fcg
    if let Some(fav) = fav_val {
        if fav.get("code").and_then(|v| v.as_i64()) == Some(0) {
            if let Some(cdlist) = fav.pointer("/data/cdlist").and_then(|v| v.as_array()) {
                for item in cdlist {
                    if let Some(summary) = parse_subscribed_playlist_item(item) {
                        if seen.insert(summary.id.clone()) {
                            out.push(summary);
                        }
                    }
                }
            }
        }
    }

    Ok(out)
}

fn parse_subscribed_playlist_item(item: &Value) -> Option<CollectionSummary> {
    let id = item
        .get("dissid")
        .or_else(|| item.get("tid"))
        .or_else(|| item.get("diss_id"))
        .and_then(|v| {
            v.as_i64()
                .map(|n| n.to_string())
                .or_else(|| v.as_str().map(str::to_string))
        })
        .unwrap_or_default();
    if id.is_empty() || id == "0" {
        return None;
    }
    let title = item
        .get("dissname")
        .or_else(|| item.get("dirName"))
        .or_else(|| item.get("diss_name"))
        .or_else(|| item.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return None;
    }
    let cover_url = item
        .get("logo")
        .or_else(|| item.get("picUrl"))
        .or_else(|| item.get("diss_cover"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(upgrade_https);
    let track_count = item
        .get("songnum")
        .or_else(|| item.get("songNum"))
        .or_else(|| item.get("song_cnt"))
        .and_then(|v| v.as_u64())
        .map(|n| n as u32);
    let play_count = item
        .get("listennum")
        .or_else(|| item.get("listenNum"))
        .and_then(|v| v.as_u64());
    let creator = item
        .get("nickname")
        .or_else(|| item.pointer("/creator/nick"))
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let subtitle = match creator {
        Some(c) => format!("收藏歌单 · {c}"),
        None => "收藏的 QQ 音乐歌单".to_string(),
    };
    Some(CollectionSummary {
        id,
        source: "tx".into(),
        kind: "playlist".into(),
        title,
        subtitle,
        cover_url,
        track_count,
        play_count,
        plugin_id: None,
    })
}

pub async fn fetch_user_playlists(
    client: &Client,
    creds: &QqCredentials,
) -> Result<Vec<CollectionSummary>, String> {
    let gtk = hash33(&creds.music_key, 5381);
    let body = json!({
        "comm": build_auth_comm(creds),
        "req_0": {
            "module": "music.musicasset.PlaylistBaseRead",
            "method": "GetPlaylistByUin",
            "param": { "uin": creds.uin }
        }
    });
    let homepage_url = format!(
        "https://c6.y.qq.com/rsc/fcgi-bin/fcg_get_profile_homepage.fcg?g_tk={gtk}&format=json&inCharset=utf-8&outCharset=utf-8&notice=0&cid=205360838&needNewCode=0&loginUin={}&hostUin=0&userid={}&reqfrom=1",
        creds.uin, creds.uin
    );
    let fav_url = format!(
        "https://c6.y.qq.com/fav/fcgi-bin/fcg_get_profile_order_asset.fcg?g_tk={gtk}&format=json&inCharset=utf-8&outCharset=utf-8&notice=0&ct=20&cid=205360956&userid={}&reqtype=3&sin=0&ein=100",
        creds.uin
    );

    let (musicu_res, homepage_val, fav_val) = tokio::join!(
        musicu_post(client, Some(creds), body),
        async {
            let resp = client
                .get(&homepage_url)
                .timeout(Duration::from_secs(5))
                .header("User-Agent", DESKTOP_UA)
                .header("Referer", "https://y.qq.com/")
                .header("Cookie", &creds.raw_cookie)
                .send()
                .await
                .ok()?;
            resp.json::<Value>().await.ok()
        },
        async {
            let resp = client
                .get(&fav_url)
                .timeout(Duration::from_secs(5))
                .header("User-Agent", DESKTOP_UA)
                .header("Referer", "https://y.qq.com/")
                .header("Cookie", &creds.raw_cookie)
                .send()
                .await
                .ok()?;
            resp.json::<Value>().await.ok()
        },
    );

    let musicu_val = musicu_res?;
    parse_user_playlists_from_responses(&musicu_val, homepage_val.as_ref(), fav_val.as_ref())
}

pub async fn fetch_recommend_playlists(
    client: &Client,
    creds_opt: Option<&QqCredentials>,
) -> Vec<CollectionSummary> {
    let body = json!({
        "comm": { "ct": 24, "cv": 0, "format": "json", "platform": "yqq.json" },
        "req_0": {
            "module": "music.playlist.PlaylistSquare",
            "method": "GetRecommendFeed",
            "param": { "From": 0, "Size": 16 }
        }
    });
    let Ok(val) = musicu_post(client, creds_opt, body).await else {
        return Vec::new();
    };
    let list = val
        .pointer("/req_0/data/List")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in list {
        let Some(basic) = item.pointer("/Playlist/basic") else {
            continue;
        };
        let id = basic
            .get("tid")
            .and_then(|v| {
                v.as_i64()
                    .map(|n| n.to_string())
                    .or_else(|| v.as_str().map(str::to_string))
            })
            .unwrap_or_default();
        let title = basic
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        let cover_url = basic
            .pointer("/cover/medium_url")
            .or_else(|| basic.pointer("/cover/default_url"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.replace("http://", "https://"));
        let creator = basic
            .pointer("/creator/nick")
            .and_then(|v| v.as_str())
            .unwrap_or("QQ 音乐精选")
            .to_string();
        let play_count = basic.get("play_cnt").and_then(|v| v.as_u64());
        out.push(CollectionSummary {
            id,
            source: "tx".into(),
            kind: "playlist".into(),
            title,
            subtitle: creator,
            cover_url,
            track_count: None,
            play_count,
            plugin_id: None,
        });
    }
    out
}

pub async fn fetch_rankings(
    client: &Client,
    creds_opt: Option<&QqCredentials>,
) -> Vec<CollectionSummary> {
    let body = json!({
        "comm": { "ct": 24, "cv": 0, "format": "json", "platform": "yqq.json" },
        "req_0": {
            "module": "music.musicToplist.Toplist",
            "method": "GetAll",
            "param": {}
        }
    });
    let Ok(val) = musicu_post(client, creds_opt, body).await else {
        return Vec::new();
    };
    let groups = val
        .pointer("/req_0/data/group")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::new();
    for g in groups {
        let Some(lists) = g.get("toplist").and_then(|v| v.as_array()) else {
            continue;
        };
        for item in lists {
            let Some(top_id) = item.get("topId").and_then(|v| v.as_i64()) else {
                continue;
            };
            let title = item
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if title.is_empty() {
                continue;
            }
            let subtitle = item
                .get("updateTips")
                .or_else(|| item.get("period"))
                .and_then(|v| v.as_str())
                .unwrap_or("QQ 音乐榜单")
                .to_string();
            let cover_url = item
                .get("frontPicUrl")
                .or_else(|| item.get("headPicUrl"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .map(|s| s.replace("http://", "https://"));
            let play_count = item.get("listenNum").and_then(|v| v.as_u64());
            out.push(CollectionSummary {
                id: top_id.to_string(),
                source: "tx".into(),
                kind: "ranking".into(),
                title,
                subtitle,
                cover_url,
                track_count: item
                    .get("totalNum")
                    .and_then(|v| v.as_u64())
                    .map(|n| n as u32),
                play_count,
                plugin_id: None,
            });
            if out.len() >= 18 {
                return out;
            }
        }
    }
    out
}

pub async fn fetch_collection_detail(
    client: &Client,
    creds_opt: Option<&QqCredentials>,
    kind: &str,
    id: &str,
) -> Result<CollectionDetail, String> {
    let trimmed_id = id.trim();

    if kind == "ranking" {
        let num_id: i64 = trimmed_id
            .parse()
            .map_err(|_| "invalid QQ Music collection id".to_string())?;
        let comm = creds_opt.map(build_auth_comm).unwrap_or_else(
            || json!({ "ct": 24, "cv": 0, "format": "json", "platform": "yqq.json" }),
        );
        let body = json!({
            "comm": comm,
            "req_0": {
                "module": "music.musicToplist.Toplist",
                "method": "GetDetail",
                "param": {
                    "topId": num_id,
                    "offset": 0,
                    "num": 100,
                    "withTags": true,
                }
            }
        });
        let val = musicu_post(client, creds_opt, body).await?;
        let data = val
            .pointer("/req_0/data")
            .ok_or_else(|| "QQ Music ranking not found".to_string())?;
        let info = data.get("data");
        let title = info
            .and_then(|d| d.get("title"))
            .and_then(|v| v.as_str())
            .unwrap_or("QQ 音乐榜单")
            .to_string();
        let description = info
            .and_then(|d| d.get("intro"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let cover_url = info
            .and_then(|d| d.get("frontPicUrl").or_else(|| d.get("headPicUrl")))
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.replace("http://", "https://"));
        let songs = data
            .get("songInfoList")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let tracks: Vec<Track> = songs.iter().filter_map(parse_tx_song).collect();
        return Ok(CollectionDetail {
            summary: CollectionSummary {
                id: id.to_string(),
                source: "tx".into(),
                kind: "ranking".into(),
                title,
                subtitle: "QQ 音乐官方榜单".into(),
                cover_url,
                track_count: Some(tracks.len() as u32),
                play_count: info
                    .and_then(|d| d.get("listenNum"))
                    .and_then(|v| v.as_u64()),
                plugin_id: None,
            },
            description,
            tracks,
        });
    }

    let (disstid, dirid) = if let Some(dir_str) = trimmed_id.strip_prefix("dir:") {
        let dir_num: i64 = dir_str
            .parse()
            .map_err(|_| "invalid QQ Music directory id".to_string())?;
        (0i64, dir_num)
    } else {
        let num_id: i64 = trimmed_id
            .parse()
            .map_err(|_| "invalid QQ Music collection id".to_string())?;
        (num_id, 0i64)
    };

    let comm = creds_opt.map(build_auth_comm).unwrap_or_else(|| {
        json!({
            "ct": 24,
            "cv": 0,
            "format": "json",
            "platform": "yqq.json",
        })
    });

    let mut param = json!({
        "disstid": disstid,
        "dirid": dirid,
        "tag": true,
        "song_begin": 0,
        "song_num": 100,
        "userinfo": true,
        "orderlist": true,
        "onlysonglist": false,
    });
    if dirid > 0 {
        if let Some(c) = creds_opt {
            param["uin"] = json!(c.uin);
        }
    }

    let body = json!({
        "comm": comm,
        "req_0": {
            "module": "music.srfDissInfo.DissInfo",
            "method": "CgiGetDiss",
            "param": param
        }
    });
    let val = musicu_post(client, creds_opt, body).await?;
    let data = val
        .pointer("/req_0/data")
        .ok_or_else(|| "QQ Music playlist not found".to_string())?;
    let dirinfo = data.get("dirinfo");
    let title = dirinfo
        .and_then(|d| d.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("QQ 音乐歌单")
        .to_string();
    let description = dirinfo
        .and_then(|d| d.get("desc"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let subtitle = dirinfo
        .and_then(|d| d.pointer("/creator/nick"))
        .and_then(|v| v.as_str())
        .unwrap_or("QQ 音乐")
        .to_string();
    let cover_url = dirinfo
        .and_then(|d| d.get("picurl"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(upgrade_https);
    let songs = data
        .get("songlist")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let tracks: Vec<Track> = songs.iter().filter_map(parse_tx_song).collect();

    Ok(CollectionDetail {
        summary: CollectionSummary {
            id: id.to_string(),
            source: "tx".into(),
            kind: kind.to_string(),
            title,
            subtitle,
            cover_url,
            track_count: Some(tracks.len() as u32),
            play_count: dirinfo
                .and_then(|d| d.get("listennum"))
                .and_then(|v| v.as_u64()),
            plugin_id: None,
        },
        description,
        tracks,
    })
}

pub fn is_qq_trial_vkey_entry(entry: &Value, purl: &str, expected_duration_secs: f64) -> bool {
    for flag in ["ifpreview", "is_preview", "isPreview", "preview", "isTry"] {
        if let Some(v) = entry.get(flag) {
            if v.as_bool() == Some(true) || v.as_i64().unwrap_or(0) > 0 {
                return true;
            }
        }
    }
    let filename = entry.get("filename").and_then(|v| v.as_str()).unwrap_or("");
    let path_part = purl.split('?').next().unwrap_or(purl);
    let basename = path_part.rsplit('/').next().unwrap_or(path_part);
    let lower_name = basename.to_ascii_lowercase();
    let lower_fn = filename.to_ascii_lowercase();
    if lower_name.starts_with("rs02")
        || lower_fn.starts_with("rs02")
        || lower_name.contains("preview")
        || lower_name.contains("audition")
        || lower_name.contains("try_")
    {
        return true;
    }
    if expected_duration_secs > 90.0 {
        if let Some(raw_dur) = entry
            .get("duration")
            .or_else(|| entry.get("playtime"))
            .or_else(|| entry.get("interval"))
            .and_then(|v| v.as_u64())
        {
            if raw_dur > 0 {
                let dur_secs = if raw_dur > 1000 {
                    raw_dur / 1000
                } else {
                    raw_dur
                };
                if dur_secs > 0 && dur_secs <= 62 {
                    return true;
                }
            }
        }
    }
    false
}

fn pick_best_sip(data: &Value) -> &str {
    let candidates: Vec<&str> = data
        .get("sip")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty() && !s.starts_with("http://ws"))
                .collect()
        })
        .unwrap_or_default();
    candidates
        .iter()
        .copied()
        .find(|s| !is_ip_host_url(s))
        .or_else(|| candidates.first().copied())
        .unwrap_or("https://isure.stream.qqmusic.qq.com/")
}

pub async fn resolve_official_playback(
    client: &Client,
    creds: &QqCredentials,
    track: &Track,
    preferred_quality: Quality,
) -> Result<OfficialAudio, String> {
    let songmid = track.songmid.trim();
    if songmid.is_empty() {
        return Err("missing QQ Music songmid".into());
    }
    let media_mid = track
        .str_media_mid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let ladder: &[(&str, &str, Quality, &str)] = match preferred_quality {
        Quality::Flac24Bit | Quality::Flac => &[
            ("F000", ".flac", Quality::Flac, "audio/flac"),
            ("M800", ".mp3", Quality::Mp3320k, "audio/mpeg"),
            ("M500", ".mp3", Quality::Mp3128k, "audio/mpeg"),
            ("C400", ".m4a", Quality::Mp3128k, "audio/mp4"),
        ],
        Quality::Mp3320k => &[
            ("M800", ".mp3", Quality::Mp3320k, "audio/mpeg"),
            ("M500", ".mp3", Quality::Mp3128k, "audio/mpeg"),
            ("C400", ".m4a", Quality::Mp3128k, "audio/mp4"),
        ],
        Quality::Mp3128k => &[
            ("M500", ".mp3", Quality::Mp3128k, "audio/mpeg"),
            ("C400", ".m4a", Quality::Mp3128k, "audio/mp4"),
        ],
    };

    let guid = format!("{:010}", rand::random::<u32>() % 1_000_000_000);
    let tme_login_type = if creds.is_wechat { 1 } else { 2 };
    let mut saw_vip_restricted = false;
    let mut last_err = String::new();

    for &(prefix, ext, q, content_type) in ladder {
        let filename = match media_mid {
            Some(mm) => format!("{prefix}{mm}{ext}"),
            None => format!("{prefix}{songmid}{ext}"),
        };
        let mut comm = json!({
            "ct": 11,
            "cv": 14090008,
            "v": 14090008,
            "qq": creds.uin,
            "uin": creds.uin,
            "authst": creds.music_key,
            "tmeAppID": "qqmusic",
            "tmeLoginType": tme_login_type,
            "format": "json",
        });
        if !creds.openid.is_empty() {
            comm["openid"] = json!(creds.openid);
        }
        let body = json!({
            "comm": comm,
            "req_0": {
                "module": "music.vkey.GetVkey",
                "method": "UrlGetVkey",
                "param": {
                    "uin": creds.uin,
                    "filename": [filename],
                    "guid": guid,
                    "songmid": [songmid],
                    "songtype": [0],
                    "ctx": 1,
                }
            }
        });

        let val: Value =
            match signed_musicu_post(client, Some(creds), ANDROID_QQMUSIC_UA, &body).await {
                Ok(v) => v,
                Err(e) => {
                    last_err = format!("QQ Music vkey request failed: {e}");
                    continue;
                }
            };

        let Some(data) = val.pointer("/req_0/data") else {
            last_err = "QQ Music vkey missing data".into();
            continue;
        };
        let Some(entry) = data
            .get("midurlinfo")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
        else {
            last_err = "QQ Music vkey missing midurlinfo".into();
            continue;
        };
        let result_code = entry.get("result").and_then(|v| v.as_i64()).unwrap_or(0);
        let purl = entry
            .get("purl")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if result_code != 0 || purl.is_empty() {
            saw_vip_restricted = true;
            continue;
        }
        if is_qq_trial_vkey_entry(entry, purl, track.duration_secs) {
            saw_vip_restricted = true;
            last_err = "QQ Music returned trial/preview clip".into();
            continue;
        }

        let sip = pick_best_sip(data);
        let full_url = if purl.starts_with("http://") || purl.starts_with("https://") {
            upgrade_https_unless_ip(purl)
        } else {
            format!(
                "{}{}",
                upgrade_https_unless_ip(sip).trim_end_matches('/'),
                if purl.starts_with('/') {
                    purl.to_string()
                } else {
                    format!("/{purl}")
                }
            )
        };

        let mut headers = HashMap::new();
        headers.insert("Referer".into(), "https://y.qq.com/".into());
        headers.insert("User-Agent".into(), ANDROID_QQMUSIC_UA.into());

        return Ok(OfficialAudio {
            url: full_url,
            quality: q,
            content_type: Some(content_type.to_string()),
            headers,
            source_label: "QQ 音乐官方直连".into(),
        });
    }

    if saw_vip_restricted {
        Err("QQ 音乐官方流媒体无可用播放地址（需绿钻 VIP 或切换本地第三方源模式）".into())
    } else if last_err.is_empty() {
        Err("QQ 音乐官方流媒体无可用播放地址".into())
    } else {
        Err(last_err)
    }
}

fn parse_tx_song(item: &Value) -> Option<Track> {
    let songmid = item
        .get("mid")
        .or_else(|| item.get("songmid"))
        .and_then(|v| v.as_str())?
        .trim()
        .to_string();
    if songmid.is_empty() {
        return None;
    }
    let name = item
        .get("name")
        .or_else(|| item.get("title"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if name.is_empty() {
        return None;
    }
    let singer = item
        .get("singer")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|s| s.get("name").and_then(|n| n.as_str()))
                .collect::<Vec<_>>()
                .join("、")
        })
        .unwrap_or_default();
    let album_name = item
        .pointer("/album/name")
        .or_else(|| item.get("albumname"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let album_mid = item
        .pointer("/album/mid")
        .or_else(|| item.get("albummid"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let pic_url = (!album_mid.is_empty())
        .then(|| format!("https://y.gtimg.cn/music/photo_new/T002R500x500M000{album_mid}.jpg"));
    let duration_secs = item.get("interval").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let media_mid = item
        .pointer("/file/media_mid")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| songmid.clone());
    let song_id = item
        .get("id")
        .and_then(|v| v.as_i64())
        .map(|n| n.to_string());

    let mut qualities = Vec::new();
    if let Some(file) = item.get("file") {
        let size_flac = file.get("size_flac").and_then(|v| v.as_u64()).unwrap_or(0);
        let size_320 = file
            .get("size_320mp3")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let size_128 = file
            .get("size_128mp3")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if size_flac > 0 {
            qualities.push(QualityInfo {
                quality: Quality::Flac,
                size: Some(format_size(size_flac)),
                hash: None,
            });
        }
        if size_320 > 0 {
            qualities.push(QualityInfo {
                quality: Quality::Mp3320k,
                size: Some(format_size(size_320)),
                hash: None,
            });
        }
        if size_128 > 0 {
            qualities.push(QualityInfo {
                quality: Quality::Mp3128k,
                size: Some(format_size(size_128)),
                hash: None,
            });
        }
    }
    if qualities.is_empty() {
        qualities.push(QualityInfo {
            quality: Quality::Mp3320k,
            size: None,
            hash: None,
        });
    }

    Some(Track {
        id: format!("tx_{songmid}"),
        source: Platform::Tx,
        songmid,
        name,
        singer,
        album_name,
        album_id: album_mid,
        interval: format_play_time(duration_secs),
        duration_secs,
        pic_url,
        qualities,
        hash: None,
        copyright_id: None,
        str_media_mid: Some(media_mid),
        song_id,
        lrc_url: None,
        local_path: None,
        plugin_id: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash33_matches_qq_formula() {
        assert_eq!(hash33("abc", 5381), 193_485_963);
        assert_eq!(hash33("qrsig_sample", 0) & 0x8000_0000, 0);
    }

    #[test]
    fn parses_qq_cookie_variants() {
        let creds = parse_qq_cookie("uin=o123456789; qm_keyst=Q_H_L_5abc123").unwrap();
        assert_eq!(creds.uin, "123456789");
        assert_eq!(creds.music_key, "Q_H_L_5abc123");
        assert!(!creds.is_wechat);
        assert!(parse_qq_cookie("foo=bar").is_err());

        // Leading 'o' and leading zeros stripped, preserving "0" only when all zeros
        assert_eq!(normalize_uin("o000123456"), "123456");
        assert_eq!(normalize_uin("0000"), "0");
        assert_eq!(normalize_uin("o000"), "0");
        let zero_padded = parse_qq_cookie("uin=o000987654; qm_keyst=Q_H_L_5abc").unwrap();
        assert_eq!(zero_padded.uin, "987654");

        // Reads openid & encryptUin from extra_json and marks WeChat login
        let extra = r#"{"channel":"wx_qr","openid":"wx_open_1","encryptUin":"enc_u_9"}"#;
        let wx =
            parse_qq_cookie_with_extra("uin=o00112233; qm_keyst=W_X_token", Some(extra)).unwrap();
        assert!(wx.is_wechat);
        assert_eq!(wx.uin, "112233");
        assert_eq!(wx.openid, "wx_open_1");
        assert_eq!(wx.encrypt_uin, "enc_u_9");
        assert!(wx.raw_cookie.contains("openid=wx_open_1"));
        assert!(wx.raw_cookie.contains("wxopenid=wx_open_1"));
        assert!(wx.raw_cookie.contains("wxuin=112233"));
        assert!(wx.raw_cookie.contains("encryptUin=enc_u_9"));
    }

    #[test]
    fn builds_wechat_authorized_cookie_with_extra_fields() {
        let data = json!({
            "str_musicid": "o0001152921504",
            "musickey": "W_X_secret_key",
            "openid": "oOpen123",
            "unionid": "uUnion456",
            "encryptUin": "oK-z7e-k",
            "expired_at": 1_800_000_000
        });
        let QqQrPoll::Authorized {
            cookie,
            extra_json,
            uin,
        } = build_authorized_from_login_data(&data, "wx_qr").unwrap()
        else {
            panic!("expected authorized");
        };
        assert_eq!(uin, "1152921504");
        assert!(cookie.contains("login_type=2"));
        assert!(cookie.contains("openid=oOpen123"));
        assert!(cookie.contains("wxopenid=oOpen123"));
        assert!(cookie.contains("unionid=uUnion456"));
        assert!(cookie.contains("encryptUin=oK-z7e-k"));
        assert!(cookie.contains("wxuin=1152921504"));
        assert!(extra_json.contains("oOpen123"));
    }

    #[test]
    fn keeps_liked_songs_and_subscribed_playlists() {
        let musicu_val = json!({
            "code": 0,
            "req_0": {
                "code": 0,
                "data": {
                    "v_playlist": [
                        { "dirId": 201, "tid": 0, "dirName": "我喜欢", "songNum": 42 },
                        { "dirId": 1, "tid": 998877, "dirName": "自建歌单", "songNum": 12 }
                    ]
                }
            }
        });
        let fav_val = json!({
            "code": 0,
            "data": {
                "cdlist": [
                    { "dissid": 556677, "dissname": "收藏歌单A", "songnum": 30, "nickname": "DJ" }
                ]
            }
        });
        let playlists =
            parse_user_playlists_from_responses(&musicu_val, None, Some(&fav_val)).unwrap();
        assert_eq!(playlists.len(), 3);
        assert_eq!(playlists[0].id, "dir:201");
        assert_eq!(playlists[0].title, "我喜欢");
        assert_eq!(playlists[1].id, "998877");
        assert_eq!(playlists[2].id, "556677");
        assert!(playlists[2].subtitle.contains("DJ"));
    }

    #[test]
    fn preserves_http_for_raw_ip_sip_and_detects_trial_urls() {
        assert_eq!(
            upgrade_https_unless_ip("http://183.60.15.10/amobile.music.tc.qq.com/"),
            "http://183.60.15.10/amobile.music.tc.qq.com/"
        );
        assert_eq!(
            upgrade_https_unless_ip("http://isure.stream.qqmusic.qq.com/"),
            "https://isure.stream.qqmusic.qq.com/"
        );
        assert!(is_qq_trial_vkey_entry(
            &json!({ "filename": "RS02001abc.mp3", "result": 0 }),
            "RS02001abc.mp3?vkey=1",
            240.0
        ));
        assert!(is_qq_trial_vkey_entry(
            &json!({ "ifpreview": 1, "result": 0 }),
            "C400001abc.m4a?vkey=1",
            240.0
        ));
        assert!(!is_qq_trial_vkey_entry(
            &json!({ "filename": "C400001abc.m4a", "result": 0 }),
            "C400001abc.m4a?vkey=1",
            240.0
        ));
    }
}

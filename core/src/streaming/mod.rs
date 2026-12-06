pub mod netease;
pub mod qqmusic;
pub mod qr;
pub mod youtube;

use crate::models::{
    now_millis, CollectionDetail, CollectionSummary, DiscoverFeed, GoogleLoginPollResult,
    GoogleLoginSession, LyricBundle, Platform, QrLoginSession, QrPollResult, Quality, ServerEvent,
    StreamingAccountStatus, StreamingLibraryOverview, StreamingPlatform, Track,
};
use crate::platforms;
use crate::security::constant_time_eq;
use crate::storage::{Storage, StoredStreamingAccount};
use crate::sync_util::MutexExt;
use reqwest::Client;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use tokio::sync::broadcast;

const QR_SESSION_TTL_MS: i64 = 5 * 60 * 1000;
const GOOGLE_SESSION_TTL_MS: i64 = 10 * 60 * 1000;
const MAX_QR_SESSIONS: usize = 20;

#[derive(Debug, Clone)]
pub struct OfficialAudio {
    pub url: String,
    pub quality: Quality,
    pub content_type: Option<String>,
    pub headers: HashMap<String, String>,
    pub source_label: String,
}

#[derive(Clone)]
enum QrBackendState {
    Netease { unikey: String },
    Qq { qrsig: String },
    WeChat { wx_uuid: String, scanned: bool },
}

impl std::fmt::Debug for QrBackendState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Netease { .. } => write!(f, "Netease {{ unikey: [REDACTED] }}"),
            Self::Qq { .. } => write!(f, "Qq {{ qrsig: [REDACTED] }}"),
            Self::WeChat { scanned, .. } => f
                .debug_struct("WeChat")
                .field("wx_uuid", &"[REDACTED]")
                .field("scanned", scanned)
                .finish(),
        }
    }
}

#[derive(Clone)]
struct ActiveQrSession {
    state: QrBackendState,
    expires_at: i64,
    poll_lock: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Clone)]
struct ActiveGoogleSession {
    status: String,
    message: String,
    account: Option<StreamingAccountStatus>,
    expires_at: i64,
}

pub struct StreamingManager {
    client: Client,
    loopback_client: Client,
    storage: Arc<Storage>,
    events: broadcast::Sender<ServerEvent>,
    qr_sessions: Mutex<HashMap<String, ActiveQrSession>>,
    google_sessions: Mutex<HashMap<String, ActiveGoogleSession>>,
    local_base_url: OnceLock<String>,
    desktop_bridge_url: Option<String>,
    desktop_bridge_token: Option<String>,
    anon_ytm_visitor: tokio::sync::RwLock<Option<String>>,
}

fn read_loopback_bridge_config() -> (Option<String>, Option<String>) {
    let url = std::env::var("ONEMUSIC_DESKTOP_BRIDGE_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| {
            reqwest::Url::parse(s)
                .ok()
                .map(|u| u.scheme() == "http" && u.host_str() == Some("127.0.0.1"))
                .unwrap_or(false)
        });
    let token = std::env::var("ONEMUSIC_DESKTOP_BRIDGE_TOKEN")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 16);
    match (url, token) {
        (Some(u), Some(t)) => (Some(u), Some(t)),
        _ => (None, None),
    }
}

impl StreamingManager {
    pub fn new(
        client: Client,
        storage: Arc<Storage>,
        events: broadcast::Sender<ServerEvent>,
    ) -> Arc<Self> {
        let (desktop_bridge_url, desktop_bridge_token) = read_loopback_bridge_config();
        let loopback_client = Client::builder()
            .no_proxy()
            .connect_timeout(Duration::from_secs(2))
            .timeout(Duration::from_secs(5))
            .build()
            .unwrap_or_else(|_| client.clone());
        Arc::new(Self {
            client,
            loopback_client,
            storage,
            events,
            qr_sessions: Mutex::new(HashMap::new()),
            google_sessions: Mutex::new(HashMap::new()),
            local_base_url: OnceLock::new(),
            desktop_bridge_url,
            desktop_bridge_token,
            anon_ytm_visitor: tokio::sync::RwLock::new(None),
        })
    }

    pub fn set_local_base_url(&self, base_url: String) {
        let _ = self.local_base_url.set(base_url);
    }

    pub fn verify_bridge_token(&self, candidate: &str) -> bool {
        let Some(expected) = self.desktop_bridge_token.as_deref() else {
            return false;
        };
        constant_time_eq(candidate.as_bytes(), expected.as_bytes())
    }

    async fn get_or_fetch_anon_ytm_visitor(&self) -> Option<String> {
        if let Some(cached) = self.anon_ytm_visitor.read().await.clone() {
            if !cached.is_empty() {
                return Some(cached);
            }
        }
        let fetched = youtube::fetch_visitor_data(&self.client, None).await;
        if !fetched.is_empty() {
            *self.anon_ytm_visitor.write().await = Some(fetched.clone());
            Some(fetched)
        } else {
            None
        }
    }

    pub fn list_account_statuses(&self) -> Vec<StreamingAccountStatus> {
        let stored: HashMap<StreamingPlatform, StoredStreamingAccount> = self
            .storage
            .list_streaming_accounts()
            .into_iter()
            .map(|a| (a.platform, a))
            .collect();
        StreamingPlatform::ALL
            .iter()
            .map(|&p| {
                stored
                    .get(&p)
                    .map(StoredStreamingAccount::to_status)
                    .unwrap_or_else(|| StreamingAccountStatus::logged_out(p))
            })
            .collect()
    }

    pub fn has_logged_in_account(&self, platform: StreamingPlatform) -> bool {
        self.storage
            .get_streaming_account(platform)
            .map(|a| !a.cookie.trim().is_empty())
            .unwrap_or(false)
    }

    fn prune_qr_sessions(map: &mut HashMap<String, ActiveQrSession>) {
        let now = now_millis();
        map.retain(|_, v| v.expires_at > now);
        while map.len() >= MAX_QR_SESSIONS {
            if let Some(oldest_key) = map
                .iter()
                .min_by_key(|(_, v)| v.expires_at)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest_key);
            } else {
                break;
            }
        }
    }

    pub async fn start_qr_login(
        &self,
        platform: StreamingPlatform,
        channel: Option<&str>,
    ) -> Result<QrLoginSession, String> {
        let session_id = uuid::Uuid::new_v4().to_string();
        let expires_at = now_millis() + QR_SESSION_TTL_MS;

        let (resolved_channel, qr_image_data_url, qr_url, state) = match platform {
            StreamingPlatform::Wy => {
                let (unikey, url, img) = netease::start_qr_login(&self.client).await?;
                (
                    "netease_qr".to_string(),
                    img,
                    Some(url),
                    QrBackendState::Netease { unikey },
                )
            }
            StreamingPlatform::Tx => {
                let ch = channel.unwrap_or("qq").trim().to_ascii_lowercase();
                if ch == "wechat" || ch == "wx" {
                    let (img, wx_uuid) = qqmusic::start_wx_qr(&self.client).await?;
                    (
                        "wechat".to_string(),
                        img,
                        None,
                        QrBackendState::WeChat {
                            wx_uuid,
                            scanned: false,
                        },
                    )
                } else {
                    let (img, qrsig) = qqmusic::start_qq_qr().await?;
                    ("qq".to_string(), img, None, QrBackendState::Qq { qrsig })
                }
            }
            StreamingPlatform::Ytm => {
                return Err(
                    "YouTube Music 请使用浏览器 Cookie 登录 / YouTube Music requires browser Cookie login"
                        .into(),
                );
            }
        };

        {
            let mut guard = self.qr_sessions.lock_or_recover();
            Self::prune_qr_sessions(&mut guard);
            guard.insert(
                session_id.clone(),
                ActiveQrSession {
                    state,
                    expires_at,
                    poll_lock: Arc::new(tokio::sync::Mutex::new(())),
                },
            );
        }

        Ok(QrLoginSession {
            session_id,
            platform,
            channel: resolved_channel,
            qr_image_data_url,
            qr_url,
            expires_at,
        })
    }

    pub async fn poll_qr_login(&self, session_id: &str) -> Result<QrPollResult, String> {
        let poll_lock = {
            let mut guard = self.qr_sessions.lock_or_recover();
            Self::prune_qr_sessions(&mut guard);
            guard.get(session_id).map(|s| s.poll_lock.clone())
        };
        let Some(poll_lock) = poll_lock else {
            return Ok(QrPollResult {
                status: "expired".into(),
                message: "二维码已过期，请刷新重试".into(),
                account: None,
            });
        };

        // Serialize concurrent polls for the same QR session so single-use OAuth codes cannot race
        let Ok(_poll_guard) = poll_lock.try_lock() else {
            return Ok(QrPollResult {
                status: "waiting".into(),
                message: "等待扫码确认…".into(),
                account: None,
            });
        };

        let session = {
            let mut guard = self.qr_sessions.lock_or_recover();
            Self::prune_qr_sessions(&mut guard);
            guard.get(session_id).cloned()
        };
        let Some(session) = session else {
            return Ok(QrPollResult {
                status: "expired".into(),
                message: "二维码已过期，请刷新重试".into(),
                account: None,
            });
        };

        match session.state {
            QrBackendState::Netease { unikey } => {
                match netease::poll_qr_login(&self.client, &unikey).await? {
                    netease::NeteaseQrPoll::Waiting => Ok(QrPollResult {
                        status: "waiting".into(),
                        message: "请使用网易云音乐 App 扫码".into(),
                        account: None,
                    }),
                    netease::NeteaseQrPoll::Scanned => Ok(QrPollResult {
                        status: "scanned".into(),
                        message: "已扫码，请在手机上确认登录".into(),
                        account: None,
                    }),
                    netease::NeteaseQrPoll::Expired => {
                        self.qr_sessions.lock_or_recover().remove(session_id);
                        Ok(QrPollResult {
                            status: "expired".into(),
                            message: "二维码已过期".into(),
                            account: None,
                        })
                    }
                    netease::NeteaseQrPoll::Rejected(msg) => {
                        self.qr_sessions.lock_or_recover().remove(session_id);
                        Ok(QrPollResult {
                            status: "rejected".into(),
                            message: msg,
                            account: None,
                        })
                    }
                    netease::NeteaseQrPoll::Authorized { cookie } => {
                        self.qr_sessions.lock_or_recover().remove(session_id);
                        let account = self.finish_netease_login(&cookie, "qr").await?;
                        Ok(QrPollResult {
                            status: "authorized".into(),
                            message: "网易云音乐登录成功".into(),
                            account: Some(account),
                        })
                    }
                }
            }
            QrBackendState::Qq { qrsig } => match qqmusic::poll_qq_qr(&qrsig).await? {
                qqmusic::QqQrPoll::Waiting => Ok(QrPollResult {
                    status: "waiting".into(),
                    message: "请使用手机 QQ 扫码".into(),
                    account: None,
                }),
                qqmusic::QqQrPoll::Scanned => Ok(QrPollResult {
                    status: "scanned".into(),
                    message: "已扫码，请在 QQ 中确认授权".into(),
                    account: None,
                }),
                qqmusic::QqQrPoll::Expired => {
                    self.qr_sessions.lock_or_recover().remove(session_id);
                    Ok(QrPollResult {
                        status: "expired".into(),
                        message: "二维码已过期".into(),
                        account: None,
                    })
                }
                qqmusic::QqQrPoll::Rejected(msg) => {
                    self.qr_sessions.lock_or_recover().remove(session_id);
                    Ok(QrPollResult {
                        status: "rejected".into(),
                        message: msg,
                        account: None,
                    })
                }
                qqmusic::QqQrPoll::Authorized {
                    cookie, extra_json, ..
                } => {
                    self.qr_sessions.lock_or_recover().remove(session_id);
                    let account = self.finish_qq_login(&cookie, &extra_json, "qq_qr").await?;
                    Ok(QrPollResult {
                        status: "authorized".into(),
                        message: "QQ 音乐登录成功".into(),
                        account: Some(account),
                    })
                }
            },
            QrBackendState::WeChat { wx_uuid, scanned } => {
                match qqmusic::poll_wx_qr(&self.client, &wx_uuid, scanned).await? {
                    qqmusic::QqQrPoll::Waiting => Ok(QrPollResult {
                        status: "waiting".into(),
                        message: "请使用微信扫码".into(),
                        account: None,
                    }),
                    qqmusic::QqQrPoll::Scanned => {
                        if let Some(s) = self.qr_sessions.lock_or_recover().get_mut(session_id) {
                            s.state = QrBackendState::WeChat {
                                wx_uuid,
                                scanned: true,
                            };
                        }
                        Ok(QrPollResult {
                            status: "scanned".into(),
                            message: "已扫码，请在微信中确认授权".into(),
                            account: None,
                        })
                    }
                    qqmusic::QqQrPoll::Expired => {
                        self.qr_sessions.lock_or_recover().remove(session_id);
                        Ok(QrPollResult {
                            status: "expired".into(),
                            message: "微信二维码已过期".into(),
                            account: None,
                        })
                    }
                    qqmusic::QqQrPoll::Rejected(msg) => {
                        self.qr_sessions.lock_or_recover().remove(session_id);
                        Ok(QrPollResult {
                            status: "rejected".into(),
                            message: msg,
                            account: None,
                        })
                    }
                    qqmusic::QqQrPoll::Authorized {
                        cookie, extra_json, ..
                    } => {
                        self.qr_sessions.lock_or_recover().remove(session_id);
                        let account = self
                            .finish_qq_login(&cookie, &extra_json, "wechat_qr")
                            .await?;
                        Ok(QrPollResult {
                            status: "authorized".into(),
                            message: "QQ 音乐（微信）登录成功".into(),
                            account: Some(account),
                        })
                    }
                }
            }
        }
    }

    pub async fn start_google_login(
        &self,
        platform: StreamingPlatform,
    ) -> Result<GoogleLoginSession, String> {
        if platform != StreamingPlatform::Ytm {
            return Err("仅 YouTube Music 支持 Google 窗口登录".into());
        }
        let (Some(bridge_url), Some(bridge_token)) = (
            self.desktop_bridge_url.as_deref(),
            self.desktop_bridge_token.as_deref(),
        ) else {
            return Err(
                "请在 1Music 桌面应用内使用 Google 账号登录 / Please sign in with Google inside the 1Music desktop app"
                    .into(),
            );
        };
        let Some(local_base) = self.local_base_url.get() else {
            return Err("1music-core 本地地址未就绪 / Local server URL not ready".into());
        };

        let mut id_bytes = [0u8; 16];
        let _ = getrandom::getrandom(&mut id_bytes);
        let session_id = hex::encode(id_bytes);
        let now = now_millis();
        let expires_at = now + GOOGLE_SESSION_TTL_MS;

        {
            let mut guard = self.google_sessions.lock_or_recover();
            guard.retain(|_, s| s.expires_at > now);
            while guard.len() >= MAX_QR_SESSIONS {
                if let Some(oldest) = guard
                    .iter()
                    .min_by_key(|(_, s)| s.expires_at)
                    .map(|(k, _)| k.clone())
                {
                    guard.remove(&oldest);
                } else {
                    break;
                }
            }
            guard.insert(
                session_id.clone(),
                ActiveGoogleSession {
                    status: "pending".into(),
                    message: "请在弹出的 Google 登录窗口中完成登录…".into(),
                    account: None,
                    expires_at,
                },
            );
        }

        let callback_url = format!("{local_base}/api/streaming/oauth/complete");
        let resp = self
            .loopback_client
            .post(format!("{bridge_url}/open-google-login"))
            .header("X-Bridge-Token", bridge_token)
            .header("X-Session-Id", &session_id)
            .header("X-Callback-Url", &callback_url)
            .send()
            .await
            .map_err(|e| {
                self.google_sessions.lock_or_recover().remove(&session_id);
                format!("无法唤起 Google 登录窗口: {}", e.without_url())
            })?;

        if !resp.status().is_success() {
            self.google_sessions.lock_or_recover().remove(&session_id);
            return Err(format!(
                "唤起 Google 登录窗口失败 (HTTP {})",
                resp.status().as_u16()
            ));
        }

        Ok(GoogleLoginSession {
            session_id,
            platform,
            message: "请在弹出的 Google 登录窗口中完成登录…".into(),
            expires_at,
        })
    }

    pub fn poll_google_login(&self, session_id: &str) -> GoogleLoginPollResult {
        let now = now_millis();
        let mut guard = self.google_sessions.lock_or_recover();
        let Some(session) = guard.get(session_id).cloned() else {
            return GoogleLoginPollResult {
                status: "expired".into(),
                message: "登录会话已过期，请重新点击登录".into(),
                account: None,
            };
        };
        if session.expires_at <= now && session.status == "pending" {
            guard.remove(session_id);
            return GoogleLoginPollResult {
                status: "expired".into(),
                message: "登录会话已超时，请重新点击登录".into(),
                account: None,
            };
        }
        if session.status != "pending" {
            guard.remove(session_id);
        }
        GoogleLoginPollResult {
            status: session.status,
            message: session.message,
            account: session.account,
        }
    }

    pub async fn complete_google_login(
        &self,
        session_id: &str,
        status: &str,
        raw_cookie: &str,
    ) -> Result<(), String> {
        let exists = {
            let guard = self.google_sessions.lock_or_recover();
            guard
                .get(session_id)
                .map(|s| s.expires_at > now_millis())
                .unwrap_or(false)
        };
        if !exists {
            return Err("unknown or expired session".into());
        }

        match status {
            "cancelled" => {
                if let Some(s) = self.google_sessions.lock_or_recover().get_mut(session_id) {
                    if s.status == "pending" {
                        s.status = "cancelled".into();
                        s.message = "已取消 Google 登录".into();
                    }
                }
                Ok(())
            }
            "ok" => match self.finish_ytm_login(raw_cookie).await {
                Ok(account) => {
                    if let Some(s) = self.google_sessions.lock_or_recover().get_mut(session_id) {
                        s.status = "authorized".into();
                        s.message = "YouTube Music 登录成功".into();
                        s.account = Some(account);
                    }
                    Ok(())
                }
                Err(err) => {
                    if let Some(s) = self.google_sessions.lock_or_recover().get_mut(session_id) {
                        s.status = "failed".into();
                        s.message = err.clone();
                    }
                    Err(err)
                }
            },
            _ => {
                if let Some(s) = self.google_sessions.lock_or_recover().get_mut(session_id) {
                    s.status = "failed".into();
                    s.message = "Google 登录未能完成，请重试".into();
                }
                Ok(())
            }
        }
    }

    async fn finish_ytm_login(&self, cookie: &str) -> Result<StreamingAccountStatus, String> {
        let mut creds = youtube::parse_credentials(cookie, None, None)?;
        if creds.visitor_data.is_empty() {
            creds.visitor_data =
                youtube::fetch_visitor_data(&self.client, Some(&creds.cookie)).await;
        }
        let profile = youtube::fetch_profile(&self.client, &creds).await?;
        let extra_json = json!({
            "visitorData": creds.visitor_data,
            "dataSyncId": creds.data_sync_id,
        })
        .to_string();
        let stored = StoredStreamingAccount {
            platform: StreamingPlatform::Ytm,
            cookie: creds.cookie,
            user_id: profile.user_id,
            nickname: profile.nickname,
            avatar_url: profile.avatar_url,
            extra_json,
            extra_label: profile.extra_label,
            login_method: "google_web".into(),
            updated_at: now_millis(),
        };
        self.storage
            .upsert_streaming_account(&stored)
            .map_err(|e| e.to_string())?;
        let _ = self.events.send(ServerEvent::AccountsUpdated);
        Ok(stored.to_status())
    }

    async fn finish_netease_login(
        &self,
        cookie: &str,
        method: &str,
    ) -> Result<StreamingAccountStatus, String> {
        let profile = netease::fetch_profile(&self.client, cookie).await?;
        let stored = StoredStreamingAccount {
            platform: StreamingPlatform::Wy,
            cookie: cookie.to_string(),
            user_id: profile.user_id,
            nickname: profile.nickname,
            avatar_url: profile.avatar_url,
            extra_json: "{}".into(),
            extra_label: profile.vip_label,
            login_method: method.to_string(),
            updated_at: now_millis(),
        };
        self.storage
            .upsert_streaming_account(&stored)
            .map_err(|e| e.to_string())?;
        let _ = self.events.send(ServerEvent::AccountsUpdated);
        Ok(stored.to_status())
    }

    async fn finish_qq_login(
        &self,
        cookie: &str,
        extra_json: &str,
        method: &str,
    ) -> Result<StreamingAccountStatus, String> {
        let creds = qqmusic::parse_qq_cookie(cookie)?;
        let profile = match qqmusic::fetch_profile(&self.client, &creds).await {
            Ok(p) => p,
            Err(err) => {
                // QR exchange yields freshly minted keys even if profile endpoint rate-limits;
                // Cookie login strictly validates profile so invalid cookies fail fast.
                if method == "cookie" {
                    return Err(err);
                }
                qqmusic::QqProfile {
                    user_id: creds.uin.clone(),
                    nickname: format!("QQ用户 {}", creds.uin),
                    avatar_url: None,
                    extra_label: format!("UIN {}", creds.uin),
                }
            }
        };
        let stored = StoredStreamingAccount {
            platform: StreamingPlatform::Tx,
            cookie: creds.raw_cookie,
            user_id: profile.user_id,
            nickname: profile.nickname,
            avatar_url: profile.avatar_url,
            extra_json: extra_json.to_string(),
            extra_label: profile.extra_label,
            login_method: method.to_string(),
            updated_at: now_millis(),
        };
        self.storage
            .upsert_streaming_account(&stored)
            .map_err(|e| e.to_string())?;
        let _ = self.events.send(ServerEvent::AccountsUpdated);
        Ok(stored.to_status())
    }

    pub fn logout(
        &self,
        platform: StreamingPlatform,
    ) -> Result<Vec<StreamingAccountStatus>, String> {
        self.storage
            .delete_streaming_account(platform)
            .map_err(|e| e.to_string())?;
        let _ = self.events.send(ServerEvent::AccountsUpdated);
        Ok(self.list_account_statuses())
    }

    fn load_qq_creds(&self) -> Option<qqmusic::QqCredentials> {
        let acc = self.storage.get_streaming_account(StreamingPlatform::Tx)?;
        qqmusic::parse_qq_cookie(&acc.cookie).ok()
    }

    fn load_ytm_creds(&self) -> Option<youtube::YtmCredentials> {
        let acc = self.storage.get_streaming_account(StreamingPlatform::Ytm)?;
        let extra: serde_json::Value =
            serde_json::from_str(&acc.extra_json).unwrap_or_else(|_| json!({}));
        let visitor = extra.get("visitorData").and_then(|v| v.as_str());
        let sync_id = extra.get("dataSyncId").and_then(|v| v.as_str());
        youtube::parse_credentials(&acc.cookie, visitor, sync_id).ok()
    }

    pub async fn library_overview(&self) -> StreamingLibraryOverview {
        let accounts = self.list_account_statuses();
        let wy_acc = self.storage.get_streaming_account(StreamingPlatform::Wy);
        let tx_creds = self.load_qq_creds();
        let ytm_creds = self.load_ytm_creds();

        let (wy_pl, wy_daily, tx_pl, ytm_pl) = tokio::join!(
            async {
                if let Some(ref acc) = wy_acc {
                    tokio::time::timeout(
                        Duration::from_secs(7),
                        netease::fetch_user_playlists(&self.client, &acc.cookie, &acc.user_id),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            async {
                if let Some(ref acc) = wy_acc {
                    tokio::time::timeout(
                        Duration::from_secs(7),
                        netease::fetch_daily_recommend(&self.client, &acc.cookie),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            async {
                if let Some(ref creds) = tx_creds {
                    tokio::time::timeout(
                        Duration::from_secs(7),
                        qqmusic::fetch_user_playlists(&self.client, creds),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            async {
                if let Some(ref creds) = ytm_creds {
                    tokio::time::timeout(
                        Duration::from_secs(7),
                        youtube::fetch_user_playlists(&self.client, creds),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
        );

        let mut playlists = Vec::new();
        playlists.extend(wy_pl);
        playlists.extend(tx_pl);
        playlists.extend(ytm_pl);

        StreamingLibraryOverview {
            accounts,
            playlists,
            daily_songs: wy_daily,
        }
    }

    pub async fn discover_feed(
        &self,
        platform_filter: Option<StreamingPlatform>,
        plugin_collections: Vec<CollectionSummary>,
    ) -> DiscoverFeed {
        let tx_creds = self.load_qq_creds();
        let ytm_creds = self.load_ytm_creds();

        let want_wy = platform_filter.is_none() || platform_filter == Some(StreamingPlatform::Wy);
        let want_tx = platform_filter.is_none() || platform_filter == Some(StreamingPlatform::Tx);
        let want_ytm = platform_filter.is_none() || platform_filter == Some(StreamingPlatform::Ytm);

        let (wy_pl, wy_rk, tx_pl, tx_rk, ytm_pl, ytm_rk) = tokio::join!(
            async {
                if want_wy {
                    platforms::discover::fetch_wy_hot_playlists(&self.client).await
                } else {
                    Vec::new()
                }
            },
            async {
                if want_wy {
                    platforms::discover::fetch_wy_rankings(&self.client).await
                } else {
                    Vec::new()
                }
            },
            async {
                if want_tx {
                    tokio::time::timeout(
                        Duration::from_secs(6),
                        qqmusic::fetch_recommend_playlists(&self.client, tx_creds.as_ref()),
                    )
                    .await
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            async {
                if want_tx {
                    tokio::time::timeout(
                        Duration::from_secs(6),
                        qqmusic::fetch_rankings(&self.client, tx_creds.as_ref()),
                    )
                    .await
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            async {
                if want_ytm {
                    tokio::time::timeout(
                        Duration::from_secs(6),
                        youtube::fetch_home_playlists(&self.client, ytm_creds.as_ref()),
                    )
                    .await
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            async {
                if want_ytm {
                    tokio::time::timeout(
                        Duration::from_secs(6),
                        youtube::fetch_charts(&self.client, ytm_creds.as_ref()),
                    )
                    .await
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
        );

        let playlists = interleave_collections(vec![wy_pl, tx_pl, ytm_pl]);
        let rankings = interleave_collections(vec![wy_rk, tx_rk, ytm_rk]);
        let featured = playlists.iter().take(4).cloned().collect();

        DiscoverFeed {
            featured,
            playlists,
            rankings,
            plugin_collections,
        }
    }

    pub async fn rankings(
        &self,
        platform_filter: Option<StreamingPlatform>,
        plugin_collections: Vec<CollectionSummary>,
    ) -> Vec<CollectionSummary> {
        let tx_creds = self.load_qq_creds();
        let ytm_creds = self.load_ytm_creds();

        let want_wy = platform_filter.is_none() || platform_filter == Some(StreamingPlatform::Wy);
        let want_tx = platform_filter.is_none() || platform_filter == Some(StreamingPlatform::Tx);
        let want_ytm = platform_filter.is_none() || platform_filter == Some(StreamingPlatform::Ytm);

        let (wy_rk, tx_rk, ytm_rk) = tokio::join!(
            async {
                if want_wy {
                    platforms::discover::fetch_wy_rankings(&self.client).await
                } else {
                    Vec::new()
                }
            },
            async {
                if want_tx {
                    tokio::time::timeout(
                        Duration::from_secs(6),
                        qqmusic::fetch_rankings(&self.client, tx_creds.as_ref()),
                    )
                    .await
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
            async {
                if want_ytm {
                    tokio::time::timeout(
                        Duration::from_secs(6),
                        youtube::fetch_charts(&self.client, ytm_creds.as_ref()),
                    )
                    .await
                    .unwrap_or_default()
                } else {
                    Vec::new()
                }
            },
        );

        let mut rankings = interleave_collections(vec![wy_rk, tx_rk, ytm_rk]);
        if platform_filter.is_none() {
            for c in plugin_collections {
                if c.kind == "ranking" {
                    rankings.push(c);
                }
            }
        }
        rankings
    }

    pub async fn collection_detail(
        &self,
        source: &str,
        kind: &str,
        id: &str,
    ) -> Result<CollectionDetail, String> {
        match StreamingPlatform::parse(source) {
            Some(StreamingPlatform::Wy) => {
                let cookie = self
                    .storage
                    .get_streaming_account(StreamingPlatform::Wy)
                    .map(|a| a.cookie);
                match netease::fetch_playlist_detail(&self.client, cookie.as_deref(), id, kind)
                    .await
                {
                    Ok(detail) => Ok(detail),
                    Err(_) => {
                        platforms::discover::fetch_wy_playlist_detail(&self.client, id, kind).await
                    }
                }
            }
            Some(StreamingPlatform::Tx) => {
                let creds = self.load_qq_creds();
                qqmusic::fetch_collection_detail(&self.client, creds.as_ref(), kind, id).await
            }
            Some(StreamingPlatform::Ytm) => {
                let creds = self.load_ytm_creds();
                youtube::fetch_playlist_detail(&self.client, creds.as_ref(), id, kind).await
            }
            None => Err(format!("unsupported streaming collection source: {source}")),
        }
    }

    pub async fn search(
        &self,
        query: &str,
        platform_filter: Option<StreamingPlatform>,
        page: u32,
        limit: u32,
    ) -> Vec<Track> {
        let ytm_creds = self.load_ytm_creds();
        let per_limit = limit.clamp(8, 25);

        if let Some(p) = platform_filter {
            return match p {
                StreamingPlatform::Wy => {
                    platforms::search_platform(&self.client, Platform::Wy, query, page, per_limit)
                        .await
                }
                StreamingPlatform::Tx => {
                    platforms::search_platform(&self.client, Platform::Tx, query, page, per_limit)
                        .await
                }
                StreamingPlatform::Ytm => {
                    if page > 1 {
                        return Vec::new();
                    }
                    tokio::time::timeout(
                        Duration::from_secs(6),
                        youtube::search_songs(&self.client, ytm_creds.as_ref(), query, per_limit),
                    )
                    .await
                    .ok()
                    .and_then(|r| r.ok())
                    .unwrap_or_default()
                }
            };
        }

        let (wy, tx, ytm) = tokio::join!(
            platforms::search_platform(&self.client, Platform::Wy, query, page, per_limit),
            platforms::search_platform(&self.client, Platform::Tx, query, page, per_limit),
            async {
                if page > 1 {
                    return Vec::new();
                }
                tokio::time::timeout(
                    Duration::from_secs(6),
                    youtube::search_songs(&self.client, ytm_creds.as_ref(), query, per_limit),
                )
                .await
                .ok()
                .and_then(|r| r.ok())
                .unwrap_or_default()
            }
        );

        let buckets = [wy, tx, ytm];
        let mut merged = Vec::new();
        let mut seen = HashSet::new();
        let max_len = buckets.iter().map(|b| b.len()).max().unwrap_or(0);
        for i in 0..max_len {
            for b in &buckets {
                if let Some(t) = b.get(i) {
                    if seen.insert(t.id.clone()) {
                        merged.push(t.clone());
                    }
                }
            }
        }
        merged
    }

    pub async fn resolve_official_playback(
        &self,
        track: &Track,
        quality: Quality,
    ) -> Result<OfficialAudio, String> {
        match track.source {
            Platform::Wy => {
                let acc = self
                    .storage
                    .get_streaming_account(StreamingPlatform::Wy)
                    .filter(|a| !a.cookie.trim().is_empty())
                    .ok_or_else(|| {
                        "请先在流媒体模式登录网易云音乐账号 / Please sign in to NetEase Cloud Music first"
                            .to_string()
                    })?;
                netease::resolve_official_playback(&self.client, &acc.cookie, track, quality).await
            }
            Platform::Tx => {
                let creds = self.load_qq_creds().ok_or_else(|| {
                    "请先在流媒体模式登录 QQ 音乐账号 / Please sign in to QQ Music first"
                        .to_string()
                })?;
                qqmusic::resolve_official_playback(&self.client, &creds, track, quality).await
            }
            Platform::Ytm => {
                let creds = self.load_ytm_creds();
                let anon_visitor = if creds.is_none() {
                    self.get_or_fetch_anon_ytm_visitor().await
                } else {
                    None
                };
                youtube::resolve_official_playback(
                    &self.client,
                    creds.as_ref(),
                    anon_visitor.as_deref(),
                    track,
                    quality,
                )
                .await
            }
            _ => Err("该曲目不属于流媒体官方平台（网易云 / QQ 音乐 / YouTube Music）".into()),
        }
    }

    pub async fn fetch_official_lyrics(&self, track: &Track) -> LyricBundle {
        match track.source {
            Platform::Wy => {
                let cookie = self
                    .storage
                    .get_streaming_account(StreamingPlatform::Wy)
                    .map(|a| a.cookie);
                let song_id = track.song_id.as_deref().unwrap_or(&track.songmid);
                netease::fetch_official_lyrics(&self.client, cookie.as_deref(), song_id).await
            }
            _ => platforms::fetch_lyric(&self.client, track).await,
        }
    }
}

fn interleave_collections(buckets: Vec<Vec<CollectionSummary>>) -> Vec<CollectionSummary> {
    let mut merged = Vec::new();
    let mut seen = HashSet::new();
    let max_len = buckets.iter().map(|b| b.len()).max().unwrap_or(0);
    for i in 0..max_len {
        for b in &buckets {
            if let Some(item) = b.get(i) {
                let key = format!("{}:{}:{}", item.source, item.kind, item.id);
                if seen.insert(key) {
                    merged.push(item.clone());
                }
            }
        }
    }
    merged
}

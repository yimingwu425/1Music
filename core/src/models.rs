use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Kw,
    Kg,
    Tx,
    Wy,
    Mg,
    Ytm,
    Local,
    Plugin,
}

impl Platform {
    /// Built-in online search platforms used by third-party LX scripts and cross-platform failover.
    pub const ALL: [Platform; 5] = [
        Platform::Kw,
        Platform::Kg,
        Platform::Tx,
        Platform::Wy,
        Platform::Mg,
    ];

    /// Official streaming-mode platforms supporting direct account login (NetEase, QQ Music, YouTube Music).
    pub const STREAMING: [Platform; 3] = [Platform::Wy, Platform::Tx, Platform::Ytm];

    pub fn is_built_in_online(&self) -> bool {
        matches!(
            self,
            Platform::Kw | Platform::Kg | Platform::Tx | Platform::Wy | Platform::Mg
        )
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Platform::Kw => "kw",
            Platform::Kg => "kg",
            Platform::Tx => "tx",
            Platform::Wy => "wy",
            Platform::Mg => "mg",
            Platform::Ytm => "ytm",
            Platform::Local => "local",
            Platform::Plugin => "plugin",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "kw" => Some(Platform::Kw),
            "kg" => Some(Platform::Kg),
            "tx" => Some(Platform::Tx),
            "wy" => Some(Platform::Wy),
            "mg" => Some(Platform::Mg),
            "ytm" | "youtube" | "youtubemusic" => Some(Platform::Ytm),
            "local" => Some(Platform::Local),
            "plugin" => Some(Platform::Plugin),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Quality {
    #[serde(rename = "flac24bit")]
    Flac24Bit,
    #[serde(rename = "flac")]
    Flac,
    #[serde(rename = "320k")]
    Mp3320k,
    #[serde(rename = "128k")]
    Mp3128k,
}

impl Quality {
    pub const CASCADE: [Quality; 4] = [
        Quality::Flac24Bit,
        Quality::Flac,
        Quality::Mp3320k,
        Quality::Mp3128k,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            Quality::Flac24Bit => "flac24bit",
            Quality::Flac => "flac",
            Quality::Mp3320k => "320k",
            Quality::Mp3128k => "128k",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "flac24bit" | "hires" => Some(Quality::Flac24Bit),
            "flac" => Some(Quality::Flac),
            "320k" => Some(Quality::Mp3320k),
            "128k" => Some(Quality::Mp3128k),
            _ => None,
        }
    }

    pub fn ext(&self) -> &'static str {
        match self {
            Quality::Flac24Bit | Quality::Flac => "flac",
            Quality::Mp3320k | Quality::Mp3128k => "mp3",
        }
    }

    pub fn cascade_from(start: Quality) -> Vec<Quality> {
        let idx = Self::CASCADE.iter().position(|q| *q == start).unwrap_or(1);
        Self::CASCADE[idx..].to_vec()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityInfo {
    #[serde(rename = "type")]
    pub quality: Quality,
    pub size: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: String,
    pub source: Platform,
    pub songmid: String,
    pub name: String,
    pub singer: String,
    pub album_name: String,
    #[serde(default)]
    pub album_id: String,
    pub interval: String,
    pub duration_secs: f64,
    #[serde(default)]
    pub pic_url: Option<String>,
    #[serde(default)]
    pub qualities: Vec<QualityInfo>,
    #[serde(default)]
    pub hash: Option<String>,
    #[serde(default)]
    pub copyright_id: Option<String>,
    #[serde(default)]
    pub str_media_mid: Option<String>,
    #[serde(default)]
    pub song_id: Option<String>,
    #[serde(default)]
    pub lrc_url: Option<String>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub local_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

impl Track {
    pub fn to_lx_music_info(&self, quality: Quality) -> serde_json::Value {
        let hash = self
            .qualities
            .iter()
            .find(|q| q.quality == quality)
            .and_then(|q| q.hash.as_deref())
            .or(self.hash.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let copyright_id = self
            .copyright_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let str_media_mid = self
            .str_media_mid
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.songmid);
        let song_id = self
            .song_id
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.songmid);

        let mut types_map = serde_json::Map::new();
        let mut types_arr = Vec::with_capacity(self.qualities.len());
        for q in &self.qualities {
            let mut item = serde_json::Map::new();
            item.insert(
                "size".into(),
                serde_json::json!(q.size.as_deref().unwrap_or("")),
            );
            if let Some(ref qh) = q.hash {
                if !qh.is_empty() {
                    item.insert("hash".into(), serde_json::json!(qh));
                }
            }
            types_map.insert(
                q.quality.as_str().to_string(),
                serde_json::Value::Object(item.clone()),
            );
            item.insert("type".into(), serde_json::json!(q.quality.as_str()));
            types_arr.push(serde_json::Value::Object(item));
        }

        let mut meta = serde_json::Map::new();
        meta.insert("songId".into(), serde_json::json!(song_id));
        meta.insert("songmid".into(), serde_json::json!(self.songmid));
        meta.insert("albumName".into(), serde_json::json!(self.album_name));
        meta.insert("picUrl".into(), serde_json::json!(self.pic_url));
        meta.insert("strMediaMid".into(), serde_json::json!(str_media_mid));
        meta.insert(
            "qualitys".into(),
            serde_json::Value::Array(types_arr.clone()),
        );
        meta.insert(
            "_qualitys".into(),
            serde_json::Value::Object(types_map.clone()),
        );
        if let Some(h) = hash {
            meta.insert("hash".into(), serde_json::json!(h));
        }
        if let Some(cid) = copyright_id {
            meta.insert("copyrightId".into(), serde_json::json!(cid));
        }

        let mut obj = serde_json::Map::new();
        obj.insert("id".into(), serde_json::json!(self.id));
        obj.insert("name".into(), serde_json::json!(self.name));
        obj.insert("singer".into(), serde_json::json!(self.singer));
        obj.insert("source".into(), serde_json::json!(self.source.as_str()));
        obj.insert("songmid".into(), serde_json::json!(self.songmid));
        obj.insert("albumName".into(), serde_json::json!(self.album_name));
        obj.insert("albumId".into(), serde_json::json!(self.album_id));
        obj.insert("interval".into(), serde_json::json!(self.interval));
        obj.insert("strMediaMid".into(), serde_json::json!(str_media_mid));
        obj.insert("songId".into(), serde_json::json!(song_id));
        obj.insert("types".into(), serde_json::Value::Array(types_arr));
        obj.insert("_types".into(), serde_json::Value::Object(types_map));
        obj.insert("meta".into(), serde_json::Value::Object(meta));
        if let Some(ref pic) = self.pic_url {
            obj.insert("img".into(), serde_json::json!(pic));
        }
        // Only emit `hash` / `copyrightId` when non-empty so JS `musicInfo.hash ?? musicInfo.songmid`
        // falls back cleanly to `songmid` on non-Kugou platforms.
        if let Some(h) = hash {
            obj.insert("hash".into(), serde_json::json!(h));
        }
        if let Some(cid) = copyright_id {
            obj.insert("copyrightId".into(), serde_json::json!(cid));
        }
        serde_json::Value::Object(obj)
    }

    pub fn best_available_quality(&self) -> Quality {
        for q in Quality::CASCADE {
            if self.qualities.iter().any(|info| info.quality == q) {
                return q;
            }
        }
        Quality::Flac
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricBundle {
    pub lyric: String,
    #[serde(default)]
    pub tlyric: String,
    #[serde(default)]
    pub rlyric: String,
    #[serde(default)]
    pub lxlyric: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "zh-CN")]
    #[default]
    ZhCn,
    #[serde(rename = "en")]
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppMode {
    #[default]
    Local,
    Streaming,
}

fn default_play_quality() -> Quality {
    Quality::Mp3320k
}

fn default_download_quality() -> Quality {
    Quality::Flac24Bit
}

fn default_true() -> bool {
    true
}

fn default_player_transition_ms() -> u32 {
    460
}

fn default_script_origin() -> String {
    "synced".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub download_dir: String,
    pub language: Language,
    pub appearance: Appearance,
    #[serde(default = "default_play_quality")]
    pub play_quality: Quality,
    #[serde(default = "default_download_quality")]
    pub download_quality: Quality,
    #[serde(default)]
    pub app_mode: AppMode,
    #[serde(default)]
    pub third_party_resolvers_enabled: bool,
    #[serde(default)]
    pub third_party_membership_only: bool,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default = "default_true")]
    pub liquid_glass_enabled: bool,
    #[serde(default = "default_true")]
    pub flowing_light_enabled: bool,
    #[serde(default = "default_player_transition_ms")]
    pub player_transition_ms: u32,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettingsPatch {
    pub download_dir: Option<String>,
    pub language: Option<Language>,
    pub appearance: Option<Appearance>,
    pub play_quality: Option<Quality>,
    pub download_quality: Option<Quality>,
    pub app_mode: Option<AppMode>,
    pub third_party_resolvers_enabled: Option<bool>,
    pub third_party_membership_only: Option<bool>,
    pub reduce_motion: Option<bool>,
    pub liquid_glass_enabled: Option<bool>,
    pub flowing_light_enabled: Option<bool>,
    pub player_transition_ms: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceScriptRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub sync_repo: String,
    pub sync_path: String,
    pub content_hash: String,
    pub script: String,
    pub updated_at: i64,
    #[serde(default)]
    pub declared_platforms: Vec<Platform>,
    #[serde(default)]
    pub init_error: Option<String>,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_script_origin")]
    pub origin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceScriptSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub sync_repo: String,
    pub declared_platforms: Vec<Platform>,
    pub init_error: Option<String>,
    pub healthy_platforms: Vec<Platform>,
    pub avg_score: f32,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default = "default_script_origin")]
    pub origin: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceHealthRecord {
    pub source_id: String,
    pub platform: Platform,
    pub score: f32,
    pub consecutive_failures: u32,
    pub cooldown_until: i64,
    pub avg_latency_ms: u32,
    pub last_ok_at: Option<i64>,
    pub last_fail_at: Option<i64>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSyncSummary {
    pub repo_id: String,
    pub repo_name: String,
    pub status: String,
    pub fetched: usize,
    pub added: usize,
    pub updated: usize,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSyncSnapshot {
    pub state: String, // "idle" | "syncing" | "probing" | "ready" | "error"
    pub total_scripts: usize,
    pub healthy_sources: usize,
    pub healthy_by_platform: HashMap<String, usize>,
    pub last_sync_at: Option<i64>,
    pub message: String,
    pub repos: Vec<RepoSyncSummary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FailureCode {
    AllSourcesFailed,
    CopyrightRestricted,
    PreviewOnlyRejected,
    NetworkTimeout,
    StreamDecodeError,
    NoSyncedSources,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AttemptTrace {
    pub source_name: String,
    pub platform: Platform,
    pub quality: Quality,
    pub failure_kind: FailureCode,
    pub http_status: Option<u16>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaybackFailure {
    pub code: FailureCode,
    pub summary: String,
    pub summary_en: String,
    pub attempts: Vec<AttemptTrace>,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayStatus {
    Idle,
    Resolving,
    Playing,
    Paused,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PlayMode {
    #[default]
    ListLoop,
    SingleLoop,
    Shuffle,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerSnapshot {
    pub status: PlayStatus,
    pub track: Option<Track>,
    pub lyric: LyricBundle,
    pub progress: f64,
    pub duration: f64,
    pub volume: f32,
    pub play_mode: PlayMode,
    pub resolving_source: Option<String>,
    pub resolved_source_name: Option<String>,
    pub resolved_quality: Option<Quality>,
    pub stream_url: Option<String>,
    pub failure: Option<PlaybackFailure>,
    pub queue_index: usize,
    pub queue_len: usize,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            status: PlayStatus::Idle,
            track: None,
            lyric: LyricBundle::default(),
            progress: 0.0,
            duration: 0.0,
            volume: 0.85,
            play_mode: PlayMode::ListLoop,
            resolving_source: None,
            resolved_source_name: None,
            resolved_quality: None,
            stream_url: None,
            failure: None,
            queue_index: 0,
            queue_len: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Waiting,
    Running,
    Tagging,
    Paused,
    Completed,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    pub id: String,
    pub track: Track,
    pub target_quality: Quality,
    pub resolved_quality: Option<Quality>,
    pub resolved_source_name: Option<String>,
    pub status: DownloadStatus,
    pub progress: f32,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub file_path: String,
    pub error_message: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResolverKind {
    Meting,
    Chksz,
    Unm,
}

impl ResolverKind {
    pub const ALL: [ResolverKind; 3] =
        [ResolverKind::Meting, ResolverKind::Chksz, ResolverKind::Unm];

    pub fn as_str(&self) -> &'static str {
        match self {
            ResolverKind::Meting => "meting",
            ResolverKind::Chksz => "chksz",
            ResolverKind::Unm => "unm",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            ResolverKind::Meting => "Meting",
            ResolverKind::Chksz => "CHKSZ",
            ResolverKind::Unm => "UNM",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "meting" => Some(ResolverKind::Meting),
            "chksz" => Some(ResolverKind::Chksz),
            "unm" => Some(ResolverKind::Unm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolverConfig {
    pub kind: ResolverKind,
    pub enabled: bool,
    pub endpoint: String,
    #[serde(default)]
    pub credential: String,
    #[serde(default)]
    pub unm_servers: String,
}

impl ResolverConfig {
    pub fn default_for(kind: ResolverKind) -> Self {
        match kind {
            ResolverKind::Meting => Self {
                kind,
                enabled: false,
                endpoint: String::new(),
                credential: String::new(),
                unm_servers: String::new(),
            },
            ResolverKind::Chksz => Self {
                kind,
                enabled: false,
                endpoint: "https://api.chksz.com".to_string(),
                credential: String::new(),
                unm_servers: String::new(),
            },
            ResolverKind::Unm => Self {
                kind,
                enabled: false,
                endpoint: String::new(),
                credential: String::new(),
                unm_servers: "kuwo,kugou,qq,migu".to_string(),
            },
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolverTestResult {
    pub ok: bool,
    pub url: Option<String>,
    pub http_status: Option<u16>,
    pub content_type: Option<String>,
    pub response_body: Option<String>,
    pub response_truncated: bool,
    pub request_error: Option<String>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub api_version: u32,
    pub capabilities: Vec<String>,
    pub network_domains: Vec<String>,
    pub has_auth: bool,
    pub auth_type: Option<String>,
    pub has_credential: bool,
    pub enabled: bool,
    pub status: String, // "disabled" | "enabled" | "failed"
    pub error: Option<String>,
    pub archive_sha256: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionSummary {
    pub id: String,
    pub source: String, // "wy" | "plugin:..."
    pub kind: String,   // "playlist" | "ranking" | "album"
    pub title: String,
    pub subtitle: String,
    pub cover_url: Option<String>,
    pub track_count: Option<u32>,
    pub play_count: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionDetail {
    pub summary: CollectionSummary,
    pub description: String,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverFeed {
    pub featured: Vec<CollectionSummary>,
    pub playlists: Vec<CollectionSummary>,
    pub rankings: Vec<CollectionSummary>,
    pub plugin_collections: Vec<CollectionSummary>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamingPlatform {
    Wy,
    Tx,
    Ytm,
}

impl StreamingPlatform {
    pub const ALL: [StreamingPlatform; 3] = [
        StreamingPlatform::Wy,
        StreamingPlatform::Tx,
        StreamingPlatform::Ytm,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            StreamingPlatform::Wy => "wy",
            StreamingPlatform::Tx => "tx",
            StreamingPlatform::Ytm => "ytm",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "wy" | "netease" | "ncm" => Some(StreamingPlatform::Wy),
            "tx" | "qq" | "qqmusic" => Some(StreamingPlatform::Tx),
            "ytm" | "youtube" | "youtubemusic" => Some(StreamingPlatform::Ytm),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamingAccountStatus {
    pub platform: StreamingPlatform,
    pub logged_in: bool,
    pub user_id: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub extra_label: String,
    pub login_method: String,
    pub updated_at: i64,
}

impl StreamingAccountStatus {
    pub fn logged_out(platform: StreamingPlatform) -> Self {
        Self {
            platform,
            logged_in: false,
            user_id: String::new(),
            nickname: String::new(),
            avatar_url: None,
            extra_label: String::new(),
            login_method: String::new(),
            updated_at: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrLoginSession {
    pub session_id: String,
    pub platform: StreamingPlatform,
    pub channel: String,
    pub qr_image_data_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub qr_url: Option<String>,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QrPollResult {
    pub status: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<StreamingAccountStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleLoginSession {
    pub session_id: String,
    pub platform: StreamingPlatform,
    pub message: String,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoogleLoginPollResult {
    pub status: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<StreamingAccountStatus>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreamingLibraryOverview {
    pub accounts: Vec<StreamingAccountStatus>,
    pub playlists: Vec<CollectionSummary>,
    pub daily_songs: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueSnapshot {
    pub tracks: Vec<Track>,
    pub queue: Vec<Track>,
    pub queue_index: usize,
    pub queue_len: usize,
    pub play_mode: PlayMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedPlayerSession {
    pub track: Option<Track>,
    #[serde(default)]
    pub queue: Vec<Track>,
    #[serde(default)]
    pub queue_index: usize,
    #[serde(default)]
    pub progress: f64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default = "default_session_volume")]
    pub volume: f32,
    #[serde(default)]
    pub play_mode: PlayMode,
}

fn default_session_volume() -> f32 {
    0.85
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPlaylistSummary {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub cover_url: Option<String>,
    pub track_count: usize,
    pub total_duration_secs: f64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UserPlaylistDetail {
    pub summary: UserPlaylistSummary,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayHistoryEntry {
    pub track: Track,
    pub play_count: u32,
    pub last_played_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAudioInspection {
    pub id: String,
    pub file_name: String,
    pub format: String,
    pub file_size_bytes: u64,
    pub duration_secs: f64,
    pub sample_rate_hz: Option<u32>,
    pub bit_depth: Option<u8>,
    pub channels: Option<u8>,
    pub overall_bitrate_kbps: Option<u32>,
    pub audio_bitrate_kbps: Option<u32>,
    pub has_cover: bool,
    pub cover_mime: Option<String>,
    pub has_embedded_lyrics: bool,
    pub lyric_lines: usize,
    pub title: String,
    pub artist: String,
    pub album: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum ServerEvent {
    Player(PlayerSnapshot),
    Download(DownloadTask),
    DownloadRemoved { ids: Vec<String> },
    SavedUpdated { count: usize },
    Settings(AppSettings),
    Sources(SourceSyncSnapshot),
    ResolversUpdated,
    PluginsUpdated,
    AccountsUpdated,
    QueueUpdated,
    PlaylistsUpdated,
    HistoryUpdated,
}

pub fn format_play_time(secs: f64) -> String {
    if !secs.is_finite() || secs <= 0.0 {
        return "00:00".to_string();
    }
    let total = secs.round() as u64;
    let m = total / 60;
    let s = total % 60;
    format!("{m:02}:{s:02}")
}

pub fn format_size(bytes: u64) -> String {
    if bytes == 0 {
        return String::new();
    }
    const MB: f64 = 1024.0 * 1024.0;
    const KB: f64 = 1024.0;
    let b = bytes as f64;
    if b >= MB {
        format!("{:.1}MB", b / MB)
    } else if b >= KB {
        format!("{:.0}KB", b / KB)
    } else {
        format!("{bytes}B")
    }
}

pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

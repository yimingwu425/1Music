use crate::models::{
    now_millis, AppMode, AppSettings, AppSettingsPatch, Appearance, DownloadStatus, DownloadTask,
    Language, PersistedPlayerSession, Platform, PlayHistoryEntry, ResolverConfig, ResolverKind,
    SourceHealthRecord, SourceScriptRecord, StreamingAccountStatus, StreamingPlatform, Track,
    UserPlaylistDetail, UserPlaylistSummary,
};
use crate::sync_util::MutexExt;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Debug, Clone)]
pub struct StoredPluginRecord {
    pub id: String,
    pub manifest_json: String,
    pub archive_bytes: Vec<u8>,
    pub archive_sha256: String,
    pub enabled: bool,
    pub updated_at: i64,
}

#[derive(Clone)]
pub struct StoredStreamingAccount {
    pub platform: StreamingPlatform,
    pub cookie: String,
    pub user_id: String,
    pub nickname: String,
    pub avatar_url: Option<String>,
    pub extra_json: String,
    pub extra_label: String,
    pub login_method: String,
    pub updated_at: i64,
}

impl std::fmt::Debug for StoredStreamingAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredStreamingAccount")
            .field("platform", &self.platform)
            .field("cookie", &"[REDACTED]")
            .field("user_id", &self.user_id)
            .field("nickname", &self.nickname)
            .field("login_method", &self.login_method)
            .finish()
    }
}

impl StoredStreamingAccount {
    pub fn to_status(&self) -> StreamingAccountStatus {
        StreamingAccountStatus {
            platform: self.platform,
            logged_in: !self.cookie.trim().is_empty(),
            user_id: self.user_id.clone(),
            nickname: self.nickname.clone(),
            avatar_url: self.avatar_url.clone(),
            extra_label: self.extra_label.clone(),
            login_method: self.login_method.clone(),
            updated_at: self.updated_at,
        }
    }
}

pub struct Storage {
    conn: Mutex<Connection>,
    default_download_dir: PathBuf,
}

impl Storage {
    pub fn open(db_path: &Path, default_download_dir: PathBuf) -> rusqlite::Result<Self> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(db_path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS settings (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS saved_tracks (
                id TEXT PRIMARY KEY,
                track_json TEXT NOT NULL,
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS download_tasks (
                id TEXT PRIMARY KEY,
                task_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS source_scripts (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                version TEXT NOT NULL,
                author TEXT NOT NULL,
                description TEXT NOT NULL,
                sync_repo TEXT NOT NULL,
                sync_path TEXT NOT NULL,
                content_hash TEXT NOT NULL,
                script TEXT NOT NULL,
                declared_platforms TEXT NOT NULL,
                init_error TEXT,
                updated_at INTEGER NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 1,
                origin TEXT NOT NULL DEFAULT 'synced'
            );
            CREATE TABLE IF NOT EXISTS source_health (
                source_id TEXT NOT NULL,
                platform TEXT NOT NULL,
                score REAL NOT NULL,
                consecutive_failures INTEGER NOT NULL,
                cooldown_until INTEGER NOT NULL,
                avg_latency_ms INTEGER NOT NULL,
                last_ok_at INTEGER,
                last_fail_at INTEGER,
                last_error TEXT,
                PRIMARY KEY (source_id, platform)
            );
            CREATE TABLE IF NOT EXISTS resolver_configs (
                kind TEXT PRIMARY KEY,
                config_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plugins (
                id TEXT PRIMARY KEY,
                manifest_json TEXT NOT NULL,
                archive_bytes BLOB NOT NULL,
                archive_sha256 TEXT NOT NULL,
                enabled INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plugin_credentials (
                plugin_id TEXT PRIMARY KEY,
                secret_json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS plugin_storage (
                plugin_id TEXT NOT NULL,
                key TEXT NOT NULL,
                value TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (plugin_id, key)
            );
            CREATE TABLE IF NOT EXISTS streaming_accounts (
                platform TEXT PRIMARY KEY,
                cookie TEXT NOT NULL,
                user_id TEXT NOT NULL,
                nickname TEXT NOT NULL,
                avatar_url TEXT NOT NULL,
                extra_json TEXT NOT NULL,
                extra_label TEXT NOT NULL,
                login_method TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS user_playlists (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS user_playlist_tracks (
                playlist_id TEXT NOT NULL,
                position INTEGER NOT NULL,
                track_id TEXT NOT NULL,
                track_json TEXT NOT NULL,
                added_at INTEGER NOT NULL,
                PRIMARY KEY (playlist_id, position)
            );
            CREATE TABLE IF NOT EXISTS play_history (
                track_id TEXT PRIMARY KEY,
                track_json TEXT NOT NULL,
                play_count INTEGER NOT NULL DEFAULT 1,
                last_played_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS search_history (
                query TEXT PRIMARY KEY,
                searched_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS lyric_offsets (
                track_id TEXT PRIMARY KEY,
                offset_ms INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            ",
        )?;
        // Safe forward migrations for existing databases created prior to v0.3
        let mut existing_cols = std::collections::HashSet::new();
        {
            let mut stmt = conn.prepare("PRAGMA table_info(source_scripts)")?;
            let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
            for c in cols {
                existing_cols.insert(c?);
            }
        }
        if !existing_cols.contains("enabled") {
            conn.execute(
                "ALTER TABLE source_scripts ADD COLUMN enabled INTEGER NOT NULL DEFAULT 1",
                [],
            )?;
        }
        if !existing_cols.contains("origin") {
            conn.execute(
                "ALTER TABLE source_scripts ADD COLUMN origin TEXT NOT NULL DEFAULT 'synced'",
                [],
            )?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Some(parent) = db_path.parent() {
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
            let _ = std::fs::set_permissions(db_path, std::fs::Permissions::from_mode(0o600));
            for suffix in ["-wal", "-shm"] {
                let mut sidecar = db_path.as_os_str().to_os_string();
                sidecar.push(suffix);
                let _ = std::fs::set_permissions(
                    PathBuf::from(sidecar),
                    std::fs::Permissions::from_mode(0o600),
                );
            }
        }
        Ok(Self {
            conn: Mutex::new(conn),
            default_download_dir,
        })
    }

    pub fn get_settings(&self) -> AppSettings {
        let conn = self.conn.lock_or_recover();
        let get_str = |key: &str| -> Option<String> {
            conn.query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .ok()
            .flatten()
        };
        let get_bool = |key: &str, default: bool| -> bool {
            match get_str(key).as_deref() {
                Some("true") | Some("1") => true,
                Some("false") | Some("0") => false,
                _ => default,
            }
        };

        let download_dir = get_str("download_dir")
            .filter(|s| !s.trim().is_empty())
            .map(|s| expand_tilde(&s))
            .unwrap_or_else(|| self.default_download_dir.to_string_lossy().to_string());

        let language = match get_str("language").as_deref() {
            Some("en") => Language::En,
            _ => Language::ZhCn,
        };

        let appearance = match get_str("appearance").as_deref() {
            Some("light") => Appearance::Light,
            Some("dark") => Appearance::Dark,
            _ => Appearance::System,
        };

        let play_quality = get_str("play_quality")
            .as_deref()
            .and_then(crate::models::Quality::parse)
            .unwrap_or(crate::models::Quality::Mp3320k);

        let download_quality = get_str("download_quality")
            .as_deref()
            .and_then(crate::models::Quality::parse)
            .unwrap_or(crate::models::Quality::Flac24Bit);

        let app_mode = match get_str("app_mode").as_deref() {
            Some("streaming") => AppMode::Streaming,
            _ => AppMode::Local,
        };

        let player_transition_ms = get_str("player_transition_ms")
            .and_then(|s| s.parse::<u32>().ok())
            .map(|v| v.clamp(200, 900))
            .unwrap_or(460);

        AppSettings {
            download_dir,
            language,
            appearance,
            play_quality,
            download_quality,
            app_mode,
            third_party_resolvers_enabled: get_bool("third_party_resolvers_enabled", false),
            third_party_membership_only: get_bool("third_party_membership_only", false),
            reduce_motion: get_bool("reduce_motion", false),
            liquid_glass_enabled: get_bool("liquid_glass_enabled", true),
            flowing_light_enabled: get_bool("flowing_light_enabled", true),
            player_transition_ms,
        }
    }

    pub fn update_settings(&self, patch: AppSettingsPatch) -> rusqlite::Result<AppSettings> {
        {
            let conn = self.conn.lock_or_recover();
            let put = |key: &str, val: &str| -> rusqlite::Result<()> {
                conn.execute(
                    "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
                    params![key, val],
                )?;
                Ok(())
            };
            if let Some(dir) = patch.download_dir {
                let expanded = expand_tilde(&dir);
                if !expanded.is_empty() {
                    put("download_dir", &expanded)?;
                }
            }
            if let Some(lang) = patch.language {
                let val = match lang {
                    Language::ZhCn => "zh-CN",
                    Language::En => "en",
                };
                put("language", val)?;
            }
            if let Some(app) = patch.appearance {
                let val = match app {
                    Appearance::System => "system",
                    Appearance::Light => "light",
                    Appearance::Dark => "dark",
                };
                put("appearance", val)?;
            }
            if let Some(pq) = patch.play_quality {
                put("play_quality", pq.as_str())?;
            }
            if let Some(dq) = patch.download_quality {
                put("download_quality", dq.as_str())?;
            }
            if let Some(mode) = patch.app_mode {
                let val = match mode {
                    AppMode::Local => "local",
                    AppMode::Streaming => "streaming",
                };
                put("app_mode", val)?;
            }
            if let Some(v) = patch.third_party_resolvers_enabled {
                put(
                    "third_party_resolvers_enabled",
                    if v { "true" } else { "false" },
                )?;
            }
            if let Some(v) = patch.third_party_membership_only {
                put(
                    "third_party_membership_only",
                    if v { "true" } else { "false" },
                )?;
            }
            if let Some(v) = patch.reduce_motion {
                put("reduce_motion", if v { "true" } else { "false" })?;
            }
            if let Some(v) = patch.liquid_glass_enabled {
                put("liquid_glass_enabled", if v { "true" } else { "false" })?;
            }
            if let Some(v) = patch.flowing_light_enabled {
                put("flowing_light_enabled", if v { "true" } else { "false" })?;
            }
            if let Some(ms) = patch.player_transition_ms {
                let clamped = ms.clamp(200, 900);
                put("player_transition_ms", &clamped.to_string())?;
            }
        }
        Ok(self.get_settings())
    }

    pub fn list_saved(&self) -> Vec<Track> {
        let conn = self.conn.lock_or_recover();
        let mut stmt =
            match conn.prepare("SELECT track_json FROM saved_tracks ORDER BY created_at DESC") {
                Ok(s) => s,
                Err(_) => return Vec::new(),
            };
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|r| r.ok())
            .filter_map(|json| serde_json::from_str::<Track>(&json).ok())
            .collect();
        rows
    }

    pub fn is_saved(&self, track_id: &str) -> bool {
        let conn = self.conn.lock_or_recover();
        conn.query_row(
            "SELECT 1 FROM saved_tracks WHERE id = ?1",
            params![track_id],
            |_| Ok(()),
        )
        .optional()
        .ok()
        .flatten()
        .is_some()
    }

    pub fn upsert_saved(&self, track: &Track) -> rusqlite::Result<usize> {
        let json = serde_json::to_string(track).unwrap_or_default();
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO saved_tracks (id, track_json, created_at) VALUES (?1, ?2, ?3)",
            params![track.id, json, now_millis()],
        )?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM saved_tracks", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    pub fn remove_saved(&self, track_id: &str) -> rusqlite::Result<usize> {
        let conn = self.conn.lock_or_recover();
        conn.execute("DELETE FROM saved_tracks WHERE id = ?1", params![track_id])?;
        let count: i64 = conn.query_row("SELECT COUNT(*) FROM saved_tracks", [], |r| r.get(0))?;
        Ok(count as usize)
    }

    pub fn list_downloads(&self) -> Vec<DownloadTask> {
        let conn = self.conn.lock_or_recover();
        let mut stmt =
            match conn.prepare("SELECT task_json FROM download_tasks ORDER BY created_at DESC") {
                Ok(s) => s,
                Err(_) => return Vec::new(),
            };
        stmt.query_map([], |row| row.get::<_, String>(0))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|r| r.ok())
            .filter_map(|json| serde_json::from_str::<DownloadTask>(&json).ok())
            .map(|mut task| {
                if matches!(
                    task.status,
                    DownloadStatus::Running | DownloadStatus::Waiting | DownloadStatus::Tagging
                ) {
                    task.status = DownloadStatus::Paused;
                    task.speed_bps = 0;
                }
                task
            })
            .collect()
    }

    pub fn upsert_download(&self, task: &DownloadTask) -> rusqlite::Result<()> {
        let json = serde_json::to_string(task).unwrap_or_default();
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO download_tasks (id, task_json, created_at, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![task.id, json, task.created_at, task.updated_at],
        )?;
        Ok(())
    }

    pub fn remove_downloads(&self, ids: &[String]) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        for id in ids {
            conn.execute("DELETE FROM download_tasks WHERE id = ?1", params![id])?;
        }
        Ok(())
    }

    pub fn find_completed_download_path(&self, track_id: &str) -> Option<PathBuf> {
        let tasks = self.list_downloads();
        for task in tasks {
            if task.track.id == track_id && task.status == DownloadStatus::Completed {
                let p = PathBuf::from(&task.file_path);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    }

    pub fn list_source_scripts(&self) -> Vec<SourceScriptRecord> {
        let conn = self.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT id, name, version, author, description, sync_repo, sync_path, content_hash, script, declared_platforms, init_error, updated_at, enabled, origin
             FROM source_scripts ORDER BY origin DESC, sync_repo, name",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([], |row| {
            let platforms_json: String = row.get(9)?;
            let declared_platforms: Vec<Platform> =
                serde_json::from_str(&platforms_json).unwrap_or_default();
            Ok(SourceScriptRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                version: row.get(2)?,
                author: row.get(3)?,
                description: row.get(4)?,
                sync_repo: row.get(5)?,
                sync_path: row.get(6)?,
                content_hash: row.get(7)?,
                script: row.get(8)?,
                declared_platforms,
                init_error: row.get(10)?,
                updated_at: row.get(11)?,
                enabled: row.get::<_, i64>(12).unwrap_or(1) != 0,
                origin: row
                    .get::<_, String>(13)
                    .unwrap_or_else(|_| "synced".to_string()),
            })
        })
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|r| r.ok())
        .collect()
    }

    pub fn upsert_source_script(
        &self,
        record: &SourceScriptRecord,
    ) -> rusqlite::Result<&'static str> {
        let conn = self.conn.lock_or_recover();
        let existing: Option<(String, String)> = conn
            .query_row(
                "SELECT id, content_hash FROM source_scripts WHERE sync_repo = ?1 AND sync_path = ?2",
                params![record.sync_repo, record.sync_path],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;

        let platforms_json =
            serde_json::to_string(&record.declared_platforms).unwrap_or_else(|_| "[]".into());

        if let Some((existing_id, existing_hash)) = existing {
            if existing_hash == record.content_hash {
                if record.origin == "imported" {
                    conn.execute(
                        "UPDATE source_scripts SET updated_at = ?1, declared_platforms = ?2, init_error = ?3, enabled = 1 WHERE id = ?4",
                        params![record.updated_at, platforms_json, record.init_error, existing_id],
                    )?;
                } else {
                    conn.execute(
                        "UPDATE source_scripts SET updated_at = ?1, declared_platforms = ?2, init_error = ?3 WHERE id = ?4",
                        params![record.updated_at, platforms_json, record.init_error, existing_id],
                    )?;
                }
                return Ok("unchanged");
            }
            conn.execute(
                "UPDATE source_scripts SET name = ?1, version = ?2, author = ?3, description = ?4, content_hash = ?5, script = ?6, declared_platforms = ?7, init_error = ?8, updated_at = ?9 WHERE id = ?10",
                params![
                    record.name,
                    record.version,
                    record.author,
                    record.description,
                    record.content_hash,
                    record.script,
                    platforms_json,
                    record.init_error,
                    record.updated_at,
                    existing_id
                ],
            )?;
            return Ok("updated");
        }

        // Deduplicate by content_hash only across synced scripts so explicit custom imports never collide
        if record.origin != "imported" {
            let dup_hash: Option<String> = conn
                .query_row(
                    "SELECT id FROM source_scripts WHERE content_hash = ?1 AND origin = 'synced'",
                    params![record.content_hash],
                    |r| r.get(0),
                )
                .optional()?;
            if dup_hash.is_some() {
                return Ok("unchanged");
            }
        }

        conn.execute(
            "INSERT INTO source_scripts (id, name, version, author, description, sync_repo, sync_path, content_hash, script, declared_platforms, init_error, updated_at, enabled, origin)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                record.id,
                record.name,
                record.version,
                record.author,
                record.description,
                record.sync_repo,
                record.sync_path,
                record.content_hash,
                record.script,
                platforms_json,
                record.init_error,
                record.updated_at,
                if record.enabled { 1i64 } else { 0i64 },
                record.origin,
            ],
        )?;
        Ok("added")
    }

    pub fn set_source_script_enabled(
        &self,
        source_id: &str,
        enabled: bool,
    ) -> rusqlite::Result<bool> {
        let conn = self.conn.lock_or_recover();
        let rows = conn.execute(
            "UPDATE source_scripts SET enabled = ?1 WHERE id = ?2",
            params![if enabled { 1i64 } else { 0i64 }, source_id],
        )?;
        Ok(rows > 0)
    }

    pub fn delete_source_script(&self, source_id: &str) -> rusqlite::Result<bool> {
        let conn = self.conn.lock_or_recover();
        let rows = conn.execute(
            "DELETE FROM source_scripts WHERE id = ?1",
            params![source_id],
        )?;
        let _ = conn.execute(
            "DELETE FROM source_health WHERE source_id = ?1",
            params![source_id],
        );
        Ok(rows > 0)
    }

    pub fn update_source_capabilities(
        &self,
        source_id: &str,
        declared_platforms: &[Platform],
        init_error: Option<&str>,
    ) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        let platforms_json =
            serde_json::to_string(declared_platforms).unwrap_or_else(|_| "[]".into());
        conn.execute(
            "UPDATE source_scripts SET declared_platforms = ?1, init_error = ?2 WHERE id = ?3",
            params![platforms_json, init_error, source_id],
        )?;
        Ok(())
    }

    pub fn prune_stale_sources(
        &self,
        sync_repo: &str,
        live_paths: &HashSet<String>,
    ) -> rusqlite::Result<usize> {
        let conn = self.conn.lock_or_recover();
        let mut stmt =
            conn.prepare("SELECT id, sync_path FROM source_scripts WHERE sync_repo = ?1")?;
        let to_delete: Vec<String> = stmt
            .query_map(params![sync_repo], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?
            .filter_map(|r| r.ok())
            .filter(|(_, p)| !live_paths.contains(p))
            .map(|(id, _)| id)
            .collect();
        drop(stmt);

        for id in &to_delete {
            conn.execute("DELETE FROM source_scripts WHERE id = ?1", params![id])?;
            conn.execute(
                "DELETE FROM source_health WHERE source_id = ?1",
                params![id],
            )?;
        }
        Ok(to_delete.len())
    }

    pub fn get_health_map(&self) -> HashMap<(String, Platform), SourceHealthRecord> {
        let conn = self.conn.lock_or_recover();
        let mut map = HashMap::new();
        let mut stmt = match conn.prepare(
            "SELECT source_id, platform, score, consecutive_failures, cooldown_until, avg_latency_ms, last_ok_at, last_fail_at, last_error FROM source_health",
        ) {
            Ok(s) => s,
            Err(_) => return map,
        };
        let iter = stmt
            .query_map([], |row| {
                let plat_str: String = row.get(1)?;
                Ok((
                    plat_str,
                    SourceHealthRecord {
                        source_id: row.get(0)?,
                        platform: Platform::Kw,
                        score: row.get(2)?,
                        consecutive_failures: row.get::<_, i64>(3)? as u32,
                        cooldown_until: row.get(4)?,
                        avg_latency_ms: row.get::<_, i64>(5)? as u32,
                        last_ok_at: row.get(6)?,
                        last_fail_at: row.get(7)?,
                        last_error: row.get(8)?,
                    },
                ))
            })
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|r| r.ok());

        for (plat_str, mut rec) in iter {
            if let Some(p) = Platform::parse(&plat_str) {
                rec.platform = p;
                map.insert((rec.source_id.clone(), p), rec);
            }
        }
        map
    }

    pub fn upsert_health(&self, rec: &SourceHealthRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO source_health
             (source_id, platform, score, consecutive_failures, cooldown_until, avg_latency_ms, last_ok_at, last_fail_at, last_error)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                rec.source_id,
                rec.platform.as_str(),
                rec.score,
                rec.consecutive_failures as i64,
                rec.cooldown_until,
                rec.avg_latency_ms as i64,
                rec.last_ok_at,
                rec.last_fail_at,
                rec.last_error
            ],
        )?;
        Ok(())
    }
    pub fn list_resolver_configs(&self) -> Vec<ResolverConfig> {
        let conn = self.conn.lock_or_recover();
        let mut map: HashMap<ResolverKind, ResolverConfig> = HashMap::new();
        if let Ok(mut stmt) = conn.prepare("SELECT kind, config_json FROM resolver_configs") {
            let rows = stmt
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .ok()
                .into_iter()
                .flatten()
                .filter_map(|r| r.ok());
            for (kind_str, json_str) in rows {
                if let (Some(kind), Ok(mut cfg)) = (
                    ResolverKind::parse(&kind_str),
                    serde_json::from_str::<ResolverConfig>(&json_str),
                ) {
                    cfg.kind = kind;
                    map.insert(kind, cfg);
                }
            }
        }
        ResolverKind::ALL
            .iter()
            .map(|&kind| {
                map.remove(&kind)
                    .unwrap_or_else(|| ResolverConfig::default_for(kind))
            })
            .collect()
    }

    pub fn upsert_resolver_config(&self, cfg: &ResolverConfig) -> rusqlite::Result<()> {
        let mut sanitized = cfg.clone();
        sanitized.endpoint = sanitized.endpoint.trim().to_string();
        sanitized.credential = sanitized.credential.trim().to_string();
        sanitized.unm_servers = sanitized.unm_servers.trim().to_string();
        // Restore default CHKSZ endpoint if left empty, or disable other empty resolvers
        if sanitized.endpoint.is_empty() {
            if sanitized.kind == ResolverKind::Chksz {
                sanitized.endpoint = ResolverConfig::default_for(ResolverKind::Chksz).endpoint;
            } else {
                sanitized.enabled = false;
            }
        }
        let json = serde_json::to_string(&sanitized).unwrap_or_default();
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO resolver_configs (kind, config_json, updated_at) VALUES (?1, ?2, ?3)",
            params![sanitized.kind.as_str(), json, now_millis()],
        )?;
        Ok(())
    }

    pub fn list_plugin_records(&self) -> Vec<StoredPluginRecord> {
        let conn = self.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT id, manifest_json, archive_bytes, archive_sha256, enabled, updated_at FROM plugins ORDER BY id ASC",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([], |row| {
            Ok(StoredPluginRecord {
                id: row.get(0)?,
                manifest_json: row.get(1)?,
                archive_bytes: row.get(2)?,
                archive_sha256: row.get(3)?,
                enabled: row.get::<_, i64>(4).unwrap_or(0) != 0,
                updated_at: row.get(5)?,
            })
        })
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|r| r.ok())
        .collect()
    }

    pub fn get_plugin_record(&self, plugin_id: &str) -> Option<StoredPluginRecord> {
        let conn = self.conn.lock_or_recover();
        conn.query_row(
            "SELECT id, manifest_json, archive_bytes, archive_sha256, enabled, updated_at FROM plugins WHERE id = ?1",
            params![plugin_id],
            |row| {
                Ok(StoredPluginRecord {
                    id: row.get(0)?,
                    manifest_json: row.get(1)?,
                    archive_bytes: row.get(2)?,
                    archive_sha256: row.get(3)?,
                    enabled: row.get::<_, i64>(4).unwrap_or(0) != 0,
                    updated_at: row.get(5)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn upsert_plugin_record(&self, rec: &StoredPluginRecord) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO plugins (id, manifest_json, archive_bytes, archive_sha256, enabled, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                rec.id,
                rec.manifest_json,
                rec.archive_bytes,
                rec.archive_sha256,
                if rec.enabled { 1i64 } else { 0i64 },
                rec.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn set_plugin_enabled(&self, plugin_id: &str, enabled: bool) -> rusqlite::Result<bool> {
        let conn = self.conn.lock_or_recover();
        let rows = conn.execute(
            "UPDATE plugins SET enabled = ?1, updated_at = ?2 WHERE id = ?3",
            params![if enabled { 1i64 } else { 0i64 }, now_millis(), plugin_id],
        )?;
        Ok(rows > 0)
    }

    pub fn delete_plugin_record(&self, plugin_id: &str) -> rusqlite::Result<bool> {
        let conn = self.conn.lock_or_recover();
        let rows = conn.execute("DELETE FROM plugins WHERE id = ?1", params![plugin_id])?;
        conn.execute(
            "DELETE FROM plugin_credentials WHERE plugin_id = ?1",
            params![plugin_id],
        )?;
        conn.execute(
            "DELETE FROM plugin_storage WHERE plugin_id = ?1",
            params![plugin_id],
        )?;
        Ok(rows > 0)
    }

    pub fn get_plugin_credential(&self, plugin_id: &str) -> Option<String> {
        let conn = self.conn.lock_or_recover();
        conn.query_row(
            "SELECT secret_json FROM plugin_credentials WHERE plugin_id = ?1",
            params![plugin_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn set_plugin_credential(
        &self,
        plugin_id: &str,
        secret_json: &str,
    ) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO plugin_credentials (plugin_id, secret_json, updated_at) VALUES (?1, ?2, ?3)",
            params![plugin_id, secret_json, now_millis()],
        )?;
        Ok(())
    }

    pub fn delete_plugin_credential(&self, plugin_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "DELETE FROM plugin_credentials WHERE plugin_id = ?1",
            params![plugin_id],
        )?;
        Ok(())
    }

    pub fn plugin_storage_get(&self, plugin_id: &str, key: &str) -> Option<String> {
        let conn = self.conn.lock_or_recover();
        conn.query_row(
            "SELECT value FROM plugin_storage WHERE plugin_id = ?1 AND key = ?2",
            params![plugin_id, key],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn plugin_storage_set(
        &self,
        plugin_id: &str,
        key: &str,
        value: &str,
    ) -> Result<(), String> {
        if key.is_empty()
            || key.len() > 128
            || !key
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
        {
            return Err("invalid storage key".into());
        }
        if value.len() > 16 * 1024 {
            return Err("storage value exceeds 16 KiB limit".into());
        }
        let conn = self.conn.lock_or_recover();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM plugin_storage WHERE plugin_id = ?1 AND key != ?2",
                params![plugin_id, key],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if count >= 64 {
            return Err("storage key count limit (64) exceeded".into());
        }
        let total_bytes: i64 = conn
            .query_row(
                "SELECT COALESCE(SUM(LENGTH(CAST(value AS BLOB))), 0) FROM plugin_storage WHERE plugin_id = ?1 AND key != ?2",
                params![plugin_id, key],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if total_bytes as usize + value.len() > 64 * 1024 {
            return Err("storage total size limit (64 KiB) exceeded".into());
        }
        conn.execute(
            "INSERT OR REPLACE INTO plugin_storage (plugin_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)",
            params![plugin_id, key, value, now_millis()],
        )
        .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn plugin_storage_remove(&self, plugin_id: &str, key: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "DELETE FROM plugin_storage WHERE plugin_id = ?1 AND key = ?2",
            params![plugin_id, key],
        )?;
        Ok(())
    }

    pub fn list_streaming_accounts(&self) -> Vec<StoredStreamingAccount> {
        let conn = self.conn.lock_or_recover();
        let mut stmt = match conn.prepare(
            "SELECT platform, cookie, user_id, nickname, avatar_url, extra_json, extra_label, login_method, updated_at
             FROM streaming_accounts",
        ) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };
        stmt.query_map([], |row| {
            let plat_str: String = row.get(0)?;
            let avatar: String = row.get(4)?;
            Ok((
                plat_str,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                avatar,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, i64>(8)?,
            ))
        })
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|r| r.ok())
        .filter_map(
            |(
                p,
                cookie,
                user_id,
                nickname,
                avatar,
                extra_json,
                extra_label,
                login_method,
                updated_at,
            )| {
                let platform = StreamingPlatform::parse(&p)?;
                Some(StoredStreamingAccount {
                    platform,
                    cookie,
                    user_id,
                    nickname,
                    avatar_url: (!avatar.is_empty()).then_some(avatar),
                    extra_json,
                    extra_label,
                    login_method,
                    updated_at,
                })
            },
        )
        .collect()
    }

    pub fn get_streaming_account(
        &self,
        platform: StreamingPlatform,
    ) -> Option<StoredStreamingAccount> {
        let conn = self.conn.lock_or_recover();
        conn.query_row(
            "SELECT cookie, user_id, nickname, avatar_url, extra_json, extra_label, login_method, updated_at
             FROM streaming_accounts WHERE platform = ?1",
            params![platform.as_str()],
            |row| {
                let avatar: String = row.get(3)?;
                Ok(StoredStreamingAccount {
                    platform,
                    cookie: row.get(0)?,
                    user_id: row.get(1)?,
                    nickname: row.get(2)?,
                    avatar_url: (!avatar.is_empty()).then_some(avatar),
                    extra_json: row.get(4)?,
                    extra_label: row.get(5)?,
                    login_method: row.get(6)?,
                    updated_at: row.get(7)?,
                })
            },
        )
        .optional()
        .ok()
        .flatten()
    }

    pub fn upsert_streaming_account(&self, acc: &StoredStreamingAccount) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO streaming_accounts
             (platform, cookie, user_id, nickname, avatar_url, extra_json, extra_label, login_method, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                acc.platform.as_str(),
                acc.cookie,
                acc.user_id,
                acc.nickname,
                acc.avatar_url.as_deref().unwrap_or(""),
                acc.extra_json,
                acc.extra_label,
                acc.login_method,
                acc.updated_at,
            ],
        )?;
        Ok(())
    }

    pub fn delete_streaming_account(&self, platform: StreamingPlatform) -> rusqlite::Result<bool> {
        let conn = self.conn.lock_or_recover();
        let rows = conn.execute(
            "DELETE FROM streaming_accounts WHERE platform = ?1",
            params![platform.as_str()],
        )?;
        Ok(rows > 0)
    }

    // -------------------------------------------------------------------------
    // Player Session Persistence (v0.6.0)
    // -------------------------------------------------------------------------

    pub fn save_player_session(&self, session: &PersistedPlayerSession) -> rusqlite::Result<()> {
        let Ok(raw) = serde_json::to_string(session) else {
            return Ok(());
        };
        let conn = self.conn.lock_or_recover();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('player_session_v1', ?1)",
            params![raw],
        )?;
        Ok(())
    }

    pub fn load_player_session(&self) -> Option<PersistedPlayerSession> {
        let conn = self.conn.lock_or_recover();
        let raw: Option<String> = conn
            .query_row(
                "SELECT value FROM settings WHERE key = 'player_session_v1'",
                [],
                |row| row.get(0),
            )
            .optional()
            .ok()
            .flatten();
        raw.and_then(|s| serde_json::from_str::<PersistedPlayerSession>(&s).ok())
    }

    // -------------------------------------------------------------------------
    // User Playlists CRUD & Reordering (v0.6.0)
    // -------------------------------------------------------------------------

    fn read_playlist_tracks_locked(conn: &Connection, playlist_id: &str) -> Vec<Track> {
        let Ok(mut stmt) = conn.prepare(
            "SELECT track_json FROM user_playlist_tracks
             WHERE playlist_id = ?1
             ORDER BY position ASC",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![playlist_id], |row| row.get::<_, String>(0))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|r| r.ok())
            .filter_map(|raw| serde_json::from_str::<Track>(&raw).ok())
            .collect()
    }

    fn write_playlist_tracks_locked(
        conn: &Connection,
        playlist_id: &str,
        tracks: &[Track],
        now: i64,
    ) -> Result<(), String> {
        conn.execute(
            "DELETE FROM user_playlist_tracks WHERE playlist_id = ?1",
            params![playlist_id],
        )
        .map_err(|e| e.to_string())?;
        for (pos, track) in tracks.iter().enumerate() {
            let raw = serde_json::to_string(track).map_err(|e| e.to_string())?;
            conn.execute(
                "INSERT INTO user_playlist_tracks (playlist_id, position, track_id, track_json, added_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![playlist_id, pos as i64, track.id, raw, now],
            )
            .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn summarize_playlist(
        id: String,
        name: String,
        description: String,
        created_at: i64,
        updated_at: i64,
        tracks: &[Track],
    ) -> UserPlaylistSummary {
        let cover_url = tracks.iter().find_map(|t| {
            t.pic_url
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });
        let total_duration_secs = tracks
            .iter()
            .map(|t| {
                if t.duration_secs.is_finite() && t.duration_secs > 0.0 {
                    t.duration_secs
                } else {
                    0.0
                }
            })
            .sum();
        UserPlaylistSummary {
            id,
            name,
            description,
            cover_url,
            track_count: tracks.len(),
            total_duration_secs,
            created_at,
            updated_at,
        }
    }

    pub fn list_playlists(&self) -> Vec<UserPlaylistSummary> {
        let conn = self.conn.lock_or_recover();
        let Ok(mut stmt) = conn.prepare(
            "SELECT id, name, description, created_at, updated_at
             FROM user_playlists
             ORDER BY updated_at DESC, created_at DESC",
        ) else {
            return Vec::new();
        };
        let rows: Vec<(String, String, String, i64, i64)> = stmt
            .query_map([], |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            })
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|r| r.ok())
            .collect();

        rows.into_iter()
            .map(|(id, name, desc, created_at, updated_at)| {
                let tracks = Self::read_playlist_tracks_locked(&conn, &id);
                Self::summarize_playlist(id, name, desc, created_at, updated_at, &tracks)
            })
            .collect()
    }

    pub fn get_playlist(&self, id: &str) -> Option<UserPlaylistDetail> {
        let conn = self.conn.lock_or_recover();
        let (name, description, created_at, updated_at): (String, String, i64, i64) = conn
            .query_row(
                "SELECT name, description, created_at, updated_at FROM user_playlists WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .ok()
            .flatten()?;
        let tracks = Self::read_playlist_tracks_locked(&conn, id);
        let summary = Self::summarize_playlist(
            id.to_string(),
            name,
            description,
            created_at,
            updated_at,
            &tracks,
        );
        Some(UserPlaylistDetail { summary, tracks })
    }

    pub fn create_playlist(
        &self,
        name: &str,
        description: &str,
        initial_tracks: &[Track],
    ) -> Result<UserPlaylistDetail, String> {
        let clean_name = name.trim();
        if clean_name.is_empty() {
            return Err("playlist name must not be empty".into());
        }
        if clean_name.chars().count() > 80 {
            return Err("playlist name exceeds 80 characters".into());
        }
        let clean_desc: String = description.trim().chars().take(300).collect();
        let id = format!("pl_{}", uuid::Uuid::new_v4().simple());
        let now = now_millis();

        let mut deduped = Vec::with_capacity(initial_tracks.len());
        let mut seen = HashSet::new();
        for tr in initial_tracks {
            if seen.insert(tr.id.clone()) {
                deduped.push(tr.clone());
            }
        }

        {
            let mut conn = self.conn.lock_or_recover();
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            tx.execute(
                "INSERT INTO user_playlists (id, name, description, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, clean_name, clean_desc, now, now],
            )
            .map_err(|e| e.to_string())?;
            Self::write_playlist_tracks_locked(&tx, &id, &deduped, now)?;
            tx.commit().map_err(|e| e.to_string())?;
        }

        let summary =
            Self::summarize_playlist(id, clean_name.to_string(), clean_desc, now, now, &deduped);
        Ok(UserPlaylistDetail {
            summary,
            tracks: deduped,
        })
    }

    pub fn update_playlist(
        &self,
        id: &str,
        name: Option<&str>,
        description: Option<&str>,
    ) -> Result<Option<UserPlaylistDetail>, String> {
        let existing = {
            let conn = self.conn.lock_or_recover();
            conn.query_row(
                "SELECT name, description, created_at FROM user_playlists WHERE id = ?1",
                params![id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| e.to_string())?
        };
        let Some((cur_name, cur_desc, created_at)) = existing else {
            return Ok(None);
        };
        let next_name = match name {
            Some(n) => {
                let trimmed = n.trim();
                if trimmed.is_empty() {
                    return Err("playlist name must not be empty".into());
                }
                if trimmed.chars().count() > 80 {
                    return Err("playlist name exceeds 80 characters".into());
                }
                trimmed.to_string()
            }
            None => cur_name,
        };
        let next_desc = match description {
            Some(d) => d.trim().chars().take(300).collect(),
            None => cur_desc,
        };
        let now = now_millis();
        let tracks = {
            let conn = self.conn.lock_or_recover();
            conn.execute(
                "UPDATE user_playlists SET name = ?1, description = ?2, updated_at = ?3 WHERE id = ?4",
                params![next_name, next_desc, now, id],
            )
            .map_err(|e| e.to_string())?;
            Self::read_playlist_tracks_locked(&conn, id)
        };
        let summary = Self::summarize_playlist(
            id.to_string(),
            next_name,
            next_desc,
            created_at,
            now,
            &tracks,
        );
        Ok(Some(UserPlaylistDetail { summary, tracks }))
    }

    pub fn delete_playlist(&self, id: &str) -> rusqlite::Result<bool> {
        let mut conn = self.conn.lock_or_recover();
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM user_playlist_tracks WHERE playlist_id = ?1",
            params![id],
        )?;
        let rows = tx.execute("DELETE FROM user_playlists WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(rows > 0)
    }

    pub fn add_tracks_to_playlist(
        &self,
        id: &str,
        new_tracks: &[Track],
    ) -> Result<Option<UserPlaylistDetail>, String> {
        if new_tracks.is_empty() {
            return Err("tracks must not be empty".into());
        }
        let now = now_millis();
        let (name, description, created_at, merged) = {
            let mut conn = self.conn.lock_or_recover();
            let meta: Option<(String, String, i64)> = conn
                .query_row(
                    "SELECT name, description, created_at FROM user_playlists WHERE id = ?1",
                    params![id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some((name, description, created_at)) = meta else {
                return Ok(None);
            };
            let mut tracks = Self::read_playlist_tracks_locked(&conn, id);
            let mut seen: HashSet<String> = tracks.iter().map(|t| t.id.clone()).collect();
            for tr in new_tracks {
                if seen.insert(tr.id.clone()) {
                    tracks.push(tr.clone());
                }
            }
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            Self::write_playlist_tracks_locked(&tx, id, &tracks, now)?;
            tx.execute(
                "UPDATE user_playlists SET updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            (name, description, created_at, tracks)
        };
        let summary =
            Self::summarize_playlist(id.to_string(), name, description, created_at, now, &merged);
        Ok(Some(UserPlaylistDetail {
            summary,
            tracks: merged,
        }))
    }

    pub fn reorder_playlist_track(
        &self,
        id: &str,
        from_index: usize,
        to_index: usize,
    ) -> Result<Option<UserPlaylistDetail>, String> {
        let now = now_millis();
        let (name, description, created_at, tracks) = {
            let mut conn = self.conn.lock_or_recover();
            let meta: Option<(String, String, i64)> = conn
                .query_row(
                    "SELECT name, description, created_at FROM user_playlists WHERE id = ?1",
                    params![id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some((name, description, created_at)) = meta else {
                return Ok(None);
            };
            let mut tracks = Self::read_playlist_tracks_locked(&conn, id);
            if from_index >= tracks.len() || to_index >= tracks.len() {
                return Err(format!(
                    "playlist track index out of bounds: from={from_index}, to={to_index}, len={}",
                    tracks.len()
                ));
            }
            if from_index != to_index {
                let item = tracks.remove(from_index);
                tracks.insert(to_index, item);
                let tx = conn.transaction().map_err(|e| e.to_string())?;
                Self::write_playlist_tracks_locked(&tx, id, &tracks, now)?;
                tx.execute(
                    "UPDATE user_playlists SET updated_at = ?1 WHERE id = ?2",
                    params![now, id],
                )
                .map_err(|e| e.to_string())?;
                tx.commit().map_err(|e| e.to_string())?;
            }
            (name, description, created_at, tracks)
        };
        let summary =
            Self::summarize_playlist(id.to_string(), name, description, created_at, now, &tracks);
        Ok(Some(UserPlaylistDetail { summary, tracks }))
    }

    pub fn remove_playlist_track(
        &self,
        id: &str,
        index: usize,
    ) -> Result<Option<UserPlaylistDetail>, String> {
        let now = now_millis();
        let (name, description, created_at, tracks) = {
            let mut conn = self.conn.lock_or_recover();
            let meta: Option<(String, String, i64)> = conn
                .query_row(
                    "SELECT name, description, created_at FROM user_playlists WHERE id = ?1",
                    params![id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )
                .optional()
                .map_err(|e| e.to_string())?;
            let Some((name, description, created_at)) = meta else {
                return Ok(None);
            };
            let mut tracks = Self::read_playlist_tracks_locked(&conn, id);
            if index >= tracks.len() {
                return Err(format!(
                    "playlist track index out of bounds: index={index}, len={}",
                    tracks.len()
                ));
            }
            tracks.remove(index);
            let tx = conn.transaction().map_err(|e| e.to_string())?;
            Self::write_playlist_tracks_locked(&tx, id, &tracks, now)?;
            tx.execute(
                "UPDATE user_playlists SET updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )
            .map_err(|e| e.to_string())?;
            tx.commit().map_err(|e| e.to_string())?;
            (name, description, created_at, tracks)
        };
        let summary =
            Self::summarize_playlist(id.to_string(), name, description, created_at, now, &tracks);
        Ok(Some(UserPlaylistDetail { summary, tracks }))
    }

    // -------------------------------------------------------------------------
    // Play History & Search History & Lyric Offsets (v0.6.0)
    // -------------------------------------------------------------------------

    pub fn record_play_history(&self, track: &Track) -> rusqlite::Result<()> {
        let Ok(raw) = serde_json::to_string(track) else {
            return Ok(());
        };
        let conn = self.conn.lock_or_recover();
        let prev_max: i64 = conn
            .query_row(
                "SELECT COALESCE(MAX(last_played_at), 0) FROM play_history",
                [],
                |row| row.get(0),
            )
            .unwrap_or(0);
        let ts = now_millis().max(prev_max + 1);
        conn.execute(
            "INSERT INTO play_history (track_id, track_json, play_count, last_played_at)
             VALUES (?1, ?2, 1, ?3)
             ON CONFLICT(track_id) DO UPDATE SET
               track_json = excluded.track_json,
               play_count = play_history.play_count + 1,
               last_played_at = excluded.last_played_at",
            params![track.id, raw, ts],
        )?;
        conn.execute(
            "DELETE FROM play_history WHERE track_id NOT IN (
                SELECT track_id FROM play_history ORDER BY last_played_at DESC LIMIT 200
             )",
            [],
        )?;
        Ok(())
    }

    pub fn list_play_history(&self, limit: usize) -> Vec<PlayHistoryEntry> {
        let capped = limit.clamp(1, 200) as i64;
        let conn = self.conn.lock_or_recover();
        let Ok(mut stmt) = conn.prepare(
            "SELECT track_json, play_count, last_played_at
             FROM play_history
             ORDER BY last_played_at DESC
             LIMIT ?1",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![capped], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, u32>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .ok()
        .into_iter()
        .flatten()
        .filter_map(|r| r.ok())
        .filter_map(|(raw, play_count, last_played_at)| {
            let track = serde_json::from_str::<Track>(&raw).ok()?;
            Some(PlayHistoryEntry {
                track,
                play_count,
                last_played_at,
            })
        })
        .collect()
    }

    pub fn clear_play_history(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute("DELETE FROM play_history", [])?;
        Ok(())
    }

    pub fn record_search_query(&self, query: &str) -> rusqlite::Result<Vec<String>> {
        let trimmed = query.trim();
        if !trimmed.is_empty() && trimmed.chars().count() <= 100 {
            let conn = self.conn.lock_or_recover();
            let prev_max: i64 = conn
                .query_row(
                    "SELECT COALESCE(MAX(searched_at), 0) FROM search_history",
                    [],
                    |row| row.get(0),
                )
                .unwrap_or(0);
            let ts = now_millis().max(prev_max + 1);
            conn.execute(
                "INSERT OR REPLACE INTO search_history (query, searched_at) VALUES (?1, ?2)",
                params![trimmed, ts],
            )?;
            conn.execute(
                "DELETE FROM search_history WHERE query NOT IN (
                    SELECT query FROM search_history ORDER BY searched_at DESC LIMIT 20
                 )",
                [],
            )?;
        }
        Ok(self.list_search_history())
    }

    pub fn list_search_history(&self) -> Vec<String> {
        let conn = self.conn.lock_or_recover();
        let Ok(mut stmt) =
            conn.prepare("SELECT query FROM search_history ORDER BY searched_at DESC LIMIT 20")
        else {
            return Vec::new();
        };
        stmt.query_map([], |row| row.get::<_, String>(0))
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|r| r.ok())
            .collect()
    }

    pub fn remove_search_query(&self, query: &str) -> rusqlite::Result<Vec<String>> {
        {
            let conn = self.conn.lock_or_recover();
            conn.execute(
                "DELETE FROM search_history WHERE query = ?1",
                params![query.trim()],
            )?;
        }
        Ok(self.list_search_history())
    }

    pub fn clear_search_history(&self) -> rusqlite::Result<()> {
        let conn = self.conn.lock_or_recover();
        conn.execute("DELETE FROM search_history", [])?;
        Ok(())
    }

    pub fn get_lyric_offset_ms(&self, track_id: &str) -> i64 {
        let conn = self.conn.lock_or_recover();
        conn.query_row(
            "SELECT offset_ms FROM lyric_offsets WHERE track_id = ?1",
            params![track_id],
            |row| row.get::<_, i64>(0),
        )
        .optional()
        .ok()
        .flatten()
        .unwrap_or(0)
    }

    pub fn set_lyric_offset_ms(&self, track_id: &str, offset_ms: i64) -> rusqlite::Result<i64> {
        let clamped = offset_ms.clamp(-30_000, 30_000);
        let conn = self.conn.lock_or_recover();
        if clamped == 0 {
            conn.execute(
                "DELETE FROM lyric_offsets WHERE track_id = ?1",
                params![track_id],
            )?;
        } else {
            conn.execute(
                "INSERT OR REPLACE INTO lyric_offsets (track_id, offset_ms, updated_at)
                 VALUES (?1, ?2, ?3)",
                params![track_id, clamped, now_millis()],
            )?;
        }
        Ok(clamped)
    }
}

/// Expand leading `~` or `~/` using the `HOME` (or Windows `USERPROFILE`) environment variable.
pub fn expand_tilde(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with("~\\") {
        if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
            let home = home.trim_end_matches(['/', '\\']);
            if !home.is_empty() {
                if trimmed == "~" {
                    return home.to_string();
                }
                let rest = &trimmed[2..];
                return PathBuf::from(home).join(rest).to_string_lossy().to_string();
            }
        }
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Quality, QualityInfo};

    #[test]
    fn expands_tilde_in_settings_download_dir() {
        let home = std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .unwrap_or_default();
        let home_clean = home.trim_end_matches(['/', '\\']);
        assert!(
            !home_clean.is_empty(),
            "HOME env var must be set in test env"
        );

        assert_eq!(expand_tilde("~"), home_clean);
        assert_eq!(
            expand_tilde("~/Music/1Music"),
            PathBuf::from(home_clean)
                .join("Music/1Music")
                .to_string_lossy()
        );
        assert_eq!(expand_tilde("~other/Music"), "~other/Music");
        assert_eq!(expand_tilde("/tmp/plain"), "/tmp/plain");

        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("tilde.db");
        let store = Storage::open(&db, dir.path().join("dl")).unwrap();
        let updated = store
            .update_settings(AppSettingsPatch {
                download_dir: Some("~/Downloads/1MusicTest".into()),
                ..Default::default()
            })
            .unwrap();
        let expected = PathBuf::from(home_clean)
            .join("Downloads/1MusicTest")
            .to_string_lossy()
            .to_string();
        assert_eq!(updated.download_dir, expected);
        assert_eq!(store.get_settings().download_dir, expected);

        // Also verify pre-existing raw `~/...` row in SQLite is expanded on read
        {
            let conn = store.conn.lock_or_recover();
            conn.execute(
                "INSERT OR REPLACE INTO settings (key, value) VALUES ('download_dir', '~/RawTilde')",
                [],
            )
            .unwrap();
        }
        assert_eq!(
            store.get_settings().download_dir,
            PathBuf::from(home_clean).join("RawTilde").to_string_lossy()
        );
    }

    #[test]
    fn settings_and_saved_persist_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("1music.db");
        let default_dl = dir.path().join("dl");

        {
            let store = Storage::open(&db, default_dl.clone()).unwrap();
            let s = store.get_settings();
            assert_eq!(s.language, Language::ZhCn);
            assert_eq!(s.appearance, Appearance::System);
            assert_eq!(s.play_quality, Quality::Mp3320k);
            assert_eq!(s.download_quality, Quality::Flac24Bit);
            assert_eq!(s.app_mode, AppMode::Local);
            assert!(s.liquid_glass_enabled);
            assert!(s.flowing_light_enabled);
            assert_eq!(s.player_transition_ms, 460);

            store
                .update_settings(AppSettingsPatch {
                    download_dir: Some("/tmp/custom-music".into()),
                    language: Some(Language::En),
                    appearance: Some(Appearance::Dark),
                    play_quality: Some(Quality::Flac),
                    download_quality: Some(Quality::Mp3320k),
                    app_mode: Some(AppMode::Streaming),
                    third_party_resolvers_enabled: Some(true),
                    player_transition_ms: Some(600),
                    ..Default::default()
                })
                .unwrap();

            let track = Track {
                id: "kw_123".into(),
                source: Platform::Kw,
                songmid: "123".into(),
                name: "晴天".into(),
                singer: "周杰伦".into(),
                album_name: "叶惠美".into(),
                album_id: "1".into(),
                interval: "04:29".into(),
                duration_secs: 269.0,
                pic_url: None,
                qualities: vec![QualityInfo {
                    quality: Quality::Flac,
                    size: Some("30MB".into()),
                    hash: None,
                }],
                hash: None,
                copyright_id: None,
                str_media_mid: None,
                song_id: None,
                lrc_url: None,
                local_path: None,
                plugin_id: None,
            };
            assert_eq!(store.upsert_saved(&track).unwrap(), 1);
        }

        let reopened = Storage::open(&db, default_dl).unwrap();
        let s = reopened.get_settings();
        assert_eq!(s.download_dir, "/tmp/custom-music");
        assert_eq!(s.language, Language::En);
        assert_eq!(s.appearance, Appearance::Dark);
        assert_eq!(s.play_quality, Quality::Flac);
        assert_eq!(s.download_quality, Quality::Mp3320k);
        assert_eq!(s.app_mode, AppMode::Streaming);
        assert!(s.third_party_resolvers_enabled);
        assert_eq!(s.player_transition_ms, 600);
        let saved = reopened.list_saved();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "晴天");
    }

    #[test]
    fn playlists_history_session_and_lyric_offsets_work_and_persist() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("v060.db");
        let store = Storage::open(&db, dir.path().join("dl")).unwrap();

        let mk_track = |id: &str, name: &str, dur: f64, pic: Option<&str>| Track {
            id: id.into(),
            source: Platform::Kw,
            songmid: id.into(),
            name: name.into(),
            singer: "周杰伦".into(),
            album_name: "范特西".into(),
            album_id: "alb1".into(),
            interval: "04:00".into(),
            duration_secs: dur,
            pic_url: pic.map(str::to_string),
            qualities: vec![QualityInfo {
                quality: Quality::Flac,
                size: None,
                hash: None,
            }],
            hash: None,
            copyright_id: None,
            str_media_mid: None,
            song_id: None,
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        };

        let t1 = mk_track("kw_1", "爱在西元前", 234.0, None);
        let t2 = mk_track("kw_2", "简单爱", 270.0, Some("https://img.example/2.jpg"));
        let t3 = mk_track("kw_3", "安静", 330.0, None);

        // Playlists CRUD + deduplication + reorder + remove
        assert!(store.create_playlist("   ", "", &[]).is_err());
        let created = store
            .create_playlist(
                "  深夜无损精选  ",
                "个人珍藏",
                &[t1.clone(), t1.clone(), t2.clone()],
            )
            .unwrap();
        assert_eq!(created.summary.name, "深夜无损精选");
        assert_eq!(created.summary.track_count, 2);
        assert_eq!(created.summary.total_duration_secs, 504.0);
        assert_eq!(
            created.summary.cover_url.as_deref(),
            Some("https://img.example/2.jpg")
        );

        let added = store
            .add_tracks_to_playlist(&created.summary.id, &[t2.clone(), t3.clone()])
            .unwrap()
            .unwrap();
        assert_eq!(added.tracks.len(), 3);

        let reordered = store
            .reorder_playlist_track(&created.summary.id, 2, 0)
            .unwrap()
            .unwrap();
        let ids: Vec<&str> = reordered.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["kw_3", "kw_1", "kw_2"]);

        let renamed = store
            .update_playlist(&created.summary.id, Some("深夜编码歌单"), None)
            .unwrap()
            .unwrap();
        assert_eq!(renamed.summary.name, "深夜编码歌单");

        let removed = store
            .remove_playlist_track(&created.summary.id, 1)
            .unwrap()
            .unwrap();
        assert_eq!(removed.tracks.len(), 2);

        // Play history increments play_count & orders most-recent-first
        store.record_play_history(&t1).unwrap();
        store.record_play_history(&t2).unwrap();
        store.record_play_history(&t1).unwrap();
        let hist = store.list_play_history(20);
        assert_eq!(hist.len(), 2);
        assert_eq!(hist[0].track.id, "kw_1");
        assert_eq!(hist[0].play_count, 2);

        // Search history & lyric offsets & player session
        store.record_search_query("  周杰伦  ").unwrap();
        store.record_search_query("坂本龙一").unwrap();
        let searches = store.list_search_history();
        assert_eq!(searches, vec!["坂本龙一", "周杰伦"]);
        store.remove_search_query("坂本龙一").unwrap();
        assert_eq!(store.list_search_history(), vec!["周杰伦"]);

        assert_eq!(store.set_lyric_offset_ms("kw_1", -500).unwrap(), -500);
        assert_eq!(store.get_lyric_offset_ms("kw_1"), -500);
        assert_eq!(store.set_lyric_offset_ms("kw_1", 0).unwrap(), 0);
        assert_eq!(store.get_lyric_offset_ms("kw_1"), 0);

        store
            .save_player_session(&PersistedPlayerSession {
                track: Some(t2.clone()),
                queue: vec![t1.clone(), t2.clone()],
                queue_index: 1,
                progress: 88.5,
                duration: 270.0,
                volume: 0.72,
                play_mode: crate::models::PlayMode::Shuffle,
            })
            .unwrap();

        let reopened = Storage::open(&db, dir.path().join("dl")).unwrap();
        let sess = reopened.load_player_session().expect("persisted session");
        assert_eq!(sess.track.as_ref().map(|t| t.id.as_str()), Some("kw_2"));
        assert_eq!(sess.queue.len(), 2);
        assert_eq!(sess.queue_index, 1);
        assert_eq!(sess.progress, 88.5);
        assert_eq!(sess.play_mode, crate::models::PlayMode::Shuffle);

        assert!(reopened.delete_playlist(&created.summary.id).unwrap());
        assert!(reopened.list_playlists().is_empty());
    }
}

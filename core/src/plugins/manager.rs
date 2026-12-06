use crate::models::{
    format_play_time, now_millis, CollectionDetail, CollectionSummary, LyricBundle, Platform,
    PluginSummary, Quality, QualityInfo, ServerEvent, Track,
};
use crate::plugins::manifest::{read_plugin_archive, PluginManifest, PluginPackage};
use crate::plugins::worker::{invoke_plugin_isolated, PluginLogEntry};
use crate::storage::{Storage, StoredPluginRecord};
use crate::sync_util::RwLockExt;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, RwLock};
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub struct PluginPlaybackResolution {
    pub url: String,
    pub headers: HashMap<String, String>,
    pub quality: Quality,
    pub source_label: String,
}

#[derive(Debug, Clone)]
struct LoadedPlugin {
    package: PluginPackage,
    enabled: bool,
    status: String,
    error: Option<String>,
    updated_at: i64,
    logs: VecDeque<PluginLogEntry>,
}

pub struct PluginManager {
    storage: Arc<Storage>,
    events: broadcast::Sender<ServerEvent>,
    plugins: RwLock<HashMap<String, LoadedPlugin>>,
}

impl PluginManager {
    pub fn new(storage: Arc<Storage>, events: broadcast::Sender<ServerEvent>) -> Arc<Self> {
        let mgr = Arc::new(Self {
            storage,
            events,
            plugins: RwLock::new(HashMap::new()),
        });
        mgr.restore_from_storage();
        mgr
    }

    pub fn restore_from_storage(&self) {
        let stored = self.storage.list_plugin_records();
        let mut map = self.plugins.write_or_recover();
        map.clear();
        for rec in stored {
            match read_plugin_archive(&rec.archive_bytes) {
                Ok(pkg) => {
                    let status = if rec.enabled { "enabled" } else { "disabled" }.to_string();
                    map.insert(
                        pkg.manifest.id.clone(),
                        LoadedPlugin {
                            package: pkg,
                            enabled: rec.enabled,
                            status,
                            error: None,
                            updated_at: rec.updated_at,
                            logs: VecDeque::with_capacity(64),
                        },
                    );
                }
                Err(err) => {
                    tracing::warn!(plugin_id = %rec.id, error = %err, "failed restoring plugin archive");
                }
            }
        }
    }

    pub fn list_summaries(&self) -> Vec<PluginSummary> {
        let map = self.plugins.read_or_recover();
        let mut out: Vec<PluginSummary> = map
            .values()
            .map(|p| {
                let has_cred = self
                    .storage
                    .get_plugin_credential(&p.package.manifest.id)
                    .is_some();
                PluginSummary {
                    id: p.package.manifest.id.clone(),
                    name: p.package.manifest.name.clone(),
                    version: p.package.manifest.version.clone(),
                    description: p.package.manifest.description.clone(),
                    author: p.package.manifest.author.clone(),
                    api_version: p.package.manifest.api_version,
                    capabilities: p.package.manifest.capabilities.clone(),
                    network_domains: p.package.manifest.network_domains.clone(),
                    has_auth: p.package.manifest.authentication.is_some(),
                    auth_type: p
                        .package
                        .manifest
                        .authentication
                        .as_ref()
                        .map(|a| a.auth_type.clone()),
                    has_credential: has_cred,
                    enabled: p.enabled,
                    status: p.status.clone(),
                    error: p.error.clone(),
                    archive_sha256: p.package.archive_sha256.clone(),
                    updated_at: p.updated_at,
                }
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn diagnostics(&self, plugin_id: &str) -> Vec<String> {
        let map = self.plugins.read_or_recover();
        let Some(p) = map.get(plugin_id) else {
            return vec![format!("Plugin not installed: {plugin_id}")];
        };
        let mut lines = vec![format!(
            "{} · v{} · API {} · {}",
            p.package.manifest.id,
            p.package.manifest.version,
            p.package.manifest.api_version,
            p.status
        )];
        lines.push(format!("SHA-256: {}", p.package.archive_sha256));
        lines.push(format!(
            "Capabilities: {}",
            p.package.manifest.capabilities.join(", ")
        ));
        lines.push(format!(
            "Network Domains: {}",
            if p.package.manifest.network_domains.is_empty() {
                "(none)".into()
            } else {
                p.package.manifest.network_domains.join(", ")
            }
        ));
        if let Some(ref err) = p.error {
            lines.push(format!("Last error: {err}"));
        }
        for entry in &p.logs {
            lines.push(format!("[{}] {}", entry.level, entry.message));
        }
        lines
    }

    pub async fn install_archive(&self, archive_bytes: Vec<u8>) -> Result<PluginSummary, String> {
        let pkg = read_plugin_archive(&archive_bytes)?;

        // Handshake-validate exported methods inside the isolated QuickJS worker
        let validation = invoke_plugin_isolated(
            &pkg.manifest,
            &pkg.script,
            "__validate",
            json!([]),
            self.storage.clone(),
            None,
        )
        .await?;
        let exported: Vec<String> = validation
            .value
            .as_array()
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        if exported.is_empty() {
            return Err("Plugin exports no callable methods on globalThis.meloxPlugin".into());
        }

        let id = pkg.manifest.id.clone();
        let should_clear_credential = {
            let map = self.plugins.read_or_recover();
            map.get(&id)
                .map(|existing| existing.package.archive_sha256 != pkg.archive_sha256)
                .unwrap_or(false)
        };
        if should_clear_credential {
            let _ = self.storage.delete_plugin_credential(&id);
        }

        let now = now_millis();
        let stored = StoredPluginRecord {
            id: id.clone(),
            manifest_json: pkg.manifest_json.clone(),
            archive_bytes,
            archive_sha256: pkg.archive_sha256.clone(),
            enabled: true,
            updated_at: now,
        };
        self.storage
            .upsert_plugin_record(&stored)
            .map_err(|e| e.to_string())?;

        {
            let mut map = self.plugins.write_or_recover();
            let mut logs = VecDeque::with_capacity(64);
            for l in validation.logs {
                logs.push_back(l);
            }
            map.insert(
                id.clone(),
                LoadedPlugin {
                    package: pkg,
                    enabled: true,
                    status: "enabled".into(),
                    error: None,
                    updated_at: now,
                    logs,
                },
            );
        }
        let _ = self.events.send(ServerEvent::PluginsUpdated);
        self.list_summaries()
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "Installed plugin missing".into())
    }

    pub fn set_enabled(&self, plugin_id: &str, enabled: bool) -> Result<bool, String> {
        let ok = self
            .storage
            .set_plugin_enabled(plugin_id, enabled)
            .map_err(|e| e.to_string())?;
        if ok {
            let mut map = self.plugins.write_or_recover();
            if let Some(entry) = map.get_mut(plugin_id) {
                entry.enabled = enabled;
                entry.status = if enabled { "enabled" } else { "disabled" }.into();
                if enabled {
                    entry.error = None;
                }
            }
            let _ = self.events.send(ServerEvent::PluginsUpdated);
        }
        Ok(ok)
    }

    pub fn uninstall(&self, plugin_id: &str) -> Result<bool, String> {
        let ok = self
            .storage
            .delete_plugin_record(plugin_id)
            .map_err(|e| e.to_string())?;
        if ok {
            self.plugins.write_or_recover().remove(plugin_id);
            let _ = self.events.send(ServerEvent::PluginsUpdated);
        }
        Ok(ok)
    }

    pub fn set_credential(&self, plugin_id: &str, token: Option<&str>) -> Result<bool, String> {
        if !self.plugins.read_or_recover().contains_key(plugin_id) {
            return Ok(false);
        }
        match token.map(str::trim).filter(|s| !s.is_empty()) {
            Some(tok) => {
                let secret = json!({ "token": tok }).to_string();
                self.storage
                    .set_plugin_credential(plugin_id, &secret)
                    .map_err(|e| e.to_string())?;
            }
            None => {
                self.storage
                    .delete_plugin_credential(plugin_id)
                    .map_err(|e| e.to_string())?;
            }
        }
        let _ = self.events.send(ServerEvent::PluginsUpdated);
        Ok(true)
    }

    fn enabled_with_capability(&self, capability: &str) -> Vec<PluginPackage> {
        let map = self.plugins.read_or_recover();
        let mut pkgs: Vec<PluginPackage> = map
            .values()
            .filter(|p| {
                p.enabled
                    && p.package
                        .manifest
                        .capabilities
                        .iter()
                        .any(|c| c == capability)
            })
            .map(|p| p.package.clone())
            .collect();
        pkgs.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        pkgs
    }

    fn get_enabled_package(&self, plugin_id: &str, capability: &str) -> Option<PluginPackage> {
        let map = self.plugins.read_or_recover();
        map.get(plugin_id)
            .filter(|p| {
                p.enabled
                    && p.package
                        .manifest
                        .capabilities
                        .iter()
                        .any(|c| c == capability)
            })
            .map(|p| p.package.clone())
    }

    fn read_token(&self, plugin_id: &str) -> Option<String> {
        let raw = self.storage.get_plugin_credential(plugin_id)?;
        let val: Value = serde_json::from_str(&raw).ok()?;
        val.get("token").and_then(|v| v.as_str()).map(String::from)
    }

    async fn call_plugin(
        &self,
        pkg: &PluginPackage,
        method: &str,
        args: Value,
    ) -> Result<Value, String> {
        let token = self.read_token(&pkg.manifest.id);
        let result = invoke_plugin_isolated(
            &pkg.manifest,
            &pkg.script,
            method,
            args,
            self.storage.clone(),
            token,
        )
        .await;
        match result {
            Ok(exec) => {
                let mut map = self.plugins.write_or_recover();
                if let Some(entry) = map.get_mut(&pkg.manifest.id) {
                    for l in exec.logs {
                        if entry.logs.len() >= 100 {
                            entry.logs.pop_front();
                        }
                        entry.logs.push_back(l);
                    }
                    entry.error = None;
                }
                Ok(exec.value)
            }
            Err(err) => {
                let mut map = self.plugins.write_or_recover();
                if let Some(entry) = map.get_mut(&pkg.manifest.id) {
                    entry.error = Some(err.clone());
                }
                Err(err)
            }
        }
    }

    pub async fn search_all(&self, query: &str, page: u32, page_size: u32) -> Vec<Track> {
        let pkgs = self.enabled_with_capability("search");
        if pkgs.is_empty() {
            return Vec::new();
        }
        let mut all = Vec::new();
        for pkg in pkgs {
            if let Ok(val) = self
                .call_plugin(
                    &pkg,
                    "search",
                    json!([query, page.max(1), page_size.clamp(1, 50)]),
                )
                .await
            {
                all.extend(parse_plugin_tracks(&pkg.manifest, &val));
            }
        }
        all
    }

    pub async fn resolve_playback(
        &self,
        track: &Track,
        quality: Quality,
    ) -> Result<PluginPlaybackResolution, String> {
        let plugin_id = track
            .plugin_id
            .as_deref()
            .ok_or_else(|| "Track missing plugin_id".to_string())?;
        let pkg = self
            .get_enabled_package(plugin_id, "playback")
            .ok_or_else(|| {
                format!("Plugin {plugin_id} is not enabled or lacks playback capability")
            })?;
        let quality_str = to_plugin_quality(quality);
        let track_arg = json!({
            "id": track.songmid,
            "title": track.name,
            "artists": [{ "name": track.singer }],
            "durationMs": (track.duration_secs * 1000.0) as u64,
        });
        let val = self
            .call_plugin(&pkg, "playback", json!([track_arg, quality_str]))
            .await?;
        parse_playback_resolution(&pkg.manifest, &val, quality)
            .ok_or_else(|| "Plugin returned no playable progressive audio URL".into())
    }

    pub async fn resolve_fallback(
        &self,
        track: &Track,
        quality: Quality,
        mut on_attempt: impl FnMut(&str),
    ) -> Option<PluginPlaybackResolution> {
        if !track.source.is_built_in_online() {
            return None;
        }
        let pkgs = self.enabled_with_capability("resolver");
        if pkgs.is_empty() {
            return None;
        }
        let quality_str = to_plugin_quality(quality);
        let track_arg = json!({
            "id": track.songmid,
            "source": track.source.as_str(),
            "title": track.name,
            "artists": [{ "name": track.singer }],
            "album": track.album_name,
            "durationMs": (track.duration_secs * 1000.0) as u64,
        });
        for pkg in pkgs {
            on_attempt(&pkg.manifest.name);
            if let Ok(val) = self
                .call_plugin(&pkg, "resolveFallback", json!([track_arg, quality_str]))
                .await
            {
                if let Some(res) = parse_playback_resolution(&pkg.manifest, &val, quality) {
                    return Some(res);
                }
            }
        }
        None
    }

    pub async fn fetch_lyrics(&self, track: &Track) -> LyricBundle {
        let Some(plugin_id) = track.plugin_id.as_deref() else {
            return LyricBundle::default();
        };
        let Some(pkg) = self.get_enabled_package(plugin_id, "lyrics") else {
            return LyricBundle::default();
        };
        let track_arg = json!({
            "id": track.songmid,
            "title": track.name,
            "artists": [{ "name": track.singer }],
        });
        let Ok(val) = self.call_plugin(&pkg, "lyrics", json!([track_arg])).await else {
            return LyricBundle::default();
        };
        parse_plugin_lyrics(&val)
    }

    pub async fn home_collections(&self) -> Vec<CollectionSummary> {
        let mut out = Vec::new();
        for pkg in self.enabled_with_capability("playlists") {
            if let Ok(val) = self.call_plugin(&pkg, "playlists", json!([1, 12])).await {
                out.extend(parse_plugin_collections(&pkg.manifest, "playlist", &val));
            }
        }
        for pkg in self.enabled_with_capability("rankings") {
            if let Ok(val) = self.call_plugin(&pkg, "rankings", json!([1, 8])).await {
                out.extend(parse_plugin_collections(&pkg.manifest, "ranking", &val));
            }
        }
        out
    }

    pub async fn collection_detail(
        &self,
        plugin_id: &str,
        kind: &str,
        collection_id: &str,
    ) -> Result<CollectionDetail, String> {
        let (cap, method) = match kind {
            "ranking" => ("rankings", "rankingDetail"),
            _ => ("playlists", "playlistDetail"),
        };
        let pkg = self
            .get_enabled_package(plugin_id, cap)
            .ok_or_else(|| format!("Plugin {plugin_id} lacks {cap} capability"))?;
        let val = self
            .call_plugin(&pkg, method, json!([collection_id, 1, 100]))
            .await?;
        let summary_val = val.get("summary").unwrap_or(&val);
        let title = summary_val
            .get("title")
            .or_else(|| summary_val.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Playlist")
            .to_string();
        let description = summary_val
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let cover_url = summary_val
            .get("artworkUrl")
            .or_else(|| summary_val.get("coverUrl"))
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .map(String::from);
        let tracks_val = val.get("tracks").unwrap_or(&val);
        let tracks = parse_plugin_tracks(&pkg.manifest, tracks_val);
        let summary = CollectionSummary {
            id: collection_id.to_string(),
            source: pkg.manifest.id.clone(),
            kind: kind.to_string(),
            title,
            subtitle: pkg.manifest.name.clone(),
            cover_url,
            track_count: Some(tracks.len() as u32),
            play_count: None,
            plugin_id: Some(pkg.manifest.id.clone()),
        };
        Ok(CollectionDetail {
            summary,
            description,
            tracks,
        })
    }
}

fn to_plugin_quality(q: Quality) -> &'static str {
    match q {
        Quality::Flac24Bit => "hiResolution",
        Quality::Flac => "lossless",
        Quality::Mp3320k => "high",
        Quality::Mp3128k => "standard",
    }
}

fn from_plugin_quality(raw: Option<&str>, fallback: Quality) -> Quality {
    match raw.unwrap_or("").to_ascii_lowercase().as_str() {
        "hiresolution" | "hires" | "master" | "flac24bit" => Quality::Flac24Bit,
        "lossless" | "flac" => Quality::Flac,
        "high" | "320k" => Quality::Mp3320k,
        "standard" | "128k" => Quality::Mp3128k,
        _ => fallback,
    }
}

fn parse_playback_resolution(
    manifest: &PluginManifest,
    val: &Value,
    requested: Quality,
) -> Option<PluginPlaybackResolution> {
    let url = val.get("url").and_then(|v| v.as_str())?.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    // Reject HLS/DASH/DRM per MeloX plugin SDK progressive-audio policy
    let lower = url.to_ascii_lowercase();
    if lower.contains(".m3u8") || lower.contains(".mpd") {
        return None;
    }
    if val
        .get("type")
        .and_then(|v| v.as_str())
        .map(|t| matches!(t, "unavailable" | "previewOnly" | "drm" | "hls" | "dash"))
        .unwrap_or(false)
    {
        return None;
    }
    let mut headers = HashMap::new();
    if let Some(obj) = val.get("headers").and_then(|v| v.as_object()) {
        for (k, v) in obj {
            if let Some(s) = v.as_str() {
                headers.insert(k.clone(), s.to_string());
            }
        }
    }
    let quality = from_plugin_quality(val.get("quality").and_then(|v| v.as_str()), requested);
    Some(PluginPlaybackResolution {
        url: url.to_string(),
        headers,
        quality,
        source_label: format!("plugin:{}", manifest.name),
    })
}

fn parse_plugin_tracks(manifest: &PluginManifest, val: &Value) -> Vec<Track> {
    let items = val
        .get("items")
        .and_then(|v| v.as_array())
        .or_else(|| val.as_array())
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(raw_id) = item
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let title = item
            .get("title")
            .or_else(|| item.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        if title.is_empty() {
            continue;
        }
        let singer = item
            .get("artists")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| {
                        a.get("name")
                            .and_then(|n| n.as_str())
                            .or_else(|| a.as_str())
                    })
                    .collect::<Vec<_>>()
                    .join("、")
            })
            .or_else(|| {
                item.get("artist")
                    .and_then(|v| v.as_str())
                    .map(String::from)
            })
            .unwrap_or_default();
        let album_name = item
            .get("album")
            .and_then(|v| {
                v.as_str()
                    .or_else(|| v.get("title").and_then(|t| t.as_str()))
                    .or_else(|| v.get("name").and_then(|t| t.as_str()))
            })
            .unwrap_or("")
            .to_string();
        let duration_secs = item
            .get("durationMs")
            .and_then(|v| v.as_f64())
            .map(|ms| ms / 1000.0)
            .unwrap_or(0.0);
        let pic_url = item
            .get("artworkUrl")
            .or_else(|| item.get("coverUrl"))
            .and_then(|v| v.as_str())
            .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
            .map(String::from);

        out.push(Track {
            id: format!("{}::{}", manifest.id, raw_id),
            source: Platform::Plugin,
            songmid: raw_id.to_string(),
            name: title,
            singer,
            album_name,
            album_id: String::new(),
            interval: format_play_time(duration_secs),
            duration_secs,
            pic_url,
            qualities: vec![QualityInfo {
                quality: Quality::Flac,
                size: None,
                hash: None,
            }],
            hash: None,
            copyright_id: None,
            str_media_mid: None,
            song_id: Some(raw_id.to_string()),
            lrc_url: None,
            local_path: None,
            plugin_id: Some(manifest.id.clone()),
        });
    }
    out
}

fn parse_plugin_collections(
    manifest: &PluginManifest,
    kind: &str,
    val: &Value,
) -> Vec<CollectionSummary> {
    let items = val
        .get("items")
        .and_then(|v| v.as_array())
        .or_else(|| val.as_array())
        .cloned()
        .unwrap_or_default();
    items
        .into_iter()
        .filter_map(|item| {
            let id = item.get("id").and_then(|v| v.as_str())?.to_string();
            let title = item
                .get("title")
                .or_else(|| item.get("name"))
                .and_then(|v| v.as_str())?
                .to_string();
            let cover_url = item
                .get("artworkUrl")
                .or_else(|| item.get("coverUrl"))
                .and_then(|v| v.as_str())
                .filter(|s| s.starts_with("http://") || s.starts_with("https://"))
                .map(String::from);
            let track_count = item
                .get("trackCount")
                .and_then(|v| v.as_u64())
                .map(|n| n as u32);
            Some(CollectionSummary {
                id,
                source: manifest.id.clone(),
                kind: kind.to_string(),
                title,
                subtitle: manifest.name.clone(),
                cover_url,
                track_count,
                play_count: None,
                plugin_id: Some(manifest.id.clone()),
            })
        })
        .collect()
}

fn parse_plugin_lyrics(val: &Value) -> LyricBundle {
    let Some(lines) = val.get("lines").and_then(|v| v.as_array()) else {
        return LyricBundle::default();
    };
    let mut main_lrc = String::new();
    let mut trans_lrc = String::new();
    for line in lines {
        let time_ms = line.get("timeMs").and_then(|v| v.as_u64()).unwrap_or(0);
        let text = line
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if text.is_empty() {
            continue;
        }
        let min = time_ms / 60_000;
        let sec = (time_ms % 60_000) / 1000;
        let cs = (time_ms % 1000) / 10;
        let tag = format!("[{min:02}:{sec:02}.{cs:02}]");
        main_lrc.push_str(&format!("{tag}{text}\n"));
        if let Some(tr) = line
            .get("translation")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
        {
            trans_lrc.push_str(&format!("{tag}{tr}\n"));
        }
    }
    LyricBundle {
        lyric: main_lrc,
        tlyric: trans_lrc,
        rlyric: String::new(),
        lxlyric: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::manifest::tests::build_test_zip;

    #[tokio::test]
    async fn installs_and_invokes_melox_plugin_search_and_playback() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(
            Storage::open(&dir.path().join("db.sqlite"), dir.path().to_path_buf()).unwrap(),
        );
        let (tx, _) = broadcast::channel(16);
        let mgr = PluginManager::new(storage, tx);

        let manifest = r#"{
            "id": "plugin:demo.tone",
            "name": "Demo Tone",
            "version": "1.0.0",
            "description": "Unit test plugin",
            "author": "1Music",
            "apiVersion": 1,
            "entry": "index.js",
            "capabilities": ["search", "playback", "resolver"],
            "networkDomains": []
        }"#;
        let script = r#"
            globalThis.meloxPlugin = {
              async search(q, page, size, host) {
                host.log.info('searching ' + q);
                await host.storage.set('last_q', q);
                const saved = await host.storage.get('last_q');
                return {
                  items: [{ id: 'tone-1', title: 'Test ' + saved, artists: [{ name: 'Synth' }], durationMs: 180000 }],
                  page, pageSize: size, hasMore: false
                };
              },
              async playback(track, quality) {
                return { type: 'stream', url: 'https://cdn.example.com/' + track.id + '.flac', quality };
              },
              async resolveFallback(track, quality) {
                return { type: 'stream', url: 'https://cdn.example.com/fallback/' + track.id + '.mp3', quality: 'high' };
              }
            };
        "#;
        let zip = build_test_zip(manifest, script);
        let summary = mgr.install_archive(zip).await.unwrap();
        assert_eq!(summary.id, "plugin:demo.tone");
        assert!(summary.enabled);

        let tracks = mgr.search_all("hello", 1, 10).await;
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].name, "Test hello");
        assert_eq!(tracks[0].source, Platform::Plugin);

        let resolved = mgr
            .resolve_playback(&tracks[0], Quality::Flac)
            .await
            .unwrap();
        assert_eq!(resolved.url, "https://cdn.example.com/tone-1.flac");
        assert_eq!(resolved.quality, Quality::Flac);

        let wy_track = crate::resolvers::protocol::make_test_track("22676167");
        let fb = mgr
            .resolve_fallback(&wy_track, Quality::Flac, |_| {})
            .await
            .unwrap();
        assert_eq!(fb.url, "https://cdn.example.com/fallback/22676167.mp3");
        assert_eq!(fb.quality, Quality::Mp3320k);
    }
}

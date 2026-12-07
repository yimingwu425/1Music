pub mod health;
pub mod sandbox;
pub mod sync;

use crate::models::{
    now_millis, Platform, PlaybackFailure, Quality, RepoSyncSummary, ServerEvent,
    SourceScriptSummary, SourceSyncSnapshot, Track,
};
use crate::platforms;
use crate::sources::health::{HealthEngine, ResolvedAudio};
use crate::sources::sandbox::ScriptSandbox;
use crate::sources::sync::{sync_single_repo, SOURCE_REPOS};
use crate::storage::Storage;
use crate::sync_util::RwLockExt;
use futures_util::future::join_all;
use reqwest::Client;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use tokio::sync::{broadcast, Mutex, Semaphore};

pub struct SourceManager {
    client: Client,
    storage: Arc<Storage>,
    events: broadcast::Sender<ServerEvent>,
    health: Arc<HealthEngine>,
    sandboxes: RwLock<Vec<Arc<ScriptSandbox>>>,
    snapshot: RwLock<SourceSyncSnapshot>,
    sync_lock: Mutex<()>,
}

impl SourceManager {
    pub fn new(
        client: Client,
        storage: Arc<Storage>,
        events: broadcast::Sender<ServerEvent>,
    ) -> Arc<Self> {
        let health = Arc::new(HealthEngine::new(storage.clone()));
        let empty_by_plat: HashMap<String, usize> = Platform::ALL
            .iter()
            .map(|p| (p.as_str().to_string(), 0))
            .collect();
        Arc::new(Self {
            client,
            storage,
            events,
            health,
            sandboxes: RwLock::new(Vec::new()),
            snapshot: RwLock::new(SourceSyncSnapshot {
                state: "idle".into(),
                total_scripts: 0,
                healthy_sources: 0,
                healthy_by_platform: empty_by_plat,
                last_sync_at: None,
                message: "Initializing sources".into(),
                repos: Vec::new(),
            }),
            sync_lock: Mutex::new(()),
        })
    }

    pub fn snapshot(&self) -> SourceSyncSnapshot {
        self.snapshot.read_or_recover().clone()
    }

    pub fn list_summaries(&self) -> Vec<SourceScriptSummary> {
        let scripts = self.storage.list_source_scripts();
        let health_map = self.health.snapshot_map();
        let now = now_millis();

        scripts
            .into_iter()
            .map(|s| {
                let mut healthy_platforms = Vec::new();
                let mut scores = Vec::new();
                for &p in &s.declared_platforms {
                    if let Some(h) = health_map.get(&(s.id.clone(), p)) {
                        scores.push(h.score);
                        if h.score >= 55.0 && h.cooldown_until <= now && h.last_ok_at.is_some() {
                            healthy_platforms.push(p);
                        }
                    }
                }
                let avg_score = if scores.is_empty() {
                    50.0
                } else {
                    scores.iter().sum::<f32>() / scores.len() as f32
                };
                SourceScriptSummary {
                    id: s.id,
                    name: s.name,
                    version: s.version,
                    author: s.author,
                    description: s.description,
                    sync_repo: s.sync_repo,
                    declared_platforms: s.declared_platforms,
                    init_error: s.init_error,
                    healthy_platforms,
                    avg_score,
                    enabled: s.enabled,
                    origin: s.origin,
                }
            })
            .collect()
    }

    fn emit_snapshot(&self) {
        let snap = self.snapshot();
        let _ = self.events.send(ServerEvent::Sources(snap));
    }

    fn refresh_counts(
        &self,
        state: Option<&str>,
        message: Option<String>,
        repos: Option<Vec<RepoSyncSummary>>,
    ) {
        let sandboxes = self.sandboxes.read_or_recover().clone();
        let total_scripts = self
            .storage
            .list_source_scripts()
            .into_iter()
            .filter(|s| s.enabled)
            .count();
        let (healthy_sources, healthy_by_platform) = self.health.count_healthy_summary(&sandboxes);
        {
            let mut snap = self.snapshot.write_or_recover();
            if let Some(st) = state {
                snap.state = st.to_string();
            }
            if let Some(msg) = message {
                snap.message = msg;
            }
            if let Some(r) = repos {
                snap.repos = r;
            }
            snap.total_scripts = total_scripts;
            snap.healthy_sources = healthy_sources;
            snap.healthy_by_platform = healthy_by_platform;
        }
        self.emit_snapshot();
    }

    pub async fn load_cached_sandboxes(&self) {
        let mut enabled_records: Vec<_> = self
            .storage
            .list_source_scripts()
            .into_iter()
            .filter(|r| r.enabled)
            .collect();
        // Keep explicitly imported scripts ahead of synced copies during deduplication.
        enabled_records.sort_by_key(|r| r.origin != "imported");

        let mut seen_hashes = std::collections::HashSet::new();
        let mut seen_normalized = std::collections::HashSet::new();
        let records: Vec<_> = enabled_records
            .into_iter()
            .filter(|r| {
                let raw_key = if r.content_hash.trim().is_empty() {
                    r.id.clone()
                } else {
                    r.content_hash.clone()
                };
                let norm_key = crate::sources::sync::normalized_script_hash(&r.script);
                let raw_new = seen_hashes.insert(raw_key);
                let norm_new = seen_normalized.insert(norm_key);
                raw_new && norm_new
            })
            .collect();
        let total_records = records.len();
        let sem = Arc::new(Semaphore::new(6));
        let futs = records.into_iter().map(|rec| {
            let client = self.client.clone();
            let storage = self.storage.clone();
            let sem_clone = sem.clone();
            async move {
                let _permit = sem_clone.acquire_owned().await.ok()?;
                let id = rec.id.clone();
                match ScriptSandbox::load(rec, client).await {
                    Ok(sb) => {
                        let plats = sb.declared_platforms();
                        let _ = storage.update_source_capabilities(&id, &plats, None);
                        Some(sb)
                    }
                    Err(err) => {
                        tracing::warn!(source_id = %id, error = %err, "sandbox init failed");
                        let _ = storage.update_source_capabilities(&id, &[], Some(&err));
                        None
                    }
                }
            }
        });
        let loaded: Vec<Arc<ScriptSandbox>> = join_all(futs).await.into_iter().flatten().collect();
        let loaded_count = loaded.len();
        *self.sandboxes.write_or_recover() = loaded;
        tracing::info!(
            total_records,
            loaded_count,
            "loaded cached source sandboxes"
        );
        self.refresh_counts(None, None, None);
    }

    pub async fn import_custom_script(
        &self,
        filename: &str,
        script: String,
    ) -> Result<SourceScriptSummary, String> {
        let trimmed = script.trim();
        if trimmed.is_empty() {
            return Err("Script content is empty".into());
        }
        if trimmed.len() > 2 * 1024 * 1024 {
            return Err("Script exceeds 2 MiB limit".into());
        }
        let fallback_name = filename.trim().trim_end_matches(".js").trim();
        let fallback_name = if fallback_name.is_empty() {
            "Custom LX Script"
        } else {
            fallback_name
        };
        let meta = crate::sources::sync::parse_script_header(trimmed, fallback_name);
        let content_hash = crate::sources::sync::sha256_hex(trimmed);
        let id = format!("custom_{}", &content_hash[..12]);
        let record = crate::models::SourceScriptRecord {
            id: id.clone(),
            name: meta.name,
            version: meta.version,
            author: meta.author,
            description: meta.description,
            sync_repo: "local-import".into(),
            sync_path: format!("custom/{id}.js"),
            content_hash,
            script: trimmed.to_string(),
            updated_at: now_millis(),
            declared_platforms: Vec::new(),
            init_error: None,
            enabled: true,
            origin: "imported".into(),
        };

        // Validate script inside QuickJS sandbox before persisting
        let sb = ScriptSandbox::load(record.clone(), self.client.clone()).await?;
        let mut persisted = record;
        persisted.declared_platforms = sb.declared_platforms();
        let _lock = self.sync_lock.lock().await;
        self.storage
            .upsert_source_script(&persisted)
            .map_err(|e| e.to_string())?;
        self.load_cached_sandboxes().await;

        self.list_summaries()
            .into_iter()
            .find(|s| s.id == id)
            .ok_or_else(|| "Imported script could not be loaded".into())
    }

    pub async fn set_script_enabled(&self, id: &str, enabled: bool) -> Result<bool, String> {
        let _lock = self.sync_lock.lock().await;
        let updated = self
            .storage
            .set_source_script_enabled(id, enabled)
            .map_err(|e| e.to_string())?;
        if updated {
            self.load_cached_sandboxes().await;
        }
        Ok(updated)
    }

    pub async fn delete_script(&self, id: &str) -> Result<bool, String> {
        let _lock = self.sync_lock.lock().await;
        let deleted = self
            .storage
            .delete_source_script(id)
            .map_err(|e| e.to_string())?;
        if deleted {
            self.load_cached_sandboxes().await;
        }
        Ok(deleted)
    }

    pub async fn sync_and_probe(self: &Arc<Self>, force_probe: bool) -> SourceSyncSnapshot {
        let _lock = self.sync_lock.lock().await;
        tracing::info!(force_probe, "starting source repo sync and health probe");
        self.refresh_counts(
            Some("syncing"),
            Some("Syncing sources from 3 GitHub repositories…".into()),
            None,
        );

        let futs = SOURCE_REPOS
            .iter()
            .map(|spec| sync_single_repo(&self.client, &self.storage, spec));
        let repos = join_all(futs).await;

        self.load_cached_sandboxes().await;

        {
            let mut snap = self.snapshot.write_or_recover();
            snap.last_sync_at = Some(now_millis());
        }
        self.refresh_counts(
            Some("probing"),
            Some("Probing source availability…".into()),
            Some(repos),
        );

        self.warmup_probes(force_probe).await;

        let sandboxes_snapshot = self.sandboxes.read_or_recover().clone();
        let total_loaded = sandboxes_snapshot.len();
        let (healthy, _) = self.health.count_healthy_summary(&sandboxes_snapshot);
        let final_state = if total_loaded > 0 { "ready" } else { "error" };
        let msg = if healthy > 0 {
            format!("{healthy} healthy sources ready ({total_loaded} loaded)")
        } else if total_loaded > 0 {
            format!("{total_loaded} sources synced; probing continues lazily on play")
        } else {
            "Failed to sync music sources from GitHub".into()
        };
        tracing::info!(
            state = final_state,
            healthy_sources = healthy,
            total_loaded,
            "completed source sync and warmup probes"
        );
        self.refresh_counts(Some(final_state), Some(msg), None);
        self.snapshot()
    }

    pub async fn warmup_probes(&self, force: bool) {
        let sandboxes = self.sandboxes.read_or_recover().clone();
        if sandboxes.is_empty() {
            return;
        }
        let now = now_millis();

        // Collect all (platform, sandbox, quality) probe pairs first so we probe ALL loaded
        // sandboxes instead of truncating at 6 and leaving dead scripts unprobed.
        type ProbeTarget = (Arc<ScriptSandbox>, Quality);
        let mut platform_targets: Vec<(Platform, Vec<ProbeTarget>)> = Vec::new();
        for platform in Platform::ALL {
            let mut candidates: Vec<ProbeTarget> = Vec::new();
            let mut seen_ids = std::collections::HashSet::new();
            for &q in [
                Quality::Mp3128k,
                Quality::Mp3320k,
                Quality::Flac,
                Quality::Flac24Bit,
            ]
            .iter()
            {
                for sb in self.health.rank_candidates(&sandboxes, platform, q) {
                    if !seen_ids.insert(sb.record.id.clone()) {
                        continue;
                    }
                    if !force {
                        let h = self.health.get(&sb.record.id, platform);
                        let in_cooldown = h.cooldown_until > now;
                        if self.health.is_freshly_healthy(&sb.record.id, platform) || in_cooldown {
                            continue;
                        }
                    }
                    candidates.push((sb, q));
                }
            }
            if !candidates.is_empty() {
                platform_targets.push((platform, candidates));
            }
        }

        if platform_targets.is_empty() {
            return;
        }

        // Fetch one widely available non-exclusive probe track per platform in parallel.
        let probe_track_futs = platform_targets.iter().map(|(platform, _)| {
            let client = self.client.clone();
            let platform = *platform;
            async move {
                let mut tracks =
                    platforms::search_platform(&client, platform, "海阔天空", 1, 3).await;
                if tracks.is_empty() {
                    tracks = platforms::search_platform(&client, platform, "起风了", 1, 3).await;
                }
                (platform, tracks.into_iter().next())
            }
        });
        let probe_tracks: HashMap<Platform, Track> = join_all(probe_track_futs)
            .await
            .into_iter()
            .filter_map(|(p, t)| {
                if t.is_none() {
                    tracing::warn!(
                        platform = p.as_str(),
                        "warmup probe skipped: search returned no sample track"
                    );
                }
                t.map(|track| (p, track))
            })
            .collect();

        let sem = Arc::new(Semaphore::new(4));
        let mut handles = Vec::new();

        for (platform, candidates) in platform_targets {
            let Some(probe_track) = probe_tracks.get(&platform).cloned() else {
                continue;
            };
            for (sb, probe_quality) in candidates {
                let client = self.client.clone();
                let health = self.health.clone();
                let sem_clone = sem.clone();
                let track = probe_track.clone();

                handles.push(tokio::spawn(async move {
                    let _permit = sem_clone.acquire_owned().await.ok()?;
                    let started = std::time::Instant::now();
                    match sb.resolve_music_url(&track, probe_quality).await {
                        Ok(url) => {
                            match health::verify_audio_url(&client, &url, track.duration_secs).await
                            {
                                Ok(_) => {
                                    let latency = started.elapsed().as_millis() as u32;
                                    health.record_success(&sb.record.id, platform, latency);
                                    tracing::info!(
                                        platform = platform.as_str(),
                                        source = %sb.record.name,
                                        quality = probe_quality.as_str(),
                                        latency_ms = latency,
                                        "warmup probe succeeded"
                                    );
                                }
                                Err(verr) => {
                                    tracing::debug!(
                                        platform = platform.as_str(),
                                        source = %sb.record.name,
                                        quality = probe_quality.as_str(),
                                        detail = %verr.detail,
                                        "warmup probe verification failed"
                                    );
                                    health.record_failure(&sb.record.id, platform, &verr.detail);
                                }
                            }
                        }
                        Err(err) => {
                            tracing::debug!(
                                platform = platform.as_str(),
                                source = %sb.record.name,
                                quality = probe_quality.as_str(),
                                error = %err,
                                "warmup probe resolve failed"
                            );
                            health.record_failure(&sb.record.id, platform, &err);
                        }
                    }
                    Some(())
                }));
            }
        }

        let _ = join_all(handles).await;
        self.refresh_counts(None, None, None);
    }

    pub async fn resolve_audio(
        &self,
        track: &Track,
        preferred_quality: Quality,
        allow_cross_platform: bool,
        on_attempt: impl FnMut(&str) + Send,
    ) -> Result<ResolvedAudio, PlaybackFailure> {
        let sandboxes = self.sandboxes.read_or_recover().clone();
        let result = self
            .health
            .resolve_with_failover(
                &self.client,
                &sandboxes,
                track,
                preferred_quality,
                allow_cross_platform,
                on_attempt,
            )
            .await;
        self.refresh_counts(None, None, None);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::SourceScriptRecord;

    #[tokio::test]
    async fn load_cached_sandboxes_deduplicates_by_content_hash_and_normalized_script() {
        let dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(
            Storage::open(&dir.path().join("db.sqlite"), dir.path().to_path_buf()).unwrap(),
        );
        let (tx, _rx) = broadcast::channel(8);
        let mgr = SourceManager::new(Client::new(), storage.clone(), tx);

        let script_lf = "const { EVENT_NAMES, on, send } = globalThis.lx;\non(EVENT_NAMES.request, () => Promise.resolve('https://cdn.example.test/a.mp3'));\nsend(EVENT_NAMES.inited, { status: true, sources: { kw: { actions: ['musicUrl'], qualitys: ['128k'] } } });\n";
        let script_crlf = script_lf.replace('\n', "\r\n");

        let rec1 = SourceScriptRecord {
            id: "pdone_dup1".into(),
            name: "Huibq_lxmusic源".into(),
            version: "1.0".into(),
            author: "a".into(),
            description: String::new(),
            sync_repo: "pdone/lx-music-source".into(),
            sync_path: "huibq/latest.js".into(),
            content_hash: "hash_lf".into(),
            script: script_lf.into(),
            updated_at: now_millis(),
            declared_platforms: vec![Platform::Kw],
            init_error: None,
            enabled: true,
            origin: "synced".into(),
        };
        let rec2 = SourceScriptRecord {
            id: "wzh_dup2".into(),
            name: "Huibq_lxmusic源".into(),
            version: "1.0".into(),
            author: "a".into(),
            description: String::new(),
            sync_repo: "wzh15802/lxmusic".into(),
            sync_path: "Huibq.js".into(),
            content_hash: "hash_crlf".into(),
            script: script_crlf,
            updated_at: now_millis(),
            declared_platforms: vec![Platform::Kw],
            init_error: None,
            enabled: true,
            origin: "synced".into(),
        };
        let rec3 = SourceScriptRecord {
            id: "custom_dup3".into(),
            name: "Imported Copy".into(),
            version: "1.0".into(),
            author: "a".into(),
            description: String::new(),
            sync_repo: "local-import".into(),
            sync_path: "custom/copy.js".into(),
            content_hash: "hash_lf".into(),
            script: script_lf.into(),
            updated_at: now_millis(),
            declared_platforms: vec![Platform::Kw],
            init_error: None,
            enabled: true,
            origin: "imported".into(),
        };

        storage.upsert_source_script(&rec1).unwrap();
        storage.upsert_source_script(&rec2).unwrap();
        storage.upsert_source_script(&rec3).unwrap();

        mgr.load_cached_sandboxes().await;
        let loaded = mgr.sandboxes.read_or_recover().clone();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].record.id, "custom_dup3");
    }
}

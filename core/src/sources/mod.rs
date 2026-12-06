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

const TARGET_HEALTHY_PER_PLATFORM: usize = 2;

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
        let records: Vec<_> = self
            .storage
            .list_source_scripts()
            .into_iter()
            .filter(|r| r.enabled)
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
        let sem = Arc::new(Semaphore::new(2));
        let mut handles = Vec::new();

        for platform in Platform::ALL {
            if !force {
                let already_healthy = sandboxes
                    .iter()
                    .filter(|sb| self.health.is_freshly_healthy(&sb.record.id, platform))
                    .count();
                if already_healthy >= TARGET_HEALTHY_PER_PLATFORM {
                    tracing::debug!(
                        platform = platform.as_str(),
                        already_healthy,
                        "skipping warmup probe; platform already has healthy sources"
                    );
                    continue;
                }
            }

            let candidates = self
                .health
                .rank_candidates(&sandboxes, platform, Quality::Mp3128k);
            if candidates.is_empty() {
                continue;
            }

            let client = self.client.clone();
            let health = self.health.clone();
            let sem_clone = sem.clone();

            handles.push(tokio::spawn(async move {
                let _permit = sem_clone.acquire_owned().await.ok()?;
                let tracks = platforms::search_platform(&client, platform, "周杰伦", 1, 3).await;
                let Some(probe_track) = tracks.into_iter().next() else {
                    tracing::warn!(
                        platform = platform.as_str(),
                        "warmup probe skipped: search returned no sample track"
                    );
                    return Some(());
                };

                let mut healthy_found = 0usize;
                for sb in candidates.into_iter().take(6) {
                    if healthy_found >= TARGET_HEALTHY_PER_PLATFORM {
                        break;
                    }
                    let started = std::time::Instant::now();
                    match sb.resolve_music_url(&probe_track, Quality::Mp3128k).await {
                        Ok(url) => {
                            match health::verify_audio_url(&client, &url, probe_track.duration_secs)
                                .await
                            {
                                Ok(_) => {
                                    let latency = started.elapsed().as_millis() as u32;
                                    health.record_success(&sb.record.id, platform, latency);
                                    healthy_found += 1;
                                    tracing::info!(
                                        platform = platform.as_str(),
                                        source = %sb.record.name,
                                        latency_ms = latency,
                                        "warmup probe succeeded"
                                    );
                                }
                                Err(verr) => {
                                    tracing::debug!(
                                        platform = platform.as_str(),
                                        source = %sb.record.name,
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
                                error = %err,
                                "warmup probe resolve failed"
                            );
                            health.record_failure(&sb.record.id, platform, &err);
                        }
                    }
                }
                Some(())
            }));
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

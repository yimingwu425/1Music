pub mod metadata;

use crate::download::metadata::{
    build_track_filename, embed_metadata, fetch_cover_bytes, sanitize_filename,
};
use crate::local_library::LocalLibrary;
use crate::models::{
    now_millis, DownloadStatus, DownloadTask, LyricBundle, Platform, Quality, ServerEvent,
    StreamingPlatform, Track,
};
use crate::platforms;
use crate::player::default_platform_referer;
use crate::plugins::PluginManager;
use crate::resolvers::ResolverManager;
use crate::sources::SourceManager;
use crate::storage::{expand_tilde, Storage};
use crate::streaming::StreamingManager;
use crate::sync_util::RwLockExt;
use futures_util::StreamExt;
use reqwest::{Client, StatusCode};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::{broadcast, Semaphore};
use tokio::task::JoinHandle;
use uuid::Uuid;

const MAX_CONCURRENT_DOWNLOADS: usize = 4;
const DOWNLOAD_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

const FORBIDDEN_DOWNLOAD_HEADERS: &[&str] = &[
    "host",
    "connection",
    "transfer-encoding",
    "content-length",
    "range",
];

struct ResolvedDownload {
    url: String,
    quality: Quality,
    source_name: String,
    content_type: Option<String>,
    total_bytes: Option<u64>,
    headers: HashMap<String, String>,
    referer: Option<String>,
}

pub struct DownloadManager {
    stream_client: Client,
    storage: Arc<Storage>,
    sources: Arc<SourceManager>,
    resolvers: Arc<ResolverManager>,
    plugins: Arc<PluginManager>,
    streaming: Arc<StreamingManager>,
    local_library: Arc<LocalLibrary>,
    events: broadcast::Sender<ServerEvent>,
    tasks: RwLock<HashMap<String, DownloadTask>>,
    handles: RwLock<HashMap<String, JoinHandle<()>>>,
    semaphore: Arc<Semaphore>,
}

impl DownloadManager {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        stream_client: Client,
        storage: Arc<Storage>,
        sources: Arc<SourceManager>,
        resolvers: Arc<ResolverManager>,
        plugins: Arc<PluginManager>,
        streaming: Arc<StreamingManager>,
        local_library: Arc<LocalLibrary>,
        events: broadcast::Sender<ServerEvent>,
    ) -> Arc<Self> {
        let initial: HashMap<String, DownloadTask> = storage
            .list_downloads()
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        Arc::new(Self {
            stream_client,
            storage,
            sources,
            resolvers,
            plugins,
            streaming,
            local_library,
            events,
            tasks: RwLock::new(initial),
            handles: RwLock::new(HashMap::new()),
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_DOWNLOADS)),
        })
    }

    pub fn list(&self) -> Vec<DownloadTask> {
        let mut list: Vec<DownloadTask> = self.tasks.read_or_recover().values().cloned().collect();
        list.sort_by_key(|a| std::cmp::Reverse(a.created_at));
        list
    }

    fn save_and_emit(&self, task: &DownloadTask) {
        {
            self.tasks
                .write_or_recover()
                .insert(task.id.clone(), task.clone());
        }
        let _ = self.storage.upsert_download(task);
        let _ = self.events.send(ServerEvent::Download(task.clone()));
    }

    fn fail_task(&self, task: &mut DownloadTask, message: String) {
        task.status = DownloadStatus::Error;
        task.speed_bps = 0;
        task.error_message = Some(message);
        task.updated_at = now_millis();
        self.save_and_emit(task);
        self.handles.write_or_recover().remove(&task.id);
    }

    pub fn enqueue(
        self: &Arc<Self>,
        tracks: Vec<Track>,
        preferred_quality: Option<Quality>,
    ) -> Vec<DownloadTask> {
        let settings = self.storage.get_settings();
        let download_dir = PathBuf::from(expand_tilde(&settings.download_dir));
        let default_dl_quality = settings.download_quality;
        let _ = std::fs::create_dir_all(&download_dir);
        let mut created = Vec::new();

        for track in tracks {
            // Skip duplicate active task for the same track
            let existing_active = self.tasks.read_or_recover().values().any(|t| {
                t.track.id == track.id
                    && matches!(
                        t.status,
                        DownloadStatus::Waiting | DownloadStatus::Running | DownloadStatus::Tagging
                    )
            });
            if existing_active {
                continue;
            }

            let target_quality = preferred_quality.unwrap_or(default_dl_quality);
            let now = now_millis();
            let id = format!("dl_{}", Uuid::new_v4().simple());
            let file_path = {
                let tasks_guard = self.tasks.read_or_recover();
                deduplicate_target_path(
                    &download_dir,
                    &track,
                    target_quality.ext(),
                    &id,
                    &tasks_guard,
                )
                .to_string_lossy()
                .to_string()
            };

            let task = DownloadTask {
                id: id.clone(),
                track,
                target_quality,
                resolved_quality: None,
                resolved_source_name: None,
                status: DownloadStatus::Waiting,
                progress: 0.0,
                downloaded_bytes: 0,
                total_bytes: 0,
                speed_bps: 0,
                file_path,
                error_message: None,
                created_at: now,
                updated_at: now,
            };
            self.save_and_emit(&task);
            self.spawn_worker(id);
            created.push(task);
        }

        created
    }

    pub fn pause(&self, id: &str) -> Option<DownloadTask> {
        if let Some(h) = self.handles.write_or_recover().remove(id) {
            h.abort();
        }
        let updated = {
            let mut map = self.tasks.write_or_recover();
            let task = map.get_mut(id)?;
            if matches!(
                task.status,
                DownloadStatus::Waiting | DownloadStatus::Running | DownloadStatus::Tagging
            ) {
                task.status = DownloadStatus::Paused;
                task.speed_bps = 0;
                task.updated_at = now_millis();
            }
            task.clone()
        };
        self.save_and_emit(&updated);
        Some(updated)
    }

    pub fn resume_or_retry(self: &Arc<Self>, id: &str) -> Option<DownloadTask> {
        let updated = {
            let mut map = self.tasks.write_or_recover();
            let task = map.get_mut(id)?;
            if matches!(
                task.status,
                DownloadStatus::Completed
                    | DownloadStatus::Waiting
                    | DownloadStatus::Running
                    | DownloadStatus::Tagging
            ) {
                return Some(task.clone());
            }
            task.status = DownloadStatus::Waiting;
            task.error_message = None;
            task.speed_bps = 0;
            task.updated_at = now_millis();
            task.clone()
        };
        self.save_and_emit(&updated);
        self.spawn_worker(id.to_string());
        Some(updated)
    }

    pub fn remove(&self, ids: Vec<String>) {
        for id in &ids {
            if let Some(h) = self.handles.write_or_recover().remove(id) {
                h.abort();
            }
            if let Some(task) = self.tasks.write_or_recover().remove(id) {
                if task.status != DownloadStatus::Completed && !task.file_path.is_empty() {
                    let part = part_path_for(Path::new(&task.file_path));
                    let _ = std::fs::remove_file(part);
                }
            }
        }
        let _ = self.storage.remove_downloads(&ids);
        let _ = self.events.send(ServerEvent::DownloadRemoved { ids });
    }

    pub fn reveal_file(&self, id: &str) -> Result<(), String> {
        let path = {
            let map = self.tasks.read_or_recover();
            map.get(id)
                .map(|t| PathBuf::from(&t.file_path))
                .ok_or_else(|| "download task not found".to_string())?
        };
        if !path.exists() {
            return Err("file does not exist on disk".into());
        }
        #[cfg(target_os = "macos")]
        {
            let _ = std::process::Command::new("open")
                .arg("-R")
                .arg(&path)
                .spawn();
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(parent) = path.parent() {
                let _ = std::process::Command::new("xdg-open").arg(parent).spawn();
            }
        }
        #[cfg(target_os = "windows")]
        {
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        }
        Ok(())
    }

    fn spawn_worker(self: &Arc<Self>, task_id: String) {
        let mgr = self.clone();
        let id_clone = task_id.clone();
        let handle = tokio::spawn(async move {
            mgr.run_task(id_clone).await;
        });
        if let Some(prev) = self.handles.write_or_recover().insert(task_id, handle) {
            prev.abort();
        }
    }

    async fn resolve_download_url(
        &self,
        track: &Track,
        target_quality: Quality,
    ) -> Result<ResolvedDownload, String> {
        if track.source == Platform::Local {
            return Err("本地文件已在音乐库中，无需重复下载".into());
        }

        // Plugin-owned tracks stay strictly inside their own plugin boundary
        if track.source == Platform::Plugin {
            let res = self.plugins.resolve_playback(track, target_quality).await?;
            return Ok(ResolvedDownload {
                url: res.url,
                quality: res.quality,
                source_name: res.source_label,
                content_type: None,
                total_bytes: None,
                headers: res.headers,
                referer: None,
            });
        }

        // YouTube Music resolves strictly via official InnerTube playback
        if track.source == Platform::Ytm {
            let audio = self
                .streaming
                .resolve_official_playback(track, target_quality)
                .await?;
            return Ok(ResolvedDownload {
                url: audio.url,
                quality: audio.quality,
                source_name: audio.source_label,
                content_type: audio.content_type,
                total_bytes: None,
                headers: audio.headers,
                referer: default_platform_referer(Platform::Ytm).map(str::to_string),
            });
        }

        let mut errors: Vec<String> = Vec::new();
        let settings = self.storage.get_settings();

        // 1. Official Streaming (if logged in for NetEase or QQ Music)
        let official_platform = match track.source {
            Platform::Wy => Some(StreamingPlatform::Wy),
            Platform::Tx => Some(StreamingPlatform::Tx),
            _ => None,
        };
        if let Some(sp) = official_platform {
            if self.streaming.has_logged_in_account(sp) {
                match self
                    .streaming
                    .resolve_official_playback(track, target_quality)
                    .await
                {
                    Ok(audio) => {
                        return Ok(ResolvedDownload {
                            url: audio.url,
                            quality: audio.quality,
                            source_name: audio.source_label,
                            content_type: audio.content_type,
                            total_bytes: None,
                            headers: audio.headers,
                            referer: default_platform_referer(track.source).map(str::to_string),
                        });
                    }
                    Err(err) => {
                        tracing::debug!(
                            track_id = %track.id,
                            platform = sp.as_str(),
                            error = %err,
                            "official download resolution failed; falling back"
                        );
                        errors.push(format!("官方直连: {err}"));
                    }
                }
            }
        }

        // 2. Third-party resolvers + plugin fallback (if enabled)
        if settings.third_party_resolvers_enabled {
            if let Some(tp) = self.resolvers.resolve(track, target_quality, |_| {}).await {
                return Ok(ResolvedDownload {
                    url: tp.url,
                    quality: tp.quality,
                    source_name: tp.source_label,
                    content_type: None,
                    total_bytes: None,
                    headers: HashMap::new(),
                    referer: default_platform_referer(track.source).map(str::to_string),
                });
            }
            if let Some(pfb) = self
                .plugins
                .resolve_fallback(track, target_quality, |_| {})
                .await
            {
                return Ok(ResolvedDownload {
                    url: pfb.url,
                    quality: pfb.quality,
                    source_name: pfb.source_label,
                    content_type: None,
                    total_bytes: None,
                    headers: pfb.headers,
                    referer: default_platform_referer(track.source).map(str::to_string),
                });
            }
        }

        // 3. Health-ranked LX scripts + cross-platform failover
        match self
            .sources
            .resolve_audio(track, target_quality, true, |_| {})
            .await
        {
            Ok(r) => Ok(ResolvedDownload {
                url: r.url,
                quality: r.quality,
                source_name: r.source_name,
                content_type: r.content_type,
                total_bytes: r.total_bytes,
                headers: HashMap::new(),
                referer: default_platform_referer(r.matched_track.source)
                    .or_else(|| default_platform_referer(track.source))
                    .map(str::to_string),
            }),
            Err(failure) => {
                if errors.is_empty() {
                    Err(failure.summary)
                } else {
                    Err(format!("{}；{}", errors.join("；"), failure.summary))
                }
            }
        }
    }

    fn build_download_request(
        &self,
        resolved: &ResolvedDownload,
        range_start: Option<u64>,
    ) -> reqwest::RequestBuilder {
        let mut req = self.stream_client.get(&resolved.url);
        let has_ua = resolved
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("user-agent"));
        if !has_ua {
            req = req.header("User-Agent", DOWNLOAD_UA);
        }
        let has_referer = resolved
            .headers
            .keys()
            .any(|k| k.eq_ignore_ascii_case("referer"));
        for (k, v) in &resolved.headers {
            let lower = k.to_ascii_lowercase();
            if !FORBIDDEN_DOWNLOAD_HEADERS.contains(&lower.as_str()) {
                req = req.header(k.as_str(), v.as_str());
            }
        }
        if !has_referer {
            if let Some(ref referer) = resolved.referer {
                req = req.header("Referer", referer.as_str());
            }
        }
        if let Some(offset) = range_start {
            req = req.header("Range", format!("bytes={offset}-"));
        }
        req
    }

    async fn run_task(self: Arc<Self>, task_id: String) {
        let Ok(_permit) = self.semaphore.clone().acquire_owned().await else {
            return;
        };

        let Some(mut task) = self.tasks.read_or_recover().get(&task_id).cloned() else {
            return;
        };

        tracing::info!(
            task_id = %task.id,
            track_id = %task.track.id,
            target_quality = task.target_quality.as_str(),
            "starting download task"
        );

        task.status = DownloadStatus::Running;
        task.error_message = None;
        task.updated_at = now_millis();
        self.save_and_emit(&task);

        let resolved = match self
            .resolve_download_url(&task.track, task.target_quality)
            .await
        {
            Ok(r) => r,
            Err(err_summary) => {
                tracing::warn!(
                    task_id = %task.id,
                    track_id = %task.track.id,
                    error = %err_summary,
                    "download resolution failed"
                );
                self.fail_task(&mut task, err_summary);
                return;
            }
        };

        if resolved.quality != task.target_quality {
            tracing::info!(
                task_id = %task.id,
                track_id = %task.track.id,
                target_quality = task.target_quality.as_str(),
                resolved_quality = resolved.quality.as_str(),
                source = %resolved.source_name,
                "download quality downgraded via fallback cascade"
            );
        }

        let ext = infer_download_extension(
            resolved.content_type.as_deref(),
            &resolved.url,
            resolved.quality,
        );

        let download_dir = PathBuf::from(expand_tilde(&self.storage.get_settings().download_dir));
        let _ = std::fs::create_dir_all(&download_dir);

        // Reuse existing target + .part when resuming with a matching extension; otherwise deduplicate cleanly.
        let prev_path = (!task.file_path.is_empty()).then(|| PathBuf::from(&task.file_path));
        let prev_ext_matches = prev_path
            .as_ref()
            .and_then(|p| p.extension().and_then(|e| e.to_str()))
            .map(|e| e.eq_ignore_ascii_case(ext))
            .unwrap_or(false);

        let final_path = if let Some(ref p) = prev_path {
            let p_part = part_path_for(p);
            if prev_ext_matches && !p.exists() && p_part.exists() {
                p.clone()
            } else {
                if !prev_ext_matches && p_part.exists() {
                    let _ = tokio::fs::remove_file(&p_part).await;
                }
                let tasks_guard = self.tasks.read_or_recover();
                deduplicate_target_path(&download_dir, &task.track, ext, &task.id, &tasks_guard)
            }
        } else {
            let tasks_guard = self.tasks.read_or_recover();
            deduplicate_target_path(&download_dir, &task.track, ext, &task.id, &tasks_guard)
        };
        let part_path = part_path_for(&final_path);

        task.resolved_quality = Some(resolved.quality);
        task.resolved_source_name = Some(resolved.source_name.clone());
        task.file_path = final_path.to_string_lossy().to_string();
        if let Some(total) = resolved.total_bytes {
            task.total_bytes = total;
        }
        task.updated_at = now_millis();
        self.save_and_emit(&task);

        // Fetch lyric + cover concurrently while downloading
        let meta_client = self.stream_client.clone();
        let meta_track = task.track.clone();
        let meta_streaming = self.streaming.clone();
        let meta_plugins = self.plugins.clone();
        let meta_handle = tokio::spawn(async move {
            let pic_url = match meta_track.source {
                Platform::Local | Platform::Plugin | Platform::Ytm => meta_track.pic_url.clone(),
                _ => platforms::fetch_pic(&meta_client, &meta_track)
                    .await
                    .or_else(|| meta_track.pic_url.clone()),
            };
            let lyric_fut = async {
                match meta_track.source {
                    Platform::Plugin => meta_plugins.fetch_lyrics(&meta_track).await,
                    Platform::Wy => meta_streaming.fetch_official_lyrics(&meta_track).await,
                    Platform::Ytm | Platform::Local => LyricBundle::default(),
                    _ => platforms::fetch_lyric(&meta_client, &meta_track).await,
                }
            };
            let (lrc, cover) = tokio::join!(
                lyric_fut,
                fetch_cover_bytes(&meta_client, pic_url.as_deref())
            );
            (lrc, cover)
        });

        // Support HTTP Range resume when .part already exists on disk
        let mut existing_bytes = tokio::fs::metadata(&part_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);

        let mut resp = match self
            .build_download_request(&resolved, (existing_bytes > 0).then_some(existing_bytes))
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                let safe_err = e.without_url();
                tracing::warn!(task_id = %task.id, error = %safe_err, "download HTTP request failed");
                self.fail_task(&mut task, format!("Network error: {safe_err}"));
                return;
            }
        };

        // If upstream rejected the Range offset (416), drop stale .part and restart cleanly from byte 0
        if resp.status() == StatusCode::RANGE_NOT_SATISFIABLE && existing_bytes > 0 {
            let _ = tokio::fs::remove_file(&part_path).await;
            existing_bytes = 0;
            resp = match self.build_download_request(&resolved, None).send().await {
                Ok(r) => r,
                Err(e) => {
                    let safe_err = e.without_url();
                    tracing::warn!(task_id = %task.id, error = %safe_err, "download retry HTTP request failed");
                    self.fail_task(&mut task, format!("Network error: {safe_err}"));
                    return;
                }
            };
        }

        if !resp.status().is_success() {
            tracing::warn!(
                task_id = %task.id,
                status = resp.status().as_u16(),
                "download upstream returned non-success HTTP status"
            );
            self.fail_task(&mut task, format!("Download HTTP {}", resp.status()));
            return;
        }

        let is_resumed_206 = resp.status() == StatusCode::PARTIAL_CONTENT && existing_bytes > 0;
        let expected_total: u64 = if is_resumed_206 {
            parse_content_range_total(resp.headers())
                .or_else(|| resp.content_length().map(|cl| existing_bytes + cl))
                .unwrap_or(0)
        } else {
            resp.content_length().unwrap_or(0)
        };
        if expected_total > 0 {
            task.total_bytes = expected_total;
        }

        let mut file = match if is_resumed_206 {
            tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&part_path)
                .await
        } else {
            tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&part_path)
                .await
        } {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(
                    task_id = %task.id,
                    path = %part_path.display(),
                    error = %e,
                    "cannot open partial download file"
                );
                self.fail_task(&mut task, format!("Cannot create file: {e}"));
                return;
            }
        };

        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = if is_resumed_206 { existing_bytes } else { 0 };
        let mut last_tick = Instant::now();
        let mut bytes_since_tick: u64 = 0;

        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    let safe_err = e.without_url();
                    tracing::warn!(task_id = %task.id, error = %safe_err, "download stream interrupted");
                    let _ = file.flush().await;
                    task.downloaded_bytes = downloaded;
                    self.fail_task(&mut task, format!("Stream interrupted: {safe_err}"));
                    return;
                }
            };

            if let Err(e) = file.write_all(&chunk).await {
                tracing::warn!(task_id = %task.id, error = %e, "download disk write failed");
                task.downloaded_bytes = downloaded;
                self.fail_task(&mut task, format!("Disk write error: {e}"));
                return;
            }

            let len = chunk.len() as u64;
            downloaded += len;
            bytes_since_tick += len;

            let elapsed = last_tick.elapsed();
            if elapsed.as_millis() >= 250 {
                let secs = elapsed.as_secs_f64().max(0.05);
                task.downloaded_bytes = downloaded;
                task.speed_bps = (bytes_since_tick as f64 / secs) as u64;
                task.progress = if task.total_bytes > 0 {
                    ((downloaded as f64 / task.total_bytes as f64) * 95.0).min(95.0) as f32
                } else {
                    50.0
                };
                task.updated_at = now_millis();
                self.save_and_emit(&task);
                last_tick = Instant::now();
                bytes_since_tick = 0;
            }
        }

        if let Err(e) = file.flush().await {
            tracing::warn!(task_id = %task.id, error = %e, "download file flush failed");
            task.downloaded_bytes = downloaded;
            self.fail_task(&mut task, format!("Disk flush error: {e}"));
            return;
        }
        drop(file);

        if downloaded == 0 || (expected_total > 0 && downloaded < expected_total) {
            tracing::warn!(
                task_id = %task.id,
                downloaded,
                expected_total,
                "download incomplete before finalization"
            );
            task.downloaded_bytes = downloaded;
            let msg = if downloaded == 0 {
                "Empty audio response from upstream".to_string()
            } else {
                format!("Incomplete download ({downloaded}/{expected_total} bytes)")
            };
            self.fail_task(&mut task, msg);
            return;
        }

        // Tagging stage: embed Title/Artist/Album + Cover + Synced Lyrics into the downloaded audio
        task.status = DownloadStatus::Tagging;
        task.downloaded_bytes = downloaded;
        if task.total_bytes == 0 || task.total_bytes < downloaded {
            task.total_bytes = downloaded;
        }
        task.speed_bps = 0;
        task.progress = 97.0;
        task.updated_at = now_millis();
        self.save_and_emit(&task);

        let (lrc, cover) = tokio::time::timeout(Duration::from_secs(12), meta_handle)
            .await
            .ok()
            .and_then(|res| res.ok())
            .unwrap_or_default();
        let tag_path = part_path.clone();
        let tag_track = task.track.clone();
        let tag_res = tokio::task::spawn_blocking(move || {
            embed_metadata(&tag_path, &tag_track, Some(&lrc), cover)
        })
        .await;
        if let Ok(Err(err)) = tag_res {
            tracing::warn!(task_id = %task.id, "metadata embedding skipped: {err}");
        }

        // Atomic rename .part -> final audio file
        if let Err(e) = tokio::fs::rename(&part_path, &final_path).await {
            let _ = tokio::fs::copy(&part_path, &final_path).await;
            let _ = tokio::fs::remove_file(&part_path).await;
            if !final_path.exists() {
                tracing::warn!(
                    task_id = %task.id,
                    path = %final_path.display(),
                    error = %e,
                    "finalize download file failed"
                );
                self.fail_task(&mut task, format!("Finalize file failed: {e}"));
                return;
            }
        }

        tracing::info!(
            task_id = %task.id,
            track_id = %task.track.id,
            bytes = downloaded,
            path = %final_path.display(),
            "download completed"
        );
        task.status = DownloadStatus::Completed;
        task.progress = 100.0;
        task.speed_bps = 0;
        task.updated_at = now_millis();
        self.save_and_emit(&task);
        self.handles.write_or_recover().remove(&task_id);

        // Rescan local library asynchronously so the completed download shows up immediately
        let local_lib = self.local_library.clone();
        tokio::task::spawn_blocking(move || {
            local_lib.scan();
        });
    }
}

fn part_path_for(final_path: &Path) -> PathBuf {
    PathBuf::from(format!("{}.part", final_path.display()))
}

fn parse_content_range_total(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let raw = headers.get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let (_, total_str) = raw.rsplit_once('/')?;
    let trimmed = total_str.trim();
    if trimmed == "*" {
        return None;
    }
    trimmed.parse::<u64>().ok().filter(|&n| n > 0)
}

fn infer_download_extension(
    content_type: Option<&str>,
    url: &str,
    quality: Quality,
) -> &'static str {
    if let Some(ct) = content_type.map(|s| s.to_ascii_lowercase()) {
        if ct.contains("flac") {
            return "flac";
        }
        if ct.contains("mp4") || ct.contains("m4a") {
            return "m4a";
        }
        if ct.contains("aac") {
            return "aac";
        }
        if ct.contains("ogg") || ct.contains("opus") {
            return "ogg";
        }
        if ct.contains("wav") {
            return "wav";
        }
        if ct.contains("mpeg") || ct.contains("mp3") {
            return "mp3";
        }
    }
    if let Ok(parsed) = url::Url::parse(url) {
        let p = parsed.path().to_ascii_lowercase();
        if p.ends_with(".flac") {
            return "flac";
        }
        if p.ends_with(".m4a") || p.ends_with(".mp4") {
            return "m4a";
        }
        if p.ends_with(".aac") {
            return "aac";
        }
        if p.ends_with(".ogg") || p.ends_with(".opus") {
            return "ogg";
        }
        if p.ends_with(".wav") {
            return "wav";
        }
        if p.ends_with(".mp3") {
            return "mp3";
        }
    }
    quality.ext()
}

fn deduplicate_target_path(
    dir: &Path,
    track: &Track,
    ext: &str,
    current_task_id: &str,
    tasks: &HashMap<String, DownloadTask>,
) -> PathBuf {
    let base_filename = build_track_filename(track, ext);
    let clean_ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let artist = sanitize_filename(&track.singer);
    let title = sanitize_filename(&track.name);
    let stem = if artist.is_empty() || artist == "Untitled" {
        title
    } else {
        format!("{artist} - {title}")
    };

    let is_claimed = |candidate: &Path| -> bool {
        if candidate.exists() || part_path_for(candidate).exists() {
            return true;
        }
        let candidate_str = candidate.to_string_lossy();
        tasks.iter().any(|(id, t)| {
            id != current_task_id
                && matches!(
                    t.status,
                    DownloadStatus::Waiting
                        | DownloadStatus::Running
                        | DownloadStatus::Tagging
                        | DownloadStatus::Paused
                )
                && t.file_path == candidate_str
        })
    };

    let first = dir.join(&base_filename);
    if !is_claimed(&first) {
        return first;
    }

    for n in 2..=9999u32 {
        let candidate = dir.join(format!("{stem} ({n}).{clean_ext}"));
        if !is_claimed(&candidate) {
            return candidate;
        }
    }
    dir.join(format!("{stem} ({}).{clean_ext}", Uuid::new_v4().simple()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track() -> Track {
        Track {
            id: "kw_1".into(),
            source: Platform::Kw,
            songmid: "1".into(),
            name: "晴天".into(),
            singer: "周杰伦".into(),
            album_name: "叶惠美".into(),
            album_id: String::new(),
            interval: "04:29".into(),
            duration_secs: 269.0,
            pic_url: None,
            qualities: Vec::new(),
            hash: None,
            copyright_id: None,
            str_media_mid: None,
            song_id: None,
            lrc_url: None,
            local_path: None,
            plugin_id: None,
        }
    }

    #[test]
    fn deduplicates_colliding_download_filenames() {
        let dir = tempfile::tempdir().unwrap();
        let track = sample_track();
        let tasks = HashMap::new();

        let p1 = deduplicate_target_path(dir.path(), &track, "flac", "t1", &tasks);
        assert_eq!(p1.file_name().unwrap(), "周杰伦 - 晴天.flac");
        std::fs::write(&p1, b"x").unwrap();

        let p2 = deduplicate_target_path(dir.path(), &track, "flac", "t2", &tasks);
        assert_eq!(p2.file_name().unwrap(), "周杰伦 - 晴天 (2).flac");
        std::fs::write(part_path_for(&p2), b"partial").unwrap();

        let p3 = deduplicate_target_path(dir.path(), &track, "flac", "t3", &tasks);
        assert_eq!(p3.file_name().unwrap(), "周杰伦 - 晴天 (3).flac");
    }

    #[test]
    fn parses_content_range_total() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_RANGE,
            reqwest::header::HeaderValue::from_static("bytes 100-199/500"),
        );
        assert_eq!(parse_content_range_total(&h), Some(500));

        h.insert(
            reqwest::header::CONTENT_RANGE,
            reqwest::header::HeaderValue::from_static("bytes 0-99/*"),
        );
        assert_eq!(parse_content_range_total(&h), None);
    }

    #[tokio::test]
    async fn resume_or_retry_is_noop_when_active() {
        let dir = tempfile::tempdir().unwrap();
        let storage =
            Arc::new(Storage::open(&dir.path().join("1music.db"), dir.path().join("dl")).unwrap());
        let client = Client::new();
        let (tx, _rx) = broadcast::channel(32);
        let sources = SourceManager::new(client.clone(), storage.clone(), tx.clone());
        let resolvers = ResolverManager::new(storage.clone(), tx.clone());
        let plugins = PluginManager::new(storage.clone(), tx.clone());
        let streaming = StreamingManager::new(client.clone(), storage.clone(), tx.clone());
        let local_library = LocalLibrary::new(storage.clone());
        let mgr = DownloadManager::new(
            client,
            storage,
            sources,
            resolvers,
            plugins,
            streaming,
            local_library,
            tx,
        );

        let now = now_millis();
        for (id, status) in [
            ("dl_w", DownloadStatus::Waiting),
            ("dl_r", DownloadStatus::Running),
            ("dl_t", DownloadStatus::Tagging),
        ] {
            let task = DownloadTask {
                id: id.into(),
                track: sample_track(),
                target_quality: Quality::Flac,
                resolved_quality: None,
                resolved_source_name: None,
                status,
                progress: 12.0,
                downloaded_bytes: 100,
                total_bytes: 1000,
                speed_bps: 50,
                file_path: dir
                    .path()
                    .join(format!("{id}.flac"))
                    .to_string_lossy()
                    .into(),
                error_message: None,
                created_at: now,
                updated_at: now,
            };
            mgr.tasks.write_or_recover().insert(id.into(), task);
            let res = mgr.resume_or_retry(id).unwrap();
            assert_eq!(res.status, status);
            assert!(mgr.handles.read_or_recover().get(id).is_none());
        }
    }
}

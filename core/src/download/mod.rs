pub mod metadata;

use crate::download::metadata::{build_track_filename, embed_metadata, fetch_cover_bytes};
use crate::models::{now_millis, DownloadStatus, DownloadTask, Quality, ServerEvent, Track};
use crate::platforms;
use crate::sources::SourceManager;
use crate::storage::Storage;
use crate::sync_util::RwLockExt;
use futures_util::StreamExt;
use reqwest::Client;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::Instant;
use tokio::io::AsyncWriteExt;
use tokio::sync::{broadcast, Semaphore};
use tokio::task::JoinHandle;
use uuid::Uuid;

const MAX_CONCURRENT_DOWNLOADS: usize = 4;

pub struct DownloadManager {
    client: Client,
    storage: Arc<Storage>,
    sources: Arc<SourceManager>,
    events: broadcast::Sender<ServerEvent>,
    tasks: RwLock<HashMap<String, DownloadTask>>,
    handles: RwLock<HashMap<String, JoinHandle<()>>>,
    semaphore: Arc<Semaphore>,
}

impl DownloadManager {
    pub fn new(
        client: Client,
        storage: Arc<Storage>,
        sources: Arc<SourceManager>,
        events: broadcast::Sender<ServerEvent>,
    ) -> Arc<Self> {
        let initial: HashMap<String, DownloadTask> = storage
            .list_downloads()
            .into_iter()
            .map(|t| (t.id.clone(), t))
            .collect();
        Arc::new(Self {
            client,
            storage,
            sources,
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

    pub fn enqueue(
        self: &Arc<Self>,
        tracks: Vec<Track>,
        preferred_quality: Option<Quality>,
    ) -> Vec<DownloadTask> {
        let settings = self.storage.get_settings();
        let download_dir = PathBuf::from(settings.download_dir);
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
            let file_name = build_track_filename(&track, target_quality.ext());
            let file_path = download_dir.join(file_name).to_string_lossy().to_string();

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
            if task.status == DownloadStatus::Completed {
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
                    let part = PathBuf::from(format!("{}.part", task.file_path));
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

        // Lossless-first resolution cascade: flac24bit -> flac -> 320k -> 128k
        let resolved = match self
            .sources
            .resolve_audio(&task.track, task.target_quality, true, |_| {})
            .await
        {
            Ok(r) => r,
            Err(failure) => {
                tracing::warn!(
                    task_id = %task.id,
                    track_id = %task.track.id,
                    code = ?failure.code,
                    "download resolution failed"
                );
                task.status = DownloadStatus::Error;
                task.speed_bps = 0;
                task.error_message = Some(failure.summary);
                task.updated_at = now_millis();
                self.save_and_emit(&task);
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

        // Determine final extension from resolved quality / content-type
        let ext = if resolved
            .content_type
            .as_deref()
            .map(|ct| ct.contains("flac"))
            .unwrap_or(false)
        {
            "flac"
        } else if resolved
            .content_type
            .as_deref()
            .map(|ct| ct.contains("mp4") || ct.contains("m4a"))
            .unwrap_or(false)
        {
            "m4a"
        } else {
            resolved.quality.ext()
        };

        let download_dir = PathBuf::from(self.storage.get_settings().download_dir);
        let _ = std::fs::create_dir_all(&download_dir);
        let final_path = download_dir.join(build_track_filename(&task.track, ext));
        let part_path = PathBuf::from(format!("{}.part", final_path.display()));

        task.resolved_quality = Some(resolved.quality);
        task.resolved_source_name = Some(resolved.source_name.clone());
        task.file_path = final_path.to_string_lossy().to_string();
        if let Some(total) = resolved.total_bytes {
            task.total_bytes = total;
        }
        task.updated_at = now_millis();
        self.save_and_emit(&task);

        // Fetch lyric + cover concurrently while downloading
        let meta_client = self.client.clone();
        let meta_track = task.track.clone();
        let meta_handle = tokio::spawn(async move {
            let pic_url = platforms::fetch_pic(&meta_client, &meta_track).await;
            let (lrc, cover) = tokio::join!(
                platforms::fetch_lyric(&meta_client, &meta_track),
                fetch_cover_bytes(&meta_client, pic_url.as_deref())
            );
            (lrc, cover)
        });

        // Stream audio to .part file
        let resp = match self
            .client
            .get(&resolved.url)
            .header(
                "User-Agent",
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36",
            )
            .send()
            .await
        {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                tracing::warn!(
                    task_id = %task.id,
                    status = r.status().as_u16(),
                    "download upstream returned non-success HTTP status"
                );
                task.status = DownloadStatus::Error;
                task.error_message = Some(format!("Download HTTP {}", r.status()));
                task.updated_at = now_millis();
                self.save_and_emit(&task);
                return;
            }
            Err(e) => {
                tracing::warn!(task_id = %task.id, error = %e, "download HTTP request failed");
                task.status = DownloadStatus::Error;
                task.error_message = Some(format!("Network error: {e}"));
                task.updated_at = now_millis();
                self.save_and_emit(&task);
                return;
            }
        };

        if let Some(cl) = resp.content_length() {
            if cl > 0 {
                task.total_bytes = cl;
            }
        }

        let mut file = match tokio::fs::File::create(&part_path).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(
                    task_id = %task.id,
                    path = %part_path.display(),
                    error = %e,
                    "cannot create partial download file"
                );
                task.status = DownloadStatus::Error;
                task.error_message = Some(format!("Cannot create file: {e}"));
                task.updated_at = now_millis();
                self.save_and_emit(&task);
                return;
            }
        };

        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_tick = Instant::now();
        let mut bytes_since_tick: u64 = 0;

        while let Some(chunk_res) = stream.next().await {
            let chunk = match chunk_res {
                Ok(c) => c,
                Err(e) => {
                    tracing::warn!(task_id = %task.id, error = %e, "download stream interrupted");
                    let _ = tokio::fs::remove_file(&part_path).await;
                    task.status = DownloadStatus::Error;
                    task.speed_bps = 0;
                    task.error_message = Some(format!("Stream interrupted: {e}"));
                    task.updated_at = now_millis();
                    self.save_and_emit(&task);
                    return;
                }
            };

            if let Err(e) = file.write_all(&chunk).await {
                tracing::warn!(task_id = %task.id, error = %e, "download disk write failed");
                let _ = tokio::fs::remove_file(&part_path).await;
                task.status = DownloadStatus::Error;
                task.speed_bps = 0;
                task.error_message = Some(format!("Disk write error: {e}"));
                task.updated_at = now_millis();
                self.save_and_emit(&task);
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

        let _ = file.flush().await;
        drop(file);

        // Tagging stage: embed Title/Artist/Album + Cover + Synced Lyrics into the downloaded audio
        task.status = DownloadStatus::Tagging;
        task.downloaded_bytes = downloaded;
        if task.total_bytes == 0 {
            task.total_bytes = downloaded;
        }
        task.speed_bps = 0;
        task.progress = 97.0;
        task.updated_at = now_millis();
        self.save_and_emit(&task);

        let (lrc, cover) = meta_handle.await.unwrap_or_default();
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
                task.status = DownloadStatus::Error;
                task.error_message = Some(format!("Finalize file failed: {e}"));
                task.updated_at = now_millis();
                self.save_and_emit(&task);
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
    }
}

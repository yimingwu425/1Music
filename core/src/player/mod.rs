pub mod proxy;

use crate::local_library::LocalLibrary;
use crate::models::{
    AppMode, AttemptTrace, FailureCode, LyricBundle, Platform, PlayMode, PlayStatus,
    PlaybackFailure, PlayerSnapshot, Quality, QueueSnapshot, ServerEvent, Track,
};
use crate::platforms;
use crate::player::proxy::StreamProxy;
use crate::plugins::PluginManager;
use crate::resolvers::ResolverManager;
use crate::sources::SourceManager;
use crate::storage::Storage;
use crate::streaming::StreamingManager;
use crate::sync_util::RwLockExt;
use reqwest::Client;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, RwLock,
};
use tokio::sync::broadcast;

pub struct PlayerManager {
    client: Client,
    storage: Arc<Storage>,
    sources: Arc<SourceManager>,
    resolvers: Arc<ResolverManager>,
    plugins: Arc<PluginManager>,
    local_library: Arc<LocalLibrary>,
    streaming: Arc<StreamingManager>,
    proxy: Arc<StreamProxy>,
    events: broadcast::Sender<ServerEvent>,
    state: RwLock<PlayerSnapshot>,
    queue: RwLock<Vec<Track>>,
    play_seq: AtomicU64,
}

impl PlayerManager {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        client: Client,
        storage: Arc<Storage>,
        sources: Arc<SourceManager>,
        resolvers: Arc<ResolverManager>,
        plugins: Arc<PluginManager>,
        local_library: Arc<LocalLibrary>,
        streaming: Arc<StreamingManager>,
        proxy: Arc<StreamProxy>,
        events: broadcast::Sender<ServerEvent>,
    ) -> Arc<Self> {
        Arc::new(Self {
            client,
            storage,
            sources,
            resolvers,
            plugins,
            local_library,
            streaming,
            proxy,
            events,
            state: RwLock::new(PlayerSnapshot::default()),
            queue: RwLock::new(Vec::new()),
            play_seq: AtomicU64::new(0),
        })
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        self.state.read_or_recover().clone()
    }

    fn broadcast_state(&self) {
        let snap = self.snapshot();
        let _ = self.events.send(ServerEvent::Player(snap));
    }

    fn broadcast_queue_updated(&self) {
        let _ = self.events.send(ServerEvent::QueueUpdated);
    }

    pub fn queue_snapshot(&self) -> QueueSnapshot {
        let q = self.queue.read_or_recover();
        let st = self.state.read_or_recover();
        QueueSnapshot {
            queue_len: q.len(),
            queue_index: if q.is_empty() {
                0
            } else {
                st.queue_index.min(q.len() - 1)
            },
            tracks: q.clone(),
        }
    }

    pub fn enqueue_next(&self, tracks: Vec<Track>) -> Result<QueueSnapshot, String> {
        if tracks.is_empty() {
            return Err("tracks must not be empty".into());
        }
        let snap = {
            let mut q = self.queue.write_or_recover();
            let mut st = self.state.write_or_recover();
            if q.is_empty() {
                q.extend(tracks);
                st.queue_index = 0;
            } else {
                let insert_at = (st.queue_index + 1).min(q.len());
                q.splice(insert_at..insert_at, tracks);
            }
            st.queue_len = q.len();
            QueueSnapshot {
                tracks: q.clone(),
                queue_index: st.queue_index,
                queue_len: st.queue_len,
            }
        };
        self.broadcast_state();
        self.broadcast_queue_updated();
        Ok(snap)
    }

    pub fn append_queue(&self, tracks: Vec<Track>) -> Result<QueueSnapshot, String> {
        if tracks.is_empty() {
            return Err("tracks must not be empty".into());
        }
        let snap = {
            let mut q = self.queue.write_or_recover();
            let mut st = self.state.write_or_recover();
            let was_empty = q.is_empty();
            q.extend(tracks);
            if was_empty {
                st.queue_index = 0;
            }
            st.queue_len = q.len();
            QueueSnapshot {
                tracks: q.clone(),
                queue_index: st.queue_index,
                queue_len: st.queue_len,
            }
        };
        self.broadcast_state();
        self.broadcast_queue_updated();
        Ok(snap)
    }

    pub fn reorder_queue(
        &self,
        from_index: usize,
        to_index: usize,
    ) -> Result<QueueSnapshot, String> {
        let snap = {
            let mut q = self.queue.write_or_recover();
            let mut st = self.state.write_or_recover();
            if from_index >= q.len() || to_index >= q.len() {
                return Err(format!(
                    "queue index out of bounds: from={from_index}, to={to_index}, len={}",
                    q.len()
                ));
            }
            if from_index != to_index {
                let item = q.remove(from_index);
                q.insert(to_index, item);
                if st.queue_index == from_index {
                    st.queue_index = to_index;
                } else if from_index < st.queue_index && to_index >= st.queue_index {
                    st.queue_index -= 1;
                } else if from_index > st.queue_index && to_index <= st.queue_index {
                    st.queue_index += 1;
                }
            }
            st.queue_len = q.len();
            QueueSnapshot {
                tracks: q.clone(),
                queue_index: st.queue_index,
                queue_len: st.queue_len,
            }
        };
        self.broadcast_state();
        self.broadcast_queue_updated();
        Ok(snap)
    }

    pub fn remove_queue_item(&self, index: usize) -> Result<QueueSnapshot, String> {
        let snap = {
            let mut q = self.queue.write_or_recover();
            let mut st = self.state.write_or_recover();
            if index >= q.len() {
                return Err(format!(
                    "queue index out of bounds: index={index}, len={}",
                    q.len()
                ));
            }
            q.remove(index);
            st.queue_len = q.len();
            if q.is_empty() {
                st.queue_index = 0;
            } else if index < st.queue_index {
                st.queue_index -= 1;
            } else if st.queue_index >= q.len() {
                st.queue_index = q.len() - 1;
            }
            QueueSnapshot {
                tracks: q.clone(),
                queue_index: st.queue_index,
                queue_len: st.queue_len,
            }
        };
        self.broadcast_state();
        self.broadcast_queue_updated();
        Ok(snap)
    }

    pub fn clear_queue(&self) -> QueueSnapshot {
        let snap = {
            let mut q = self.queue.write_or_recover();
            let mut st = self.state.write_or_recover();
            let is_active = st.status != PlayStatus::Idle && st.track.is_some();
            if is_active {
                let active_track = q.get(st.queue_index).cloned().or_else(|| st.track.clone());
                q.clear();
                if let Some(track) = active_track {
                    q.push(track);
                }
                st.queue_index = 0;
                st.queue_len = q.len();
            } else {
                q.clear();
                st.queue_index = 0;
                st.queue_len = 0;
            }
            QueueSnapshot {
                tracks: q.clone(),
                queue_index: st.queue_index,
                queue_len: st.queue_len,
            }
        };
        self.broadcast_state();
        self.broadcast_queue_updated();
        snap
    }

    pub async fn jump_to_queue_index(
        self: &Arc<Self>,
        index: usize,
    ) -> Result<PlayerSnapshot, String> {
        let track = {
            let q = self.queue.read_or_recover();
            if index >= q.len() {
                return Err(format!(
                    "queue index out of bounds: index={index}, len={}",
                    q.len()
                ));
            }
            q[index].clone()
        };
        Ok(self.play_track_at(track, None, None, Some(index)).await)
    }

    fn update_resolving_label(&self, seq: u64, label: &str) {
        if self.play_seq.load(Ordering::SeqCst) == seq {
            {
                let mut st = self.state.write_or_recover();
                st.resolving_source = Some(label.to_string());
            }
            self.broadcast_state();
        }
    }

    pub async fn play_track(
        self: &Arc<Self>,
        track: Track,
        queue: Option<Vec<Track>>,
        preferred_quality: Option<Quality>,
    ) -> PlayerSnapshot {
        self.play_track_at(track, queue, preferred_quality, None)
            .await
    }

    async fn play_track_at(
        self: &Arc<Self>,
        track: Track,
        queue: Option<Vec<Track>>,
        preferred_quality: Option<Quality>,
        target_index: Option<usize>,
    ) -> PlayerSnapshot {
        let seq = self.play_seq.fetch_add(1, Ordering::SeqCst) + 1;
        tracing::info!(
            seq,
            track_id = %track.id,
            platform = track.source.as_str(),
            name = %track.name,
            "starting playback resolution"
        );

        let mut queue_changed = false;
        if let Some(q) = queue {
            if !q.is_empty() {
                *self.queue.write_or_recover() = q;
                queue_changed = true;
            }
        }
        let (queue_index, queue_len) = {
            let mut q = self.queue.write_or_recover();
            if let Some(idx) = target_index.filter(|&i| i < q.len() && q[i].id == track.id) {
                (idx, q.len())
            } else if let Some(pos) = q.iter().position(|t| t.id == track.id) {
                (pos, q.len())
            } else {
                q.push(track.clone());
                queue_changed = true;
                (q.len() - 1, q.len())
            }
        };

        {
            let mut st = self.state.write_or_recover();
            st.status = PlayStatus::Resolving;
            st.track = Some(track.clone());
            st.lyric = LyricBundle::default();
            st.progress = 0.0;
            st.duration = track.duration_secs;
            st.resolving_source = Some("Searching healthy sources…".into());
            st.resolved_source_name = None;
            st.resolved_quality = None;
            st.stream_url = None;
            st.failure = None;
            st.queue_index = queue_index;
            st.queue_len = queue_len;
        }
        self.broadcast_state();
        if queue_changed {
            self.broadcast_queue_updated();
        }

        // Spawn parallel lyric + cover enrichment
        let lyric_self = self.clone();
        let lyric_track = track.clone();
        tokio::spawn(async move {
            let (lyric, pic) = match lyric_track.source {
                Platform::Local => (
                    lyric_self
                        .local_library
                        .get_lyrics(&lyric_track.id)
                        .unwrap_or_default(),
                    None,
                ),
                Platform::Plugin => (lyric_self.plugins.fetch_lyrics(&lyric_track).await, None),
                Platform::Wy => (
                    lyric_self
                        .streaming
                        .fetch_official_lyrics(&lyric_track)
                        .await,
                    None,
                ),
                Platform::Ytm => (LyricBundle::default(), None),
                _ => tokio::join!(
                    platforms::fetch_lyric(&lyric_self.client, &lyric_track),
                    platforms::fetch_pic(&lyric_self.client, &lyric_track)
                ),
            };
            if lyric_self.play_seq.load(Ordering::SeqCst) != seq {
                return;
            }
            {
                let mut st = lyric_self.state.write_or_recover();
                st.lyric = lyric;
                if let (Some(url), Some(ref mut cur)) = (pic, st.track.as_mut()) {
                    if cur.pic_url.is_none() {
                        cur.pic_url = Some(url);
                    }
                }
            }
            lyric_self.broadcast_state();
        });

        let settings = self.storage.get_settings();
        let quality = preferred_quality.unwrap_or(settings.play_quality);
        let download_root = PathBuf::from(&settings.download_dir);

        // Stage 0a: Platform::Local is strictly terminal — never trusts client paths and never leaks online
        if track.source == Platform::Local {
            let safe_path = self
                .local_library
                .get_path(&track.id)
                .filter(|p| crate::local_library::is_safe_local_audio_path(p, &download_root));

            if let Some(local_path) = safe_path {
                let token = self.proxy.register_local_file(local_path.clone());
                let q = if local_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("flac"))
                    .unwrap_or(false)
                {
                    Quality::Flac
                } else {
                    Quality::Mp3320k
                };
                if self.play_seq.load(Ordering::SeqCst) != seq {
                    return self.snapshot();
                }
                {
                    let mut st = self.state.write_or_recover();
                    st.status = PlayStatus::Playing;
                    st.resolving_source = None;
                    st.resolved_source_name = Some("Local File".into());
                    st.resolved_quality = Some(q);
                    st.stream_url = Some(format!("/api/stream/{token}"));
                    st.failure = None;
                }
                self.broadcast_state();
                return self.snapshot();
            }

            if self.play_seq.load(Ordering::SeqCst) != seq {
                return self.snapshot();
            }
            {
                let mut st = self.state.write_or_recover();
                st.status = PlayStatus::Failed;
                st.resolving_source = None;
                st.stream_url = None;
                st.failure = Some(PlaybackFailure {
                    code: FailureCode::AllSourcesFailed,
                    summary: "本地音频文件不存在或已移动，请重新扫描本地音乐库".into(),
                    summary_en:
                        "Local audio file not found or moved; please rescan your local library"
                            .into(),
                    attempts: vec![AttemptTrace {
                        source_name: "local-library".into(),
                        platform: Platform::Local,
                        quality,
                        failure_kind: FailureCode::AllSourcesFailed,
                        http_status: None,
                        detail: "local audio file missing on disk".into(),
                    }],
                    actions: vec!["retry".into()],
                });
            }
            self.broadcast_state();
            return self.snapshot();
        }

        // Stage 0b: In Local mode, prefer already-completed downloaded file for online tracks
        if settings.app_mode == AppMode::Local && preferred_quality.is_none() {
            if let Some(local_path) = self
                .storage
                .find_completed_download_path(&track.id)
                .filter(|p| crate::local_library::is_safe_local_audio_path(p, &download_root))
            {
                let token = self.proxy.register_local_file(local_path.clone());
                let q = if local_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("flac"))
                    .unwrap_or(false)
                {
                    Quality::Flac
                } else {
                    Quality::Mp3320k
                };
                if self.play_seq.load(Ordering::SeqCst) != seq {
                    return self.snapshot();
                }
                {
                    let mut st = self.state.write_or_recover();
                    st.status = PlayStatus::Playing;
                    st.resolving_source = None;
                    st.resolved_source_name = Some("Local File".into());
                    st.resolved_quality = Some(q);
                    st.stream_url = Some(format!("/api/stream/{token}"));
                    st.failure = None;
                }
                self.broadcast_state();
                return self.snapshot();
            }
        }

        // Stage 1: Plugin-owned tracks stay strictly inside their own plugin boundary (never leak to built-in/LX)
        if track.source == Platform::Plugin {
            self.update_resolving_label(seq, track.plugin_id.as_deref().unwrap_or("Plugin"));
            match self.plugins.resolve_playback(&track, quality).await {
                Ok(res) => {
                    if self.play_seq.load(Ordering::SeqCst) != seq {
                        return self.snapshot();
                    }
                    let token =
                        self.proxy
                            .register_with_headers(res.url, None, None, res.headers, true);
                    {
                        let mut st = self.state.write_or_recover();
                        st.status = PlayStatus::Playing;
                        st.resolving_source = None;
                        st.resolved_source_name = Some(res.source_label);
                        st.resolved_quality = Some(res.quality);
                        st.stream_url = Some(format!("/api/stream/{token}"));
                        st.failure = None;
                    }
                    self.broadcast_state();
                    return self.snapshot();
                }
                Err(err) => {
                    if self.play_seq.load(Ordering::SeqCst) != seq {
                        return self.snapshot();
                    }
                    {
                        let mut st = self.state.write_or_recover();
                        st.status = PlayStatus::Failed;
                        st.resolving_source = None;
                        st.stream_url = None;
                        st.failure = Some(PlaybackFailure {
                            code: FailureCode::AllSourcesFailed,
                            summary: format!("插件解析失败：{err}"),
                            summary_en: format!("Plugin playback failed: {err}"),
                            attempts: vec![AttemptTrace {
                                source_name: track
                                    .plugin_id
                                    .clone()
                                    .unwrap_or_else(|| "plugin".into()),
                                platform: Platform::Plugin,
                                quality,
                                failure_kind: FailureCode::AllSourcesFailed,
                                http_status: None,
                                detail: err,
                            }],
                            actions: vec!["retry".into()],
                        });
                    }
                    self.broadcast_state();
                    return self.snapshot();
                }
            }
        }

        // Stage 1b: Streaming Mode official direct playback (NetEase / QQ Music / YouTube Music)
        // YouTube Music (`Platform::Ytm`) always uses official InnerTube playback regardless of mode.
        let use_official_streaming = track.source == Platform::Ytm
            || (settings.app_mode == AppMode::Streaming
                && matches!(track.source, Platform::Wy | Platform::Tx));
        if use_official_streaming {
            let platform_label = match track.source {
                Platform::Wy => "网易云音乐官方直连",
                Platform::Tx => "QQ 音乐官方直连",
                Platform::Ytm => "YouTube Music 官方直连",
                _ => "Official Streaming",
            };
            self.update_resolving_label(seq, platform_label);
            match self
                .streaming
                .resolve_official_playback(&track, quality)
                .await
            {
                Ok(audio) => {
                    if self.play_seq.load(Ordering::SeqCst) != seq {
                        return self.snapshot();
                    }
                    let token = self.proxy.register_with_headers(
                        audio.url,
                        audio.content_type,
                        None,
                        audio.headers,
                        true,
                    );
                    {
                        let mut st = self.state.write_or_recover();
                        st.status = PlayStatus::Playing;
                        st.resolving_source = None;
                        st.resolved_source_name = Some(audio.source_label);
                        st.resolved_quality = Some(audio.quality);
                        st.stream_url = Some(format!("/api/stream/{token}"));
                        st.failure = None;
                    }
                    self.broadcast_state();
                    return self.snapshot();
                }
                Err(err) => {
                    // For Wy/Tx in Streaming Mode, only fall back to third-party resolvers if user explicitly opted in
                    if track.source != Platform::Ytm && settings.third_party_resolvers_enabled {
                        if let Some(snap) =
                            self.try_third_party_resolvers(&track, quality, seq).await
                        {
                            return snap;
                        }
                    }
                    if self.play_seq.load(Ordering::SeqCst) != seq {
                        return self.snapshot();
                    }
                    let failure_code = if err.contains("试听") || err.contains("VIP") {
                        FailureCode::PreviewOnlyRejected
                    } else {
                        FailureCode::AllSourcesFailed
                    };
                    {
                        let mut st = self.state.write_or_recover();
                        st.status = PlayStatus::Failed;
                        st.resolving_source = None;
                        st.stream_url = None;
                        st.failure = Some(PlaybackFailure {
                            code: failure_code,
                            summary: format!("官方直连播放失败：{err}"),
                            summary_en: format!("Official streaming playback failed: {err}"),
                            attempts: vec![AttemptTrace {
                                source_name: platform_label.into(),
                                platform: track.source,
                                quality,
                                failure_kind: failure_code,
                                http_status: None,
                                detail: err,
                            }],
                            actions: vec!["retry".into()],
                        });
                    }
                    self.broadcast_state();
                    return self.snapshot();
                }
            }
        }

        // Stage 2 (Local / Third-Party Source Mode): MeloX third-party fallback chain (runs BEFORE LX unless membership_only is enabled)
        if !settings.third_party_membership_only {
            if let Some(snap) = self.try_third_party_resolvers(&track, quality, seq).await {
                return snap;
            }
        }

        // Stage 3: Health-ranked LX scripts + cross-platform failover
        let notify_self = self.clone();
        let resolved = self
            .sources
            .resolve_audio(&track, quality, true, move |source_name| {
                notify_self.update_resolving_label(seq, source_name);
            })
            .await;

        if self.play_seq.load(Ordering::SeqCst) != seq {
            tracing::debug!(seq, track_id = %track.id, "discarding stale playback resolution");
            return self.snapshot();
        }

        match resolved {
            Ok(audio) => {
                tracing::info!(
                    seq,
                    track_id = %track.id,
                    source = %audio.source_name,
                    quality = audio.quality.as_str(),
                    "playback ready"
                );
                let token = self.proxy.register(audio.url, audio.content_type, None);
                let mut st = self.state.write_or_recover();
                st.status = PlayStatus::Playing;
                st.resolving_source = None;
                st.resolved_source_name = Some(audio.source_name);
                st.resolved_quality = Some(audio.quality);
                st.stream_url = Some(format!("/api/stream/{token}"));
                st.failure = None;
                if st.duration <= 0.0 && audio.matched_track.duration_secs > 0.0 {
                    st.duration = audio.matched_track.duration_secs;
                }
            }
            Err(failure) => {
                // When third_party_membership_only is enabled, fall back to third-party resolvers
                // only when primary LX scripts failed (e.g., VIP/trial/unavailable).
                if settings.third_party_membership_only {
                    if let Some(snap) = self.try_third_party_resolvers(&track, quality, seq).await {
                        return snap;
                    }
                }
                tracing::warn!(
                    seq,
                    track_id = %track.id,
                    code = ?failure.code,
                    attempts = failure.attempts.len(),
                    "playback resolution failed"
                );
                let mut st = self.state.write_or_recover();
                st.status = PlayStatus::Failed;
                st.resolving_source = None;
                st.stream_url = None;
                st.failure = Some(failure);
            }
        }
        self.broadcast_state();
        self.snapshot()
    }

    pub async fn retry_current(self: &Arc<Self>) -> PlayerSnapshot {
        let track = self.state.read_or_recover().track.clone();
        if let Some(t) = track {
            self.play_track(t, None, None).await
        } else {
            self.snapshot()
        }
    }

    pub async fn switch_quality(self: &Arc<Self>, quality: Quality) -> PlayerSnapshot {
        let track = self.state.read_or_recover().track.clone();
        if let Some(t) = track {
            self.play_track(t, None, Some(quality)).await
        } else {
            self.snapshot()
        }
    }

    pub async fn skip_next(self: &Arc<Self>) -> PlayerSnapshot {
        let next_entry = {
            let q = self.queue.read_or_recover();
            if q.is_empty() {
                return self.snapshot();
            }
            let st = self.state.read_or_recover();
            let idx = match st.play_mode {
                PlayMode::SingleLoop => st.queue_index.min(q.len() - 1),
                PlayMode::Shuffle if q.len() > 1 => {
                    let r = rand::random::<usize>() % q.len();
                    if r == st.queue_index {
                        (r + 1) % q.len()
                    } else {
                        r
                    }
                }
                _ => (st.queue_index + 1) % q.len(),
            };
            q.get(idx).cloned().map(|track| (idx, track))
        };
        if let Some((idx, track)) = next_entry {
            self.play_track_at(track, None, None, Some(idx)).await
        } else {
            self.snapshot()
        }
    }

    pub async fn skip_prev(self: &Arc<Self>) -> PlayerSnapshot {
        let prev_entry = {
            let q = self.queue.read_or_recover();
            if q.is_empty() {
                return self.snapshot();
            }
            let st = self.state.read_or_recover();
            let idx = if st.queue_index == 0 {
                q.len() - 1
            } else {
                st.queue_index - 1
            };
            q.get(idx).cloned().map(|track| (idx, track))
        };
        if let Some((idx, track)) = prev_entry {
            self.play_track_at(track, None, None, Some(idx)).await
        } else {
            self.snapshot()
        }
    }

    pub fn set_paused(&self, paused: bool) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            if st.track.is_some() && st.stream_url.is_some() {
                st.status = if paused {
                    PlayStatus::Paused
                } else {
                    PlayStatus::Playing
                };
            }
        }
        self.broadcast_state();
        self.snapshot()
    }

    pub fn seek(&self, offset_secs: f64) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            let clamped = if st.duration > 0.0 {
                offset_secs.clamp(0.0, st.duration)
            } else {
                offset_secs.max(0.0)
            };
            st.progress = clamped;
        }
        self.broadcast_state();
        self.snapshot()
    }

    pub fn set_volume(&self, volume: f32) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            st.volume = volume.clamp(0.0, 1.0);
        }
        self.broadcast_state();
        self.snapshot()
    }

    pub fn set_play_mode(&self, mode: PlayMode) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            st.play_mode = mode;
        }
        self.broadcast_state();
        self.snapshot()
    }

    pub fn update_progress(&self, progress: f64, duration: Option<f64>) {
        let mut st = self.state.write_or_recover();
        st.progress = progress.max(0.0);
        if let Some(d) = duration {
            if d.is_finite() && d > 0.0 {
                st.duration = d;
            }
        }
    }

    pub fn report_decode_error(&self, detail: String) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            let source_name = st
                .resolved_source_name
                .clone()
                .unwrap_or_else(|| "Stream".into());
            let platform = st
                .track
                .as_ref()
                .map(|t| t.source)
                .unwrap_or(crate::models::Platform::Kw);
            let quality = st.resolved_quality.unwrap_or(Quality::Mp3320k);
            tracing::warn!(
                track_id = ?st.track.as_ref().map(|t| &t.id),
                source = %source_name,
                platform = platform.as_str(),
                quality = quality.as_str(),
                detail = %detail,
                "client reported audio stream decode error"
            );

            st.status = PlayStatus::Failed;
            st.failure = Some(PlaybackFailure {
                code: FailureCode::StreamDecodeError,
                summary: format!("音频解码失败：{detail}"),
                summary_en: format!("Audio stream failed to decode: {detail}"),
                attempts: vec![AttemptTrace {
                    source_name,
                    platform,
                    quality,
                    failure_kind: FailureCode::StreamDecodeError,
                    http_status: None,
                    detail,
                }],
                actions: vec!["retry".into(), "resync".into(), "download".into()],
            });
        }
        self.broadcast_state();
        self.snapshot()
    }

    async fn try_third_party_resolvers(
        self: &Arc<Self>,
        track: &Track,
        quality: Quality,
        seq: u64,
    ) -> Option<PlayerSnapshot> {
        let notify_resolver = self.clone();
        if let Some(tp) = self
            .resolvers
            .resolve(track, quality, move |label| {
                notify_resolver.update_resolving_label(seq, label);
            })
            .await
        {
            if self.play_seq.load(Ordering::SeqCst) != seq {
                return Some(self.snapshot());
            }
            let token = self.proxy.register_with_headers(
                tp.url,
                None,
                None,
                std::collections::HashMap::new(),
                true,
            );
            {
                let mut st = self.state.write_or_recover();
                st.status = PlayStatus::Playing;
                st.resolving_source = None;
                st.resolved_source_name = Some(tp.source_label);
                st.resolved_quality = Some(tp.quality);
                st.stream_url = Some(format!("/api/stream/{token}"));
                st.failure = None;
            }
            self.broadcast_state();
            return Some(self.snapshot());
        }

        let notify_plugin_fb = self.clone();
        if let Some(pfb) = self
            .plugins
            .resolve_fallback(track, quality, move |label| {
                notify_plugin_fb.update_resolving_label(seq, label);
            })
            .await
        {
            if self.play_seq.load(Ordering::SeqCst) != seq {
                return Some(self.snapshot());
            }
            let token = self
                .proxy
                .register_with_headers(pfb.url, None, None, pfb.headers, true);
            {
                let mut st = self.state.write_or_recover();
                st.status = PlayStatus::Playing;
                st.resolving_source = None;
                st.resolved_source_name = Some(pfb.source_label);
                st.resolved_quality = Some(pfb.quality);
                st.stream_url = Some(format!("/api/stream/{token}"));
                st.failure = None;
            }
            self.broadcast_state();
            return Some(self.snapshot());
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::QualityInfo;

    fn make_track(id: &str, name: &str) -> Track {
        Track {
            id: id.to_string(),
            source: Platform::Local,
            songmid: id.to_string(),
            name: name.to_string(),
            singer: "Artist".to_string(),
            album_name: "Album".to_string(),
            album_id: "alb".to_string(),
            interval: "03:00".to_string(),
            duration_secs: 180.0,
            pic_url: None,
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
        }
    }

    fn make_player() -> (
        tempfile::TempDir,
        Arc<PlayerManager>,
        broadcast::Receiver<ServerEvent>,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let storage =
            Arc::new(Storage::open(&dir.path().join("1music.db"), dir.path().join("dl")).unwrap());
        let client = Client::new();
        let (tx, rx) = broadcast::channel(64);
        let sources = SourceManager::new(client.clone(), storage.clone(), tx.clone());
        let resolvers = ResolverManager::new(storage.clone(), tx.clone());
        let plugins = PluginManager::new(storage.clone(), tx.clone());
        let local_library = LocalLibrary::new(storage.clone());
        let streaming = StreamingManager::new(client.clone(), storage.clone(), tx.clone());
        let proxy = StreamProxy::new(client.clone());
        let player = PlayerManager::new(
            client,
            storage,
            sources,
            resolvers,
            plugins,
            local_library,
            streaming,
            proxy,
            tx,
        );
        (dir, player, rx)
    }

    #[test]
    fn enqueue_next_and_append_update_queue_and_emit_events() {
        let (_dir, player, mut rx) = make_player();
        let t1 = make_track("t1", "One");
        let t2 = make_track("t2", "Two");
        let t3 = make_track("t3", "Three");
        let t4 = make_track("t4", "Four");

        // Empty tracks rejected
        assert!(player.enqueue_next(vec![]).is_err());
        assert!(player.append_queue(vec![]).is_err());

        // Append into empty queue
        let q = player.append_queue(vec![t1.clone(), t3.clone()]).unwrap();
        assert_eq!(q.tracks.len(), 2);
        assert_eq!(q.queue_index, 0);
        assert_eq!(q.queue_len, 2);

        // Enqueue next inserts right after queue_index (0 -> index 1)
        let q = player.enqueue_next(vec![t2.clone()]).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["t1", "t2", "t3"]);
        assert_eq!(q.queue_index, 0);
        assert_eq!(q.queue_len, 3);

        // Append adds to end
        let q = player.append_queue(vec![t4.clone()]).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["t1", "t2", "t3", "t4"]);

        // Verify QueueUpdated events were emitted
        let mut saw_queue_updated = 0;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, ServerEvent::QueueUpdated) {
                saw_queue_updated += 1;
            }
        }
        assert_eq!(saw_queue_updated, 3);
    }

    #[test]
    fn reorder_reconciles_queue_index_across_all_directions() {
        let (_dir, player, _rx) = make_player();
        let tracks = vec![
            make_track("a", "A"),
            make_track("b", "B"),
            make_track("c", "C"),
            make_track("d", "D"),
        ];
        player.append_queue(tracks).unwrap();
        // Set active index to 1 ("b")
        player.state.write_or_recover().queue_index = 1;

        // Move item before active (0 -> 2): active shifts left to 0
        let q = player.reorder_queue(0, 2).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c", "a", "d"]);
        assert_eq!(q.queue_index, 0);
        assert_eq!(q.tracks[q.queue_index].id, "b");

        // Move active item itself (0 -> 2): active follows to 2
        let q = player.reorder_queue(0, 2).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "a", "b", "d"]);
        assert_eq!(q.queue_index, 2);
        assert_eq!(q.tracks[q.queue_index].id, "b");

        // Move item after active to before active (3 -> 1): active shifts right to 3
        let q = player.reorder_queue(3, 1).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "d", "a", "b"]);
        assert_eq!(q.queue_index, 3);
        assert_eq!(q.tracks[q.queue_index].id, "b");

        // Out-of-bounds rejected
        assert!(player.reorder_queue(0, 4).is_err());
        assert!(player.reorder_queue(4, 0).is_err());
    }

    #[test]
    fn remove_and_clear_reconcile_queue_index() {
        let (_dir, player, _rx) = make_player();
        let tracks = vec![
            make_track("a", "A"),
            make_track("b", "B"),
            make_track("c", "C"),
            make_track("d", "D"),
        ];
        player.append_queue(tracks).unwrap();
        {
            let mut st = player.state.write_or_recover();
            st.status = PlayStatus::Playing;
            st.track = Some(make_track("c", "C"));
            st.queue_index = 2;
        }

        // Remove item before active (index 0): active shifts left to 1
        let q = player.remove_queue_item(0).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c", "d"]);
        assert_eq!(q.queue_index, 1);
        assert_eq!(q.tracks[q.queue_index].id, "c");

        // Remove item after active (index 2): active stays 1
        let q = player.remove_queue_item(2).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c"]);
        assert_eq!(q.queue_index, 1);

        // Out-of-bounds remove rejected
        assert!(player.remove_queue_item(5).is_err());

        // Clear while active keeps only currently playing track
        let q = player.clear_queue();
        assert_eq!(q.tracks.len(), 1);
        assert_eq!(q.tracks[0].id, "c");
        assert_eq!(q.queue_index, 0);
        assert_eq!(q.queue_len, 1);

        // Clear while idle empties the entire queue
        {
            let mut st = player.state.write_or_recover();
            st.status = PlayStatus::Idle;
            st.track = None;
        }
        let q = player.clear_queue();
        assert!(q.tracks.is_empty());
        assert_eq!(q.queue_index, 0);
        assert_eq!(q.queue_len, 0);
    }

    #[tokio::test]
    async fn jump_to_queue_index_preserves_queue_and_rejects_oob() {
        let (_dir, player, _rx) = make_player();
        let tracks = vec![
            make_track("a", "A"),
            make_track("b", "B"),
            make_track("c", "C"),
        ];
        player.append_queue(tracks).unwrap();

        assert!(player.jump_to_queue_index(3).await.is_err());

        let snap = player.jump_to_queue_index(2).await.unwrap();
        assert_eq!(snap.queue_index, 2);
        assert_eq!(snap.queue_len, 3);
        assert_eq!(snap.track.as_ref().map(|t| t.id.as_str()), Some("c"));
        assert_eq!(player.queue_snapshot().tracks.len(), 3);
    }
}

pub mod proxy;

use crate::local_library::LocalLibrary;
use crate::models::{
    now_millis, AppMode, AttemptTrace, FailureCode, LyricBundle, PersistedPlayerSession, Platform,
    PlayMode, PlayStatus, PlaybackFailure, PlayerSnapshot, Quality, QueueSnapshot, ServerEvent,
    StreamingPlatform, Track,
};
use crate::openapi::resolve_synced_lyric_lines;
use crate::platforms;
use crate::player::proxy::StreamProxy;
use crate::plugins::PluginManager;
use crate::resolvers::ResolverManager;
use crate::sources::SourceManager;
use crate::storage::{expand_tilde, Storage};
use crate::streaming::StreamingManager;
use crate::sync_util::RwLockExt;
use reqwest::Client;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicI64, AtomicU64, Ordering},
    Arc, RwLock,
};
use tokio::sync::broadcast;

pub(crate) fn default_platform_referer(platform: Platform) -> Option<&'static str> {
    match platform {
        Platform::Wy => Some("https://music.163.com/"),
        Platform::Tx => Some("https://y.qq.com/"),
        Platform::Kw => Some("https://www.kuwo.cn/"),
        Platform::Kg => Some("https://www.kugou.com/"),
        Platform::Mg => Some("https://music.migu.cn/"),
        Platform::Ytm => Some("https://music.youtube.com/"),
        Platform::Local | Platform::Plugin => None,
    }
}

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
    last_session_save_ms: AtomicI64,
    last_lyric_line: RwLock<String>,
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
        let mut initial_state = PlayerSnapshot::default();
        let mut initial_queue = Vec::new();
        if let Some(sess) = storage.load_player_session() {
            initial_queue = sess.queue;
            let clamped_idx = if initial_queue.is_empty() {
                0
            } else {
                sess.queue_index.min(initial_queue.len() - 1)
            };
            initial_state.status = if sess.track.is_some() {
                PlayStatus::Paused
            } else {
                PlayStatus::Idle
            };
            initial_state.track = sess.track;
            initial_state.progress = if sess.progress.is_finite() {
                sess.progress.max(0.0)
            } else {
                0.0
            };
            initial_state.duration = if sess.duration.is_finite() {
                sess.duration.max(0.0)
            } else {
                0.0
            };
            initial_state.volume = if sess.volume.is_finite() {
                sess.volume.clamp(0.0, 1.0)
            } else {
                0.85
            };
            initial_state.play_mode = sess.play_mode;
            initial_state.queue_index = clamped_idx;
            initial_state.queue_len = initial_queue.len();
        }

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
            state: RwLock::new(initial_state),
            queue: RwLock::new(initial_queue),
            play_seq: AtomicU64::new(0),
            last_session_save_ms: AtomicI64::new(0),
            last_lyric_line: RwLock::new(String::new()),
        })
    }

    pub fn snapshot(&self) -> PlayerSnapshot {
        self.state.read_or_recover().clone()
    }

    fn build_queue_snapshot(q: &[Track], queue_index: usize, play_mode: PlayMode) -> QueueSnapshot {
        let clamped_idx = if q.is_empty() {
            0
        } else {
            queue_index.min(q.len() - 1)
        };
        let cloned = q.to_vec();
        QueueSnapshot {
            queue_len: cloned.len(),
            queue_index: clamped_idx,
            play_mode,
            queue: cloned.clone(),
            tracks: cloned,
        }
    }

    pub fn queue_snapshot(&self) -> QueueSnapshot {
        let q = self.queue.read_or_recover();
        let st = self.state.read_or_recover();
        Self::build_queue_snapshot(&q, st.queue_index, st.play_mode)
    }

    fn persist_session(&self) {
        let session = {
            let q = self.queue.read_or_recover();
            let st = self.state.read_or_recover();
            PersistedPlayerSession {
                track: st.track.clone(),
                queue: q.clone(),
                queue_index: st.queue_index,
                progress: st.progress,
                duration: st.duration,
                volume: st.volume,
                play_mode: st.play_mode,
            }
        };
        self.last_session_save_ms
            .store(now_millis(), Ordering::Relaxed);
        let _ = self.storage.save_player_session(&session);
    }

    fn broadcast_state(&self) {
        let snap = self.snapshot();
        let _ = self.events.send(ServerEvent::Player(snap));
    }

    fn broadcast_queue_updated(&self) {
        let _ = self.events.send(ServerEvent::QueueUpdated);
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
            Self::build_queue_snapshot(&q, st.queue_index, st.play_mode)
        };
        self.persist_session();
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
            Self::build_queue_snapshot(&q, st.queue_index, st.play_mode)
        };
        self.persist_session();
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
            Self::build_queue_snapshot(&q, st.queue_index, st.play_mode)
        };
        self.persist_session();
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
            Self::build_queue_snapshot(&q, st.queue_index, st.play_mode)
        };
        self.persist_session();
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
                let active_track = q
                    .get(st.queue_index)
                    .filter(|t| Some(&t.id) == st.track.as_ref().map(|cur| &cur.id))
                    .cloned()
                    .or_else(|| st.track.clone());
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
            Self::build_queue_snapshot(&q, st.queue_index, st.play_mode)
        };
        self.persist_session();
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
        Ok(self
            .play_track_at_index(track, None, None, Some(index))
            .await)
    }

    pub async fn resume_or_play(self: &Arc<Self>) -> PlayerSnapshot {
        enum Action {
            Unpause,
            ResolveRestored(Track, usize, f64),
            StartQueued(Track, usize),
            Noop,
        }
        let action = {
            let st = self.state.read_or_recover();
            if st.track.is_some() && st.stream_url.is_some() {
                Action::Unpause
            } else if let Some(ref tr) = st.track {
                Action::ResolveRestored(tr.clone(), st.queue_index, st.progress)
            } else {
                let q = self.queue.read_or_recover();
                if q.is_empty() {
                    Action::Noop
                } else {
                    let idx = st.queue_index.min(q.len() - 1);
                    Action::StartQueued(q[idx].clone(), idx)
                }
            }
        };
        match action {
            Action::Unpause => self.set_paused(false),
            Action::ResolveRestored(track, idx, saved_progress) => {
                let snap = self.play_track_at_index(track, None, None, Some(idx)).await;
                if saved_progress > 0.0 && snap.status == PlayStatus::Playing {
                    self.seek(saved_progress)
                } else {
                    snap
                }
            }
            Action::StartQueued(track, idx) => {
                self.play_track_at_index(track, None, None, Some(idx)).await
            }
            Action::Noop => self.snapshot(),
        }
    }

    fn finalize_playing_transition(
        &self,
        track: &Track,
        source_name: String,
        quality: Quality,
        stream_url: String,
        matched_duration: Option<f64>,
    ) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            st.status = PlayStatus::Playing;
            st.resolving_source = None;
            st.resolved_source_name = Some(source_name);
            st.resolved_quality = Some(quality);
            st.stream_url = Some(stream_url);
            st.failure = None;
            if let Some(d) = matched_duration {
                if st.duration <= 0.0 && d > 0.0 {
                    st.duration = d;
                }
            }
        }
        *self.last_lyric_line.write_or_recover() = String::new();
        if self.storage.record_play_history(track).is_ok() {
            let _ = self.events.send(ServerEvent::HistoryUpdated);
        }
        self.persist_session();
        self.broadcast_state();
        self.snapshot()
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
        self.play_track_at_index(track, queue, preferred_quality, None)
            .await
    }

    async fn play_track_at_index(
        self: &Arc<Self>,
        track: Track,
        queue: Option<Vec<Track>>,
        preferred_quality: Option<Quality>,
        explicit_index: Option<usize>,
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
        let queue_replaced = if let Some(q) = queue {
            if !q.is_empty() {
                *self.queue.write_or_recover() = q;
                queue_changed = true;
                true
            } else {
                false
            }
        } else {
            false
        };
        let current_queue_index = self.state.read_or_recover().queue_index;
        let (queue_index, queue_len) = {
            let mut q = self.queue.write_or_recover();
            if !queue_replaced {
                if let Some(idx) =
                    explicit_index.filter(|&i| q.get(i).map(|t| t.id == track.id).unwrap_or(false))
                {
                    (idx, q.len())
                } else if q
                    .get(current_queue_index)
                    .map(|t| t.id == track.id)
                    .unwrap_or(false)
                {
                    (current_queue_index, q.len())
                } else if let Some(pos) = q.iter().position(|t| t.id == track.id) {
                    (pos, q.len())
                } else {
                    q.push(track.clone());
                    queue_changed = true;
                    (q.len() - 1, q.len())
                }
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
            st.resolving_source = Some(if track.source == Platform::Local {
                "Local File".into()
            } else {
                "Searching healthy sources…".into()
            });
            st.resolved_source_name = None;
            st.resolved_quality = None;
            st.stream_url = None;
            st.failure = None;
            st.queue_index = queue_index;
            st.queue_len = queue_len;
        }
        self.persist_session();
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
        let download_root = PathBuf::from(expand_tilde(&settings.download_dir));

        // Stage 0a: Platform::Local is strictly terminal — never trusts client paths and never leaks online
        if track.source == Platform::Local {
            let safe_path = self
                .local_library
                .get_path(&track.id)
                .filter(|p| crate::local_library::is_safe_local_audio_path(p, &download_root));

            if let Some(local_path) = safe_path {
                let token = self.proxy.register_local_file(local_path.clone());
                let q = track
                    .qualities
                    .first()
                    .map(|qi| qi.quality)
                    .unwrap_or_else(|| {
                        let is_lossless = local_path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| {
                                e.eq_ignore_ascii_case("flac")
                                    || e.eq_ignore_ascii_case("wav")
                                    || e.eq_ignore_ascii_case("aiff")
                                    || e.eq_ignore_ascii_case("aif")
                            })
                            .unwrap_or(false);
                        if is_lossless {
                            Quality::Flac
                        } else {
                            Quality::Mp3320k
                        }
                    });
                if self.play_seq.load(Ordering::SeqCst) != seq {
                    return self.snapshot();
                }
                return self.finalize_playing_transition(
                    &track,
                    "Local File".into(),
                    q,
                    format!("/api/stream/{token}"),
                    None,
                );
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
                return self.finalize_playing_transition(
                    &track,
                    "Local File".into(),
                    q,
                    format!("/api/stream/{token}"),
                    None,
                );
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
                    return self.finalize_playing_transition(
                        &track,
                        res.source_label,
                        res.quality,
                        format!("/api/stream/{token}"),
                        None,
                    );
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
                        default_platform_referer(track.source).map(str::to_string),
                        audio.headers,
                        true,
                    );
                    return self.finalize_playing_transition(
                        &track,
                        audio.source_label,
                        audio.quality,
                        format!("/api/stream/{token}"),
                        None,
                    );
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

        // Stage 1c: In Streaming Mode, reject local-mode-only platforms explicitly instead of leaking to LX
        if settings.app_mode == AppMode::Streaming
            && matches!(track.source, Platform::Kw | Platform::Kg | Platform::Mg)
        {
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
                    summary: format!(
                        "当前处于官方流媒体模式，{} 曲目仅支持在本地/第三方音源模式下播放，请切换模式后重试",
                        track.source.as_str().to_uppercase()
                    ),
                    summary_en: format!(
                        "Streaming Mode is active; {} tracks belong to Local/Third-Party Source Mode. Switch to Local Mode to play this track.",
                        track.source.as_str().to_uppercase()
                    ),
                    attempts: vec![AttemptTrace {
                        source_name: "mode-guard".into(),
                        platform: track.source,
                        quality,
                        failure_kind: FailureCode::AllSourcesFailed,
                        http_status: None,
                        detail: "local-mode track cannot play via LX scripts while Streaming Mode is active".into(),
                    }],
                    actions: vec!["retry".into()],
                });
            }
            self.broadcast_state();
            return self.snapshot();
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
                let referer = default_platform_referer(audio.matched_track.source)
                    .or_else(|| default_platform_referer(track.source))
                    .map(str::to_string);
                let token = self.proxy.register(audio.url, audio.content_type, referer);
                return self.finalize_playing_transition(
                    &track,
                    audio.source_name,
                    audio.quality,
                    format!("/api/stream/{token}"),
                    Some(audio.matched_track.duration_secs),
                );
            }
            Err(mut failure) => {
                // When third_party_membership_only is enabled, fall back to third-party resolvers
                // only when primary LX scripts failed (e.g., VIP/trial/unavailable).
                if settings.third_party_membership_only {
                    if let Some(snap) = self.try_third_party_resolvers(&track, quality, seq).await {
                        return snap;
                    }
                }

                // In Local Mode, if LX & third-party sources failed and the user has a logged-in
                // official account for NetEase or QQ Music, try official direct streaming as fallback.
                if settings.app_mode == AppMode::Local {
                    let streaming_plat = match track.source {
                        Platform::Wy => Some(StreamingPlatform::Wy),
                        Platform::Tx => Some(StreamingPlatform::Tx),
                        _ => None,
                    };
                    if let Some(sp) = streaming_plat {
                        if self.streaming.has_logged_in_account(sp) {
                            let label = match sp {
                                StreamingPlatform::Wy => "网易云音乐官方直连",
                                StreamingPlatform::Tx => "QQ 音乐官方直连",
                                StreamingPlatform::Ytm => "YouTube Music 官方直连",
                            };
                            self.update_resolving_label(seq, label);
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
                                        default_platform_referer(track.source).map(str::to_string),
                                        audio.headers,
                                        true,
                                    );
                                    return self.finalize_playing_transition(
                                        &track,
                                        audio.source_label,
                                        audio.quality,
                                        format!("/api/stream/{token}"),
                                        None,
                                    );
                                }
                                Err(err) => {
                                    if self.play_seq.load(Ordering::SeqCst) != seq {
                                        return self.snapshot();
                                    }
                                    failure.attempts.push(AttemptTrace {
                                        source_name: label.into(),
                                        platform: track.source,
                                        quality,
                                        failure_kind: FailureCode::AllSourcesFailed,
                                        http_status: None,
                                        detail: err,
                                    });
                                }
                            }
                        }
                    }
                }

                if self.play_seq.load(Ordering::SeqCst) != seq {
                    return self.snapshot();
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
        let (track, idx) = {
            let st = self.state.read_or_recover();
            (st.track.clone(), st.queue_index)
        };
        if let Some(t) = track {
            self.play_track_at_index(t, None, None, Some(idx)).await
        } else {
            self.snapshot()
        }
    }

    pub async fn switch_quality(self: &Arc<Self>, quality: Quality) -> PlayerSnapshot {
        let (track, idx) = {
            let st = self.state.read_or_recover();
            (st.track.clone(), st.queue_index)
        };
        if let Some(t) = track {
            self.play_track_at_index(t, None, Some(quality), Some(idx))
                .await
        } else {
            self.snapshot()
        }
    }

    pub async fn skip_next(self: &Arc<Self>) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            if st.play_mode == PlayMode::SingleLoop && st.stream_url.is_some() {
                st.progress = 0.0;
                st.status = PlayStatus::Playing;
                let snap = st.clone();
                drop(st);
                self.persist_session();
                self.broadcast_state();
                return snap;
            }
        }
        let next_track = {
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
            q.get(idx).cloned().map(|t| (t, idx))
        };
        if let Some((track, idx)) = next_track {
            self.play_track_at_index(track, None, None, Some(idx)).await
        } else {
            self.snapshot()
        }
    }

    pub async fn skip_prev(self: &Arc<Self>) -> PlayerSnapshot {
        let prev_track = {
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
            q.get(idx).cloned().map(|t| (t, idx))
        };
        if let Some((track, idx)) = prev_track {
            self.play_track_at_index(track, None, None, Some(idx)).await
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
        self.persist_session();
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
        self.persist_session();
        self.broadcast_state();
        self.snapshot()
    }

    pub fn set_volume(&self, volume: f32) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            st.volume = volume.clamp(0.0, 1.0);
        }
        self.persist_session();
        self.broadcast_state();
        self.snapshot()
    }

    pub fn set_play_mode(&self, mode: PlayMode) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            st.play_mode = mode;
        }
        self.persist_session();
        self.broadcast_state();
        self.snapshot()
    }

    pub fn update_progress(&self, progress: f64, duration: Option<f64>) {
        let (track_id, lyric_bundle, next_progress) = {
            let mut st = self.state.write_or_recover();
            st.progress = progress.max(0.0);
            if let Some(d) = duration {
                if d.is_finite() && d > 0.0 {
                    st.duration = d;
                }
            }
            (
                st.track.as_ref().map(|t| t.id.clone()),
                st.lyric.clone(),
                st.progress,
            )
        };

        // Broadcast when active synced LRC line advances so Local Open API SSE stays live
        if let Some(ref tid) = track_id {
            if !lyric_bundle.lyric.is_empty() || !lyric_bundle.lxlyric.is_empty() {
                let offset_ms = self.storage.get_lyric_offset_ms(tid);
                let (_, full_line) =
                    resolve_synced_lyric_lines(&lyric_bundle, next_progress, offset_ms);
                let mut prev = self.last_lyric_line.write_or_recover();
                if *prev != full_line {
                    *prev = full_line;
                    drop(prev);
                    self.broadcast_state();
                }
            }
        }

        // Throttle SQLite session saves during playback to every >= 5 seconds
        let now = now_millis();
        let last_saved = self.last_session_save_ms.load(Ordering::Relaxed);
        if now.saturating_sub(last_saved) >= 5_000 {
            self.persist_session();
        }
    }

    pub fn report_decode_error(
        &self,
        detail: String,
        expected_stream_url: Option<&str>,
    ) -> PlayerSnapshot {
        {
            let mut st = self.state.write_or_recover();
            if let Some(expected) = expected_stream_url.map(str::trim).filter(|s| !s.is_empty()) {
                if st.stream_url.as_deref() != Some(expected) {
                    tracing::debug!(
                        expected_stream_url = expected,
                        current_stream_url = ?st.stream_url,
                        "ignoring stale audio decode error from previous track"
                    );
                    return st.clone();
                }
            }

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
            st.stream_url = None;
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
        let referer = default_platform_referer(track.source).map(str::to_string);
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
                referer.clone(),
                std::collections::HashMap::new(),
                true,
            );
            return Some(self.finalize_playing_transition(
                track,
                tp.source_label,
                tp.quality,
                format!("/api/stream/{token}"),
                None,
            ));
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
                .register_with_headers(pfb.url, None, referer, pfb.headers, true);
            return Some(self.finalize_playing_transition(
                track,
                pfb.source_label,
                pfb.quality,
                format!("/api/stream/{token}"),
                None,
            ));
        }

        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AppSettingsPatch, QualityInfo};

    fn make_track(id: &str, source: Platform) -> Track {
        Track {
            id: id.to_string(),
            source,
            songmid: id.to_string(),
            name: format!("Track {id}"),
            singer: "Artist".into(),
            album_name: String::new(),
            album_id: String::new(),
            interval: "03:00".into(),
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

    fn make_player_with_rx() -> (
        Arc<PlayerManager>,
        Arc<Storage>,
        broadcast::Receiver<ServerEvent>,
        tempfile::TempDir,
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
            storage.clone(),
            sources,
            resolvers,
            plugins,
            local_library,
            streaming,
            proxy,
            tx,
        );
        (player, storage, rx, dir)
    }

    fn make_player() -> (Arc<PlayerManager>, Arc<Storage>, tempfile::TempDir) {
        let (player, storage, _rx, dir) = make_player_with_rx();
        (player, storage, dir)
    }

    #[tokio::test]
    async fn decode_error_ignores_stale_stream_and_clears_stream_on_match() {
        let (player, _storage, _dir) = make_player();
        {
            let mut st = player.state.write_or_recover();
            st.status = PlayStatus::Playing;
            st.track = Some(make_track("kw_2", Platform::Kw));
            st.stream_url = Some("/api/stream/current".into());
        }

        // Stale decode error from an earlier track is ignored
        let ignored =
            player.report_decode_error("MEDIA_ERR_DECODE".into(), Some("/api/stream/previous"));
        assert_eq!(ignored.status, PlayStatus::Playing);
        assert_eq!(ignored.stream_url.as_deref(), Some("/api/stream/current"));
        assert!(ignored.failure.is_none());

        // Matching stream URL transitions to Failed and clears stream_url
        let accepted =
            player.report_decode_error("MEDIA_ERR_DECODE".into(), Some("/api/stream/current"));
        assert_eq!(accepted.status, PlayStatus::Failed);
        assert!(accepted.stream_url.is_none());
        assert!(accepted.failure.is_some());
    }

    #[tokio::test]
    async fn single_loop_skip_next_restarts_without_reresolving_and_streaming_mode_blocks_kw() {
        let (player, storage, _dir) = make_player();
        let t1 = make_track("kw_1", Platform::Kw);
        {
            *player.queue.write_or_recover() = vec![t1.clone()];
            let mut st = player.state.write_or_recover();
            st.status = PlayStatus::Paused;
            st.play_mode = PlayMode::SingleLoop;
            st.track = Some(t1.clone());
            st.stream_url = Some("/api/stream/keepme".into());
            st.progress = 120.0;
            st.queue_index = 0;
            st.queue_len = 1;
        }

        let looped = player.skip_next().await;
        assert_eq!(looped.status, PlayStatus::Playing);
        assert_eq!(looped.progress, 0.0);
        assert_eq!(looped.stream_url.as_deref(), Some("/api/stream/keepme"));

        let qsnap = player.queue_snapshot();
        assert_eq!(qsnap.queue.len(), 1);
        assert_eq!(qsnap.tracks.len(), 1);
        assert_eq!(qsnap.queue_index, 0);
        assert_eq!(qsnap.play_mode, PlayMode::SingleLoop);

        // In Streaming Mode, Kw track returns explicit failure instead of leaking to LX
        storage
            .update_settings(AppSettingsPatch {
                app_mode: Some(AppMode::Streaming),
                ..Default::default()
            })
            .unwrap();
        let blocked = player.play_track(t1, None, None).await;
        assert_eq!(blocked.status, PlayStatus::Failed);
        assert!(blocked.stream_url.is_none());
        let failure = blocked.failure.expect("explicit failure expected");
        assert_eq!(failure.attempts[0].source_name, "mode-guard");
    }

    #[test]
    fn enqueue_next_and_append_update_queue_and_emit_events() {
        let (player, _storage, mut rx, _dir) = make_player_with_rx();
        let t1 = make_track("t1", Platform::Local);
        let t2 = make_track("t2", Platform::Local);
        let t3 = make_track("t3", Platform::Local);
        let t4 = make_track("t4", Platform::Local);

        assert!(player.enqueue_next(vec![]).is_err());
        assert!(player.append_queue(vec![]).is_err());

        let q = player.append_queue(vec![t1.clone(), t3.clone()]).unwrap();
        assert_eq!(q.tracks.len(), 2);
        assert_eq!(q.queue.len(), 2);
        assert_eq!(q.queue_index, 0);
        assert_eq!(q.queue_len, 2);

        let q = player.enqueue_next(vec![t2.clone()]).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["t1", "t2", "t3"]);
        assert_eq!(q.queue_index, 0);
        assert_eq!(q.queue_len, 3);

        let q = player.append_queue(vec![t4.clone()]).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["t1", "t2", "t3", "t4"]);

        let mut saw_queue_updated = 0;
        while let Ok(ev) = rx.try_recv() {
            if matches!(ev, ServerEvent::QueueUpdated) {
                saw_queue_updated += 1;
            }
        }
        assert_eq!(saw_queue_updated, 3);
    }

    #[test]
    fn reorder_remove_and_clear_reconcile_queue_index_and_persist_session() {
        let (player, storage, _rx, _dir) = make_player_with_rx();
        let tracks = vec![
            make_track("a", Platform::Local),
            make_track("b", Platform::Local),
            make_track("c", Platform::Local),
            make_track("d", Platform::Local),
        ];
        player.append_queue(tracks).unwrap();
        player.state.write_or_recover().queue_index = 1;

        let q = player.reorder_queue(0, 2).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["b", "c", "a", "d"]);
        assert_eq!(q.queue_index, 0);

        let q = player.reorder_queue(0, 2).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["c", "a", "b", "d"]);
        assert_eq!(q.queue_index, 2);

        assert!(player.reorder_queue(0, 4).is_err());

        {
            let mut st = player.state.write_or_recover();
            st.status = PlayStatus::Playing;
            st.track = Some(make_track("b", Platform::Local));
            st.queue_index = 2;
        }

        let q = player.remove_queue_item(0).unwrap();
        let ids: Vec<&str> = q.tracks.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, vec!["a", "b", "d"]);
        assert_eq!(q.queue_index, 1);

        let q = player.clear_queue();
        assert_eq!(q.tracks.len(), 1);
        assert_eq!(q.tracks[0].id, "b");
        assert_eq!(q.queue_index, 0);

        // Verify persisted session hydrates into a fresh PlayerManager
        player.set_volume(0.64);
        player.set_play_mode(PlayMode::Shuffle);
        let client = Client::new();
        let (tx, _rx2) = broadcast::channel(16);
        let restored = PlayerManager::new(
            client.clone(),
            storage.clone(),
            SourceManager::new(client.clone(), storage.clone(), tx.clone()),
            ResolverManager::new(storage.clone(), tx.clone()),
            PluginManager::new(storage.clone(), tx.clone()),
            LocalLibrary::new(storage.clone()),
            StreamingManager::new(client.clone(), storage.clone(), tx.clone()),
            StreamProxy::new(client),
            tx,
        );
        let snap = restored.snapshot();
        assert_eq!(snap.status, PlayStatus::Paused);
        assert_eq!(snap.track.as_ref().map(|t| t.id.as_str()), Some("b"));
        assert!((snap.volume - 0.64).abs() < 1e-5);
        assert_eq!(snap.play_mode, PlayMode::Shuffle);
        assert_eq!(restored.queue_snapshot().tracks.len(), 1);
    }

    #[tokio::test]
    async fn jump_to_queue_index_preserves_queue_and_rejects_oob() {
        let (player, _storage, _dir) = make_player();
        let tracks = vec![
            make_track("a", Platform::Local),
            make_track("b", Platform::Local),
            make_track("c", Platform::Local),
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

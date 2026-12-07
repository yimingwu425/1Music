pub mod proxy;

use crate::local_library::LocalLibrary;
use crate::models::{
    AppMode, AttemptTrace, FailureCode, LyricBundle, Platform, PlayMode, PlayStatus,
    PlaybackFailure, PlayerSnapshot, Quality, ServerEvent, StreamingPlatform, Track,
};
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
    atomic::{AtomicU64, Ordering},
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

    pub fn queue_snapshot(&self) -> (Vec<Track>, usize, PlayMode) {
        let queue = self.queue.read_or_recover().clone();
        let st = self.state.read_or_recover();
        (queue, st.queue_index, st.play_mode)
    }

    fn broadcast_state(&self) {
        let snap = self.snapshot();
        let _ = self.events.send(ServerEvent::Player(snap));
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

        let queue_replaced = if let Some(q) = queue {
            if !q.is_empty() {
                *self.queue.write_or_recover() = q;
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
                    (q.len() - 1, q.len())
                }
            } else if let Some(pos) = q.iter().position(|t| t.id == track.id) {
                (pos, q.len())
            } else {
                q.push(track.clone());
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
                        default_platform_referer(track.source).map(str::to_string),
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
                .register_with_headers(pfb.url, None, referer, pfb.headers, true);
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
    use crate::models::AppSettingsPatch;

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

    fn make_player() -> (Arc<PlayerManager>, Arc<Storage>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let storage =
            Arc::new(Storage::open(&dir.path().join("1music.db"), dir.path().join("dl")).unwrap());
        let client = Client::new();
        let (tx, _rx) = broadcast::channel(64);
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

        let (q, qidx, mode) = player.queue_snapshot();
        assert_eq!(q.len(), 1);
        assert_eq!(qidx, 0);
        assert_eq!(mode, PlayMode::SingleLoop);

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
}

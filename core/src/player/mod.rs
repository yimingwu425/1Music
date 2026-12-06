pub mod proxy;

use crate::local_library::LocalLibrary;
use crate::models::{
    AppMode, AttemptTrace, FailureCode, LyricBundle, Platform, PlayMode, PlayStatus,
    PlaybackFailure, PlayerSnapshot, Quality, ServerEvent, Track,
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
        let seq = self.play_seq.fetch_add(1, Ordering::SeqCst) + 1;
        tracing::info!(
            seq,
            track_id = %track.id,
            platform = track.source.as_str(),
            name = %track.name,
            "starting playback resolution"
        );

        if let Some(q) = queue {
            if !q.is_empty() {
                *self.queue.write_or_recover() = q;
            }
        }
        let (queue_index, queue_len) = {
            let mut q = self.queue.write_or_recover();
            if let Some(pos) = q.iter().position(|t| t.id == track.id) {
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
            q.get(idx).cloned()
        };
        if let Some(track) = next_track {
            self.play_track(track, None, None).await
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
            q.get(idx).cloned()
        };
        if let Some(track) = prev_track {
            self.play_track(track, None, None).await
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

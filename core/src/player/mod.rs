pub mod proxy;

use crate::models::{
    AttemptTrace, FailureCode, LyricBundle, PlayMode, PlayStatus, PlaybackFailure, PlayerSnapshot,
    Quality, ServerEvent, Track,
};
use crate::platforms;
use crate::player::proxy::StreamProxy;
use crate::sources::SourceManager;
use crate::storage::Storage;
use crate::sync_util::RwLockExt;
use reqwest::Client;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, RwLock,
};
use tokio::sync::broadcast;

pub struct PlayerManager {
    client: Client,
    storage: Arc<Storage>,
    sources: Arc<SourceManager>,
    proxy: Arc<StreamProxy>,
    events: broadcast::Sender<ServerEvent>,
    state: RwLock<PlayerSnapshot>,
    queue: RwLock<Vec<Track>>,
    play_seq: AtomicU64,
}

impl PlayerManager {
    pub fn new(
        client: Client,
        storage: Arc<Storage>,
        sources: Arc<SourceManager>,
        proxy: Arc<StreamProxy>,
        events: broadcast::Sender<ServerEvent>,
    ) -> Arc<Self> {
        Arc::new(Self {
            client,
            storage,
            sources,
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

        // Spawn parallel lyric + cover enrichment so PlayDetail has lyrics ready immediately
        let lyric_self = self.clone();
        let lyric_track = track.clone();
        tokio::spawn(async move {
            let (lyric, pic) = tokio::join!(
                platforms::fetch_lyric(&lyric_self.client, &lyric_track),
                platforms::fetch_pic(&lyric_self.client, &lyric_track)
            );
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

        // Resolve audio URL with health scoring + automatic cross-platform failover
        let quality = preferred_quality.unwrap_or_else(|| self.storage.get_settings().play_quality);
        let notify_self = self.clone();
        let resolved = self
            .sources
            .resolve_audio(&track, quality, true, move |source_name| {
                if notify_self.play_seq.load(Ordering::SeqCst) == seq {
                    {
                        let mut st = notify_self.state.write_or_recover();
                        st.resolving_source = Some(source_name.to_string());
                    }
                    notify_self.broadcast_state();
                }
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
}

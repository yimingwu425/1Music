use super::probe::verify_audio_url;
use super::HealthEngine;
use crate::models::{AttemptTrace, FailureCode, Platform, PlaybackFailure, Quality, Track};
use crate::platforms::matcher::find_cross_platform_matches;
use crate::sources::sandbox::ScriptSandbox;
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::Client;
use std::sync::Arc;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct ResolvedAudio {
    pub url: String,
    pub quality: Quality,
    pub source_id: String,
    pub source_name: String,
    pub matched_track: Track,
    pub content_type: Option<String>,
    pub total_bytes: Option<u64>,
    pub attempts: Vec<AttemptTrace>,
}

struct SourceAttemptOutcome {
    source_id: String,
    source_name: String,
    platform: Platform,
    resolved: Option<(ResolvedAudio, u32)>,
    traces: Vec<AttemptTrace>,
    last_error: String,
}

async fn probe_single_sandbox(
    client: Client,
    sb: Arc<ScriptSandbox>,
    track: Track,
    preferred_quality: Quality,
    qualities: Vec<Quality>,
) -> SourceAttemptOutcome {
    let mut traces = Vec::new();
    let mut last_error = String::new();

    for q in qualities {
        if !sb.supports(track.source, q) {
            continue;
        }
        let started = Instant::now();
        match sb.resolve_music_url(&track, q).await {
            Ok(url) => match verify_audio_url(&client, &url, track.duration_secs).await {
                Ok(verified) => {
                    let latency = started.elapsed().as_millis() as u32;
                    tracing::info!(
                        track_id = %track.id,
                        platform = track.source.as_str(),
                        source = %sb.record.name,
                        preferred_quality = preferred_quality.as_str(),
                        resolved_quality = q.as_str(),
                        latency_ms = latency,
                        downgraded = q != preferred_quality,
                        "resolved and verified audio stream"
                    );
                    let resolved = ResolvedAudio {
                        url,
                        quality: q,
                        source_id: sb.record.id.clone(),
                        source_name: sb.record.name.clone(),
                        matched_track: track.clone(),
                        content_type: verified.content_type,
                        total_bytes: verified.total_bytes,
                        attempts: traces.clone(),
                    };
                    return SourceAttemptOutcome {
                        source_id: sb.record.id.clone(),
                        source_name: sb.record.name.clone(),
                        platform: track.source,
                        resolved: Some((resolved, latency)),
                        traces,
                        last_error,
                    };
                }
                Err(verr) => {
                    tracing::debug!(
                        track_id = %track.id,
                        platform = track.source.as_str(),
                        source = %sb.record.name,
                        quality = q.as_str(),
                        kind = ?verr.kind,
                        http_status = ?verr.http_status,
                        detail = %verr.detail,
                        "audio URL verification failed; trying next quality"
                    );
                    last_error = verr.detail.clone();
                    traces.push(AttemptTrace {
                        source_name: sb.record.name.clone(),
                        platform: track.source,
                        quality: q,
                        failure_kind: verr.kind,
                        http_status: verr.http_status,
                        detail: verr.detail,
                    });
                    if matches!(verr.kind, FailureCode::NetworkTimeout) {
                        break;
                    }
                }
            },
            Err(err) => {
                let kind = if err.contains("timed out") {
                    FailureCode::NetworkTimeout
                } else {
                    FailureCode::AllSourcesFailed
                };
                tracing::debug!(
                    track_id = %track.id,
                    platform = track.source.as_str(),
                    source = %sb.record.name,
                    quality = q.as_str(),
                    kind = ?kind,
                    error = %err,
                    "source script URL resolution failed"
                );
                last_error = err.clone();
                traces.push(AttemptTrace {
                    source_name: sb.record.name.clone(),
                    platform: track.source,
                    quality: q,
                    failure_kind: kind,
                    http_status: None,
                    detail: err,
                });
                if kind == FailureCode::NetworkTimeout {
                    break;
                }
            }
        }
    }

    SourceAttemptOutcome {
        source_id: sb.record.id.clone(),
        source_name: sb.record.name.clone(),
        platform: track.source,
        resolved: None,
        traces,
        last_error,
    }
}

impl HealthEngine {
    #[allow(clippy::too_many_arguments)]
    pub async fn try_resolve_track_on_platform(
        &self,
        client: &Client,
        sandboxes: &[Arc<ScriptSandbox>],
        track: &Track,
        preferred_quality: Quality,
        max_sources_per_platform: usize,
        attempts: &mut Vec<AttemptTrace>,
        on_attempt: &mut (dyn FnMut(&str) + Send),
    ) -> Option<ResolvedAudio> {
        let qualities = Quality::cascade_from(preferred_quality);

        // Rank eligible sources for this platform (active first, highest health score, lowest latency)
        let mut ordered_sources: Vec<Arc<ScriptSandbox>> = Vec::new();
        for &q in &qualities {
            for sb in self.rank_candidates(sandboxes, track.source, q) {
                if !ordered_sources.iter().any(|x| x.record.id == sb.record.id) {
                    ordered_sources.push(sb);
                }
            }
        }

        let selected: Vec<Arc<ScriptSandbox>> = ordered_sources
            .into_iter()
            .take(max_sources_per_platform)
            .collect();

        // Race verified-healthy (Tier 0) sources first in waves of 4, then fall back to
        // remaining candidates in waves of 4 (up to max_sources_per_platform total).
        const WAVE_SIZE: usize = 4;
        let now = crate::models::now_millis();
        let mut tier0 = Vec::new();
        let mut rest = Vec::new();
        for sb in selected {
            let h = self.get(&sb.record.id, track.source);
            if h.cooldown_until <= now && h.last_ok_at.is_some() && h.score >= 55.0 {
                tier0.push(sb);
            } else {
                rest.push(sb);
            }
        }
        for wave in tier0.chunks(WAVE_SIZE).chain(rest.chunks(WAVE_SIZE)) {
            if let Some(first) = wave.first() {
                on_attempt(&first.record.name);
            }

            let mut race = FuturesUnordered::new();
            for sb in wave {
                race.push(probe_single_sandbox(
                    client.clone(),
                    sb.clone(),
                    track.clone(),
                    preferred_quality,
                    qualities.clone(),
                ));
            }

            while let Some(outcome) = race.next().await {
                if let Some((mut resolved, latency)) = outcome.resolved {
                    self.record_success(&outcome.source_id, outcome.platform, latency);
                    attempts.extend(outcome.traces);
                    resolved.attempts = attempts.clone();
                    return Some(resolved);
                }
                if !outcome.traces.is_empty() {
                    attempts.extend(outcome.traces);
                }
                self.record_failure(&outcome.source_id, outcome.platform, &outcome.last_error);
                tracing::debug!(
                    source = %outcome.source_name,
                    platform = outcome.platform.as_str(),
                    "concurrent source candidate exhausted"
                );
            }
        }

        None
    }

    pub async fn resolve_with_failover(
        &self,
        client: &Client,
        sandboxes: &[Arc<ScriptSandbox>],
        track: &Track,
        preferred_quality: Quality,
        allow_cross_platform: bool,
        mut on_attempt: impl FnMut(&str) + Send,
    ) -> Result<ResolvedAudio, PlaybackFailure> {
        if sandboxes.is_empty() {
            tracing::warn!(track_id = %track.id, "resolve aborted: no synced sources loaded");
            return Err(PlaybackFailure {
                code: FailureCode::NoSyncedSources,
                summary: "尚未同步到可用音源，请点击顶部音源状态重新同步。".into(),
                summary_en: "No synced music sources yet. Click the source pill to sync.".into(),
                attempts: Vec::new(),
                actions: vec!["resync".into(), "retry".into()],
            });
        }

        let mut attempts = Vec::new();

        // Phase 1: Race up to 8 native-platform ranked sources in waves of 4
        if let Some(resolved) = self
            .try_resolve_track_on_platform(
                client,
                sandboxes,
                track,
                preferred_quality,
                8,
                &mut attempts,
                &mut on_attempt,
            )
            .await
        {
            return Ok(resolved);
        }

        // Phase 2: Cross-platform automatic failover (race top candidates across matched platforms)
        if allow_cross_platform {
            tracing::info!(
                track_id = %track.id,
                native_platform = track.source.as_str(),
                native_attempts = attempts.len(),
                "native platform resolution exhausted; starting cross-platform failover"
            );
            let matches = find_cross_platform_matches(client, track, &Platform::ALL).await;
            let qualities = Quality::cascade_from(preferred_quality);
            let mut cross_race = FuturesUnordered::new();

            for alt_track in matches.into_iter().take(3) {
                let mut alt_sources: Vec<Arc<ScriptSandbox>> = Vec::new();
                for &q in &qualities {
                    for sb in self.rank_candidates(sandboxes, alt_track.source, q) {
                        if !alt_sources.iter().any(|x| x.record.id == sb.record.id) {
                            alt_sources.push(sb);
                        }
                    }
                }
                for sb in alt_sources.into_iter().take(2) {
                    cross_race.push(probe_single_sandbox(
                        client.clone(),
                        sb,
                        alt_track.clone(),
                        preferred_quality,
                        qualities.clone(),
                    ));
                }
            }

            if !cross_race.is_empty() {
                on_attempt("Cross-platform failover");
            }

            while let Some(outcome) = cross_race.next().await {
                if let Some((mut resolved, latency)) = outcome.resolved {
                    self.record_success(&outcome.source_id, outcome.platform, latency);
                    attempts.extend(outcome.traces);
                    resolved.attempts = attempts.clone();
                    tracing::info!(
                        orig_track_id = %track.id,
                        matched_track_id = %resolved.matched_track.id,
                        matched_platform = outcome.platform.as_str(),
                        source = %resolved.source_name,
                        "cross-platform failover succeeded"
                    );
                    return Ok(resolved);
                }
                if !outcome.traces.is_empty() {
                    attempts.extend(outcome.traces);
                }
                self.record_failure(&outcome.source_id, outcome.platform, &outcome.last_error);
            }
        }

        let failure = build_playback_failure(attempts);
        tracing::warn!(
            track_id = %track.id,
            code = ?failure.code,
            attempts = failure.attempts.len(),
            "all audio resolution attempts failed"
        );
        Err(failure)
    }
}

pub fn build_playback_failure(attempts: Vec<AttemptTrace>) -> PlaybackFailure {
    let preview_only = !attempts.is_empty()
        && attempts
            .iter()
            .all(|a| a.failure_kind == FailureCode::PreviewOnlyRejected);
    let copyright = !attempts.is_empty()
        && attempts
            .iter()
            .all(|a| a.failure_kind == FailureCode::CopyrightRestricted);
    let timeout = !attempts.is_empty()
        && attempts
            .iter()
            .all(|a| a.failure_kind == FailureCode::NetworkTimeout);

    let (code, summary, summary_en) = if preview_only {
        (
            FailureCode::PreviewOnlyRejected,
            "所有音源仅返回 30 秒试听片段，已自动拦截。".into(),
            "All sources only returned 30s VIP preview clips and were rejected.".into(),
        )
    } else if copyright {
        (
            FailureCode::CopyrightRestricted,
            "该曲目在当前音源中受版权或会员限制（HTTP 403）。".into(),
            "Track is restricted by copyright or VIP gate across attempted sources (HTTP 403)."
                .into(),
        )
    } else if timeout {
        (
            FailureCode::NetworkTimeout,
            "音源请求超时，请检查网络连接后重试。".into(),
            "Source requests timed out. Check your network connection and retry.".into(),
        )
    } else {
        let count = attempts.len();
        (
            FailureCode::AllSourcesFailed,
            format!("已尝试 {count} 次音源解析（含跨平台切换），暂未获取到有效完整音频流。"),
            format!(
                "Attempted {count} source resolutions (including cross-platform failover) without a valid audio stream."
            ),
        )
    };

    PlaybackFailure {
        code,
        summary,
        summary_en,
        attempts,
        actions: vec!["retry".into(), "resync".into(), "download".into()],
    }
}

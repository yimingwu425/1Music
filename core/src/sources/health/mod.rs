mod failover;
mod probe;

pub use self::failover::{build_playback_failure, ResolvedAudio};
pub use self::probe::{verify_audio_url, VerifiedUrl, VerifyError};

use crate::models::{now_millis, Platform, Quality, SourceHealthRecord};
use crate::sources::sandbox::ScriptSandbox;
use crate::storage::Storage;
use crate::sync_util::RwLockExt;
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

const HEALTH_TTL_MS: i64 = 30 * 60 * 1000;

pub struct HealthEngine {
    storage: Arc<Storage>,
    records: RwLock<HashMap<(String, Platform), SourceHealthRecord>>,
}

impl HealthEngine {
    pub fn new(storage: Arc<Storage>) -> Self {
        let initial = storage.get_health_map();
        Self {
            storage,
            records: RwLock::new(initial),
        }
    }

    pub fn snapshot_map(&self) -> HashMap<(String, Platform), SourceHealthRecord> {
        self.records.read_or_recover().clone()
    }

    pub fn get(&self, source_id: &str, platform: Platform) -> SourceHealthRecord {
        let guard = self.records.read_or_recover();
        guard
            .get(&(source_id.to_string(), platform))
            .cloned()
            .unwrap_or(SourceHealthRecord {
                source_id: source_id.to_string(),
                platform,
                score: 50.0,
                consecutive_failures: 0,
                cooldown_until: 0,
                avg_latency_ms: 800,
                last_ok_at: None,
                last_fail_at: None,
                last_error: None,
            })
    }

    pub fn record_success(&self, source_id: &str, platform: Platform, latency_ms: u32) {
        let now = now_millis();
        let rec = {
            let mut guard = self.records.write_or_recover();
            let entry =
                guard
                    .entry((source_id.to_string(), platform))
                    .or_insert(SourceHealthRecord {
                        source_id: source_id.to_string(),
                        platform,
                        score: 50.0,
                        consecutive_failures: 0,
                        cooldown_until: 0,
                        avg_latency_ms: latency_ms,
                        last_ok_at: None,
                        last_fail_at: None,
                        last_error: None,
                    });
            entry.score = (entry.score + 20.0).min(100.0);
            entry.consecutive_failures = 0;
            entry.cooldown_until = 0;
            entry.avg_latency_ms = if entry.last_ok_at.is_some() {
                ((entry.avg_latency_ms as u64 * 7 + latency_ms as u64 * 3) / 10) as u32
            } else {
                latency_ms
            };
            entry.last_ok_at = Some(now);
            entry.last_error = None;
            entry.clone()
        };
        tracing::debug!(
            source_id,
            platform = platform.as_str(),
            score = rec.score,
            latency_ms,
            "source health recorded success"
        );
        let _ = self.storage.upsert_health(&rec);
    }

    pub fn record_failure(&self, source_id: &str, platform: Platform, error: &str) {
        let now = now_millis();
        let rec = {
            let mut guard = self.records.write_or_recover();
            let entry =
                guard
                    .entry((source_id.to_string(), platform))
                    .or_insert(SourceHealthRecord {
                        source_id: source_id.to_string(),
                        platform,
                        score: 50.0,
                        consecutive_failures: 0,
                        cooldown_until: 0,
                        avg_latency_ms: 800,
                        last_ok_at: None,
                        last_fail_at: None,
                        last_error: None,
                    });
            entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
            entry.score = (entry.score - 35.0).max(0.0);
            let cooldown_ms = match entry.consecutive_failures {
                1 => 2 * 60 * 1000,
                2 => 10 * 60 * 1000,
                _ => 30 * 60 * 1000,
            };
            entry.cooldown_until = now + cooldown_ms;
            entry.last_fail_at = Some(now);
            entry.last_error = Some(error.chars().take(240).collect());
            entry.clone()
        };
        tracing::warn!(
            source_id,
            platform = platform.as_str(),
            score = rec.score,
            consecutive_failures = rec.consecutive_failures,
            error = %error,
            "source health demoted after failure"
        );
        let _ = self.storage.upsert_health(&rec);
    }

    pub fn is_freshly_healthy(&self, source_id: &str, platform: Platform) -> bool {
        let rec = self.get(source_id, platform);
        let now = now_millis();
        rec.score >= 60.0
            && rec.cooldown_until <= now
            && rec
                .last_ok_at
                .map(|t| now.saturating_sub(t) < HEALTH_TTL_MS)
                .unwrap_or(false)
    }

    pub fn rank_candidates(
        &self,
        sandboxes: &[Arc<ScriptSandbox>],
        platform: Platform,
        quality: Quality,
    ) -> Vec<Arc<ScriptSandbox>> {
        let now = now_millis();
        let mut eligible: Vec<(bool, f32, u32, Arc<ScriptSandbox>)> = sandboxes
            .iter()
            .filter(|sb| sb.supports(platform, quality))
            .map(|sb| {
                let h = self.get(&sb.record.id, platform);
                let in_cooldown = h.cooldown_until > now;
                (in_cooldown, h.score, h.avg_latency_ms, sb.clone())
            })
            .collect();

        // Active (not in cooldown) first, then highest score, then lowest latency
        eligible.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| a.2.cmp(&b.2))
        });

        eligible.into_iter().map(|(_, _, _, sb)| sb).collect()
    }

    pub fn count_healthy_summary(
        &self,
        sandboxes: &[Arc<ScriptSandbox>],
    ) -> (usize, HashMap<String, usize>) {
        let now = now_millis();
        let mut by_platform: HashMap<String, usize> = Platform::ALL
            .iter()
            .map(|p| (p.as_str().to_string(), 0))
            .collect();
        let mut healthy_source_ids = std::collections::HashSet::new();

        for sb in sandboxes {
            for &p in sb.declared.platforms.keys() {
                let h = self.get(&sb.record.id, p);
                if h.score >= 55.0 && h.cooldown_until <= now && h.last_ok_at.is_some() {
                    *by_platform.entry(p.as_str().to_string()).or_insert(0) += 1;
                    healthy_source_ids.insert(sb.record.id.clone());
                }
            }
        }
        (healthy_source_ids.len(), by_platform)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{FailureCode, QualityInfo, SourceScriptRecord, Track};
    use axum::{http::StatusCode, response::IntoResponse, routing::get, Router};
    use reqwest::Client;

    async fn spawn_mock_audio_server() -> String {
        let app = Router::new()
            .route(
                "/good.flac",
                get(|| async {
                    let mut bytes = b"fLaC".to_vec();
                    bytes.extend_from_slice(&vec![0u8; 4092]);
                    (
                        StatusCode::PARTIAL_CONTENT,
                        [
                            ("content-type", "audio/flac"),
                            ("content-range", "bytes 0-4095/5242880"),
                        ],
                        bytes,
                    )
                        .into_response()
                }),
            )
            .route(
                "/preview.mp3",
                get(|| async {
                    let mut bytes = b"ID3\x03\x00".to_vec();
                    bytes.extend_from_slice(&vec![0u8; 4091]);
                    (
                        StatusCode::PARTIAL_CONTENT,
                        [
                            ("content-type", "audio/mpeg"),
                            ("content-range", "bytes 0-4095/120000"),
                        ],
                        bytes,
                    )
                        .into_response()
                }),
            )
            .route(
                "/html_err",
                get(|| async {
                    (
                        StatusCode::OK,
                        [("content-type", "text/html; charset=utf-8")],
                        "<html><body>Blocked</body></html>",
                    )
                        .into_response()
                }),
            );

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        format!("http://{addr}")
    }

    #[tokio::test]
    async fn verifies_good_flac_and_rejects_preview_and_html() {
        let base = spawn_mock_audio_server().await;
        let client = Client::new();

        let ok = verify_audio_url(&client, &format!("{base}/good.flac"), 240.0).await;
        assert!(ok.is_ok());

        let preview = verify_audio_url(&client, &format!("{base}/preview.mp3"), 240.0)
            .await
            .unwrap_err();
        assert_eq!(preview.kind, FailureCode::PreviewOnlyRejected);

        let html = verify_audio_url(&client, &format!("{base}/html_err"), 240.0)
            .await
            .unwrap_err();
        assert_eq!(html.kind, FailureCode::AllSourcesFailed);
    }

    #[tokio::test]
    async fn failover_skips_broken_source_and_demotes_its_score() {
        let base = spawn_mock_audio_server().await;
        let dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(
            Storage::open(&dir.path().join("db.sqlite"), dir.path().to_path_buf()).unwrap(),
        );
        let engine = HealthEngine::new(storage);
        let client = Client::new();

        let bad_script = format!(
            r#"
const {{ EVENT_NAMES, on, send }} = globalThis.lx;
on(EVENT_NAMES.request, () => Promise.resolve("{base}/preview.mp3"));
send(EVENT_NAMES.inited, {{ status: true, sources: {{ kw: {{ actions: ['musicUrl'], qualitys: ['flac'] }} }} }});
"#
        );
        let good_script = format!(
            r#"
const {{ EVENT_NAMES, on, send }} = globalThis.lx;
on(EVENT_NAMES.request, () => Promise.resolve("{base}/good.flac"));
send(EVENT_NAMES.inited, {{ status: true, sources: {{ kw: {{ actions: ['musicUrl'], qualitys: ['flac'] }} }} }});
"#
        );

        let mk_rec = |id: &str, name: &str, script: String| SourceScriptRecord {
            id: id.into(),
            name: name.into(),
            version: "1.0".into(),
            author: "test".into(),
            description: String::new(),
            sync_repo: "test".into(),
            sync_path: format!("{id}.js"),
            content_hash: id.into(),
            script,
            updated_at: now_millis(),
            declared_platforms: vec![Platform::Kw],
            init_error: None,
            enabled: true,
            origin: "synced".into(),
        };

        let sb_bad = ScriptSandbox::load(mk_rec("s_bad", "BadSource", bad_script), client.clone())
            .await
            .unwrap();
        let sb_good =
            ScriptSandbox::load(mk_rec("s_good", "GoodSource", good_script), client.clone())
                .await
                .unwrap();

        // Give BadSource higher initial score so it is tried first
        engine.record_success("s_bad", Platform::Kw, 100);

        let track = Track {
            id: "kw_1".into(),
            source: Platform::Kw,
            songmid: "1".into(),
            name: "晴天".into(),
            singer: "周杰伦".into(),
            album_name: String::new(),
            album_id: String::new(),
            interval: "04:00".into(),
            duration_secs: 240.0,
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
        };

        let resolved = engine
            .resolve_with_failover(
                &client,
                &[sb_bad, sb_good],
                &track,
                Quality::Flac,
                false,
                |_| {},
            )
            .await
            .unwrap();

        assert_eq!(resolved.source_id, "s_good");
        assert!(resolved.url.ends_with("/good.flac"));
        assert!(engine.get("s_bad", Platform::Kw).score < 50.0);
        assert!(engine.get("s_good", Platform::Kw).score > 50.0);
    }
}

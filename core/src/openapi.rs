use crate::api::AppState;
use crate::models::{LyricBundle, PlayStatus, PlayerSnapshot, ServerEvent};
use crate::security::{build_cors_layer, openapi_guard_middleware, OpenApiSecurity};
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::middleware;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::collections::HashSet;
use std::convert::Infallible;
use std::time::Duration;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt as _;

#[derive(Debug, Deserialize)]
struct StatusQuery {
    #[serde(default)]
    filter: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SeekQuery {
    #[serde(default)]
    offset: f64,
}

fn parse_lrc_entries(raw: &str) -> Vec<(f64, String)> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    let mut entries = Vec::new();
    for raw_line in raw.lines() {
        let mut rest = raw_line.trim();
        if rest.is_empty() {
            continue;
        }
        let mut times = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(close_idx) = after_open.find(']') else {
                break;
            };
            let tag = &after_open[..close_idx];
            if let Some((min_s, sec_part)) = tag.split_once(':') {
                if let Ok(mins) = min_s.trim().parse::<u64>() {
                    let (sec_s, frac_s) = match sec_part.split_once(['.', ':']) {
                        Some((s, f)) => (s, Some(f)),
                        None => (sec_part, None),
                    };
                    if let Ok(secs) = sec_s.trim().parse::<u64>() {
                        let frac = match frac_s {
                            Some(f) if f.len() == 1 => f.parse::<f64>().ok().map(|v| v / 10.0),
                            Some(f) if f.len() == 2 => f.parse::<f64>().ok().map(|v| v / 100.0),
                            Some(f) if f.len() == 3 => f.parse::<f64>().ok().map(|v| v / 1000.0),
                            Some(_) => None,
                            None => Some(0.0),
                        };
                        if let Some(fr) = frac {
                            times.push((mins as f64) * 60.0 + (secs as f64) + fr);
                            rest = &after_open[close_idx + 1..];
                            continue;
                        }
                    }
                }
            }
            break;
        }
        if times.is_empty() {
            continue;
        }
        // Strip inline word-level `<offset,duration>` tags if present (e.g. lxlyric)
        let mut cleaned = String::with_capacity(rest.len());
        let mut chars = rest.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '<' {
                let mut lookahead = chars.clone();
                let mut valid_tag = false;
                let mut saw_digit = false;
                for c in lookahead.by_ref() {
                    if c == '>' {
                        valid_tag = saw_digit;
                        break;
                    }
                    if c.is_ascii_digit() || c == ',' {
                        if c.is_ascii_digit() {
                            saw_digit = true;
                        }
                    } else {
                        break;
                    }
                }
                if valid_tag {
                    for c in chars.by_ref() {
                        if c == '>' {
                            break;
                        }
                    }
                    continue;
                }
            }
            cleaned.push(ch);
        }
        let text = cleaned.trim();
        if text.is_empty() {
            continue;
        }
        for t in times {
            entries.push((t, text.to_string()));
        }
    }
    entries.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    entries
}

/// Resolve the active synced lyric line (`lyricLineText`) and full bilingual line
/// (`lyricLineAllText`, including matching translation if available) at `progress_secs`.
pub fn resolve_synced_lyric_lines(
    bundle: &LyricBundle,
    progress_secs: f64,
    offset_ms: i64,
) -> (String, String) {
    let source = if !bundle.lyric.trim().is_empty() {
        &bundle.lyric
    } else {
        &bundle.lxlyric
    };
    let main_lines = parse_lrc_entries(source);
    if main_lines.is_empty() {
        return (String::new(), String::new());
    }
    let effective = (progress_secs + (offset_ms as f64) / 1000.0).max(0.0) + 0.12;
    let mut active_idx: Option<usize> = None;
    for (i, (time, _)) in main_lines.iter().enumerate() {
        if *time <= effective {
            active_idx = Some(i);
        } else {
            break;
        }
    }
    let Some(idx) = active_idx else {
        return (String::new(), String::new());
    };
    let (line_time, ref line_text) = main_lines[idx];
    let trans_lines = parse_lrc_entries(&bundle.tlyric);
    if trans_lines.is_empty() {
        return (line_text.clone(), line_text.clone());
    }
    let mut best_trans: Option<&str> = None;
    let mut best_diff = 0.60f64;
    for (t_time, t_text) in &trans_lines {
        let diff = (*t_time - line_time).abs();
        if diff < best_diff {
            best_diff = diff;
            best_trans = Some(t_text.as_str());
        }
    }
    match best_trans {
        Some(tr) if !tr.is_empty() && tr != line_text => {
            (line_text.clone(), format!("{line_text}\n{tr}"))
        }
        _ => (line_text.clone(), line_text.clone()),
    }
}

fn build_lx_status(
    snap: &PlayerSnapshot,
    is_collected: bool,
    offset_ms: i64,
) -> Map<String, Value> {
    let status_str = match snap.status {
        PlayStatus::Playing => "playing",
        PlayStatus::Paused => "paused",
        PlayStatus::Resolving => "buffering",
        PlayStatus::Failed | PlayStatus::Idle => "stopped",
    };
    let (lyric_line, lyric_all) = if snap.track.is_some() {
        resolve_synced_lyric_lines(&snap.lyric, snap.progress, offset_ms)
    } else {
        (String::new(), String::new())
    };

    let mut map = Map::new();
    map.insert("status".into(), json!(status_str));
    map.insert(
        "name".into(),
        json!(snap.track.as_ref().map(|t| t.name.as_str()).unwrap_or("")),
    );
    map.insert(
        "singer".into(),
        json!(snap.track.as_ref().map(|t| t.singer.as_str()).unwrap_or("")),
    );
    map.insert(
        "albumName".into(),
        json!(snap
            .track
            .as_ref()
            .map(|t| t.album_name.as_str())
            .unwrap_or("")),
    );
    map.insert(
        "picUrl".into(),
        json!(snap
            .track
            .as_ref()
            .and_then(|t| t.pic_url.as_deref())
            .unwrap_or("")),
    );
    map.insert("progress".into(), json!(snap.progress));
    map.insert("duration".into(), json!(snap.duration));
    map.insert("playbackRate".into(), json!(1.0));
    map.insert("lyricLineText".into(), json!(lyric_line));
    map.insert("lyricLineAllText".into(), json!(lyric_all));
    map.insert("collect".into(), json!(is_collected));
    map
}

pub fn build_openapi_router(state: AppState, security: OpenApiSecurity) -> Router {
    let allowed_origins = security.allowed_origins.clone();
    Router::new()
        .route("/status", get(status_handler))
        .route("/lyric", get(lyric_handler))
        .route("/lyric-all", get(lyric_all_handler))
        .route("/play", get(play_handler))
        .route("/pause", get(pause_handler))
        .route("/skip-next", get(skip_next_handler))
        .route("/skip-prev", get(skip_prev_handler))
        .route("/seek", get(seek_handler))
        .route("/collect", get(collect_handler))
        .route("/uncollect", get(uncollect_handler))
        .route(
            "/subscribe-player-status",
            get(subscribe_player_status_handler),
        )
        .with_state(state)
        .layer(middleware::from_fn_with_state(
            security,
            openapi_guard_middleware,
        ))
        .layer(build_cors_layer(allowed_origins))
}

async fn status_handler(State(st): State<AppState>, Query(q): Query<StatusQuery>) -> Json<Value> {
    let snap = st.player.snapshot();
    let (collected, offset_ms) = snap
        .track
        .as_ref()
        .map(|t| {
            (
                st.storage.is_saved(&t.id),
                st.storage.get_lyric_offset_ms(&t.id),
            )
        })
        .unwrap_or((false, 0));
    let mut map = build_lx_status(&snap, collected, offset_ms);

    if let Some(filter) = q.filter {
        let keys: HashSet<String> = filter
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        if !keys.is_empty() {
            map.retain(|k, _| keys.contains(k));
        }
    }
    Json(Value::Object(map))
}

async fn lyric_handler(State(st): State<AppState>) -> impl IntoResponse {
    let snap = st.player.snapshot();
    (StatusCode::OK, snap.lyric.lyric)
}

async fn lyric_all_handler(State(st): State<AppState>) -> Json<Value> {
    let snap = st.player.snapshot();
    Json(json!({
        "lyric": snap.lyric.lyric,
        "tlyric": snap.lyric.tlyric,
        "rlyric": snap.lyric.rlyric,
        "lxlyric": snap.lyric.lxlyric,
    }))
}

async fn play_handler(State(st): State<AppState>) -> impl IntoResponse {
    let player = st.player.clone();
    tokio::spawn(async move {
        player.resume_or_play().await;
    });
    (StatusCode::OK, "OK")
}

async fn pause_handler(State(st): State<AppState>) -> impl IntoResponse {
    st.player.set_paused(true);
    (StatusCode::OK, "OK")
}

async fn skip_next_handler(State(st): State<AppState>) -> impl IntoResponse {
    let player = st.player.clone();
    tokio::spawn(async move {
        player.skip_next().await;
    });
    (StatusCode::OK, "OK")
}

async fn skip_prev_handler(State(st): State<AppState>) -> impl IntoResponse {
    let player = st.player.clone();
    tokio::spawn(async move {
        player.skip_prev().await;
    });
    (StatusCode::OK, "OK")
}

async fn seek_handler(State(st): State<AppState>, Query(q): Query<SeekQuery>) -> impl IntoResponse {
    st.player.seek(q.offset);
    (StatusCode::OK, "OK")
}

async fn collect_handler(State(st): State<AppState>) -> impl IntoResponse {
    if let Some(track) = st.player.snapshot().track {
        if let Ok(count) = st.storage.upsert_saved(&track) {
            let _ = st.events.send(ServerEvent::SavedUpdated { count });
        }
    }
    (StatusCode::OK, "OK")
}

async fn uncollect_handler(State(st): State<AppState>) -> impl IntoResponse {
    if let Some(track) = st.player.snapshot().track {
        if let Ok(count) = st.storage.remove_saved(&track.id) {
            let _ = st.events.send(ServerEvent::SavedUpdated { count });
        }
    }
    (StatusCode::OK, "OK")
}

async fn subscribe_player_status_handler(
    State(st): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let snap = st.player.snapshot();
    let (collected, offset_ms) = snap
        .track
        .as_ref()
        .map(|t| {
            (
                st.storage.is_saved(&t.id),
                st.storage.get_lyric_offset_ms(&t.id),
            )
        })
        .unwrap_or((false, 0));
    let initial = build_lx_status(&snap, collected, offset_ms);
    let initial_events: Vec<Result<Event, Infallible>> = initial
        .into_iter()
        .map(|(k, v)| {
            Ok(Event::default()
                .event(k)
                .data(serde_json::to_string(&v).unwrap_or_default()))
        })
        .collect();

    let storage = st.storage.clone();
    let rx = st.events.subscribe();
    let live = BroadcastStream::new(rx).filter_map(move |msg| match msg {
        Ok(ServerEvent::Player(s)) => {
            let (col, off) = s
                .track
                .as_ref()
                .map(|t| (storage.is_saved(&t.id), storage.get_lyric_offset_ms(&t.id)))
                .unwrap_or((false, 0));
            let status_map = build_lx_status(&s, col, off);
            let payload = serde_json::to_string(&Value::Object(status_map)).unwrap_or_default();
            Some(Ok(Event::default().event("status").data(payload)))
        }
        _ => None,
    });

    let stream = futures_util::stream::iter(initial_events).chain(live);
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::DownloadManager;
    use crate::player::proxy::StreamProxy;
    use crate::player::PlayerManager;
    use crate::sources::SourceManager;
    use crate::storage::Storage;
    use reqwest::Client;
    use std::sync::Arc;
    use tokio::sync::broadcast;

    async fn spawn_openapi(security: OpenApiSecurity) -> (std::net::SocketAddr, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let storage =
            Arc::new(Storage::open(&dir.path().join("1music.db"), dir.path().join("dl")).unwrap());
        let client = Client::new();
        let (tx, _rx) = broadcast::channel(64);
        let sources = SourceManager::new(client.clone(), storage.clone(), tx.clone());
        let resolvers = crate::resolvers::ResolverManager::new(storage.clone(), tx.clone());
        let plugins = crate::plugins::PluginManager::new(storage.clone(), tx.clone());
        let local_library = crate::local_library::LocalLibrary::new(storage.clone());
        let streaming =
            crate::streaming::StreamingManager::new(client.clone(), storage.clone(), tx.clone());
        let proxy = StreamProxy::new(client.clone());
        let player = PlayerManager::new(
            client.clone(),
            storage.clone(),
            sources.clone(),
            resolvers.clone(),
            plugins.clone(),
            local_library.clone(),
            streaming.clone(),
            proxy.clone(),
            tx.clone(),
        );
        let downloads = DownloadManager::new(
            client.clone(),
            storage.clone(),
            sources.clone(),
            resolvers.clone(),
            plugins.clone(),
            streaming.clone(),
            local_library.clone(),
            tx.clone(),
        );

        let state = AppState {
            client,
            storage,
            sources,
            resolvers,
            plugins,
            local_library,
            streaming,
            player,
            downloads,
            proxy,
            events: tx,
            openapi_addr: None,
            openapi_token: security.token.clone(),
        };

        let router = build_openapi_router(state, security);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });
        (addr, dir)
    }

    #[tokio::test]
    async fn openapi_status_and_filter_work_with_token() {
        let (addr, _dir) = spawn_openapi(OpenApiSecurity {
            token: Some("test-secret-token".into()),
            allowed_origins: Arc::new(Vec::new()),
        })
        .await;

        let client = Client::new();

        // Missing token -> 401
        let unauth = client
            .get(format!("http://{addr}/status"))
            .send()
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

        // Bearer token -> 200
        let resp: Value = client
            .get(format!("http://{addr}/status?filter=status,name"))
            .bearer_auth("test-secret-token")
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(resp.get("status").and_then(|v| v.as_str()), Some("stopped"));
        assert!(resp.get("name").is_some());
        assert!(resp.get("duration").is_none());

        // Query token -> 200
        let query_resp = client
            .get(format!(
                "http://{addr}/status?filter=status&token=test-secret-token"
            ))
            .send()
            .await
            .unwrap();
        assert_eq!(query_resp.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn openapi_blocks_untrusted_origins_and_allows_loopback() {
        let (addr, _dir) = spawn_openapi(OpenApiSecurity {
            token: None,
            allowed_origins: Arc::new(Vec::new()),
        })
        .await;

        let client = Client::new();

        let evil = client
            .get(format!("http://{addr}/status"))
            .header("Origin", "https://evil.example")
            .send()
            .await
            .unwrap();
        assert_eq!(evil.status(), StatusCode::FORBIDDEN);
        assert!(evil.headers().get("access-control-allow-origin").is_none());

        let local = client
            .get(format!("http://{addr}/status"))
            .header("Origin", "http://localhost:5173")
            .header("Sec-Fetch-Site", "cross-site")
            .send()
            .await
            .unwrap();
        assert_eq!(local.status(), StatusCode::OK);
        assert_eq!(
            local
                .headers()
                .get("access-control-allow-origin")
                .and_then(|v| v.to_str().ok()),
            Some("http://localhost:5173")
        );

        let no_origin_cross = client
            .get(format!("http://{addr}/status"))
            .header("Sec-Fetch-Site", "cross-site")
            .send()
            .await
            .unwrap();
        assert_eq!(no_origin_cross.status(), StatusCode::FORBIDDEN);

        let rebind = client
            .get(format!("http://{addr}/status"))
            .header("Host", "rebind.evil.example:23330")
            .send()
            .await
            .unwrap();
        assert_eq!(rebind.status(), StatusCode::FORBIDDEN);
    }

    #[test]
    fn synced_lyric_resolution_handles_bilingual_word_tags_and_offset() {
        let bundle = LyricBundle {
            lyric: "[ti:Test]\n[00:05.00]First line\n[00:12.50]<0,200>Second <200,300>line\n"
                .into(),
            tlyric: "[00:05.10]第一行\n[00:12.55]第二行\n".into(),
            rlyric: String::new(),
            lxlyric: String::new(),
        };

        assert_eq!(
            resolve_synced_lyric_lines(&bundle, 2.0, 0),
            (String::new(), String::new())
        );
        assert_eq!(
            resolve_synced_lyric_lines(&bundle, 6.0, 0),
            ("First line".into(), "First line\n第一行".into())
        );
        assert_eq!(
            resolve_synced_lyric_lines(&bundle, 13.0, 0),
            ("Second line".into(), "Second line\n第二行".into())
        );
        // With -1500ms offset, at 13.0s effective time is 11.5s -> still on First line
        assert_eq!(
            resolve_synced_lyric_lines(&bundle, 13.0, -1500),
            ("First line".into(), "First line\n第一行".into())
        );
    }
}

use crate::api::AppState;
use crate::models::{PlayStatus, PlayerSnapshot, ServerEvent};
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

fn build_lx_status(snap: &PlayerSnapshot, is_collected: bool) -> Map<String, Value> {
    let status_str = match snap.status {
        PlayStatus::Playing => "playing",
        PlayStatus::Paused => "paused",
        PlayStatus::Resolving => "buffering",
        PlayStatus::Failed | PlayStatus::Idle => "stopped",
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
    map.insert("lyricLineText".into(), json!(""));
    map.insert("lyricLineAllText".into(), json!(""));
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
    let collected = snap
        .track
        .as_ref()
        .map(|t| st.storage.is_saved(&t.id))
        .unwrap_or(false);
    let mut map = build_lx_status(&snap, collected);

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
    st.player.set_paused(false);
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
    let collected = snap
        .track
        .as_ref()
        .map(|t| st.storage.is_saved(&t.id))
        .unwrap_or(false);
    let initial = build_lx_status(&snap, collected);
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
            let col = s
                .track
                .as_ref()
                .map(|t| storage.is_saved(&t.id))
                .unwrap_or(false);
            let status_map = build_lx_status(&s, col);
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
}

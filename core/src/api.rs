use crate::download::DownloadManager;
use crate::models::{AppSettingsPatch, Platform, PlayMode, Quality, ServerEvent, Track};
use crate::platforms;
use crate::player::proxy::{stream_handler, StreamProxy};
use crate::player::PlayerManager;
use crate::security::{
    build_cors_layer, local_origin_guard_middleware, security_headers_middleware,
};
use crate::sources::SourceManager;
use crate::storage::Storage;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::middleware;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use futures_util::stream::Stream;
use reqwest::Client;
use serde::Deserialize;
use serde_json::{json, Value};
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::broadcast;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt as _;
use tower_http::services::{ServeDir, ServeFile};

#[derive(Clone)]
pub struct AppState {
    pub client: Client,
    pub storage: Arc<Storage>,
    pub sources: Arc<SourceManager>,
    pub player: Arc<PlayerManager>,
    pub downloads: Arc<DownloadManager>,
    pub proxy: Arc<StreamProxy>,
    pub events: broadcast::Sender<ServerEvent>,
    pub openapi_addr: Option<String>,
    pub openapi_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SearchQuery {
    q: String,
    #[serde(default)]
    platform: Option<String>,
    #[serde(default = "default_page")]
    page: u32,
    #[serde(default = "default_limit")]
    limit: u32,
}

fn default_page() -> u32 {
    1
}
fn default_limit() -> u32 {
    20
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayRequest {
    track: Track,
    #[serde(default)]
    queue: Option<Vec<Track>>,
    #[serde(default)]
    quality: Option<Quality>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayerCommandRequest {
    action: String,
    #[serde(default)]
    offset: Option<f64>,
    #[serde(default)]
    volume: Option<f32>,
    #[serde(default)]
    play_mode: Option<PlayMode>,
    #[serde(default)]
    quality: Option<Quality>,
}

#[derive(Debug, Deserialize)]
struct ProgressReport {
    progress: f64,
    #[serde(default)]
    duration: Option<f64>,
}

#[derive(Debug, Deserialize)]
struct DecodeErrorReport {
    detail: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnqueueDownloadRequest {
    tracks: Vec<Track>,
    #[serde(default)]
    quality: Option<Quality>,
}

#[derive(Debug, Deserialize)]
struct RemoveDownloadsRequest {
    ids: Vec<String>,
}

pub fn build_router(state: AppState, web_dist: Option<PathBuf>) -> Router {
    let proxy_router = Router::new()
        .route("/api/stream/{token}", get(stream_handler))
        .with_state(state.proxy.clone());

    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/bootstrap", get(bootstrap))
        .route("/api/events", get(events_sse))
        .route("/api/search", get(search))
        .route("/api/saved", get(list_saved).post(add_saved))
        .route("/api/saved/{id}", delete(remove_saved))
        .route(
            "/api/downloads",
            get(list_downloads)
                .post(enqueue_downloads)
                .delete(remove_downloads),
        )
        .route("/api/downloads/{id}/pause", post(pause_download))
        .route("/api/downloads/{id}/resume", post(resume_download))
        .route("/api/downloads/{id}/reveal", post(reveal_download))
        .route("/api/player", get(get_player))
        .route("/api/player/play", post(play_track))
        .route("/api/player/command", post(player_command))
        .route("/api/player/progress", post(report_progress))
        .route("/api/player/decode-error", post(report_decode_error))
        .route("/api/sources", get(get_sources))
        .route("/api/sources/sync", post(sync_sources))
        .route("/api/sources/probe", post(probe_sources))
        .route("/api/settings", get(get_settings).put(update_settings))
        .with_state(state)
        .merge(proxy_router)
        .layer(middleware::from_fn(local_origin_guard_middleware))
        .layer(build_cors_layer(Arc::new(Vec::new())));

    let router = if let Some(dist) = web_dist {
        if dist.exists() {
            let index = dist.join("index.html");
            let serve = ServeDir::new(dist).fallback(ServeFile::new(index));
            api.fallback_service(serve)
        } else {
            api
        }
    } else {
        api
    };

    router.layer(middleware::from_fn(security_headers_middleware))
}

async fn health() -> Json<Value> {
    Json(json!({
        "ok": true,
        "service": "1music-core",
        "version": env!("CARGO_PKG_VERSION")
    }))
}

async fn bootstrap(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "settings": st.storage.get_settings(),
        "saved": st.storage.list_saved(),
        "downloads": st.downloads.list(),
        "player": st.player.snapshot(),
        "sources": st.sources.snapshot(),
        "sourceList": st.sources.list_summaries(),
        "openApiUrl": st.openapi_addr,
        "openApiToken": st.openapi_token,
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn events_sse(
    State(st): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, Infallible>>> {
    let rx = st.events.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(ev) => {
            let data = serde_json::to_string(&ev).unwrap_or_default();
            Some(Ok(Event::default().data(data)))
        }
        Err(_) => None,
    });
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}

async fn search(State(st): State<AppState>, Query(q): Query<SearchQuery>) -> Json<Value> {
    let query = q.q.trim();
    if query.is_empty() {
        return Json(json!({ "tracks": [], "query": "" }));
    }
    let platform = q.platform.as_deref().and_then(|p| {
        if p == "all" || p.is_empty() {
            None
        } else {
            Platform::parse(p)
        }
    });
    let tracks = platforms::aggregate_search(&st.client, query, platform, q.page, q.limit).await;
    Json(json!({
        "query": query,
        "platform": platform.map(|p| p.as_str()).unwrap_or("all"),
        "tracks": tracks,
    }))
}

async fn list_saved(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "tracks": st.storage.list_saved() }))
}

async fn add_saved(State(st): State<AppState>, Json(track): Json<Track>) -> impl IntoResponse {
    match st.storage.upsert_saved(&track) {
        Ok(count) => {
            let _ = st.events.send(ServerEvent::SavedUpdated { count });
            (StatusCode::OK, Json(json!({ "ok": true, "count": count }))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn remove_saved(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.storage.remove_saved(&id) {
        Ok(count) => {
            let _ = st.events.send(ServerEvent::SavedUpdated { count });
            (StatusCode::OK, Json(json!({ "ok": true, "count": count }))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn list_downloads(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "tasks": st.downloads.list() }))
}

async fn enqueue_downloads(
    State(st): State<AppState>,
    Json(req): Json<EnqueueDownloadRequest>,
) -> Json<Value> {
    let tasks = st.downloads.enqueue(req.tracks, req.quality);
    Json(json!({ "tasks": tasks }))
}

async fn pause_download(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.downloads.pause(&id) {
        Some(task) => (StatusCode::OK, Json(json!({ "task": task }))).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
    }
}

async fn resume_download(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.downloads.resume_or_retry(&id) {
        Some(task) => (StatusCode::OK, Json(json!({ "task": task }))).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
    }
}

async fn reveal_download(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.downloads.reveal_file(&id) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
    }
}

async fn remove_downloads(
    State(st): State<AppState>,
    Json(req): Json<RemoveDownloadsRequest>,
) -> Json<Value> {
    st.downloads.remove(req.ids);
    Json(json!({ "ok": true }))
}

async fn get_player(State(st): State<AppState>) -> Json<Value> {
    Json(json!(st.player.snapshot()))
}

async fn play_track(State(st): State<AppState>, Json(req): Json<PlayRequest>) -> Json<Value> {
    let snap = st
        .player
        .play_track(req.track, req.queue, req.quality)
        .await;
    Json(json!(snap))
}

async fn player_command(
    State(st): State<AppState>,
    Json(req): Json<PlayerCommandRequest>,
) -> Json<Value> {
    let snap = match req.action.as_str() {
        "play" => st.player.set_paused(false),
        "pause" => st.player.set_paused(true),
        "next" => st.player.skip_next().await,
        "prev" => st.player.skip_prev().await,
        "retry" => st.player.retry_current().await,
        "seek" => st.player.seek(req.offset.unwrap_or(0.0)),
        "volume" => st.player.set_volume(req.volume.unwrap_or(0.85)),
        "mode" => st
            .player
            .set_play_mode(req.play_mode.unwrap_or(PlayMode::ListLoop)),
        "quality" => {
            if let Some(q) = req.quality {
                st.player.switch_quality(q).await
            } else {
                st.player.snapshot()
            }
        }
        _ => st.player.snapshot(),
    };
    Json(json!(snap))
}

async fn report_progress(
    State(st): State<AppState>,
    Json(req): Json<ProgressReport>,
) -> StatusCode {
    st.player.update_progress(req.progress, req.duration);
    StatusCode::NO_CONTENT
}

async fn report_decode_error(
    State(st): State<AppState>,
    Json(req): Json<DecodeErrorReport>,
) -> Json<Value> {
    let snap = st.player.report_decode_error(req.detail);
    Json(json!(snap))
}

async fn get_sources(State(st): State<AppState>) -> Json<Value> {
    Json(json!({
        "snapshot": st.sources.snapshot(),
        "sources": st.sources.list_summaries(),
    }))
}

async fn sync_sources(State(st): State<AppState>) -> Json<Value> {
    let snap = st.sources.sync_and_probe(false).await;
    Json(json!({
        "snapshot": snap,
        "sources": st.sources.list_summaries(),
    }))
}

async fn probe_sources(State(st): State<AppState>) -> Json<Value> {
    st.sources.warmup_probes(true).await;
    Json(json!({
        "snapshot": st.sources.snapshot(),
        "sources": st.sources.list_summaries(),
    }))
}

async fn get_settings(State(st): State<AppState>) -> Json<Value> {
    Json(json!(st.storage.get_settings()))
}

async fn update_settings(
    State(st): State<AppState>,
    Json(patch): Json<AppSettingsPatch>,
) -> impl IntoResponse {
    match st.storage.update_settings(patch) {
        Ok(settings) => {
            let _ = st.events.send(ServerEvent::Settings(settings.clone()));
            (StatusCode::OK, Json(json!(settings))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn api_sets_csp_and_blocks_untrusted_origins() {
        let dir = tempfile::tempdir().unwrap();
        let storage =
            Arc::new(Storage::open(&dir.path().join("1music.db"), dir.path().join("dl")).unwrap());
        let client = Client::new();
        let (tx, _rx) = broadcast::channel(64);
        let sources = SourceManager::new(client.clone(), storage.clone(), tx.clone());
        let proxy = StreamProxy::new(client.clone());
        let player = PlayerManager::new(
            client.clone(),
            storage.clone(),
            sources.clone(),
            proxy.clone(),
            tx.clone(),
        );
        let downloads =
            DownloadManager::new(client.clone(), storage.clone(), sources.clone(), tx.clone());

        let state = AppState {
            client: client.clone(),
            storage,
            sources,
            player,
            downloads,
            proxy,
            events: tx,
            openapi_addr: None,
            openapi_token: None,
        };

        let router = build_router(state, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        let ok = client
            .get(format!("http://{addr}/api/health"))
            .send()
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let csp = ok
            .headers()
            .get("content-security-policy")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(csp.contains("default-src 'self'"));
        assert!(csp.contains("script-src 'self'"));

        let blocked = client
            .get(format!("http://{addr}/api/bootstrap"))
            .header("Origin", "https://evil.example")
            .send()
            .await
            .unwrap();
        assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
        assert!(blocked
            .headers()
            .get("access-control-allow-origin")
            .is_none());

        // Allowed loopback Origin with Sec-Fetch-Site: cross-site (e.g. localhost -> 127.0.0.1) -> 200
        let local_cross = client
            .get(format!("http://{addr}/api/bootstrap"))
            .header("Origin", "http://localhost:5173")
            .header("Sec-Fetch-Site", "cross-site")
            .send()
            .await
            .unwrap();
        assert_eq!(local_cross.status(), StatusCode::OK);

        // No Origin + Sec-Fetch-Site: cross-site -> 403
        let no_origin_cross = client
            .get(format!("http://{addr}/api/bootstrap"))
            .header("Sec-Fetch-Site", "cross-site")
            .send()
            .await
            .unwrap();
        assert_eq!(no_origin_cross.status(), StatusCode::FORBIDDEN);

        // DNS rebinding Host header -> 403
        let rebind = client
            .get(format!("http://{addr}/api/bootstrap"))
            .header("Host", "rebind.evil.example:18473")
            .send()
            .await
            .unwrap();
        assert_eq!(rebind.status(), StatusCode::FORBIDDEN);
    }
}

use crate::download::DownloadManager;
use crate::local_library::LocalLibrary;
use crate::models::{
    AppMode, AppSettingsPatch, Platform, PlayMode, Quality, ResolverConfig, ResolverKind,
    ServerEvent, StreamingPlatform, Track,
};
use crate::platforms;
use crate::player::proxy::{stream_handler, StreamProxy};
use crate::player::PlayerManager;
use crate::plugins::PluginManager;
use crate::resolvers::ResolverManager;
use crate::security::{
    build_cors_layer, local_origin_guard_middleware, security_headers_middleware,
};
use crate::sources::SourceManager;
use crate::storage::Storage;
use crate::streaming::StreamingManager;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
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
    pub resolvers: Arc<ResolverManager>,
    pub plugins: Arc<PluginManager>,
    pub local_library: Arc<LocalLibrary>,
    pub streaming: Arc<StreamingManager>,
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
    #[serde(default)]
    mode: Option<String>,
    #[serde(default = "default_page")]
    page: u32,
    #[serde(default = "default_limit")]
    limit: u32,
}

#[derive(Debug, Deserialize)]
struct StreamingFilterQuery {
    #[serde(default)]
    platform: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartQrRequest {
    platform: String,
    #[serde(default)]
    channel: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StartOAuthRequest {
    platform: String,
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
struct QueueTracksRequest {
    tracks: Vec<Track>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueReorderRequest {
    from_index: usize,
    to_index: usize,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueueJumpRequest {
    index: usize,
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportLxScriptRequest {
    #[serde(default)]
    filename: String,
    script: String,
}

#[derive(Debug, Deserialize)]
struct ToggleEnabledRequest {
    enabled: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TestResolverRequest {
    config: ResolverConfig,
    #[serde(default)]
    song_id: Option<String>,
    #[serde(default)]
    quality: Option<Quality>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstallPluginRequest {
    archive_base64: String,
}

#[derive(Debug, Deserialize)]
struct PluginCredentialRequest {
    token: Option<String>,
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
        .route(
            "/api/player/queue",
            get(get_player_queue).delete(clear_player_queue),
        )
        .route("/api/player/queue/next", post(enqueue_queue_next))
        .route("/api/player/queue/append", post(append_player_queue))
        .route("/api/player/queue/reorder", put(reorder_player_queue))
        .route("/api/player/queue/jump", post(jump_player_queue))
        .route(
            "/api/player/queue/{index}",
            delete(remove_player_queue_item),
        )
        .route("/api/sources", get(get_sources))
        .route("/api/sources/sync", post(sync_sources))
        .route("/api/sources/probe", post(probe_sources))
        .route(
            "/api/sources/import",
            post(import_lx_script).layer(axum::extract::DefaultBodyLimit::max(3 * 1024 * 1024)),
        )
        .route("/api/sources/{id}/toggle", post(toggle_lx_script))
        .route("/api/sources/{id}", delete(delete_lx_script))
        .route("/api/resolvers", get(list_resolvers))
        .route("/api/resolvers/{kind}", put(update_resolver))
        .route("/api/resolvers/test", post(test_resolver))
        .route("/api/plugins", get(list_plugins))
        .route(
            "/api/plugins/install",
            post(install_plugin).layer(axum::extract::DefaultBodyLimit::max(6 * 1024 * 1024)),
        )
        .route("/api/plugins/{id}/toggle", post(toggle_plugin))
        .route("/api/plugins/{id}", delete(uninstall_plugin))
        .route("/api/plugins/{id}/credential", put(set_plugin_credential))
        .route("/api/plugins/{id}/diagnostics", get(plugin_diagnostics))
        .route("/api/local/tracks", get(list_local_tracks))
        .route("/api/local/scan", post(scan_local_tracks))
        .route("/api/local/cover/{id}", get(get_local_cover))
        .route("/api/streaming/accounts", get(list_streaming_accounts))
        .route("/api/streaming/accounts/qr/start", post(start_streaming_qr))
        .route(
            "/api/streaming/accounts/qr/poll/{session_id}",
            get(poll_streaming_qr),
        )
        .route("/api/streaming/oauth/start", post(start_streaming_oauth))
        .route(
            "/api/streaming/oauth/poll/{session_id}",
            get(poll_streaming_oauth),
        )
        .route(
            "/api/streaming/oauth/complete",
            post(complete_streaming_oauth),
        )
        .route(
            "/api/streaming/accounts/{platform}",
            delete(logout_streaming_account),
        )
        .route("/api/streaming/library", get(streaming_library))
        .route("/api/streaming/discover", get(streaming_discover))
        .route("/api/streaming/rankings", get(streaming_rankings))
        .route(
            "/api/streaming/collection/{source}/{kind}/{id}",
            get(streaming_collection_detail),
        )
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
        "resolvers": st.resolvers.list_configs(),
        "plugins": st.plugins.list_summaries(),
        "streamingAccounts": st.streaming.list_account_statuses(),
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
    let platform_raw = q.platform.as_deref().unwrap_or("all").trim();
    let effective_mode = match q.mode.as_deref().map(str::trim) {
        Some("streaming") => AppMode::Streaming,
        Some("local") => AppMode::Local,
        _ => st.storage.get_settings().app_mode,
    };

    // Official Streaming Mode search (or explicit YouTube Music query/alias): NetEase + QQ Music + YouTube Music
    let parsed_streaming = StreamingPlatform::parse(platform_raw);
    if parsed_streaming == Some(StreamingPlatform::Ytm)
        || (effective_mode == AppMode::Streaming && !platform_raw.eq_ignore_ascii_case("plugin"))
    {
        let sp_filter = if platform_raw.eq_ignore_ascii_case("all") || platform_raw.is_empty() {
            None
        } else if let Some(sp) = parsed_streaming {
            Some(sp)
        } else {
            return Json(json!({
                "query": query,
                "platform": platform_raw,
                "tracks": [],
            }));
        };
        let tracks = st.streaming.search(query, sp_filter, q.page, q.limit).await;
        return Json(json!({
            "query": query,
            "platform": sp_filter.map(|p| p.as_str()).unwrap_or("all"),
            "tracks": tracks,
        }));
    }

    if platform_raw.eq_ignore_ascii_case("plugin") {
        let tracks = st.plugins.search_all(query, q.page, q.limit).await;
        return Json(json!({
            "query": query,
            "platform": "plugin",
            "tracks": tracks,
        }));
    }
    let platform = if platform_raw.eq_ignore_ascii_case("all") || platform_raw.is_empty() {
        None
    } else if let Some(p) = Platform::parse(platform_raw).filter(Platform::is_built_in_online) {
        Some(p)
    } else {
        return Json(json!({
            "query": query,
            "platform": platform_raw,
            "tracks": [],
        }));
    };
    let (mut tracks, plugin_tracks) = tokio::join!(
        platforms::aggregate_search(&st.client, query, platform, q.page, q.limit),
        async {
            if platform.is_none() {
                st.plugins.search_all(query, q.page, 10).await
            } else {
                Vec::new()
            }
        }
    );
    if !plugin_tracks.is_empty() {
        tracks.extend(plugin_tracks);
    }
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

async fn get_player_queue(State(st): State<AppState>) -> Json<Value> {
    Json(json!(st.player.queue_snapshot()))
}

async fn enqueue_queue_next(
    State(st): State<AppState>,
    Json(req): Json<QueueTracksRequest>,
) -> impl IntoResponse {
    match st.player.enqueue_next(req.tracks) {
        Ok(q) => (StatusCode::OK, Json(json!(q))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn append_player_queue(
    State(st): State<AppState>,
    Json(req): Json<QueueTracksRequest>,
) -> impl IntoResponse {
    match st.player.append_queue(req.tracks) {
        Ok(q) => (StatusCode::OK, Json(json!(q))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn reorder_player_queue(
    State(st): State<AppState>,
    Json(req): Json<QueueReorderRequest>,
) -> impl IntoResponse {
    match st.player.reorder_queue(req.from_index, req.to_index) {
        Ok(q) => (StatusCode::OK, Json(json!(q))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn remove_player_queue_item(
    State(st): State<AppState>,
    Path(index): Path<usize>,
) -> impl IntoResponse {
    match st.player.remove_queue_item(index) {
        Ok(q) => (StatusCode::OK, Json(json!(q))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn clear_player_queue(State(st): State<AppState>) -> Json<Value> {
    Json(json!(st.player.clear_queue()))
}

async fn jump_player_queue(
    State(st): State<AppState>,
    Json(req): Json<QueueJumpRequest>,
) -> impl IntoResponse {
    match st.player.jump_to_queue_index(req.index).await {
        Ok(snap) => (StatusCode::OK, Json(json!(snap))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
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

async fn import_lx_script(
    State(st): State<AppState>,
    Json(req): Json<ImportLxScriptRequest>,
) -> impl IntoResponse {
    match st
        .sources
        .import_custom_script(&req.filename, req.script)
        .await
    {
        Ok(summary) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "source": summary,
                "sources": st.sources.list_summaries(),
                "snapshot": st.sources.snapshot(),
            })),
        )
            .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn toggle_lx_script(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ToggleEnabledRequest>,
) -> impl IntoResponse {
    match st.sources.set_script_enabled(&id, req.enabled).await {
        Ok(true) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "sources": st.sources.list_summaries(),
                "snapshot": st.sources.snapshot(),
            })),
        )
            .into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn delete_lx_script(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.sources.delete_script(&id).await {
        Ok(true) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "sources": st.sources.list_summaries(),
                "snapshot": st.sources.snapshot(),
            })),
        )
            .into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn list_resolvers(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "resolvers": st.resolvers.list_configs() }))
}

async fn update_resolver(
    State(st): State<AppState>,
    Path(kind_str): Path<String>,
    Json(mut cfg): Json<ResolverConfig>,
) -> impl IntoResponse {
    let Some(kind) = ResolverKind::parse(&kind_str) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "unknown resolver kind" })),
        )
            .into_response();
    };
    cfg.kind = kind;
    match st.resolvers.update_config(cfg) {
        Ok(list) => (StatusCode::OK, Json(json!({ "resolvers": list }))).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn test_resolver(
    State(st): State<AppState>,
    Json(req): Json<TestResolverRequest>,
) -> Json<Value> {
    let quality = req.quality.unwrap_or(Quality::Mp3320k);
    let result = st
        .resolvers
        .test_config(&req.config, req.song_id.as_deref(), quality)
        .await;
    Json(json!(result))
}

async fn list_plugins(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "plugins": st.plugins.list_summaries() }))
}

async fn install_plugin(
    State(st): State<AppState>,
    Json(req): Json<InstallPluginRequest>,
) -> impl IntoResponse {
    let bytes = match base64::engine::general_purpose::STANDARD.decode(req.archive_base64.trim()) {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": format!("invalid base64 archive: {e}") })),
            )
                .into_response();
        }
    };
    match st.plugins.install_archive(bytes).await {
        Ok(summary) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "plugin": summary,
                "plugins": st.plugins.list_summaries(),
            })),
        )
            .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn toggle_plugin(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ToggleEnabledRequest>,
) -> impl IntoResponse {
    match st.plugins.set_enabled(&id, req.enabled) {
        Ok(true) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "plugins": st.plugins.list_summaries() })),
        )
            .into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn uninstall_plugin(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.plugins.uninstall(&id) {
        Ok(true) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "plugins": st.plugins.list_summaries() })),
        )
            .into_response(),
        Ok(false) => (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" }))).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn set_plugin_credential(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PluginCredentialRequest>,
) -> impl IntoResponse {
    match st.plugins.set_credential(&id, req.token.as_deref()) {
        Ok(true) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "plugins": st.plugins.list_summaries() })),
        )
            .into_response(),
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "plugin not found" })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn plugin_diagnostics(State(st): State<AppState>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({ "lines": st.plugins.diagnostics(&id) }))
}

async fn list_local_tracks(State(st): State<AppState>) -> Json<Value> {
    let local = st.local_library.clone();
    let tracks = tokio::task::spawn_blocking(move || local.list_tracks())
        .await
        .unwrap_or_default();
    Json(json!({ "tracks": tracks }))
}

async fn scan_local_tracks(State(st): State<AppState>) -> Json<Value> {
    let local = st.local_library.clone();
    let tracks = tokio::task::spawn_blocking(move || local.scan())
        .await
        .unwrap_or_default();
    Json(json!({ "tracks": tracks }))
}

async fn get_local_cover(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    let local = st.local_library.clone();
    let found = tokio::task::spawn_blocking(move || local.read_cover(&id))
        .await
        .ok()
        .flatten();
    match found {
        Some((bytes, mime)) => {
            let safe_mime = match mime.trim().to_ascii_lowercase().as_str() {
                "image/jpeg" | "image/jpg" => "image/jpeg",
                "image/png" => "image/png",
                "image/webp" => "image/webp",
                "image/gif" => "image/gif",
                _ => "application/octet-stream",
            };
            let mut headers = axum::http::HeaderMap::new();
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(safe_mime));
            headers.insert(
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            );
            (StatusCode::OK, headers, bytes).into_response()
        }
        None => (StatusCode::NOT_FOUND, "cover not found").into_response(),
    }
}

async fn list_streaming_accounts(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "accounts": st.streaming.list_account_statuses() }))
}

async fn start_streaming_qr(
    State(st): State<AppState>,
    Json(req): Json<StartQrRequest>,
) -> impl IntoResponse {
    let Some(platform) = StreamingPlatform::parse(&req.platform) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "unsupported streaming platform" })),
        )
            .into_response();
    };
    match st
        .streaming
        .start_qr_login(platform, req.channel.as_deref())
        .await
    {
        Ok(session) => (StatusCode::OK, Json(json!(session))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn poll_streaming_qr(
    State(st): State<AppState>,
    Path(session_id): Path<String>,
) -> impl IntoResponse {
    match st.streaming.poll_qr_login(&session_id).await {
        Ok(result) => (StatusCode::OK, Json(json!(result))).into_response(),
        Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))).into_response(),
    }
}

async fn start_streaming_oauth(
    State(st): State<AppState>,
    Json(req): Json<StartOAuthRequest>,
) -> impl IntoResponse {
    let Some(platform) = StreamingPlatform::parse(&req.platform) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "unsupported streaming platform" })),
        )
            .into_response();
    };
    match st.streaming.start_google_login(platform).await {
        Ok(session) => (StatusCode::OK, Json(json!(session))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn poll_streaming_oauth(
    State(st): State<AppState>,
    Path(session_id): Path<String>,
) -> impl IntoResponse {
    let result = st.streaming.poll_google_login(&session_id);
    (StatusCode::OK, Json(json!(result)))
}

async fn complete_streaming_oauth(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: String,
) -> impl IntoResponse {
    let token = headers
        .get("x-bridge-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !st.streaming.verify_bridge_token(token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "unauthorized" })),
        )
            .into_response();
    }
    let session_id = headers
        .get("x-session-id")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let status = headers
        .get("x-auth-status")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("failed");
    match st
        .streaming
        .complete_google_login(session_id, status, &body)
        .await
    {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn logout_streaming_account(
    State(st): State<AppState>,
    Path(platform_str): Path<String>,
) -> impl IntoResponse {
    let Some(platform) = StreamingPlatform::parse(&platform_str) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "unsupported streaming platform" })),
        )
            .into_response();
    };
    match st.streaming.logout(platform) {
        Ok(accounts) => (
            StatusCode::OK,
            Json(json!({ "ok": true, "accounts": accounts })),
        )
            .into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn streaming_library(State(st): State<AppState>) -> Json<Value> {
    let overview = st.streaming.library_overview().await;
    Json(json!(overview))
}

async fn streaming_discover(
    State(st): State<AppState>,
    Query(q): Query<StreamingFilterQuery>,
) -> Json<Value> {
    let filter = q
        .platform
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "all")
        .and_then(StreamingPlatform::parse);
    let plugin_collections = if filter.is_none() {
        st.plugins.home_collections().await
    } else {
        Vec::new()
    };
    let feed = st.streaming.discover_feed(filter, plugin_collections).await;
    Json(json!(feed))
}

async fn streaming_rankings(
    State(st): State<AppState>,
    Query(q): Query<StreamingFilterQuery>,
) -> Json<Value> {
    let filter = q
        .platform
        .as_deref()
        .filter(|s| !s.is_empty() && *s != "all")
        .and_then(StreamingPlatform::parse);
    let plugin_collections = if filter.is_none() {
        st.plugins.home_collections().await
    } else {
        Vec::new()
    };
    let rankings = st.streaming.rankings(filter, plugin_collections).await;
    Json(json!({ "rankings": rankings }))
}

async fn streaming_collection_detail(
    State(st): State<AppState>,
    Path((source, kind, id)): Path<(String, String, String)>,
) -> impl IntoResponse {
    if source.starts_with("plugin:") {
        match st.plugins.collection_detail(&source, &kind, &id).await {
            Ok(detail) => (StatusCode::OK, Json(json!(detail))).into_response(),
            Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
        }
    } else {
        match st.streaming.collection_detail(&source, &kind, &id).await {
            Ok(detail) => (StatusCode::OK, Json(json!(detail))).into_response(),
            Err(err) => (StatusCode::BAD_GATEWAY, Json(json!({ "error": err }))).into_response(),
        }
    }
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
        let resolvers = ResolverManager::new(storage.clone(), tx.clone());
        let plugins = PluginManager::new(storage.clone(), tx.clone());
        let local_library = LocalLibrary::new(storage.clone());
        let streaming = StreamingManager::new(client.clone(), storage.clone(), tx.clone());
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
        let downloads =
            DownloadManager::new(client.clone(), storage.clone(), sources.clone(), tx.clone());

        let state = AppState {
            client: client.clone(),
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
            openapi_token: None,
        };

        let router = build_router(state, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        // Streaming accounts endpoint should return NetEase, QQ Music, and YouTube Music logged out by default
        let acc_resp = client
            .get(format!("http://{addr}/api/streaming/accounts"))
            .send()
            .await
            .unwrap();
        assert_eq!(acc_resp.status(), StatusCode::OK);
        let acc_json: Value = acc_resp.json().await.unwrap();
        let accounts = acc_json.get("accounts").and_then(|v| v.as_array()).unwrap();
        assert_eq!(accounts.len(), 3);
        assert!(accounts
            .iter()
            .all(|a| a.get("loggedIn") == Some(&Value::Bool(false))));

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

    #[tokio::test]
    async fn api_player_queue_endpoints_and_bounds_validation() {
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
        let downloads =
            DownloadManager::new(client.clone(), storage.clone(), sources.clone(), tx.clone());

        let state = AppState {
            client: client.clone(),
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
            openapi_token: None,
        };

        let router = build_router(state, None);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, router).await.unwrap();
        });

        let t1 = json!({
            "id": "local_1",
            "source": "local",
            "songmid": "1",
            "name": "Track 1",
            "singer": "Artist 1",
            "albumName": "Album",
            "albumId": "a1",
            "interval": "03:00",
            "durationSecs": 180.0,
            "qualities": []
        });
        let t2 = json!({
            "id": "local_2",
            "source": "local",
            "songmid": "2",
            "name": "Track 2",
            "singer": "Artist 2",
            "albumName": "Album",
            "albumId": "a1",
            "interval": "03:00",
            "durationSecs": 180.0,
            "qualities": []
        });

        // Append tracks
        let append_resp = client
            .post(format!("http://{addr}/api/player/queue/append"))
            .json(&json!({ "tracks": [t1, t2] }))
            .send()
            .await
            .unwrap();
        assert_eq!(append_resp.status(), StatusCode::OK);
        let q: Value = append_resp.json().await.unwrap();
        assert_eq!(q["queueLen"], 2);

        // GET queue
        let get_resp = client
            .get(format!("http://{addr}/api/player/queue"))
            .send()
            .await
            .unwrap();
        assert_eq!(get_resp.status(), StatusCode::OK);
        let q: Value = get_resp.json().await.unwrap();
        assert_eq!(q["tracks"].as_array().unwrap().len(), 2);

        // Out-of-bounds reorder -> 400
        let oob_reorder = client
            .put(format!("http://{addr}/api/player/queue/reorder"))
            .json(&json!({ "fromIndex": 0, "toIndex": 99 }))
            .send()
            .await
            .unwrap();
        assert_eq!(oob_reorder.status(), StatusCode::BAD_REQUEST);

        // Out-of-bounds delete -> 400
        let oob_del = client
            .delete(format!("http://{addr}/api/player/queue/99"))
            .send()
            .await
            .unwrap();
        assert_eq!(oob_del.status(), StatusCode::BAD_REQUEST);

        // Out-of-bounds jump -> 400
        let oob_jump = client
            .post(format!("http://{addr}/api/player/queue/jump"))
            .json(&json!({ "index": 99 }))
            .send()
            .await
            .unwrap();
        assert_eq!(oob_jump.status(), StatusCode::BAD_REQUEST);

        // Clear queue -> 200
        let clear_resp = client
            .delete(format!("http://{addr}/api/player/queue"))
            .send()
            .await
            .unwrap();
        assert_eq!(clear_resp.status(), StatusCode::OK);
        let q: Value = clear_resp.json().await.unwrap();
        assert_eq!(q["queueLen"], 0);
    }
}

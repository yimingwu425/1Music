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
    #[serde(default, rename = "streamUrl")]
    stream_url: Option<String>,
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
struct CreatePlaylistRequest {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    tracks: Vec<Track>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdatePlaylistRequest {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ExportFormatQuery {
    #[serde(default)]
    format: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportPlaylistRequest {
    #[serde(default)]
    filename: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct HistoryQuery {
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SearchHistoryDeleteQuery {
    #[serde(default)]
    q: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RecordSearchQueryRequest {
    query: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LyricOffsetRequest {
    offset_ms: i64,
}

pub fn build_router(state: AppState, web_dist: Option<PathBuf>) -> Router {
    let proxy_router = Router::new()
        .route(
            "/api/stream/{token}",
            get(stream_handler).head(stream_handler),
        )
        .with_state(state.proxy.clone());

    let api = Router::new()
        .route("/api/health", get(health))
        .route("/api/bootstrap", get(bootstrap))
        .route("/api/events", get(events_sse))
        .route("/api/search", get(search))
        .route(
            "/api/search/history",
            get(list_search_history)
                .post(record_search_history)
                .delete(delete_search_history),
        )
        .route(
            "/api/history",
            get(list_play_history).delete(clear_play_history),
        )
        .route(
            "/api/lyrics/offset/{id}",
            get(get_lyric_offset).put(set_lyric_offset),
        )
        .route("/api/saved", get(list_saved).post(add_saved))
        .route("/api/saved/{id}", delete(remove_saved))
        .route("/api/playlists", get(list_playlists).post(create_playlist))
        .route(
            "/api/playlists/import",
            post(import_playlist).layer(axum::extract::DefaultBodyLimit::max(4 * 1024 * 1024)),
        )
        .route(
            "/api/playlists/{id}",
            get(get_playlist)
                .put(update_playlist)
                .delete(delete_playlist),
        )
        .route("/api/playlists/{id}/tracks", post(add_playlist_tracks))
        .route(
            "/api/playlists/{id}/tracks/reorder",
            put(reorder_playlist_tracks),
        )
        .route(
            "/api/playlists/{id}/tracks/{index}",
            delete(remove_playlist_track),
        )
        .route("/api/playlists/{id}/export", get(export_playlist))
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
        .route(
            "/api/player/queue",
            get(get_player_queue).delete(clear_player_queue),
        )
        .route("/api/player/queue/next", post(enqueue_player_next))
        .route("/api/player/queue/append", post(append_player_queue))
        .route("/api/player/queue/reorder", put(reorder_player_queue))
        .route(
            "/api/player/queue/{index}",
            delete(remove_player_queue_item),
        )
        .route("/api/player/queue/jump", post(jump_player_queue))
        .route("/api/player/play", post(play_track))
        .route("/api/player/command", post(player_command))
        .route("/api/player/progress", post(report_progress))
        .route("/api/player/decode-error", post(report_decode_error))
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
        .route("/api/local/inspect/{id}", get(inspect_local_track))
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
        .route("/api/streaming/oauth/cancel", post(cancel_streaming_oauth))
        .route("/api/desktop/pick-folder", post(pick_desktop_folder))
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
        "playlists": st.storage.list_playlists(),
        "history": st.storage.list_play_history(50),
        "searchHistory": st.storage.list_search_history(),
        "downloads": st.downloads.list(),
        "player": st.player.snapshot(),
        "queue": st.player.queue_snapshot(),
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
    if q.page == 1 {
        let _ = st.storage.record_search_query(query);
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

async fn get_player_queue(State(st): State<AppState>) -> Json<Value> {
    Json(json!(st.player.queue_snapshot()))
}

async fn clear_player_queue(State(st): State<AppState>) -> Json<Value> {
    Json(json!(st.player.clear_queue()))
}

async fn enqueue_player_next(
    State(st): State<AppState>,
    Json(req): Json<QueueTracksRequest>,
) -> impl IntoResponse {
    match st.player.enqueue_next(req.tracks) {
        Ok(snap) => (StatusCode::OK, Json(json!(snap))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn append_player_queue(
    State(st): State<AppState>,
    Json(req): Json<QueueTracksRequest>,
) -> impl IntoResponse {
    match st.player.append_queue(req.tracks) {
        Ok(snap) => (StatusCode::OK, Json(json!(snap))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn reorder_player_queue(
    State(st): State<AppState>,
    Json(req): Json<QueueReorderRequest>,
) -> impl IntoResponse {
    match st.player.reorder_queue(req.from_index, req.to_index) {
        Ok(snap) => (StatusCode::OK, Json(json!(snap))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn remove_player_queue_item(
    State(st): State<AppState>,
    Path(index): Path<usize>,
) -> impl IntoResponse {
    match st.player.remove_queue_item(index) {
        Ok(snap) => (StatusCode::OK, Json(json!(snap))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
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
        "play" => st.player.resume_or_play().await,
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
    let snap = st
        .player
        .report_decode_error(req.detail, req.stream_url.as_deref());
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

async fn cancel_streaming_oauth(State(st): State<AppState>) -> impl IntoResponse {
    match st.streaming.cancel_google_login().await {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true }))).into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn pick_desktop_folder(State(st): State<AppState>) -> impl IntoResponse {
    match st.streaming.pick_desktop_folder().await {
        Ok(path) => (StatusCode::OK, Json(json!({ "path": path }))).into_response(),
        Err(err) => {
            let lower = err.to_ascii_lowercase();
            let status = if lower.contains("unavailable") || lower.contains("unsupported") {
                StatusCode::NOT_IMPLEMENTED
            } else {
                StatusCode::BAD_REQUEST
            };
            (status, Json(json!({ "error": err }))).into_response()
        }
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
    let prev_download_dir = st.storage.get_settings().download_dir;
    match st.storage.update_settings(patch) {
        Ok(settings) => {
            if settings.download_dir != prev_download_dir {
                st.local_library.invalidate();
            }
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

async fn inspect_local_track(
    State(st): State<AppState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let local = st.local_library.clone();
    let found = tokio::task::spawn_blocking(move || local.inspect_audio(&id))
        .await
        .ok()
        .flatten();
    match found {
        Some(info) => (StatusCode::OK, Json(json!(info))).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "local audio track not found" })),
        )
            .into_response(),
    }
}

// -----------------------------------------------------------------------------
// User Playlists, M3U8/JSON Export & Import (v0.6.0)
// -----------------------------------------------------------------------------

async fn list_playlists(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "playlists": st.storage.list_playlists() }))
}

async fn create_playlist(
    State(st): State<AppState>,
    Json(req): Json<CreatePlaylistRequest>,
) -> impl IntoResponse {
    match st
        .storage
        .create_playlist(&req.name, &req.description, &req.tracks)
    {
        Ok(detail) => {
            let _ = st.events.send(ServerEvent::PlaylistsUpdated);
            (
                StatusCode::OK,
                Json(json!({
                    "playlist": detail,
                    "playlists": st.storage.list_playlists(),
                })),
            )
                .into_response()
        }
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn get_playlist(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.storage.get_playlist(&id) {
        Some(detail) => (StatusCode::OK, Json(json!(detail))).into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "playlist not found" })),
        )
            .into_response(),
    }
}

async fn update_playlist(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdatePlaylistRequest>,
) -> impl IntoResponse {
    match st
        .storage
        .update_playlist(&id, req.name.as_deref(), req.description.as_deref())
    {
        Ok(Some(detail)) => {
            let _ = st.events.send(ServerEvent::PlaylistsUpdated);
            (
                StatusCode::OK,
                Json(json!({
                    "playlist": detail,
                    "playlists": st.storage.list_playlists(),
                })),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "playlist not found" })),
        )
            .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn delete_playlist(State(st): State<AppState>, Path(id): Path<String>) -> impl IntoResponse {
    match st.storage.delete_playlist(&id) {
        Ok(true) => {
            let _ = st.events.send(ServerEvent::PlaylistsUpdated);
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "playlists": st.storage.list_playlists(),
                })),
            )
                .into_response()
        }
        Ok(false) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "playlist not found" })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn add_playlist_tracks(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<QueueTracksRequest>,
) -> impl IntoResponse {
    match st.storage.add_tracks_to_playlist(&id, &req.tracks) {
        Ok(Some(detail)) => {
            let _ = st.events.send(ServerEvent::PlaylistsUpdated);
            (
                StatusCode::OK,
                Json(json!({
                    "playlist": detail,
                    "playlists": st.storage.list_playlists(),
                })),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "playlist not found" })),
        )
            .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn reorder_playlist_tracks(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<QueueReorderRequest>,
) -> impl IntoResponse {
    match st
        .storage
        .reorder_playlist_track(&id, req.from_index, req.to_index)
    {
        Ok(Some(detail)) => {
            let _ = st.events.send(ServerEvent::PlaylistsUpdated);
            (
                StatusCode::OK,
                Json(json!({
                    "playlist": detail,
                    "playlists": st.storage.list_playlists(),
                })),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "playlist not found" })),
        )
            .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

async fn remove_playlist_track(
    State(st): State<AppState>,
    Path((id, index)): Path<(String, usize)>,
) -> impl IntoResponse {
    match st.storage.remove_playlist_track(&id, index) {
        Ok(Some(detail)) => {
            let _ = st.events.send(ServerEvent::PlaylistsUpdated);
            (
                StatusCode::OK,
                Json(json!({
                    "playlist": detail,
                    "playlists": st.storage.list_playlists(),
                })),
            )
                .into_response()
        }
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "playlist not found" })),
        )
            .into_response(),
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

fn sanitize_filename_stem(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\r' | '\n' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        "1music-playlist".to_string()
    } else {
        trimmed.chars().take(60).collect()
    }
}

async fn export_playlist(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ExportFormatQuery>,
) -> impl IntoResponse {
    let Some(detail) = st.storage.get_playlist(&id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "playlist not found" })),
        )
            .into_response();
    };
    let fmt = q
        .format
        .as_deref()
        .unwrap_or("json")
        .trim()
        .to_ascii_lowercase();
    let stem = sanitize_filename_stem(&detail.summary.name);

    if fmt == "m3u" || fmt == "m3u8" {
        let mut out = String::from("#EXTM3U\n");
        out.push_str(&format!(
            "#PLAYLIST:{}\n",
            detail.summary.name.replace(['\r', '\n'], " ")
        ));
        if !detail.summary.description.is_empty() {
            out.push_str(&format!(
                "#1MUSIC-DESC:{}\n",
                detail.summary.description.replace(['\r', '\n'], " ")
            ));
        }
        for track in &detail.tracks {
            if let Ok(track_json) = serde_json::to_string(track) {
                out.push_str(&format!("#1MUSIC-TRACK:{track_json}\n"));
            }
            let dur = if track.duration_secs.is_finite() && track.duration_secs > 0.0 {
                track.duration_secs.round() as i64
            } else {
                -1
            };
            let title_line =
                format!("{} - {}", track.singer, track.name).replace(['\r', '\n'], " ");
            out.push_str(&format!("#EXTINF:{dur},{title_line}\n"));
            if let Some(local_path) = st
                .local_library
                .get_path(&track.id)
                .or_else(|| st.storage.find_completed_download_path(&track.id))
            {
                out.push_str(&format!("{}\n", local_path.to_string_lossy()));
            } else {
                out.push_str(&format!(
                    "1music://{}/{}\n",
                    track.source.as_str(),
                    track.songmid
                ));
            }
        }
        Json(json!({
            "filename": format!("{stem}.m3u8"),
            "mimeType": "audio/x-mpegurl; charset=utf-8",
            "content": out,
        }))
        .into_response()
    } else {
        let payload = json!({
            "schema": "1music.playlist.v1",
            "name": detail.summary.name,
            "description": detail.summary.description,
            "exportedAt": crate::models::now_millis(),
            "tracks": detail.tracks,
        });
        let content = serde_json::to_string_pretty(&payload).unwrap_or_default();
        Json(json!({
            "filename": format!("{stem}.1music.json"),
            "mimeType": "application/json; charset=utf-8",
            "content": content,
        }))
        .into_response()
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct JsonPlaylistImportPayload {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    summary: Option<crate::models::UserPlaylistSummary>,
    tracks: Vec<Track>,
}

fn parse_m3u8_import(
    filename: &str,
    content: &str,
    known_tracks: &[Track],
) -> Result<(String, String, Vec<Track>), String> {
    let fallback_name = std::path::Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .map(|s| s.trim_end_matches(".1music").trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("Imported Playlist")
        .to_string();

    let mut name = fallback_name;
    let mut description = String::new();
    let mut tracks = Vec::new();
    let mut pending_embedded: Option<Track> = None;
    let mut pending_extinf_title: Option<String> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.eq_ignore_ascii_case("#EXTM3U") {
            continue;
        }
        if let Some(pl_name) = line.strip_prefix("#PLAYLIST:") {
            let trimmed = pl_name.trim();
            if !trimmed.is_empty() {
                name = trimmed.to_string();
            }
            continue;
        }
        if let Some(desc) = line.strip_prefix("#1MUSIC-DESC:") {
            description = desc.trim().to_string();
            continue;
        }
        if let Some(raw_json) = line.strip_prefix("#1MUSIC-TRACK:") {
            if let Ok(tr) = serde_json::from_str::<Track>(raw_json.trim()) {
                pending_embedded = Some(tr);
            }
            continue;
        }
        if let Some(extinf) = line.strip_prefix("#EXTINF:") {
            if let Some((_, label)) = extinf.split_once(',') {
                let cleaned = label.trim();
                if !cleaned.is_empty() {
                    pending_extinf_title = Some(cleaned.to_string());
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        // Media reference line
        if let Some(tr) = pending_embedded.take() {
            pending_extinf_title = None;
            tracks.push(tr);
            continue;
        }

        // Match external M3U8 entry against local library / saved tracks by path, filename stem, or Artist - Title
        let ext_title = pending_extinf_title.take();
        let line_stem = std::path::Path::new(line)
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.trim().to_lowercase());
        let matched = known_tracks.iter().find(|cand| {
            if let Some(ref lp) = cand.local_path {
                if lp == line {
                    return true;
                }
            }
            if let Some(ref stem) = line_stem {
                let combo = format!("{} - {}", cand.singer, cand.name).to_lowercase();
                if &combo == stem || cand.name.to_lowercase() == *stem {
                    return true;
                }
            }
            if let Some(ref label) = ext_title {
                let lower = label.to_lowercase();
                let combo = format!("{} - {}", cand.singer, cand.name).to_lowercase();
                if combo == lower || cand.name.to_lowercase() == lower {
                    return true;
                }
            }
            false
        });
        if let Some(found) = matched {
            tracks.push(found.clone());
        }
    }

    if let Some(tr) = pending_embedded.take() {
        tracks.push(tr);
    }

    Ok((name, description, tracks))
}

async fn import_playlist(
    State(st): State<AppState>,
    Json(req): Json<ImportPlaylistRequest>,
) -> impl IntoResponse {
    let trimmed = req.content.trim();
    if trimmed.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "playlist file is empty" })),
        )
            .into_response();
    }

    let parsed: Result<(String, String, Vec<Track>), String> = if trimmed.starts_with('{') {
        match serde_json::from_str::<JsonPlaylistImportPayload>(trimmed) {
            Ok(payload) => {
                let fallback_name = std::path::Path::new(&req.filename)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .map(|s| s.trim_end_matches(".1music").trim())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Imported Playlist")
                    .to_string();
                let name = payload
                    .name
                    .or_else(|| payload.summary.as_ref().map(|s| s.name.clone()))
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(fallback_name);
                let desc = payload
                    .description
                    .or_else(|| payload.summary.map(|s| s.description))
                    .unwrap_or_default();
                Ok((name, desc, payload.tracks))
            }
            Err(e) => Err(format!("invalid playlist JSON: {e}")),
        }
    } else {
        let local = st.local_library.clone();
        let mut known = tokio::task::spawn_blocking(move || local.list_tracks())
            .await
            .unwrap_or_default();
        known.extend(st.storage.list_saved());
        parse_m3u8_import(&req.filename, trimmed, &known)
    };

    match parsed {
        Ok((name, desc, tracks)) => match st.storage.create_playlist(&name, &desc, &tracks) {
            Ok(detail) => {
                let _ = st.events.send(ServerEvent::PlaylistsUpdated);
                (
                    StatusCode::OK,
                    Json(json!({
                        "playlist": detail,
                        "playlists": st.storage.list_playlists(),
                    })),
                )
                    .into_response()
            }
            Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
        },
        Err(err) => (StatusCode::BAD_REQUEST, Json(json!({ "error": err }))).into_response(),
    }
}

// -----------------------------------------------------------------------------
// Play History, Search History & Per-Track Lyric Offsets (v0.6.0)
// -----------------------------------------------------------------------------

async fn list_play_history(
    State(st): State<AppState>,
    Query(q): Query<HistoryQuery>,
) -> Json<Value> {
    let entries = st.storage.list_play_history(q.limit.unwrap_or(50));
    Json(json!({ "entries": entries }))
}

async fn clear_play_history(State(st): State<AppState>) -> impl IntoResponse {
    match st.storage.clear_play_history() {
        Ok(()) => {
            let _ = st.events.send(ServerEvent::HistoryUpdated);
            (StatusCode::OK, Json(json!({ "ok": true, "entries": [] }))).into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn list_search_history(State(st): State<AppState>) -> Json<Value> {
    Json(json!({ "queries": st.storage.list_search_history() }))
}

async fn record_search_history(
    State(st): State<AppState>,
    Json(req): Json<RecordSearchQueryRequest>,
) -> impl IntoResponse {
    match st.storage.record_search_query(&req.query) {
        Ok(queries) => (StatusCode::OK, Json(json!({ "queries": queries }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn delete_search_history(
    State(st): State<AppState>,
    Query(q): Query<SearchHistoryDeleteQuery>,
) -> impl IntoResponse {
    if let Some(target) = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        match st.storage.remove_search_query(target) {
            Ok(queries) => (StatusCode::OK, Json(json!({ "queries": queries }))).into_response(),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        }
    } else {
        match st.storage.clear_search_history() {
            Ok(()) => (StatusCode::OK, Json(json!({ "queries": [] }))).into_response(),
            Err(e) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response(),
        }
    }
}

async fn get_lyric_offset(State(st): State<AppState>, Path(id): Path<String>) -> Json<Value> {
    Json(json!({
        "trackId": id,
        "offsetMs": st.storage.get_lyric_offset_ms(&id),
    }))
}

async fn set_lyric_offset(
    State(st): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<LyricOffsetRequest>,
) -> impl IntoResponse {
    match st.storage.set_lyric_offset_ms(&id, req.offset_ms) {
        Ok(clamped) => (
            StatusCode::OK,
            Json(json!({ "trackId": id, "offsetMs": clamped })),
        )
            .into_response(),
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
    use crate::models::QualityInfo;

    fn sample_track(id: &str, name: &str) -> Track {
        Track {
            id: id.into(),
            source: Platform::Kw,
            songmid: id.into(),
            name: name.into(),
            singer: "Beyond".into(),
            album_name: "乐与怒".into(),
            album_id: "alb".into(),
            interval: "05:26".into(),
            duration_secs: 326.0,
            pic_url: Some("https://img.example/cover.jpg".into()),
            qualities: vec![QualityInfo {
                quality: Quality::Flac,
                size: Some("36MB".into()),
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

    async fn spawn_test_api() -> (std::net::SocketAddr, Client, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let dl_dir = dir.path().join("dl");
        std::fs::create_dir_all(&dl_dir).unwrap();
        std::fs::write(dl_dir.join("Beyond - 海阔天空.mp3"), b"ID3dummy-mp3-bytes").unwrap();

        let storage = Arc::new(Storage::open(&dir.path().join("1music.db"), dl_dir).unwrap());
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
        (addr, client, dir)
    }

    #[tokio::test]
    async fn api_sets_csp_and_blocks_untrusted_origins() {
        let (addr, client, _dir) = spawn_test_api().await;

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

        let local_cross = client
            .get(format!("http://{addr}/api/bootstrap"))
            .header("Origin", "http://localhost:5173")
            .header("Sec-Fetch-Site", "cross-site")
            .send()
            .await
            .unwrap();
        assert_eq!(local_cross.status(), StatusCode::OK);

        let no_origin_cross = client
            .get(format!("http://{addr}/api/bootstrap"))
            .header("Sec-Fetch-Site", "cross-site")
            .send()
            .await
            .unwrap();
        assert_eq!(no_origin_cross.status(), StatusCode::FORBIDDEN);

        let rebind = client
            .get(format!("http://{addr}/api/bootstrap"))
            .header("Host", "rebind.evil.example:18473")
            .send()
            .await
            .unwrap();
        assert_eq!(rebind.status(), StatusCode::FORBIDDEN);

        // Player queue endpoint returns { queue, tracks, queueIndex, queueLen, playMode }
        let queue_resp = client
            .get(format!("http://{addr}/api/player/queue"))
            .send()
            .await
            .unwrap();
        assert_eq!(queue_resp.status(), StatusCode::OK);
        let queue_json: Value = queue_resp.json().await.unwrap();
        assert!(queue_json.get("queue").and_then(|v| v.as_array()).is_some());
        assert!(queue_json
            .get("tracks")
            .and_then(|v| v.as_array())
            .is_some());
        assert_eq!(
            queue_json.get("queueIndex").and_then(|v| v.as_u64()),
            Some(0)
        );
        assert_eq!(
            queue_json.get("playMode").and_then(|v| v.as_str()),
            Some("listloop")
        );

        let cancel_resp = client
            .post(format!("http://{addr}/api/streaming/oauth/cancel"))
            .send()
            .await
            .unwrap();
        assert_eq!(cancel_resp.status(), StatusCode::OK);

        let pick_resp = client
            .post(format!("http://{addr}/api/desktop/pick-folder"))
            .send()
            .await
            .unwrap();
        assert_eq!(pick_resp.status(), StatusCode::NOT_IMPLEMENTED);
    }

    #[tokio::test]
    async fn queue_playlists_m3u8_roundtrip_history_and_local_inspect_endpoints_work() {
        let (addr, client, _dir) = spawn_test_api().await;
        let t1 = sample_track("kw_1", "海阔天空");
        let t2 = sample_track("kw_2", "光辉岁月");
        let t3 = sample_track("kw_3", "喜欢你");

        // 1. Queue mutations & bounds checks
        let bad_empty = client
            .post(format!("http://{addr}/api/player/queue/append"))
            .json(&json!({ "tracks": [] }))
            .send()
            .await
            .unwrap();
        assert_eq!(bad_empty.status(), StatusCode::BAD_REQUEST);

        let appended: Value = client
            .post(format!("http://{addr}/api/player/queue/append"))
            .json(&json!({ "tracks": [t1, t3] }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(appended["queueLen"], 2);

        let enqueued: Value = client
            .post(format!("http://{addr}/api/player/queue/next"))
            .json(&json!({ "tracks": [t2] }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(enqueued["tracks"][1]["id"], "kw_2");

        let reordered: Value = client
            .put(format!("http://{addr}/api/player/queue/reorder"))
            .json(&json!({ "fromIndex": 2, "toIndex": 1 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(reordered["tracks"][1]["id"], "kw_3");

        let oob_del = client
            .delete(format!("http://{addr}/api/player/queue/99"))
            .send()
            .await
            .unwrap();
        assert_eq!(oob_del.status(), StatusCode::BAD_REQUEST);

        // 2. Playlists CRUD + M3U8 export & import roundtrip
        let created_resp: Value = client
            .post(format!("http://{addr}/api/playlists"))
            .json(&json!({
                "name": "粤语摇滚无损",
                "description": "Beyond 精选",
                "tracks": [t1, t2],
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let pl_id = created_resp["playlist"]["summary"]["id"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(created_resp["playlist"]["summary"]["trackCount"], 2);

        let m3u8_export: Value = client
            .get(format!(
                "http://{addr}/api/playlists/{pl_id}/export?format=m3u8"
            ))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let m3u8_text = m3u8_export["content"].as_str().unwrap();
        assert!(m3u8_text.contains("#EXTM3U"));
        assert!(m3u8_text.contains("#PLAYLIST:粤语摇滚无损"));

        let imported: Value = client
            .post(format!("http://{addr}/api/playlists/import"))
            .json(&json!({
                "filename": "beyond.m3u8",
                "content": m3u8_text,
            }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(imported["playlist"]["summary"]["name"], "粤语摇滚无损");
        assert_eq!(imported["playlist"]["tracks"].as_array().unwrap().len(), 2);

        // 3. Search history & lyric offsets
        let sh: Value = client
            .post(format!("http://{addr}/api/search/history"))
            .json(&json!({ "query": "Beyond" }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(sh["queries"][0], "Beyond");

        let lo: Value = client
            .put(format!("http://{addr}/api/lyrics/offset/kw_1"))
            .json(&json!({ "offsetMs": 500 }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(lo["offsetMs"], 500);

        // 4. Local library scan + play records history + audio inspect works
        let local_res: Value = client
            .post(format!("http://{addr}/api/local/scan"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        let local_track = local_res["tracks"][0].clone();
        let local_id = local_track["id"].as_str().unwrap();

        let inspect_resp = client
            .get(format!("http://{addr}/api/local/inspect/{local_id}"))
            .send()
            .await
            .unwrap();
        assert_eq!(inspect_resp.status(), StatusCode::OK);
        let inspect_json: Value = inspect_resp.json().await.unwrap();
        assert_eq!(inspect_json["artist"], "Beyond");
        assert_eq!(inspect_json["title"], "海阔天空");

        let play_snap: Value = client
            .post(format!("http://{addr}/api/player/play"))
            .json(&json!({ "track": local_track }))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(play_snap["status"], "playing");

        let hist: Value = client
            .get(format!("http://{addr}/api/history"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(hist["entries"].as_array().unwrap().len(), 1);
        assert_eq!(hist["entries"][0]["playCount"], 1);
    }
}

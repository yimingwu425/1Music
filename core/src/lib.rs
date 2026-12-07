pub mod api;
pub mod download;
pub mod local_library;
pub mod models;
pub mod openapi;
pub mod platforms;
pub mod player;
pub mod plugins;
pub mod resolvers;
pub mod security;
pub mod sources;
pub mod storage;
pub mod streaming;
pub mod sync_util;

use crate::api::{build_router, AppState};
use crate::download::DownloadManager;
use crate::local_library::LocalLibrary;
use crate::openapi::build_openapi_router;
use crate::player::proxy::StreamProxy;
use crate::player::PlayerManager;
use crate::plugins::PluginManager;
use crate::resolvers::ResolverManager;
use crate::security::OpenApiSecurity;
use crate::sources::SourceManager;
use crate::storage::Storage;
use crate::streaming::StreamingManager;
use reqwest::Client;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::broadcast;

#[derive(Debug, Clone)]
pub struct CoreConfig {
    pub host: String,
    pub port: u16,
    pub openapi_port: u16,
    pub openapi_token: Option<String>,
    pub openapi_allowed_origins: Vec<String>,
    pub data_dir: PathBuf,
    pub download_dir: PathBuf,
    pub web_dist: Option<PathBuf>,
    pub ready_file: Option<PathBuf>,
    pub auto_sync: bool,
}

pub async fn run_server(cfg: CoreConfig) -> Result<(), String> {
    std::fs::create_dir_all(&cfg.data_dir)
        .map_err(|e| format!("create data dir {}: {e}", cfg.data_dir.display()))?;
    std::fs::create_dir_all(&cfg.download_dir)
        .map_err(|e| format!("create download dir {}: {e}", cfg.download_dir.display()))?;

    let db_path = cfg.data_dir.join("1music.db");
    let storage = Arc::new(
        Storage::open(&db_path, cfg.download_dir.clone())
            .map_err(|e| format!("open sqlite {}: {e}", db_path.display()))?,
    );

    let client = Client::builder()
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(20))
        .pool_max_idle_per_host(8)
        .build()
        .map_err(|e| format!("build http client: {e}"))?;

    let stream_client = Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .read_timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(8)
        .build()
        .map_err(|e| format!("build stream http client: {e}"))?;

    let (events_tx, _) = broadcast::channel(256);
    let sources = SourceManager::new(client.clone(), storage.clone(), events_tx.clone());
    let resolvers = ResolverManager::new(storage.clone(), events_tx.clone());
    let plugins = PluginManager::new(storage.clone(), events_tx.clone());
    let local_library = LocalLibrary::new(storage.clone());
    let streaming = StreamingManager::new(client.clone(), storage.clone(), events_tx.clone());
    let proxy = StreamProxy::new(stream_client.clone());
    let player = PlayerManager::new(
        client.clone(),
        storage.clone(),
        sources.clone(),
        resolvers.clone(),
        plugins.clone(),
        local_library.clone(),
        streaming.clone(),
        proxy.clone(),
        events_tx.clone(),
    );
    let downloads = DownloadManager::new(
        stream_client,
        storage.clone(),
        sources.clone(),
        resolvers.clone(),
        plugins.clone(),
        streaming.clone(),
        local_library.clone(),
        events_tx.clone(),
    );

    // Bind optional LX-compatible Open API strictly on 127.0.0.1:<openapi_port>
    let mut openapi_addr_str: Option<String> = None;
    let mut openapi_listener: Option<TcpListener> = None;
    if cfg.openapi_port > 0 {
        let bind_addr = format!("127.0.0.1:{}", cfg.openapi_port);
        match TcpListener::bind(&bind_addr).await {
            Ok(l) => {
                if let Ok(local) = l.local_addr() {
                    openapi_addr_str = Some(format!("http://{local}"));
                }
                openapi_listener = Some(l);
            }
            Err(e) => {
                tracing::warn!(
                    port = cfg.openapi_port,
                    error = %e,
                    "Open API port unavailable; continuing without Open API"
                );
            }
        }
    }

    let state = AppState {
        client,
        storage,
        sources: sources.clone(),
        resolvers,
        plugins,
        local_library,
        streaming,
        player,
        downloads,
        proxy,
        events: events_tx,
        openapi_addr: openapi_addr_str.clone(),
        openapi_token: cfg.openapi_token.clone(),
    };

    if let Some(listener) = openapi_listener {
        let token_file = cfg.data_dir.join("openapi.token");
        if let Some(ref token) = cfg.openapi_token {
            if let Err(e) = write_secret_file(&token_file, token) {
                tracing::warn!(
                    path = %token_file.display(),
                    error = %e,
                    "failed writing openapi.token file"
                );
            }
        } else {
            let _ = std::fs::remove_file(&token_file);
        }

        let openapi_sec = OpenApiSecurity {
            token: cfg.openapi_token.clone(),
            allowed_origins: Arc::new(cfg.openapi_allowed_origins.clone()),
        };
        let listen_label = openapi_addr_str
            .clone()
            .unwrap_or_else(|| format!("http://127.0.0.1:{}", cfg.openapi_port));
        let auth_enabled = openapi_sec.token.is_some();
        let openapi_router = build_openapi_router(state.clone(), openapi_sec);
        tokio::spawn(async move {
            tracing::info!(
                addr = %listen_label,
                auth_enabled,
                "Open API server listening"
            );
            if let Err(e) = axum::serve(listener, openapi_router).await {
                tracing::warn!(error = %e, "Open API server exited");
            }
        });
    }

    let bind_addr: SocketAddr = format!("{}:{}", cfg.host, cfg.port)
        .parse()
        .map_err(|e| format!("invalid bind addr: {e}"))?;
    if !bind_addr.ip().is_loopback() {
        tracing::warn!(
            bind_addr = %bind_addr,
            "1music-core is binding to a non-loopback address; prefer 127.0.0.1"
        );
    }
    let listener = TcpListener::bind(bind_addr)
        .await
        .map_err(|e| format!("bind {bind_addr}: {e}"))?;
    let local_addr = listener.local_addr().map_err(|e| e.to_string())?;
    let base_url = format!("http://{local_addr}");
    state.streaming.set_local_base_url(base_url.clone());

    if let Some(ref ready_file) = cfg.ready_file {
        if let Some(parent) = ready_file.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let _ = std::fs::write(ready_file, format!("{base_url}\n"));
    }

    // Handshake line consumed by Tauri desktop shell
    println!("READY {base_url}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    tracing::info!(base_url = %base_url, "1music-core listening");

    // Load cached source sandboxes and trigger optional auto-sync asynchronously
    // after ready_file & READY handshake so cold startup is never blocked.
    {
        let sources_bg = sources.clone();
        let auto_sync = cfg.auto_sync;
        tokio::spawn(async move {
            sources_bg.load_cached_sandboxes().await;
            if auto_sync {
                sources_bg.sync_and_probe(false).await;
            }
        });
    }

    let router = build_router(state, cfg.web_dist);
    axum::serve(listener, router)
        .await
        .map_err(|e| format!("axum serve error: {e}"))
}

fn write_secret_file(path: &std::path::Path, secret: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(format!("{secret}\n").as_bytes())?;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        Ok(())
    }
    #[cfg(not(unix))]
    {
        std::fs::write(path, format!("{secret}\n"))
    }
}

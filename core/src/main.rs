use onemusic_core::security::{generate_session_token, normalize_origin};
use onemusic_core::{run_server, CoreConfig};
use std::path::PathBuf;

fn default_home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn parse_origin_list(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(normalize_origin)
        .collect()
}

fn parse_bool_env(name: &str) -> bool {
    std::env::var(name)
        .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(false)
}

fn parse_args() -> CoreConfig {
    let home = default_home_dir();
    let mut cfg = CoreConfig {
        host: "127.0.0.1".to_string(),
        port: 0,
        openapi_port: 23330,
        openapi_token: Some(generate_session_token()),
        openapi_allowed_origins: Vec::new(),
        data_dir: home.join(".1music"),
        download_dir: home.join("Downloads").join("1Music"),
        web_dist: None,
        ready_file: None,
        auto_sync: true,
    };

    // Environment variables provide defaults that explicit CLI flags can override.
    if let Ok(v) = std::env::var("ONEMUSIC_PORT") {
        if let Ok(p) = v.parse::<u16>() {
            cfg.port = p;
        }
    }
    if let Ok(v) = std::env::var("ONEMUSIC_OPENAPI_PORT") {
        if let Ok(p) = v.parse::<u16>() {
            cfg.openapi_port = p;
        }
    }
    if parse_bool_env("ONEMUSIC_OPENAPI_NO_AUTH") {
        cfg.openapi_token = None;
    }
    if let Ok(v) = std::env::var("ONEMUSIC_OPENAPI_TOKEN") {
        let trimmed = v.trim();
        if trimmed.is_empty() {
            tracing::warn!(
                "ignoring empty ONEMUSIC_OPENAPI_TOKEN; use ONEMUSIC_OPENAPI_NO_AUTH=1 or --openapi-no-auth to disable auth"
            );
        } else {
            cfg.openapi_token = Some(trimmed.to_string());
        }
    }
    if let Ok(v) = std::env::var("ONEMUSIC_OPENAPI_ORIGINS") {
        cfg.openapi_allowed_origins = parse_origin_list(&v);
    }
    if let Ok(v) = std::env::var("ONEMUSIC_WEB_DIST") {
        if !v.trim().is_empty() {
            cfg.web_dist = Some(PathBuf::from(v));
        }
    }

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--host" => {
                if let Some(v) = args.next() {
                    cfg.host = v;
                }
            }
            "--port" => {
                if let Some(v) = args.next() {
                    if let Ok(p) = v.parse::<u16>() {
                        cfg.port = p;
                    }
                }
            }
            "--openapi-port" => {
                if let Some(v) = args.next() {
                    if let Ok(p) = v.parse::<u16>() {
                        cfg.openapi_port = p;
                    }
                }
            }
            "--openapi-token" => {
                if let Some(v) = args.next() {
                    let trimmed = v.trim();
                    if trimmed.is_empty() {
                        tracing::warn!(
                            "ignoring empty --openapi-token; pass --openapi-no-auth to disable auth"
                        );
                    } else {
                        cfg.openapi_token = Some(trimmed.to_string());
                    }
                }
            }
            "--openapi-no-auth" => {
                cfg.openapi_token = None;
            }
            "--openapi-origins" => {
                if let Some(v) = args.next() {
                    cfg.openapi_allowed_origins = parse_origin_list(&v);
                }
            }
            "--data-dir" => {
                if let Some(v) = args.next() {
                    cfg.data_dir = PathBuf::from(v);
                }
            }
            "--download-dir" => {
                if let Some(v) = args.next() {
                    cfg.download_dir = PathBuf::from(v);
                }
            }
            "--web-dist" => {
                if let Some(v) = args.next() {
                    cfg.web_dist = Some(PathBuf::from(v));
                }
            }
            "--ready-file" => {
                if let Some(v) = args.next() {
                    cfg.ready_file = Some(PathBuf::from(v));
                }
            }
            "--no-auto-sync" => {
                cfg.auto_sync = false;
            }
            _ => {}
        }
    }

    cfg
}

fn main() {
    if std::env::args().any(|a| a == "--plugin-worker") {
        let code = onemusic_core::plugins::run_plugin_worker_cli();
        std::process::exit(code);
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "onemusic_core=info,warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let cfg = parse_args();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_stack_size(8 * 1024 * 1024)
        .build()
        .expect("build tokio runtime");
    if let Err(err) = rt.block_on(run_server(cfg)) {
        eprintln!("1music-core fatal error: {err}");
        std::process::exit(1);
    }
}

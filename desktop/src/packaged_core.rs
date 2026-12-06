use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

pub struct CoreHandle {
    child: Mutex<Option<Child>>,
    ready_file: Option<PathBuf>,
}

impl CoreHandle {
    pub fn empty() -> Self {
        Self {
            child: Mutex::new(None),
            ready_file: None,
        }
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut child) = guard.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
        if let Some(ref rf) = self.ready_file {
            let _ = fs::remove_file(rf);
        }
    }
}

impl Drop for CoreHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn find_core_binary(app: &AppHandle) -> Result<PathBuf, String> {
    let bin_name = if cfg!(windows) {
        "1music-core.exe"
    } else {
        "1music-core"
    };

    if let Ok(res_dir) = app.path().resource_dir() {
        let candidate = res_dir.join("runtime").join("bin").join(bin_name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(bin_name);
            if sibling.is_file() {
                return Ok(sibling);
            }
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(workspace_root) = manifest_dir.parent() {
        for profile in ["release", "debug"] {
            let candidate = workspace_root.join("target").join(profile).join(bin_name);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }

    Err(format!("Unable to locate {bin_name} runtime binary"))
}

fn find_web_dist(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(res_dir) = app.path().resource_dir() {
        let candidate = res_dir.join("runtime").join("web").join("dist");
        if candidate.join("index.html").is_file() {
            return Some(candidate);
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(workspace_root) = manifest_dir.parent() {
        let candidate = workspace_root.join("web").join("dist");
        if candidate.join("index.html").is_file() {
            return Some(candidate);
        }
    }
    None
}

fn probe_health(base_url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(base_url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let port = parsed.port_or_known_default().unwrap_or(80);
    let Ok(mut stream) = TcpStream::connect((host, port)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let req =
        format!("GET /api/health HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 256];
    match stream.read(&mut buf) {
        Ok(n) if n > 0 => {
            let text = String::from_utf8_lossy(&buf[..n]);
            text.contains("200 OK")
        }
        _ => false,
    }
}

fn wait_for_ready_url(
    ready_file: &Path,
    child: &mut Child,
    timeout: Duration,
) -> Result<String, String> {
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!(
                "1music-core exited prematurely with status {status}"
            ));
        }
        if let Ok(content) = fs::read_to_string(ready_file) {
            let trimmed = content.trim();
            if trimmed.starts_with("http://127.0.0.1:") && probe_health(trimmed) {
                return Ok(trimmed.to_string());
            }
        }
        thread::sleep(Duration::from_millis(60));
    }
    Err("Timed out waiting for 1music-core to become healthy".to_string())
}

pub fn start_or_resolve_core(
    app: &AppHandle,
    bridge: Option<(&str, &str)>,
) -> Result<(String, CoreHandle), String> {
    if let Ok(dev_url) = std::env::var("ONEMUSIC_DESKTOP_URL") {
        let trimmed = dev_url.trim();
        if !trimmed.is_empty() {
            return Ok((trimmed.to_string(), CoreHandle::empty()));
        }
    }

    let bin_path = find_core_binary(app)?;
    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from(".1music"));
    let download_dir = app
        .path()
        .download_dir()
        .unwrap_or_else(|_| data_dir.clone())
        .join("1Music");

    let _ = fs::create_dir_all(&data_dir);
    let _ = fs::create_dir_all(&download_dir);

    let ready_file = std::env::temp_dir().join(format!("1music-core-{}.ready", std::process::id()));
    let _ = fs::remove_file(&ready_file);

    let mut cmd = Command::new(&bin_path);
    cmd.arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg("0")
        .arg("--data-dir")
        .arg(&data_dir)
        .arg("--download-dir")
        .arg(&download_dir)
        .arg("--ready-file")
        .arg(&ready_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit());

    if let Some((bridge_url, bridge_token)) = bridge {
        cmd.env("ONEMUSIC_DESKTOP_BRIDGE_URL", bridge_url)
            .env("ONEMUSIC_DESKTOP_BRIDGE_TOKEN", bridge_token);
    }

    if let Some(dist) = find_web_dist(app) {
        cmd.arg("--web-dist").arg(dist);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to spawn {}: {e}", bin_path.display()))?;

    match wait_for_ready_url(&ready_file, &mut child, Duration::from_secs(15)) {
        Ok(url) => Ok((
            url,
            CoreHandle {
                child: Mutex::new(Some(child)),
                ready_file: Some(ready_file),
            },
        )),
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(&ready_file);
            Err(err)
        }
    }
}

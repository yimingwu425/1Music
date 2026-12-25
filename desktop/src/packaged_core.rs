use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

const PREFERRED_CORE_PORT: u16 = 18473;
const STARTUP_WAIT_TIMEOUT: Duration = Duration::from_secs(25);
const LOG_TAIL_LINES: usize = 25;
const LOG_TAIL_MAX_CHARS: usize = 2400;

#[derive(Debug, Clone)]
pub struct CoreStartupError {
    pub message: String,
    pub log_path: Option<PathBuf>,
    pub log_tail: Option<String>,
}

impl CoreStartupError {
    pub fn simple(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            log_path: None,
            log_tail: None,
        }
    }

    pub fn with_log(
        message: impl Into<String>,
        log_path: Option<PathBuf>,
        log_tail: Option<String>,
    ) -> Self {
        Self {
            message: message.into(),
            log_path,
            log_tail,
        }
    }
}

impl fmt::Display for CoreStartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)?;
        if let Some(ref path) = self.log_path {
            write!(f, "\nLog file: {}", path.display())?;
        }
        if let Some(ref tail) = self.log_tail {
            if !tail.trim().is_empty() {
                write!(f, "\nRecent core.log output:\n{tail}")?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for CoreStartupError {}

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

fn create_private_file(path: &Path) -> std::io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.create(true).write(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(file)
}

fn choose_core_port() -> u16 {
    match TcpListener::bind(("127.0.0.1", PREFERRED_CORE_PORT)) {
        Ok(listener) => {
            drop(listener);
            PREFERRED_CORE_PORT
        }
        Err(_) => 0,
    }
}

fn read_log_tail(log_path: &Path, max_lines: usize, max_chars: usize) -> Option<String> {
    let bytes = fs::read(log_path).ok()?;
    if bytes.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes);
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        return None;
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let start_line = lines.len().saturating_sub(max_lines);
    let joined = lines[start_line..].join("\n");
    if joined.chars().count() <= max_chars {
        return Some(joined);
    }
    let skip = joined.chars().count() - max_chars;
    let tail: String = joined.chars().skip(skip).collect();
    Some(format!("…{tail}"))
}

fn is_addr_in_use_log(log_tail: Option<&str>) -> bool {
    let Some(tail) = log_tail else {
        return false;
    };
    let lower = tail.to_ascii_lowercase();
    lower.contains("address already in use")
        || lower.contains("addrinuse")
        || lower.contains("eaddrinuse")
        || lower.contains("os error 48")
        || lower.contains("os error 98")
}

fn find_core_binary(app: &AppHandle) -> Result<PathBuf, String> {
    let bin_name = if cfg!(windows) {
        "1music-core.exe"
    } else {
        "1music-core"
    };
    let mut checked = Vec::new();

    if let Ok(res_dir) = app.path().resource_dir() {
        let candidate = res_dir.join("runtime").join("bin").join(bin_name);
        if candidate.is_file() {
            return Ok(candidate);
        }
        checked.push(candidate.display().to_string());
    }

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join(bin_name);
            if sibling.is_file() {
                return Ok(sibling);
            }
            checked.push(sibling.display().to_string());
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(workspace_root) = manifest_dir.parent() {
        for profile in ["release", "debug"] {
            let candidate = workspace_root.join("target").join(profile).join(bin_name);
            if candidate.is_file() {
                return Ok(candidate);
            }
            checked.push(candidate.display().to_string());
        }
    }

    Err(format!(
        "Unable to locate {bin_name} runtime binary (checked: {})",
        checked.join(", ")
    ))
}

fn find_web_dist(app: &AppHandle) -> Result<PathBuf, String> {
    let mut checked = Vec::new();

    if let Ok(res_dir) = app.path().resource_dir() {
        let candidate = res_dir.join("runtime").join("web").join("dist");
        if candidate.join("index.html").is_file() {
            return Ok(candidate);
        }
        checked.push(candidate.display().to_string());
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    if let Some(workspace_root) = manifest_dir.parent() {
        let candidate = workspace_root.join("web").join("dist");
        if candidate.join("index.html").is_file() {
            return Ok(candidate);
        }
        checked.push(candidate.display().to_string());
    }

    Err(format!(
        "Unable to locate packaged web UI bundle (missing index.html; checked: {})",
        checked.join(", ")
    ))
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
    Err(format!(
        "Timed out after {}s waiting for 1music-core to become healthy",
        timeout.as_secs()
    ))
}

#[allow(clippy::too_many_arguments)]
fn spawn_core_on_port(
    bin_path: &Path,
    web_dist: &Path,
    data_dir: &Path,
    download_dir: &Path,
    ready_file: &Path,
    log_path: &Path,
    port: u16,
    bridge: Option<(&str, &str)>,
) -> Result<(String, CoreHandle), CoreStartupError> {
    let _ = fs::remove_file(ready_file);
    // Pre-create with 0o600 on Unix so 1music-core's fs::write preserves private permissions.
    let _ = create_private_file(ready_file);

    let stderr_stdio = match create_private_file(log_path) {
        Ok(file) => Stdio::from(file),
        Err(_) => Stdio::null(),
    };

    let mut cmd = Command::new(bin_path);
    cmd.arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(port.to_string())
        .arg("--data-dir")
        .arg(data_dir)
        .arg("--download-dir")
        .arg(download_dir)
        .arg("--ready-file")
        .arg(ready_file)
        .arg("--web-dist")
        .arg(web_dist)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(stderr_stdio);

    if let Some((bridge_url, bridge_token)) = bridge {
        cmd.env("ONEMUSIC_DESKTOP_BRIDGE_URL", bridge_url)
            .env("ONEMUSIC_DESKTOP_BRIDGE_TOKEN", bridge_token);
    }

    let mut child = cmd.spawn().map_err(|e| {
        let _ = fs::remove_file(ready_file);
        let tail = read_log_tail(log_path, LOG_TAIL_LINES, LOG_TAIL_MAX_CHARS);
        CoreStartupError::with_log(
            format!("Failed to spawn {}: {e}", bin_path.display()),
            Some(log_path.to_path_buf()),
            tail,
        )
    })?;

    match wait_for_ready_url(ready_file, &mut child, STARTUP_WAIT_TIMEOUT) {
        Ok(url) => Ok((
            url,
            CoreHandle {
                child: Mutex::new(Some(child)),
                ready_file: Some(ready_file.to_path_buf()),
            },
        )),
        Err(err) => {
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_file(ready_file);
            let tail = read_log_tail(log_path, LOG_TAIL_LINES, LOG_TAIL_MAX_CHARS);
            Err(CoreStartupError::with_log(
                err,
                Some(log_path.to_path_buf()),
                tail,
            ))
        }
    }
}

pub fn start_or_resolve_core(
    app: &AppHandle,
    bridge: Option<(&str, &str)>,
) -> Result<(String, CoreHandle), CoreStartupError> {
    if let Ok(dev_url) = std::env::var("ONEMUSIC_DESKTOP_URL") {
        let trimmed = dev_url.trim();
        if !trimmed.is_empty() {
            return Ok((trimmed.to_string(), CoreHandle::empty()));
        }
    }

    let data_dir = app
        .path()
        .app_data_dir()
        .unwrap_or_else(|_| PathBuf::from(".1music"));
    let download_dir = app
        .path()
        .download_dir()
        .unwrap_or_else(|_| data_dir.clone())
        .join("1Music");

    fs::create_dir_all(&data_dir).map_err(|e| {
        CoreStartupError::simple(format!(
            "Failed to create application data directory {}: {e}",
            data_dir.display()
        ))
    })?;
    let _ = fs::create_dir_all(&download_dir);

    let log_path = data_dir.join("core.log");
    let bin_path = find_core_binary(app)
        .map_err(|msg| CoreStartupError::with_log(msg, Some(log_path.clone()), None))?;
    let web_dist = find_web_dist(app)
        .map_err(|msg| CoreStartupError::with_log(msg, Some(log_path.clone()), None))?;

    let ready_file = data_dir.join(format!("1music-core-{}.ready", std::process::id()));
    let preferred_port = choose_core_port();

    match spawn_core_on_port(
        &bin_path,
        &web_dist,
        &data_dir,
        &download_dir,
        &ready_file,
        &log_path,
        preferred_port,
        bridge,
    ) {
        Ok(res) => Ok(res),
        Err(first_err)
            if preferred_port != 0 && is_addr_in_use_log(first_err.log_tail.as_deref()) =>
        {
            spawn_core_on_port(
                &bin_path,
                &web_dist,
                &data_dir,
                &download_dir,
                &ready_file,
                &log_path,
                0,
                bridge,
            )
        }
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_log_tail_limits_lines_and_handles_utf8() {
        let dir =
            std::env::temp_dir().join(format!("onemusic-desktop-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("tail.log");
        let content: String = (1..=40)
            .map(|i| format!("日志行 {i}: startup event"))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&path, content).unwrap();

        let tail = read_log_tail(&path, 5, 200).unwrap();
        assert!(tail.contains("日志行 40"));
        assert!(!tail.contains("日志行 1:"));

        let short = read_log_tail(&path, 5, 16).unwrap();
        assert!(short.starts_with('…'));
        assert!(short.contains("event"));

        let _ = fs::remove_file(&path);
        let _ = fs::remove_dir(&dir);
    }

    #[test]
    fn choose_core_port_falls_back_when_preferred_port_is_busy() {
        let held = TcpListener::bind(("127.0.0.1", PREFERRED_CORE_PORT));
        if let Ok(_guard) = held {
            assert_eq!(choose_core_port(), 0);
        }
    }

    #[test]
    fn detects_addr_in_use_in_log_tail() {
        assert!(is_addr_in_use_log(Some(
            "1music-core fatal error: Address already in use (os error 48)"
        )));
        assert!(!is_addr_in_use_log(Some("database migration error")));
        assert!(!is_addr_in_use_log(None));
    }

    #[test]
    fn startup_error_display_includes_log_info() {
        let err = CoreStartupError::with_log(
            "1music-core exited prematurely",
            Some(PathBuf::from("/tmp/core.log")),
            Some("panic: bind failed".to_string()),
        );
        let rendered = err.to_string();
        assert!(rendered.contains("1music-core exited prematurely"));
        assert!(rendered.contains("/tmp/core.log"));
        assert!(rendered.contains("panic: bind failed"));
    }

    #[cfg(unix)]
    #[test]
    fn create_private_file_uses_0600_mode() {
        use std::os::unix::fs::PermissionsExt;

        let path = std::env::temp_dir().join(format!(
            "onemusic-private-test-{}.ready",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        let _f = create_private_file(&path).unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_file(&path);
    }
}

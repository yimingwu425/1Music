use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use url::Url;

const YTM_GOOGLE_LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&passive=true&continue=https%3A%2F%2Fmusic.youtube.com%2F";
#[cfg(target_os = "macos")]
const MACOS_SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15";
const MAX_BRIDGE_REQ_BYTES: usize = 8192;
const MAX_CONCURRENT_BRIDGE_CONNS: usize = 16;
const COOKIE_POLL_DELAYS_MS: &[u64] = &[300, 500, 800, 1000, 1200, 1500, 2000, 2000, 2500, 3000];

#[derive(Clone)]
struct LoginSessionTarget {
    session_id: String,
    callback_url: Url,
    bridge_token: String,
}

struct ActiveLoginState {
    label: String,
    target: Arc<Mutex<LoginSessionTarget>>,
    completed: Arc<AtomicBool>,
    polling: Arc<AtomicBool>,
}

static WINDOW_SEQ: AtomicU64 = AtomicU64::new(0);
static ACTIVE_LOGIN: Mutex<Option<ActiveLoginState>> = Mutex::new(None);
static ACTIVE_BRIDGE_CONNS: AtomicUsize = AtomicUsize::new(0);
#[cfg(target_os = "macos")]
static PICKER_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct AtomicBoolResetGuard(Arc<AtomicBool>);

impl Drop for AtomicBoolResetGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

struct StaticConnGuard;

impl Drop for StaticConnGuard {
    fn drop(&mut self) {
        ACTIVE_BRIDGE_CONNS.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(target_os = "macos")]
struct PickerGuard;

#[cfg(target_os = "macos")]
impl Drop for PickerGuard {
    fn drop(&mut self) {
        PICKER_IN_FLIGHT.store(false, Ordering::SeqCst);
    }
}

pub(crate) fn json_escape_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write as _;
                let _ = write!(&mut out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn generate_bridge_token() -> String {
    let mut bytes = [0u8; 32];
    let mut filled = false;
    #[cfg(unix)]
    {
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            if f.read_exact(&mut bytes).is_ok() {
                filled = true;
            }
        }
    }
    if !filled {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let pid = std::process::id() as u128;
        let mut state = nanos ^ (pid.wrapping_shl(32)) ^ 0x9e37_79b9_7f4a_7c15_u128;
        for chunk in bytes.chunks_mut(8) {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let val = (state >> 32) as u64;
            chunk.copy_from_slice(&val.to_le_bytes());
        }
    }
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_valid_session_id(s: &str) -> bool {
    (8..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn is_valid_loopback_callback(raw: &str) -> Option<Url> {
    let parsed = Url::parse(raw).ok()?;
    if parsed.scheme() != "http" {
        return None;
    }
    if parsed.host_str() != Some("127.0.0.1") {
        return None;
    }
    parsed.port()?;
    if parsed.path() != "/api/streaming/oauth/complete" {
        return None;
    }
    Some(parsed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CallbackResult {
    Ok,
    Rejected,
    TransportError,
}

fn parse_http_status_code(resp_head: &str) -> Option<u16> {
    let first_line = resp_head.lines().next()?.trim();
    let mut parts = first_line.split_whitespace();
    let version = parts.next()?;
    if !version.starts_with("HTTP/") {
        return None;
    }
    parts.next()?.parse::<u16>().ok()
}

fn post_auth_callback(
    callback_url: &Url,
    bridge_token: &str,
    session_id: &str,
    status: &str,
    cookie_body: &str,
) -> CallbackResult {
    let Some(host) = callback_url.host_str() else {
        return CallbackResult::TransportError;
    };
    let Some(port) = callback_url.port() else {
        return CallbackResult::TransportError;
    };
    let Ok(mut stream) = TcpStream::connect((host, port)) else {
        return CallbackResult::TransportError;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(20)));

    let body_bytes = cookie_body.as_bytes();
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {host}:{port}\r\nX-Bridge-Token: {bridge_token}\r\nX-Session-Id: {session_id}\r\nX-Auth-Status: {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        callback_url.path(),
        body_bytes.len()
    );
    if stream.write_all(req.as_bytes()).is_err() {
        return CallbackResult::TransportError;
    }
    if !body_bytes.is_empty() && stream.write_all(body_bytes).is_err() {
        return CallbackResult::TransportError;
    }
    if stream.flush().is_err() {
        return CallbackResult::TransportError;
    }

    let mut resp_buf = [0u8; 1024];
    let n = loop {
        match stream.read(&mut resp_buf) {
            Ok(n) => break n,
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return CallbackResult::TransportError,
        }
    };
    if n == 0 {
        return CallbackResult::TransportError;
    }
    let text = String::from_utf8_lossy(&resp_buf[..n]);
    match parse_http_status_code(&text) {
        Some(200) => CallbackResult::Ok,
        Some(_) => CallbackResult::Rejected,
        None => CallbackResult::TransportError,
    }
}

fn is_ytm_ready_url(url: &Url) -> bool {
    url.scheme() == "https"
        && url.host_str() == Some("music.youtube.com")
        && !url.path().starts_with("/signin")
        && !url.path().starts_with("/logout")
}

fn is_music_youtube_cookie_domain(domain: Option<&str>) -> bool {
    let Some(raw) = domain else {
        return false;
    };
    let normalized = raw.trim().trim_start_matches('.').to_ascii_lowercase();
    normalized == "youtube.com" || normalized == "music.youtube.com"
}

fn has_google_auth_cookies(cookies: &BTreeMap<String, String>) -> bool {
    let has_sapisid = cookies.contains_key("SAPISID")
        || cookies.contains_key("__Secure-3PAPISID")
        || cookies.contains_key("__Secure-1PAPISID");
    let has_session = cookies.contains_key("SID")
        || cookies.contains_key("__Secure-3PSID")
        || cookies.contains_key("__Secure-1PSID")
        || cookies.contains_key("LOGIN_INFO");
    has_sapisid && has_session
}

fn collect_youtube_cookies(win: &WebviewWindow) -> BTreeMap<String, String> {
    let mut merged = BTreeMap::new();

    // Primary: read full store and filter RFC 6265 domains for music.youtube.com.
    // On macOS WKWebView, wry's `cookies_for_url` uses exact domain equality and misses
    // `.youtube.com` cookies when queried for `https://music.youtube.com/`.
    if let Ok(all_cookies) = win.cookies() {
        for c in &all_cookies {
            if !is_music_youtube_cookie_domain(c.domain()) {
                continue;
            }
            let domain = c
                .domain()
                .unwrap_or("")
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if domain == "youtube.com" {
                let k = c.name().trim();
                let v = c.value().trim();
                if !k.is_empty() && !v.is_empty() {
                    merged.insert(k.to_string(), v.to_string());
                }
            }
        }
        for c in &all_cookies {
            let domain = c
                .domain()
                .unwrap_or("")
                .trim()
                .trim_start_matches('.')
                .to_ascii_lowercase();
            if domain == "music.youtube.com" {
                let k = c.name().trim();
                let v = c.value().trim();
                if !k.is_empty() && !v.is_empty() {
                    merged.insert(k.to_string(), v.to_string());
                }
            }
        }
    }

    // Supplemental URL queries for host-only cookies or backends where `cookies()` omits entries.
    for raw_url in ["https://youtube.com/", "https://music.youtube.com/"] {
        if let Ok(u) = Url::parse(raw_url) {
            if let Ok(list) = win.cookies_for_url(u) {
                for c in list {
                    let k = c.name().trim();
                    let v = c.value().trim();
                    if !k.is_empty() && !v.is_empty() {
                        merged.insert(k.to_string(), v.to_string());
                    }
                }
            }
        }
    }

    merged
}

fn spawn_cookie_poll(
    win: WebviewWindow,
    target: Arc<Mutex<LoginSessionTarget>>,
    completed: Arc<AtomicBool>,
    polling: Arc<AtomicBool>,
) {
    if completed.load(Ordering::SeqCst) {
        return;
    }
    if polling
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return;
    }

    thread::spawn(move || {
        let _guard = AtomicBoolResetGuard(polling);

        for &delay_ms in COOKIE_POLL_DELAYS_MS {
            thread::sleep(Duration::from_millis(delay_ms));
            if completed.load(Ordering::SeqCst) {
                break;
            }
            if let Ok(curr_url) = win.url() {
                if !is_ytm_ready_url(&curr_url) {
                    break;
                }
            }

            let merged = collect_youtube_cookies(&win);
            if !has_google_auth_cookies(&merged) {
                continue;
            }
            if completed.load(Ordering::SeqCst) {
                break;
            }

            let current_target = match target.lock() {
                Ok(guard) => guard.clone(),
                Err(_) => break,
            };

            let cookie_header = merged
                .into_iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect::<Vec<_>>()
                .join("; ");

            match post_auth_callback(
                &current_target.callback_url,
                &current_target.bridge_token,
                &current_target.session_id,
                "ok",
                &cookie_header,
            ) {
                CallbackResult::Ok => {
                    completed.store(true, Ordering::SeqCst);
                    let _ = win.close();
                    break;
                }
                CallbackResult::Rejected => {
                    // Backend rejected cookies (already recorded error for this session).
                    // Keep the login window open so the user can see/fix account prompts.
                    let same_session = target
                        .lock()
                        .map(|g| g.session_id == current_target.session_id)
                        .unwrap_or(true);
                    if same_session {
                        completed.store(true, Ordering::SeqCst);
                    }
                    let _ = win.set_focus();
                    break;
                }
                CallbackResult::TransportError => {
                    // Keep window open and retry on the next poll tick.
                }
            }
        }
    });
}

pub fn close_active_login_window(app: &AppHandle) {
    if let Ok(mut guard) = ACTIVE_LOGIN.lock() {
        if let Some(old) = guard.take() {
            old.completed.store(true, Ordering::SeqCst);
            if let Some(win) = app.get_webview_window(&old.label) {
                let _ = win.close();
            }
        }
    }
}

fn open_google_login_window(
    app: AppHandle,
    session_id: String,
    callback_url: Url,
    bridge_token: String,
) -> Result<(), String> {
    let app_for_main = app.clone();
    app.run_on_main_thread(move || {
        // Reuse an already-open Google login window instead of discarding in-progress auth.
        let reused = {
            if let Ok(mut guard) = ACTIVE_LOGIN.lock() {
                if let Some(ref active) = *guard {
                    if let Some(win) = app_for_main.get_webview_window(&active.label) {
                        let new_target = LoginSessionTarget {
                            session_id: session_id.clone(),
                            callback_url: callback_url.clone(),
                            bridge_token: bridge_token.clone(),
                        };
                        let prev_target = active.target.lock().ok().map(|mut t| {
                            let old = t.clone();
                            *t = new_target;
                            old
                        });
                        let was_completed = active.completed.swap(false, Ordering::SeqCst);
                        if let Some(old) = prev_target {
                            if !was_completed && old.session_id != session_id {
                                thread::spawn(move || {
                                    let _ = post_auth_callback(
                                        &old.callback_url,
                                        &old.bridge_token,
                                        &old.session_id,
                                        "cancelled",
                                        "",
                                    );
                                });
                            }
                        }
                        let _ = win.unminimize();
                        let _ = win.show();
                        let _ = win.set_focus();
                        if let Ok(curr_url) = win.url() {
                            if is_ytm_ready_url(&curr_url) {
                                spawn_cookie_poll(
                                    win,
                                    active.target.clone(),
                                    active.completed.clone(),
                                    active.polling.clone(),
                                );
                            }
                        }
                        true
                    } else {
                        *guard = None;
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        };

        if reused {
            return;
        }

        let Ok(start_url) = Url::parse(YTM_GOOGLE_LOGIN_URL) else {
            return;
        };

        let seq = WINDOW_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
        let label = format!("ytm-google-login-{seq}");
        let target = Arc::new(Mutex::new(LoginSessionTarget {
            session_id: session_id.clone(),
            callback_url: callback_url.clone(),
            bridge_token: bridge_token.clone(),
        }));
        let completed = Arc::new(AtomicBool::new(false));
        let polling = Arc::new(AtomicBool::new(false));

        let target_load = target.clone();
        let completed_load = completed.clone();
        let polling_load = polling.clone();

        #[allow(unused_mut)]
        let mut builder =
            WebviewWindowBuilder::new(&app_for_main, &label, WebviewUrl::External(start_url))
                .title("登录 YouTube Music — Google")
                .inner_size(500.0, 720.0)
                .min_inner_size(420.0, 560.0)
                .center()
                .resizable(true)
                .on_navigation(|nav_url| matches!(nav_url.scheme(), "https" | "about"))
                .on_page_load(move |window, payload| {
                    if !matches!(payload.event(), PageLoadEvent::Finished) {
                        return;
                    }
                    if !is_ytm_ready_url(payload.url()) || completed_load.load(Ordering::SeqCst) {
                        return;
                    }
                    spawn_cookie_poll(
                        window.clone(),
                        target_load.clone(),
                        completed_load.clone(),
                        polling_load.clone(),
                    );
                });

        #[cfg(target_os = "macos")]
        {
            builder = builder.user_agent(MACOS_SAFARI_UA);
        }

        if let Ok(window) = builder.build() {
            let _ = window.set_focus();
            if let Ok(mut guard) = ACTIVE_LOGIN.lock() {
                *guard = Some(ActiveLoginState {
                    label: label.clone(),
                    target: target.clone(),
                    completed: completed.clone(),
                    polling: polling.clone(),
                });
            }
            let target_close = target.clone();
            let completed_close = completed.clone();
            let label_close = label.clone();
            window.on_window_event(move |event| {
                if matches!(event, WindowEvent::Destroyed) {
                    if let Ok(mut guard) = ACTIVE_LOGIN.lock() {
                        if guard.as_ref().map(|s| s.label.as_str()) == Some(label_close.as_str()) {
                            *guard = None;
                        }
                    }
                    if completed_close
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        if let Ok(current) = target_close.lock().map(|g| g.clone()) {
                            thread::spawn(move || {
                                let _ = post_auth_callback(
                                    &current.callback_url,
                                    &current.bridge_token,
                                    &current.session_id,
                                    "cancelled",
                                    "",
                                );
                            });
                        }
                    }
                }
            });
        } else if completed
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            thread::spawn(move || {
                let _ = post_auth_callback(&callback_url, &bridge_token, &session_id, "failed", "");
            });
        }
    })
    .map_err(|e| format!("failed to dispatch Google login window: {e}"))
}

#[cfg(any(target_os = "macos", test))]
fn parse_osascript_folder_output(
    success: bool,
    exit_code: Option<i32>,
    stdout: &[u8],
    stderr: &[u8],
) -> (&'static str, String) {
    if success {
        let raw = String::from_utf8_lossy(stdout);
        let mut trimmed = raw.trim_end_matches(['\r', '\n']);
        if trimmed.len() > 1 {
            trimmed = trimmed.trim_end_matches('/');
        }
        if trimmed.is_empty() {
            return ("200 OK", r#"{"cancelled":true}"#.to_string());
        }
        return (
            "200 OK",
            format!(r#"{{"path":{}}}"#, json_escape_string(trimmed)),
        );
    }

    let err_text = String::from_utf8_lossy(stderr);
    let err_low = err_text.to_ascii_lowercase();
    if exit_code == Some(1)
        || err_text.contains("-128")
        || err_low.contains("user canceled")
        || err_low.contains("user cancelled")
    {
        return ("200 OK", r#"{"cancelled":true}"#.to_string());
    }

    let detail = err_text.trim();
    let msg = if detail.is_empty() {
        "failed to open native folder picker".to_string()
    } else {
        format!("native folder picker failed: {detail}")
    };
    (
        "500 Internal Server Error",
        format!(r#"{{"error":{}}}"#, json_escape_string(&msg)),
    )
}

#[cfg(target_os = "macos")]
fn pick_folder_json() -> (&'static str, String) {
    if PICKER_IN_FLIGHT
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return (
            "409 Conflict",
            r#"{"error":"folder picker is already open"}"#.to_string(),
        );
    }
    let _guard = PickerGuard;

    match std::process::Command::new("osascript")
        .args([
            "-e",
            r#"POSIX path of (choose folder with prompt "Select Music Folder")"#,
        ])
        .output()
    {
        Ok(output) => parse_osascript_folder_output(
            output.status.success(),
            output.status.code(),
            &output.stdout,
            &output.stderr,
        ),
        Err(err) => (
            "500 Internal Server Error",
            format!(
                r#"{{"error":{}}}"#,
                json_escape_string(&format!("failed to invoke osascript: {err}"))
            ),
        ),
    }
}

#[cfg(not(target_os = "macos"))]
fn pick_folder_json() -> (&'static str, String) {
    (
        "501 Not Implemented",
        r#"{"error":"native folder picker unsupported on this platform"}"#.to_string(),
    )
}

#[derive(Debug, PartialEq, Eq)]
enum ReadHeadError {
    EmptyOrClosed,
    TooLarge,
    Io,
}

fn read_http_request_head(stream: &mut TcpStream) -> Result<Vec<u8>, ReadHeadError> {
    let mut buf = Vec::with_capacity(512);
    let mut chunk = [0u8; 1024];

    loop {
        if buf.len() >= MAX_BRIDGE_REQ_BYTES {
            return Err(ReadHeadError::TooLarge);
        }
        let remaining = MAX_BRIDGE_REQ_BYTES - buf.len();
        let to_read = remaining.min(chunk.len());
        match stream.read(&mut chunk[..to_read]) {
            Ok(0) => {
                if buf.is_empty() {
                    return Err(ReadHeadError::EmptyOrClosed);
                }
                break;
            }
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(ReadHeadError::Io),
        }
    }

    Ok(buf)
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn write_text_response(stream: &mut TcpStream, status: &str, body: &str) {
    write_http_response(stream, status, "text/plain; charset=utf-8", body);
}

fn write_json_response(stream: &mut TcpStream, status: &str, body: &str) {
    write_http_response(stream, status, "application/json; charset=utf-8", body);
}

fn handle_bridge_conn(mut stream: TcpStream, app: &AppHandle, expected_token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));

    let raw = match read_http_request_head(&mut stream) {
        Ok(buf) => buf,
        Err(ReadHeadError::TooLarge) => {
            write_text_response(
                &mut stream,
                "431 Request Header Fields Too Large",
                "request headers too large",
            );
            return;
        }
        Err(_) => return,
    };

    let text = String::from_utf8_lossy(&raw);
    let mut lines = text.split("\r\n");
    let Some(request_line) = lines.next() else {
        write_text_response(&mut stream, "400 Bad Request", "bad request");
        return;
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let raw_path = parts.next().unwrap_or("");
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    let mut token = String::new();
    let mut session_id = String::new();
    let mut callback_raw = String::new();

    for line in lines {
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k_low = k.trim().to_ascii_lowercase();
            let v_trim = v.trim();
            match k_low.as_str() {
                "x-bridge-token" => token = v_trim.to_string(),
                "x-session-id" => session_id = v_trim.to_string(),
                "x-callback-url" => callback_raw = v_trim.to_string(),
                _ => {}
            }
        }
    }

    if method != "POST" {
        write_text_response(&mut stream, "404 Not Found", "not found");
        return;
    }

    let is_json_route = path == "/pick-folder";
    if !matches!(
        path,
        "/open-google-login" | "/close-google-login" | "/pick-folder"
    ) {
        write_text_response(&mut stream, "404 Not Found", "not found");
        return;
    }

    if !constant_time_eq(token.as_bytes(), expected_token.as_bytes()) {
        if is_json_route {
            write_json_response(
                &mut stream,
                "401 Unauthorized",
                r#"{"error":"unauthorized"}"#,
            );
        } else {
            write_text_response(&mut stream, "401 Unauthorized", "unauthorized");
        }
        return;
    }

    match path {
        "/open-google-login" => {
            if !is_valid_session_id(&session_id) {
                write_text_response(&mut stream, "400 Bad Request", "invalid session id");
                return;
            }
            let Some(callback_url) = is_valid_loopback_callback(&callback_raw) else {
                write_text_response(&mut stream, "400 Bad Request", "invalid callback url");
                return;
            };

            match open_google_login_window(
                app.clone(),
                session_id,
                callback_url,
                expected_token.to_string(),
            ) {
                Ok(()) => write_text_response(&mut stream, "200 OK", "ok"),
                Err(err) => write_text_response(&mut stream, "500 Internal Server Error", &err),
            }
        }
        "/close-google-login" => {
            close_active_login_window(app);
            write_text_response(&mut stream, "200 OK", "ok");
        }
        "/pick-folder" => {
            let _ = stream.set_read_timeout(None);
            let (status, body) = pick_folder_json();
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            write_json_response(&mut stream, status, &body);
        }
        _ => {
            write_text_response(&mut stream, "404 Not Found", "not found");
        }
    }
}

pub fn start_bridge(app: AppHandle) -> Result<(String, String), String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind desktop bridge: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("bridge local addr: {e}"))?
        .port();
    let bridge_url = format!("http://127.0.0.1:{port}");
    let bridge_token = generate_bridge_token();

    let token_bg = bridge_token.clone();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let prev = ACTIVE_BRIDGE_CONNS.fetch_add(1, Ordering::SeqCst);
            if prev >= MAX_CONCURRENT_BRIDGE_CONNS {
                ACTIVE_BRIDGE_CONNS.fetch_sub(1, Ordering::SeqCst);
                write_text_response(&mut stream, "503 Service Unavailable", "busy");
                continue;
            }
            let app_conn = app.clone();
            let token_conn = token_bg.clone();
            thread::spawn(move || {
                let _guard = StaticConnGuard;
                handle_bridge_conn(stream, &app_conn, &token_conn);
            });
        }
    });

    Ok((bridge_url, bridge_token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_escape_handles_special_and_unicode_chars() {
        assert_eq!(
            json_escape_string("/Users/Alice/我的\"音乐\"\\2026\n"),
            "\"/Users/Alice/我的\\\"音乐\\\"\\\\2026\\n\""
        );
        assert_eq!(json_escape_string("\u{0007}"), "\"\\u0007\"");
    }

    #[test]
    fn ytm_ready_url_only_accepts_music_youtube_non_signin() {
        assert!(is_ytm_ready_url(
            &Url::parse("https://music.youtube.com/").unwrap()
        ));
        assert!(is_ytm_ready_url(
            &Url::parse("https://music.youtube.com/library/playlists").unwrap()
        ));
        assert!(!is_ytm_ready_url(
            &Url::parse("https://music.youtube.com/signin").unwrap()
        ));
        assert!(!is_ytm_ready_url(
            &Url::parse("https://www.youtube.com/signin").unwrap()
        ));
        assert!(!is_ytm_ready_url(
            &Url::parse("https://accounts.google.com/ServiceLogin").unwrap()
        ));
        assert!(!is_ytm_ready_url(
            &Url::parse("http://music.youtube.com/").unwrap()
        ));
    }

    #[test]
    fn google_auth_cookies_require_both_sapisid_and_session() {
        let mut cookies = BTreeMap::new();
        cookies.insert("SAPISID".to_string(), "abc".to_string());
        assert!(!has_google_auth_cookies(&cookies));

        cookies.insert("SID".to_string(), "def".to_string());
        assert!(has_google_auth_cookies(&cookies));

        let mut cookies2 = BTreeMap::new();
        cookies2.insert("__Secure-3PAPISID".to_string(), "abc".to_string());
        cookies2.insert("LOGIN_INFO".to_string(), "xyz".to_string());
        assert!(has_google_auth_cookies(&cookies2));

        let mut session_only = BTreeMap::new();
        session_only.insert("__Secure-3PSID".to_string(), "def".to_string());
        assert!(!has_google_auth_cookies(&session_only));
    }

    #[test]
    fn cookie_domain_filter_matches_rfc6265_for_music_youtube() {
        assert!(is_music_youtube_cookie_domain(Some(".youtube.com")));
        assert!(is_music_youtube_cookie_domain(Some("youtube.com")));
        assert!(is_music_youtube_cookie_domain(Some("music.youtube.com")));
        assert!(!is_music_youtube_cookie_domain(Some("www.youtube.com")));
        assert!(!is_music_youtube_cookie_domain(Some("accounts.google.com")));
        assert!(!is_music_youtube_cookie_domain(Some("evil-youtube.com")));
        assert!(!is_music_youtube_cookie_domain(None));
    }

    #[test]
    fn parse_osascript_output_handles_success_cancel_and_error() {
        let (status, body) = parse_osascript_folder_output(
            true,
            Some(0),
            b"/Users/alice/Music/My \"FLAC\" Folder/\n",
            b"",
        );
        assert_eq!(status, "200 OK");
        assert_eq!(body, r#"{"path":"/Users/alice/Music/My \"FLAC\" Folder"}"#);

        let (status_root, body_root) = parse_osascript_folder_output(true, Some(0), b"/\n", b"");
        assert_eq!(status_root, "200 OK");
        assert_eq!(body_root, r#"{"path":"/"}"#);

        let (status_cancel, body_cancel) = parse_osascript_folder_output(
            false,
            Some(1),
            b"",
            b"execution error: User canceled. (-128)\n",
        );
        assert_eq!(status_cancel, "200 OK");
        assert_eq!(body_cancel, r#"{"cancelled":true}"#);

        let (status_err, body_err) =
            parse_osascript_folder_output(false, Some(2), b"", b"syntax error: boom");
        assert_eq!(status_err, "500 Internal Server Error");
        assert!(body_err.contains("syntax error: boom"));
    }

    #[test]
    fn parse_http_status_code_distinguishes_200_vs_error() {
        assert_eq!(parse_http_status_code("HTTP/1.1 200 OK\r\n\r\n"), Some(200));
        assert_eq!(
            parse_http_status_code("HTTP/1.1 400 Bad Request\r\n\r\n"),
            Some(400)
        );
        assert_eq!(parse_http_status_code("garbage"), None);
    }

    #[test]
    fn read_http_request_head_reassembles_fragmented_headers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let writer = thread::spawn(move || {
            let mut client = TcpStream::connect(addr).unwrap();
            client
                .write_all(b"POST /close-google-login HTTP/1.1\r\n")
                .unwrap();
            client.flush().unwrap();
            thread::sleep(Duration::from_millis(20));
            client.write_all(b"X-Bridge-Token: secret\r\n\r\n").unwrap();
            client.flush().unwrap();
        });

        let (mut server_stream, _) = listener.accept().unwrap();
        server_stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let head = read_http_request_head(&mut server_stream).unwrap();
        writer.join().unwrap();

        let text = String::from_utf8(head).unwrap();
        assert!(text.contains("POST /close-google-login HTTP/1.1"));
        assert!(text.contains("X-Bridge-Token: secret\r\n\r\n"));
    }
}

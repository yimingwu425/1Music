use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use url::Url;

const YTM_GOOGLE_LOGIN_URL: &str = "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&passive=true&continue=https%3A%2F%2Fmusic.youtube.com%2F";
const MACOS_SAFARI_UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.3 Safari/605.1.15";
const MAX_BRIDGE_REQ_BYTES: usize = 8192;

static WINDOW_SEQ: AtomicU64 = AtomicU64::new(0);
static ACTIVE_LOGIN_LABEL: Mutex<Option<String>> = Mutex::new(None);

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
    if parsed.port().is_none() {
        return None;
    }
    if parsed.path() != "/api/streaming/oauth/complete" {
        return None;
    }
    Some(parsed)
}

fn post_auth_callback(
    callback_url: &Url,
    bridge_token: &str,
    session_id: &str,
    status: &str,
    cookie_body: &str,
) {
    let Some(host) = callback_url.host_str() else {
        return;
    };
    let Some(port) = callback_url.port() else {
        return;
    };
    let Ok(mut stream) = TcpStream::connect((host, port)) else {
        return;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let body_bytes = cookie_body.as_bytes();
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {host}:{port}\r\nX-Bridge-Token: {bridge_token}\r\nX-Session-Id: {session_id}\r\nX-Auth-Status: {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        callback_url.path(),
        body_bytes.len()
    );
    let _ = stream.write_all(req.as_bytes());
    if !body_bytes.is_empty() {
        let _ = stream.write_all(body_bytes);
    }
    let _ = stream.flush();
    let mut drain = [0u8; 256];
    let _ = stream.read(&mut drain);
}

fn is_youtube_host(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("music.youtube.com" | "www.youtube.com" | "youtube.com")
    )
}

fn has_google_auth_cookie(cookies: &BTreeMap<String, String>) -> bool {
    cookies.contains_key("SAPISID")
        || cookies.contains_key("__Secure-3PAPISID")
        || cookies.contains_key("__Secure-1PAPISID")
}

pub fn close_active_login_window(app: &AppHandle) {
    if let Ok(mut guard) = ACTIVE_LOGIN_LABEL.lock() {
        if let Some(old_label) = guard.take() {
            if let Some(win) = app.get_webview_window(&old_label) {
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
        close_active_login_window(&app_for_main);

        let Ok(start_url) = Url::parse(YTM_GOOGLE_LOGIN_URL) else {
            return;
        };

        let seq = WINDOW_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
        let label = format!("ytm-google-login-{seq}");
        let completed = Arc::new(AtomicBool::new(false));
        let polling = Arc::new(AtomicBool::new(false));

        let completed_load = completed.clone();
        let polling_load = polling.clone();
        let session_load = session_id.clone();
        let callback_load = callback_url.clone();
        let token_load = bridge_token.clone();

        let builder =
            WebviewWindowBuilder::new(&app_for_main, &label, WebviewUrl::External(start_url))
                .title("登录 YouTube Music — Google")
                .inner_size(500.0, 720.0)
                .min_inner_size(420.0, 560.0)
                .center()
                .resizable(true)
                .incognito(true)
                .user_agent(MACOS_SAFARI_UA)
                .on_navigation(|nav_url| matches!(nav_url.scheme(), "https" | "about"))
                .on_page_load(move |window, payload| {
                    if !matches!(payload.event(), PageLoadEvent::Finished) {
                        return;
                    }
                    if !is_youtube_host(payload.url()) || completed_load.load(Ordering::SeqCst) {
                        return;
                    }
                    if polling_load
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_err()
                    {
                        return;
                    }

                    let win = window.clone();
                    let completed_bg = completed_load.clone();
                    let polling_bg = polling_load.clone();
                    let sid = session_load.clone();
                    let cb = callback_load.clone();
                    let tok = token_load.clone();

                    thread::spawn(move || {
                        let ytm_url = Url::parse("https://music.youtube.com/").ok();
                        let yt_url = Url::parse("https://www.youtube.com/").ok();

                        for delay_ms in [300u64, 600, 1000, 1500] {
                            thread::sleep(Duration::from_millis(delay_ms));
                            if completed_bg.load(Ordering::SeqCst) {
                                break;
                            }

                            let mut merged = BTreeMap::new();
                            if let Some(ref u) = yt_url {
                                if let Ok(list) = win.cookies_for_url(u.clone()) {
                                    for c in list {
                                        let k = c.name().trim();
                                        let v = c.value().trim();
                                        if !k.is_empty() && !v.is_empty() {
                                            merged.insert(k.to_string(), v.to_string());
                                        }
                                    }
                                }
                            }
                            if let Some(ref u) = ytm_url {
                                if let Ok(list) = win.cookies_for_url(u.clone()) {
                                    for c in list {
                                        let k = c.name().trim();
                                        let v = c.value().trim();
                                        if !k.is_empty() && !v.is_empty() {
                                            merged.insert(k.to_string(), v.to_string());
                                        }
                                    }
                                }
                            }

                            if has_google_auth_cookie(&merged)
                                && completed_bg
                                    .compare_exchange(
                                        false,
                                        true,
                                        Ordering::SeqCst,
                                        Ordering::SeqCst,
                                    )
                                    .is_ok()
                            {
                                let cookie_header = merged
                                    .into_iter()
                                    .map(|(k, v)| format!("{k}={v}"))
                                    .collect::<Vec<_>>()
                                    .join("; ");
                                post_auth_callback(&cb, &tok, &sid, "ok", &cookie_header);
                                let _ = win.close();
                                break;
                            }
                        }
                        polling_bg.store(false, Ordering::SeqCst);
                    });
                });

        if let Ok(window) = builder.build() {
            if let Ok(mut guard) = ACTIVE_LOGIN_LABEL.lock() {
                *guard = Some(label.clone());
            }
            let completed_close = completed.clone();
            let label_close = label.clone();
            window.on_window_event(move |event| {
                if matches!(event, WindowEvent::Destroyed) {
                    if let Ok(mut guard) = ACTIVE_LOGIN_LABEL.lock() {
                        if guard.as_deref() == Some(label_close.as_str()) {
                            *guard = None;
                        }
                    }
                    if completed_close
                        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                    {
                        let cb = callback_url.clone();
                        let tok = bridge_token.clone();
                        let sid = session_id.clone();
                        thread::spawn(move || {
                            post_auth_callback(&cb, &tok, &sid, "cancelled", "");
                        });
                    }
                }
            });
        } else if completed
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            thread::spawn(move || {
                post_auth_callback(&callback_url, &bridge_token, &session_id, "failed", "");
            });
        }
    })
    .map_err(|e| format!("failed to dispatch Google login window: {e}"))
}

fn write_http_response(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn handle_bridge_conn(mut stream: TcpStream, app: &AppHandle, expected_token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let mut buf = [0u8; MAX_BRIDGE_REQ_BYTES];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };
    let text = String::from_utf8_lossy(&buf[..n]);
    let mut lines = text.split("\r\n");
    let Some(request_line) = lines.next() else {
        write_http_response(&mut stream, "400 Bad Request", "bad request");
        return;
    };
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");
    if method != "POST" || path != "/open-google-login" {
        write_http_response(&mut stream, "404 Not Found", "not found");
        return;
    }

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

    if !constant_time_eq(token.as_bytes(), expected_token.as_bytes()) {
        write_http_response(&mut stream, "401 Unauthorized", "unauthorized");
        return;
    }
    if !is_valid_session_id(&session_id) {
        write_http_response(&mut stream, "400 Bad Request", "invalid session id");
        return;
    }
    let Some(callback_url) = is_valid_loopback_callback(&callback_raw) else {
        write_http_response(&mut stream, "400 Bad Request", "invalid callback url");
        return;
    };

    match open_google_login_window(
        app.clone(),
        session_id,
        callback_url,
        expected_token.to_string(),
    ) {
        Ok(()) => write_http_response(&mut stream, "200 OK", "ok"),
        Err(err) => write_http_response(&mut stream, "500 Internal Server Error", &err),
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
        for stream in listener.incoming().flatten() {
            handle_bridge_conn(stream, &app, &token_bg);
        }
    });

    Ok((bridge_url, bridge_token))
}

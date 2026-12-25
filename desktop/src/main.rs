#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod google_login;
mod packaged_core;

use packaged_core::{start_or_resolve_core, CoreHandle, CoreStartupError};
use std::path::PathBuf;
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use url::Url;

fn js_safe_json_string(s: &str) -> String {
    google_login::json_escape_string(s)
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
        .replace("</", "<\\/")
}

fn build_error_init_script(err: &CoreStartupError) -> String {
    let message_js = js_safe_json_string(&err.message);
    let log_path_js = match err.log_path {
        Some(ref p) => js_safe_json_string(&p.display().to_string()),
        None => "null".to_string(),
    };
    let log_tail_js = match err.log_tail {
        Some(ref t) if !t.trim().is_empty() => js_safe_json_string(t),
        _ => "null".to_string(),
    };

    format!(
        r#"(function () {{
  var payload = {{
    message: {message_js},
    logPath: {log_path_js},
    logTail: {log_tail_js}
  }};
  window.__ONEMUSIC_STARTUP_ERROR__ = payload;

  function render() {{
    var loading = document.getElementById('loading-view');
    var errorView = document.getElementById('error-view');
    var msgEl = document.getElementById('error-message');
    var logPathSec = document.getElementById('log-path-section');
    var logPathEl = document.getElementById('log-path');
    var logTailSec = document.getElementById('log-tail-section');
    var logTailEl = document.getElementById('log-tail');
    var copyBtn = document.getElementById('copy-btn');
    var copyStatus = document.getElementById('copy-status');

    if (loading) loading.classList.add('hidden');
    if (errorView) errorView.classList.add('visible');
    if (msgEl) msgEl.textContent = payload.message || 'Unknown startup error';

    if (payload.logPath && logPathSec && logPathEl) {{
      logPathSec.classList.remove('hidden');
      logPathEl.textContent = payload.logPath;
    }}
    if (payload.logTail && logTailSec && logTailEl) {{
      logTailSec.classList.remove('hidden');
      logTailEl.textContent = payload.logTail;
    }}

    if (copyBtn) {{
      copyBtn.addEventListener('click', function () {{
        var lines = ['1Music Startup Diagnostics', 'Error: ' + (payload.message || '')];
        if (payload.logPath) lines.push('Log file: ' + payload.logPath);
        if (payload.logTail) lines.push('Recent core.log:\n' + payload.logTail);
        var text = lines.join('\n\n');

        function setDone(ok) {{
          if (copyStatus) {{
            copyStatus.textContent = ok ? '已复制 / Copied' : '复制失败 / Copy failed';
          }}
        }}

        if (navigator.clipboard && navigator.clipboard.writeText) {{
          navigator.clipboard.writeText(text).then(
            function () {{ setDone(true); }},
            function () {{ setDone(false); }}
          );
        }} else {{
          try {{
            var ta = document.createElement('textarea');
            ta.value = text;
            ta.style.position = 'fixed';
            ta.style.opacity = '0';
            document.body.appendChild(ta);
            ta.select();
            var copied = document.execCommand('copy');
            document.body.removeChild(ta);
            setDone(copied);
          }} catch (_) {{
            setDone(false);
          }}
        }}
      }});
    }}
  }}

  if (document.readyState === 'loading') {{
    document.addEventListener('DOMContentLoaded', render, {{ once: true }});
  }} else {{
    render();
  }}
}})();"#
    )
}

fn open_startup_error_window(app: &tauri::App, err: &CoreStartupError) -> tauri::Result<()> {
    let init_script = build_error_init_script(err);
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App(PathBuf::from("index.html")))
        .title("1Music — Startup Error")
        .inner_size(780.0, 620.0)
        .min_inner_size(560.0, 460.0)
        .center()
        .resizable(true)
        .initialization_script(&init_script)
        .on_navigation(|nav_url| {
            matches!(nav_url.scheme(), "tauri" | "about" | "data")
                || matches!(nav_url.host_str(), Some("tauri.localhost"))
        })
        .build()?;
    Ok(())
}

fn open_main_window(app: &tauri::App, base_url: &str) -> Result<(), CoreStartupError> {
    let parsed_url = Url::parse(base_url).map_err(|e| {
        CoreStartupError::simple(format!("Invalid 1music-core URL ({base_url}): {e}"))
    })?;
    let allowed_origin = parsed_url.origin();

    #[allow(unused_mut)]
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed_url))
        .title("1Music")
        .inner_size(1240.0, 860.0)
        .min_inner_size(860.0, 600.0)
        .resizable(true)
        .on_navigation(move |nav_url| nav_url.origin() == allowed_origin);

    #[cfg(target_os = "macos")]
    {
        builder = builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }

    builder
        .build()
        .map_err(|e| CoreStartupError::simple(format!("Failed to create main window: {e}")))?;

    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle();
            let bridge = google_login::start_bridge(handle.clone()).ok();
            let bridge_ref = bridge
                .as_ref()
                .map(|(url, token)| (url.as_str(), token.as_str()));

            match start_or_resolve_core(handle, bridge_ref) {
                Ok((base_url, core_handle)) => {
                    app.manage(core_handle);
                    if let Err(err) = open_main_window(app, &base_url) {
                        eprintln!("1Music window creation failed: {err}");
                        if let Err(win_err) = open_startup_error_window(app, &err) {
                            eprintln!("Failed to open 1Music startup error window: {win_err}");
                        }
                    }
                }
                Err(startup_err) => {
                    eprintln!("1Music startup failed: {startup_err}");
                    if let Err(win_err) = open_startup_error_window(app, &startup_err) {
                        eprintln!("Failed to open 1Music startup error window: {win_err}");
                    }
                }
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to build 1Music Tauri application");

    app.run(|app_handle, event| {
        if matches!(event, RunEvent::Exit | RunEvent::ExitRequested { .. }) {
            google_login::close_active_login_window(app_handle);
            if let Some(core) = app_handle.try_state::<CoreHandle>() {
                core.shutdown();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_init_script_safely_escapes_diagnostics() {
        let err = CoreStartupError::with_log(
            "core exited </script>\u{2028}boom",
            Some(PathBuf::from(
                "/Users/test/Library/Application Support/1Music/core.log",
            )),
            Some("line 1\nline \"2\"".to_string()),
        );
        let script = build_error_init_script(&err);
        assert!(!script.contains("</script>"));
        assert!(script.contains("<\\/script>"));
        assert!(script.contains("\\u2028"));
        assert!(script.contains("core.log"));
        assert!(script.contains("line \\\"2\\\""));
    }
}

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod google_login;
mod packaged_core;

use packaged_core::{start_or_resolve_core, CoreHandle};
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use url::Url;

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle();
            let bridge = google_login::start_bridge(handle.clone()).ok();
            let bridge_ref = bridge
                .as_ref()
                .map(|(url, token)| (url.as_str(), token.as_str()));

            let (base_url, core_handle) = start_or_resolve_core(handle, bridge_ref)
                .map_err(|e| Box::<dyn std::error::Error>::from(e))?;

            app.manage(core_handle);

            let parsed_url = Url::parse(&base_url)
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;
            let allowed_origin = parsed_url.origin();

            let mut builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed_url))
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
                .map_err(|e| Box::<dyn std::error::Error>::from(e.to_string()))?;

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

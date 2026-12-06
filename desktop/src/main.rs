#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod packaged_core;

use packaged_core::{start_or_resolve_core, CoreHandle};
use tauri::{Manager, RunEvent, WebviewUrl, WebviewWindowBuilder};
use url::Url;

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle();
            let (base_url, core_handle) =
                start_or_resolve_core(handle).map_err(|e| Box::<dyn std::error::Error>::from(e))?;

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
            if let Some(core) = app_handle.try_state::<CoreHandle>() {
                core.shutdown();
            }
        }
    });
}

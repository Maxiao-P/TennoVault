#[cfg(desktop)]
use tauri::webview::NewWindowResponse;
use tauri::window::Color;
use tauri::{Manager, Theme, Url, WebviewUrl, WebviewWindowBuilder};

#[cfg(all(desktop, target_os = "windows"))]
mod updater;
#[cfg(all(desktop, target_os = "windows"))]
mod wfm_ocr;
#[cfg(all(desktop, target_os = "windows"))]
mod worldstate;

/// Strict local origin check: only allow Tauri's embedded frontend origin and safe local schemes.
fn is_local_app_url(url: &Url) -> bool {
    match url.scheme() {
        "tauri" | "about" | "blob" | "data" => true,
        "http" | "https" => matches!(url.host_str(), Some("tauri.localhost")),
        _ => false,
    }
}

/// Safely open http/https external links in the OS default browser.
fn open_in_system_browser(url: &Url) {
    if matches!(url.scheme(), "http" | "https") {
        let _ = tauri_plugin_opener::open_url(url.as_str(), None::<&str>);
    }
}

/// Saves UTF-8 text (JSON backup / export) to the platform Download directory.
/// On Android this resolves to app-specific external Download (no runtime permission required).
#[tauri::command]
fn save_text_download(
    app: tauri::AppHandle,
    name: String,
    content: String,
) -> Result<String, String> {
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe_name: String = name
        .chars()
        .filter(|c| {
            c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '(' | ')') || !c.is_ascii()
        })
        .collect();
    let safe_name = if safe_name.is_empty() || safe_name == ".." {
        "TennoVault_export.json".to_string()
    } else {
        safe_name
    };
    let path = dir.join(safe_name);
    std::fs::write(&path, content.as_bytes()).map_err(|e| e.to_string())?;
    Ok(path.to_string_lossy().to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(all(desktop, target_os = "windows"))]
    if updater::maybe_handle_update_cli() {
        return;
    }
    let app = tauri::Builder::default().plugin(tauri_plugin_opener::init());
    #[cfg(all(desktop, target_os = "windows"))]
    let app = app
        .manage(wfm_ocr::PendingOcrState::default())
        .manage(worldstate::WorldStateCache::default())
        .invoke_handler(tauri::generate_handler![
            save_text_download,
            wfm_ocr::wfm_fetch_top_orders,
            wfm_ocr::wfm_fetch_market_orders,
            wfm_ocr::wfm_fetch_item_detail,
            wfm_ocr::wfm_fetch_items,
            wfm_ocr::ocr_image_base64,
            wfm_ocr::read_clipboard_image_base64,
            wfm_ocr::ocr_clipboard_image,
            wfm_ocr::ocr_capture_screen,
            wfm_ocr::set_window_pinned,
            worldstate::worldstate_fetch,
            updater::app_check_update,
            updater::app_install_update
        ]);
    #[cfg(not(all(desktop, target_os = "windows")))]
    let app = app.invoke_handler(tauri::generate_handler![save_text_download]);
    app.setup(|app| {
        let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
            .title("TENNO VAULT // U45 TAU")
            .on_navigation(|url| {
                if is_local_app_url(url) {
                    true
                } else {
                    open_in_system_browser(url);
                    false
                }
            });

        #[cfg(desktop)]
        let builder = builder
            .inner_size(1480.0, 900.0)
            .maximized(true)
            .min_inner_size(1180.0, 720.0)
            .center()
            .theme(Some(Theme::Light))
            // Match light dawn splash (#f7faf9) for seamless cold start
            .background_color(Color(0xf7, 0xfa, 0xf9, 0xff))
            .disable_drag_drop_handler()
            .zoom_hotkeys_enabled(true)
            .on_new_window(|url, _features| {
                if !is_local_app_url(&url) {
                    open_in_system_browser(&url);
                }
                NewWindowResponse::Deny
            });

        builder.build()?;
        #[cfg(all(desktop, target_os = "windows"))]
        wfm_ocr::start_hotkeys(app.handle().clone());
        Ok(())
    })
    .run(tauri::generate_context!())
    .expect("error while running Tenno Build Vault");
}

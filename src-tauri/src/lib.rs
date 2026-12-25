#[cfg(desktop)]
use tauri::webview::NewWindowResponse;
use tauri::window::Color;
use tauri::{Manager, Theme, Url, WebviewUrl, WebviewWindowBuilder};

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
fn save_text_download(app: tauri::AppHandle, name: String, content: String) -> Result<String, String> {
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let safe_name: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '(' | ')') || !c.is_ascii())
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
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![save_text_download])
        .setup(|app| {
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
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Tenno Build Vault");
}

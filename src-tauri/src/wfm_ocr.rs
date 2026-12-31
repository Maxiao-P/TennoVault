use base64::prelude::*;
use serde_json::{json, Value};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::Manager;

type Reply = Result<Value, String>;

static CLIENT: LazyLock<Result<reqwest::Client, String>> = LazyLock::new(|| {
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("TennoVault/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12));
    // Some Windows proxy launchers only export HTTP_PROXY for both protocols.
    if std::env::var_os("HTTPS_PROXY").is_none() && std::env::var_os("ALL_PROXY").is_none() {
        if let Ok(proxy) = std::env::var("HTTP_PROXY") {
            let proxy = reqwest::Proxy::https(proxy)
                .map_err(|e| e.to_string())?
                .no_proxy(reqwest::NoProxy::from_env());
            builder = builder.proxy(proxy);
        }
    }
    builder.build().map_err(|e| e.to_string())
});

async fn fetch(path: &str) -> Reply {
    let res = CLIENT
        .as_ref()
        .map_err(Clone::clone)?
        .get(format!("https://api.warframe.market/v2/{path}"))
        .header("Accept", "application/json")
        .header("Language", "zh-hans")
        .header("Platform", "pc")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(format!("WFM HTTP {}", res.status()));
    }
    res.json().await.map_err(|e| e.to_string())
}

fn valid_slug(s: &str) -> bool {
    (1..=120).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn orders(response: &Value) -> Reply {
    let side = |name: &str| -> Result<Vec<Value>, String> {
        let rows = response["data"][name]
            .as_array()
            .ok_or_else(|| format!("Invalid WFM {name}"))?;
        let mut list: Vec<_> = rows
            .iter()
            .filter(|r| r["visible"] != false)
            .filter_map(|r| {
                let price = u32::try_from(r["platinum"].as_u64()?).ok()?;
                let qty = u32::try_from(r["quantity"].as_u64()?).ok()?;
                let user = &r["user"];
                let lot = u32::try_from(r["perTrade"].as_u64().unwrap_or(1)).ok()?;
                if !matches!(user["status"].as_str(), Some("online" | "ingame"))
                    || price == 0
                    || lot == 0
                    || qty < lot
                {
                    return None;
                }
                let row = json!({
                    "platinum": price,
                    "quantity": qty,
                    "rank": r["rank"],
                    "perTrade": lot,
                    "amberStars": r["amberStars"],
                    "cyanStars": r["cyanStars"],
                    "locale": user["locale"].as_str().unwrap_or_default(),
                    "reputation": user["reputation"].as_i64().unwrap_or_default(),
                    "user": user["ingameName"].as_str().unwrap_or_default(),
                    "status": user["status"].as_str().unwrap_or("offline")
                });
                Some((price, lot, row))
            })
            .collect();
        // Rank by unit price before truncating, keeping the original lot for whispers.
        list.sort_by(|a, b| {
            let cmp = (u64::from(a.0) * u64::from(b.1)).cmp(&(u64::from(b.0) * u64::from(a.1)));
            if name == "sell" {
                cmp
            } else {
                cmp.reverse()
            }
        });
        Ok(list.into_iter().take(5).map(|(_, _, row)| row).collect())
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;
    Ok(json!({"sell":side("sell")?,"buy":side("buy")?,"fetchedAt":now}))
}

#[test]
fn top_orders_rank_executable_lots_before_truncation() {
    let mut rows: Vec<_> = (2..=6)
        .map(|p| json!({"platinum":p,"quantity":1,"user":{"status":"online"}}))
        .collect();
    rows.push(json!({"platinum":10,"quantity":10,"perTrade":10,"user":{"status":"ingame"}}));
    rows.push(json!({"platinum":1,"quantity":1,"perTrade":2,"user":{"status":"online"}}));
    rows.push(json!({"platinum":99,"quantity":1,"user":{"status":"offline"}}));
    let book = orders(&json!({"data":{"sell":rows,"buy":rows}})).unwrap();
    assert_eq!(book["sell"][0]["platinum"], 10);
    assert_eq!(book["buy"][0]["platinum"], 6);
    assert_eq!(book["sell"].as_array().unwrap().len(), 5);
}

#[tauri::command]
pub async fn wfm_fetch_top_orders(slug: String) -> Reply {
    if !valid_slug(&slug) {
        return Err("Invalid WFM slug".into());
    }
    orders(&fetch(&format!("orders/item/{slug}/top")).await?)
}

fn item(row: &Value) -> Option<Value> {
    let slug = row["slug"].as_str()?;
    let name = |locale: &str| {
        row["i18n"][locale]["name"]
            .as_str()
            .filter(|s| !s.is_empty())
    };
    let en = name("en").unwrap_or(slug);
    let zh = name("zh-hans").unwrap_or(en);
    let has = |tag: &str| {
        row["tags"]
            .as_array()
            .is_some_and(|tags| tags.iter().any(|t| t == tag))
    };
    let cat = if has("mod") {
        "M"
    } else if has("arcane_enhancement") || has("arcane") {
        "A"
    } else if has("relic") {
        "R"
    } else if has("prime") || slug.contains("_prime_") {
        if has("set") || slug.ends_with("_set") {
            "PS"
        } else {
            "P"
        }
    } else if has("ayatan_sculpture") {
        "S"
    } else {
        "O"
    };
    Some(json!([
        slug,
        zh,
        en,
        row["ducats"].as_u64().unwrap_or(0),
        cat
    ]))
}

#[tauri::command]
pub async fn wfm_fetch_items() -> Reply {
    let response = fetch("items").await?;
    let rows = response["data"].as_array().ok_or("Invalid WFM items")?;
    Ok(Value::Array(rows.iter().filter_map(item).collect()))
}

#[derive(serde::Deserialize, serde::Serialize)]
struct Page {
    width: u32,
    height: u32,
    lines: Vec<Line>,
}
#[derive(serde::Deserialize, serde::Serialize)]
struct Line {
    text: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

fn parse_page(bytes: &[u8]) -> Reply {
    let page: Page =
        serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes))
            .map_err(|e| format!("OCR JSON: {e}"))?;
    if page.width == 0 || page.height == 0 || page.lines.iter().any(|l| l.w < 0. || l.h < 0.) {
        return Err("Invalid OCR dimensions".into());
    }
    serde_json::to_value(page).map_err(|e| e.to_string())
}

const CREATE_NO_WINDOW: u32 = 0x08000000;

fn powershell(script: &str) -> Result<Command, String> {
    let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let mut cmd = Command::new(exe);
    cmd.creation_flags(CREATE_NO_WINDOW)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-EncodedCommand",
        ])
        .arg(
            BASE64_STANDARD.encode(
                script
                    .encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
            ),
        );
    Ok(cmd)
}

fn image_script(script: &str, path: &Path) -> Result<Vec<u8>, String> {
    let out = powershell(script)?
        .env("TV87_IMAGE", path)
        .output()
        .map_err(|e| e.to_string())?;
    script_output(out)
}

fn script_output(out: std::process::Output) -> Result<Vec<u8>, String> {
    if !out.status.success() {
        return Err(format!(
            "OCR PowerShell: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(out.stdout)
}

fn recognize(path: &Path, bytes: &[u8]) -> Reply {
    rapidocr::run_ocr(path, bytes).or_else(|_| parse_page(&image_script(script::WINRT, path)?))
}

fn temp_png() -> Result<tempfile::TempPath, String> {
    tempfile::Builder::new()
        .prefix("tv87-")
        .suffix(".png")
        .tempfile()
        .map(|file| file.into_temp_path())
        .map_err(|e| e.to_string())
}

fn check_clipboard_output(stdout: &[u8]) -> Result<(), String> {
    match String::from_utf8_lossy(stdout).trim() {
        "OK" => Ok(()),
        "NO_CLIPBOARD_IMAGE" => Err("剪贴板里没有图片，请先截图后再按 Ctrl+V 或点击粘贴".into()),
        _ => Err("剪贴板图片读取结果异常".into()),
    }
}

fn read_clipboard_png_bytes() -> Result<(tempfile::TempPath, Vec<u8>), String> {
    let path = temp_png()?;
    check_clipboard_output(&image_script(script::CLIPBOARD_IMAGE, &path)?)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    Ok((path, bytes))
}

#[tauri::command]
pub async fn read_clipboard_image_base64() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let (_path, bytes) = read_clipboard_png_bytes()?;
        Ok(format!(
            "data:image/png;base64,{}",
            BASE64_STANDARD.encode(&bytes)
        ))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ocr_clipboard_image() -> Reply {
    tauri::async_runtime::spawn_blocking(|| {
        let (path, bytes) = read_clipboard_png_bytes()?;
        let mut reply = recognize(&path, &bytes)?;
        if let Some(obj) = reply.as_object_mut() {
            obj.insert(
                "imageBase64".into(),
                Value::String(format!(
                    "data:image/png;base64,{}",
                    BASE64_STANDARD.encode(&bytes)
                )),
            );
        }
        Ok(reply)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn capture_screen() -> Reply {
    let path = temp_png()?;
    image_script(script::CAPTURE, &path)?;
    let bytes = std::fs::read(&path).map_err(|e| e.to_string())?;
    recognize(&path, &bytes)
}

fn image_data(input: &str) -> Result<Vec<u8>, String> {
    const MAX: usize = 20 * 1024 * 1024;
    let data = match input.split_once(',') {
        Some((prefix, data))
            if prefix.starts_with("data:image/")
                && prefix.ends_with(";base64")
                && prefix.len() <= 128 =>
        {
            data
        }
        _ => input,
    };
    if data.is_empty() || data.len() > MAX.div_ceil(3) * 4 {
        return Err("Invalid image size".into());
    }
    let bytes = BASE64_STANDARD.decode(data).map_err(|e| e.to_string())?;
    if bytes.len() > MAX {
        return Err("Image exceeds 20 MiB".into());
    }
    Ok(bytes)
}

fn image_suffix(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xff, 0xd8, ..] => ".jpg",
        [b'B', b'M', ..] => ".bmp",
        _ => ".png",
    }
}

#[tauri::command]
pub async fn ocr_image_base64(base64_png: String) -> Reply {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = image_data(&base64_png)?;
        let mut file = tempfile::Builder::new()
            .prefix("tv87-")
            .suffix(image_suffix(&bytes))
            .tempfile_in(std::env::temp_dir())
            .map_err(|e| e.to_string())?;
        file.write_all(&bytes).map_err(|e| e.to_string())?;
        let path = file.into_temp_path();
        recognize(&path, &bytes)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Default)]
pub struct PendingOcrState(Mutex<Option<(Instant, Reply)>>);

impl PendingOcrState {
    fn take(&self) -> Option<Reply> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(8))
            .map(|(_, result)| result)
    }
}

#[tauri::command]
pub async fn ocr_capture_screen(state: tauri::State<'_, PendingOcrState>) -> Reply {
    if let Some(result) = state.take() {
        return result;
    }
    tauri::async_runtime::spawn_blocking(capture_screen)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn set_window_pinned(window: tauri::WebviewWindow, pinned: bool) -> Result<bool, String> {
    window
        .set_always_on_top(pinned)
        .map_err(|e| e.to_string())?;
    Ok(pinned)
}

mod hotkeys;
pub use hotkeys::start_hotkeys;
mod market;
pub use market::*;
mod rapidocr;
mod script;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod clipboard_tests {
    use super::*;
    use std::os::windows::process::ExitStatusExt;
    use std::process::{ExitStatus, Output};

    #[test]
    fn empty_clipboard_returns_paste_hint() {
        assert_eq!(
            check_clipboard_output(b" NO_CLIPBOARD_IMAGE\r\n").unwrap_err(),
            "剪贴板里没有图片，请先截图后再按 Ctrl+V 或点击粘贴"
        );
    }

    #[test]
    fn clipboard_requires_ok() {
        assert_eq!(check_clipboard_output(b"OK\r\n"), Ok(()));
        assert!(check_clipboard_output(b"").is_err());
        assert!(check_clipboard_output(b"unexpected OK").is_err());
    }

    #[test]
    fn failed_script_reports_stderr_before_parsing_stdout() {
        let out = Output {
            status: ExitStatus::from_raw(1),
            stdout: b"NO_CLIPBOARD_IMAGE".to_vec(),
            stderr: b"Access denied\r\n".to_vec(),
        };
        assert_eq!(
            script_output(out).unwrap_err(),
            "OCR PowerShell: Access denied"
        );
    }
}

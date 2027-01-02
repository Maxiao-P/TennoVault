//! Portable Windows updater. Only install assets from the current public release.
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::{
    cmp::Ordering,
    env, fs,
    io::{Read, Write},
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::Emitter;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/Maxiao-P/TennoVault/releases/latest";
const MIN_BYTES: u64 = 5 * 1024 * 1024;
static INSTALLING: AtomicBool = AtomicBool::new(false);

const DOWNLOAD: &str = "https://github.com/Maxiao-P/TennoVault/releases/download/v";
const MIRRORS: [&str; 3] = [
    "https://hk.gh-proxy.com/",
    "https://gh-proxy.org/",
    "https://gh-proxy.com/",
];

fn official(url: &str) -> bool {
    if url == LATEST {
        return true;
    }
    let Some((version, name)) = url.strip_prefix(DOWNLOAD).and_then(|v| v.split_once('/')) else {
        return false;
    };
    version.split('.').count() == 3
        && version.split('.').all(|v| {
            !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) && v.parse::<u32>().is_ok()
        })
        && (name == "SHA256SUMS.txt" || name == format!("TennoVault-V{version}.exe"))
}
fn sources(url: &str) -> Vec<String> {
    if !official(url) {
        return vec![];
    }
    std::iter::once(url.to_owned())
        .chain(
            MIRRORS
                .iter()
                .take(if url.ends_with(".exe") { 2 } else { 3 })
                .map(|m| format!("{m}{url}")),
        )
        .collect()
}
fn is_allowed_update_url(url: &str) -> bool {
    official(url)
        || MIRRORS
            .iter()
            .any(|m| url.strip_prefix(m).is_some_and(official))
}
fn redirect_allowed(url: &Url) -> bool {
    is_allowed_update_url(url.as_str())
        || (url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && matches!(
                url.host_str(),
                Some(
                    "objects.githubusercontent.com"
                        | "release-assets.githubusercontent.com"
                        | "github-releases.githubusercontent.com"
                )
            ))
}

fn client() -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(format!("TennoVault/{CURRENT}"))
        .connect_timeout(Duration::from_secs(5))
        .read_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 6 || !redirect_allowed(attempt.url()) {
                attempt.error("更新地址不可信或重定向超过 6 次")
            } else {
                attempt.follow()
            }
        }));
    if env::var_os("HTTPS_PROXY").is_none() && env::var_os("ALL_PROXY").is_none() {
        if let Ok(proxy) = env::var("HTTP_PROXY") {
            builder = builder.proxy(
                reqwest::Proxy::https(proxy)
                    .map_err(|_| "HTTP_PROXY 代理配置无效")?
                    .no_proxy(reqwest::NoProxy::from_env()),
            );
        }
    }
    builder
        .build()
        .map_err(|e| format!("无法创建更新客户端：{e}"))
}

fn network_error(e: reqwest::Error) -> String {
    format!("更新请求失败：{}", e.without_url())
}

async fn fetch(client: &Client, url: &str, seconds: u64) -> Result<reqwest::Response, String> {
    if !is_allowed_update_url(url) {
        return Err("更新地址不在白名单内".into());
    }
    let response = client
        .get(url)
        .timeout(Duration::from_secs(seconds))
        .send()
        .await
        .map_err(network_error)?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(format!("获取更新失败，HTTP {}", response.status()));
    }
    Ok(response)
}

// FIPS 180-4 sections 4.2.2, 5.3.3 and 6.2.
struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    bytes: u64,
}

impl Sha256 {
    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            buffer: [0; 64],
            bytes: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        let used = self.bytes as usize % 64;
        self.bytes = self.bytes.wrapping_add(data.len() as u64);
        if used != 0 {
            let take = data.len().min(64 - used);
            self.buffer[used..used + take].copy_from_slice(&data[..take]);
            if used + take < 64 {
                return;
            }
            Self::compress(&mut self.state, &self.buffer);
            data = &data[take..];
        }
        let mut blocks = data.chunks_exact(64);
        for block in &mut blocks {
            Self::compress(&mut self.state, block);
        }
        let tail = blocks.remainder();
        self.buffer[..tail.len()].copy_from_slice(tail);
    }

    fn finalize_hex(mut self) -> String {
        let bits = self.bytes.wrapping_mul(8);
        let mut padding = [0; 64];
        padding[0] = 0x80;
        self.update(&padding[..64 - ((self.bytes as usize + 8) % 64)]);
        self.update(&bits.to_be_bytes());
        self.state.iter().map(|v| format!("{v:08x}")).collect()
    }

    fn compress(state: &mut [u32; 8], block: &[u8]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
            0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
            0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
            0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
            0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
            0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
            0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
            0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
            0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for (word, bytes) in w.iter_mut().zip(block.chunks_exact(4)) {
            *word = u32::from_be_bytes(bytes.try_into().unwrap());
        }
        for i in 16..64 {
            let x = w[i - 15];
            let y = w[i - 2];
            let s0 = x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
            let s1 = y.rotate_right(17) ^ y.rotate_right(19) ^ (y >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add((e & f) ^ (!e & g))
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let t2 = s0.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            [a, b, c, d, e, f, g, h] = [t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g];
        }
        for (slot, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *slot = slot.wrapping_add(v);
        }
    }
}

fn parse_sha256_sums(content: &str, asset_name: &str) -> Option<String> {
    let mut found = None;
    for line in content.trim_start_matches('\u{feff}').lines() {
        let Some((hash, name)) = line.trim().split_once(char::is_whitespace) else {
            continue;
        };
        let name = name.trim_start().trim_start_matches('*');
        if name
            .strip_prefix("./")
            .unwrap_or(name)
            .eq_ignore_ascii_case(asset_name)
        {
            if found.is_some() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            found = Some(hash.to_ascii_lowercase());
        }
    }
    found
}

fn version_parts(s: &str) -> Option<([u64; 3], Option<&str>)> {
    let s = s.trim().trim_start_matches(['v', 'V']).split('+').next()?;
    let (core, pre) = s.split_once('-').map_or((s, None), |(c, p)| (c, Some(p)));
    let mut numbers = [0; 3];
    for (i, part) in core.split('.').enumerate() {
        *numbers.get_mut(i)? = part.parse().ok()?;
    }
    if let Some(p) = pre {
        if p.split('.')
            .any(|id| id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'))
        {
            return None;
        }
    }
    Some((numbers, pre))
}

fn compare_semver(a: &str, b: &str) -> Ordering {
    let (Some((a, ap)), Some((b, bp))) = (version_parts(a), version_parts(b)) else {
        return Ordering::Equal;
    };
    a.cmp(&b).then_with(|| match (ap, bp) {
        (None, None) => Ordering::Equal,
        (None, _) => Ordering::Greater,
        (_, None) => Ordering::Less,
        (Some(x), Some(y)) => {
            let id = |s: &str| {
                if s.bytes().all(|b| b.is_ascii_digit()) {
                    (false, s.len())
                } else {
                    (true, 0)
                }
            };
            x.split('.')
                .map(|s| (id(s), s))
                .cmp(y.split('.').map(|s| (id(s), s)))
        }
    })
}

fn pick_release_assets(release: &Value) -> (Option<&Value>, Option<&Value>) {
    let Some(assets) = release["assets"].as_array() else {
        return (None, None);
    };
    let exe = assets.iter().find(|a| {
        let name = a["name"].as_str().unwrap_or_default().to_ascii_lowercase();
        name.contains("tennovault")
            && name.ends_with(".exe")
            && !name.contains("setup")
            && !name.contains("installer")
    });
    let sums = assets.iter().find(|a| {
        a["name"]
            .as_str()
            .is_some_and(|n| n.eq_ignore_ascii_case("SHA256SUMS.txt"))
    });
    (exe, sums)
}

fn asset_url(asset: &Value) -> Result<&str, String> {
    asset["browser_download_url"]
        .as_str()
        .filter(|s| is_allowed_update_url(s))
        .ok_or_else(|| "发布附件地址无效或不在白名单内".into())
}

fn parse_release(release: Value) -> Result<Value, String> {
    let tag = release["tag_name"]
        .as_str()
        .filter(|s| version_parts(s).is_some())
        .ok_or("无法识别发布版本号")?;
    let version = tag.trim().trim_start_matches(['v', 'V']);
    let (exe, sums) = pick_release_assets(&release);
    let expected_name = format!("TennoVault-V{version}.exe");
    let base = format!("{DOWNLOAD}{version}/");
    if release["draft"] == true
        || release["prerelease"] == true
        || tag != format!("v{version}")
        || exe.is_none_or(|x| {
            x["name"] != expected_name
                || x["browser_download_url"] != format!("{base}{expected_name}")
                || x["size"].as_u64().is_none_or(|v| v < MIN_BYTES)
        })
        || sums.is_none_or(|x| x["browser_download_url"] != format!("{base}SHA256SUMS.txt"))
        || !official(&format!("{base}{expected_name}"))
    {
        return Err("正式发布附件不完整".into());
    }
    Ok(json!({
        "currentVersion":CURRENT, "latestVersion":version, "tag":tag,
        "hasUpdate":compare_semver(version,CURRENT)==Ordering::Greater,
        "title":release["name"].as_str().unwrap_or(tag),
        "notes":release["body"].as_str().unwrap_or_default(),
        "publishedAt":release["published_at"], "releaseUrl":format!("https://github.com/Maxiao-P/TennoVault/releases/tag/{tag}"),
        "assetName":exe.map(|a|&a["name"]), "assetUrl":exe.map(asset_url).transpose()?,
        "assetSize":exe.and_then(|a|a["size"].as_u64()), "sha256Url":sums.map(asset_url).transpose()?,
        "digest":exe.and_then(|a|a["digest"].as_str())
    }))
}

fn digest(info: &Value) -> Option<&str> {
    info["digest"]
        .as_str()?
        .strip_prefix("sha256:")
        .filter(|d| d.len() == 64 && d.bytes().all(|c| c.is_ascii_hexdigit()))
}
// The two .com routes represent a single trust domain.
fn corroborated(a: &Value, b: &Value) -> bool {
    digest(a).is_some()
        && digest(a) == digest(b)
        && a["assetUrl"] == b["assetUrl"]
        && a["assetSize"] == b["assetSize"]
}
// Group mirrors by domain, never count two routes to one operator as two votes.
#[derive(Default)]
struct ReleaseCandidates {
    org: Option<Value>,
    com: Vec<Value>,
}
impl ReleaseCandidates {
    fn consider(&mut self, source: &str, info: Value) -> Option<Value> {
        if source == LATEST {
            return Some(info);
        }
        if digest(&info).is_none() || !is_allowed_update_url(source) || !source.ends_with(LATEST) {
            return None;
        }
        if source.starts_with("https://gh-proxy.org/") {
            if self.com.iter().any(|other| corroborated(other, &info)) {
                return Some(info);
            }
            self.org = Some(info);
        } else {
            if self
                .org
                .as_ref()
                .is_some_and(|other| corroborated(other, &info))
            {
                return Some(info);
            }
            self.com.push(info);
        }
        None
    }
}
async fn latest(client: &Client) -> Result<Value, String> {
    let mut seen = ReleaseCandidates::default();
    for url in sources(LATEST) {
        let Ok(response) = fetch(client, &url, 6).await else {
            continue;
        };
        let Ok(data) = response.json::<Value>().await else {
            continue;
        };
        let Ok(info) = parse_release(data) else {
            continue;
        };
        if let Some(mut value) = seen.consider(&url, info) {
            value["checkSource"] = Value::from(if url == LATEST { "github" } else { "mirrors" });
            return Ok(value);
        }
    }
    Err("无法从 GitHub 或两个不同域名的镜像确认发布版本与摘要".into())
}
fn verified(expected: &str, actual: &str) -> bool {
    expected.len() == 64
        && expected.bytes().all(|v| v.is_ascii_hexdigit())
        && expected.eq_ignore_ascii_case(actual)
}
async fn checksum(client: &Client, info: &Value, name: &str) -> Result<String, String> {
    let url = info["sha256Url"].as_str().ok_or("缺少校验清单")?;
    for (index, src) in sources(url).iter().enumerate() {
        let Ok(response) = fetch(client, src, 8).await else {
            continue;
        };
        let Ok(text) = response.text().await else {
            continue;
        };
        let Some(hash) = parse_sha256_sums(&text, name) else {
            continue;
        };
        if digest(info).map_or(index == 0 && info["digest"].is_null(), |d| {
            verified(d, &hash)
        }) {
            return Ok(hash);
        }
    }
    Err("缺少可信且匹配的 SHA-256 校验清单".into())
}

#[tauri::command]
pub async fn app_check_update() -> Result<Value, String> {
    let mut info = latest(&client()?).await?;
    info.as_object_mut().unwrap().remove("digest");
    Ok(info)
}

struct InstallGuard;
impl InstallGuard {
    fn acquire() -> Result<Self, String> {
        if INSTALLING.swap(true, SeqCst) {
            Err("正在安装更新，请勿重复操作".into())
        } else {
            Ok(Self)
        }
    }
}
impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLING.store(false, SeqCst);
    }
}

// Never truncate an existing file or follow a stale link in a shared directory.
struct PendingFile(PathBuf);
impl PendingFile {
    fn create(path: PathBuf) -> Result<(Self, fs::File), String> {
        let file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&path)
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::AlreadyExists => format!(
                    "更新文件已存在，请确认没有其他更新任务后移除 {} 并重试",
                    path.display()
                ),
                _ => format!(
                    "无法创建更新文件 {}，请检查写入权限或将程序移至可写目录：{e}",
                    path.display()
                ),
            })?;
        Ok((Self(path), file))
    }
}
impl Drop for PendingFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn progress(window: &tauri::Window, stage: &str, downloaded: u64, total: u64, message: &str) {
    let percent = if total == 0 {
        0.0
    } else {
        downloaded as f64 * 100.0 / total as f64
    };
    let _=window.emit("tv-update-progress",json!({ "stage":stage,"downloaded":downloaded,"total":total,"percent":percent,"message":message }));
}

async fn download(
    client: &Client,
    url: &str,
    size: Option<u64>,
    mut file: fs::File,
    window: &tauri::Window,
) -> Result<(u64, String), String> {
    let mut response = fetch(client, url, 180).await?;
    let total = size.or(response.content_length()).unwrap_or(0);
    if size
        .zip(response.content_length())
        .is_some_and(|(a, b)| a != b)
    {
        return Err("更新文件长度与发布信息不符".into());
    }
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut last = 0;
    let mut tick = Instant::now();
    progress(window, "downloading", 0, total, "正在下载更新");
    while let Some(chunk) = response.chunk().await.map_err(network_error)? {
        if bytes < 2 {
            let header = &b"MZ"[bytes as usize..];
            if !header.iter().zip(chunk.iter()).all(|(a, b)| a == b) {
                return Err("更新文件缺少 MZ 文件头".into());
            }
        }
        bytes += chunk.len() as u64;
        if total != 0 && bytes > total {
            return Err("下载大小超过预期".into());
        }
        file.write_all(&chunk)
            .map_err(|e| format!("写入更新文件失败，请检查磁盘空间：{e}"))?;
        hash.update(&chunk);
        if bytes - last >= 128 * 1024 || tick.elapsed() >= Duration::from_millis(120) {
            progress(window, "downloading", bytes, total, "正在下载更新");
            last = bytes;
            tick = Instant::now();
        }
    }
    progress(
        window,
        "verifying",
        bytes,
        if total == 0 { bytes } else { total },
        "正在校验更新文件",
    );
    if bytes < MIN_BYTES || (total != 0 && bytes != total) || size.is_some_and(|s| s != bytes) {
        return Err("更新文件不足 5 MiB 或大小与发布信息不符".into());
    }
    file.sync_all()
        .map_err(|e| format!("保存更新文件失败：{e}"))?;
    Ok((bytes, hash.finalize_hex()))
}

const APPLY_ARG: &str = "--tv-apply-update";
const CLEANUP_ARG: &str = "--tv-cleanup-update";
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const SYNCHRONIZE: u32 = 0x0010_0000;
const WAIT_OBJECT_0: u32 = 0x0000_0000;
const MB_OK: u32 = 0x0000_0000;
const MB_ICONERROR: u32 = 0x0000_0010;

#[link(name = "kernel32")]
extern "system" {
    fn OpenProcess(desired_access: u32, inherit_handle: i32, process_id: u32) -> isize;
    fn WaitForSingleObject(handle: isize, milliseconds: u32) -> u32;
    fn CloseHandle(handle: isize) -> i32;
}

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

fn update_log_path() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir)
        .join("TennoBuildVault")
        .join("update.log")
}

fn log_update(msg: &str) {
    let path = update_log_path();
    if let Some(dir) = path.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "[{ts}] {msg}");
    }
}

fn show_update_error_box(msg: &str) {
    let text: Vec<u16> = std::ffi::OsStr::new(msg)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let title: Vec<u16> = std::ffi::OsStr::new("天诺军械典藏 · 自动更新失败")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("无法读取 {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("读取 {} 失败: {e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize_hex())
}

fn clear_readonly(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        if perms.readonly() {
            perms.set_readonly(false);
            let _ = fs::set_permissions(path, perms);
        }
    }
}

fn is_temp_archive_dir(exe: &Path) -> bool {
    let lower = exe.to_string_lossy().to_ascii_lowercase();
    let in_temp = env::temp_dir()
        .to_str()
        .map(|t| lower.starts_with(&t.to_ascii_lowercase()))
        .unwrap_or(false);
    in_temp
        || lower.contains("\\rar$")
        || lower.contains("\\7zo")
        || lower.contains("\\bandizip")
        || lower.contains("\\temp\\wz")
}

fn is_safe_cleanup_target(current_exe: &Path, candidate: &Path) -> bool {
    let Some(cur_dir) = current_exe.parent() else {
        return false;
    };
    let Some(cand_dir) = candidate.parent() else {
        return false;
    };
    if !cur_dir
        .to_string_lossy()
        .eq_ignore_ascii_case(&cand_dir.to_string_lossy())
    {
        return false;
    }
    let name = candidate
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    name.ends_with(".update.exe") || name.ends_with(".bak")
}

fn wait_pid_exit(pid: u32, timeout_ms: u32) -> bool {
    if pid == 0 {
        return true;
    }
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h == 0 {
            return true; // Process already exited
        }
        let waited = WaitForSingleObject(h, timeout_ms);
        CloseHandle(h);
        waited == WAIT_OBJECT_0
    }
}

fn replace_exe_file(staged: &Path, target: &Path, expected_sha: &str) -> Result<PathBuf, String> {
    if !verified(expected_sha, &sha256_file(staged)?) {
        return Err("待替换更新包 SHA-256 校验不一致".into());
    }
    let mut bak_os = target.as_os_str().to_owned();
    bak_os.push(".bak");
    let bak = PathBuf::from(bak_os);

    clear_readonly(target);
    if bak.exists() {
        clear_readonly(&bak);
        let _ = fs::remove_file(&bak);
    }

    let mut last_err = String::new();
    let mut moved_old = false;
    for _ in 0..40 {
        clear_readonly(target);
        match fs::rename(target, &bak) {
            Ok(()) => {
                moved_old = true;
                break;
            }
            Err(e) => {
                last_err = format!("移出旧程序失败：{e}");
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
    if !moved_old {
        return Err(last_err);
    }

    let mut copied = false;
    for _ in 0..20 {
        match fs::copy(staged, target) {
            Ok(_) => {
                copied = true;
                break;
            }
            Err(e) => {
                last_err = format!("写入新程序失败：{e}");
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
    if !copied {
        let _ = fs::remove_file(target);
        let _ = fs::rename(&bak, target);
        return Err(last_err);
    }

    clear_readonly(target);
    match sha256_file(target) {
        Ok(actual) if verified(expected_sha, &actual) => Ok(bak),
        Ok(_) => {
            let _ = fs::remove_file(target);
            let _ = fs::rename(&bak, target);
            Err("替换后目标程序 SHA-256 校验不一致，已自动回滚".into())
        }
        Err(e) => {
            let _ = fs::remove_file(target);
            let _ = fs::rename(&bak, target);
            Err(format!("校验新程序失败，已自动回滚：{e}"))
        }
    }
}

/// Handles native self-update helper modes before Tauri/WebView2 initializes.
/// Returns `true` if the current process is a short-lived updater helper and should exit immediately.
pub fn maybe_handle_update_cli() -> bool {
    let args: Vec<std::ffi::OsString> = env::args_os().collect();
    if args.len() >= 5 && args[1] == APPLY_ARG {
        let pid: u32 = args[2].to_string_lossy().parse().unwrap_or(0);
        let target = PathBuf::from(&args[3]);
        let expected_sha = args[4].to_string_lossy().to_string();
        let staged = match env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                log_update(&format!("apply failed: current_exe error: {e}"));
                return true;
            }
        };
        log_update(&format!(
            "apply start: pid={pid} staged={} target={}",
            staged.display(),
            target.display()
        ));
        if !wait_pid_exit(pid, 30_000) {
            let err = "等待旧版本退出超时（30秒），请手动关闭所有 TennoVault 窗口后重试";
            log_update(err);
            show_update_error_box(&format!(
                "{err}\n\n日志位置：{}",
                update_log_path().display()
            ));
            return true;
        }
        // Let Windows/WebView2 finish releasing file handles cleanly.
        std::thread::sleep(Duration::from_millis(350));
        match replace_exe_file(&staged, &target, &expected_sha) {
            Ok(bak) => {
                log_update(&format!("apply success -> launching {}", target.display()));
                let mut cmd = Command::new(&target);
                cmd.arg(CLEANUP_ARG).arg(&staged).arg(&bak);
                if let Some(dir) = target.parent() {
                    cmd.current_dir(dir);
                }
                cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
                if let Err(e) = cmd.spawn() {
                    let msg = format!(
                        "新版本已替换成功，但自动重启失败：{e}\n请手动重新打开 {}",
                        target.display()
                    );
                    log_update(&msg);
                    show_update_error_box(&msg);
                }
            }
            Err(err) => {
                log_update(&format!("apply failed: {err}"));
                show_update_error_box(&format!(
                    "自动替换新版本失败：{err}\n\n旧版本已保留。若软件位于微信/QQ 接收目录或系统保护目录，请先复制到普通文件夹（如 D:\\TennoVault\\）再更新。\n\n日志：{}",
                    update_log_path().display()
                ));
                if target.exists() {
                    let mut cmd = Command::new(&target);
                    if let Some(dir) = target.parent() {
                        cmd.current_dir(dir);
                    }
                    cmd.creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
                    let _ = cmd.spawn();
                }
            }
        }
        return true;
    }

    if args.len() >= 4 && args[1] == CLEANUP_ARG {
        if let Ok(cur) = env::current_exe() {
            let paths: Vec<PathBuf> = args[2..]
                .iter()
                .map(PathBuf::from)
                .filter(|p| is_safe_cleanup_target(&cur, p))
                .collect();
            if !paths.is_empty() {
                std::thread::spawn(move || {
                    for _ in 0..24 {
                        let mut remaining = false;
                        for p in &paths {
                            if p.exists() {
                                clear_readonly(p);
                                if fs::remove_file(p).is_err() {
                                    remaining = true;
                                }
                            }
                        }
                        if !remaining {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(250));
                    }
                });
            }
        }
    }
    false
}

fn restart(staged: &Path, exe: &Path, sha: &str) -> Result<(), String> {
    let pid = std::process::id();
    let mut cmd = Command::new(staged);
    cmd.arg(APPLY_ARG)
        .arg(pid.to_string())
        .arg(exe)
        .arg(sha)
        .creation_flags(CREATE_NEW_PROCESS_GROUP | DETACHED_PROCESS);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    cmd.spawn()
        .map_err(|e| format!("无法启动新版本更新程序（可能被杀毒软件拦截）：{e}"))?;
    Ok(())
}

#[tauri::command]
pub async fn app_install_update(
    asset_url: String,
    asset_name: Option<String>,
    sha256_url: Option<String>,
    expected_size: Option<u64>,
    window: tauri::Window,
    app: tauri::AppHandle,
) -> Result<Value, String> {
    let guard = InstallGuard::acquire()?;
    if !is_allowed_update_url(&asset_url)
        || sha256_url
            .as_deref()
            .is_some_and(|s| !is_allowed_update_url(s))
    {
        return Err("更新文件或校验清单地址不在白名单内".into());
    }
    let client = client()?;
    // CDN hosts are shared across repositories. Never trust caller-supplied metadata alone.
    let info = latest(&client).await?;
    let name = info["assetName"]
        .as_str()
        .ok_or("最新版本未提供绿色单文件 EXE")?;
    let size = info["assetSize"].as_u64();
    let sums = info["sha256Url"].as_str();
    if info["hasUpdate"] != true
        || info["assetUrl"] != asset_url
        || asset_name.as_deref().is_some_and(|n| n != name)
        || sha256_url.as_deref().is_some_and(|s| Some(s) != sums)
        || expected_size.zip(size).is_some_and(|(a, b)| a != b)
    {
        return Err("版本或附件信息已变化，请重新检查更新".into());
    }
    let exe = env::current_exe().map_err(|e| format!("无法定位当前程序：{e}"))?;
    if exe.to_str().is_none() {
        return Err("程序路径不是有效的 Unicode".into());
    }
    if is_temp_archive_dir(&exe) {
        return Err(
            "检测到程序正从压缩包或系统临时目录运行，无法原地更新。请先复制到普通文件夹（如 D:\\TennoVault\\）后再打开更新。"
                .into(),
        );
    }
    // Strip ReadOnly (e.g. WeChat/QQ received files) and remove stale leftovers safely.
    clear_readonly(&exe);
    let mut backup = exe.as_os_str().to_owned();
    backup.push(".bak");
    if Path::new(&backup).exists() {
        clear_readonly(Path::new(&backup));
        let _ = fs::remove_file(&backup);
    }
    let mut tmp = exe.as_os_str().to_owned();
    tmp.push(".update.exe");
    let staged_path = PathBuf::from(&tmp);
    if staged_path.exists() {
        clear_readonly(&staged_path);
        let _ = fs::remove_file(&staged_path);
    }
    let expected = checksum(&client, &info, name).await?;
    let mut result = None;
    let mut error = String::from("更新文件 SHA-256 校验失败");
    // Prefer the two measured binary routes when GitHub is slow.
    let mut routes = sources(&asset_url);
    routes.rotate_left(1);
    for source in routes {
        let (pending, file) = PendingFile::create(staged_path.clone())?;
        match download(&client, &source, size.or(expected_size), file, &window).await {
            Ok((bytes, sha)) if verified(&expected, &sha) => {
                result = Some((pending, bytes, sha));
                break;
            }
            Ok(_) => error = "更新文件 SHA-256 校验失败".into(),
            Err(e) => error = e,
        }
    }
    let (pending, bytes, sha) = result.ok_or(error)?;
    progress(&window, "restarting", bytes, bytes, "校验完成，正在重启");
    restart(&staged_path, &exe, &sha)?;
    std::mem::forget(pending);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(350));
        app.exit(0);
        drop(guard);
    });
    Ok(json!({"ok":true,"sha256":sha,"bytes":bytes}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_standard_vectors() {
        for (data, expected) in [
            (
                "",
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            ),
            (
                "abc",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ),
            (
                "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
                "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
            ),
        ] {
            for width in [1, 7, 64] {
                let mut hash = Sha256::new();
                for part in data.as_bytes().chunks(width) {
                    hash.update(part);
                }
                assert_eq!(hash.finalize_hex(), expected);
            }
        }
    }

    #[test]
    fn sha256_million_a() {
        let mut hash = Sha256::new();
        for _ in 0..1000 {
            hash.update(&[b'a'; 1000]);
        }
        assert_eq!(
            hash.finalize_hex(),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn checksum_requires_unique_exact_filename() {
        let hash = "AB".repeat(32);
        let name = "TennoVault 9.exe";
        let text = format!("\u{feff}{hash} *{name}\r\n{hash}  other.exe\n");
        assert_eq!(parse_sha256_sums(&text, name), Some(hash.to_lowercase()));
        assert_eq!(
            parse_sha256_sums(&text, "other.exe"),
            Some(hash.to_lowercase())
        );
        assert_eq!(parse_sha256_sums(&text, "9.exe"), None);
        assert_eq!(parse_sha256_sums(&text.repeat(2), name), None);
        assert_eq!(
            parse_sha256_sums(&format!("{}  {name}", "Z".repeat(64)), name),
            None
        );
    }

    #[test]
    fn version_precedence() {
        use Ordering::*;
        assert_eq!(compare_semver("v9.10.0", "9.9.9"), Greater);
        assert_eq!(compare_semver("9.1+build", "9.1.0"), Equal);
        assert_eq!(compare_semver("9.1.0-rc.10", "9.1.0-rc.2"), Greater);
        assert_eq!(compare_semver("9.1.0-rc.1", "9.1.0"), Less);
        assert!(version_parts("latest").is_none());
    }

    #[test]
    fn update_url_scope() {
        for url in [
            LATEST,
            "https://github.com/Maxiao-P/TennoVault/releases/download/v9.7.0/TennoVault-V9.7.0.exe",
        ] {
            assert!(is_allowed_update_url(url), "{url}");
        }
        for url in [
            "http://github.com/Maxiao-P/TennoVault/x",
            "https://github.com/Maxiao-P/TennoVault-fork/x",
            "https://github.com/Maxiao-P/TennoVault/../x",
            "https://api.github.com/repos/other/TennoVault/x",
            "https://github.com@evil.test/Maxiao-P/TennoVault/x",
            "https://objects.githubusercontent.com.evil.test/x",
            "https://release-assets.githubusercontent.com:8080/x",
            "file:///C:/x",
        ] {
            assert!(!is_allowed_update_url(url), "{url}");
        }
    }

    #[test]
    fn portable_assets_only() {
        let release = json!({"assets":[{"name":"TennoVault-Setup.exe"},{"name":"TennoVault-INSTALLER.EXE"},
            {"name":"Other.exe"},{"name":"TennoVault.exe.zip"},{"name":"TennoVault-v9.EXE"},{"name":"SHA256SUMS.txt"}]});
        let (exe, sums) = pick_release_assets(&release);
        assert_eq!(exe.unwrap()["name"], "TennoVault-v9.EXE");
        assert_eq!(sums.unwrap()["name"], "SHA256SUMS.txt");
        assert_eq!(pick_release_assets(&json!({"assets":[]})), (None, None));
    }

    #[test]
    fn concurrent_install_rejected_until_guard_drops() {
        let guard = InstallGuard::acquire().unwrap();
        assert!(InstallGuard::acquire().is_err());
        drop(guard);
        assert!(InstallGuard::acquire().is_ok());
    }

    #[test]
    fn mirror_scope() {
        for raw in [
            LATEST,
            &format!("{DOWNLOAD}9.6.3/SHA256SUMS.txt"),
            &format!("{DOWNLOAD}9.6.3/TennoVault-V9.6.3.exe"),
        ] {
            let urls = sources(raw);
            assert_eq!(urls.len(), if raw.ends_with(".exe") { 3 } else { 4 });
            assert_eq!(urls[0], raw);
            for (i, u) in urls.iter().enumerate() {
                if i > 0 {
                    assert_eq!(u, &format!("{}{raw}", MIRRORS[i - 1]));
                }
                assert!(is_allowed_update_url(u));
                for bad in ["?url=evil", "/../evil", "#x", "%2F"] {
                    assert!(!is_allowed_update_url(&format!("{u}{bad}")))
                }
            }
        }
        for url in ["https://hk.gh-proxy.com/https://evil.test","https://gh-proxy.org/https://github.com/Maxiao-P/TennoVault/releases/download/v9.7.0/TennoVault-V9.8.0.exe","https://github.com/Maxiao-P/TennoVault/releases/download/v../SHA256SUMS.txt","https://release-assets.githubusercontent.com/x"]{
 assert!(!is_allowed_update_url(url)); assert!(sources(url).is_empty());
 }
        assert!(redirect_allowed(
            &Url::parse("https://release-assets.githubusercontent.com/x?sig=abc").unwrap()
        ));
    }
    #[test]
    fn fallback_requires_agreement() {
        let hash = "a".repeat(64);
        let mut release = json!({"tag_name":"v9.7.0","assets":[{"name":"TennoVault-V9.7.0.exe","size":MIN_BYTES,"browser_download_url":format!("{DOWNLOAD}9.7.0/TennoVault-V9.7.0.exe"),"digest":format!("sha256:{hash}")},{"name":"SHA256SUMS.txt","browser_download_url":format!("{DOWNLOAD}9.7.0/SHA256SUMS.txt")}]});
        let good = parse_release(release.clone()).unwrap();
        assert!(corroborated(&good, &good));
        let urls = sources(LATEST);
        let mut votes = ReleaseCandidates::default();
        assert!(votes.consider(&urls[1], good.clone()).is_none());
        assert!(votes.consider(&urls[3], good.clone()).is_none());
        let mut stale = good.clone();
        stale["assetSize"] = json!(MIN_BYTES + 1);
        assert!(votes.consider(&urls[2], stale).is_none());
        assert_eq!(votes.consider(&urls[2], good.clone()), Some(good.clone()));
        assert_eq!(votes.consider(LATEST, good.clone()), Some(good.clone()));
        for d in [
            Value::Null,
            json!("sha256:bad"),
            json!(format!("sha256:{}", "b".repeat(64))),
        ] {
            let mut other = good.clone();
            other["digest"] = d;
            assert!(!corroborated(&good, &other));
        }
        release["assets"][1]["browser_download_url"] = json!(LATEST);
        assert!(parse_release(release).is_err());
    }
    #[test]
    fn verification_is_mandatory() {
        let good = "f".repeat(64);
        assert!(verified(&good, &good.to_uppercase()));
        assert!(!verified(&good, &"0".repeat(64)));
        for bad in ["", "123", &"g".repeat(64)] {
            assert!(!verified(bad, bad))
        }
    }

    #[test]
    fn replace_handles_readonly_target_and_verifies_sha256() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("TennoVault-V9.10.0.exe");
        let staged = dir.path().join("TennoVault-V9.10.0.exe.update.exe");
        fs::write(&target, b"OLD_BINARY_DATA").unwrap();
        fs::write(&staged, b"NEW_BINARY_DATA_V9111").unwrap();
        // Simulate WeChat/QQ received file read-only attribute
        let mut perms = fs::metadata(&target).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&target, perms).unwrap();
        let expected_sha = sha256_file(&staged).unwrap();

        let bak = replace_exe_file(&staged, &target, &expected_sha).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"NEW_BINARY_DATA_V9111");
        assert_eq!(fs::read(&bak).unwrap(), b"OLD_BINARY_DATA");
        assert!(!fs::metadata(&target).unwrap().permissions().readonly());
    }

    #[test]
    fn replace_rejects_mismatched_sha_without_touching_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("TennoVault.exe");
        let staged = dir.path().join("TennoVault.exe.update.exe");
        fs::write(&target, b"ORIGINAL_OK").unwrap();
        fs::write(&staged, b"TAMPERED_DATA").unwrap();
        let wrong_sha = "0".repeat(64);
        assert!(replace_exe_file(&staged, &target, &wrong_sha).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"ORIGINAL_OK");
    }

    #[test]
    fn cleanup_scope_is_strictly_same_dir_update_and_bak() {
        let cur = Path::new(r"D:\TennoVault\TennoVault.exe");
        assert!(is_safe_cleanup_target(
            cur,
            Path::new(r"D:\TennoVault\TennoVault.exe.update.exe")
        ));
        assert!(is_safe_cleanup_target(
            cur,
            Path::new(r"D:\TennoVault\TennoVault.exe.bak")
        ));
        assert!(!is_safe_cleanup_target(
            cur,
            Path::new(r"D:\TennoVault\TennoVault.exe")
        ));
        assert!(!is_safe_cleanup_target(
            cur,
            Path::new(r"C:\Windows\System32\evil.bak")
        ));
    }
}

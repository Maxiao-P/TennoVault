//! Portable Windows updater. Only install assets from the current public release.
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::{
    cmp::Ordering,
    env, fs,
    io::Write,
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering::SeqCst},
    time::{Duration, Instant},
};
use tauri::Emitter;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LATEST: &str = "https://api.github.com/repos/Maxiao-P/TennoVault/releases/latest";
const MIN_BYTES: u64 = 5 * 1024 * 1024;
static INSTALLING: AtomicBool = AtomicBool::new(false);

fn is_allowed_update_url(url: &str) -> bool {
    let Ok(u) = Url::parse(url) else { return false };
    if u.scheme() != "https"
        || u.port().is_some()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return false;
    }
    match u.host_str() {
        Some("github.com") => u.path().starts_with("/Maxiao-P/TennoVault/"),
        Some("api.github.com") => u.path().starts_with("/repos/Maxiao-P/TennoVault/"),
        Some(
            "objects.githubusercontent.com"
            | "release-assets.githubusercontent.com"
            | "github-releases.githubusercontent.com",
        ) => true,
        _ => false,
    }
}

fn client() -> Result<Client, String> {
    let mut builder = Client::builder()
        .user_agent(format!("TennoVault/{CURRENT}"))
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() > 6 || !is_allowed_update_url(attempt.url().as_str()) {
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

async fn latest(client: &Client) -> Result<Value, String> {
    let release = fetch(client, LATEST, 15)
        .await?
        .json::<Value>()
        .await
        .map_err(network_error)?;
    let tag = release["tag_name"]
        .as_str()
        .filter(|s| version_parts(s).is_some())
        .ok_or("无法识别发布版本号")?;
    let version = tag.trim().trim_start_matches(['v', 'V']);
    let (exe, sums) = pick_release_assets(&release);
    Ok(json!({
        "currentVersion":CURRENT, "latestVersion":version, "tag":tag,
        "hasUpdate":compare_semver(version,CURRENT)==Ordering::Greater,
        "title":release["name"].as_str().unwrap_or(tag),
        "notes":release["body"].as_str().unwrap_or_default(),
        "publishedAt":release["published_at"], "releaseUrl":release["html_url"],
        "assetName":exe.map(|a|&a["name"]), "assetUrl":exe.map(asset_url).transpose()?,
        "assetSize":exe.and_then(|a|a["size"].as_u64()), "sha256Url":sums.map(asset_url).transpose()?,
        "digest":exe.and_then(|a|a["digest"].as_str())
    }))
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

const REPLACE_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$exe = $env:TV_UPDATE_EXE
$tmp = $exe + '.update.tmp'
$bak = $exe + '.bak'
function Start-Vault {
    Start-Process -FilePath $exe -WorkingDirectory ([IO.Path]::GetDirectoryName($exe)) -ErrorAction Stop
}
try {
    $old = Get-Process -Id ([int]$env:TV_UPDATE_PID) -ErrorAction SilentlyContinue
    if ($old -and !$old.WaitForExit(20000)) { throw 'Exit timeout' }
    if ([IO.File]::Exists($bak)) { throw 'Backup already exists' }
    if ((Get-FileHash -LiteralPath $tmp -Algorithm SHA256).Hash -ne $env:TV_UPDATE_HASH) {
        throw 'Staged file changed'
    }
    # File.Replace keeps the destination present and creates the backup in the same operation.
    try {
        for ($i = 0; $i -lt 40; $i++) {
            try {
                [IO.File]::Replace($tmp, $exe, $bak)
                break
            } catch {
                if ($i -eq 39 -or [IO.File]::Exists($bak)) { throw }
                Start-Sleep -Milliseconds 250
            }
        }
        Start-Vault
    } catch {
        if ([IO.File]::Exists($bak)) {
            if ([IO.File]::Exists($exe)) {
                [IO.File]::Replace($bak, $exe, [NullString]::Value)
            } else {
                Move-Item -LiteralPath $bak -Destination $exe -Force
            }
        }
        throw
    }
    Remove-Item -LiteralPath $bak -Force -ErrorAction SilentlyContinue
} catch {
    if ((!$old -or $old.HasExited) -and [IO.File]::Exists($exe)) { Start-Vault }
} finally {
    Remove-Item -LiteralPath $tmp -Force -ErrorAction SilentlyContinue
    Remove-Item -LiteralPath $PSCommandPath -Force -ErrorAction SilentlyContinue
}
"#;

fn restart(exe: &Path, sha: &str) -> Result<(), String> {
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    let pid = std::process::id();
    let (script, mut file) =
        PendingFile::create(env::temp_dir().join(format!("tv_self_update_{pid}.ps1")))?;
    file.write_all(REPLACE_SCRIPT.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|e| format!("写入更新脚本失败：{e}"))?;
    drop(file);
    let shell = PathBuf::from(env::var_os("SystemRoot").ok_or("未找到 Windows 系统目录")?)
        .join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    Command::new(shell)
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(&script.0)
        .env("TV_UPDATE_PID", pid.to_string())
        .env("TV_UPDATE_EXE", exe)
        .env("TV_UPDATE_HASH", sha)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("启动更新脚本失败：{e}"))?;
    std::mem::forget(script); // Cleanup now belongs to the child.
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
    let mut backup = exe.as_os_str().to_owned();
    backup.push(".bak");
    if Path::new(&backup).exists() {
        return Err("程序目录已有同名 .bak 备份，请先移走备份".into());
    }
    let mut tmp = exe.as_os_str().to_owned();
    tmp.push(".update.tmp");
    let (pending, file) = PendingFile::create(tmp.into())?;
    let (bytes, sha) = download(&client, &asset_url, size.or(expected_size), file, &window).await?;
    if let Some(digest) = info["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
    {
        if !digest.eq_ignore_ascii_case(&sha) {
            return Err("更新文件与 GitHub SHA-256 摘要不符".into());
        }
    }
    if let Some(url) = sums {
        let content = fetch(&client, url, 15)
            .await?
            .text()
            .await
            .map_err(network_error)?;
        let expected =
            parse_sha256_sums(&content, name).ok_or("SHA256SUMS.txt 中缺少唯一有效的文件摘要")?;
        if expected != sha {
            return Err("更新文件 SHA-256 校验失败".into());
        }
    }
    progress(&window, "restarting", bytes, bytes, "校验完成，正在重启");
    restart(&exe, &sha)?;
    std::mem::forget(pending);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(450));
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
            "https://github.com/Maxiao-P/TennoVault/releases/download/v9/a.exe",
            "https://objects.githubusercontent.com/x",
            "https://release-assets.githubusercontent.com/x?sig=abc",
            "https://github-releases.githubusercontent.com/x",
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
}

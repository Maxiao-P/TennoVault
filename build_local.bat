@echo off
chcp 65001 >nul
setlocal

echo ============================================================
echo   TENNO BUILD VAULT // Tauri v2 Windows 本地一键打包
echo ============================================================
echo.

where cargo >nul 2>&1
if errorlevel 1 (
  echo [错误] 未检测到 Rust 工具链（cargo）。
  echo 请先访问 https://rustup.rs/ 安装 Rust（并勾选 Visual Studio C++ 生成工具），
  echo 或者直接使用本工程自带的 GitHub Actions 免环境云端编译！
  pause
  exit /b 1
)

cargo tauri --version >nul 2>&1
if errorlevel 1 (
  echo [提示] 正在安装 Tauri CLI v2（首次耗时约 1-2 分钟）...
  cargo install tauri-cli --version "^2" --locked
  if errorlevel 1 (
    echo [错误] Tauri CLI 安装失败，请检查网络连接。
    pause
    exit /b 1
  )
)

echo [1/2] 正在编译 TennoBuildVault.exe（首次编译约需 2-4 分钟）...
cargo tauri build
if errorlevel 1 (
  echo [错误] 编译失败，请检查上方 Rust 报错信息。
  pause
  exit /b 1
)

echo.
echo [2/2] 编译成功！产出物位置：
echo   - 绿色免安装单文件版：src-tauri\target\release\TennoBuildVault.exe
echo   - NSIS 标准安装程序：src-tauri\target\release\bundle\nsis\
echo.
explorer "src-tauri\target\release"
pause

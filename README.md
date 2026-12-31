# TENNO BUILD VAULT // U45 TAU（天诺军械典藏）

基于 **Tauri v2 + Edge WebView2 / Android System WebView** 的 Warframe（星际战甲）U45 离线配卡库桌面端与安卓端工程。

已内置 **`v9.6.1` 全量离线配卡库**（96 套装备配卡 / 320 项 WFCD 零误差核验内嵌 Mod 图鉴 + 96 张内嵌装备立绘含高亮鎏金显赫图标 + 4,005 项官方 Wiki 交叉核验 WFM 简中↔英文+杜卡德词典 + 全 167 系 Prime 官方实体图标与 132 枚货币/大嘴/星图/派系/灵化/回廊战甲图标 + 165 套段位 Prime 套装官方 MR 门槛与参考价 + 304 项配卡 Mod/赋能与 24 项高流动赚金商品 WFM 0ms 参考快照 + **7 幅定制手绘奥罗金 WebP 圣殿与象牙白玉大理石微金脉高定背景** / 0 外链运行时图片，内部版本号 `9.6.1`，见 `dist/index.html`；全站完成 **Orokin Grand Reliquary（奥罗金鎏金典藏·鎏金绘卷）**与三段式联动台殿堂重构，通过 `impeccable` 零告警校验；Windows 桌面端内置 **PP-OCRv4 高精度离线仓库识别引擎（含纯数字角标二次精扫与快速连贴自动排队）**与**软件内一键自动下载、SHA-256 校验与自动重启更新**）。支持统一 6 入口奥罗金鎏金全画幅舱室（**总览 · 军械库 · 联动台 | 科研 · 日程 · 集市**）：
- **虚空集市 · WFM 买货替代级交易终端（`M` / `Alt+M`）**：五全宽工作台（`查价买货` / `采购清单与军械库缺卡直导` / `清仓卖货高定双栏工作台` / **`段位买套（165 套 Prime 套装按性价比/最低价冲段榜）`** / `盯盘赚金`），支持极简自动补全、R0 与满级三端同步分离、48h–90d 纯 SVG 走势图、In Game/Online 与 Reputation 笑脸盘口、单行复制密语与防重发标记、Prime 整套省钱比价、PS 套装防误拆、可展开 24 项常驻高流动性商品实时榜、折叠式白金获取指南，以及**本地内置 PP-OCRv4（WinRT 兜底）`Ctrl+V` 空态单焦舞台/剪贴板零弹窗直读/单行 44px 操作坞、双栏独立定高滚动、54px 紧致条目、查价态解耦、行尾圆形核销、5 秒撤销与低置信度原地纠错**。
- **日程总控 · 实时星图导航台（`G`）**：桌面端内置无跨域实时星图同步（开机后台静默预拉取 + 本地缓存 0ms 秒开 + 断网无缝回退），实时显示 Baro 虚空商人（含营业商品清单）、双衍王境全 9 周 45 把钢铁灵化武器与 33 台国际服代称战甲实图画廊（支持直达军械库配卡）、1:1 仿游戏内双派系对抗入侵条与 8 枚官方派系徽章、金土豆/蓝土豆/Forma 警报置顶横幅、官方 6 纪元遗物实图钢铁裂隙雷达、四大开放世界昼夜周期、每日突击与双科研词缀。
- **深层科研 · 立绘配装展台（`K`）**：4×3 抽签 + 真实抠图立绘展台、方案 B（3+1 自由位兜底聚光）/ 方案 A（4/4 满奖励）一键切换与导入联动台。
- **军械库高定画廊**：悬浮瓷白圆角卡片 + 46×46 深午夜青立绘展框 + 午夜青鎏金选中态 + 粘性梯度眉标 + 缺卡/赋能一键查价，完整保留 Mod 悬停 2.0 动效、18 把灵化武器进化路线条、9 组显赫/利爪双向直连、71 条缺卡平替与 1080px 长图/短分享码、双配置 Diff 与 44 套紫卡红绿灯，以及站内双通道检查更新。

> **非官方同人声明**：本项目为个人学习与玩家交流用途的非官方工具，与 Digital Extremes 无任何隶属或授权关系。Warframe 名称、游戏数据、Mod 图标与装备立绘等相关素材版权归 **Digital Extremes** 所有；请切勿将本工程或安装包用于商业售卖或收费分发。界面签名头像与猫咪应用图标为作者个人素材，转载请注明出处。

---

## 一、普通用户直接下载（无需任何编译环境）

前往本仓库 GitHub 页面顶部的 **Releases** 页面，下载对应平台的文件：

### Windows 10 / 11
- **`TennoVault-V9.6.1.exe`**（推荐）：绿色单文件版（内置 PP-OCRv4 离线高精度识别引擎），下载后双击即用，并支持**后续版本软件内一键自动下载、SHA-256 校验与自动重启更新**。
- 如需开始菜单 / 桌面快捷方式，也可下载 Releases 中附带的 NSIS 安装包 `Tenno.Build.Vault_9.6.1_x64-setup.exe`（或对应版本的 `*-setup.exe`）。
- **关于 SmartScreen 蓝色提示**：本软件为个人编译、未购买商业代码签名证书，首次运行若弹出「Windows 已保护你的电脑」，点击 **「更多信息」→「仍要运行」** 即可。
- **运行依赖**：复用系统自带的 Edge WebView2（Windows 10/11 一般已预装）。窗口默认最大化，冷启动带 3D 金莲花开屏（点击或按 `Esc` 跳过）；应用内右上角设置菜单内置 **「检查更新」**，自动比对 GitHub Releases 与 `version.json`。
- **数据继承与备份**：收藏、自定义配卡、多配置方案与联动台配置保存在本机 WebView2 `localStorage` 中（主键 `tenno_build_vault_v8_6_u45_data`，自动无缝继承旧版收藏与自定义配卡）。更换电脑前建议在应用内使用「完整备份」导出 JSON 保存。

### Android 手机 / 平板
- **`TennoVault-V8.6.1-Android.apk`**（或转发用的 `TennoVault-V8.6.1-Android.zip` 解压后安装）：**arm64-v8a** 架构，最低支持 **Android 7.0（API 24）**，桌面名称「天诺军械典藏」，猫咪自适应图标。
- **安装提示**：微信/QQ 传输可能把后缀改成 `.apk.1`，重命名去掉 `.1` 即可（或直接发 `.zip` 解压）。首次安装需允许浏览器/文件管理器的「安装未知来源应用」；系统或 Play 保护提示「未经验证的应用」时选「继续安装」（本包为作者自签名）。
- **手机端体验适配**：
  - 外链和「打开外部图鉴」直接拉起**手机系统浏览器**（不走内嵌小窗）。
  - 硬件返回键智能回退：先收起软键盘 → 跳过开屏 → 关闭弹窗 → 关闭换装抽屉 → 关闭编辑弹窗（有未保存修改时先弹确认，绝不直接丢弃）→ 回到总览首页 → 最后退到后台，不会误触直接退出丢状态。
  - 已适配全面屏状态栏与底部导航栏避让、浅色系统栏与软键盘 `adjustResize`。
- **关于备份文件导出位置**：受安卓 WebView 限制，「完整备份」会写入免权限的应用专属目录：
  `内部存储/Android/data/com.tennovault.u45/files/Download/`
  部分国产安卓 11+ 系统的自带文件管理器限制浏览 `Android/data` 目录，可通过系统「文件」应用、连接电脑 MTP 或支持访问 Android/data 的文件管理器查看。导入备份使用系统原生文件选择器，不受此限制。

---

## 二、特性与桌面端工程适配说明

* **极简原生壳（~13–15 MB）**：复用系统 WebView，无需 Node.js 运行环境，零捆绑 Chromium。
* **外链单次安全打开**：8.3 在捕获阶段拦截外链并 `preventDefault` 后调用 `window.open`；Rust `src-tauri/src/lib.rs` 的 `on_new_window` / `on_navigation`（`#[cfg(desktop)]`）统一交给系统默认浏览器打开并拒绝主窗口跳转。
* **高精度 Orokin 金莲花 3D 主视觉 + 画质菜单**：持续悬浮、内外环慢转与鼠标跟随；工具菜单「莲花画质」支持自动/高清/极致/节能四档；无 WebGL 时自动降级为内嵌高清静态莲花 WebP（再降级矢量 SVG）。默认最大化启动（`1480×900` 居中，最小 `1180×720`），猫咪应用图标。
* **跨平台隔离**：`src-tauri/src/lib.rs` 中桌面窗口尺寸/最大化/`on_new_window` 均以 `#[cfg(desktop)]` 隔离，桌面与安卓互不影响。

---

## 三、方式 A：零环境 GitHub Actions 云端免费编译 Windows 版

1. Fork 或上传本仓库到自己的 GitHub（确保 `.github/workflows/build-windows.yml` 位于根目录对应位置）。
2. 进入仓库顶部 **Actions** 标签页，点开 **`Build Windows EXE (Tauri v2)`**（推送到 `main`/`master` 会自动运行，也可点 **Run workflow** 手动触发）。
3. 运行完成后在页面底部 **Artifacts** 下载：
   * **`TennoVault-Portable-Windows`**：单文件免安装 `TennoBuildVault.exe`
   * **`TennoVault-Installer-Windows`**：NSIS 安装程序

> 云端构建产出为 GitHub Actions 未签名二进制；如需分发正式 Release，也可本地下载后重命名整理。

---

## 四、方式 B：Windows 本地直接编译

1. 安装 [Rust (`rustup`)](https://rustup.rs/)（MSVC 工具链）与 Visual Studio C++ Build Tools。
2. 双击根目录 **`build_local.bat`**（若未安装 `tauri-cli` 会自动执行 `cargo install tauri-cli --version "^2" --locked`）。
3. 绿色单文件版位于 `src-tauri/target/release/TennoBuildVault.exe`，NSIS 安装包位于 `src-tauri/target/release/bundle/nsis/`。

### 升级配卡库版本

1. 将新版离线单文件 HTML 覆盖 `dist/index.html`。
2. 同步修改 `src-tauri/tauri.conf.json` 与 `src-tauri/Cargo.toml` 中的 `version`。
3. 重新执行 `build_local.bat`（Windows）或 `build_android.bat`（Android 会自动从新的 `dist/index.html` 注入原生桥生成 `dist-android`）。

> **外链权限铁律**：`src-tauri/capabilities/default.json` 的 `permissions` 必须同时保留 `"core:default"` 和 `"opener:default"`，否则 `target="_blank"` 外链会被 ACL 静默拦截或 opener 行为异常。

### 本地自动化验收（QA）

仓库保留了核心验收脚本 `qa-v6.5/verify_v8_3.mjs`（默认测试仓库内 `dist/index.html`，也可传参 `node qa-v6.5/verify_v8_3.mjs <html路径>`）。运行前需在本目录安装测试依赖（仅开发测试用，打包不需要）：

```bash
cd qa-v6.5
npm init -y
npm i playwright @axe-core/playwright
npx playwright install chromium
node verify_v8_3.mjs
```

> 脚本已内置 `--use-gl=angle --use-angle=d3d11` 硬件 GPU 加速参数（无头默认 SwiftShader CPU 软渲染会被高精度莲花几何拖慢导致截图超时；在无独立显卡/不支持 D3D11 的环境可在脚本中调整参数并将「莲花画质」切到「节能」）。脚本覆盖了脚本语法、3D 莲花运动、画质切换、89 套遍历 0 破图、收藏持久化、详情弹窗、备份恢复、6 槽机架与换装预设及 axe WCAG AA 检查。打包前已将联动台 `T0` 徽标底色微调为 `#0a8080`（对比度 4.76:1，过 WCAG AA）。

---

## 五、Android APK 打包（arm64-v8a）

安卓与桌面共用 `src-tauri/src/lib.rs`，通过 `src-tauri/tauri.android.conf.json` 指定 `frontendDist` 为 `../dist-android`。`dist-android/index.html` 由 `qa-v6.5/build_android_frontend.py` 从 `dist/index.html` 自动生成（**不要手改 `dist-android`**），注入 `window.TennoVaultHost` 原生桥：

* **外链**：调 `plugin:opener|open_url` 拉起安卓系统浏览器 Intent（绕开安卓 WebView 不支持 `window.open` 新窗口的问题）。
* **导出/备份**：调 Rust 自定义命令 `save_text_download` 写入 `app.path().download_dir()`（安卓上为免权限的应用专属外部 Download）并弹中文路径提示。
* **原生体验与图标**：仓库 `android-overlay/` 保存了定制的 `MainActivity.kt`（状态栏/导航栏 inset 避让、智能硬件返回键）、`AndroidManifest.xml`、中文应用名 `strings.xml`、浅色主题与猫咪自适应图标。

### 1. 准备工具链

- **JDK 21**（设 `JAVA_HOME`）
- **Android SDK**：cmdline-tools、platform-tools、`platforms;android-36` 与 `platforms;android-37`（Google 当前仓库中 37 平台包名可能为 `platforms;android-37.0`）、`build-tools;36.0.0`（含 `apksigner.jar`）、**`ndk;29.0.13846066`**（设 `ANDROID_HOME` / `NDK_HOME`）
- Rust 安卓编译目标：`rustup target add aarch64-linux-android`

### 2. 配置正式签名（密钥绝不入库）

仓库 `.gitignore` 已忽略 `*.jks`、`signing.properties`、`local.properties` 等所有签名与本机路径文件。

首次在本机生成自己的发布密钥库（妥善保管！安卓覆盖升级必须使用同一把密钥）：

```bash
keytool -genkeypair -v -keystore tenno-vault-release.jks -storetype PKCS12 \
  -alias tennovault -keyalg RSA -keysize 2048 -validity 10950
```

然后在**密钥库所在目录**创建一个 `signing.properties`（或设置环境变量 `TENNOVAULT_SIGNING_PROPS` 指向它），内容格式：

```properties
storeFile=E:/path/to/tenno-vault-release.jks
keyAlias=tennovault
storePassword=在这里填你的密钥库密码
keyPassword=在这里填你的密钥密码
```

也可改用环境变量：`TENNOVAULT_KEYSTORE`、`TENNOVAULT_KEY_ALIAS`、`TENNOVAULT_KS_PASS`、`TENNOVAULT_KEY_PASS`。

### 3. 一键构建

双击或在终端运行根目录 **`build_android.bat`**，它会依次执行：

1. `qa-v6.5/apply_android_overlay.py`：若 `src-tauri/gen/android` 不存在则自动 `cargo tauri android init`，随后写入 `local.properties`、覆盖 `android-overlay/`、移除模板默认绿色图标、配置阿里云/Google Maven 源与 `kotlin.incremental=false`（避免工程与 `~/.cargo` 跨盘符时 Kotlin 增量缓存报 `different roots`）。
2. `qa-v6.5/build_android_frontend.py`：从 `dist/index.html` 生成带原生桥的 `dist-android/index.html`。
3. `cargo tauri android build --apk -t aarch64`：交叉编译原生库与 APK。
4. `qa-v6.5/sign_and_verify_apk.py`：自动执行 `zipalign` 对齐 → `apksigner` v2/v3 正式签名 → 签名与对齐校验 → `aapt badging` 核对包名/版本/中文应用名 → 检查 AArch64 ELF `.so` 与 DEX → 解压 Tauri 内嵌的 brotli 资源确认与 `dist-android/index.html` **字节完全一致** → 输出 `TennoVault-V*-Android.apk` 与 `.zip` 到桌面（无桌面目录时输出到 `release-artifacts/`）。

> **当前安卓版本验证状态**：已通过编译、v2/v3 签名对齐、包元数据、内嵌前端字节一致性核验，以及模拟安卓原生桥与返回键逻辑测试（`qa-v6.5/verify_android_bridge.mjs` 22/22 PASS，测试前需先运行一次前端生成脚本生成 `dist-android/index.html`）。发布时未连接实体安卓手机做真机运行测试，欢迎反馈真机兼容问题。

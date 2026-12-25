@echo off
setlocal
REM One-click Android APK build + sign script for Tenno Build Vault.
REM Honors pre-set environment variables; falls back to local defaults on the author's machine.
REM Usage: build_android.bat [optional_path_to_new_html]

cd /d "%~dp0"

if not defined JAVA_HOME if exist "E:\AndroidToolchain\jdk-21\bin\java.exe" set "JAVA_HOME=E:\AndroidToolchain\jdk-21"
if not defined ANDROID_HOME if exist "E:\AndroidToolchain\sdk" set "ANDROID_HOME=E:\AndroidToolchain\sdk"
if not defined ANDROID_SDK_ROOT if defined ANDROID_HOME set "ANDROID_SDK_ROOT=%ANDROID_HOME%"
if not defined NDK_HOME if defined ANDROID_HOME if exist "%ANDROID_HOME%\ndk\29.0.13846066" set "NDK_HOME=%ANDROID_HOME%\ndk\29.0.13846066"
if not defined GRADLE_USER_HOME if exist "E:\AndroidToolchain\gradle-home" set "GRADLE_USER_HOME=E:\AndroidToolchain\gradle-home"
if defined JAVA_HOME set "PATH=%JAVA_HOME%\bin;%USERPROFILE%\.cargo\bin;%PATH%"

REM Cargo crates proxy: only default on author's machine; respects caller's own HTTP_PROXY.
if not defined HTTP_PROXY if exist "E:\AndroidToolchain\sdk" set "HTTP_PROXY=http://127.0.0.1:7890"
if not defined HTTPS_PROXY if defined HTTP_PROXY set "HTTPS_PROXY=%HTTP_PROXY%"

REM Prefer locally cached Gradle zip on author's machine for instant wrapper startup.
if not defined TENNOVAULT_GRADLE_DIST_URL if exist "E:\AndroidToolchain\downloads\gradle-9.9.2-bin.zip" set "TENNOVAULT_GRADLE_DIST_URL=file:///E:/AndroidToolchain/downloads/gradle-9.9.2-bin.zip"

REM 1. Ensure Tauri Android project exists and apply tracked android-overlay/ customizations.
python "qa-v6.5\apply_android_overlay.py"
if errorlevel 1 goto :fail

REM 2. Generate dist-android/index.html (native TennoVaultHost bridge) from desktop HTML.
python "qa-v6.5\build_android_frontend.py" %*
if errorlevel 1 goto :fail

REM 3. Build arm64-v8a release APK (unsigned).
cargo tauri android build --apk -t aarch64
if errorlevel 1 goto :fail

REM 4. zipalign + release sign + strict verification + copy to Desktop (or release-artifacts/).
python "qa-v6.5\sign_and_verify_apk.py"
if errorlevel 1 goto :fail

echo.
echo Done! Signed APK and ZIP generated on Desktop (or release-artifacts/).
goto :eof

:fail
echo Build failed with errorlevel %errorlevel%
exit /b %errorlevel%

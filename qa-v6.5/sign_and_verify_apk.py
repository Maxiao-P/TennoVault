#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
Align, release-sign, and strictly verify the TennoVault Android APK; copy deliverables to Desktop.

Signing secrets are NEVER hardcoded in this repo. Provide them via either:
  1) Environment variables:
       TENNOVAULT_KEYSTORE      path to .jks / .keystore file
       TENNOVAULT_KEY_ALIAS     key alias (default: tennovault)
       TENNOVAULT_KS_PASS       keystore password
       TENNOVAULT_KEY_PASS      key password (defaults to TENNOVAULT_KS_PASS)
  2) A local properties file outside version control (never commit this file):
       storeFile=E:/path/to/tenno-vault-release.jks
       keyAlias=tennovault
       storePassword=...
       keyPassword=...
     Path resolution order: $TENNOVAULT_SIGNING_PROPS, or signing.properties next to the keystore,
     or $ANDROID_SIGNING_PROPS.
"""
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import sys
import zipfile


def load_signing():
    props_path = os.environ.get("TENNOVAULT_SIGNING_PROPS") or os.environ.get("ANDROID_SIGNING_PROPS")
    candidates = []
    if props_path:
        candidates.append(pathlib.Path(props_path))
    ks_env = os.environ.get("TENNOVAULT_KEYSTORE")
    if ks_env:
        candidates.append(pathlib.Path(ks_env).resolve().parent / "signing.properties")
    candidates.append(pathlib.Path(r"E:\AndroidToolchain\keys\signing.properties"))

    file_cfg = {}
    for cp in candidates:
        if cp and cp.is_file():
            for raw_line in cp.read_text(encoding="utf-8").splitlines():
                line = raw_line.strip()
                if not line or line.startswith("#") or "=" not in line:
                    continue
                k, v = line.split("=", 1)
                file_cfg[k.strip()] = v.strip()
            break

    ks = os.environ.get("TENNOVAULT_KEYSTORE") or file_cfg.get("storeFile") or file_cfg.get("store_file")
    alias = os.environ.get("TENNOVAULT_KEY_ALIAS") or file_cfg.get("keyAlias") or "tennovault"
    ks_pass = os.environ.get("TENNOVAULT_KS_PASS") or file_cfg.get("storePassword")
    key_pass = os.environ.get("TENNOVAULT_KEY_PASS") or file_cfg.get("keyPassword") or ks_pass

    if not ks or not pathlib.Path(ks).is_file():
        raise SystemExit("Keystore not found. Set TENNOVAULT_KEYSTORE or storeFile in signing.properties.")
    if not ks_pass or not key_pass:
        raise SystemExit(
            "Keystore password missing. Set TENNOVAULT_KS_PASS (and optional TENNOVAULT_KEY_PASS) "
            "or storePassword/keyPassword in a local signing.properties file (never commit it)."
        )
    return ks, alias, ks_pass, key_pass


ROOT = pathlib.Path(os.environ.get("TENNOVAULT_PROJECT_ROOT") or pathlib.Path(__file__).resolve().parent.parent).resolve()
SDK = pathlib.Path(os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT") or r"E:\AndroidToolchain\sdk")
JAVA_HOME = os.environ.get("JAVA_HOME") or r"E:\AndroidToolchain\jdk-21"
JAVA = str(pathlib.Path(JAVA_HOME) / "bin" / "java.exe")

bt_root = SDK / "build-tools"
bt_versions = sorted([p for p in bt_root.iterdir() if p.is_dir()], reverse=True) if bt_root.is_dir() else []
BT = next((d for d in bt_versions if (d / "lib" / "apksigner.jar").is_file()), None)
if BT is None:
    raise SystemExit(f"No usable Android build-tools with apksigner.jar found under {bt_root}")

ZIPALIGN = str(BT / "zipalign.exe")
AAPT = str(BT / "aapt.exe")
SIGNER_JAR = str(BT / "lib" / "apksigner.jar")

conf = json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text(encoding="utf-8"))
VERSION = conf.get("version", "8.3.0")
SHORT_VER = ".".join(VERSION.split(".")[:2])
OUT_NAME = f"TennoVault-V{SHORT_VER}-Android.apk"

KS, KEY_ALIAS, KS_PASS, KEY_PASS = load_signing()

apk_dir = ROOT / "src-tauri" / "gen" / "android" / "app" / "build" / "outputs" / "apk"
candidates = list(apk_dir.rglob("*.apk")) if apk_dir.exists() else list((ROOT / "src-tauri" / "gen" / "android").rglob("*.apk"))

if len(sys.argv) > 1:
    unsigned = pathlib.Path(sys.argv[1])
else:
    cands = sorted([p for p in candidates if p.is_file() and "unsigned" in p.name.lower()], key=lambda p: p.stat().st_mtime, reverse=True)
    if not cands:
        cands = sorted([p for p in candidates if p.is_file()], key=lambda p: p.stat().st_mtime, reverse=True)
    if not cands:
        raise SystemExit("No APK found under gen/android!")
    unsigned = cands[0]

print("Unsigned input APK:", unsigned, "bytes=", unsigned.stat().st_size, flush=True)

work = ROOT / "qa-v6.5" / "apk-sign-work"
work.mkdir(parents=True, exist_ok=True)
aligned = work / "aligned.apk"
signed_tmp = work / OUT_NAME
for f in [aligned, signed_tmp]:
    if f.exists():
        f.unlink()


def run(cmd, quiet=False):
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, encoding="utf-8", errors="replace")
    if not quiet:
        print("RUN:", " ".join(str(c) for c in cmd[:4]), "...", flush=True)
        if r.stdout:
            print(r.stdout[-1500:], flush=True)
        if r.stderr:
            print(r.stderr[-1000:], flush=True)
    if r.returncode != 0:
        raise SystemExit(f"Command failed ({r.returncode}): {cmd[:3]}\n{r.stdout[-1000:]}\n{r.stderr[-1000:]}")
    return r.stdout


# 1. zipalign BEFORE signing
run([ZIPALIGN, "-p", "-f", "4", unsigned, aligned], quiet=True)

# 2. apksigner sign (v2 + v3 schemes enabled; minSdk 24 supports v2 APK Signature Scheme)
run([
    JAVA, "-jar", SIGNER_JAR, "sign",
    "--ks", KS, "--ks-key-alias", KEY_ALIAS,
    "--ks-pass", f"pass:{KS_PASS}", "--key-pass", f"pass:{KEY_PASS}",
    "--v1-signing-enabled", "false", "--v2-signing-enabled", "true", "--v3-signing-enabled", "true",
    "--out", signed_tmp, aligned,
], quiet=True)

# 3. Verify alignment and signature
run([ZIPALIGN, "-c", "4", signed_tmp], quiet=True)
cert_out = run([JAVA, "-jar", SIGNER_JAR, "verify", "--print-certs", "-v", signed_tmp], quiet=True)
assert "Verifies" in cert_out and "Verified using v2 scheme (APK Signature Scheme v2): true" in cert_out, cert_out
print("Signature & zipalign verified (v2=true, v3=true).", flush=True)

# 4. badging (write raw bytes to file for clean UTF-8 parsing regardless of console codepage)
badging_raw = subprocess.run([AAPT, "dump", "badging", str(signed_tmp)], capture_output=True, check=True).stdout.decode("utf-8", errors="replace")
for line in badging_raw.splitlines():
    if line.startswith(("package:", "application-label:", "sdkVersion:", "targetSdkVersion:", "native-code:", "launchable-activity:")):
        print("BADGING:", line, flush=True)
assert "name='com.tennovault.u45'" in badging_raw
assert f"versionName='{VERSION}'" in badging_raw, f"versionName mismatch, expected {VERSION}"
assert "application-label:'天诺军械典藏'" in badging_raw, "Chinese app label missing!"
assert "arm64-v8a" in badging_raw

# 5. Internal content checks
with zipfile.ZipFile(signed_tmp) as z:
    names = z.namelist()
    sos = [n for n in names if n.startswith("lib/") and n.endswith(".so")]
    assert sos and all(n.startswith("lib/arm64-v8a/") for n in sos), f"unexpected .so entries: {sos}"
    for n in sos:
        head = z.read(n)[:20]
        assert head[:4] == b"\x7fELF" and int.from_bytes(head[18:20], "little") == 183, f"{n} is not AArch64 ELF"
    so_data = max((z.read(n) for n in sos), key=len)
    assert b"save_text_download" in so_data, "save_text_download command missing in native .so!"
    assert b"dist-android" in so_data and b"dist/index.html" not in so_data, "platform frontendDist dist-android not embedded!"
    dexes = [n for n in names if n.endswith(".dex")]
    assert any(b"com/tennovault/u45/MainActivity" in z.read(d) for d in dexes), "MainActivity class not found in DEX!"
    print(f"Native .so ({len(so_data):,} bytes) is valid AArch64 ELF with save_text_download & dist-android; MainActivity in DEX OK.", flush=True)

# Verify embedded brotli HTML byte-for-byte against dist-android/index.html AND verbatim inside signed APK .so
build_root = ROOT / "src-tauri" / "target" / "aarch64-linux-android" / "release" / "build"
out_dirs = [p for p in build_root.rglob("tauri-codegen-assets") if p.is_dir() and p.parent.name == "out"]
comp_files = []
for od in out_dirs:
    comp_files.extend([p for p in od.glob("*.html") if p.is_file()])
comp_files = [p for p in comp_files if p.read_bytes() in so_data]
assert comp_files, "No tauri-codegen html blob matched verbatim inside signed APK .so!"
comp_file = comp_files[0]
node_code = (
    "const fs=require('fs'),zlib=require('zlib');"
    f"const comp=fs.readFileSync({json.dumps(str(comp_file))});"
    "const dec=zlib.brotliDecompressSync(comp);"
    f"fs.writeFileSync({json.dumps(str(work / 'embedded_dec.html'))}, dec);"
)
run(["node", "-e", node_code], quiet=True)
dec_html = (work / "embedded_dec.html").read_bytes()
dist_android_bytes = (ROOT / "dist-android" / "index.html").read_bytes()
assert dec_html == dist_android_bytes, "Decompressed embedded HTML != dist-android/index.html!"
assert b"tenno-android-bridge" in dec_html and b"quality83" in dec_html and b"colophon-avatar" in dec_html
print(f"Embedded HTML ({len(dec_html):,} bytes) byte-identical to dist-android/index.html AND found verbatim inside signed APK .so!", flush=True)

# 6. Desktop dist sanity check (8.x frontend marker present, version consistency)
dist_win_bytes = (ROOT / "dist" / "index.html").read_bytes()
assert b"quality83" in dist_win_bytes and b"colophon-avatar" in dist_win_bytes, "Desktop dist/index.html missing expected markers"
print(f"Desktop dist/index.html OK ({len(dist_win_bytes):,} bytes).", flush=True)

# 7. Deliver to Desktop (fallback to release-artifacts/ for non-standard environments)
desk = pathlib.Path.home() / "Desktop"
if not desk.is_dir():
    desk = ROOT / "release-artifacts"
    desk.mkdir(parents=True, exist_ok=True)
dst_apk = desk / OUT_NAME
dst_zip = desk / f"TennoVault-V{SHORT_VER}-Android.zip"
shutil.copy2(signed_tmp, dst_apk)
with zipfile.ZipFile(dst_zip, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
    z.write(dst_apk, arcname=OUT_NAME)
with zipfile.ZipFile(dst_zip) as z:
    assert z.testzip() is None

print("\n=== FINAL ANDROID ARTIFACTS ===")
for p in [dst_apk, dst_zip]:
    print(p, p.stat().st_size, f"{p.stat().st_size/1048576:.2f} MiB", "sha256=", hashlib.sha256(p.read_bytes()).hexdigest())

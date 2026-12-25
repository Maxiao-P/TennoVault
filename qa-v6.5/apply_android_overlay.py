#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
Apply TennoVault's tracked Android customizations (android-overlay/) onto Tauri's generated
src-tauri/gen/android project.

- Safe to re-run (idempotent). Never overwrites generated secrets because none are stored here.
- If src-tauri/gen/android does not exist yet, runs `cargo tauri android init` first.
- Keeps `src-tauri/gen` fully git-ignored while preserving MainActivity.kt (smart back button,
  status/nav bar insets), AndroidManifest.xml, Chinese app label, light themes and cat icons.

Optional environment variables:
  TENNOVAULT_PROJECT_ROOT    Override project root (default: parent of qa-v6.5/)
  TENNOVAULT_GRADLE_DIST_URL Optional custom Gradle distribution URL (e.g. local zip or mirror)
"""
import os
import shutil
import subprocess
import sys
from pathlib import Path


def log(msg: str) -> None:
    print(f"[android-overlay] {msg}", flush=True)


def ensure_gitignore_line(root: Path, line: str) -> None:
    gi = root / ".gitignore"
    lines = gi.read_text(encoding="utf-8").splitlines() if gi.exists() else []
    if line not in lines:
        lines.append(line)
        gi.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main() -> None:
    root = Path(os.environ.get("TENNOVAULT_PROJECT_ROOT") or Path(__file__).resolve().parent.parent).resolve()
    overlay = root / "android-overlay"
    if not overlay.is_dir():
        raise SystemExit(f"Missing android-overlay directory: {overlay}")

    gen_android = root / "src-tauri" / "gen" / "android"
    if not (gen_android / "settings.gradle").exists():
        log("src-tauri/gen/android missing -> running `cargo tauri android init`")
        cargo = shutil.which("cargo") or "cargo"
        subprocess.run(
            [cargo, "tauri", "android", "init", "--ci", "--skip-targets-install"],
            cwd=str(root),
            check=True,
        )

    # 1. local.properties (points to local Android SDK; never committed)
    sdk_dir = os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT")
    if sdk_dir:
        lp = gen_android / "local.properties"
        sdk_norm = sdk_dir.replace("\\", "/").rstrip("/")
        lp.write_text(f"sdk.dir={sdk_norm}\n", encoding="utf-8")
        log(f"local.properties sdk.dir = {sdk_norm}")

    # 2. Copy overlay files over generated template
    copied = 0
    for src in sorted(overlay.rglob("*")):
        if not src.is_file():
            continue
        rel = src.relative_to(overlay)
        dest = gen_android / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src, dest)
        copied += 1
    log(f"Copied {copied} overlay files into gen/android")

    # 3. Remove template default vector icons so adaptive cat icons apply cleanly
    for rel_del in [
        "app/src/main/res/drawable/ic_launcher_background.xml",
        "app/src/main/res/drawable-v24/ic_launcher_foreground.xml",
    ]:
        p = gen_android / rel_del
        if p.exists():
            p.unlink()
            log(f"Removed template default {rel_del}")

    # 4. Patch root build.gradle.kts repositories (fast direct mirrors first, official fallback)
    bg = gen_android / "build.gradle.kts"
    if bg.exists():
        text = bg.read_text(encoding="utf-8")
        mirror_block = (
            '        maven { url = uri("https://maven.aliyun.com/repository/google") }\n'
            '        maven { url = uri("https://maven.aliyun.com/repository/central") }\n'
            '        maven { url = uri("https://maven.aliyun.com/repository/public") }\n'
        )
        if "maven.aliyun.com/repository/google" not in text:
            new_text, n = "", 0
            lines = text.splitlines(keepends=True)
            out_lines = []
            in_repos = False
            for line in lines:
                out_lines.append(line)
                if line.strip() == "repositories {":
                    in_repos = True
                    out_lines.append(mirror_block)
                elif in_repos and line.strip() == "}":
                    in_repos = False
            new_text = "".join(out_lines)
            if new_text != text:
                bg.write_text(new_text, encoding="utf-8")
                log("Patched build.gradle.kts with Aliyun Maven mirrors")

    # 5. Patch gradle.properties (no Java proxy: dl.google.com & aliyun are fastest direct)
    gp = gen_android / "gradle.properties"
    props = gp.read_text(encoding="utf-8") if gp.exists() else ""
    replacements = {
        "org.gradle.jvmargs": "org.gradle.jvmargs=-Xmx4096m -Dfile.encoding=UTF-8",
        "org.gradle.parallel": "org.gradle.parallel=true",
        "org.gradle.caching": "org.gradle.caching=true",
        "kotlin.incremental": "kotlin.incremental=false",
    }
    lines = props.splitlines()
    seen = set()
    new_lines = []
    for line in lines:
        key = line.split("=", 1)[0].strip() if "=" in line else ""
        if key in replacements:
            new_lines.append(replacements[key])
            seen.add(key)
        else:
            new_lines.append(line)
    for key, full in replacements.items():
        if key not in seen:
            new_lines.append(full)
    gp.write_text("\n".join(new_lines).strip() + "\n", encoding="utf-8")
    log("Ensured gradle.properties (kotlin.incremental=false for cross-drive builds)")

    # 6. Optional custom Gradle distribution URL via env
    dist_url = os.environ.get("TENNOVAULT_GRADLE_DIST_URL")
    if dist_url:
        wg = gen_android / "gradle" / "wrapper" / "gradle-wrapper.properties"
        ws = wg.read_text(encoding="utf-8")
        out = []
        for line in ws.splitlines():
            if line.startswith("distributionUrl="):
                escaped = dist_url.replace(":", "\\:")
                out.append(f"distributionUrl={escaped}")
            else:
                out.append(line)
        wg.write_text("\n".join(out) + "\n", encoding="utf-8")
        log(f"gradle wrapper distributionUrl -> {dist_url}")

    ensure_gitignore_line(root, "/src-tauri/gen")
    log("Android project customization applied successfully.")


if __name__ == "__main__":
    main()

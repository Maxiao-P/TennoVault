#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
Generate dist-android/index.html from the verified TennoVault 8.3 HTML.
Desktop dist/index.html stays byte-identical to V8.3 Windows release.
"""
from pathlib import Path
import hashlib
import sys

ROOT = Path(__file__).resolve().parent.parent
# Default input is the repo's own verified desktop HTML so a fresh git clone is self-contained.
# Optionally pass another HTML path as argv[1] to build Android from a new iteration.
SRC = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else (ROOT / "dist" / "index.html")
DIST_DIR = ROOT / "dist-android"
DIST_DIR.mkdir(parents=True, exist_ok=True)
OUT = DIST_DIR / "index.html"

raw = SRC.read_bytes()
bridge_str = r"""<style id="tenno-android-mobile-css">
@media (max-width: 760px) {
  .source-link-btn { height: auto; min-height: 32px; white-space: normal; overflow-wrap: anywhere; line-height: 1.4; padding-top: 6px; padding-bottom: 6px; max-width: 100%; }
  .source-link-btn span { min-width: 0; }
  .source-link-btn .source-link-arrow { flex-shrink: 0; margin-left: auto; }
}
</style>
<script id="tenno-android-bridge">
(function () {
  'use strict';
  if (window.TennoVaultHost) return;
  function nativeInvoke(cmd, args) {
    var internals = window.__TAURI_INTERNALS__;
    if (!internals || typeof internals.invoke !== 'function') {
      return Promise.reject(new Error('Tauri native bridge unavailable'));
    }
    return internals.invoke(cmd, args || {});
  }
  function nativeToast(text) {
    try {
      var old = document.getElementById('__tvNativeToast');
      if (old) old.remove();
      var el = document.createElement('div');
      el.id = '__tvNativeToast';
      el.setAttribute('role', 'status');
      el.textContent = text;
      el.style.cssText = 'position:fixed;left:16px;right:16px;bottom:28px;z-index:999999;background:#183945;color:#fff;padding:12px 14px;border-radius:10px;font:600 13px/1.55 "Microsoft YaHei",sans-serif;box-shadow:0 8px 24px rgba(0,0,0,.25);word-break:break-all;max-height:32vh;overflow:auto;pointer-events:none';
      (document.body || document.documentElement).appendChild(el);
      setTimeout(function () { if (el.parentNode) el.parentNode.removeChild(el); }, 7000);
    } catch (e) {}
  }
  window.TennoVaultHost = {
    get: function (k) { try { return localStorage.getItem(k); } catch (e) { return null; } },
    set: function (k, v) { localStorage.setItem(k, v); },
    read: function (f) { return f.text(); },
    copy: function (s) {
      function fallbackCopy(txt) {
        var ta = document.createElement('textarea');
        ta.value = txt;
        ta.setAttribute('readonly', '');
        ta.style.cssText = 'position:fixed;top:0;left:0;opacity:0';
        document.body.appendChild(ta);
        ta.select();
        var ok = false;
        try { ok = document.execCommand('copy'); } catch (e) {}
        if (ta.parentNode) ta.parentNode.removeChild(ta);
        if (!ok) return Promise.reject(new Error('copy failed'));
        return Promise.resolve();
      }
      if (navigator.clipboard && navigator.clipboard.writeText) {
        return navigator.clipboard.writeText(s).catch(function () { return fallbackCopy(s); });
      }
      return fallbackCopy(s);
    },
    open: function (url) {
      url = String(url || '');
      if (!/^https?:\/\//i.test(url)) return Promise.resolve();
      return nativeInvoke('plugin:opener|open_url', { url: url }).catch(function () {
        // Fallback: location assignment triggers Rust on_navigation -> open_in_system_browser (Intent)
        window.location.href = url;
      });
    },
    download: function (data, name) {
      var content = typeof data === 'string' ? data : JSON.stringify(data, null, 2);
      var fname = String(name || 'TennoVault_export.json');
      nativeToast('正在保存 ' + fname + ' ...');
      return nativeInvoke('save_text_download', { name: fname, content: content })
        .then(function (path) {
          nativeToast('已保存到手机：\n' + String(path) + '\n（路径：内部存储 / Android / data / com.tennovault.u45 / files / Download）');
          return String(path);
        })
        .catch(function (err) {
          nativeToast('保存失败：' + String(err));
          throw err;
        });
    }
  };
})();
</script>
</head>"""
bridge = bridge_str.encode("utf-8")
assert raw.count(b"</head>") == 1
out = raw.replace(b"</head>", bridge, 1)
OUT.write_bytes(out)
print("Wrote dist-android/index.html:", len(out), "bytes (src:", len(raw), "bytes)")
print("SHA256:", hashlib.sha256(out).hexdigest())

cfg = ROOT / "src-tauri" / "tauri.android.conf.json"
cfg.write_text('''{
  "$schema": "https://schema.tauri.app/config/2",
  "build": {
    "frontendDist": "../dist-android"
  }
}
''', encoding="utf-8")
print("Wrote tauri.android.conf.json")

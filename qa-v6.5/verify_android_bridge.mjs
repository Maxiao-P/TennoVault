#!/usr/bin/env node
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import AxeBuilder from '@axe-core/playwright';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const htmlPath = path.resolve(process.argv[2] || path.join(repoRoot, 'dist-android', 'index.html'));
const outDir = path.resolve(repoRoot, 'qa-v6.5', 'run-android-report');
fs.mkdirSync(outDir, { recursive: true });
let pass = 0, fail = 0;
function check(name, cond, detail = '') {
  if (cond) { pass++; console.log(`[PASS] ${name}${detail ? ' — ' + detail : ''}`); }
  else { fail++; console.log(`[FAIL] ${name}${detail ? ' — ' + detail : ''}`); }
}

const raw = fs.readFileSync(htmlPath, 'utf-8');
const scripts = [...raw.matchAll(/<script(?:\s[^>]*)?>([\s\S]*?)<\/script>/g)].map(m => m[1]);
scripts.forEach((code, i) => {
  const f = path.join(os.tmpdir(), `tv_andr_syn_${process.pid}_${i}.js`);
  fs.writeFileSync(f, code, 'utf-8');
  try { execFileSync(process.execPath, ['--check', f], { stdio: 'pipe' }); check(`Syntax Script #${i} node --check`, true); }
  catch (e) { check(`Syntax Script #${i} node --check`, false, String(e.stderr || e.message).slice(0, 200)); }
  finally { try { fs.unlinkSync(f); } catch {} }
});

// Back-handler JS snippet shared with Kotlin MainActivity (test exact logic here!)
export const BACK_HANDLER_JS = `(function(){
  var dawn = document.getElementById('dawn');
  if (window.__TV_BOOT_ACTIVE__ && dawn && !dawn.hidden) { dawn.click(); return 'SKIP_SPLASH'; }
  var dlg = document.querySelector('dialog[open]');
  if (dlg) { try { dlg.close(); } catch(e) { var c=dlg.querySelector('button'); if(c)c.click(); } return 'CLOSE_DIALOG'; }
  var picker = document.getElementById('loadoutPickerBackdrop');
  if (picker && picker.classList.contains('open')) { var b=document.getElementById('btnCloseLoadoutPicker'); if(b)b.click(); return 'CLOSE_PICKER'; }
  var editBd = document.getElementById('editModalBackdrop');
  if (editBd && editBd.classList.contains('open')) {
    var guard = document.getElementById('dirtyGuard');
    if (guard && guard.classList.contains('show')) { document.getElementById('btnKeepEditing').click(); return 'KEEP_EDITING'; }
    var c = document.getElementById('btnCancelModal'); if(c)c.click(); return 'CANCEL_EDIT';
  }
  var scBd = document.getElementById('shortcutModalBackdrop');
  if (scBd && scBd.classList.contains('open')) { var cb=document.getElementById('btnCloseShortcuts'); if(cb)cb.click(); return 'CLOSE_SHORTCUTS'; }
  var tools = document.getElementById('tools');
  if (tools && !tools.hidden) { var more = document.getElementById('more'); if(more) more.click(); return 'CLOSE_MENU'; }
  if (document.body.dataset.view && document.body.dataset.view !== 'home') { var h=document.querySelector('.brand-home-btn'); if(h){ h.click(); return 'GO_HOME'; } }
  return 'BACKGROUND_APP';
})()`;
fs.writeFileSync(path.join(outDir, 'back_handler.js'), BACK_HANDLER_JS, 'utf-8');

const browser = await chromium.launch({
  headless: true,
  args: ['--use-gl=angle', '--use-angle=d3d11', '--enable-gpu', '--ignore-gpu-blocklist'],
});

const context = await browser.newContext({
  viewport: { width: 390, height: 844 },
  deviceScaleFactor: 2,
  isMobile: true,
  hasTouch: true,
  userAgent: 'Mozilla/5.0 (Linux; Android 14; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36',
});
await context.addInitScript(() => {
  window.__mockIpc = [];
  window.__clipboardWrites = [];
  window.__TAURI_INTERNALS__ = {
    invoke: (cmd, args) => {
      window.__mockIpc.push({ cmd, name: args?.name, contentLen: args?.content ? args.content.length : 0 });
      if (cmd === 'save_text_download') {
        window.__lastSavedContent = args.content;
        return Promise.resolve('/storage/emulated/0/Android/data/com.tennovault.u45/files/Download/' + args.name);
      }
      return Promise.resolve(null);
    }
  };
  try {
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: (t) => { window.__clipboardWrites.push(t.length); return Promise.resolve(); } },
      configurable: true,
    });
  } catch (e) {}
});
const page = await context.newPage();
const errors = [];
page.on('pageerror', e => errors.push(String(e)));
page.on('console', m => {
  const t = m.text();
  if (m.type() === 'error' && !/GL Driver Message|GPU stall/.test(t)) errors.push('console.error: ' + t.slice(0, 200));
});
page.on('dialog', d => { if (d.type() === 'confirm') d.accept(); else d.accept(); });

const fileUrl = pathToFileURL(htmlPath).href;
await page.goto(fileUrl, { waitUntil: 'load' });

// Test back handler during splash: skips splash
const rSplash = await page.evaluate(BACK_HANDLER_JS);
await page.waitForTimeout(300);
const splashHidden = await page.evaluate(() => document.getElementById('dawn').hidden);
check('B1 开屏中按返回键跳过开场进入首页', rSplash === 'SKIP_SPLASH' && splashHidden, `ret=${rSplash} hidden=${splashHidden}`);
check('B2 3D 莲花在安卓视口正常挂载且未用 window.open 桥兜底',
  await page.evaluate(() => document.getElementById('plateArtworkLayer')?.contains(document.getElementById('orb')) && !!document.querySelector('#orb canvas') && !!window.TennoVaultHost));

// Home layout & source links fit at 390px
const homeW = await page.evaluate(() => document.documentElement.scrollWidth);
check('B3 首页 390px 视口无横向溢出', homeW === 390, `scrollWidth=${homeW}`);

// Enter vault & test back handler returns to home
await page.click('#tabViewVault');
await page.waitForTimeout(350);
const rHome = await page.evaluate(BACK_HANDLER_JS);
await page.waitForTimeout(400);
check('B4 军械库按返回键回到总览首页', rHome === 'GO_HOME' && await page.evaluate(() => document.body.dataset.view === 'home'), `ret=${rHome}`);

// Go back to vault, test external source link -> plugin:opener|open_url IPC (not window.open / not navigation)
await page.click('#tabViewVault');
await page.waitForTimeout(400);
const firstHref = await page.locator('#mainStage a.source-link-btn[href^="http"]').first().getAttribute('href');
await page.locator('#mainStage a.source-link-btn[href^="http"]').first().tap();
await page.waitForTimeout(250);
const ipcAfterLink = await page.evaluate(() => window.__mockIpc.slice());
check('B5 手机端外链点击通过原生 opener IPC 打开系统浏览器（不经 window.open）',
  ipcAfterLink.length === 1 && ipcAfterLink[0].cmd === 'plugin:opener|open_url' && page.url().startsWith('file:'), JSON.stringify(ipcAfterLink));

// Source links width fit check on mobile
await page.evaluate(() => {
  const links = document.querySelectorAll('#mainStage a.source-link-btn');
  if (links.length) links[0].scrollIntoView({ block: 'center' });
});
await page.waitForTimeout(150);
const linkWidths = await page.evaluate(() => [...document.querySelectorAll('#mainStage a.source-link-btn')].slice(0, 8).map(a => { const r = a.getBoundingClientRect(); return { left: Math.round(r.left), right: Math.round(r.right) }; }));
check('B6 窄屏来源链接按钮均不超出屏幕右边界', linkWidths.every(x => x.left >= 0 && x.right <= 390), JSON.stringify(linkWidths.slice(0, 3)));
await page.screenshot({ path: path.join(outDir, 'android_source_links_390.png') });

// Mod card tap -> dialog opens -> back handler closes dialog via .close()
await page.locator('#slotModMatrix .mod-card:not(.mod-tier-empty)').first().tap({ position: { x: 25, y: 25 } });
await page.waitForTimeout(250);
const dlgOpen = await page.evaluate(() => !!document.querySelector('dialog[open]'));
const rDlg = await page.evaluate(BACK_HANDLER_JS);
await page.waitForTimeout(200);
check('B7 Mod 详情弹窗打开后按返回键只关弹窗、不退出页面',
  dlgOpen && rDlg === 'CLOSE_DIALOG' && await page.evaluate(() => document.querySelectorAll('dialog[open]').length === 0 && document.body.dataset.view === 'vault'), `ret=${rDlg}`);

// Mod wiki button uses opener IPC
await page.locator('#slotModMatrix .mod-card:not(.mod-tier-empty)').first().tap({ position: { x: 25, y: 25 } });
await page.waitForTimeout(200);
await page.click('dialog[open] .wiki82');
await page.waitForTimeout(200);
const lastIpc = await page.evaluate(() => window.__mockIpc[window.__mockIpc.length - 1]);
check('B8 Mod 详情「打开外部图鉴」走原生 opener IPC', lastIpc && lastIpc.cmd === 'plugin:opener|open_url' && /^https:\/\//.test(lastIpc.name || '') || await page.evaluate(() => { const i = window.__mockIpc.filter(x => x.cmd === 'plugin:opener|open_url'); return i.length === 2; }));
await page.evaluate(BACK_HANDLER_JS);

// Picker drawer in deck -> back closes drawer and releases inert
await page.keyboard.press('v');
await page.waitForTimeout(400);
await page.click('#loadoutDeckView [data-ld-action="open-picker"]');
await page.waitForTimeout(300);
const rPicker = await page.evaluate(BACK_HANDLER_JS);
await page.waitForTimeout(250);
const pickSt = await page.evaluate(() => ({
  open: document.getElementById('loadoutPickerBackdrop').classList.contains('open'),
  inert: document.getElementById('topbar').inert || document.getElementById('loadoutDeckView').inert,
}));
check('B9 联动台换装抽屉打开时按返回键关闭抽屉并释放背景 inert',
  rPicker === 'CLOSE_PICKER' && !pickSt.open && !pickSt.inert, JSON.stringify({ rPicker, pickSt }));

// Tools menu open -> back closes menu; tools menu backup -> save_text_download native command
await page.evaluate(() => { document.querySelector('.brand-home-btn')?.click(); });
await page.waitForTimeout(350);
await page.click('#more');
await page.waitForTimeout(150);
const rMenu = await page.evaluate(BACK_HANDLER_JS);
check('B10 工具菜单展开时按返回键收起菜单', rMenu === 'CLOSE_MENU' && await page.evaluate(() => document.getElementById('tools').hidden));

await page.click('#more');
await page.waitForTimeout(120);
await page.click('#backup82');
await page.waitForTimeout(1200);
const dlMock = await page.evaluate(() => ({
  ipc: window.__mockIpc.filter(x => x.cmd === 'save_text_download'),
  clip: window.__clipboardWrites.slice(),
  toast: document.getElementById('__tvNativeToast')?.textContent || '',
}));
const savedValid = await page.evaluate(() => {
  try {
    const o = JSON.parse(window.__lastSavedContent);
    return o.tvBackup === '8.3' && Array.isArray(o.builds) && o.builds.length === 89 && !!o.deckState?.slots;
  } catch (e) { return false; }
});
check('B11 手机端「完整备份」调用原生 save_text_download 写入文件而非 Blob 下载/剪贴板',
  dlMock.ipc.length === 1 && /^TennoVault_8\.\d+_Backup\.json$/.test(dlMock.ipc[0].name || '') && savedValid && dlMock.clip.length === 0, JSON.stringify({ count: dlMock.ipc.length, name: dlMock.ipc[0]?.name }));
check('B12 备份保存后弹出中文保存路径提示 Toast', dlMock.toast.includes('已保存到手机') && /^.*TennoVault_8\.\d+_Backup\.json.*$/s.test(dlMock.toast), dlMock.toast.slice(0, 80));

// Roundtrip restore via native file.text() bridge (works with Android WebView onShowFileChooser)
const backupLocal = path.join(outDir, 'android_saved_backup.json');
fs.writeFileSync(backupLocal, await page.evaluate(() => window.__lastSavedContent), 'utf-8');
await page.setInputFiles('#backupFile82', backupLocal);
await page.waitForTimeout(1200);
const restoredOk = await page.evaluate(() => {
  const s = JSON.parse(localStorage.getItem('tenno_build_vault_v6_5_1_u45_data') || 'null');
  return !!(s && s.builds && s.builds.length === 89);
});
check('B13 手机端备份恢复（文件选择 -> file.text() -> 确认框 -> 落盘）链路完整可用', restoredOk);

// Home on mobile returns BACKGROUND_APP when idle
await page.evaluate(() => { document.querySelector('.brand-home-btn')?.click(); });
await page.waitForTimeout(300);
const rIdle = await page.evaluate(BACK_HANDLER_JS);
check('B14 首页无弹窗时返回键返回 BACKGROUND_APP（原生退到后台）', rIdle === 'BACKGROUND_APP', `ret=${rIdle}`);

// Dirty edit guard safety: modify form -> back opens guard (does NOT discard), second back keeps editing
await page.click('#tabViewVault');
await page.waitForTimeout(250);
if (await page.evaluate(() => document.getElementById('actMore').hidden)) { await page.click('#tvMore'); await page.waitForTimeout(100); }
await page.click('#btnEditBuild');
await page.waitForTimeout(350);
await page.fill('#fSubtitle', '修改用于测试返回键保护');
await page.waitForTimeout(150);
const rDirty1 = await page.evaluate(BACK_HANDLER_JS);
await page.waitForTimeout(150);
const guardShown = await page.evaluate(() => document.getElementById('dirtyGuard').classList.contains('show'));
const rDirty2 = await page.evaluate(BACK_HANDLER_JS);
await page.waitForTimeout(150);
const stillEditing = await page.evaluate(() => document.getElementById('editModalBackdrop').classList.contains('open') && document.getElementById('fSubtitle').value === '修改用于测试返回键保护');
check('B17 编辑未保存时第一次返回只弹确认条不丢数据，第二次返回选继续编辑保留修改',
  rDirty1 === 'CANCEL_EDIT' && guardShown && rDirty2 === 'KEEP_EDITING' && stillEditing, JSON.stringify({ rDirty1, guardShown, rDirty2, stillEditing }));

// Axe on android views
const axeHome = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
check('B15 手机端首页 axe WCAG AA 无 critical/serious 违规', axeHome.violations.filter(v => ['critical', 'serious'].includes(v.impact)).length === 0, axeHome.violations.map(v => `${v.id}(${v.impact})`).join(',') || '0');

check('B16 全程 0 pageerror / console.error', errors.length === 0, JSON.stringify(errors.slice(0, 5)));

await browser.close();
console.log(`\nANDROID BRIDGE RESULT: ${pass} PASS / ${fail} FAIL`);
process.exit(fail ? 1 : 0);

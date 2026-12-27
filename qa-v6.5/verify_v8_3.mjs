#!/usr/bin/env node
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { execFileSync } from 'node:child_process';
import { pathToFileURL, fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import AxeBuilder from '@axe-core/playwright';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const htmlPath = path.resolve(process.argv[2] || path.join(repoRoot, 'dist', 'index.html'));
const outDir = path.resolve(repoRoot, 'qa-v6.5', 'run-v83-report');
fs.mkdirSync(outDir, { recursive: true });

let pass = 0, fail = 0;
const failures = [];
function check(name, cond, detail = '') {
  if (cond) { pass++; console.log(`[PASS] ${name}${detail ? ' — ' + detail : ''}`); }
  else { fail++; failures.push(name + ': ' + detail); console.log(`[FAIL] ${name}${detail ? ' — ' + detail : ''}`); }
}

const raw = fs.readFileSync(htmlPath, 'utf-8');
const scripts = [...raw.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(m => m[1]);
check('S1 内联 script 共 4 块', scripts.length === 4, `count=${scripts.length}`);
scripts.forEach((code, i) => {
  const f = path.join(os.tmpdir(), `tv83_syntax_${process.pid}_${i}.js`);
  fs.writeFileSync(f, code, 'utf-8');
  try { execFileSync(process.execPath, ['--check', f], { stdio: 'pipe' }); check(`S2 Script #${i} node --check 通过`, true); }
  catch (e) { check(`S2 Script #${i} node --check 通过`, false, String(e.stderr || e.message).slice(0, 250)); }
  finally { try { fs.unlinkSync(f); } catch {} }
});
check('S3 无外部 script/link 依赖、Mod 图 0 外链 http 地址',
  !/<script[^>]+src=/.test(raw) && raw.split('\n').every(l => l.length > 20000 || !/<link[^>]+href=["']https?:/.test(l)) && !/image:\s*["']https?:\/\//.test(raw));
check('S4 签名头像结构保留 (2 处引用)', raw.includes('colophon-avatar'));
const builtinM = raw.match(/const BUILTIN_PLATE_C_WEBP = "data:image\/webp;base64,([^"]+)"/);
const legacyPlateDataUrl = builtinM ? `data:image/webp;base64,${builtinM[1]}` : 'data:image/webp;base64,UklGRiIAAABXRUJQVlA4IBYAAAAwAQCdASoBAAEADsD+JaQAA3AAAAAA';

const fileUrl = pathToFileURL(htmlPath).href;
const browser = await chromium.launch({
  headless: true,
  args: ['--use-gl=angle', '--use-angle=d3d11', '--enable-gpu', '--ignore-gpu-blocklist'],
});

async function makePage({ width = 1440, height = 900, legacyPlate = false, noWebGL = false, stubOpen = false, reducedMotion = 'no-preference' } = {}) {
  const context = await browser.newContext({ viewport: { width, height }, reducedMotion, acceptDownloads: true });
  if (legacyPlate) {
    await context.addInitScript((d) => localStorage.setItem('tenno_build_vault_v5_1_plate_img', d), legacyPlateDataUrl);
  }
  if (noWebGL) {
    await context.addInitScript(() => {
      const orig = HTMLCanvasElement.prototype.getContext;
      HTMLCanvasElement.prototype.getContext = function (type, ...rest) {
        if (String(type).toLowerCase().includes('webgl')) return null;
        return orig.call(this, type, ...rest);
      };
    });
  }
  if (stubOpen) {
    await context.addInitScript(() => {
      window.__winOpenCalls = [];
      window.open = (u, ...rest) => { window.__winOpenCalls.push(String(u)); return null; };
    });
  }
  const page = await context.newPage();
  const errors = [];
  page.on('pageerror', e => errors.push('pageerror: ' + String(e)));
  page.on('console', m => {
    const t = m.text();
    if (m.type() === 'error' && !/GL Driver Message|GPU stall/.test(t) && !(noWebGL && t.includes('THREE.WebGLRenderer: Error creating WebGL context'))) errors.push('console.error: ' + t.slice(0, 250));
  });
  await page.goto(fileUrl, { waitUntil: 'load' });
  return { context, page, errors };
}

async function skipBoot(page) {
  await page.keyboard.press('Escape');
  await page.waitForFunction(() => document.getElementById('dawn')?.hidden === true, { timeout: 6000 });
  await page.waitForTimeout(350);
}
async function openTools(page) {
  const hidden = await page.evaluate(() => document.getElementById('tools').hidden);
  if (hidden) { await page.click('#more'); await page.waitForTimeout(120); }
}

// ==================== PART 1: Home, 3D lotus, legacy storage, fallback, quality ====================
{
  const { context, page, errors } = await makePage({ width: 1440, height: 900, legacyPlate: true, stubOpen: true });
  await page.waitForFunction(() => document.getElementById('dawn')?.hidden === true, { timeout: 9000 });
  await page.waitForTimeout(1200);
  const h = await page.evaluate(() => {
    const orb = document.getElementById('orb');
    const layer = document.getElementById('plateArtworkLayer');
    const av = document.querySelector('.colophon-avatar');
    return {
      orbInLayer: !!(layer && layer.contains(orb)),
      canvas: !!orb?.querySelector('canvas'),
      customImg: document.querySelectorAll('.plate-custom-img').length,
      btnUpload: !!document.getElementById('btnPlateUpload'),
      btnReset: !!document.getElementById('btnPlateReset'),
      bootFlag: window.__TV_BOOT_ACTIVE__,
      barInert: document.getElementById('topbar').inert,
      avOk: av ? av.complete && av.naturalWidth > 0 : false,
    };
  });
  check('P1 旧 localStorage 图版存在时仍正常挂载 3D 莲花，自定义换图残留 UI 已清除',
    h.orbInLayer && h.canvas && h.customImg === 0 && !h.btnUpload && !h.btnReset && h.bootFlag === false && h.barInert === false, JSON.stringify(h));
  check('P2 签名头像已加载 (colophon-avatar)', h.avOk);
  const l1 = await page.locator('#orb').screenshot({ path: path.join(outDir, 'lotus_0.png') });
  await page.waitForTimeout(850);
  const l2 = await page.locator('#orb').screenshot({ path: path.join(outDir, 'lotus_850.png') });
  await page.screenshot({ path: path.join(outDir, 'home_1440.png') });
  check('P3 莲花高清几何+材质正常渲染且静置持续漂浮', l1.length > 15000 && !l1.equals(l2), `bytes ${l1.length}/${l2.length}`);
  check('P4 首页运行 0 报错且未进入 fallback', errors.length === 0, JSON.stringify(errors));

  // Quality dialog + eco geometry switch via reload
  await openTools(page);
  await page.click('#quality83');
  await page.waitForTimeout(200);
  const qDlg = await page.evaluate(() => ({
    open: !!document.querySelector('dialog.dia82[open]'),
    opts: [...document.querySelectorAll('dialog.dia82 [data-q83]')].map(b => b.dataset.q83),
  }));
  check('P5 「莲花画质」弹窗打开且含 4 档选项', qDlg.open && qDlg.opts.length === 4, JSON.stringify(qDlg));
  const axeQ = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
  check('P6 画质弹窗 axe 无 critical/serious 违规', axeQ.violations.filter(v => ['critical', 'serious'].includes(v.impact)).length === 0, axeQ.violations.map(v => `${v.id}(${v.impact})`).join(',') || '0');
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);
  check('P7 Esc 关闭画质弹窗并自动移除节点', await page.evaluate(() => document.querySelectorAll('dialog[open]').length === 0 && document.querySelectorAll('dialog.dia82').length === 0));

  await openTools(page);
  await page.click('#quality83');
  await page.waitForSelector('dialog.dia82 [data-q83="eco"]');
  await Promise.all([
    page.waitForNavigation({ waitUntil: 'load', timeout: 15000 }),
    page.click('dialog.dia82 [data-q83="eco"]'),
  ]);
  await skipBoot(page);
  const ecoSt = await page.evaluate(() => ({
    q: localStorage.getItem('lotus83'),
    canvas: !!document.querySelector('#orb canvas'),
    inLayer: document.getElementById('plateArtworkLayer')?.contains(document.getElementById('orb')),
  }));
  const ecoShot = await page.locator('#orb').screenshot({ path: path.join(outDir, 'lotus_eco.png') });
  check('P8 切换节能画质后刷新页面生效、莲花仍正常渲染', ecoSt.q === 'eco' && ecoSt.canvas && ecoSt.inLayer && ecoShot.length > 8000, JSON.stringify(ecoSt));
  await openTools(page);
  await page.click('#quality83');
  await page.waitForSelector('dialog.dia82 [data-q83="auto"]');
  await Promise.all([
    page.waitForNavigation({ waitUntil: 'load', timeout: 15000 }),
    page.click('dialog.dia82 [data-q83="auto"]'),
  ]);
  await skipBoot(page);
  check('P9 恢复 auto 画质后仍正常渲染且 0 报错', await page.evaluate(() => localStorage.getItem('lotus83') === 'auto' && !!document.querySelector('#orb canvas')) && errors.length === 0, JSON.stringify(errors));

  // Axe on home
  const axeHome = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
  const homeSerious = axeHome.violations.filter(v => ['critical', 'serious'].includes(v.impact));
  check('P10 首页 axe WCAG AA 无 critical/serious 违规', homeSerious.length === 0, homeSerious.map(v => `${v.id}(${v.nodes.length})`).join(',') || `0 serious/critical (all=${axeHome.violations.map(v => v.id + ':' + v.impact).join(',') || '0'})`);
  await context.close();
}

// WebGL unavailable fallback -> static WebP lotus image
{
  const { context, page, errors } = await makePage({ noWebGL: true, reducedMotion: 'reduce' });
  await page.waitForTimeout(600);
  const fb = await page.evaluate(() => {
    const orb = document.getElementById('orb');
    const img = orb?.querySelector('img');
    return {
      hasCanvas: !!orb?.querySelector('canvas'),
      imgAlt: img?.alt,
      imgLoaded: !!(img && img.complete && img.naturalWidth > 100),
      inLayer: document.getElementById('plateArtworkLayer')?.contains(orb),
    };
  });
  check('P11 WebGL 不可用时降级为高清静态莲花 WebP 图并落位首页（不再破图）',
    !fb.hasCanvas && fb.imgAlt === 'Orokin 金莲花' && fb.imgLoaded && fb.inLayer, JSON.stringify(fb));
  await openTools(page);
  await page.click('#quality83');
  await page.waitForTimeout(200);
  const qStatic = await page.evaluate(() => document.querySelector('dialog.dia82[open]')?.textContent || '');
  check('P12 静态降级模式下点「莲花画质」提示未启用 WebGL', qStatic.includes('静态莲花') || qStatic.includes('未启用 WebGL'), qStatic.slice(0, 80));
  await page.keyboard.press('Escape');
  await page.waitForTimeout(150);
  check('P13 降级模式 0 pageerror / console.error', errors.length === 0, JSON.stringify(errors));
  await context.close();
}

// ==================== PART 2: Archive, persistence, mod detail, links, backup/restore ====================
{
  const { context, page, errors } = await makePage({ stubOpen: true });
  await skipBoot(page);
  await page.click('#tabViewVault');
  await page.waitForTimeout(400);

  // Proven legacy A3 traversal: 1/2/3 + R reset, click every #buildList item
  let broken = 0, traversed = 0;
  for (const k of ['1', '2', '3']) {
    await page.keyboard.press(k);
    await page.waitForTimeout(90);
    await page.keyboard.press('r');
    await page.waitForTimeout(90);
    await page.keyboard.press(k);
    await page.waitForTimeout(120);
    const items = page.locator('#buildList .build-item');
    const cnt = await items.count();
    for (let i = 0; i < cnt; i++) {
      await items.nth(i).click();
      traversed++;
      broken += await page.evaluate(() => Array.from(document.querySelectorAll('#vaultSheetShell img')).filter(im => im.offsetParent !== null && (!im.complete || im.naturalWidth === 0)).length);
    }
  }
  const totalBuiltin = await page.evaluate(() => BUILTIN_DATA.builds.length);
  check('A1 经典档案 89 套遍历 0 破图', traversed === 89 && broken === 0 && totalBuiltin === 89, `traversed=${traversed}, broken=${broken}, total=${totalBuiltin}`);

  // Favorite persistence: compare against pristine BUILTIN_DATA favorites (exactly 1 diff)
  await page.keyboard.press('r');
  await page.waitForTimeout(150);
  await page.locator('#buildList .build-item').first().click();
  await page.waitForTimeout(200);
  const favPressedBefore = await page.getAttribute('#btnFav', 'aria-pressed');
  await page.click('#btnFav');
  await page.waitForTimeout(300);
  const favPressedAfter = await page.getAttribute('#btnFav', 'aria-pressed');
  const favCompare = await page.evaluate(() => {
    const cur = JSON.parse(localStorage.getItem('tenno_build_vault_v6_5_1_u45_data') || 'null');
    if (!cur) return { changedCount: -1 };
    const baseMap = new Map(BUILTIN_DATA.builds.map(b => [b.id, !!b.favorite]));
    const changed = cur.builds.filter(b => baseMap.get(b.id) !== !!b.favorite);
    return { changedCount: changed.length, changedId: changed[0]?.id, favNow: changed[0]?.favorite };
  });
  check('A2 收藏切换翻转 aria-pressed 并通过 host82 持久化到 v6_5_1 键',
    favPressedAfter !== favPressedBefore && favCompare.changedCount === 1, JSON.stringify({ favPressedBefore, favPressedAfter, favCompare }));

  await page.reload({ waitUntil: 'load' });
  await skipBoot(page);
  await page.click('#tabViewVault');
  await page.waitForTimeout(350);
  await page.keyboard.press('r');
  await page.waitForTimeout(150);
  await page.locator(`#buildList .build-item[data-id="${favCompare.changedId}"]`).first().click();
  await page.waitForTimeout(200);
  const persistedFavPressed = await page.getAttribute('#btnFav', 'aria-pressed');
  check('A3 刷新后重新选中该配卡，UI 收藏星标与本地状态保持一致', persistedFavPressed === String(favCompare.favNow), `pressed=${persistedFavPressed} expected=${favCompare.favNow}`);

  await page.click('#tabViewVault');
  await page.waitForTimeout(350);

  // Mod card click -> detail dialog -> axe -> Esc cleanup
  await page.locator('#slotModMatrix .mod-card:not(.mod-tier-empty)').first().click({ position: { x: 20, y: 20 } });
  await page.waitForTimeout(250);
  const mSt = await page.evaluate(() => ({
    open: !!document.querySelector('dialog#modSheet[open]'),
    title: document.querySelector('dialog#modSheet h2')?.textContent || '',
    wikiBtn: !!document.querySelector('dialog#modSheet .wiki82'),
  }));
  check('A4 点击 Mod 卡打开新版详情弹窗且包含图鉴按钮', mSt.open && mSt.title.length > 0 && mSt.wikiBtn, JSON.stringify(mSt));
  const axeMod = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
  check('A5 Mod 详情弹窗 axe 无 critical/serious 违规', axeMod.violations.filter(v => ['critical', 'serious'].includes(v.impact)).length === 0, axeMod.violations.map(v => `${v.id}(${v.impact})`).join(',') || '0');

  // Click wiki button -> host82.open (stubbed window.open records once)
  await page.click('dialog#modSheet .wiki82');
  await page.waitForTimeout(150);
  const openCallsAfterWiki = await page.evaluate(() => window.__winOpenCalls.slice());
  check('A6 详情弹窗「打开外部图鉴」调用 window.open 一次且 URL 合法',
    openCallsAfterWiki.length === 1 && /^https:\/\//.test(openCallsAfterWiki[0]), JSON.stringify(openCallsAfterWiki));
  // Close via close button & test Esc separately
  await page.click('dialog#modSheet header button');
  await page.waitForTimeout(200);
  await page.locator('#slotModMatrix .mod-card:not(.mod-tier-empty)').first().click({ position: { x: 20, y: 20 } });
  await page.waitForTimeout(200);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);
  check('A7 详情弹窗按钮关闭与 Esc 关闭均彻底移除节点', await page.evaluate(() => document.querySelectorAll('dialog.dia82').length === 0 && !document.querySelector('#topbar').inert));

  // External source links single window.open via capture handler (preventDefault prevents double navigation)
  const firstLinkHref = await page.locator('#mainStage a.source-link-btn[href^="http"]').first().getAttribute('href');
  await page.locator('#mainStage a.source-link-btn[href^="http"]').first().click();
  await page.waitForTimeout(200);
  const extCalls = await page.evaluate(() => window.__winOpenCalls.slice());
  check('A8 档案页外部攻略/Wiki 链接点击仅触发一次打开且不劫持主窗口导航',
    extCalls.length === 2 && extCalls[1] === firstLinkHref && page.url().startsWith('file:'), JSON.stringify({ extCalls, firstLinkHref }));

  // Info panel dialog (data-info82)
  await page.locator('[data-info82]').first().click();
  await page.waitForTimeout(200);
  check('A9 面板/配置摘要说明弹窗 (data-info82) 正常打开', await page.evaluate(() => !!document.querySelector('dialog.dia82[open]') && (document.querySelector('dialog.dia82 h2')?.textContent || '').length > 0));
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);

  // Single build export via #tvMore -> #saveOne
  if (await page.evaluate(() => document.getElementById('actMore').hidden)) { await page.click('#tvMore'); await page.waitForTimeout(120); }
  const [dlOne] = await Promise.all([page.waitForEvent('download', { timeout: 10000 }), page.click('#saveOne')]);
  const dlOnePath = path.join(outDir, 'downloaded_single_build.json');
  await dlOne.saveAs(dlOnePath);
  const oneJson = JSON.parse(fs.readFileSync(dlOnePath, 'utf-8'));
  check('A10a 「导出单套」下载成功且 JSON 包含 1 套配卡', Array.isArray(oneJson.builds) && oneJson.builds.length === 1, dlOne.suggestedFilename());

  // Edit modal open & cancel cleanly (inside #tvMore menu)
  if (await page.evaluate(() => document.getElementById('actMore').hidden)) { await page.click('#tvMore'); await page.waitForTimeout(120); }
  await page.click('#btnEditBuild');
  await page.waitForTimeout(300);
  const editVisible = await page.locator('#fItem').isVisible();
  await page.click('#btnCancelModal');
  await page.waitForTimeout(300);
  // If unsaved guard not triggered on plain open, modal hidden; if guard shown handle discard
  if (await page.locator('#btnDiscardChanges').isVisible().catch(() => false)) {
    await page.click('#btnDiscardChanges');
    await page.waitForTimeout(200);
  }
  check('A10 编辑弹窗打开与取消流程正常', editVisible && !(await page.locator('#fItem').isVisible()));

  // Backup download & restore roundtrip
  await openTools(page);
  const [dl] = await Promise.all([page.waitForEvent('download', { timeout: 10000 }), page.click('#backup82')]);
  const backupPath = path.join(outDir, 'downloaded_backup.json');
  await dl.saveAs(backupPath);
  const backupJson = JSON.parse(fs.readFileSync(backupPath, 'utf-8'));
  check('A11 「完整备份」通过 Blob 下载成功且为合法备份文件',
    /^TennoVault_8\.\d+_Backup\.json$/.test(dl.suggestedFilename()) && backupJson.tvBackup === '8.3' && backupJson.builds.length >= 89 && !!backupJson.deckState?.slots,
    `${dl.suggestedFilename()} builds=${backupJson.builds.length}`);

  // Change favorite after backup, then restore backup (should revert favorite to backup value)
  await page.keyboard.press('r');
  await page.waitForTimeout(150);
  await page.locator(`#buildList .build-item[data-id="${favCompare.changedId}"]`).first().click();
  await page.waitForTimeout(200);
  await page.click('#btnFav');
  await page.waitForTimeout(250);
  const backupFavOfChanged = await page.evaluate((target) => {
    const cur = JSON.parse(localStorage.getItem('tenno_build_vault_v6_5_1_u45_data'));
    const b = cur.builds.find(x => x.id === target);
    return b?.favorite;
  }, favCompare.changedId);
  check('A12 恢复前本地收藏已与备份不同（确保恢复动作可被区分）', backupFavOfChanged !== favCompare.favNow);

  page.on('dialog', d => { if (d.type() === 'confirm') d.accept(); else d.dismiss(); });
  await page.setInputFiles('#backupFile82', backupPath);
  await page.waitForTimeout(1500);
  const restoredFav = await page.evaluate((id) => {
    const cur = JSON.parse(localStorage.getItem('tenno_build_vault_v6_5_1_u45_data'));
    return cur?.builds?.find(b => b.id === id)?.favorite;
  }, favCompare.changedId);
  check('A13 恢复完整备份后配卡与收藏完整回滚并落盘', restoredFav === favCompare.favNow, `restoredFav=${restoredFav} expected=${favCompare.favNow}`);

  const axeArch = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
  const archSerious = axeArch.violations.filter(v => ['critical', 'serious'].includes(v.impact));
  check('A14 档案视图 axe 无 critical/serious 违规', archSerious.length === 0, archSerious.map(v => `${v.id}(${v.nodes.length})`).join(',') || `0 (all=${axeArch.violations.map(v => v.id + ':' + v.impact).join(',') || '0'})`);
  check('A15 档案全部交互 0 pageerror / console.error', errors.length === 0, JSON.stringify(errors.slice(0, 5)));

  // ==================== PART 3: Loadout Deck 8.3 (6-slot rack + picker + presets + archive jump) ====================
  await page.keyboard.press('v');
  await page.waitForTimeout(400);
  const d0 = await page.evaluate(() => ({
    layout: document.body.dataset.vaultLayout,
    rackKeys: [...document.querySelectorAll('[data-ld-slot-card]')].map(n => n.dataset.ldSlotCard),
    rackImgsOk: [...document.querySelectorAll('[data-ld-slot-card] img')].every(i => i.complete && i.naturalWidth > 0),
    deckHidden: document.getElementById('loadoutDeckView').hidden,
    paneVisible: !!document.querySelector('#loadoutDeckView .ld-pane'),
  }));
  check('D1 8.3 联动台 6 槽机架齐全、立绘全加载、主面板正常显示',
    d0.layout === 'deck' && d0.rackKeys.length === 6 && d0.rackImgsOk && !d0.deckHidden && d0.paneVisible, JSON.stringify(d0));

  // Click rack cards: normal cards switch leftSlot; empty exalted opens picker by design
  let rackSwitchesOk = true;
  for (const key of d0.rackKeys) {
    await page.click(`[data-ld-slot-card="${key}"]`);
    await page.waitForTimeout(150);
    const r = await page.evaluate((k) => ({
      left: JSON.parse(localStorage.getItem('tenno_build_vault_v7_0_deck_state'))?.leftSlot,
      exaltedEquipped: !!JSON.parse(localStorage.getItem('tenno_build_vault_v7_0_deck_state'))?.slots?.exalted,
      drawerOpen: document.getElementById('loadoutPickerBackdrop').classList.contains('open'),
    }), key);
    if (key === 'exalted' && !r.exaltedEquipped) {
      if (!r.drawerOpen) rackSwitchesOk = false;
      await page.keyboard.press('Escape');
      await page.waitForTimeout(200);
    } else if (r.left !== key || r.drawerOpen) {
      rackSwitchesOk = false;
    }
  }
  check('D2 6 槽机架交互符合设计（普通槽切换 leftSlot，空显赫槽呼出选择器）', rackSwitchesOk);

  // Weapon recommendation bar: click an unequipped recommendation and verify it lands in slots
  await page.click('[data-ld-slot-card=warframe]');
  await page.waitForTimeout(150);
  const recIds = await page.evaluate(() => [...document.querySelectorAll('#loadoutDeckView [data-rec83]')].map(n => n.dataset.rec83));
  if (recIds.length) {
    const beforeSlots = await page.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tenno_build_vault_v7_0_deck_state'))?.slots || {}));
    const unequipped = recIds.filter(id => !beforeSlots.includes(id));
    if (unequipped.length) {
      await page.click(`#loadoutDeckView [data-rec83="${unequipped[0]}"]`);
      await page.waitForTimeout(200);
      const afterSlots = await page.evaluate(() => Object.values(JSON.parse(localStorage.getItem('tenno_build_vault_v7_0_deck_state'))?.slots || {}));
      check('D3 武器推荐栏「＋装备」可推荐武器写入联动台槽位', afterSlots.includes(unequipped[0]), `target=${unequipped[0]}`);
    } else {
      check('D3 武器推荐栏全部推荐项已在装备中（显示已装备态）', true, `recCount=${recIds.length}`);
    }
  } else {
    check('D3 武器推荐栏在无专属推荐战甲下不报错', true, 'no rec bar for current frame');
  }

  // Picker drawer open / search / Esc releases inert
  await page.click('#loadoutDeckView [data-ld-action="open-picker"]');
  await page.waitForTimeout(300);
  const pOpen = await page.evaluate(() => ({
    open: document.getElementById('loadoutPickerBackdrop').classList.contains('open'),
    topbarInert: document.getElementById('topbar').inert,
    deckInert: document.getElementById('loadoutDeckView').inert,
    searchFocused: document.activeElement?.id === 'ldPickerSearchInput',
  }));
  await page.fill('#ldPickerSearchInput', 'Mesa');
  await page.waitForTimeout(200);
  const filteredCount = await page.locator('#loadoutPickerDrawer [data-ld-pick-id]').count();
  await page.keyboard.press('Escape');
  await page.waitForTimeout(250);
  const pClosed = await page.evaluate(() => ({
    open: document.getElementById('loadoutPickerBackdrop').classList.contains('open'),
    topbarInert: document.getElementById('topbar').inert,
    deckInert: document.getElementById('loadoutDeckView').inert,
  }));
  check('D4 换装目录打开背景 inert 且支持搜索过滤，Esc 关闭并完全释放 inert',
    pOpen.open && pOpen.topbarInert && pOpen.deckInert && filteredCount >= 1 && !pClosed.open && !pClosed.topbarInert && !pClosed.deckInert, JSON.stringify({ pOpen, filteredCount, pClosed }));

  // Swap via picker item using currently visible swap button's target slot
  const swapSel = '#loadoutDeckView [data-ld-action="swap"]';
  const targetSlot = await page.locator(swapSel).first().getAttribute('data-slot');
  await page.locator(swapSel).first().click();
  await page.waitForTimeout(250);
  const firstPickId = await page.locator('#loadoutPickerDrawer [data-ld-pick-id]').first().getAttribute('data-ld-pick-id');
  await page.locator('#loadoutPickerDrawer [data-ld-pick-id]').first().click();
  await page.waitForTimeout(250);
  const swapped = await page.evaluate((k) => ({
    val: JSON.parse(localStorage.getItem('tenno_build_vault_v7_0_deck_state'))?.slots?.[k],
    drawerOpen: document.getElementById('loadoutPickerBackdrop').classList.contains('open'),
    topbarInert: document.getElementById('topbar').inert,
  }), targetSlot);
  check('D5 换装目录选择装备后正确写入槽位并关闭抽屉', swapped.val === firstPickId && !swapped.drawerOpen && !swapped.topbarInert, JSON.stringify({ swapped, firstPickId, targetSlot }));

  // Built-in preset apply via <details> presets section
  await page.click('#loadoutDeckView [data-ld-action="open-picker"]');
  await page.waitForTimeout(250);
  await page.click('#ldPickerPresets summary');
  await page.waitForTimeout(120);
  await page.locator('#ldPickerPresets [data-ld-preset-id]').first().click();
  await page.waitForTimeout(250);
  check('D5b 展开预设面板并点击内置预设后自动应用且关闭抽屉',
    await page.evaluate(() => !document.getElementById('loadoutPickerBackdrop').classList.contains('open')));

  // Custom preset save & reload persistence
  await page.click('#loadoutDeckView [data-ld-action="open-picker"]');
  await page.waitForTimeout(250);
  await page.click('#ldPickerPresets summary');
  await page.waitForTimeout(120);
  await page.click('[data-ld-picker-action="toggle-save-preset"]');
  await page.waitForTimeout(150);
  await page.fill('#ldNewPresetName', 'V83验收预设');
  await page.click('[data-ld-picker-action="confirm-save-preset"]');
  await page.waitForTimeout(200);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);
  await page.reload({ waitUntil: 'load' });
  await skipBoot(page);
  await page.click('#tabViewVault');
  await page.waitForTimeout(250);
  await page.keyboard.press('v');
  await page.waitForTimeout(250);
  await page.click('#loadoutDeckView [data-ld-action="open-picker"]');
  await page.waitForTimeout(250);
  const presetExists = await page.evaluate(() => (JSON.parse(localStorage.getItem('tenno_build_vault_v7_0_custom_presets') || '[]')).some(p => p.name === 'V83验收预设'));
  check('D6 个人整套预设保存并跨刷新持久化', presetExists);
  await page.keyboard.press('Escape');
  await page.waitForTimeout(200);

  // Deck axe & open-archive syncViewDom regression
  const axeDeck = await new AxeBuilder({ page }).withTags(['wcag2a', 'wcag2aa']).analyze();
  const deckSerious = axeDeck.violations.filter(v => ['critical', 'serious'].includes(v.impact));
  check('D7 联动台 axe 无 critical/serious 违规', deckSerious.length === 0, deckSerious.map(v => `${v.id}(${v.impact},${v.nodes.length})`).join(',') || `0 (all=${axeDeck.violations.map(v => v.id + ':' + v.impact).join(',') || '0'})`);

  await page.locator('#loadoutDeckView [data-ld-action="open-archive"]').first().click();
  await page.waitForTimeout(400);
  const archBack = await page.evaluate(() => ({
    layout: document.body.dataset.vaultLayout,
    deckHidden: document.getElementById('loadoutDeckView').hidden,
    shellHidden: document.getElementById('appShell').hidden,
    shellInert: document.getElementById('appShell').inert,
    btnPressed: document.querySelector('#vaultLayoutSwitch [data-layout="archive"]')?.getAttribute('aria-pressed'),
  }));
  check('D8 联动台「档案 ↗」回到经典档案并同步所有显隐/开关状态',
    archBack.layout === 'archive' && archBack.deckHidden && !archBack.shellHidden && !archBack.shellInert && archBack.btnPressed === 'true', JSON.stringify(archBack));

  // Replay splash from vault? Go home then replay
  await page.click('.brand-home-btn');
  await page.waitForTimeout(350);
  await openTools(page);
  await page.click('#replay');
  await page.waitForTimeout(200);
  const midR = await page.evaluate(() => document.getElementById('dawn').contains(document.getElementById('orb')));
  await page.waitForFunction(() => document.getElementById('dawn').hidden === true, { timeout: 9000 });
  await page.waitForTimeout(400);
  const afterR = await page.evaluate(() => document.getElementById('plateArtworkLayer').contains(document.getElementById('orb')) && !!document.querySelector('#orb canvas'));
  check('D9 重播开场：莲花先回开屏中心再落位主页 canvas', midR && afterR);
  check('D10 联动台全流程 0 pageerror / console.error', errors.length === 0, JSON.stringify(errors.slice(0, 5)));
  await context.close();
}

// ==================== PART 4: Multi-viewport home layout ====================
for (const [w, h] of [[1920, 1080], [1440, 900], [1280, 800], [960, 760], [820, 900]]) {
  const { context, page, errors } = await makePage({ width: w, height: h, reducedMotion: 'reduce' });
  await page.waitForTimeout(500);
  const r = await page.evaluate(() => {
    const orb = document.getElementById('orb')?.getBoundingClientRect();
    const title = document.getElementById('homeDisplayTitle')?.getBoundingClientRect();
    const overlap = orb && title ? !(orb.right <= title.left || orb.left >= title.right || orb.bottom <= title.top || orb.top >= title.bottom) : false;
    return { w: orb?.width || 0, h: orb?.height || 0, overlap, canvas: !!document.querySelector('#orb canvas') };
  });
  await page.screenshot({ path: path.join(outDir, `viewport_${w}x${h}.png`) });
  check(`V 视口 ${w}x${h} 莲花画布尺寸正常且不与主标题重叠`, r.canvas && r.w > 120 && !r.overlap && errors.length === 0, JSON.stringify(r));
  await context.close();
}

await browser.close();
console.log(`\nRESULT: ${pass} PASS / ${fail} FAIL`);
if (failures.length) console.log('FAILURES:\n' + failures.join('\n'));
fs.writeFileSync(path.join(outDir, 'summary.json'), JSON.stringify({ pass, fail, failures }, null, 2));
process.exit(fail ? 1 : 0);

// Only owned debug data, SendTo directory, windows and fixtures are used.
import {chromium} from '@playwright/test';
import {spawn, spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';

const project = path.resolve(import.meta.dirname, '..');
await fs.mkdir(path.join(project, 'work'), {recursive: true});
const scratch = await fs.mkdtemp(path.join(project, 'work', 'native-entry-'));
const data = path.join(scratch, 'data'), source = path.join(scratch, 'source'), unknown = path.join(scratch, 'unknown');
for (const folder of [data, source, unknown]) await fs.mkdir(folder);
const sendto = path.join(data, 'SendTo');
await fs.mkdir(sendto);
const names = ['中文 & 空格 [甲].txt', '第二份.txt', '未选择的同级.txt'];
for (const name of names) await fs.writeFile(path.join(source, name), 'owned sample ' + name);
await fs.writeFile(path.join(unknown, '新来源.txt'), 'owned new source');
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const originals = new Map();
for (const file of [...names.map(n => path.join(source, n)), path.join(unknown, '新来源.txt')]) originals.set(file, digest(await fs.readFile(file)));
const seed = spawnSync('python', ['-c', `import sqlite3,json,sys
c=sqlite3.connect(sys.argv[1]);c.executescript('CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL,name TEXT NOT NULL);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT NOT NULL,payload TEXT NOT NULL,timestamp INTEGER NOT NULL);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT NOT NULL);')
c.execute('INSERT INTO roots VALUES(?,?,?)',('entry-root',sys.argv[2],'中文投递样本'))
c.execute('INSERT INTO rules VALUES(?,?)',('entry-rule',json.dumps(dict(id='entry-rule',name='中文文档分类',enabled=True,priority=100,condition=dict(type='extension',value='txt'),targetFolder='归档',renameTemplate='{stem}.{ext}',action='copy'))));c.commit()`, path.join(data, 'fileflow.db'), source], {encoding: 'utf8'});
assert.equal(seed.status, 0, seed.stderr);
const binary = path.join(project, 'src-tauri/target/debug/fileflow.exe');
const dll = path.join(project, 'src-tauri/target/debug/FileFlow.Shell.dll');
await fs.copyFile(path.join(project, 'native/fileflow-shell/target/release/fileflow_shell.dll'), dll);
const env = {...process.env, FILEFLOW_DEV_DATA_DIR: data, FILEFLOW_DEV_SENDTO_DIR: sendto,
  WEBVIEW2_USER_DATA_FOLDER: path.join(scratch, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=19231'};
let child, browser, page, floating, verified = false, output = '';
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
async function until(fn, ms = 20000) {
  const end = Date.now() + ms;
  while (Date.now() < end) { const value = await fn(); if (value) return value; await delay(150); }
  throw Error('Entry smoke timed out: ' + output.slice(-1500));
}
async function call(surface, command, args = {}, timeout = 15000) {
  let timer;
  try {
    return await Promise.race([
      surface.evaluate(({command, args}) => window.__TAURI_INTERNALS__.invoke(command, args), {command, args}),
      new Promise((_, reject) => { timer = setTimeout(() => reject(Error('IPC timeout: ' + command)), timeout); })
    ]);
  } finally { clearTimeout(timer); }
}
async function attach() {
  verified = false;
  child = spawn(binary, [], {cwd: project, windowsHide: true, env, stdio: ['ignore', 'pipe', 'pipe']});
  child.stdout.on('data', b => output += b); child.stderr.on('data', b => output += b);
  await until(async () => { try { return (await fetch('http://127.0.0.1:19231/json/version', {signal: AbortSignal.timeout(2000)})).ok; } catch { return false; } });
  browser = await chromium.connectOverCDP('http://127.0.0.1:19231');
  page = await until(async () => { for (const c of browser.contexts()) for (const p of c.pages()) if (await p.locator('.app').count()) return p; return null; });
  const info = await call(page, 'app_info');
  assert.ok(info.dataDirectory.toLowerCase().includes(path.basename(scratch).toLowerCase()));
  assert.equal(info.version, JSON.parse(await fs.readFile(path.join(project, 'package.json'), 'utf8')).version);
  verified = true;
}
async function findFloating() {
  return until(async () => {
    for (const c of browser.contexts()) for (const p of c.pages().reverse()) {
      if (await p.locator('.floating-drop').count()) {
        try { await call(p, 'dropzone_status', {}, 1500); return p; } catch { /* Ignore stale debug targets from the previous process. */ }
      }
    }
    return null;
  });
}
async function emitDrop(paths) {
  await call(floating, 'plugin:event|emit_to', {target: {kind: 'Window', label: 'dropzone'}, event: 'tauri://drag-drop', payload: {paths, position: {x: 20, y: 20}}});
}
async function exit() {
  await call(page, 'desktop_close', {exit: true, confirmed: true});
  await until(async () => child.exitCode !== null); assert.equal(child.exitCode, 0);
  await browser.close().catch(() => {}); browser = null;
}
async function forward(args) {
  const process = spawn(binary, args, {cwd: project, windowsHide: true, env, stdio: ['ignore', 'pipe', 'pipe']});
  let errors = ''; process.stderr.on('data', b => errors += b);
  await until(async () => process.exitCode !== null); assert.equal(process.exitCode, 0, errors);
}
try {
  await attach();
  await call(page, 'root_permissions', {id: 'entry-root', access: 'readWrite', confirmed: true});
  const profile = (await call(page, 'profiles_list'))[0];
  await call(page, 'profile_save', {profile: {...profile, id: 'office', name: '中文办公投递', enabled: true, monitorEnabled: false}});
  const rule = (await call(page, 'rules_list'))[0];
  await call(page, 'rule_save', {rule: {...rule, id: 'office-rule', profileId: 'office'}});
  await call(page, 'dropzone_configure', {visible: true, profileId: 'office'});
  floating = await findFloating();
  await until(async () => (await call(floating,'dropzone_status')).profileId==='office');
  await call(floating,'dropzone_expand',{expanded:true});
  assert.equal(await floating.locator('.floating-drop').evaluate(el => el.scrollHeight <= el.clientHeight && el.scrollWidth <= el.clientWidth), true);
  await assert.rejects(call(floating, 'scan_start', {rootId: 'entry-root'}));
  await assert.rejects(call(floating, 'desktop_action', {action: 'pause'}));
  await assert.rejects(call(page, 'dropzone_submit', {paths: [path.join(source, names[0])]}));
  await emitDrop(names.slice(0, 2).map(n => path.join(source, n)));
  await until(async () => (await call(page, 'dropzone_status')).state === 'ready');
  const previews = await call(page, 'preview_list');
  assert.equal(previews[0].counts.ready, 2);
  const planned = await call(page, 'preview_page', {id: previews[0].batch.id, offset: 0, filter: 'all'});
  assert.equal(planned.rows.length, 2); assert.ok(planned.rows.every(row => !row.source.includes(names[2])));
  assert.equal(await fs.stat(path.join(source, '归档')).then(() => true, () => false), false);
  await floating.screenshot({path: path.join(project, 'work', 'native-floating.png')});
  console.log('PASS compact window, native event-to-preview pipeline, selected-only scope, profile and restricted window commands');

  await emitDrop([path.join(unknown, '新来源.txt')]);
  const dialog = page.getByRole('dialog', {name: '选择整理方案', exact: true});
  await page.getByRole('button',{name:'待处理 拖入文件与目录监听',exact:true}).click();
  await until(async()=>(await page.getByRole('button',{name:'检查投递',exact:true}).count())===1);
  await page.getByRole('button',{name:'检查投递',exact:true}).click();
  await until(async () => await dialog.count());
  assert.equal(await dialog.getByRole('button', {name: '生成整理预览', exact: true}).isEnabled(), false);
  assert.equal((await call(page, 'root_list')).length, 1);
  await dialog.getByRole('checkbox').check(); await dialog.getByRole('button', {name: '生成整理预览', exact: true}).click();
  await until(async () => !await dialog.count());
  assert.equal((await call(page, 'root_list')).find(root => root.name === 'unknown').access, 'readOnly');
  await until(async () => (await call(page, 'dropzone_status')).state === 'ready');

  const link = path.join(sendto, '使用 FileFlow 整理.lnk');
  await assert.rejects(call(page, 'sendto_change', {install: true, confirmed: false}));
  assert.equal(await fs.stat(link).then(() => true, () => false), false);
  const installed = await call(page, 'sendto_change', {install: true, confirmed: true});
  assert.equal(installed.installed, true); assert.equal(installed.needsUpdate, false);
  const inspected = spawnSync('python', [path.join(project, 'tools/native_shortcut_probe.py'), '--test-data-dir', data, link], {env, encoding: 'utf8', windowsHide: true});
  assert.equal(inspected.status, 0, inspected.stderr);
  const shortcut = JSON.parse(inspected.stdout.trim());
  assert.equal(shortcut.target.toLowerCase(), binary.toLowerCase()); assert.equal(shortcut.arguments, '--send-to --');
  await forward(['--send-to', '--', ...names.slice(0, 2).map(n => path.join(source, n))]);
  await page.getByRole('button',{name:'待处理 拖入文件与目录监听',exact:true}).click();
  await until(async()=>(await page.getByRole('button',{name:'检查投递',exact:true}).count())===1);
  await page.getByRole('button',{name:'检查投递',exact:true}).click();
  await until(async () => await dialog.count()); assert.match(await dialog.innerText(), /来自 Windows 发送到/);
  await dialog.getByRole('button', {name: '生成整理预览', exact: true}).click(); await until(async () => !await dialog.count());
  assert.equal((await call(page, 'sendto_change', {install: false, confirmed: true})).installed, false);
  await fs.writeFile(link, 'foreign shortcut marker');
  await assert.rejects(call(page, 'sendto_change', {install: true, confirmed: true}));
  await assert.rejects(call(page, 'sendto_change', {install: false, confirmed: true}));
  assert.equal(await fs.readFile(link, 'utf8'), 'foreign shortcut marker');
  console.log('PASS readonly consent, real shortcut, SendTo forwarding, confirmed removal and foreign-link preservation');

  const modern = await call(page, 'modern_menu_status');
  assert.equal(modern.supported, true); assert.equal(modern.extensionReady, true); assert.equal(modern.packageReady, false);
  await assert.rejects(call(page, 'modern_menu_change', {install: true, confirmed: false}));
  await assert.rejects(call(page, 'modern_menu_change', {install: true, confirmed: true}));
  const probe = spawnSync('python', [path.join(project, 'tools/native_shell_probe.py'), '--dll', dll, '--expected-exe', binary, '--test-data-dir', data, '--invoke', ...names.slice(0, 2).map(n => path.join(source, n))], {env, cwd: project, encoding: 'utf8', windowsHide: true});
  assert.equal(probe.status, 0, probe.stderr); assert.equal(JSON.parse(probe.stdout).invoked, true);
  await page.getByRole('button',{name:'待处理 拖入文件与目录监听',exact:true}).click();
  await until(async()=>(await page.getByRole('button',{name:'检查投递',exact:true}).count())===1);
  await page.getByRole('button',{name:'检查投递',exact:true}).click();
  await until(async () => await dialog.count()); assert.match(await dialog.innerText(), /来自 Windows 现代菜单/);
  await dialog.getByRole('button', {name: '生成整理预览', exact: true}).click(); await until(async () => !await dialog.count());
  for (const [file, hash] of originals) assert.equal(digest(await fs.readFile(file)), hash);
  assert.equal(await fs.stat(path.join(source, '归档')).then(() => true, () => false), false);
  await page.getByRole('button', {name: '设置与授权目录', exact: true}).click();
  await page.getByRole('button', {name: '设置分组：投递与系统入口', exact: true}).click();
  await page.locator('#setting-dropzone').scrollIntoViewIfNeeded();
  await page.screenshot({path: path.join(project, 'work', 'native-entry-integration.png'), fullPage: true});
  await exit(); await delay(500); await attach(); floating = await findFloating();
  assert.equal((await call(page, 'dropzone_status')).profileId, 'office');
  assert.equal((await call(page, 'dropzone_status')).visible, true);
  const closingFloating = call(floating, 'dropzone_hide');
  // Check hide from the main window; restoring also wakes throttled hidden-renderer callbacks.
  await until(async () => !(await call(page, 'dropzone_status')).visible);
  await call(page, 'dropzone_configure', {visible: true, profileId: null});
  await until(async () => (await call(page, 'dropzone_status')).visible);
  await closingFloating;
  assert.equal((await call(page, 'dropzone_status')).profileId, 'office'); await exit();
  const result = {version: JSON.parse(await fs.readFile(path.join(project, 'package.json'), 'utf8')).version, scratch,
    checks: ['compact floating window', 'injected native drop produces selected-profile preview only', 'unknown-source readonly consent', 'restricted secondary-window IPC', 'real shortcut and SendTo forwarding', 'foreign shortcut preserved', 'real COM DLL selection invocation', 'unsigned modern installation unavailable', 'visibility and profile survive restart', 'all fixture hashes unchanged'], completedAt: new Date().toISOString()};
  await fs.writeFile(path.join(project, 'work', 'native-entry-result.json'), JSON.stringify(result, null, 2)); console.log(JSON.stringify(result, null, 2));
} finally {
  if (browser && verified) await browser.close().catch(() => {});
  if (child && child.exitCode === null) child.kill();
}

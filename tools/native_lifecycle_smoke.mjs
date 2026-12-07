// Only owned debug data, SendTo directory, windows and fixtures are used.
import {chromium} from '@playwright/test';
import {spawn, spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';

const project = path.resolve(import.meta.dirname, '..');
await fs.mkdir(path.join(project, 'work'), {recursive: true});
const scratch = await fs.mkdtemp(path.join(project, 'work', 'native-lifecycle-'));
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
  WEBVIEW2_USER_DATA_FOLDER: path.join(scratch, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=19235'};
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
  await until(async () => { try { return (await fetch('http://127.0.0.1:19235/json/version', {signal: AbortSignal.timeout(2000)})).ok; } catch { return false; } });
  browser = await chromium.connectOverCDP('http://127.0.0.1:19235');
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
 assert.equal((await call(page,'maintenance_overview')).schemaVersion,10);
 const backup=(await fs.readdir(data)).find(n=>n.startsWith('fileflow-before-')&&n.endsWith('.db'));assert.ok(backup);
 const backupCheck=spawnSync('python',['-c',`import sqlite3,sys
c=sqlite3.connect(sys.argv[1]);assert c.execute('PRAGMA integrity_check').fetchone()[0]=='ok';assert c.execute("SELECT name FROM roots WHERE id='entry-root'").fetchone()[0]=='中文投递样本';assert c.execute('PRAGMA user_version').fetchone()[0]<10`,path.join(data,backup)],{encoding:'utf8',windowsHide:true});assert.equal(backupCheck.status,0,backupCheck.stderr);
 await call(page,'root_permissions',{id:'entry-root',access:'readWrite',confirmed:true});
 await call(page,'scan_start',{rootId:'entry-root',includeSpecial:false});
 const preview=await call(page,'preview_create',{rootId:'entry-root',profileId:'default'});
 const done=await call(page,'plan_execute',{id:preview.batch.id,token:preview.batch.token,selected:preview.rows.filter(r=>r.state==='ready').map(r=>r.id),confirmed:true});
 assert.equal(done.counts.done,3);const receiptBatch=done.batch.id;
 await exit();
 const seed=spawnSync('python',[path.join(project,'tools/seed_lifecycle_fixture.py'),data],{encoding:'utf8',windowsHide:true});assert.equal(seed.status,0,seed.stderr);
 await attach();
 const exception=await call(page,'exception_list',{query:{offset:0,limit:10}});assert.ok(exception.items.some(v=>v.batch.id==='older-exception'));
 const history=await call(page,'history_list',{query:{offset:200,limit:50,archive:'all'}});assert.ok(history.total>=231);assert.ok(history.items.length>0);
 const runPage=await call(page,'folder_monitor_runs',{monitorId:'historical-monitor',query:{filter:'attention',offset:0,limit:50}});assert.equal(runPage.total,1);assert.equal(runPage.items[0].id,'important-error');
 const inventory=await call(page,'retention_inventory');assert.equal(inventory.policy.automatic,false);assert.ok(inventory.reclaimableRecords>=600);
 let plan=await call(page,'retention_prepare');const cache=plan.inventory.candidates.find(r=>r.kind==='scans');assert.ok(cache);
 await call(page,'retention_pin',{kind:cache.kind,id:cache.id,value:true});await assert.rejects(call(page,'retention_execute',{ticket:plan.ticket,confirmed:true}));await call(page,'retention_pin',{kind:cache.kind,id:cache.id,value:false});
 plan=await call(page,'retention_prepare');await assert.rejects(call(page,'retention_execute',{ticket:plan.ticket,confirmed:false}));
 const result=await call(page,'retention_execute',{ticket:plan.ticket,confirmed:true});assert.ok(result.deleted>=600);
 const repeated=await call(page,'retention_execute',{ticket:plan.ticket,confirmed:true});assert.equal(repeated.deleted,result.deleted);
 const retained=await call(page,'preview_page',{id:receiptBatch,offset:0,filter:'all'});assert.equal(retained.counts.done,3);
 const undo=await call(page,'batch_undo',{id:receiptBatch,token:retained.batch.token,confirmed:true});assert.equal(undo.counts.undone,3);
 for(const [file,hash] of originals)assert.equal(digest(await fs.readFile(file)),hash);
 await assert.rejects(call(page,'maintenance_compact',{confirmed:false}));await call(page,'maintenance_compact',{confirmed:true});
 console.log('PASS real schema10 migration, >200 history, older exception, monitor SQL filtering, stale plan refusal, confirmed idempotent cleanup, undo after cleanup, physical compaction and source hashes');
 await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'设置分组：备份与维护',exact:true}).click();await page.locator('.maintenance-details>summary').click();await page.locator('.retention-panel').scrollIntoViewIfNeeded();await page.screenshot({path:path.join(project,'work/retention/native-maintenance.png'),fullPage:true});
 const auto=spawnSync('python',[path.join(project,'tools/seed_lifecycle_fixture.py'),data,'--automatic'],{encoding:'utf8',windowsHide:true});assert.equal(auto.status,0,auto.stderr);
 const policy={...inventory.policy,automatic:true};await assert.rejects(call(page,'retention_policy',{policy,confirmed:false}));await call(page,'retention_policy',{policy,confirmed:true});
 await until(async()=>{const state=await call(page,'retention_inventory');return !state.candidates.some(r=>r.id==='auto-terminal'||r.id==='auto-cache');},75000);
 console.log('PASS explicitly enabled daily idle scheduler recycled only its owned application records');
 await call(page,'retention_policy',{policy:{...policy,automatic:false},confirmed:false});await exit();await delay(400);await attach();assert.equal((await call(page,'retention_inventory')).policy.automatic,false);await exit();
 for(const [file,hash]of originals)assert.equal(digest(await fs.readFile(file)),hash);
 const report={version:JSON.parse(await fs.readFile(path.join(project,'package.json'),'utf8')).version,scratch,deleted:result.deleted,checks:['schema10 upgrade backup','complete history and older exception','SQL-filtered monitor pagination','pin invalidates cleanup ticket','explicit confirmation','idempotent transactional cleanup','recovery receipts survive','undo after maintenance','physical SQLite compaction','daily idle automation requires consent','policy persists restart','original fixture hashes unchanged'],completedAt:new Date().toISOString()};
 await fs.writeFile(path.join(project,'work/native-lifecycle-result.json'),JSON.stringify(report,null,2));console.log(JSON.stringify(report,null,2));
}finally{if(browser&&verified)await browser.close().catch(()=>{});if(child&&child.exitCode===null)child.kill();}

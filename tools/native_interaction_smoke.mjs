// Only owned debug data, SendTo directory, windows and fixtures are used.
import {chromium} from '@playwright/test';
import {spawn, spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';

const project = path.resolve(import.meta.dirname, '..');
await fs.mkdir(path.join(project, 'work'), {recursive: true});
const scratch = await fs.mkdtemp(path.join(project, 'work', 'native-interaction-'));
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
  WEBVIEW2_USER_DATA_FOLDER: path.join(scratch, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=19239'};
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
      new Promise((_, reject) => { timer = setTimeout(() => reject(Error('IPC timeout: ' + command+' '+output.slice(-4000))), timeout); })
    ]);
  } finally { clearTimeout(timer); }
}
async function attach() {
  verified = false;
  child = spawn(binary, [], {cwd: project, windowsHide: true, env, stdio: ['ignore', 'pipe', 'pipe']});
  child.stdout.on('data', b => output += b); child.stderr.on('data', b => output += b);
  await until(async () => { try { return (await fetch('http://127.0.0.1:19239/json/version', {signal: AbortSignal.timeout(2000)})).ok; } catch { return false; } });
  browser = await chromium.connectOverCDP('http://127.0.0.1:19239');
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
 const profile=(await call(page,'profiles_list'))[0],rule=(await call(page,'rules_list'))[0];
 await call(page,'profile_save',{profile:{...profile,id:'office',name:'办公投递',enabled:true,monitorEnabled:false}});
 await call(page,'rule_save',{rule:{...rule,id:'office-rule',profileId:'office'}});
 await call(page,'dropzone_configure',{visible:true,profileId:'office'});floating=await findFloating();
 assert.equal(await call(page,'desktop_close',{exit:false,confirmed:false}),'hidden');
 assert.equal((await call(page,'desktop_status')).windowVisible,false);
 await call(floating,'dropzone_submit',{paths:[path.join(source,names[0])]});
 await until(async()=>(await call(page,'dropzone_status')).state==='ready');
 assert.equal((await call(page,'desktop_status')).windowVisible,false);
 const generated=(await call(page,'preview_list'))[0];
 assert.equal(generated.batch.profileId,'office');
 const scope=await call(page,'preview_page',{id:generated.batch.id,offset:0,filter:'all'});assert.equal(scope.rows.length,1);assert.equal(scope.rows[0].source,names[0]);
 assert.equal((await call(page,'drop_list')).length,0);
 console.log('PASS Rust background bookmark generates exact selected scope without showing the hidden main window');
 await call(floating,'dropzone_open');await until(async()=>(await call(page,'desktop_status')).windowVisible);
 await page.getByRole('button',{name:'规则管理 自定义文件整理规则',exact:true}).click();
 await page.getByRole('button',{name:'编辑规则：中文文档分类',exact:true}).first().click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await until(async()=>await editor.count());await editor.getByLabel('规则名称',{exact:true}).fill('仍在编辑的草稿');
 await forward(['--send-to','--',path.join(source,names[1])]);
 await until(async()=>(await call(page,'drop_list')).some(r=>r.origin==='sendTo'));
 await delay(1000);assert.equal(await editor.isVisible(),true);assert.equal(await editor.getByLabel('规则名称',{exact:true}).inputValue(),'仍在编辑的草稿');assert.equal(await page.getByRole('dialog',{name:'选择整理方案',exact:true}).count(),0);
 assert.equal((await call(page,'preview_list')).length,1);
 console.log('PASS SendTo is queued without opening a modal or replacing the rule draft');
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await call(floating,'dropzone_submit',{paths:[path.join(unknown,'新来源.txt')]});
 await until(async()=>(await call(page,'drop_list')).length===2);
 assert.equal((await call(page,'root_list')).length,1);assert.equal((await call(page,'preview_list')).length,1);
 const before=await call(page,'drop_list');assert.ok(before.find(r=>r.origin==='floatingDrop').requiresAuthorization);
 await exit();await delay(600);await attach();
 const after=await call(page,'drop_list');assert.deepEqual(after.map(r=>r.id).sort(),before.map(r=>r.id).sort());
 assert.equal((await call(page,'root_list')).length,1);assert.equal((await call(page,'preview_list')).length,1);
 await page.getByRole('button',{name:'待处理 拖入文件与目录监听',exact:true}).click();
 await until(async()=>(await page.getByRole('button',{name:'检查投递',exact:true}).count())===2);
 await page.getByRole('button',{name:'检查投递',exact:true}).last().click();
 const intake=page.getByRole('dialog',{name:'选择整理方案',exact:true});assert.equal(await intake.getByRole('button',{name:'生成整理预览',exact:true}).isEnabled(),false);
 await intake.getByRole('checkbox').check();await intake.getByRole('button',{name:'生成整理预览',exact:true}).click();await until(async()=>!await intake.count());
 assert.equal((await call(page,'root_list')).find(r=>r.name==='unknown').access,'readOnly');assert.equal((await call(page,'drop_list')).length,1);
 await page.screenshot({path:path.join(scratch,'result-and-return.png'),fullPage:true});
 await call(page,'drop_dismiss',{id:after.find(r=>r.origin==='sendTo').id});
 assert.equal((await call(page,'drop_list')).length,0);
 for(const [file,hash] of originals)assert.equal(digest(await fs.readFile(file)),hash);
 assert.equal(await fs.stat(path.join(source,'归档')).then(()=>true,()=>false),false);
 console.log('PASS persistent request restart, explicit readonly consent, dismissal and unchanged fixture SHA-256');
 await exit();
 const result={version:JSON.parse(await fs.readFile(path.join(project,'package.json'),'utf8')).version,scratch,checks:['background bookmark while main hidden','exact selected scope','SendTo preserves rule draft and current context','two requests survive restart','unknown request does not silently authorize','explicit readonly consent','persistent dismissal','all source SHA-256 unchanged'],completedAt:new Date().toISOString()};
 await fs.writeFile(path.join(project,'work/native-interaction-result.json'),JSON.stringify(result,null,2));console.log(JSON.stringify(result,null,2));
} finally {if(browser&&verified)await browser.close().catch(()=>{});if(child&&child.exitCode===null)child.kill();}

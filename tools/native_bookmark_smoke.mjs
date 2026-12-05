// Only owned debug data, SendTo directory, windows and fixtures are used.
import {chromium} from '@playwright/test';
import {spawn, spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';

const project = path.resolve(import.meta.dirname, '..');
await fs.mkdir(path.join(project, 'work'), {recursive: true});
const scratch = await fs.mkdtemp(path.join(project, 'work', 'native-bookmarks-'));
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
  WEBVIEW2_USER_DATA_FOLDER: path.join(scratch, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=19233'};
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
  await until(async () => { try { return (await fetch('http://127.0.0.1:19233/json/version', {signal: AbortSignal.timeout(2000)})).ok; } catch { return false; } });
  browser = await chromium.connectOverCDP('http://127.0.0.1:19233');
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
 for(const [id,name] of [['office','办公资料'],['photos','照片整理'],['archive','归档备份']]){
  await call(page,'profile_save',{profile:{...profile,id,name,enabled:true,monitorEnabled:false}});
  await call(page,'rule_save',{rule:{...rule,id:id+'-rule',profileId:id}});
 }
 const configs=['office','photos','archive','default'].map((profileId,index)=>({id:String(index+1),profileId,shortName:['办公','照片','归档','默认'][index],edge:'right',color:['blue','mint','amber','violet'][index],monitor:null,position:24,visible:true}));
 await call(page,'dropzone_configure',{visible:true,bookmarks:configs});
 const surfaces=await until(async()=>{const found=new Map();for(const c of browser.contexts())for(const p of c.pages()){if(await p.locator('.floating-drop').count()){try{const s=await call(p,'dropzone_status',{},1500);found.set(s.bookmarkId,p);}catch{}}}return found.size===4?found:null;});
 const status=()=>call(page,'dropzone_status');
 const hit=spawnSync('python',[path.join(project,'tools/native_bookmark_hit_probe.py'),'--pid',String(child.pid),'--exe',binary,'--test-data-dir',data],{encoding:'utf8',windowsHide:true});assert.equal(hit.status,0,hit.stderr);assert.equal(JSON.parse(hit.stdout).checks.length,4);console.log('PASS native WindowFromPoint routes outside the collapsed bounds to other windows');
 const collapsed=await status();assert.equal(collapsed.bookmarks.length,4);
 for(const b of collapsed.bookmarks){assert.ok(b.bounds);assert.equal(Math.round(b.bounds.width/b.bounds.scale),34);assert.equal(Math.round(b.bounds.height/b.bounds.scale),84);}
 const rects=collapsed.bookmarks.map(b=>b.bounds).sort((a,b)=>a.y-b.y);assert.ok(rects.slice(1).every((r,i)=>r.y>=rects[i].y+rects[i].height+7*r.scale));
 await assert.rejects(call(page,'dropzone_configure',{bookmarks:[...configs,{...configs[0],id:'5'}]}));
 await assert.rejects(call(page,'dropzone_configure',{bookmarks:configs.map((b,i)=>i===1?{...b,profileId:'office'}:b)}));
 assert.equal((await status()).bookmarks.length,4);
 for(const [id,p] of surfaces){await assert.rejects(call(p,'dropzone_configure',{visible:false}));await assert.rejects(call(p,'scan_start',{rootId:'entry-root'}));await assert.rejects(call(p,'desktop_action',{action:'pause'}));}
 for(const edge of ['left','right','top']){
  await call(page,'dropzone_configure',{bookmarks:configs.map((b,i)=>i===0?{...b,edge}:b)});
  const p=surfaces.get('1');await call(p,'dropzone_expand',{expanded:true});const expanded=(await status()).bookmarks[0];assert.equal(Math.round(expanded.bounds.width/expanded.bounds.scale),196);assert.equal(Math.round(expanded.bounds.height/expanded.bounds.scale),112);
  await until(async()=>await p.locator('.bookmark-detail').count());
  await p.screenshot({path:path.join(project,'work','bookmarks','native-'+edge+'-expanded.png'),animations:'disabled'});
  await call(p,'dropzone_expand',{expanded:false});const compact=(await status()).bookmarks[0];assert.equal(Math.round(compact.bounds.width/compact.bounds.scale),edge==='top'?84:34);assert.equal(Math.round(compact.bounds.height/compact.bounds.scale),edge==='top'?34:84);
 }
 const compactConfigs=configs.map((b,i)=>i===0?{...b,size:'compact',monitor:'未连接的测试显示器'}:b);
 await call(page,'dropzone_configure',{bookmarks:compactConfigs});
 let compactState=(await status()).bookmarks[0];assert.equal(compactState.size,'compact');assert.equal(compactState.monitor,'未连接的测试显示器');assert.notEqual(compactState.actualMonitor,compactState.monitor);assert.match(compactState.layoutNote,/暂用主屏/);assert.equal(Math.round(compactState.bounds.width/compactState.bounds.scale),30);assert.equal(Math.round(compactState.bounds.height/compactState.bounds.scale),72);
 await until(async()=>await surfaces.get('1').locator('.size-compact').count());
 await call(surfaces.get('1'),'dropzone_expand',{expanded:true});compactState=(await status()).bookmarks[0];assert.equal(Math.round(compactState.bounds.width/compactState.bounds.scale),184);assert.equal(Math.round(compactState.bounds.height/compactState.bounds.scale),104);
 await surfaces.get('1').screenshot({path:path.join(project,'work/bookmarks/native-compact-expanded.png'),animations:'disabled'});
 await call(surfaces.get('2'),'dropzone_expand',{expanded:true});assert.equal((await status()).bookmarks[0].expanded,false);assert.equal((await status()).bookmarks[1].expanded,true);
 await call(surfaces.get('2'),'dropzone_expand',{expanded:false});
 const compactHit=spawnSync('python',[path.join(project,'tools/native_bookmark_hit_probe.py'),'--pid',String(child.pid),'--exe',binary,'--test-data-dir',data],{encoding:'utf8',windowsHide:true});assert.equal(compactHit.status,0,compactHit.stderr);
 console.log('PASS compact native dimensions, actual shrink hit area, single expanded panel and unavailable-monitor fallback without rewriting preferences');
 await call(page,'dropzone_configure',{bookmarks:configs});
 for(const id of ['1','2']){
  floating=surfaces.get(id);await call(floating,'dropzone_submit',{paths:[path.join(source,names[0])]});
  await until(async()=>(await status()).bookmarks.find(b=>b.id===id).state==='ready');
 }
 const beforeOpen=await status();assert.ok(beforeOpen.bookmarks[0].unread&&beforeOpen.bookmarks[1].unread);
 await call(surfaces.get('1'),'dropzone_open');await until(async()=>!(await status()).bookmarks[0].unread);
 await until(async()=>/办公资料/.test(await page.locator('.organizer-page').innerText()));
 assert.equal((await status()).bookmarks[1].unread,true);assert.equal((await status()).bookmarks[1].attentionCount,1);
 await call(surfaces.get('2'),'dropzone_open');await until(async()=>!(await status()).bookmarks[1].unread);
 await until(async()=>/照片整理/.test(await page.locator('.organizer-page').innerText()));
 const photo=(await call(page,'profiles_list')).find(p=>p.id==='photos');await call(page,'profile_save',{profile:{...photo,enabled:false}});
 await assert.rejects(call(surfaces.get('2'),'dropzone_submit',{paths:[path.join(source,names[0])]}));
 await call(page,'profile_save',{profile:photo});
 for(const [file,hash] of originals)assert.equal(digest(await fs.readFile(file)),hash);
 assert.equal(await fs.stat(path.join(source,'归档')).then(()=>true,()=>false),false);
 console.log('PASS four native windows, unique profiles, separation, bounds, three edges, independent previews and disabled profile rejection');
 if(process.argv.includes('--wait-for-ui')){
  await call(page,'dropzone_configure',{bookmarks:[{...configs[0],edge:'right'}],visible:true});
  const manualBaseline=(await status()).requestId;
  await fs.writeFile(path.join(project,'work','bookmark-cua-session.json'),JSON.stringify({scratch,source,port:19233,marker:path.join(scratch,'ui-finished')}));
  console.log('READY for real Explorer drag: '+source);
  await until(()=>fs.stat(path.join(scratch,'ui-finished')).then(()=>true,()=>false),900000);
  await until(async()=>{const s=await status();return s.requestId!==manualBaseline&&s.bookmarks[0].state==='ready';});
  console.log('PASS real Explorer OLE drop produced a preview');
 }
 configs[0].size='compact';
 await call(page,'dropzone_configure',{bookmarks:configs});
 await exit();await delay(500);await attach();
 const restored=await until(async()=>{const next=await status();return next.bookmarks.every(b=>b.bounds?.visible)?next:null;});assert.equal(restored.bookmarks[1].state,'ready');assert.equal(restored.bookmarks[1].unread,false);assert.equal(restored.bookmarks.length,4);assert.equal(restored.bookmarks[0].size,'compact');assert.equal(Math.round(restored.bookmarks[0].bounds.width/restored.bookmarks[0].bounds.scale),restored.bookmarks[0].expanded?184:30);assert.deepEqual(restored.bookmarks.map(b=>[b.profileId,b.edge,b.color,b.shortName]),configs.map(b=>[b.profileId,b.edge,b.color,b.shortName]));
 for(const [file,hash] of originals)assert.equal(digest(await fs.readFile(file)),hash);
 await exit();
 const result={version:JSON.parse(await fs.readFile(path.join(project,'package.json'),'utf8')).version,scratch,checks:['four native independent bookmarks','standard and compact native bounds, shrink hit area and persistent size', 'missing-display fallback and single active panel','non-overlapping same-edge order','duplicate and oversized configs rejected','secondary IPC restriction','three docking edges','profile-specific preview routing and unread acknowledgment','disabled binding blocks submission','four configs survive restart','all owned fixture hashes unchanged'],explorerDrag:process.argv.includes('--wait-for-ui')?'passed':'not requested',completedAt:new Date().toISOString()};
 await fs.writeFile(path.join(project,'work','native-bookmark-result.json'),JSON.stringify(result,null,2));console.log(JSON.stringify(result,null,2));
}finally{if(browser&&verified)await browser.close().catch(()=>{});if(child&&child.exitCode===null)child.kill();}

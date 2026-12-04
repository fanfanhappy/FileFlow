// Additional non-happy-path audit, only against native_smoke.mjs disposable data.
// Does not change application implementation or access the user's real database.
import {chromium} from '@playwright/test';
import {spawn,spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
const project=path.resolve(import.meta.dirname,'..');
const previous=JSON.parse(await fs.readFile(path.join(project,'work','native-smoke-result.json'),'utf8'));
const scratch=path.resolve(previous.scratch),relative=path.relative(path.join(project,'work'),scratch);
assert.ok(relative.startsWith('native-smoke-')&&!relative.includes(path.sep)&&!path.isAbsolute(relative),'Audit must use an owned native-smoke directory');
const data=path.join(scratch,'data'),source=path.join(scratch,'source');
const read=spawnSync('python',['-c',`import sqlite3,json,sys
c=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True)
print(json.dumps(dict(previews=[r[0] for r in c.execute("SELECT id FROM batches WHERE status='preview' AND json_extract(payload,'$.expiresAt')>CAST(strftime('%s','now') AS INTEGER)")],queue=[dict(id=r[0],state=r[1]) for r in c.execute('SELECT id,state FROM queue')]),ensure_ascii=True))`,path.join(data,'fileflow.db')],{encoding:'utf8'});
assert.equal(read.status,0,read.stderr);const persisted=JSON.parse(read.stdout);assert.ok(persisted.previews.length);
const findings=[];const checks=[];let output='',browser;
const child=spawn(path.join(project,'src-tauri','target','debug','fileflow.exe'),[],{cwd:project,windowsHide:true,env:{...process.env,FILEFLOW_DEV_DATA_DIR:data,WEBVIEW2_USER_DATA_FOLDER:path.join(scratch,'webview-audit'),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=19225'},stdio:['ignore','pipe','pipe']});
child.stdout.on('data',b=>output+=b);child.stderr.on('data',b=>output+=b);
const delay=ms=>new Promise(r=>setTimeout(r,ms));
async function until(fn,ms=15000){const end=Date.now()+ms;while(Date.now()<end){const result=await fn();if(result)return result;await delay(250);}throw Error('Audit timeout: '+output.slice(-1000));}
try{
 await until(async()=>{try{return(await fetch('http://127.0.0.1:19225/json/version')).ok;}catch{return false;}});
 browser=await chromium.connectOverCDP('http://127.0.0.1:19225');
 const page=await until(async()=>{for(const c of browser.contexts())for(const p of c.pages())if(await p.locator('.app').count())return p;return null;});
 const invoke=(command,args={})=>page.evaluate(({command,args})=>window.__TAURI_INTERNALS__.invoke(command,args),{command,args});
 const info=await invoke('app_info');assert.equal(info.version,previous.version);
 const queue=await invoke('queue_list'),history=await invoke('history_list'),pending=await invoke('preview_list');
 const inaccessible=persisted.previews.filter(id=>!pending.some(p=>p.batch.id===id));
 if(inaccessible.length)findings.push({id:'CLOSURE-01',name:'Pending preview missing after restart',ids:inaccessible});
 let resumable=0,invalidated=0;
 for(const id of persisted.previews){
  try{assert.equal((await invoke('preview_resume',{id})).batch.status,'preview');resumable++;}
  catch(error){if(/预览已过期或规则已变化|配置方案已停用/.test(String(error)))invalidated++;else throw error;}
 }
 assert.ok(resumable>0,'At least one unchanged pending preview must remain resumable');
 await page.getByRole('button',{name:/^待确认任务/}).click();
 assert.ok(await page.getByRole('button',{name:'继续检查',exact:true}).count());
 checks.push({name:'Restart exposes persisted preview in pending UI and resume command',passed:inaccessible.length===0});
 checks.push({name:'Changed-rule previews refuse resume while unchanged previews remain usable',passed:resumable+invalidated===persisted.previews.length,resumable,invalidated});
 checks.push({name:'Restart preserves saved rules, roots, scan and completed history',passed:(await invoke('rules_list')).length===1&&(await invoke('root_list')).length===1&&history.length>=3&&!!await invoke('scan_latest',{rootId:'test-root'})});
 const folders=await invoke('folder_monitor_list');const paused=folders.find(m=>m.id==='restart-monitor-check');assert.equal(paused.state,'paused');assert.equal(paused.stableSeconds,30);assert.equal(paused.automatic,false);assert.deepEqual(paused.excluded,['排除','docs']);
 checks.push({name:'Independent Folder Monitor settings and paused state survive restart',passed:true});
 const before=await invoke('monitor_status');
 const baseline=await until(async()=>{const state=(await invoke('monitor_status'))[0];return state?.checkedAt>before[0].checkedAt?state:null;},15000);
 const filename=path.join(source,'b.pdf'),metadata=await fs.stat(filename),content=await fs.readFile(filename);
 let readonlyChanged=false;
 try{
  await fs.chmod(filename,0o444);readonlyChanged=true;
  const after=await fs.stat(filename);assert.equal(after.size,metadata.size);assert.equal(after.mtimeMs,metadata.mtimeMs);
  const checked=await until(async()=>{const state=(await invoke('monitor_status'))[0];return state?.checkedAt>baseline.checkedAt?state:null;},40000);
  assert.equal(checked.error,null);
  const actual=await invoke('queue_list');
  if(!actual.length)findings.push({id:'CLOSURE-02',priority:'P2',name:'Readonly-only change does not generate a monitored task',evidence:{sizeUnchanged:true,modifiedTimeUnchanged:true,monitorCheckedAgain:true,pendingQueueCount:actual.length},impact:'Readonly is a supported rule condition, but the monitor signature only includes path, size and modification time; an attribute-only change is missed.'});
  checks.push({name:'Readonly-only change generates a monitored task',passed:actual.length>0});
  assert.deepEqual(await fs.readFile(filename),content);
 } finally {if(readonlyChanged)await fs.chmod(filename,0o666);}
 const result={version:info.version,scope:'isolated native-smoke database only',findings,checks,completedAt:new Date().toISOString()};
 await fs.writeFile(path.join(project,'work','closure-audit-result.json'),JSON.stringify(result,null,2));
 console.log(JSON.stringify(result,null,2));
 if(findings.length||checks.some(c=>!c.passed))process.exitCode=1;
}finally{if(browser)await browser.close().catch(()=>{});child.kill();}

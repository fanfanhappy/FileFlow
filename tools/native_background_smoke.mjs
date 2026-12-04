// Own temporary files, database, application process and WebView only. Never starts a release binary.
import {chromium} from '@playwright/test';
import {spawn,spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
const project=path.resolve(import.meta.dirname,'..');await fs.mkdir(path.join(project,'work'),{recursive:true});
const scratch=await fs.mkdtemp(path.join(project,'work','native-background-'));const data=path.join(scratch,'data'),source=path.join(scratch,'source');await fs.mkdir(data);await fs.mkdir(source);
const seed=spawnSync('python',['-c',`import sqlite3,json,sys
c=sqlite3.connect(sys.argv[1]);c.executescript('CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL,name TEXT NOT NULL);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT NOT NULL,payload TEXT NOT NULL,timestamp INTEGER NOT NULL);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT NOT NULL);')
c.execute('INSERT INTO roots VALUES(?,?,?)',('tray-root',sys.argv[2],'后台隔离样本'))
c.execute('INSERT INTO rules VALUES(?,?)',('tray-rule',json.dumps(dict(id='tray-rule',name='后台复制样本',enabled=True,priority=100,condition=dict(type='extension',value='txt'),targetFolder='归档',renameTemplate='{stem}.{ext}',action='copy'))));c.commit()`,path.join(data,'fileflow.db'),source],{encoding:'utf8'});assert.equal(seed.status,0,seed.stderr);
const delay=ms=>new Promise(r=>setTimeout(r,ms));let child,browser,page,invoke,verified=false;let output='';const port=19229;
async function until(fn,ms=20000){const end=Date.now()+ms;while(Date.now()<end){const value=await fn();if(value)return value;await delay(200);}throw Error('Timed out in background smoke: '+output.slice(-1500));}
function launch(){return spawn(path.join(project,'src-tauri/target/debug/fileflow.exe'),[],{cwd:project,windowsHide:true,env:{...process.env,FILEFLOW_DEV_DATA_DIR:data,WEBVIEW2_USER_DATA_FOLDER:path.join(scratch,'webview'),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port}`},stdio:['ignore','pipe','pipe']});}
async function attach(){verified=false;child=launch();child.stdout.on('data',b=>output+=b);child.stderr.on('data',b=>output+=b);await until(async()=>{try{return(await fetch(`http://127.0.0.1:${port}/json/version`)).ok;}catch{return false;}});browser=await chromium.connectOverCDP(`http://127.0.0.1:${port}`);page=await until(async()=>{for(const c of browser.contexts())for(const p of c.pages())if(await p.locator('.app').count())return p;return null;});invoke=(command,args={})=>page.evaluate(({command,args})=>window.__TAURI_INTERNALS__.invoke(command,args),{command,args});const info=await invoke('app_info');assert.ok(info.dataDirectory.toLowerCase().includes(path.basename(scratch).toLowerCase()),'Refusing to access an application outside this test-owned data directory');assert.equal(info.version,JSON.parse(await fs.readFile(path.join(project,'package.json'),'utf8')).version);verified=true;await until(async()=>await page.getByRole('button',{name:'设置与授权目录',exact:true}).count());}
async function exists(p){return fs.stat(p).then(()=>true,()=>false);}
try{
 await attach();await until(async()=>(await invoke('desktop_status')).trayReady);assert.equal((await invoke('settings_get')).values.closeBehavior,'tray');
 await invoke('root_permissions',{id:'tray-root',access:'readWrite',confirmed:true});
 await invoke('desktop_action',{action:'pause'});assert.equal((await invoke('desktop_status')).monitoringPaused,true);
 await invoke('folder_monitor_save',{monitor:{id:'tray-auto',rootId:'tray-root',profileId:'default',state:'running',intervalSeconds:5,stableSeconds:5,recursive:true,excluded:['归档'],automatic:true},confirmed:true});
 const approved=(await invoke('folder_monitor_list'))[0];assert.ok(approved.approval);
 await fs.writeFile(path.join(source,'后台样本.txt'),'owned source stays intact');
 await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'设置分组：常规与启动',exact:true}).click();await page.getByRole('combobox',{name:'启动页面',exact:true}).selectOption('history');await delay(150);
 await invoke('plugin:window|close',{label:'main'});const draft=page.getByRole('dialog',{name:'全局设置尚未保存',exact:true});await until(async()=>await draft.count());await draft.getByRole('button',{name:'留在设置',exact:true}).click();assert.equal((await invoke('desktop_status')).windowVisible,true);
 await invoke('plugin:window|close',{label:'main'});await draft.getByRole('button',{name:'保存并关闭',exact:true}).click();await until(async()=>!(await invoke('desktop_status')).windowVisible);assert.equal(child.exitCode,null);
 await delay(7000);assert.equal(await exists(path.join(source,'归档','后台样本.txt')),false);assert.equal(await fs.readFile(path.join(source,'后台样本.txt'),'utf8'),'owned source stays intact');
 const forwarded=launch();await until(async()=>forwarded.exitCode!==null);assert.equal(forwarded.exitCode,0);await until(async()=>(await invoke('desktop_status')).windowVisible);
 console.log('PASS real tray created, unsaved close guard, saved draft hides without exit, pause prevents processing, second launch restores the same window');
 await invoke('desktop_action',{action:'resume'});await invoke('plugin:window|close',{label:'main'});await until(async()=>!(await invoke('desktop_status')).windowVisible);
 await until(async()=>await exists(path.join(source,'归档','后台样本.txt')),24000);assert.equal(await fs.readFile(path.join(source,'归档','后台样本.txt'),'utf8'),'owned source stays intact');assert.equal(await fs.readFile(path.join(source,'后台样本.txt'),'utf8'),'owned source stays intact');
 assert.equal((await invoke('folder_monitor_list'))[0].approval,approved.approval);assert.equal((await invoke('root_list'))[0].access,'readWrite');
 await invoke('desktop_action',{action:'show'});await until(async()=>(await invoke('desktop_status')).windowVisible);
 await invoke('desktop_action',{action:'pause'});assert.equal(await invoke('desktop_close',{exit:true,confirmed:false}),'confirmExit');assert.equal(child.exitCode,null);
 await invoke('desktop_action',{action:'exit'});const exit=page.getByRole('dialog',{name:'确认退出 FileFlow',exact:true});await until(async()=>await exit.count());await exit.getByRole('button',{name:'继续运行',exact:true}).click();assert.equal(child.exitCode,null);
 await invoke('desktop_action',{action:'exit'});await exit.getByRole('button',{name:'确认退出',exact:true}).click({noWaitAfter:true});await until(async()=>child.exitCode!==null);assert.equal(child.exitCode,0);await browser.close().catch(()=>{});browser=null;
 console.log('PASS hidden window continues authorized copy and retains source, pause/resume keeps approvals, explicit exit can be cancelled and completes cleanly');
 await fs.writeFile(path.join(source,'重启暂停样本.txt'),'must wait after restart');await delay(400);await attach();assert.equal((await invoke('desktop_status')).monitoringPaused,true);await delay(7000);assert.equal(await exists(path.join(source,'归档','重启暂停样本.txt')),false);
 await invoke('desktop_action',{action:'resume'});await until(async()=>await exists(path.join(source,'归档','重启暂停样本.txt')),24000);assert.equal(await fs.readFile(path.join(source,'重启暂停样本.txt'),'utf8'),'must wait after restart');
 await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'设置分组：监控与通知',exact:true}).click();await page.locator('.background-card').scrollIntoViewIfNeeded();await page.screenshot({path:path.join(project,'work','native-background.png'),fullPage:true});
 await invoke('desktop_close',{exit:true,confirmed:true});await until(async()=>child.exitCode!==null);assert.equal(child.exitCode,0);
 const result={version:JSON.parse(await fs.readFile(path.join(project,'package.json'),'utf8')).version,scratch,checks:['native tray and close-to-background','settings draft close guard','second-launch window restore','hidden-window automatic copy with original retained','persistent global pause across restart','resume preserves individual configuration and explicit approvals','cancel and confirm application exit'],completedAt:new Date().toISOString()};await fs.writeFile(path.join(project,'work','native-background-result.json'),JSON.stringify(result,null,2));console.log(JSON.stringify(result,null,2));
}finally{if(browser&&verified)await browser.close().catch(()=>{});if(child&&child.exitCode===null)child.kill();}

// Real CLI/cold-start/second-instance integration against owned disposable data only.
import {chromium} from '@playwright/test';
import {spawn,spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {randomUUID} from 'node:crypto';
const project=path.resolve(import.meta.dirname,'..'),exe=path.join(project,'src-tauri','target','debug','fileflow.exe');
await fs.mkdir(path.join(project,'work'),{recursive:true});
const scratch=await fs.mkdtemp(path.join(project,'work','entry-smoke-')),data=path.join(scratch,'data'),source=path.join(scratch,'中文 空格目录'),second=path.join(scratch,'另一个目录');
await fs.mkdir(data);await fs.mkdir(source);await fs.mkdir(second);
const selected=path.join(source,'选中 文件.pdf'),sibling=path.join(source,'未选中.pdf'),other=path.join(second,'第二个.pdf');
await fs.writeFile(selected,'selected disposable');await fs.writeFile(sibling,'sibling disposable');await fs.writeFile(other,'second disposable');
const seed=spawnSync('python',['-c',`import sqlite3,json,sys
c=sqlite3.connect(sys.argv[1]);c.executescript('CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE,name TEXT);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT REFERENCES roots(id),payload TEXT,timestamp INTEGER);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT);')
c.execute('INSERT INTO rules VALUES(?,?)',('test-rule',json.dumps(dict(id='test-rule',name='PDF整理',enabled=True,priority=100,condition=dict(type='extension',value='pdf'),targetFolder='归档',renameTemplate='{name}'))));c.commit()`,path.join(data,'fileflow.db')],{encoding:'utf8'});assert.equal(seed.status,0,seed.stderr);
const env={...process.env,FILEFLOW_DEV_DATA_DIR:data,WEBVIEW2_USER_DATA_FOLDER:path.join(scratch,'webview'),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=19226'};
function cli(args){return new Promise((resolve,reject)=>{const child=spawn(exe,args,{cwd:project,env,windowsHide:true,stdio:['ignore','pipe','pipe']});let stdout='',stderr='';child.stdout.on('data',b=>stdout+=b);child.stderr.on('data',b=>stderr+=b);child.on('error',reject);child.on('exit',code=>resolve({code,stdout,stderr}));});}
const delay=ms=>new Promise(r=>setTimeout(r,ms));
async function until(fn,ms=20000){const end=Date.now()+ms;while(Date.now()<end){const value=await fn();if(value)return value;await delay(150);}throw Error('Entry integration timeout');}
const out=path.join(scratch,'冷启动预览.json');
let result=await cli(['preview','--headless','--confirm-read','--profile','默认方案','--output',out,'--',selected]);assert.equal(result.code,0,JSON.stringify(result));
let json=JSON.parse(await fs.readFile(out,'utf8'));assert.equal(json.executed,false);assert.equal(json.readOnly,true);assert.equal(json.batches.length,1);assert.equal(json.batches[0].rows.length,1);assert.equal(json.batches[0].rows[0].source,'选中 文件.pdf');assert.equal(json.batches[0].rows[0].state,'blocked');
assert.equal((await cli(['preview','--headless','--output',path.join(scratch,'缺少确认.json'),'--',selected])).code,2);
const before=await fs.readFile(out);assert.equal((await cli(['preview','--headless','--confirm-read','--output',out,'--',selected])).code,2);assert.deepEqual(await fs.readFile(out),before);
const profiles=await cli(['--list-profiles']);assert.equal(profiles.code,0);assert.equal(JSON.parse(profiles.stdout)[0].name,'默认方案');
assert.equal((await cli(['--execute'])).code,2);
// A short-lived headless owner and a concurrent caller serialize without losing requests.
const holder=spawn('python',['-c',"import sys,time;f=open(sys.argv[1],'a+b');print('ready',flush=True);time.sleep(1)",path.join(data,'fileflow.lock')],{windowsHide:true,stdio:['ignore','pipe','pipe']});await new Promise(resolve=>holder.stdout.once('data',resolve));
const parallel=await Promise.all([cli(['preview','--headless','--confirm-read','--output',path.join(scratch,'并行一.json'),'--',selected]),cli(['preview','--headless','--confirm-read','--output',path.join(scratch,'并行二.json'),'--',selected])]);assert.ok(parallel.every(r=>r.code===0),JSON.stringify(parallel));
console.log('PASS cold headless preview, Chinese paths/profile, JSON no overwrite, explicit read confirmation and rejected execution switch');
let browser;
const child=spawn(exe,['preview','--profile','默认方案','--',selected],{cwd:project,env,windowsHide:true,stdio:['ignore','pipe','pipe']});
try{
 await until(async()=>{try{return(await fetch('http://127.0.0.1:19226/json/version')).ok;}catch{return false;}});
 browser=await chromium.connectOverCDP('http://127.0.0.1:19226');
 const page=await until(async()=>{for(const c of browser.contexts())for(const p of c.pages())if(await p.locator('.app').count())return p;return null;});
 const invoke=(command,args={})=>page.evaluate(({command,args})=>window.__TAURI_INTERNALS__.invoke(command,args),{command,args});
 let modal=page.getByRole('dialog',{name:'选择整理方案',exact:true});await until(async()=>await modal.count());
 assert.ok((await modal.textContent()).includes('来自命令行'));assert.equal(await modal.getByRole('button',{name:'生成整理预览',exact:true}).isEnabled(),true);
 await modal.getByRole('button',{name:'生成整理预览',exact:true}).click();await until(async()=>!await modal.count());await until(async()=>await page.getByText('选中 文件.pdf',{exact:true}).count());assert.equal(await page.getByText('未选中.pdf',{exact:true}).count(),0);
 await fs.mkdir(path.join(data,'entry-inbox'),{recursive:true});for(let i=0;i<130;i++)await fs.writeFile(path.join(data,'entry-inbox',randomUUID()+'.response.json'),'{}');
 // Two new Explorer invocations arrive while the first proposal is still visible; neither is overwritten.
 assert.equal((await cli(['--context-menu','--',selected])).code,0);await until(async()=>await modal.count());const first=(await invoke('drop_pending')).id;
 assert.equal((await cli(['--context-menu','--',other])).code,0);assert.equal((await invoke('drop_pending')).id,first);
 await modal.getByRole('button',{name:'取消',exact:true}).click();await until(async()=>{const p=await invoke('drop_pending');return p&&p.id!==first;});await until(async()=>await modal.getByRole('button',{name:'生成整理预览',exact:true}).isDisabled());
 assert.ok((await modal.textContent()).includes('来自资源管理器右键菜单'));
 await modal.getByRole('checkbox').check();await modal.getByRole('button',{name:'生成整理预览',exact:true}).click();await until(async()=>!await modal.count());await until(async()=>await page.getByText('第二个.pdf',{exact:true}).count());
 assert.equal((await cli(['--context-menu','--',source+'\\.'])).code,0);await until(async()=>await modal.count());await modal.getByRole('button',{name:'生成整理预览',exact:true}).click();await until(async()=>!await modal.count());await until(async()=>await page.getByText('未选中.pdf',{exact:true}).count());
 const forwarded=path.join(scratch,'运行中预览.json');result=await cli(['preview','--headless','--confirm-read','--profile','默认方案','--output',forwarded,'--',selected,other]);assert.equal(result.code,0,JSON.stringify(result));json=JSON.parse(await fs.readFile(forwarded,'utf8'));assert.equal(json.batches.length,2);assert.equal(json.batches.reduce((n,b)=>n+b.rows.length,0),2);
 assert.equal((await cli([])).code,0);assert.equal((await invoke('root_list')).length,2);assert.equal((await invoke('history_list')).length,0);
 await assert.rejects(invoke('shell_install',{confirmed:false}));await assert.rejects(invoke('shell_remove',{confirmed:false}));
 const missing=await cli(['preview','--headless','--confirm-read','--profile','不存在的方案','--output',path.join(scratch,'错误方案.json'),'--',selected]);assert.equal(missing.code,2);
 await fs.writeFile(path.join(project,'work','entry-smoke-result.json'),JSON.stringify({version:(await invoke('app_info')).version,scratch,checks:['cold headless JSON preview','Chinese profile and Unicode/space paths','read confirmation and no overwrite','cold GUI request survives frontend startup','Explorer protocol forwards to running instance','queued proposals do not overwrite one another','unknown root read authorization','multiple roots headless forwarding','activation uses same instance','no file mutations or history','registry IPC rejects missing confirmation'],passed:true},null,2));
 console.log('PASS cold GUI delivery, Explorer protocol, queued requests, multi-root headless forwarding, single-instance activation and unchanged files');
}finally{if(browser)await browser.close().catch(()=>{});child.kill();}
assert.equal(await fs.readFile(selected,'utf8'),'selected disposable');assert.equal(await fs.readFile(sibling,'utf8'),'sibling disposable');assert.equal(await fs.readFile(other,'utf8'),'second disposable');

// The packaged PowerShell bridge must preserve UTF-8 output, argument boundaries and exit status.
const wrapper=path.join(scratch,'wrapper');await fs.mkdir(wrapper);
await fs.copyFile(exe,path.join(wrapper,'FileFlow.exe'));await fs.copyFile(path.join(project,'tools','FileFlow-CLI.ps1'),path.join(wrapper,'FileFlow-CLI.ps1'));
await fs.writeFile(path.join(wrapper,'FileFlow-CLI.cmd'),'@echo off\r\npowershell.exe -NoProfile -ExecutionPolicy Bypass -File "%~dp0FileFlow-CLI.ps1" %*\r\nexit /b %errorlevel%\r\n');
function wrapped(args){return new Promise((resolve,reject)=>{const c=spawn('cmd.exe',['/d','/c',path.join(wrapper,'FileFlow-CLI.cmd'),...args],{cwd:project,env:{...env,FILEFLOW_DEV_DATA_DIR:path.join(scratch,'wrapper-data')},windowsHide:true,stdio:['ignore','pipe','pipe']});let stdout='',stderr='';c.stdout.on('data',b=>stdout+=b);c.stderr.on('data',b=>stderr+=b);c.on('error',reject);c.on('exit',code=>resolve({code,stdout,stderr}));});}
const help=await wrapped(['--help']);assert.equal(help.code,0);assert.ok(help.stdout.includes('中文命令行'));assert.equal((await wrapped(['--execute'])).code,2);
const wrapperOutput=path.join(scratch,'启动器 输出.json');const wrapperResult=await wrapped(['preview','--headless','--confirm-read','--profile','默认方案','--output',wrapperOutput,'--',selected]);assert.equal(wrapperResult.code,0,JSON.stringify(wrapperResult));assert.equal(JSON.parse(await fs.readFile(wrapperOutput,'utf8')).batches[0].rows[0].source,'选中 文件.pdf');
const report=JSON.parse(await fs.readFile(path.join(project,'work','entry-smoke-result.json'),'utf8'));report.checks.push('CLI launcher UTF-8 Chinese output, spaced arguments, JSON and exit codes');await fs.writeFile(path.join(project,'work','entry-smoke-result.json'),JSON.stringify(report,null,2));console.log('PASS CLI launcher UTF-8 help, quoted Chinese paths, JSON output and nonzero error codes');

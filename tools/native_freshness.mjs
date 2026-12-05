// Exercises the real desktop IPC and SQLite against disposable files only.
// Requires a debug Tauri build, which alone supports FILEFLOW_DEV_DATA_DIR.
import {chromium} from '@playwright/test';
import {spawn,spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
import {openPickerMetrics} from './select_geometry.mjs';
const project=path.resolve(import.meta.dirname,'..');
await fs.mkdir(path.join(project,'work'),{recursive:true});
const scratch=await fs.mkdtemp(path.join(project,'work','native-freshness-'));
const data=path.join(scratch,'data'),source=path.join(scratch,'source'),unusedSource=path.join(scratch,'unused-source');
await fs.mkdir(data);await fs.mkdir(unusedSource);await fs.writeFile(path.join(unusedSource,'保留.txt'),'keep unused-root file');await fs.mkdir(source);await fs.writeFile(path.join(source,'a.pdf'),'disposable-original-content');
// Seed an old-format database to verify migration and the automatic pre-upgrade backup.
const seed=spawnSync('python',['-c',`import sqlite3,json,sys
c=sqlite3.connect(sys.argv[1])
c.executescript('CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL,name TEXT NOT NULL);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,payload TEXT NOT NULL,timestamp INTEGER NOT NULL);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT NOT NULL);')
c.execute('INSERT INTO roots VALUES(?,?,?)',('test-root',sys.argv[2],'临时测试目录'))
c.execute('INSERT INTO roots VALUES(?,?,?)',('unused-root',sys.argv[3],'未使用测试目录'))
c.execute('INSERT INTO rules VALUES(?,?)',('test-rule',json.dumps(dict(id='test-rule',name='PDF 测试',enabled=True,priority=100,condition=dict(type='extension',value='pdf'),targetFolder='docs',renameTemplate='new_{stem}.{ext}'))))
c.commit()`,path.join(data,'fileflow.db'),source,unusedSource],{encoding:'utf8'});
assert.equal(seed.status,0,seed.stderr);
const port=19247;
let output='';
const child=spawn(path.join(project,'src-tauri','target','debug','fileflow.exe'),[],{cwd:project,windowsHide:true,env:{...process.env,FILEFLOW_DEV_DATA_DIR:data,WEBVIEW2_USER_DATA_FOLDER:path.join(scratch,'webview'),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:`--remote-debugging-port=${port}`},stdio:['ignore','pipe','pipe']});
child.stdout.on('data',b=>output+=b);child.stderr.on('data',b=>output+=b);
let browser;
const delay=ms=>new Promise(r=>setTimeout(r,ms));
async function until(fn,ms=20000){const end=Date.now()+ms;while(Date.now()<end){const value=await fn();if(value)return value;await delay(200);}throw Error('Timed out waiting for desktop state. '+output.slice(-2000));}
try{
 await until(async()=>{try{return(await fetch(`http://127.0.0.1:${port}/json/version`)).ok;}catch{return false;}});
 browser=await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
 const page=await until(async()=>{for(const context of browser.contexts())for(const p of context.pages())if(await p.locator('.app').count())return p;return null;});
 const invoke=(command,args={})=>page.evaluate(({command,args})=>window.__TAURI_INTERNALS__.invoke(command,args),{command,args});
 const info=await invoke('app_info');assert.equal(info.version,JSON.parse(await fs.readFile(path.join(project,'package.json'),'utf8')).version);assert.ok(info.dataDirectory.toLowerCase().includes(path.basename(scratch).toLowerCase()));
 assert.ok((await fs.readdir(data)).some(n=>n.startsWith('fileflow-before-')));
 assert.equal((await invoke('root_list'))[0].access,'readOnly');
 await assert.rejects(invoke('root_permissions',{id:'test-root',access:'readWrite',confirmed:false}));
 await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('test-root');
 await page.getByRole('button',{name:'扫描',exact:true}).click();
 await until(async()=>await page.getByText('a.pdf',{exact:true}).count());
 assert.equal(await page.getByRole('status',{name:'扫描快照状态'}).getAttribute('data-source'),'current');
 // New files must enter rule testing even while the editor holds an unsaved draft.
 await page.getByRole('button',{name:'规则管理'}).click();
 await page.getByRole('button',{name:'编辑规则：PDF 测试',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await editor.getByLabel('规则名称',{exact:true}).fill('未保存的中文草稿');
 await fs.writeFile(path.join(source,'新增文件.pdf'),'fresh disposable data');
 await editor.getByRole('button',{name:'试算所选目录',exact:true}).click();
 await until(async()=>await editor.locator('.rule-test-report').getByText('新增文件.pdf',{exact:true}).count());
 assert.equal(await editor.getByLabel('规则名称',{exact:true}).inputValue(),'未保存的中文草稿');
 assert.equal((await invoke('rules_list'))[0].name,'PDF 测试');
 assert.equal((await invoke('scan_latest',{rootId:'test-root'})).entries.filter(e=>!e.directory).length,1);
 await page.screenshot({path:path.join(scratch,'fresh-rule-draft.png')});
 const rule=(await invoke('rules_list'))[0];
 const result=await invoke('rule_test',{rootId:'test-root',rule});assert.equal(result.matched,2);assert.ok(result.testId);
 await fs.writeFile(path.join(source,'翻页后新增.pdf'),'third file');
 const stable=await invoke('rule_test',{rootId:'test-root',rule,testId:result.testId,filter:'matched',offset:0});assert.equal(stable.matched,2);
 const fresh=await invoke('rule_test',{rootId:'test-root',rule});assert.equal(fresh.matched,3);assert.notEqual(fresh.testId,result.testId);
 const p=await invoke('preview_create',{rootId:'test-root',profileId:'default'});assert.equal(p.total,3);assert.equal(p.counts.blocked,3);
 await fs.rm(path.join(source,'新增文件.pdf'));await fs.writeFile(path.join(source,'新预览.pdf'),'fourth file');
 const next=await invoke('preview_regenerate',{id:p.batch.id});assert.equal(next.total,3);assert.ok(next.rows.some(r=>r.source==='新预览.pdf'));assert.ok(!next.rows.some(r=>r.source==='新增文件.pdf'));
 assert.equal((await invoke('preview_page',{id:p.batch.id,offset:0,filter:'all'})).rows.some(r=>r.source==='新增文件.pdf'),true);
 const duplicates=await invoke('duplicates_start',{rootId:'test-root'});assert.equal(duplicates.total,0);
 const latest=await invoke('scan_latest',{rootId:'test-root'});assert.equal(latest.id,next.batch.scanId); // duplicate scans must not replace the browser snapshot
 assert.equal(await fs.readFile(path.join(source,'a.pdf'),'utf8'),'disposable-original-content');
 assert.equal((await invoke('root_list')).find(r=>r.id==='test-root').access,'readOnly');
 // A target root needs authorization, not a prior scan; keep the source selector unchanged.
 await editor.getByRole('combobox',{name:'目标授权目录',exact:true}).selectOption('unused-root');
 await editor.getByRole('combobox',{name:'处理动作',exact:true}).selectOption('copy');
 assert.match(await editor.locator('.target-access').innerText(),/目标只读/);
 assert.equal(await editor.getByLabel('规则名称',{exact:true}).inputValue(),'未保存的中文草稿');
 assert.equal(await invoke('scan_latest',{rootId:'unused-root'}),null);
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();
 await page.getByRole('button',{name:/^文件整理 /}).click();
 assert.equal(await page.getByRole('combobox',{name:'扫描目录',exact:true}).inputValue(),'test-root');
 await page.getByRole('button',{name:'生成预览',exact:true}).click();
 await until(async()=>await page.getByRole('button',{name:'处理目标写入权限…',exact:true}).count());
 await page.getByRole('button',{name:'处理目标写入权限…',exact:true}).first().click();
 const grant=page.getByRole('dialog',{name:'授予目录写入权限',exact:true});
 assert.equal(await grant.getByRole('button',{name:'确认授予写入',exact:true}).isEnabled(),false);
 await grant.getByRole('checkbox').check();await grant.getByRole('button',{name:'确认授予写入',exact:true}).click();
 await until(async()=>await grant.count()===0&&await page.getByRole('button',{name:'执行所选 3 项',exact:true}).count());
 assert.equal((await invoke('root_list')).find(r=>r.id==='unused-root').access,'readWrite');
 assert.equal((await invoke('root_list')).find(r=>r.id==='test-root').access,'readOnly');
 assert.equal((await invoke('authorization_audit')).some(a=>a.action==='readWrite'||a.after==='readWrite'),true);
 await page.getByRole('button',{name:'执行所选 3 项',exact:true}).click();
 const confirmation=page.getByRole('dialog',{name:'确认执行整理',exact:true});assert.equal(await confirmation.getByRole('button',{name:'确认执行',exact:true}).isEnabled(),false);
 await confirmation.getByRole('button',{name:'返回检查',exact:true}).click();
 assert.equal(await fs.stat(path.join(unusedSource,'docs')).then(()=>true,()=>false),false);
 assert.equal(await fs.readFile(path.join(unusedSource,'保留.txt'),'utf8'),'keep unused-root file');
 await page.screenshot({path:path.join(scratch,'target-permission-preview.png')});
 const report={scratch,checks:['unsaved rule editor includes files added after scanning','testing does not save rule or change scan-browser snapshot','paging retains a stable test session and explicit retest refreshes','manual preview and regeneration include current files without changing old batches','duplicate detection starts fresh and does not replace the browser snapshot','unscanned target selection preserves draft and original source','real readonly permission dialog rebuilds the original preview; a new execution confirmation stays unchecked','source stays read-only, only the explicitly confirmed target becomes writable; no execute or undo command was called'],completedAt:new Date().toISOString()};
 await fs.writeFile(path.join(project,'work/native-freshness-result.json'),JSON.stringify(report,null,2));console.log(JSON.stringify(report,null,2));
 await invoke('desktop_close',{exit:true,confirmed:true});await until(async()=>child.exitCode!==null);
}finally{await browser?.close().catch(()=>{});child.kill();}

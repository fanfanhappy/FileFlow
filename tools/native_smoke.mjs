// Exercises the real desktop IPC and SQLite against disposable files only.
// Requires a debug Tauri build, which alone supports FILEFLOW_DEV_DATA_DIR.
import {chromium} from '@playwright/test';
import {spawn,spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
const project=path.resolve(import.meta.dirname,'..');
await fs.mkdir(path.join(project,'work'),{recursive:true});
const scratch=await fs.mkdtemp(path.join(project,'work','native-smoke-'));
const data=path.join(scratch,'data'),source=path.join(scratch,'source');
await fs.mkdir(data);await fs.mkdir(source);await fs.writeFile(path.join(source,'a.pdf'),'disposable-original-content');
// Seed an old-format database to verify migration and the automatic pre-upgrade backup.
const seed=spawnSync('python',['-c',`import sqlite3,json,sys
c=sqlite3.connect(sys.argv[1])
c.executescript('CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL,name TEXT NOT NULL);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT NOT NULL REFERENCES roots(id) ON DELETE CASCADE,payload TEXT NOT NULL,timestamp INTEGER NOT NULL);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT NOT NULL);')
c.execute('INSERT INTO roots VALUES(?,?,?)',('test-root',sys.argv[2],'临时测试目录'))
c.execute('INSERT INTO rules VALUES(?,?)',('test-rule',json.dumps(dict(id='test-rule',name='PDF 测试',enabled=True,priority=100,condition=dict(type='extension',value='pdf'),targetFolder='docs',renameTemplate='new_{stem}.{ext}'))))
c.commit()`,path.join(data,'fileflow.db'),source],{encoding:'utf8'});
assert.equal(seed.status,0,seed.stderr);
const port=19225;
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
 await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();
 await page.getByRole('button',{name:'授予写入权限…',exact:true}).click();
 let dialog=page.getByRole('dialog',{name:'确认目录权限变更',exact:true});
 assert.equal(await dialog.getByRole('button',{name:'确认变更'}).isEnabled(),false);
 await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认变更'}).click();
 await until(async()=>!await dialog.count());
 await page.getByRole('button',{name:'文件整理 检查整理前后的变化',exact:true}).click();
 await page.getByRole('button',{name:'生成预览',exact:true}).click();
 await until(async()=>await page.getByRole('button',{name:'执行所选 1 项',exact:true}).isEnabled());
 await page.getByRole('button',{name:'执行所选 1 项',exact:true}).click();
 dialog=page.getByRole('dialog',{name:'确认执行整理',exact:true});
 assert.equal(await dialog.getByRole('button',{name:'确认执行',exact:true}).isEnabled(),false);
 assert.equal(await fs.readFile(path.join(source,'a.pdf'),'utf8'),'disposable-original-content');
 await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认执行',exact:true}).click();
 await until(async()=>await page.getByRole('button',{name:'查看详情',exact:true}).count());
 assert.equal(await fs.readFile(path.join(source,'docs','new_a.pdf'),'utf8'),'disposable-original-content');
 await page.getByRole('button',{name:'查看详情',exact:true}).click();
 await page.getByRole('button',{name:'撤销本批次…',exact:true}).click();
 dialog=page.getByRole('dialog',{name:'确认撤销本批次',exact:true});
 assert.equal(await dialog.getByRole('button',{name:'确认撤销',exact:true}).isEnabled(),false);
 await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认撤销',exact:true}).click();
 await until(async()=>await page.getByRole('dialog',{name:'操作批次详情',exact:true}).count());
 await page.getByRole('button',{name:'关闭',exact:true}).click();
 assert.equal(await fs.readFile(path.join(source,'a.pdf'),'utf8'),'disposable-original-content');
 console.log('PASS real desktop scan, permission confirmation, move confirmation, persistent history and undo confirmation');
 await page.getByRole('button',{name:'规则管理'}).click();
 await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 assert.ok((await editor.boundingBox()).width>850);
 await editor.getByLabel('规则名称',{exact:true}).fill('待删测试规则');
 assert.equal(await editor.getByRole('switch').count(),0);
 await page.screenshot({path:path.join(project,'work','native-visual-editor.png'),fullPage:true});
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();
 await until(async()=>!await editor.count());
 await page.getByRole('button',{name:'删除规则：待删测试规则',exact:true}).click();
 const removal=page.getByRole('dialog',{name:'删除规则',exact:true});
 assert.equal((await invoke('rules_list')).length,2);
 await removal.getByRole('button',{name:'确认删除',exact:true}).click();
 await until(async()=>!await removal.count());
 assert.equal((await invoke('rules_list')).length,1);
 console.log('PASS real desktop redesigned rule editor, saved card, card deletion confirmation and SQLite deletion');

 for(const action of ['copy','rename']){
  const rule=(await invoke('rules_list'))[0];await invoke('rule_save',{rule:{...rule,action}});
  await invoke('scan_start',{rootId:'test-root'});
  const preview=await invoke('preview_create',{rootId:'test-root',profileId:'default'});
  assert.equal(preview.counts.ready,1);
  await assert.rejects(invoke('plan_execute',{id:preview.batch.id,token:preview.batch.token,selected:[preview.rows[0].id],confirmed:false}));
  const done=await invoke('plan_execute',{id:preview.batch.id,token:preview.batch.token,selected:[preview.rows[0].id],confirmed:true});assert.equal(done.counts.done,1);
  const undone=await invoke('batch_undo',{id:preview.batch.id,token:preview.batch.token,confirmed:true});assert.equal(undone.counts.undone,1);
 }
 const testResult=await invoke('rule_test',{rootId:'test-root',rule:(await invoke('rules_list'))[0],offset:0,filter:'all'});assert.equal(testResult.matched,1);assert.equal(testResult.rows.length,1);assert.equal(testResult.rows[0].explanation.matched,true);
 console.log('PASS real desktop copy/rename, backend confirmation rejection, persistent undo and rule explanations');
 const originalRule=(await invoke('rules_list'))[0];
 await invoke('rule_save',{rule:{...originalRule,actions:[{action:'rename',renameTemplate:'中文_{name}'},{action:'copy',targetFolder:'副本'},{action:'move',targetFolder:'年份/{year}'},{action:'recycle'}]}});
 await invoke('scan_start',{rootId:'test-root'});
 const chainTest=await invoke('rule_test',{rootId:'test-root',rule:(await invoke('rules_list'))[0],offset:0,filter:'all'});assert.equal(chainTest.matched,1);assert.equal(chainTest.rows.length,4);
 await page.getByRole('button',{name:'文件整理 检查整理前后的变化',exact:true}).click();
 await page.getByRole('button',{name:'生成预览',exact:true}).click();
 await until(async()=>await page.getByRole('button',{name:'执行所选 4 项',exact:true}).isEnabled());
 const chain=(await invoke('preview_list'))[0];
 await page.getByRole('button',{name:'执行所选 4 项',exact:true}).click();
 const chainConfirm=page.getByRole('dialog',{name:'确认执行整理',exact:true});await chainConfirm.getByRole('checkbox').check();await chainConfirm.getByRole('button',{name:'确认执行',exact:true}).click();
 await until(async()=>(await invoke('preview_page',{id:chain.batch.id,offset:0,filter:'all'})).batch.status==='completed');
 const chainDone=await invoke('preview_page',{id:chain.batch.id,offset:0,filter:'all'});assert.equal(chainDone.counts.done,4);
 const chainUndo=await invoke('batch_undo',{id:chain.batch.id,token:chain.batch.token,confirmed:true});assert.equal(chainUndo.counts.undone,4);assert.equal(await fs.readFile(path.join(source,'a.pdf'),'utf8'),'disposable-original-content');
 await invoke('rule_save',{rule:originalRule});
 console.log('PASS Chinese rename/copy/move/recycle chain UI confirmation, step logging, rule tester and reverse undo');
 await fs.writeFile(path.join(source,'copy.pdf'),'disposable-original-content');
 await page.getByRole('button',{name:'重复文件 内容校验与安全隔离',exact:true}).click();
 await page.getByRole('button',{name:'开始检测',exact:true}).click();
 await until(async()=>await page.getByText('2 份相同内容',{exact:true}).count());
 const persistedDuplicates=await invoke('duplicates_latest',{rootId:'test-root'});assert.equal(persistedDuplicates.total,1);
 await assert.rejects(invoke('duplicates_preview',{id:persistedDuplicates.id,selected:['a.pdf','copy.pdf'],profileId:'default'}));
 await page.getByRole('button',{name:'选择本页副本，保留每组首份',exact:true}).click();
 await page.getByRole('button',{name:'生成隔离预览（1）',exact:true}).click();
 await until(async()=>await page.getByRole('button',{name:'执行所选 1 项',exact:true}).isEnabled());
 const isolated=(await invoke('preview_list'))[0];
 await page.getByRole('button',{name:'执行所选 1 项',exact:true}).click();
 const isolationConfirm=page.getByRole('dialog',{name:'确认执行整理',exact:true});
 await isolationConfirm.getByRole('checkbox').check();await isolationConfirm.getByRole('button',{name:'确认执行',exact:true}).click();
 await until(async()=>(await invoke('preview_page',{id:isolated.batch.id,offset:0,filter:'all'})).batch.status==='completed');
 assert.equal(await fs.readFile(path.join(source,'a.pdf'),'utf8'),'disposable-original-content');
 assert.equal(await fs.stat(path.join(source,'copy.pdf')).then(()=>true,()=>false),false);
 const reversed=await invoke('batch_undo',{id:isolated.batch.id,token:isolated.batch.token,confirmed:true});assert.equal(reversed.counts.undone,1);
 assert.equal(await fs.readFile(path.join(source,'copy.pdf'),'utf8'),'disposable-original-content');
 console.log('PASS duplicate SHA-256 detection, persisted groups, retained original, isolation UI confirmation and undo');

 // Smart templates, reversible target backup and name-only duplicate clues.
 await invoke('rule_save',{rule:{...originalRule,action:'copy',condition:{type:'nameEquals',value:'a.pdf'},targetFolder:'docs',renameTemplate:'{filename}_{counter}.{extension}',conflict:'backupReplace',actions:[]}});
 const oldTarget=path.join(source,'docs','a_001.pdf');await fs.writeFile(oldTarget,'existing target to preserve');
 await invoke('scan_start',{rootId:'test-root'});const replacement=await invoke('preview_create',{rootId:'test-root',profileId:'default'});assert.equal(replacement.counts.ready,2);
 const replaced=await invoke('plan_execute',{id:replacement.batch.id,token:replacement.batch.token,selected:replacement.rows.filter(r=>r.state==='ready').map(r=>r.id),confirmed:true});assert.equal(replaced.counts.done,2);
 assert.equal(await fs.readFile(oldTarget,'utf8'),'disposable-original-content');
 const restoredTarget=await invoke('batch_undo',{id:replacement.batch.id,token:replacement.batch.token,confirmed:true});assert.equal(restoredTarget.counts.undone,2);assert.equal(await fs.readFile(oldTarget,'utf8'),'existing target to preserve');await fs.unlink(oldTarget);
 await invoke('rule_save',{rule:{...originalRule,action:'copy',condition:{type:'nameEquals',value:'a.pdf'},targetFolder:'{env:项目}/{year}/{month}',variables:{项目:'测试归档'},renameTemplate:'{filename|upper}_{counter:4}.{extension|lower}',actions:[]}});
 await invoke('scan_start',{rootId:'test-root'});const smart=await invoke('preview_create',{rootId:'test-root',profileId:'default'});assert.ok(smart.rows.some(r=>r.target.includes('测试归档')&&r.target.endsWith('A_0001.pdf')));await invoke('preview_discard',{id:smart.batch.id});
 for(const folder of ['名甲','名乙'])await fs.mkdir(path.join(source,folder));await fs.writeFile(path.join(source,'名甲','同名.pdf'),'one');await fs.writeFile(path.join(source,'名乙','同名.pdf'),'two');
 const named=await invoke('duplicates_start',{rootId:'test-root'});assert.ok(named.nameGroups.some(g=>g.name==='同名.pdf'&&g.files.length===2));assert.ok(!named.groups.some(g=>g.files.some(f=>f.path.includes('同名.pdf'))));
 for(const folder of ['名甲','名乙']){await fs.unlink(path.join(source,folder,'同名.pdf'));await fs.rmdir(path.join(source,folder));}
 await invoke('rule_save',{rule:originalRule});
 console.log('PASS smart filename/counter/modifiers/custom variables, explicit backup replacement and reverse undo, same-name clues without false content duplicates');
 const templateId=await invoke('profile_from_template',{id:'downloads'});
 assert.equal((await invoke('profiles_list')).find(p=>p.id===templateId).enabled,false);
 await assert.rejects(invoke('preview_create',{rootId:'test-root',profileId:templateId}));
 const duplicateProfileId=await invoke('profile_duplicate',{id:templateId});
 assert.equal((await invoke('rules_list')).filter(r=>r.profileId===duplicateProfileId).length,3);
 const savedBackup=await invoke('profile_backup',{id:duplicateProfileId});
 await assert.rejects(invoke('profile_delete',{id:duplicateProfileId,confirmed:false}));
 await invoke('profile_delete',{id:duplicateProfileId,confirmed:true});
 const restoredId=await invoke('profile_restore',{id:savedBackup});
 const restored=(await invoke('profiles_list')).find(p=>p.id===restoredId);assert.equal(restored.enabled,false);assert.equal(restored.rootIds.length,0);assert.ok(restored.name.endsWith('（恢复）'));
 assert.ok((await invoke('rules_list')).filter(r=>r.profileId===restoredId).every(r=>!r.enabled));
 await invoke('profile_delete',{id:restoredId,confirmed:true});await invoke('profile_delete',{id:templateId,confirmed:true});
 const settings=(await invoke('profiles_list'))[0];const pendingProfile=await invoke('preview_create',{rootId:'test-root',profileId:'default'});
 await invoke('profile_save',{profile:{...settings,enabled:false}});
 await assert.rejects(invoke('preview_create',{rootId:'test-root',profileId:'default'}));
 await assert.rejects(invoke('plan_execute',{id:pendingProfile.batch.id,token:pendingProfile.batch.token,selected:pendingProfile.rows.filter(r=>r.state==='ready').map(r=>r.id),confirmed:true}));
 await invoke('profile_save',{profile:settings});await invoke('preview_discard',{id:pendingProfile.batch.id});
 assert.equal((await invoke('rules_list')).length,1);
 console.log('PASS profile templates, independent copies, disable gate, backup, confirmed delete and restore as disabled copy');
 // Independent monitor: real Windows events, a growing download, explicit auto authority, and undo.
 await invoke('rule_save',{rule:{...originalRule,action:'move',condition:{type:'nameStartsWith',value:'监控_'},actions:[]}});
 await page.getByRole('button',{name:'文件夹监控 稳定检测与自动整理',exact:true}).click();
 await page.getByRole('button',{name:'新建监控',exact:true}).click();
 const monitorDialog=page.getByRole('dialog',{name:'设置文件夹监控',exact:true});
 await monitorDialog.getByLabel('文件稳定时间（秒）',{exact:true}).fill('5');
 await monitorDialog.getByLabel('排除目录',{exact:false}).fill('排除\ndocs');
 await monitorDialog.getByLabel('自动整理稳定文件，无需逐次确认',{exact:true}).check();
 assert.equal(await monitorDialog.getByRole('button',{name:'确认授权并保存',exact:true}).isEnabled(),false);
 await monitorDialog.getByLabel('我明确授权此监控按当前方案自动整理上述范围内的稳定文件。',{exact:true}).check();
 await monitorDialog.getByRole('button',{name:'确认授权并保存',exact:true}).click();await until(async()=>!await monitorDialog.count());
 const independent=(await invoke('folder_monitor_list'))[0];assert.equal(independent.automatic,true);
 await assert.rejects(invoke('folder_monitor_save',{monitor:independent,confirmed:false}));
 await invoke('folder_monitor_control',{id:independent.id,state:'paused'});assert.equal((await invoke('folder_monitor_list'))[0].state,'paused');
 await invoke('folder_monitor_control',{id:independent.id,state:'running'});
 await fs.mkdir(path.join(source,'排除'));await fs.writeFile(path.join(source,'排除','监控_排除.pdf'),'excluded disposable');
 const temporary=path.join(source,'监控_下载.pdf.part'),finished=path.join(source,'监控_下载.pdf'),destination=path.join(source,'docs','new_监控_下载.pdf');
 await fs.writeFile(temporary,'chunk0');await delay(6500);assert.equal(await fs.stat(temporary).then(()=>true,()=>false),true);
 await fs.rename(temporary,finished);
 for(let i=0;i<4;i++){await fs.appendFile(finished,'growing'+i);await delay(1800);assert.equal(await fs.stat(finished).then(()=>true,()=>false),true);}
 await until(async()=>await fs.stat(destination).then(()=>true,()=>false),24000);
 assert.equal(await fs.readFile(destination,'utf8'),'chunk0growing0growing1growing2growing3');
 const automaticRun=await until(async()=>(await invoke('folder_monitor_runs')).find(r=>r.monitorId===independent.id&&r.status==='completed'));
 assert.ok(automaticRun.createdAt*1000>Date.now()-60000); // periodic fallback is 60s; Windows events expedited this run.
 assert.equal(await fs.readFile(path.join(source,'排除','监控_排除.pdf'),'utf8'),'excluded disposable');
 await until(async()=>await page.getByText('自动整理完成',{exact:true}).count());
 await page.screenshot({path:path.join(project,'work','native-monitor.png'),fullPage:true});
 await invoke('folder_monitor_control',{id:independent.id,state:'stopped'});
 await assert.rejects(invoke('folder_monitor_delete',{id:independent.id,confirmed:false}));await invoke('folder_monitor_delete',{id:independent.id,confirmed:true});
 const automaticBatch=await invoke('preview_page',{id:automaticRun.batchId,offset:0,filter:'all'});
 const automaticUndo=await invoke('batch_undo',{id:automaticBatch.batch.id,token:automaticBatch.batch.token,confirmed:true});assert.equal(automaticUndo.counts.undone,1);
 await fs.unlink(finished);await fs.unlink(path.join(source,'排除','监控_排除.pdf'));
 await invoke('folder_monitor_save',{monitor:{...independent,id:'restart-monitor-check',state:'paused',automatic:false,stableSeconds:30},confirmed:false});
 await invoke('rule_save',{rule:originalRule});
 console.log('PASS independent Folder Monitor UI authority, Windows events, growing file stability, exclusions, pause/close, automatic move logs and undo');
 const profile=(await invoke('profiles_list'))[0];await invoke('profile_save',{profile:{...profile,rootIds:['test-root'],monitorEnabled:true,intervalSeconds:30}});
 await until(async()=>{const status=await invoke('monitor_status');return status[0]?.checkedAt;},12000);
 let queue=await invoke('queue_list');assert.equal(queue.length,1);await invoke('queue_dismiss',{id:queue[0].id});
 await fs.writeFile(path.join(source,'b.pdf'),'new disposable content');
 await until(async()=> (await invoke('queue_list')).length===1,40000);
 queue=await invoke('queue_list');const pending=await invoke('queue_preview',{id:queue[0].id});assert.equal(pending.counts.ready,3);
 assert.equal(await fs.readFile(path.join(source,'b.pdf'),'utf8'),'new disposable content');
 assert.equal((await fs.readdir(path.join(source,'docs'))).length,0);
 console.log('PASS real interval monitor, SQLite pending queue, changed snapshot preview; no automatic file mutations');
 const result={version:info.version,scratch,checks:['independent Folder Monitor UI authority, native events, stability, exclusions, automatic move and undo','profile templates, independent copies, disable gate and backup recovery','old schema migration and database backup','native scan IPC','redesigned editor and card deletion confirmation','read-only default and explicit writable permission','move UI confirmation and history','undo UI confirmation','copy and rename IPC plus undo','backend rejects missing confirmation','30-second monitor detects changes and queues only','duplicate detection, isolation confirmation and undo'],completedAt:new Date().toISOString()};
 await fs.writeFile(path.join(project,'work','native-smoke-result.json'),JSON.stringify(result,null,2));
 console.log(JSON.stringify(result,null,2));
}finally{if(browser)await browser.close().catch(()=>{});child.kill();}

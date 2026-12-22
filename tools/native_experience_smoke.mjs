// Regression smoke for rule sorting, tray drafts and independent preference saves. Uses only owned debug data.
import {chromium} from '@playwright/test';
import {spawn,spawnSync} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';
const project=path.resolve(import.meta.dirname,'..');
const scratch=await fs.mkdtemp(path.join(project,'work','native-experience-'));
const data=path.join(scratch,'data'),source=path.join(scratch,'source');
await fs.mkdir(data);await fs.mkdir(source);
const sample=path.join(source,'中文样本.txt');await fs.writeFile(sample,'只读测试样本');
const seed=spawnSync('python',['-c',`import sqlite3,json,sys
c=sqlite3.connect(sys.argv[1]);c.executescript('CREATE TABLE roots(id TEXT PRIMARY KEY,path TEXT UNIQUE NOT NULL,name TEXT NOT NULL);CREATE TABLE scans(id TEXT PRIMARY KEY,root_id TEXT NOT NULL,payload TEXT NOT NULL,timestamp INTEGER NOT NULL);CREATE TABLE rules(id TEXT PRIMARY KEY,payload TEXT NOT NULL);')
c.execute('INSERT INTO roots VALUES(?,?,?)',('sort-root',sys.argv[2],'拖动验证'))
for i in range(24):
 r=dict(id='sort-'+str(i),name='规则 '+str(i+1),enabled=True,priority=1000-i*10,condition=dict(type='extension',value='txt'),targetFolder='归档',renameTemplate='{stem}.{ext}',action='copy')
 c.execute('INSERT INTO rules VALUES(?,?)',(r['id'],json.dumps(r)))
c.commit()`,path.join(data,'fileflow.db'),source],{encoding:'utf8'});assert.equal(seed.status,0,seed.stderr);
const delay=ms=>new Promise(r=>setTimeout(r,ms));
async function until(fn){const end=Date.now()+25000;while(Date.now()<end){const value=await fn();if(value)return value;await delay(100);}throw Error('Native rule sort timed out: '+output.slice(-1500));}
let child,browser,page,server,output='',verified=false;
async function call(command,args={}){return page.evaluate(({command,args})=>window.__TAURI_INTERNALS__.invoke(command,args),{command,args});}
try{
 const available=await fetch('http://127.0.0.1:5173').then(r=>r.ok,()=>false);
 if(!available){server=spawn(process.execPath,['node_modules/vite/bin/vite.js','--host','127.0.0.1','--port','5173','--strictPort'],{cwd:project,windowsHide:true,stdio:'ignore'});await until(()=>fetch('http://127.0.0.1:5173').then(r=>r.ok,()=>false));}
 child=spawn(path.join(project,'src-tauri/target/debug/fileflow.exe'),[],{cwd:project,windowsHide:true,env:{...process.env,FILEFLOW_DEV_DATA_DIR:data,WEBVIEW2_USER_DATA_FOLDER:path.join(scratch,'webview'),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:'--remote-debugging-port=19259'},stdio:['ignore','pipe','pipe']});
 child.stdout.on('data',b=>output+=b);child.stderr.on('data',b=>output+=b);
 await until(()=>fetch('http://127.0.0.1:19259/json/version').then(r=>r.ok,()=>false));
 browser=await chromium.connectOverCDP('http://127.0.0.1:19259');
 page=await until(async()=>{for(const c of browser.contexts())for(const p of c.pages())if(await p.locator('.app').count())return p;});
 assert.ok((await call('app_info')).dataDirectory.toLowerCase().includes(path.basename(scratch).toLowerCase()));verified=true;
 const profile=(await call('profiles_list')).find(p=>p.id==='default');
 await call('profile_save',{profile:{...profile,rootIds:['sort-root']}});
 await page.locator('aside .lh-side-item').filter({hasText:'拖动验证'}).click();
 await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 const rows=page.locator('.lh-rule-row:visible');await until(async()=>(await rows.count())===24);
 const first=rows.first(),third=rows.nth(2),handle=third.getByRole('button',{name:/^调整规则顺序/});
 let a=await handle.boundingBox(),b=await first.boundingBox();
 await page.mouse.move(a.x+a.width/2,a.y+a.height/2);await page.mouse.down();await page.mouse.move(b.x+150,b.y+8,{steps:15});
 await until(()=>first.evaluate(el=>el.classList.contains('sort-before')));
 await page.screenshot({path:path.join(scratch,'insertion.png')});await page.mouse.up();
 await until(async()=>(await rows.first().getAttribute('data-rule-id'))==='sort-2');
 let persisted=(await call('rules_list')).sort((a,b)=>b.priority-a.priority);assert.equal(persisted[0].id,'sort-2');
 // Hold near the lower edge: the list must scroll while the source stays captured.
 const scroll=page.locator('.rules-grid-scroll'),scrollBox=await scroll.boundingBox();
 a=await rows.first().getByRole('button',{name:/^调整规则顺序/}).boundingBox();
 await page.mouse.move(a.x+a.width/2,a.y+a.height/2);await page.mouse.down();await page.mouse.move(scrollBox.x+180,scrollBox.y+scrollBox.height-10,{steps:12});
 await until(()=>scroll.evaluate(el=>el.scrollTop>120));
 await page.keyboard.press('Escape');await page.mouse.up();assert.equal((await call('rules_list')).sort((a,b)=>b.priority-a.priority)[0].id,'sort-2');
 // A reverse keyboard move also persists through the same transaction command.
 await scroll.evaluate(el=>el.scrollTop=0);
 await rows.first().getByRole('button',{name:/^调整规则顺序/}).press('Alt+ArrowDown');
 await until(async()=>(await rows.first().getAttribute('data-rule-id'))==='sort-0');
 persisted=(await call('rules_list')).sort((a,b)=>b.priority-a.priority);assert.equal(persisted[1].id,'sort-2');
 // Verify tray hide preserves a dirty rule in the real Windows app.
 await rows.first().getByRole('button',{name:/^编辑规则/}).click();
 let editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByLabel('规则名称',{exact:true}).fill('托盘恢复的中文草稿');await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await until(()=>page.locator('.lh-draft-banner').isVisible());await page.getByRole('button',{name:'关闭窗口',exact:true}).click();
 await until(async()=>(await call('desktop_status')).windowVisible===false);
 await call('desktop_action',{action:'show'});await until(async()=>(await call('desktop_status')).windowVisible===true);
 await page.getByRole('button',{name:'编辑规则：托盘恢复的中文草稿',exact:true}).click();editor=page.getByRole('dialog',{name:'编辑规则',exact:true});assert.equal(await editor.getByLabel('规则名称',{exact:true}).inputValue(),'托盘恢复的中文草稿');
 const actionIssues=await editor.evaluate(el=>[...el.querySelectorAll('button')].filter(b=>b.offsetWidth&&b.textContent.trim()&&b.closest('.rule-card-actions')).filter(b=>b.scrollWidth>b.clientWidth+1||b.scrollHeight>b.clientHeight+1).map(b=>b.textContent));assert.deepEqual(actionIssues,[]);
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 // A numeric draft does not block another independent preference from saving.
 await page.getByRole('button',{name:'设置与授权',exact:true}).click();await page.locator('.settings-flat-details>summary').click();
 const ttl=page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true});await ttl.fill('4');await ttl.blur();await page.getByRole('checkbox',{name:'默认包含隐藏和系统项',exact:true}).check();
 await until(async()=>(await call('settings_get')).values.includeSpecial===true);assert.equal((await call('settings_get')).values.previewTtlMinutes,15);assert.equal(await ttl.inputValue(),'4');await ttl.fill('20');await ttl.blur();await until(async()=>(await call('settings_get')).values.previewTtlMinutes===20);
 await page.screenshot({path:path.join(scratch,'preferences.png')});
 assert.equal(await fs.readFile(sample,'utf8'),'只读测试样本');assert.deepEqual(await fs.readdir(source),['中文样本.txt']);
 await page.screenshot({path:path.join(scratch,'sorted.png')});
 const result={scratch,checks:['Windows WebView pointer drag with native file drop enabled','insertion indicator','atomic SQLite order','edge auto scroll','Escape cancellation','keyboard reorder','native tray hide preserves unsaved rule','native preference save isolates invalid draft','complete editor action text','user files unchanged'],completedAt:new Date().toISOString()};
 await fs.writeFile(path.join(project,'work/native-experience-result.json'),JSON.stringify(result,null,2));console.log(JSON.stringify(result,null,2));
 await call('desktop_close',{exit:true,confirmed:true});await until(()=>child.exitCode!==null);assert.equal(child.exitCode,0);
}finally{if(browser&&verified)await browser.close().catch(()=>{});if(child?.exitCode===null)child.kill();if(server?.exitCode===null)server.kill();}

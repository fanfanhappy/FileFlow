// Captures the real frontend with synthetic, memory-only demonstration data.
// No native app, filesystem IPC, execution or authorization changes are available.
import {chromium} from '@playwright/test';
import {spawn} from 'node:child_process';
import fs from 'node:fs/promises';
import path from 'node:path';
import assert from 'node:assert/strict';

const root=path.resolve(import.meta.dirname,'..');
const output=path.join(root,'work','readme');
await fs.mkdir(output,{recursive:true});
const server=spawn(process.execPath,[path.join(root,'node_modules/vite/bin/vite.js'),'--host','127.0.0.1','--port','5196','--strictPort'],{cwd:root,windowsHide:true,stdio:['ignore','pipe','pipe']});
let serverOutput='',browser;
server.stdout.on('data',b=>serverOutput+=b);server.stderr.on('data',b=>serverOutput+=b);
const delay=ms=>new Promise(resolve=>setTimeout(resolve,ms));
try{
 const deadline=Date.now()+20000;
 while(true){
  if(server.exitCode!==null)throw Error(serverOutput);
  try{if((await fetch('http://127.0.0.1:5196',{signal:AbortSignal.timeout(1000)})).ok)break;}catch{}
  if(Date.now()>deadline)throw Error('Documentation server unavailable: '+serverOutput);
  await delay(150);
 }
 browser=await chromium.launch({headless:true,executablePath:process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE||'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe'});
 const context=await browser.newContext({viewport:{width:1440,height:960},deviceScaleFactor:1,locale:'zh-CN',timezoneId:'Asia/Hong_Kong',reducedMotion:'reduce'});
 await context.addInitScript(version=>{
  const now=Math.floor(Date.now()/1000),MB=1024*1024;
  const roots=[{id:'downloads',name:'下载资料',path:'D:\\示例资料\\下载',access:'readWrite'},{id:'archive',name:'分类归档',path:'D:\\示例资料\\归档',access:'readWrite'},{id:'office',name:'办公文件',path:'D:\\示例资料\\办公',access:'readOnly'}];
  const profiles=[{id:'default',name:'下载目录分类',enabled:true,rootIds:['downloads'],monitorEnabled:false,intervalSeconds:60},{id:'office',name:'办公文件归档',enabled:true,rootIds:['office'],monitorEnabled:false,intervalSeconds:60},{id:'photos',name:'照片按月归档',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
  const specs=[
   ['PDF 文档归档','pdf','copy','文档/PDF',true],['办公文档分类','docx','move','文档/Word',true],
   ['图片按月归档','jpg','move','图片/{year}/{month}',true],['视频分类整理','mp4','move','视频/{year}',true],
   ['音频文件归档','flac','copy','音频',true],['压缩包集中存放','zip','move','压缩包',true],
   ['临时文件暂存','tmp','recycle','',false],['使用说明保留','md','ignore','',true]
  ];
  const rules=specs.map(([name,extension,action,targetFolder,enabled],i)=>({id:'demo-rule-'+i,name,enabled,priority:100-i,condition:{type:'extension',value:extension},action,profileId:'default',sourceRootIds:[],targetRootId:'archive',targetFolder,renameTemplate:'{filename}.{extension}',conflict:'skip',preserveStructure:false,actions:[],variables:{}}));
  const groups=[
   ['文档','文档',[['产品需求说明.pdf',4.8],['年度项目预算.xlsx',2.6],['合作协议.docx',1.4],['项目进度汇报.pdf',8.2]]],
   ['图片','图片',[['海边日落.jpg',14.8],['城市街景.jpg',18.4],['产品视觉稿.png',25.6]]],
   ['视频','视频',[['项目演示.mp4',742],['旅行记录.mp4',486]]],
   ['音乐','音乐',[['钢琴练习.flac',32.4],['会议录音.mp3',18.6]]],
   ['其他','安装与压缩包',[['设计素材.zip',182],['工具安装包.exe',116],['历史资料.7z',68]]]
  ];
  const entries=[],totals={};let bytes=0,files=0;
  for(const [category,folder,items] of groups){
   const size=items.reduce((sum,entry)=>sum+Math.round(entry[1]*MB),0);
   entries.push({path:folder,parent:'',name:folder,extension:'',directory:true,size,files:items.length,modified:now-3600,readonly:false,category,categories:{[category]:size}});
   for(const [name,value] of items)entries.push({path:folder+'/'+name,parent:folder,name,extension:name.split('.').at(-1),directory:false,size:Math.round(value*MB),files:1,modified:now-3600,readonly:false,category,categories:{[category]:Math.round(value*MB)}});
   totals[category]=(totals[category]||0)+size;bytes+=size;files+=items.length;
  }
  entries.unshift({path:'',parent:'',name:'下载资料',extension:'',directory:true,size:bytes,files,modified:now,readonly:false,category:'其他',categories:totals});
  const scan={id:'demo-scan',rootId:'downloads',entries,warnings:[],skipped:0,cancelled:false,timestamp:now};
  const operations=[
   ['文档/产品需求说明.pdf','文档/PDF/产品需求说明.pdf','copy','ready',rules[0],[]],
   ['文档/合作协议.docx','文档/Word/合作协议.docx','move','ready',rules[1],[]],
   ['图片/海边日落.jpg','图片/2026/12/海边日落.jpg','move','ready',rules[2],[]],
   ['视频/项目演示.mp4','视频/2026/项目演示.mp4','move','ready',rules[3],[]],
   ['安装与压缩包/设计素材.zip','压缩包/设计素材.zip','move','conflict',rules[5],['目标文件已存在；当前策略为跳过，原文件保留。']],
   ['文档/年度项目预算.xlsx','','ignore','unmatched',null,['未命中当前方案，不执行文件操作。']]
  ].map(([source,target,action,state,rule,reasons],i)=>({id:'demo-operation-'+i,source,target,action,state,reasons,sourceRootId:'downloads',targetRootId:'archive',targetRootName:'分类归档',rule:rule?.name||'',matchedRules:rule?[rule.name]:[],size:entries.find(e=>e.path===source)?.size||0}));
  const preview={batch:{id:'demo-preview',rootId:'downloads',profileId:'default',profileName:profiles[0].name,scanId:scan.id,token:'demonstration-only',status:'preview',createdAt:now,expiresAt:now+3600},rows:operations,counts:{ready:4,conflict:1,unmatched:1},total:6,offset:0};
  const monitors=[{id:'downloads-watch',rootId:'downloads',profileId:'default',state:'running',intervalSeconds:60,stableSeconds:30,recursive:true,excluded:['临时下载'],automatic:false},{id:'office-watch',rootId:'office',profileId:'office',state:'paused',intervalSeconds:120,stableSeconds:60,recursive:true,excluded:[],automatic:false}];
  const runs=monitors.map((m,i)=>({id:'demo-run-'+i,monitorId:m.id,createdAt:now-60,lastAt:now-60,firstAt:now-3600,observations:i?1:12,status:i?'observing':'preview',message:i?'目录监控已暂停，等待恢复。':'发现 4 个稳定文件，已生成待确认预览。',stableFiles:i?0:4,batchId:i?null:preview.batch.id,rootName:roots.find(r=>r.id===m.rootId).name,rootPath:roots.find(r=>r.id===m.rootId).path,profileName:profiles.find(p=>p.id===m.profileId).name}));
  const values={startupPage:'scanner',closeBehavior:'tray',defaultProfileId:'default',includeSpecial:false,scanPageSize:500,previewPageSize:200,previewTtlMinutes:15,restoreSnapshot:true,defaultConflict:'skip',monitorIntervalSeconds:60,monitorStableSeconds:30,monitorRecursive:true,monitorExcluded:[]};
  Object.assign(window,{readmeCalls:[],readmeUnknown:[]});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:()=>{}}});
  Object.defineProperty(window,'isTauri',{value:true});
  let callback=0;
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:()=>++callback,unregisterCallback:()=>{},invoke:async(cmd,args={})=>{
   window.readmeCalls.push(cmd);
   if(cmd==='plugin:event|listen')return ++callback;
   if(cmd==='plugin:event|unlisten'||cmd==='plugin:event|emit'||cmd==='retention_hold')return;
   if(cmd==='settings_get')return{schemaVersion:1,revision:0,values,defaults:values};
   if(cmd==='app_info')return{version};
   if(cmd==='attention_summary')return{total:1,urgent:0,monitorAttention:0};
   if(cmd==='root_list')return roots;if(cmd==='profiles_list')return profiles;if(cmd==='rules_list')return rules;
   if(cmd==='scan_latest'||cmd==='scan_start')return scan;
   if(cmd==='drop_pending')return null;
   if(cmd==='drop_list')return[];
   if(cmd==='onboarding_status')return{needsSetup:false,showUpgrade:false,revision:0,version};
   if(cmd==='folder_monitor_attention')return[];
   if(cmd==='queue_list')return{items:[],total:0,offset:0,limit:50};
   if(cmd==='preview_list')return{items:[{batch:preview.batch,counts:preview.counts}],total:1,offset:0,limit:50};
   if(cmd==='pending_summary')return{discovered:0,ready:1,expired:0};
   if(cmd==='monitor_status')return[];
   if(cmd==='preview_create'||cmd==='preview_page')return preview;
   if(cmd==='preview_blocked_write_roots')return[];
   if(cmd==='scan_entries_query')return null;
   if(cmd==='duplicate_protection_get')return{revision:0,managed:[],prefixes:[]};
   if(cmd==='folder_monitor_list')return monitors;if(cmd==='folder_monitor_latest_runs')return runs.map(r=>({...r,important:r.status==='preview'?r:null}));
   if(cmd==='folder_monitor_archives')return[];
   if(cmd==='desktop_status')return{trayReady:true,windowVisible:true,monitoringPaused:false,quitting:false,running:1,paused:1,stopped:0,legacy:0,pending:1,error:''};
   if(cmd==='dropzone_status')return{visible:false,profileId:'default',profiles,state:'idle',message:'拖入文件，先生成预览',count:0,requestId:null};
   if(cmd==='sendto_status')return{installed:false,needsUpdate:false,conflict:false,directory:'示例发送到'};
   if(cmd==='modern_menu_status')return{supported:true,extensionReady:true,packageReady:false,installed:false,needsUpdate:false,message:'等待受信任的签名身份包'};
   if(cmd==='shell_status')return{installed:false,needsUpdate:false,conflict:false};
   if(cmd==='autostart_status')return false;
   if(cmd==='maintenance_overview')return{databaseBytes:262144,databaseWalBytes:0,schemaVersion:10,historyBatches:1,pendingPreviews:1,scanSnapshots:1,profiles:3,rules:8,profileBackups:0,monitors:2,backups:[],backupIssues:0,backupListLimited:false,backupTotal:0};
   if(cmd==='retention_inventory')return{databaseBytes:262144,reclaimableBytes:0,reclaimableRecords:0,archiveRecords:0,warning:false,policy:{automatic:false,scanDays:30,previewDays:7,monitorDays:30,archiveDays:90}};
   window.readmeUnknown.push(cmd);throw Error('Documentation fixture refuses '+cmd);
  }}});
 },JSON.parse(await fs.readFile(path.join(root,'package.json'),'utf8')).version);
 const page=await context.newPage(),errors=[];
 page.on('pageerror',e=>errors.push(e.message));
 await page.goto('http://127.0.0.1:5196');
 await page.locator('.lh-folder-scroll').getByRole('button',{name:/下载资料/}).click();
 await page.getByRole('tab',{name:'文件',exact:true}).click();
 await page.getByRole('button',{name:'扫描',exact:true}).click();
 await page.getByRole('button',{name:'展开全部文件夹',exact:true}).click();
 await page.locator('.file-table tbody tr').nth(15).waitFor();
 await page.screenshot({path:path.join(output,'overview.png'),fullPage:true});
 await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 await page.locator('.compact-rule-card').nth(7).waitFor();
 await page.screenshot({path:path.join(output,'rules.png'),fullPage:true});
 await page.getByRole('tab',{name:'整理预览',exact:true}).click();
 await page.getByRole('button',{name:'生成预览',exact:true}).click();
 await page.locator('.organizer-page tbody tr').nth(4).waitFor();
 await page.screenshot({path:path.join(output,'preview.png'),fullPage:true});
 await page.locator('aside').getByRole('button',{name:'文件夹监控',exact:true}).click();
 await page.locator('.monitor-card').nth(1).waitFor();
 await page.screenshot({path:path.join(output,'monitor.png'),fullPage:true});
 await page.locator('aside').getByRole('button',{name:'设置与授权',exact:true}).click();
 await page.getByRole('button',{name:'设置分组：帮助与关于',exact:true}).click();
 await page.getByRole('button',{name:'重新打开首次配置向导',exact:true}).click();
 await page.locator('dialog.setup-dialog[open]').getByRole('button',{name:'下一步',exact:true}).click();
 await page.locator('dialog.setup-dialog[open] .setup-purpose').nth(5).waitFor();
 await page.screenshot({path:path.join(output,'first-use.png'),fullPage:true});
 const calls=await page.evaluate(()=>window.readmeCalls),unknown=await page.evaluate(()=>window.readmeUnknown);
 assert.deepEqual(unknown,[]);assert.deepEqual(errors,[]);
 assert.ok(!calls.some(c=>/^(plan_execute|batch_undo|root_permissions|rule_save|folder_monitor_save|shell_install|retention_execute)$/.test(c)));
 if(process.argv.includes('--write-docs')){
  const destination=path.join(root,'docs','images');await fs.mkdir(destination,{recursive:true});
  for(const name of ['overview.png','rules.png','preview.png','monitor.png','first-use.png'])await fs.copyFile(path.join(output,name),path.join(destination,name));
  await fs.copyFile(path.join(root,'src-tauri/icons/icon.png'),path.join(destination,'icon.png'));
 }
 console.log(JSON.stringify({screenshots:5,source:'real frontend with synthetic in-memory data',nativeAppAccess:false,fileMutations:false,unexpectedCommands:unknown,pageErrors:errors,output},null,2));
}finally{
 if(browser)await browser.close();
 if(server.exitCode===null){server.kill();await new Promise(resolve=>{server.once('exit',resolve);setTimeout(resolve,3000);});}
}

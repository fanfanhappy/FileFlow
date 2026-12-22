import {test,expect,type Page} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';

async function auditLayout(page:Page,screen:string,issues:string[]){
 const found=await page.evaluate(()=>{
  const bad:string[]=[];
  if(document.documentElement.scrollWidth>window.innerWidth+1){
   bad.push(`DOC_OVERFLOW scrollWidth=${document.documentElement.scrollWidth} > innerWidth=${window.innerWidth}`);
  }
  for(const el of document.querySelectorAll<HTMLElement>('.status-tag,.action-tag,.monitor-status,.monitor-mode,.summary-chip,.lh-hit-count')){
   const r=el.getBoundingClientRect();
   if(r.width===0||r.height===0)continue;
   if(r.height>34){
    bad.push(`CRUSHED_PILL .${el.className.toString().split(/\s+/).slice(0,2).join('.')} h=${Math.round(r.height)} w=${Math.round(r.width)} "${(el.textContent||'').trim().slice(0,20)}"`);
   }
  }
  for(const head of document.querySelectorAll<HTMLElement>('.panel-head')){
   const hr=head.getBoundingClientRect();
   if(hr.width===0||hr.height===0||!head.checkVisibility()||head.closest('[hidden]'))continue;
   if(hr.height>46){
    bad.push(`TALL_PANEL_HEAD h=${Math.round(hr.height)} (expected 44px single-line)`);
   }
   for(const sum of head.querySelectorAll<HTMLElement>('summary')){
    const sr=sum.getBoundingClientRect();
    if(!sr.width||!sr.height||!sum.checkVisibility())continue;
    if(Math.abs((sr.top+sr.bottom)/2-(hr.top+hr.bottom)/2)>4){
     bad.push(`MISALIGNED_HEAD_SUMMARY "${(sum.textContent||'').trim()}"`);
    }
   }
  }
  for(const sel of document.querySelectorAll<HTMLElement>('select.ff-select')){
   const sr=sel.getBoundingClientRect();
   if(!sr.width||!sr.height||!sel.checkVisibility()||sel.closest('[hidden]'))continue;
   if(sr.height>36){
    bad.push(`TALL_SELECT h=${Math.round(sr.height)}`);
   }
   const inner=sel.querySelector<HTMLElement>('button.ff-select-button');
   if(inner){
    const ir=inner.getBoundingClientRect();
    if(ir.height>0&&Math.abs((ir.top+ir.bottom)/2-(sr.top+sr.bottom)/2)>3.5){
     bad.push(`MISALIGNED_SELECT_TEXT h=${Math.round(sr.height)} innerTop=${Math.round(ir.top-sr.top)}`);
    }
   }
  }
  for(const lbl of document.querySelectorAll<HTMLElement>('.workflow-check, .ff-modal-radio-stack > label.lh-inline-check')){
   const lr=lbl.getBoundingClientRect();
   if(!lr.width||!lr.height||!lbl.checkVisibility()||lbl.closest('[hidden]'))continue;
   if(getComputedStyle(lbl).flexDirection!=='row'){
    bad.push(`VERTICAL_CHECK_LABEL "${(lbl.textContent||'').trim().slice(0,20)}"`);
   }
  }
  for(const sub of document.querySelectorAll<HTMLElement>('.lh-sub-bar')){
   const sr=sub.getBoundingClientRect();
   if(sr.width===0||sr.height===0||!sub.checkVisibility()||sub.closest('[hidden]'))continue;
   const maxH=sub.classList.contains('lh-dup-bar')?88:sub.classList.contains('lh-org-bar')?88:56;
   if(sr.height>maxH){
    bad.push(`TALL_SUB_BAR .${sub.className.split(/\s+/).slice(0,2).join('.')} h=${Math.round(sr.height)} (expected <=${maxH})`);
   }
  }
  for(const td of document.querySelectorAll<HTMLElement>('table td')){
   const tr=td.getBoundingClientRect();
   if(tr.width===0||tr.height===0)continue;
   for(const btn of td.querySelectorAll<HTMLElement>('button, summary')){
    const br=btn.getBoundingClientRect();
    if(br.width===0||br.height===0)continue;
    if(br.right>tr.right+2){
     bad.push(`CLIPPED_BTN_IN_TD "${(btn.textContent||'').trim().slice(0,20)}" btnRight=${Math.round(br.right)} > tdRight=${Math.round(tr.right)}`);
    }
    if(br.height>36){
     bad.push(`TALL_BTN_IN_TD "${(btn.textContent||'').trim().slice(0,20)}" h=${Math.round(br.height)}`);
    }
   }
  }
  const list=document.querySelector<HTMLElement>('.rules-grid.lh-rule-list');
  if(list&&list.getBoundingClientRect().width>200){
   const lw=list.getBoundingClientRect().width;
   for(const row of list.querySelectorAll<HTMLElement>('.compact-rule-card.lh-rule-row')){
    const rr=row.getBoundingClientRect();
    if(rr.width===0||rr.height===0)continue;
    if(rr.width<lw-4){
     bad.push(`NARROW_RULE_ROW rowW=${Math.round(rr.width)} < listW=${Math.round(lw)}`);
    }
    const main=row.querySelector<HTMLElement>('.lh-rule-main');
    if(main&&main.getBoundingClientRect().height>64){
     bad.push(`TALL_RULE_ROW mainH=${Math.round(main.getBoundingClientRect().height)} (expected <=64)`);
    }
   }
  }
  return bad.slice(0,25);
 });
 for(const item of found)issues.push(`[${screen}] ${item}`);
}

async function installLayoutFixture(page:Page){
 await page.addInitScript(()=>{
  window.localStorage.setItem('fileflow.themeMode','light');
  const roots=[
   {id:'r1',name:'Downloads',path:'C:\\Users\\Administrator\\Downloads',access:'readWrite'},
   {id:'r2',name:'Documents',path:'C:\\Users\\Administrator\\Documents',access:'readOnly'},
   {id:'r3',name:'桌面整理',path:'C:\\Users\\Administrator\\Desktop',access:'readWrite'}
  ];
  const scan={
   id:'s1',rootId:'r1',timestamp:1796260000,cancelled:false,skipped:0,warnings:[],
   entries:[
    {path:'',parent:'',name:'Downloads',extension:'',directory:true,size:5200000,files:4,modified:1796260000,readonly:false,category:'其他',categories:{'文档':3000000,'图片':1200000,'压缩包':1000000}},
    {path:'2026_季度汇报.pdf',parent:'',name:'2026_季度汇报.pdf',extension:'pdf',directory:false,size:3000000,files:1,modified:1796260000,readonly:false,category:'文档',categories:{'文档':3000000}},
    {path:'IMG_8842.jpg',parent:'',name:'IMG_8842.jpg',extension:'jpg',directory:false,size:1200000,files:1,modified:1796260000,readonly:false,category:'图片',categories:{'图片':1200000}},
    {path:'release-pkg.zip',parent:'',name:'release-pkg.zip',extension:'zip',directory:false,size:1000000,files:1,modified:1796260000,readonly:false,category:'压缩包',categories:{'压缩包':1000000}}
   ]
  };
  const rules=[
   {id:'rule1',name:'文档回收规则',enabled:true,priority:300,condition:{type:'extensions',values:['pdf','docx']},targetFolder:'文档归档',renameTemplate:'{name}',profileId:'default',action:'recycle'},
   {id:'rule2',name:'PDF 专属归档',enabled:true,priority:200,condition:{type:'extension',value:'pdf'},targetFolder:'文档归档/{year}',renameTemplate:'{name}',profileId:'default',action:'move'},
   {id:'rule3',name:'图片按拍摄年月整理',enabled:true,priority:100,condition:{type:'fileType',value:'image'},targetFolder:'图片/{exif_year}/{exif_month}',renameTemplate:'{name}',profileId:'default',action:'move'},
   {id:'rule4',name:'其余文件兜底归档',enabled:true,priority:1,condition:{type:'always'},targetFolder:'其他文件',renameTemplate:'{name}',profileId:'default',action:'move'}
  ];
  const preview={
   batch:{id:'b1',token:'tk1',rootId:'r2',profileId:'default',profileName:'默认方案',status:'preview',createdAt:1796260000,expiresAt:Math.floor(Date.now()/1000)+3600},
   total:2,offset:0,
   counts:{ready:1,blocked:1,conflict:0,unmatched:0,ignored:0,skipped:0},
   rows:[
    {id:'op1',sourceRootId:'r2',source:'Tencent Files\\3442669768\\nt_qq\\nt_data\\Emoji\\long-name-sample.jpg',targetRootId:'r2',targetRootName:'Documents',target:'.FileFlow_重复隔离\\2026-10-12\\long-name-sample.jpg',action:'move',state:'blocked',rule:'图片按拍摄年月整理',matchedRules:['图片按拍摄年月整理'],reasons:['源目录只有读取权限']},
    {id:'op2',sourceRootId:'r2',source:'report-2026.pdf',targetRootId:'r1',targetRootName:'Downloads',target:'文档归档\\report-2026.pdf',action:'move',state:'ready',rule:'PDF 专属归档',matchedRules:['PDF 专属归档'],reasons:[]}
   ]
  };
  const dup={id:'d1',rootId:'r1',createdAt:1796260000,cancelled:false,groups:[{hash:'h1',size:7549747,files:[{path:'a.jpg'},{path:'b.jpg'}]}],total:1,offset:0,reclaimableBytes:7549747,warnings:[],filesHashed:2,bytesHashed:15099494};
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='preview_blocked_write_roots')return ['r2'];if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='app_info')return{version:'4.2.0',buildTimestamp:'1796260000',executable:'D:\\FileFlow.exe',dataDirectory:'D:\\Data',upgradeMode:'installer'};
   if(cmd==='root_list')return roots;
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',enabled:true,rootIds:['r1'],monitorEnabled:false,intervalSeconds:60},{id:'photos',name:'照片归档',enabled:true,rootIds:['r2'],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='rules_list')return rules;
   if(cmd==='scan_latest')return scan;
   if(cmd==='preview_create'||cmd==='preview_rebuild'||cmd==='preview_page')return preview;
   if(cmd==='profile_simulate')return{rootId:'r1',rootName:'Downloads',totalFiles:42,matchedFiles:36,unmatchedFiles:6,skipped:0,scannedAt:1796260000,byRule:[{ruleId:'rule1',ruleName:'文档回收规则',enabled:true,matched:14,sampleFiles:['a.pdf']},{ruleId:'rule2',ruleName:'PDF 专属归档',enabled:true,matched:0,sampleFiles:[]},{ruleId:'rule3',ruleName:'图片按拍摄年月整理',enabled:true,matched:18,sampleFiles:['IMG_8842.jpg']},{ruleId:'rule4',ruleName:'其余文件兜底归档',enabled:true,matched:4,sampleFiles:['release-pkg.zip']}],unmatchedSamples:['misc/readme.md','temp/notes.log']};
   if(cmd==='duplicates_latest'||cmd==='duplicates_page')return dup;
   if(cmd==='folder_monitor_list')return[{id:'m1',rootId:'r1',profileId:'default',state:'running',automatic:false,intervalSeconds:60,stableSeconds:10,recursive:true,excluded:[]}];
   if(cmd==='folder_monitor_latest_runs'||cmd==='folder_monitor_attention'||cmd==='maintenance_areas'||cmd==='maintenance_backups'||cmd==='preview_list')return[];
   if(cmd==='authorization_overview')return roots.map((r,i)=>({root:r,profiles:[],monitors:[],rules:[],pendingBatches:0,historyBatches:0,queuedTasks:0,scanCount:1,lastScanAt:1796260000,unused:false,token:`t${i}`}));
   if(cmd==='authorization_probe')return{state:'available',message:'目录可访问',driveType:'local',availableBytes:50000000000,totalBytes:100000000000,checkedAt:1796260000};
   if(cmd==='maintenance_overview')return{databaseBytes:1048576,databaseWalBytes:0,schemaVersion:1,historyBatches:2,pendingPreviews:1,scanSnapshots:3,profiles:2,rules:4,profileBackups:0,monitors:1,backups:[],backupIssues:0,backupListLimited:false,backupTotal:0};
   if(cmd==='retention_inventory')return{policy:{automatic:false,snapshotKeep:5,snapshotDays:30,previewDays:7,observingLimit:200,observingDays:30,archiveDays:90,warningMb:512},groups:[],protections:[],candidates:[],reclaimableBytes:0,reclaimableRecords:0,archiveRecords:0,protectedBytes:0,logicalBytes:1048576,reusableBytes:0,databaseBytes:1048576,warning:false,recoveryReview:0,limited:false,checkedAt:1796260000};
   if(cmd==='desktop_status')return{monitoringPaused:false};
   if(cmd==='history_list')return{items:[{batch:{id:'h1',token:'t1',rootId:'r1',profileId:'default',profileName:'默认方案',status:'completed',createdAt:1796260000,expiresAt:1796269999},counts:{done:28,failed:0,blocked:0,conflict:0,undone:0}},{batch:{id:'h2',token:'t2',rootId:'r2',profileId:'photos',profileName:'照片归档',status:'completed',createdAt:1796250000,expiresAt:1796269999},counts:{done:12,failed:2,blocked:0,conflict:0,undone:0}}],total:2};
   if(['queue_list','exception_list'].includes(cmd))return{items:[],total:0};
   if(cmd==='attention_summary')return{total:1,urgent:0,monitorAttention:0};
   if(cmd==='shell_status')return{installed:true,needsUpdate:false,command:'FileFlow.exe'};
   if(cmd==='autostart_status')return false;
   if(cmd==='drop_pending'||cmd==='retention_hold'||cmd==='retention_release')return null;
   if(cmd==='background_status')return{paused:false,trayAvailable:true};
   throw Error('Unexpected cmd: '+cmd);
  }}});
 });

}

test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test('Linear x Hazel 6 shell and core workspaces have clean layout at 1000x650 and 1280x800 (Light & Dark)',async({page})=>{
 await installLayoutFixture(page);
 const issues:string[]=[];
 await page.goto('/');
 const sidebar=page.locator('aside');
 const tabs=page.locator('.lh-workspace-tabs');

 // Select Downloads folder in Hazel 6 sidebar
 await sidebar.getByRole('button',{name:/^Downloads/}).click();

 for(const [label,width,height] of [['compact',1000,650],['wide',1280,800]] as const){
  await page.setViewportSize({width,height});

  // 1. Rules Flow (True Hazel 6 x Linear Edge-to-Edge)
  await tabs.getByRole('tab',{name:'整理规则'}).click();
  await expect(page.locator('.lh-rule-warning')).toContainText('已覆盖此扩展名');
  await page.waitForTimeout(220);
  await auditLayout(page,`Rules-${label}`,issues);
  if(label==='wide'){
   await page.getByRole('button',{name:'检查已保存规则',exact:true}).click();
   await expect(page.locator('.lh-sim-strip')).toContainText('覆盖率 86%');
  }

  // 2. Scanner
  await tabs.getByRole('tab',{name:'文件'}).click();
  await page.waitForTimeout(220);
  await auditLayout(page,`Scanner-${label}`,issues);

  // 3. Organizer
  await tabs.getByRole('tab',{name:/^整理预览/}).click();
  if(label==='compact'){
   await page.getByRole('button',{name:'生成预览',exact:true}).click();
   await expect(page.locator('.organizer-table tbody tr')).toHaveCount(2);
  }
  await page.waitForTimeout(220);
  await auditLayout(page,`Organizer-${label}`,issues);

  // 4. Duplicates
  await tabs.getByRole('tab',{name:'查重'}).click();
  await page.waitForTimeout(220);
  await auditLayout(page,`Duplicates-${label}`,issues);

  // 5. Global views from Hazel sidebar
  await sidebar.getByRole('button',{name:/^待处理队列/}).click();
  await page.waitForTimeout(220);
  await auditLayout(page,`Tasks-${label}`,issues);
  await sidebar.getByRole('button',{name:/^文件夹监控/}).click();
  await page.waitForTimeout(220);
  await auditLayout(page,`Monitor-${label}`,issues);
  await sidebar.getByRole('button',{name:/^历史与恢复/}).click();
  await page.waitForTimeout(220);
  await auditLayout(page,`History-${label}`,issues);
  await sidebar.getByRole('button',{name:'设置与授权',exact:true}).click();
  await page.waitForTimeout(220);
  await auditLayout(page,`Settings-${label}`,issues);

  // Return to Downloads folder workspace
  await sidebar.getByRole('button',{name:/^Downloads/}).click();
 }

 // Dark Mode Showcase
 await sidebar.getByRole('button',{name:'切换为深色模式'}).click();
 await tabs.getByRole('tab',{name:'整理规则'}).click();
 await page.waitForTimeout(220);
 await auditLayout(page,'Rules-dark',issues);
 await tabs.getByRole('tab',{name:'查重'}).click();
 await page.waitForTimeout(220);
 await auditLayout(page,'Duplicates-dark',issues);
 await sidebar.getByRole('button',{name:/^文件夹监控/}).click();
 await page.waitForTimeout(220);
 await auditLayout(page,'Monitor-dark',issues);
 await sidebar.getByRole('button',{name:/^历史与恢复/}).click();
 await page.waitForTimeout(220);
 await auditLayout(page,'History-dark',issues);
 await sidebar.getByRole('button',{name:'设置与授权',exact:true}).click();
 await page.waitForTimeout(220);
 await auditLayout(page,'Settings-dark',issues);

 expect(issues,issues.join('\n')).toEqual([]);
});

async function auditActionText(page:Page,screen:string){
 const problems=await page.evaluate(()=>{
  const issues:string[]=[];
  const selector='.lh-sub-bar button:not(.lh-icon-btn):not(.compact-rule-open):not(.ff-select-button),.workflow-dialog-actions>button,.rule-card-actions>button,.settings-inline-actions>button,.record-actions>button,.monitor-row-controls>button';
  for(const button of document.querySelectorAll<HTMLElement>(selector)){
   const r=button.getBoundingClientRect();if(!r.width||!r.height||!button.checkVisibility()||button.closest('[hidden]'))continue;
   const text=(button.textContent||'').trim();if(!text)continue;
   if(button.scrollWidth>button.clientWidth+1||button.scrollHeight>button.clientHeight+1)issues.push(`content clipped: ${text}`);
   const minH=button.closest('.record-actions')?25.5:27.5;
   if(r.height<minH)issues.push(`small target: ${text} (${r.height})`);
   if(r.height>36)issues.push(`wrapped button: ${text} (${r.height})`);
   const walk=document.createTreeWalker(button,NodeFilter.SHOW_TEXT);let node:Node|null;
   while((node=walk.nextNode())){if(!node.textContent?.trim())continue;const range=document.createRange();range.selectNodeContents(node);for(const t of range.getClientRects()){if(t.width&&(t.left<r.left-1||t.right>r.right+1||t.top<r.top-1||t.bottom>r.bottom+1))issues.push(`text outside: ${text}`);}}
   const container=button.closest('.lh-sub-bar,.workflow-dialog-actions,.record-actions,.monitor-row-controls');const parent=container?.getBoundingClientRect();
   if(parent&&(r.left<parent.left-1||r.right>parent.right+1))issues.push(`action outside parent: ${text}`);
  }
  return [...new Set(issues)];
 });
 expect(problems,screen).toEqual([]);
}
test('action labels remain complete in compact workspaces and dialogs at 100, 125 and 150 percent display scales',async({browser})=>{
 test.setTimeout(90000);
 for(const scale of [1,1.25,1.5]){
  const context=await browser.newContext({viewport:{width:960,height:580},deviceScaleFactor:scale});const page=await context.newPage();
  try{
   await installSettingsFixture(page);await installLayoutFixture(page);await page.goto('/');const sidebar=page.locator('aside'),tabs=page.locator('.lh-workspace-tabs');
   await sidebar.getByRole('button',{name:/^Downloads/}).click();
   await tabs.getByRole('tab',{name:'整理规则'}).click();await auditActionText(page,`rules @ ${scale}`);
   await page.getByRole('button',{name:/^编辑规则/}).first().click();await auditActionText(page,`rule editor @ ${scale}`);await page.getByRole('button',{name:'关闭编辑',exact:true}).click();
   await tabs.getByRole('tab',{name:/^整理预览/}).click();await page.getByRole('button',{name:'生成预览',exact:true}).click();await auditActionText(page,`organizer @ ${scale}`);
   await tabs.getByRole('tab',{name:'查重'}).click();await auditActionText(page,`duplicates @ ${scale}`);
   await sidebar.getByRole('button',{name:/^文件夹监控/}).click();await auditActionText(page,`monitor @ ${scale}`);
   await sidebar.getByRole('button',{name:/^待处理队列/}).click();await auditActionText(page,`tasks @ ${scale}`);
   await sidebar.getByRole('button',{name:/^历史与恢复/}).click();await auditActionText(page,`history @ ${scale}`);
   await sidebar.getByRole('button',{name:'设置与授权',exact:true}).click();await auditActionText(page,`settings @ ${scale}`);
   await page.screenshot({path:`work/experience-scale-${scale}.png`,fullPage:true});
  }finally{await context.close();}
 }
});

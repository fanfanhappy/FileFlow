import {test,expect,type Page} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';

async function collectWhiteLeaks(page:Page,screenLabel:string,allLeaks:string[]){
 const leaks=await page.evaluate(()=>{
  const bad:string[]=[];
  const all=document.querySelectorAll<HTMLElement>('body *');
  for(const el of all){
   if(el.closest('.capacity')||el.classList.contains('primary')||el.classList.contains('status-dot')||el.tagName==='I'||el.tagName==='SVG'||el.tagName==='PATH'||el.tagName==='INPUT'&&((el as HTMLInputElement).type==='checkbox'||(el as HTMLInputElement).type==='range'))continue;
   const rect=el.getBoundingClientRect();
   if(rect.width<14||rect.height<14)continue;
   const st=getComputedStyle(el);
   if(st.visibility==='hidden'||st.display==='none'||Number(st.opacity)===0)continue;
   const bg=st.backgroundColor;
   const m=bg.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([0-9.]+))?\)/);
   if(m){
    const alpha=m[4]===undefined?1:Number(m[4]);
    if(alpha>=0.35){
     const [r,g,b]=[Number(m[1]),Number(m[2]),Number(m[3])];
     const lum=0.2126*r+0.7152*g+0.0722*b;
     if(lum>155){
      const cls=typeof el.className==='string'?el.className.trim().split(/\s+/).slice(0,3).join('.'):'';
      const parentCls=el.parentElement&&typeof el.parentElement.className==='string'?el.parentElement.className.trim().split(/\s+/).slice(0,2).join('.'):'';
      bad.push(`BG ${parentCls?'.'+parentCls+' > ':''}${el.tagName.toLowerCase()}${cls?'.'+cls:''} [${bg}] (${Math.round(rect.width)}x${Math.round(rect.height)}) "${(el.textContent||'').trim().slice(0,24)}"`);
     }
    }
   }
   // Check direct text readability (avoid dark-on-dark low-contrast text on non-disabled controls)
   const hasDirectText=Array.from(el.childNodes).some(n=>n.nodeType===3&&(n.textContent||'').trim().length>0);
   if(hasDirectText&&!el.matches(':disabled')&&!el.closest(':disabled')&&el.tagName!=='OPTION'&&el.tagName!=='OPTGROUP'&&el.tagName!=='SELECT'){
    const cm=st.color.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/);
    if(cm){
     const fgLum=0.2126*Number(cm[1])+0.7152*Number(cm[2])+0.0722*Number(cm[3]);
     if(fgLum<95){
      const cls=typeof el.className==='string'?el.className.trim().split(/\s+/).slice(0,3).join('.'):'';
      const parentCls=el.parentElement&&typeof el.parentElement.className==='string'?el.parentElement.className.trim().split(/\s+/).slice(0,2).join('.'):'';
      bad.push(`FG ${parentCls?'.'+parentCls+' > ':''}${el.tagName.toLowerCase()}${cls?'.'+cls:''} [${st.color}] "${(el.textContent||'').trim().slice(0,24)}"`);
     }
    }
   }
  }
  return bad.slice(0,30);
 });
 for(const item of leaks)allLeaks.push(`[${screenLabel}] ${item}`);
}

test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test('dark mode has ZERO white leaks across every workspace, all 5 settings tabs, and modals + P0 regressions',async({page})=>{
 await page.addInitScript(()=>{
  window.localStorage.setItem('fileflow.themeMode','dark');
  const scan={
   id:'s1',rootId:'r1',timestamp:1796260000,cancelled:false,skipped:0,warnings:[],
   entries:[
    {path:'',parent:'',name:'工作区',extension:'',directory:true,size:3000,files:3,modified:1796260000,readonly:false,category:'其他',categories:{'文档':1000,'压缩包':1500,'图片':500}},
    {path:'report.pdf',parent:'',name:'report.pdf',extension:'pdf',directory:false,size:1000,files:1,modified:1796260000,readonly:false,category:'文档',categories:{'文档':1000}},
    {path:'archive.zip',parent:'',name:'archive.zip',extension:'zip',directory:false,size:1500,files:1,modified:1796260000,readonly:false,category:'压缩包',categories:{'压缩包':1500}},
    {path:'photo.jpg',parent:'',name:'photo.jpg',extension:'jpg',directory:false,size:500,files:1,modified:1796260000,readonly:false,category:'图片',categories:{'图片':500}}
   ]
  };
  const rules=[
   {id:'low',name:'兜底规则',enabled:true,priority:1,condition:{type:'always'},targetFolder:'其他',renameTemplate:'{name}',profileId:'default',action:'move'},
   {id:'high',name:'非隐藏文档',enabled:true,priority:200,condition:{type:'hidden',value:false},targetFolder:'文档',renameTemplate:'{name}',profileId:'default',action:'move'}
  ];
  const roots=[
   {id:'r0',name:'',path:'D:\\',access:'readOnly'},
   {id:'r1',name:'01_基础分类',path:'D:\\Work\\01_基础分类',access:'readWrite'}
  ];
  const dup={id:'d1',rootId:'r1',createdAt:1796260000,cancelled:false,groups:[{hash:'h1',size:2048,files:[{path:'a.jpg'},{path:'b.jpg'}]}],total:1,offset:0,reclaimableBytes:2048,warnings:[],filesHashed:2,bytesHashed:4096};
  const authOverview=[
   {root:roots[0],profiles:[],monitors:[],rules:[],pendingBatches:1,historyBatches:0,queuedTasks:0,scanCount:1,lastScanAt:1796260000,unused:false,token:'t0'},
   {root:roots[1],profiles:[{id:'default',name:'默认方案'}],monitors:[{id:'m1',name:'01_基础分类'}],rules:[],pendingBatches:0,historyBatches:2,queuedTasks:0,scanCount:2,lastScanAt:1796260000,unused:false,token:'t1'}
  ];
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='app_info')return{version:'4.2.0',buildTimestamp:'1796260000',executable:'D:\\FileFlow.exe',dataDirectory:'D:\\Data',upgradeMode:'installer'};
   if(cmd==='root_list')return roots;
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',enabled:true,rootIds:['r1'],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='rules_list')return rules;
   if(cmd==='scan_latest')return scan;
   if(cmd==='duplicates_latest'||cmd==='duplicates_page')return dup;
   if(cmd==='folder_monitor_list')return[{id:'m1',rootId:'r1',profileId:'default',state:'running',automatic:false,intervalSeconds:60,stableSeconds:10,recursive:true,excluded:[]}];
   if(cmd==='folder_monitor_latest_runs')return[];
   if(cmd==='folder_monitor_attention')return[];
   if(cmd==='authorization_overview')return authOverview;
   if(cmd==='authorization_probe')return{state:'available',message:'目录可访问',driveType:'local',availableBytes:50000000000,totalBytes:100000000000,checkedAt:1796260000};
   if(cmd==='maintenance_overview')return{databaseBytes:1048576,databaseWalBytes:0,schemaVersion:1,historyBatches:2,pendingPreviews:1,scanSnapshots:3,profiles:1,rules:2,profileBackups:0,monitors:1,backups:[],backupIssues:0,backupListLimited:false,backupTotal:0};
   if(cmd==='retention_inventory')return{policy:{automatic:false,snapshotKeep:5,snapshotDays:30,previewDays:7,observingLimit:200,observingDays:30,archiveDays:90,warningMb:512},groups:[],protections:[],candidates:[],reclaimableBytes:0,reclaimableRecords:0,archiveRecords:0,protectedBytes:0,logicalBytes:1048576,reusableBytes:0,databaseBytes:1048576,warning:false,recoveryReview:0,limited:false,checkedAt:1796260000};
   if(cmd==='maintenance_areas')return[];
   if(cmd==='maintenance_backups')return[];
   if(['queue_list','preview_list','history_list','exception_list'].includes(cmd))return cmd==='history_list'||cmd==='exception_list'||cmd==='queue_list'?{items:[],total:0}:[];
   if(cmd==='attention_summary')return{total:1,urgent:1,monitorAttention:1};
   if(cmd==='shell_status')return{installed:true,needsUpdate:false,command:'FileFlow.exe'};
   if(cmd==='autostart_status')return false;
   if(cmd==='drop_pending')return null;
   if(cmd==='retention_hold'||cmd==='retention_release')return null;
   if(cmd==='background_status')return{paused:false,trayAvailable:true};
   if(cmd==='rule_template_preview')return['文档/季度报告.pdf'];
   if(cmd==='profile_simulate')return{rootId:'r1',rootName:'01_基础分类',totalFiles:3,matchedFiles:2,unmatchedFiles:1,skipped:0,scannedAt:1796260000,byRule:[{ruleId:'high',ruleName:'非隐藏文档',enabled:true,matched:2,sampleFiles:['report.pdf','photo.jpg']},{ruleId:'low',ruleName:'兜底规则',enabled:true,matched:0,sampleFiles:[]}],unmatchedSamples:['misc/archive.zip']};
   if(cmd==='empty_folders_scan')return{ticket:'tk-empty-1',expiresAt:1796269999,folders:[{path:'empty/sub',directEmpty:true},{path:'empty',directEmpty:false}]};
   throw Error('Unexpected cmd: '+cmd);
  }}});
 });

 await page.goto('/');
 const allLeaks:string[]=[];
 const sidebar=page.locator('aside');
 const tabs=page.locator('.lh-workspace-tabs');
 await expect(page.locator('html')).toHaveAttribute('data-theme','dark');
 await sidebar.getByRole('button',{name:/^01_基础分类/}).click();

 // 1. Scanner (+ 压缩包 legend + EmptyFoldersModal default unchecked + kind badges)
 await tabs.getByRole('tab',{name:'文件'}).click();
 await expect(page.locator('.lh-storage-strip')).toContainText('压缩包');
 await collectWhiteLeaks(page,'Scanner',allLeaks);
 await expect(page.getByRole('button',{name:'清理空目录',exact:true})).toHaveCount(0);await page.keyboard.press('Control+k');await page.getByRole('option',{name:/^检查空文件夹/}).click();await page.getByRole('button',{name:'开始检查',exact:true}).click();
 await expect(page.locator('.empty-folder-list')).toContainText('空文件夹');
 await expect(page.locator('.empty-folder-list')).toContainText('仅含空子目录');
 await expect(page.getByRole('dialog')).toContainText('无法从历史撤销');
 await expect(page.getByRole('button',{name:'永久移除所选 0 个空文件夹',exact:true})).toBeDisabled();
 await collectWhiteLeaks(page,'Empty Folders Dialog',allLeaks);
 await page.getByRole('button',{name:'关闭',exact:true}).click();

 // 2. Rules (+ pipeline order + whole-profile simulation + hidden:false summary + Rule Editor + ProfilesManager)
 await tabs.getByRole('tab',{name:'整理规则'}).click();
 const cardTitles=page.locator('.compact-rule-card .compact-rule-top strong');
 await expect(cardTitles.nth(0)).toHaveText('非隐藏文档');
 await expect(cardTitles.nth(1)).toHaveText('兜底规则');
 await expect(page.locator('.compact-rule-card').nth(0)).toContainText('非隐藏文件');
 await page.getByRole('button',{name:'检查已保存规则',exact:true}).click();
 await expect(page.locator('.lh-sim-strip')).toContainText('覆盖率 67%');
 await page.getByRole('button',{name:'未命中样本（1）',exact:true}).click();
 await expect(page.locator('.rule-sim-unmatched')).toContainText('misc/archive.zip');
 await collectWhiteLeaks(page,'Rules',allLeaks);

 await page.locator('.compact-rule-open').first().click();
 await collectWhiteLeaks(page,'Rule Editor Dialog',allLeaks);
 await page.getByRole('button',{name:'关闭编辑',exact:true}).click();

 await page.getByRole('button',{name:'管理规则方案',exact:true}).click();
 await collectWhiteLeaks(page,'Profiles Manager Dialog',allLeaks);
 await page.keyboard.press('Escape');

 // 3. Organizer + Tasks
 await tabs.getByRole('tab',{name:/^整理预览/}).click();
 await collectWhiteLeaks(page,'Organizer',allLeaks);
 await sidebar.getByRole('button',{name:/^待处理队列/}).click();
 await collectWhiteLeaks(page,'Tasks Queue',allLeaks);

 // 4. Folder Monitor
 await sidebar.getByRole('button',{name:/^文件夹监控/}).click();
 await collectWhiteLeaks(page,'Folder Monitor',allLeaks);

 // 5. Duplicates (+ 一键选副本 guardrail + filter reset)
 await sidebar.getByRole('button',{name:/^01_基础分类/}).click();
 await tabs.getByRole('tab',{name:'查重'}).click();
 await collectWhiteLeaks(page,'Duplicates',allLeaks);
 await page.getByRole('checkbox',{name:'隔离 a.jpg',exact:true}).check();
 await page.getByRole('button',{name:'选择本页副本',exact:true}).click();
 await expect(page.getByRole('checkbox',{name:'隔离 a.jpg',exact:true})).not.toBeChecked();
 await expect(page.getByRole('checkbox',{name:'隔离 b.jpg',exact:true})).toBeChecked();
 await expect(page.locator('.lh-dup-sel-inline')).toContainText('2.0 KB');
 await page.getByRole('combobox',{name:'按文件大小筛选',exact:true}).selectOption('1048576');
 await expect(page.getByRole('button',{name:'生成隔离预览（0）',exact:true})).toBeDisabled();

 // 6. History + Exceptions sub-tab
 await sidebar.getByRole('button',{name:/^历史与恢复/}).click();
 await collectWhiteLeaks(page,'History',allLeaks);
 await page.getByRole('tab',{name:/^异常中心/}).click();
 await collectWhiteLeaks(page,'Exceptions',allLeaks);

 // 7. Settings — ALL 5 tabs (including exact screenshot screen: 目录与权限!)
 await page.getByRole('button',{name:'设置与授权',exact:true}).click();
 await collectWhiteLeaks(page,'Settings: 常规与默认',allLeaks);

 await page.getByRole('button',{name:'设置分组：目录与权限',exact:true}).click();
 await expect(page.locator('.auth-root-title-row strong').first()).toHaveText('D:\\');
 await collectWhiteLeaks(page,'Settings: 目录与权限',allLeaks);

 await page.getByRole('button',{name:'设置分组：系统右键与入口',exact:true}).click();
 await collectWhiteLeaks(page,'Settings: 系统右键与入口',allLeaks);

 await page.getByRole('button',{name:'设置分组：备份与数据空间',exact:true}).click();
 await collectWhiteLeaks(page,'Settings: 备份与数据空间',allLeaks);

 await page.getByRole('button',{name:'设置分组：帮助与关于',exact:true}).click();
 await collectWhiteLeaks(page,'Settings: 帮助与关于',allLeaks);

 // Settings search for 深色
 await page.getByRole('textbox',{name:'搜索全部设置',exact:true}).fill('深色');
 await expect(page.locator('.settings-search-results')).toContainText('界面外观');
 await collectWhiteLeaks(page,'Settings: Search Results',allLeaks);

 // 8. Command Palette Top Layer <dialog>
 await page.keyboard.press('Control+k');
 const palette=page.locator('dialog.cmdk-dialog[open]');
 await expect(palette).toBeVisible();
 await collectWhiteLeaks(page,'Command Palette',allLeaks);
 await page.keyboard.press('Escape');
 await expect(palette).toHaveCount(0);

 expect(allLeaks,`Found white/bright leaks in dark mode:\n${allLeaks.join('\n')}`).toEqual([]);
});

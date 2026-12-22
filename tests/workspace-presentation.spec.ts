import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
import {openPickerMetrics} from '../tools/select_geometry.mjs';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test.use({timezoneId:'Asia/Hong_Kong'});
test.beforeEach(async({page})=>{
 await page.addInitScript(()=>{
  const now=Math.floor(Date.now()/1000);
  const roots=[{id:'r',name:'下载资料',path:'D:\\FileFlow_Test\\项目资料与下载文件\\输入',access:'readWrite'},{id:'backup',name:'办公归档',path:'E:\\工作文档\\2026年度\\客户项目与归档备份',access:'readOnly'}];
  const profiles=[{id:'default',name:'办公资料分类归档',enabled:true,rootIds:['r'],monitorEnabled:false,intervalSeconds:60}];
  const rules=[['PDF合同归档','pdf'],['图片分类','jpg'],['压缩包整理','zip']].map(([name,value],i)=>({id:'rule-'+i,name,enabled:true,priority:100-i,condition:{type:'extension',value},action:'copy',profileId:'default',sourceRootIds:[],targetRootId:'backup',targetFolder:'归档/2026',renameTemplate:'{name}',conflict:'skip',preserveStructure:false,actions:[],variables:{}}));
  const file={path:'项目甲/合同_年度采购协议_客户确认终稿.pdf',parent:'项目甲',name:'合同_年度采购协议_客户确认终稿.pdf',extension:'pdf',directory:false,size:524288,files:1,modified:now,readonly:false,category:'文档',categories:{文档:524288}};
  const folder={...file,path:'项目甲',parent:'',name:'项目甲',directory:true};
  const scan={id:'scan',rootId:'r',entries:[{...folder,path:'',name:roots[0].name,size:525312,files:2,categories:{文档:525312}},folder,file,{...file,path:'说明.txt',parent:'',name:'说明.txt',size:1024,categories:{文档:1024}}],timestamp:now-600,warnings:[],skipped:0,cancelled:false};
  const batch=(id:string,status='preview',expired=false)=>({id,rootId:'r',profileId:'default',profileName:profiles[0].name,scanId:'scan',token:'test-only',status,createdAt:now-1200,expiresAt:expired?0:now+900});
  const operations=[
   {id:'o1',source:file.path,target:'文档归档/2026/项目甲/'+file.name,action:'copy',state:'ready',reasons:[]},
   {id:'o2',source:'报表/项目预算_修订版.xlsx',target:'财务归档/项目预算_修订版.xlsx',action:'move',state:'conflict',reasons:['目标文件已存在；当前策略为跳过，原文件保留。']},
   {id:'o3',source:'资料/只读授权目录下的合同.pdf',target:'合同归档/合同.pdf',action:'rename',state:'blocked',reasons:['目标目录只有读取权限']},
   {id:'o4',source:'使用说明.txt',target:'',action:'ignore',state:'unmatched',reasons:['没有匹配规则，不执行文件操作。']}
  ].map(o=>({...o,sourceRootId:'r',targetRootId:'backup',targetRootName:roots[1].name,rule:rules[0].name,matchedRules:[rules[0].name],size:file.size}));
  const preview={batch:batch('fresh'),rows:operations,counts:{ready:1,conflict:1,blocked:1,unmatched:1},offset:0,total:4};
  const history=[{batch:batch('h1','completed'),counts:{done:12,failed:0}},{batch:batch('h2','completed'),counts:{done:3,failed:2}},{batch:batch('h3','paused'),counts:{done:1,ready:4}},{batch:batch('h4','interrupted'),counts:{done:2,failed:1}}];
  const duplicates={id:'dups',rootId:'r',createdAt:now-900,cancelled:false,groups:[{hash:'a'.repeat(64),size:524288,files:[{path:'项目甲/'+file.name},{path:'旧备份/项目甲/'+file.name},{path:'重复下载/'+file.name}]}],total:1,offset:0,reclaimableBytes:1048576,warnings:['临时下载.part：暂未纳入检测'],filesHashed:4,bytesHashed:1572864,nameGroupCount:1,nameGroups:[{name:'Report.pdf',files:[{path:'客户甲/Report.pdf',size:100},{path:'客户乙/Report.pdf',size:120}]}]};
  const longList=new URLSearchParams(location.search).has('long-list');
  if(longList){
   roots.push(...Array.from({length:24},(_,i)=>({...roots[0],id:'root-'+i,name:'目录 '+i,path:'D:/示例/目录'+i})));
   rules.push(...Array.from({length:50},(_,i)=>({...rules[i%3],id:'extra-rule-'+i,name:'分类规则 '+i})));
   scan.entries.push(...Array.from({length:80},(_,i)=>({...file,path:'文档'+i+'.pdf',name:'文档'+i+'.pdf',parent:''})));
   operations.push(...Array.from({length:76},(_,i)=>({...operations[i%4],id:'extra-op-'+i,source:'项目/文档'+i+'.pdf'})));
   preview.total=operations.length;
   history.push(...Array.from({length:76},(_,i)=>({...history[i%4],batch:batch('history-'+i,'completed')})));
   duplicates.groups.push(...Array.from({length:25},(_,i)=>({...duplicates.groups[0],hash:i.toString(16).padStart(64,'0')})));duplicates.total=duplicates.groups.length;duplicates.groups[0].files.push(...Array.from({length:27},(_,i)=>({path:'副本目录/'+i+'/'+file.name})));
  }
  Object.assign(window,{workspaceCalls:[],dialogDrop:false});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='preview_blocked_write_roots')return ['backup'];if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   (window as any).workspaceCalls.push({cmd,args});
   if(cmd==='drop_pending')return(window as any).dialogDrop?{id:'drop-ticket',paths:[roots[0].path+'\\合同.pdf'],authorizationRoots:[roots[0].path],requiresAuthorization:true}:null;
   if(cmd==='drop_dismiss'){(window as any).dialogDrop=false;return;}
   if(cmd==='authorization_overview')return roots.map((root,i)=>({root,profiles:i===0?[{id:'default',name:profiles[0].name}]:[],monitors:i===0?[{id:'m',name:profiles[0].name}]:[],rules:[],pendingBatches:0,historyBatches:i===0?4:0,queuedTasks:0,scanCount:i===0?2:0,lastScanAt:i===0?now-600:null,unused:false,token:'test-token'}));
   if(cmd==='authorization_probe')return{state:'available',message:'目录可访问',driveType:args.id==='backup'?'removable':'local',availableBytes:26843545600,totalBytes:536870912000,checkedAt:now};
   if(cmd==='authorization_audit')return[];
   if(cmd==='root_list')return roots;if(cmd==='profiles_list')return profiles;if(cmd==='rules_list')return rules;
   if(cmd==='scan_latest'||cmd==='scan_start')return scan;
   if(cmd==='queue_list')return[{id:'task',rootId:'r',rootName:roots[0].name,profileId:'default',profileName:profiles[0].name,createdAt:now-60,state:'pending'}];
   if(cmd==='preview_list'&&longList)return Array.from({length:50},(_,i)=>({batch:batch('pending-'+i,'preview',i%2===1),counts:{ready:3}}));
   if(cmd==='preview_list')return[{batch:batch('fresh'),counts:{ready:3}},{batch:batch('expired','preview',true),counts:{ready:0}}];
   if(cmd==='monitor_status')return[{rootId:'r',profileId:'default',checkedAt:now-10,error:null}];
   if(cmd==='preview_create'||cmd==='preview_resume'||cmd==='preview_regenerate'||cmd==='queue_preview')return preview;
   if(cmd==='history_list')return history;if(cmd==='exception_list')return history.slice(1);
   if(cmd==='preview_page')return{...preview,batch:history.find(h=>h.batch.id===args.id)?.batch||preview.batch,counts:{done:1,failed:1,ready:2},offset:args.offset||0,total:(window as any).pagedHistory?201:preview.total,rows:operations.map((o,i)=>({...o,state:i===0?'done':i===1?'failed':o.state})).slice(0,(window as any).pagedHistory&&args.offset?1:longList?operations.length:4)};
   if(cmd==='duplicates_latest'||cmd==='duplicates_start'||cmd==='duplicates_page')return duplicates;
   if(cmd==='app_info')return{version:'1.8.3',buildTimestamp:String(now),executable:'D:\\AI_Work\\FileFlow\\FileFlow.exe',dataDirectory:'C:\\Users\\测试用户\\AppData\\Roaming\\app.fileflow.desktop',upgradeMode:'关闭旧窗口后启动新版，保留独立的数据目录。'};
   if(cmd==='shell_status')return{installed:true,needsUpdate:false,command:null};
   if(cmd==='folder_monitor_list'&&longList)return Array.from({length:25},(_,i)=>({id:'m'+i,rootId:i?'root-'+(i-1):'r',profileId:'default',state:'running',intervalSeconds:60,stableSeconds:30,recursive:true,excluded:[],automatic:false}));
   if(cmd==='folder_monitor_list')return[{id:'m',rootId:'r',profileId:'default',state:'running',intervalSeconds:30,stableSeconds:15,recursive:true,excluded:[],automatic:false}];
   if(cmd==='folder_monitor_runs'&&longList)return Array.from({length:80},(_,i)=>({id:'long-run-'+i,monitorId:args.monitorId,createdAt:now-i*60,status:'preview',message:'已生成待确认预览',stableFiles:3,batchId:'fresh',rootName:roots[0].name,profileName:profiles[0].name}));
   if(cmd==='folder_monitor_runs'||cmd==='folder_monitor_latest_runs')return[{id:'run',monitorId:'m',createdAt:now,status:'preview',message:'已生成待确认预览',stableFiles:3,batchId:'fresh',rootName:roots[0].name,profileName:profiles[0].name}];
   if(cmd==='folder_monitor_archives')return[{id:'old-run',monitorId:'removed',createdAt:now,status:'completed',message:'原监控检查完成',stableFiles:1,batchId:null,rootName:'旧下载目录',rootPath:roots[0].path,profileName:profiles[0].name}];
   if(cmd==='profile_backups_page')return{items:[{id:'b',name:'办公资料归档备份',createdAt:now-86400}],total:1,offset:0};
   if(cmd==='profile_templates')return[{id:'office',name:'办公文件整理',description:'Word、Excel、PDF分类归档'}];
   throw Error('Presentation fixture forbids '+cmd);
  }}});
 });
 await page.goto('/');await page.locator('aside').getByRole('button',{name:/^下载资料/}).click();await page.getByRole('tab',{name:'文件',exact:true}).click();
});

const moduleIds=['scanner','rules','organizer','monitor','duplicates','history','settings'] as const;
async function openModule(page:any,id:string){
 if(id==='scanner'){await page.locator('aside').getByRole('button',{name:/^下载资料/}).click();await page.getByRole('tab',{name:'文件',exact:true}).click();return;}
 if(id==='rules'){await page.locator('aside').getByRole('button',{name:/^下载资料/}).click();await page.getByRole('tab',{name:'整理规则',exact:true}).click();return;}
 if(id==='organizer'){await page.locator('aside').getByRole('button',{name:/^下载资料/}).click();await page.getByRole('tab',{name:/^整理预览/}).click();return;}
 if(id==='duplicates'){await page.locator('aside').getByRole('button',{name:/^下载资料/}).click();await page.getByRole('tab',{name:'查重',exact:true}).click();return;}
 if(id==='tasks'){await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();return;}
 if(id==='monitor'){await page.locator('aside').getByRole('button',{name:/^文件夹监控/}).click();return;}
 if(id==='history'){await page.locator('aside').getByRole('button',{name:/^历史与恢复/}).click();await page.getByRole('tab',{name:'全部历史',exact:true}).click();return;}
 if(id==='exceptions'){await page.locator('aside').getByRole('button',{name:/^历史与恢复/}).click();await page.getByRole('tab',{name:/^异常中心/}).click();return;}
 if(id==='settings'){await page.locator('aside').getByRole('button',{name:'设置与授权',exact:true}).click();return;}
 throw new Error('Unknown module: '+id);
}

test('history keeps the last requested batch and shows retry failures inside its dialog',async({page})=>{
 await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,original=api.invoke;api.invoke=async(cmd:string,args:any)=>{if(cmd==='batch_retry')throw Error('模拟重试失败');const value=await original(cmd,args);if(cmd==='preview_page'){await new Promise(r=>setTimeout(r,args.id==='h1'?500:20));value.batch={...value.batch,profileName:args.id};}return value;};});
 await openModule(page,'history');
 const buttons=page.getByRole('button',{name:'查看详情',exact:true});await buttons.first().click();await buttons.nth(1).click();
 const dialog=page.getByRole('dialog',{name:'操作批次详情',exact:true});await expect(dialog.locator('.detail-batch-title')).toContainText('h2');await page.waitForTimeout(550);await expect(dialog.locator('.detail-batch-title')).toContainText('h2');
 await dialog.getByRole('button',{name:'检查 / 重试未完成项',exact:true}).click();await expect(dialog.getByRole('alert')).toContainText('模拟重试失败');
});
test('scan progress does not repeatedly release and acquire record leases',async({page})=>{
 await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,original=api.invoke;(window as any).leaseCount=0;api.invoke=async(cmd:string,args:any)=>{if(cmd==='retention_hold'){(window as any).leaseCount++;return;}if(cmd==='scan_start')await new Promise(r=>setTimeout(r,1200));if(cmd==='scan_progress')return{rootId:'r',entries:1,files:1,bytes:1,stage:'scanning'};return original(cmd,args);};});
 await page.getByRole('button',{name:'扫描',exact:true}).click();await page.waitForTimeout(150);await page.evaluate(()=>(window as any).leaseCount=0);await page.waitForTimeout(650);expect(await page.evaluate(()=>(window as any).leaseCount)).toBeLessThanOrEqual(2);
});
test('profile closing protects unsaved changes and size units preserve the byte rule model',async({page})=>{
 await openModule(page,'rules');await page.getByRole('button',{name:'管理规则方案',exact:true}).click();
 const profiles=page.getByRole('dialog',{name:'管理规则方案',exact:true});await profiles.getByLabel('方案名称',{exact:true}).fill('未保存的中文方案');await profiles.getByRole('button',{name:'关闭对话框',exact:true}).click();
 const prompt=page.getByRole('dialog',{name:'尚有未保存的修改',exact:true});await expect(prompt).toBeVisible();await prompt.getByRole('button',{name:'继续编辑',exact:true}).click();await expect(profiles.getByLabel('方案名称',{exact:true})).toHaveValue('未保存的中文方案');
 await profiles.getByRole('button',{name:'关闭对话框',exact:true}).click();await prompt.getByRole('button',{name:'放弃修改并继续',exact:true}).click();
 await page.getByRole('button',{name:'新建规则',exact:true}).click();const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByRole('combobox',{name:'文件属性',exact:true}).selectOption('sizeGreater');await editor.getByRole('combobox',{name:'字节数单位',exact:true}).selectOption('1048576');await editor.getByRole('spinbutton',{name:'字节数',exact:true}).fill('1.5');await editor.getByRole('button',{name:'高级 JSON',exact:true}).click();expect(JSON.parse(await editor.getByRole('textbox',{name:'规则JSON',exact:true}).inputValue()).condition.value).toBe(1572864);
});

test('module filters, authorization tools, monitor records and input proposals open bounded menus above their scroll containers',async({page})=>{
 test.setTimeout(60000);
 async function inspect(scope:any){
  const selects=scope.locator('select:visible:enabled');await expect(selects.first()).toBeVisible();
  for(const select of await selects.all()){
   await select.click();const {rect,scrollWidth,clientWidth}=await openPickerMetrics(page),viewport=page.viewportSize()!;
   expect(rect.top).toBeGreaterThanOrEqual(0);expect(rect.left).toBeGreaterThanOrEqual(0);
   expect(rect.bottom).toBeLessThanOrEqual(viewport.height);expect(rect.right).toBeLessThanOrEqual(viewport.width);
   expect(scrollWidth).toBeLessThanOrEqual(clientWidth+1);await page.keyboard.press('Escape');
  }
 }
 for(const [width,height] of [[1440,1000],[1000,650]]){
  await page.setViewportSize({width,height});
  for(const id of ['organizer','exceptions','history']){
   await openModule(page,id);
   if(id==='organizer')await page.getByRole('button',{name:'生成预览',exact:true}).click();
   if(id==='history'||id==='exceptions'){
    const filterDetails=page.locator('.history-page:visible .lh-history-more-filter');
    if(!await filterDetails.evaluate(el=>(el as HTMLDetailsElement).open))await filterDetails.locator('>summary').click();
   }
   await inspect(page.locator('.workflow-page:visible'));
   if(id==='history'||id==='exceptions'){
    const filterDetails=page.locator('.history-page:visible .lh-history-more-filter');
    if(await filterDetails.evaluate(el=>(el as HTMLDetailsElement).open))await filterDetails.locator('>summary').click();
   }
  }
  await openModule(page,'monitor');
  await page.getByRole('button',{name:'查看下载资料的运行记录',exact:true}).click();
  let dialog=page.getByRole('dialog',{name:'目录运行记录',exact:true});await inspect(dialog);await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await openModule(page,'settings');await page.getByRole('button',{name:'设置分组：目录与权限',exact:true}).click();
  const authFilter=page.locator('.auth-advanced-filters');
  if(!await authFilter.evaluate(el=>(el as HTMLDetailsElement).open))await authFilter.locator('>summary').click();
  await inspect(page.locator('.settings-page'));
  await page.getByRole('button',{name:'授权日志',exact:true}).click();dialog=page.getByRole('dialog',{name:'目录授权日志',exact:true});
  await inspect(dialog);await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  for(const group of ['常规与默认']){await page.getByRole('button',{name:'设置分组：'+group,exact:true}).click();await inspect(page.locator('.settings-page'));}
  await openModule(page,'rules');await page.getByRole('button',{name:'新建规则',exact:true}).click();
  dialog=page.getByRole('dialog',{name:'编辑规则',exact:true});await dialog.getByRole('checkbox',{name:'多个动作（高级）',exact:true}).check();await inspect(dialog);
  await dialog.getByRole('button',{name:'关闭编辑',exact:true}).click();
  await page.evaluate(()=>{(window as any).dialogDrop=true;});await openModule(page,'tasks');await page.getByRole('button',{name:/^待准备/}).click();await page.getByRole('button',{name:'检查投递',exact:true}).click();dialog=page.getByRole('dialog',{name:'选择整理方案',exact:true});
  await inspect(dialog);await dialog.getByRole('button',{name:'稍后处理',exact:true}).click();
 }
});

test('all modules present bounded layouts and reserve scan controls for the scanner',async({page})=>{
 for(const [size,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){
  await page.setViewportSize({width,height});
  for(const id of moduleIds){
   await openModule(page,id);
   if(id==='organizer')await page.getByRole('button',{name:'生成预览',exact:true}).click();
   if(id==='scanner'){await expect(page.locator('.lh-storage-strip')).toBeVisible();await expect(page.locator('.lh-scanner-bar')).toBeVisible();}
   else{await expect(page.locator('.lh-storage-strip')).toHaveCount(0);await expect(page.locator('.lh-scanner-bar')).toHaveCount(0);}
   const workspace=page.locator('.workflow-page:not([hidden]) > .workflow-body');
   if(await workspace.count())expect(await workspace.evaluate(el=>el.scrollWidth<=el.clientWidth),id+' horizontal layout').toBe(true);
   await page.screenshot({path:`work/workspaces/${id}-${size}.png`,fullPage:true});
  }
 }
 const writes=await page.evaluate(()=>(window as any).workspaceCalls.filter((c:any)=>['plan_execute','batch_undo','plan_resume','root_permissions','shell_install','shell_remove'].includes(c.cmd)));
 expect(writes).toEqual([]);
});

test('history details, rule editor and profile manager fit compact dialogs with separate confirmations',async({page})=>{
 await page.setViewportSize({width:1000,height:650});
 await openModule(page,'history');
 await page.getByRole('button',{name:'查看详情',exact:true}).first().click();
 const details=page.getByRole('dialog',{name:'操作批次详情',exact:true});
 await expect(details.getByRole('button',{name:'撤销本批次…',exact:true})).toBeVisible();
 await expect(details.locator('.detail-file-name').first()).toBeVisible();
 await page.screenshot({path:'work/workspaces/history-detail-compact.png',fullPage:true});
 await details.getByRole('button',{name:'关闭',exact:true}).click();
 await openModule(page,'rules');
 await page.locator('.compact-rule-card').first().getByRole('button',{name:/^编辑规则/}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await expect(editor.getByRole('button',{name:'验证并保存',exact:true})).toBeVisible();
 await page.screenshot({path:'work/workspaces/rule-editor-compact.png',fullPage:true});
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await page.getByRole('button',{name:'管理规则方案',exact:true}).click();
 const profiles=page.getByRole('dialog',{name:'管理规则方案',exact:true});
 await expect(profiles.getByRole('button',{name:'保存方案',exact:true})).toBeVisible();
 await page.screenshot({path:'work/workspaces/profiles-compact.png',fullPage:true});
});


test('configuration, record and confirmation dialogs preserve hierarchy and fixed actions at both sizes',async({page})=>{
 for(const [size,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){
  await page.setViewportSize({width,height});
  async function inspect(title:string,id:string){
   const dialog=page.getByRole('dialog',{name:title,exact:true});await expect(dialog).toBeVisible();
   const bounds=await dialog.boundingBox();expect(bounds!.x).toBeGreaterThanOrEqual(0);expect(bounds!.y).toBeGreaterThanOrEqual(0);
   expect(bounds!.x+bounds!.width).toBeLessThanOrEqual(width);expect(bounds!.y+bounds!.height).toBeLessThanOrEqual(height);
   const content=dialog.locator('.workflow-dialog-content');
   expect(await content.evaluate(el=>el.scrollWidth<=el.clientWidth+1),id+' content width').toBe(true);
   await content.evaluate(el=>{el.scrollTop=el.scrollHeight;});
   await expect(dialog.locator('.workflow-dialog-title')).toBeInViewport();
   for(const button of await dialog.locator('.workflow-dialog-actions button').all())await expect(button).toBeInViewport();
   await content.evaluate(el=>{el.scrollTop=0;});
   await page.screenshot({path:`work/dialogs/${id}-${size}.png`,fullPage:true});
   return dialog;
  }
  await openModule(page,'monitor');
  await page.locator('.monitor-card').getByRole('button',{name:'设置',exact:true}).click();
  let dialog=await inspect('设置文件夹监控','monitor-settings');
  await dialog.getByLabel('自动整理稳定文件，无需逐次确认',{exact:true}).check();
  await expect(dialog.getByRole('button',{name:'确认授权并保存',exact:true})).toBeDisabled();
  await inspect('设置文件夹监控','monitor-authority');
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('dialog',{name:'尚有未保存的修改',exact:true}).getByRole('button',{name:'放弃修改并继续',exact:true}).click();
  if(!await page.locator('.monitor-card-more').evaluate(el=>(el as HTMLDetailsElement).open))await page.locator('.monitor-card-more>summary').click();await page.locator('.monitor-card').getByRole('button',{name:'移除',exact:true}).click();
  dialog=await inspect('移除监控配置','monitor-remove');await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.locator('.folder-monitor-page .panel-more-menu>summary').click();await page.getByRole('button',{name:'已移除监控',exact:true}).click();
  dialog=await inspect('已移除的监控','monitor-archives');await dialog.locator('.monitor-archive-list button').click();
  dialog=await inspect('目录运行记录','monitor-records');await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await openModule(page,'settings');
  await page.getByRole('button',{name:'设置分组：目录与权限',exact:true}).click();
  await page.getByRole('button',{name:'授予写入权限…',exact:true}).click();
  dialog=await inspect('确认目录权限变更','permissions');await expect(dialog.getByRole('button',{name:'确认变更',exact:true})).toBeDisabled();await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('button',{name:'设置分组：系统右键与入口',exact:true}).click();
  await page.getByRole('button',{name:'更新右键菜单',exact:true}).click();
  dialog=await inspect('安装或更新右键菜单','shell-update');await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('button',{name:'移除右键菜单',exact:true}).click();
  dialog=await inspect('移除右键菜单','shell-remove');await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await openModule(page,'history');
  await page.getByRole('button',{name:'查看详情',exact:true}).first().click();
  dialog=await inspect('操作批次详情','batch-detail');await dialog.getByRole('button',{name:'撤销本批次…',exact:true}).click();
  dialog=await inspect('确认撤销本批次','undo');await expect(dialog.getByRole('button',{name:'确认撤销',exact:true})).toBeDisabled();await dialog.getByRole('button',{name:'返回详情',exact:true}).click();
  await page.getByRole('dialog',{name:'操作批次详情',exact:true}).getByRole('button',{name:'关闭',exact:true}).click();
  await page.getByRole('button',{name:'查看详情',exact:true}).nth(2).click();
  await page.getByRole('dialog',{name:'操作批次详情',exact:true}).getByRole('button',{name:'继续任务…',exact:true}).click();
  dialog=await inspect('确认继续任务','resume');await expect(dialog.getByRole('button',{name:'确认继续',exact:true})).toBeDisabled();await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('dialog',{name:'操作批次详情',exact:true}).getByRole('button',{name:'关闭',exact:true}).click();
  await openModule(page,'organizer');await page.getByRole('button',{name:'生成预览',exact:true}).click();
  await page.getByRole('button',{name:/^执行所选/}).click();
  dialog=await inspect('确认执行整理','execute');await expect(dialog.getByRole('button',{name:'确认执行',exact:true})).toBeEnabled();await dialog.getByRole('button',{name:'返回检查',exact:true}).click();
  await openModule(page,'rules');
  await page.locator('.compact-rule-card').first().getByRole('button',{name:/^删除规则/}).click();
  dialog=await inspect('删除规则','rule-delete');await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('button',{name:'管理规则方案',exact:true}).click();
  dialog=await inspect('管理规则方案','profile-settings');await dialog.getByRole('button',{name:'常用模板',exact:true}).click();
  await expect(dialog.getByRole('button',{name:'创建模板副本',exact:true})).toBeVisible();await inspect('管理规则方案','profile-templates');
  await dialog.getByRole('button',{name:'备份恢复',exact:true}).click();await expect(dialog.getByRole('button',{name:'恢复为新方案',exact:true})).toBeVisible();await inspect('管理规则方案','profile-backups');
  await dialog.getByRole('button',{name:'关闭对话框',exact:true}).click();
  await page.evaluate(()=>{(window as any).dialogDrop=true;});
  await openModule(page,'tasks');await page.getByRole('button',{name:/^待准备/}).click();await page.getByRole('button',{name:'检查投递',exact:true}).click();dialog=await inspect('选择整理方案','input-proposal');await expect(dialog.getByRole('button',{name:'生成整理预览',exact:true})).toBeEnabled();await dialog.getByRole('button',{name:'稍后处理',exact:true}).click();
 }
 const calls=await page.evaluate(()=>(window as any).workspaceCalls);
 expect(calls.some((c:any)=>['plan_execute','batch_undo','plan_resume','root_permissions','shell_install','shell_remove','folder_monitor_save','folder_monitor_delete','rule_delete','profile_delete','drop_preview'].includes(c.cmd))).toBe(false);
});


test('profile tabs, monitor authority and record filters do not resize their workspace dialogs',async({page})=>{
 for(const [size,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){
  await page.setViewportSize({width,height});
  await openModule(page,'rules');await page.getByRole('button',{name:'管理规则方案',exact:true}).click();
  let dialog=page.getByRole('dialog',{name:'管理规则方案',exact:true});
  const profileBounds=await dialog.boundingBox(),footer=await dialog.locator('.workflow-dialog-actions').boundingBox();
  for(const name of ['常用模板','备份恢复','方案设置']){
   await dialog.getByRole('button',{name,exact:true}).click();
   expect(await dialog.boundingBox()).toEqual(profileBounds);expect(await dialog.locator('.workflow-dialog-actions').boundingBox()).toEqual(footer);
  }
  await page.screenshot({path:`work/stable-dialogs/profiles-${size}.png`,fullPage:true});
  await dialog.getByRole('button',{name:'关闭对话框',exact:true}).click();
  await openModule(page,'monitor');await page.locator('.monitor-card').getByRole('button',{name:'设置',exact:true}).click();
  dialog=page.getByRole('dialog',{name:'设置文件夹监控',exact:true});const monitorBounds=await dialog.boundingBox();
  await dialog.getByLabel('自动整理稳定文件，无需逐次确认',{exact:true}).check();expect(await dialog.boundingBox()).toEqual(monitorBounds);
  await dialog.getByLabel('发现新文件后生成待确认预览',{exact:true}).check();expect(await dialog.boundingBox()).toEqual(monitorBounds);
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('button',{name:'查看下载资料的运行记录',exact:true}).click();
  dialog=page.getByRole('dialog',{name:'目录运行记录',exact:true});await expect(dialog.locator('tbody tr')).toHaveCount(1);const recordsBounds=await dialog.boundingBox();
  await dialog.getByRole('combobox',{name:'筛选运行记录',exact:true}).selectOption('attention');await expect(dialog.locator('tbody tr')).toHaveCount(0);expect(await dialog.boundingBox()).toEqual(recordsBounds);
  await dialog.getByRole('combobox',{name:'筛选运行记录',exact:true}).selectOption('all');await expect(dialog.locator('tbody tr')).toHaveCount(1);expect(await dialog.boundingBox()).toEqual(recordsBounds);
  await page.screenshot({path:`work/stable-dialogs/records-${size}.png`,fullPage:true});await dialog.getByRole('button',{name:'关闭',exact:true}).click();
  await page.evaluate(()=>{(window as any).pagedHistory=true;});
  await openModule(page,'history');await page.getByRole('button',{name:'查看详情',exact:true}).first().click();
  dialog=page.getByRole('dialog',{name:'操作批次详情',exact:true});await expect(dialog.locator('tbody tr')).toHaveCount(4);
  const historyBounds=await dialog.boundingBox(),historyFooter=await dialog.locator('.workflow-dialog-actions').boundingBox();
  await dialog.getByRole('button',{name:'下一页',exact:true}).click();await expect(dialog.locator('tbody tr')).toHaveCount(1);
  expect(await dialog.boundingBox()).toEqual(historyBounds);expect(await dialog.locator('.workflow-dialog-actions').boundingBox()).toEqual(historyFooter);
  await dialog.getByRole('button',{name:'上一页',exact:true}).click();await expect(dialog.locator('tbody tr')).toHaveCount(4);expect(await dialog.boundingBox()).toEqual(historyBounds);
  await page.screenshot({path:`work/stable-dialogs/history-${size}.png`,fullPage:true});await dialog.getByRole('button',{name:'关闭',exact:true}).click();
 }
});


test('long lists keep module actions, table headings, history filters and task stages visible',async({page})=>{
 test.setTimeout(90000);
 await page.goto('/?long-list=1');await openModule(page,'scanner');
 for(const [width,height] of [[1440,1000],[1000,650]]){
  await page.setViewportSize({width,height});
  for(const id of ['scanner','rules','organizer','monitor','tasks','duplicates','exceptions','history']){
   await openModule(page,id);
   if(id==='organizer')await page.getByRole('button',{name:'生成预览',exact:true}).click();
   if(id==='duplicates'&&(await page.locator('.duplicate-expand').first().innerText()).startsWith('展开'))await page.locator('.duplicate-expand').first().click();
   const content=id==='scanner'?page.locator('.table-scroll'):id==='rules'?page.locator('.rules-grid-scroll'):page.locator('.workflow-page:not([hidden])>.workflow-body');
   const viewport=id==='scanner'?page.locator('.lh-scanner-bar'):id==='rules'?page.locator('.rules-card-page .lh-sub-bar'):['tasks','monitor'].includes(id)?page.locator('.workflow-page:not([hidden])>.panel-head'):page.locator('.workflow-page:not([hidden])>.lh-sub-bar');
   await expect.poll(()=>content.evaluate(el=>el.scrollHeight>el.clientHeight),{message:id+' has long results'}).toBe(true);const before=await viewport.boundingBox();await content.evaluate(el=>{el.scrollTop=0;});await content.hover();await page.mouse.wheel(0,850);
   await expect.poll(()=>content.evaluate(el=>el.scrollTop),{message:id+' scrolls'}).toBeGreaterThan(50);
   expect(Math.abs((await viewport.boundingBox())!.y-before!.y),id).toBeLessThan(1);
   if(['history','exceptions'].includes(id)){
    await expect(page.getByRole('textbox',{name:'搜索历史或异常'})).toBeInViewport();
    const extra=page.locator('.workflow-page:not([hidden]) .lh-history-more-filter>summary');await extra.click();await expect(page.getByLabel('历史开始日期',{exact:true})).toBeInViewport();await extra.click();
   }
   if(id==='rules')await expect(page.getByRole('textbox',{name:'搜索规则'})).toBeInViewport();
   if(id==='duplicates')expect(Math.abs((await page.locator('.duplicate-group-head').first().boundingBox())!.y-(await content.boundingBox())!.y)).toBeLessThan(8);
   if(id==='tasks'){await expect(page.getByRole('group',{name:'任务处理阶段'})).toBeInViewport();}
   if(['scanner','organizer','tasks','history','exceptions'].includes(id)){
    const heading=content.locator('table:visible th').first();
    const top=(await content.boundingBox())!.y;
    expect(Math.abs((await heading.boundingBox())!.y-top),id+' sticky columns').toBeLessThan(8);
   }
   expect(await content.evaluate(el=>el.scrollWidth<=el.clientWidth+1),id+' width').toBe(true);
   if(['history','tasks','organizer'].includes(id))await page.screenshot({path:`work/scrolling/${id}-${width}.png`,fullPage:true});
  }
 }
});

test('long record dialogs keep context, filters and paging outside their table scroll',async({page})=>{
 await page.goto('/?long-list=1');
 for(const [width,height] of [[1440,1000],[1000,650]]){
  await page.setViewportSize({width,height});
  await openModule(page,'history');await page.getByRole('button',{name:'查看详情',exact:true}).first().click();
  const history=page.getByRole('dialog',{name:'操作批次详情',exact:true});const historyTable=history.locator('.record-table-wrap');
  await historyTable.hover();await page.mouse.wheel(0,900);await expect.poll(()=>historyTable.evaluate(el=>el.scrollTop)).toBeGreaterThan(100);
  await expect(history.locator('.detail-batch-heading')).toBeInViewport();
  expect(Math.abs((await history.locator('th').first().boundingBox())!.y-(await historyTable.boundingBox())!.y)).toBeLessThan(8);
  await history.getByRole('button',{name:'关闭',exact:true}).click();
  await openModule(page,'monitor');await page.getByRole('button',{name:'查看下载资料的运行记录',exact:true}).first().click();
  const monitor=page.getByRole('dialog',{name:'目录运行记录',exact:true}),table=monitor.locator('.monitor-record-table-wrap');
  await table.hover();await page.mouse.wheel(0,900);await expect.poll(()=>table.evaluate(el=>el.scrollTop)).toBeGreaterThan(100);
  await expect(monitor.getByRole('combobox',{name:'筛选运行记录'})).toBeInViewport();await expect(monitor.locator('.workflow-pager')).toBeInViewport();await expect(monitor.locator('.monitor-history-context')).toBeInViewport();
  const archived=monitor.getByRole('checkbox',{name:'含归档记录',exact:true});expect((await archived.boundingBox())!.height).toBeLessThan(20);await archived.check();await expect.poll(()=>page.evaluate(()=>(window as any).workspaceCalls.filter((c:any)=>c.cmd==='folder_monitor_runs').at(-1)?.args.query.archive)).toBe('all');
  expect(Math.abs((await monitor.locator('th').first().boundingBox())!.y-(await table.boundingBox())!.y)).toBeLessThan(8);
  await page.screenshot({path:`work/scrolling/monitor-dialog-${width}.png`,fullPage:true});await monitor.getByRole('button',{name:'关闭',exact:true}).click();
 }
});


test('monitor edits protect drafts and bulk stopping names the exact confirmed scope',async({page})=>{
 await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,old=api.invoke;let state='running';api.invoke=async(cmd:string,args:any)=>{if(cmd==='folder_monitor_attention')return['m'];if(cmd==='folder_monitor_bulk_stop'){(window as any).bulkStop=args;state=args.state;return;}const value=await old(cmd,args);if(cmd==='folder_monitor_list')return value.map((m:any)=>({...m,state}));return value;};});
 await openModule(page,'monitor');await page.locator('.monitor-card').getByRole('button',{name:'设置',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'设置文件夹监控',exact:true});await editor.getByText('高级：扫描与文件稳定时间',{exact:true}).click();await editor.getByLabel('定期扫描间隔（秒）',{exact:true}).fill('90');await editor.getByRole('button',{name:'取消',exact:true}).click();
 const guard=page.getByRole('dialog',{name:'尚有未保存的修改',exact:true});await guard.getByRole('button',{name:'继续编辑',exact:true}).click();await expect(editor.getByLabel('定期扫描间隔（秒）',{exact:true})).toHaveValue('90');await editor.getByRole('button',{name:'取消',exact:true}).click();await guard.getByRole('button',{name:'放弃修改并继续',exact:true}).click();
 await page.getByRole('button',{name:'批量管理',exact:true}).click();await page.getByRole('checkbox',{name:'选择监控：下载资料',exact:true}).check();await page.getByRole('button',{name:'批量暂停…',exact:true}).click();const confirm=page.getByRole('dialog',{name:'批量暂停监控',exact:true});await expect(confirm).toContainText('下载资料');await expect(confirm.getByRole('button',{name:'确认暂停 1 个监控',exact:true})).toBeEnabled();expect(await page.evaluate(()=>(window as any).bulkStop)).toBeUndefined();await confirm.getByRole('button',{name:'确认暂停 1 个监控',exact:true}).click();expect(await page.evaluate(()=>(window as any).bulkStop)).toEqual({ids:['m'],state:'paused',confirmed:true});await expect(page.locator('.monitor-card')).toContainText('已暂停');
});

test('attention acknowledgement is separately confirmed and can be reopened without changing operation history',async({page})=>{
 await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,old=api.invoke;(window as any).reviewed=false;api.invoke=async(cmd:string,args:any)=>{if(cmd==='attention_review_state')return{revision:3,reviewed:(window as any).reviewed,allowed:true,retryOf:'original'};if(cmd==='attention_review'){(window as any).reviewMutation=args;(window as any).reviewed=args.reviewed;return;}return old(cmd,args);};});
 await openModule(page,'history');await page.getByRole('button',{name:'查看详情',exact:true}).nth(1).click();let details=page.getByRole('dialog',{name:'操作批次详情',exact:true});await details.getByRole('button',{name:'关注状态…',exact:true}).click();let dialog=page.getByRole('dialog',{name:'处理异常关注状态',exact:true});await expect(dialog).toContainText('original');await expect(dialog.getByRole('button',{name:'标记已处理',exact:true})).toBeEnabled();await dialog.getByRole('button',{name:'标记已处理',exact:true}).click();expect(await page.evaluate(()=>(window as any).reviewMutation)).toEqual({id:'h2',revision:3,reviewed:true,confirmed:true});await expect(details.getByText('处理结束 · 含失败项',{exact:true})).toBeVisible();await details.getByRole('button',{name:'关注状态…',exact:true}).click();dialog=page.getByRole('dialog',{name:'处理异常关注状态',exact:true});await dialog.getByRole('button',{name:'重新关注此批次',exact:true}).click();expect(await page.evaluate(()=>(window as any).reviewed)).toBe(false);const calls=await page.evaluate(()=>(window as any).workspaceCalls);expect(calls.some((c:any)=>['batch_undo','plan_execute','plan_resume'].includes(c.cmd))).toBe(false);
});

test('duplicate shortest-path preference clears old selection and retains a copy before isolation preview',async({page})=>{
 await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,old=api.invoke;api.invoke=async(cmd:string,args:any)=>{const value=await old(cmd,args);if(cmd==='duplicates_start')value.groups[0].files=[{path:'多层/归档/原件.pdf'},{path:'原件.pdf'},{path:'副本/原件.pdf'}];return value;};});
 await openModule(page,'duplicates');await page.getByRole('button',{name:'开始检测',exact:true}).click();await page.getByRole('button',{name:'选择本页副本',exact:true}).click();await expect(page.getByRole('checkbox',{name:'隔离 原件.pdf',exact:true})).toBeChecked();await page.getByRole('combobox',{name:'查重保留偏好',exact:true}).selectOption('shortest');await expect(page.getByRole('button',{name:'生成隔离预览（0）',exact:true})).toBeDisabled();await page.getByRole('button',{name:'选择本页副本',exact:true}).click();await expect(page.getByRole('checkbox',{name:'隔离 原件.pdf',exact:true})).not.toBeChecked();await expect(page.getByRole('checkbox',{name:'隔离 原件.pdf',exact:true})).toBeDisabled();
});

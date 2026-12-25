import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test.use({timezoneId:'Asia/Hong_Kong'});
test.beforeEach(async({page})=>{
 await page.addInitScript(()=>{
  let revision=1;
  let roots=[
   {id:'downloads',name:'下载资料',path:'\\\\?\\D:\\工作资料\\个人下载与项目整理\\客户资料\\2026年冬季合同归档\\输入',access:'readWrite'},
   {id:'backup',name:'办公备份',path:'E:\\办公备份',access:'readWrite'},
   {id:'unc',name:'家庭照片',path:'\\\\?\\UNC\\家庭存储\\共享照片\\2026',access:'readOnly'},
   {id:'empty',name:'临时资料',path:'D:\\临时资料',access:'readOnly'},
   {id:'offline',name:'移动硬盘',path:'F:\\移动硬盘',access:'readOnly'}
  ];
  if(new URLSearchParams(location.search).has('many-roots'))roots.push(...Array.from({length:20},(_,i)=>({id:'sample-'+i,name:'样本目录 '+String(i+1).padStart(2,'0'),path:'D:\\示例资料\\目录'+i,access:'readOnly'})));
  const calls:any[]=[];let audits:any[]=[];
  Object.assign(window,{authorizationCalls:calls,changeAuthorizationBindings:()=>{revision++;}});
  Object.defineProperty(navigator,'clipboard',{value:{writeText:async(text:string)=>{(window as any).copiedPath=text;}}});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   calls.push({cmd,args});
   if(cmd==='root_list')return structuredClone(roots);
   if(cmd==='profiles_list')return[{id:'default',name:'办公归档方案',enabled:true,rootIds:['downloads'],monitorEnabled:false,intervalSeconds:60}];
   if(['rules_list','queue_list','preview_list'].includes(cmd))return[];if(cmd==='scan_latest')return null;
   if(cmd==='app_info')return{version:'1.8.7',buildTimestamp:'1796371200',executable:'D:\\FileFlow\\FileFlow.exe',dataDirectory:'C:\\用户\\本地数据',upgradeMode:'关闭旧窗口后启动新版'};
   if(cmd==='shell_status')return{installed:false,needsUpdate:false,command:null};
   if(cmd==='authorization_overview')return roots.map(root=>({root,profiles:root.id==='downloads'?[{id:'default',name:'办公归档方案'}]:[],monitors:root.id==='downloads'?[{id:'monitor',name:'办公归档方案'}]:[],rules:root.id==='backup'?[{id:'chain',name:'复制到办公备份'}]:[],pendingBatches:root.id==='downloads'?2:0,historyBatches:['downloads','backup'].includes(root.id)?6:0,queuedTasks:root.id==='downloads'?1:0,scanCount:root.id==='downloads'?3:0,lastScanAt:root.id==='downloads'?1796371200:null,unused:!['downloads','backup'].includes(root.id),token:root.id+'-'+revision}));
   if(cmd==='authorization_probe')return{state:args.id==='offline'?'unavailable':'available',message:args.id==='offline'?'设备暂未连接':'目录可访问',driveType:args.id==='unc'?'network':args.id==='backup'?'removable':'local',availableBytes:args.id==='offline'?null:26843545600,totalBytes:args.id==='offline'?null:536870912000,checkedAt:1796371200};
   if(cmd==='authorization_open'){if(!roots.some(r=>r.id===args.id))throw Error('目录未授权');return;}
   if(cmd==='authorization_audit')return structuredClone(audits);
   if(cmd==='authorization_change'){
    if(!args.confirmed)throw Error('请明确确认');
    for(const selection of args.selections)if(selection.token!==selection.id+'-'+revision)throw Error('目录引用或任务已变化，请刷新后重新确认');
    if(args.action==='removeUnused'&&args.selections.some((s:any)=>['downloads','backup'].includes(s.id)))throw Error('目录仍有关联');
    for(const selection of args.selections){const root=roots.find(r=>r.id===selection.id)!;audits.unshift({id:audits.length+1,createdAt:1796371200,actor:'测试用户',action:args.action.startsWith('remove')?'remove':'permission',rootName:root.name,rootPath:root.path,before:root.access,after:args.action.startsWith('remove')?'removed':args.action});}
    roots=args.action.startsWith('remove')?roots.filter(r=>!args.selections.some((s:any)=>s.id===r.id)):roots.map(r=>args.selections.some((s:any)=>s.id===r.id)?{...r,access:args.action}:r);revision++;return structuredClone(roots);
   }
   throw Error('Unexpected directory command '+cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('button',{name:'设置与授权',exact:true}).click();await page.getByRole('button',{name:'设置分组：目录与权限',exact:true}).click();
 await expect(page.locator('.auth-root-card')).toHaveCount(5);
 await expect(page.locator('.auth-root-card[data-root-id="downloads"]').getByRole('button',{name:'改为只读',exact:true})).toBeEnabled();
});

test('directory search, filters and path actions preserve full Chinese and UNC paths',async({page})=>{
 const cards=page.locator('.auth-root-card');
 await page.getByRole('textbox',{name:'搜索授权目录'}).fill('家庭存储');await expect(cards).toHaveCount(1);
 await expect(cards.locator('.auth-root-path')).toHaveText('\\\\家庭存储\\共享照片\\2026');
 await cards.getByRole('button',{name:'目录详情',exact:true}).click();const details=page.getByRole('dialog',{name:'目录绑定与影响',exact:true});await details.getByRole('button',{name:'复制路径',exact:true}).click();expect(await page.evaluate(()=>(window as any).copiedPath)).toBe('\\\\家庭存储\\共享照片\\2026');
 await details.getByRole('button',{name:'打开目录',exact:true}).click();await details.getByRole('button',{name:'关闭',exact:true}).click();
 const opened=await page.evaluate(()=>(window as any).authorizationCalls.filter((c:any)=>c.cmd==='authorization_open'));expect(opened[0].args).toEqual({id:'unc'});
 await page.getByRole('textbox',{name:'搜索授权目录'}).fill('');await page.getByRole('combobox',{name:'按权限筛选目录'}).selectOption('readWrite');await expect(cards).toHaveCount(2);
 await page.getByRole('combobox',{name:'按权限筛选目录'}).selectOption('all');await page.locator('.auth-advanced-filters>summary').click();await page.getByRole('combobox',{name:'按绑定筛选目录'}).selectOption('monitored');await expect(cards).toHaveCount(1);await expect(cards).toContainText('下载资料');
 await page.getByRole('combobox',{name:'按绑定筛选目录'}).selectOption('all');await page.getByRole('combobox',{name:'按可用状态筛选目录'}).selectOption('unavailable');await expect(cards).toHaveCount(1);await expect(cards).toContainText('移动硬盘');await cards.getByRole('button',{name:'目录详情',exact:true}).click();await expect(details.getByRole('button',{name:'打开目录',exact:true})).toBeDisabled();
});

test('batch readonly and unused removals require explicit confirmation and leave an audit trail',async({page})=>{
 await page.getByRole('button',{name:'批量管理',exact:true}).click();await page.getByRole('checkbox',{name:'选择授权目录：下载资料',exact:true}).check();await page.getByRole('checkbox',{name:'选择授权目录：办公备份',exact:true}).check();
 await page.getByRole('button',{name:'批量改只读（2）',exact:true}).click();const readonly=page.getByRole('dialog',{name:'批量改为只读',exact:true});
 await expect(readonly).toContainText('办公归档方案');await expect(readonly).toContainText('复制到办公备份');await expect(readonly.getByRole('button',{name:'确认变更',exact:true})).toBeDisabled();
 await readonly.getByRole('button',{name:'取消',exact:true}).click();expect(await page.evaluate(()=>(window as any).authorizationCalls.filter((c:any)=>c.cmd==='authorization_change'))).toEqual([]);
 await page.getByRole('button',{name:'批量改只读（2）',exact:true}).click();await readonly.getByRole('checkbox').check();await readonly.getByRole('button',{name:'确认变更',exact:true}).click();await expect(readonly).not.toBeVisible();
 await expect(page.locator('.auth-access.writable')).toHaveCount(0);
 await page.getByRole('button',{name:'选择未使用目录',exact:true}).click();await page.getByRole('button',{name:'移除未使用授权（3）',exact:true}).click();
 const removal=page.getByRole('dialog',{name:'移除未使用授权',exact:true});await expect(removal.getByRole('button',{name:'确认移除',exact:true})).toBeDisabled();await removal.getByRole('checkbox').check();await removal.getByRole('button',{name:'确认移除',exact:true}).click();await expect(page.locator('.auth-root-card')).toHaveCount(2);
 await page.getByRole('button',{name:'授权日志',exact:true}).click();const audit=page.getByRole('dialog',{name:'目录授权日志',exact:true});await expect(audit.locator('.auth-audit-list article')).toHaveCount(5);await audit.getByRole('combobox',{name:'筛选授权日志'}).selectOption('permission');await expect(audit.locator('.auth-audit-list article')).toHaveCount(2);
});

test('removal impact is explicit and changed references invalidate a prior confirmation',async({page})=>{
 const root=page.locator('.auth-root-card[data-root-id="downloads"]');await root.getByRole('button',{name:'目录详情',exact:true}).click();await page.getByRole('dialog',{name:'目录绑定与影响',exact:true}).getByRole('button',{name:'移除授权',exact:true}).click();const dialog=page.getByRole('dialog',{name:'确认移除授权',exact:true});
 await expect(dialog).toContainText('无法自动撤销');await expect(dialog).toContainText('办公归档方案');await expect(dialog).toContainText('历史批次');
 await page.evaluate(()=>(window as any).changeAuthorizationBindings());await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认移除',exact:true}).click();
 await expect(dialog).not.toBeVisible();await expect(page.getByRole('alert')).toContainText('重新确认');await expect(page.locator('.auth-root-card')).toHaveCount(5);
});

test('directory center and impact dialogs remain readable and bounded at desktop sizes',async({page})=>{
 for(const [size,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){
  await page.setViewportSize({width,height});expect(await page.locator('.settings-controller').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
  await page.screenshot({path:`work/authorization/center-${size}.png`,fullPage:true});
  await page.locator('.auth-root-card[data-root-id="downloads"]').getByRole('button',{name:'目录详情',exact:true}).click();const dialog=page.getByRole('dialog',{name:'目录绑定与影响',exact:true});
  await expect(dialog.getByRole('button',{name:'关闭',exact:true})).toBeInViewport();expect(await dialog.locator('.workflow-dialog-content').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
  await page.screenshot({path:`work/authorization/impact-${size}.png`,fullPage:true});await dialog.getByRole('button',{name:'关闭',exact:true}).click();
 }
});

test('directory tools remain visible while only the card list scrolls, including expanded compact controls',async({page})=>{
 await page.goto('/?many-roots=1');await page.getByRole('button',{name:'设置与授权',exact:true}).click();await page.getByRole('button',{name:'设置分组：目录与权限',exact:true}).click();
 await expect(page.locator('.auth-root-card')).toHaveCount(25);
 for(const [width,height] of [[1440,1000],[1000,650],[1100,700]]){
  await page.setViewportSize({width,height});
  const list=page.getByRole('region',{name:'授权目录列表',exact:true}),header=page.locator('.auth-workspace-header');
  const before=await header.boundingBox();expect(await list.evaluate(el=>el.scrollHeight>el.clientHeight)).toBe(true);
  await list.hover();await page.mouse.wheel(0,900);await expect.poll(()=>list.evaluate(el=>el.scrollTop)).toBeGreaterThan(100);
  expect(Math.abs((await header.boundingBox())!.y-before!.y)).toBeLessThan(1);
  await expect(page.getByRole('textbox',{name:'搜索授权目录'})).toBeInViewport();await expect(page.getByRole('button',{name:'授权日志',exact:true})).toBeInViewport();
  expect(await list.evaluate(el=>el.getBoundingClientRect().top>=document.querySelector('.auth-workspace-header')!.getBoundingClientRect().bottom-1)).toBe(true);
  expect(await page.locator('.settings-controller').evaluate(el=>el.scrollTop)).toBe(0);
  await list.focus();await page.keyboard.press('End');await expect.poll(()=>list.evaluate(el=>el.scrollTop)).toBeGreaterThan(100);await expect(page.getByRole('textbox',{name:'搜索授权目录'})).toBeInViewport();
  await page.screenshot({path:`work/scrolling/directories-default-${width}.png`,fullPage:true});
  if(await page.getByRole('button',{name:'批量管理',exact:true}).count())await page.getByRole('button',{name:'批量管理',exact:true}).click();await page.getByRole('checkbox',{name:'选择授权目录：临时资料',exact:true}).check();
  await page.locator('.auth-advanced-filters>summary').click();
  expect((await list.boundingBox())!.height).toBeGreaterThan(150);
  await expect(page.getByRole('combobox',{name:'按绑定筛选目录'})).toBeInViewport();
  await page.screenshot({path:`work/scrolling/directories-${width}.png`,fullPage:true});
  await page.getByRole('button',{name:'清除选择',exact:true}).click();await page.locator('.auth-advanced-filters>summary').click();
  await page.getByRole('textbox',{name:'搜索授权目录'}).fill('移动硬盘');await expect(page.locator('.auth-root-card')).toHaveCount(1);expect(await list.evaluate(el=>el.scrollTop)).toBe(0);
  await page.getByRole('textbox',{name:'搜索授权目录'}).fill('');
 }
 expect((await page.evaluate(()=>(window as any).authorizationCalls)).some((c:any)=>c.cmd==='authorization_change')).toBe(false);
});


test('offline root relocation previews both paths and requires a separate checked confirmation',async({page})=>{
 await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,old=api.invoke;api.invoke=async(cmd:string,args:any)=>{if(cmd==='authorization_relocate_pick')return{ticket:'reloc-ticket-1',path:'G:/重新定位资料'};if(cmd==='authorization_relocate'){(window as any).relocationArgs=args;return[...await old('root_list',{}),{id:'new-root',name:'重新定位资料',path:'G:/重新定位资料',access:'readOnly'}];}return old(cmd,args);};});
 const card=page.locator('.auth-root-card[data-root-id="offline"]');await card.getByRole('button',{name:'重新定位…',exact:true}).click();const dialog=page.getByRole('dialog',{name:'确认重新定位目录',exact:true});await expect(dialog).toContainText('G:/重新定位资料');await expect(dialog).toContainText('历史路径与撤销依据不重定向');await expect(dialog.getByRole('button',{name:'确认迁移绑定',exact:true})).toBeDisabled();expect(await page.evaluate(()=>(window as any).relocationArgs)).toBeUndefined();await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认迁移绑定',exact:true}).click();const args=await page.evaluate(()=>(window as any).relocationArgs);expect(args.selection.id).toBe('offline');expect(args.ticket).toBe('reloc-ticket-1');expect(args.confirmed).toBe(true);await expect(page.locator('.auth-root-card[data-root-id="new-root"]')).toContainText('只读授权');
});

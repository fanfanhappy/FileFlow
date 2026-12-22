import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{
 await installSettingsFixture(page);await page.addInitScript(()=>{
  const calls:any[]=[],callbacks=new Map<number,any>(),listeners=new Map<string,number[]>();let seq=0,request:any=null,archived=true,completed=false;
  const roots=[{id:'r',name:'工作资料',path:'D:\\工作资料',access:'readWrite'},{id:'r2',name:'其他目录',path:'D:\\其他目录',access:'readWrite'}];
  const profiles=[{id:'default',name:'当前方案',enabled:true,rootIds:['r'],monitorEnabled:false,intervalSeconds:60},{id:'office',name:'投递专用',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
  const rule={id:'rule',profileId:'default',name:'组合规则',enabled:true,priority:100,condition:{type:'all',conditions:[{type:'extension',value:'pdf'},{type:'sizeGreater',value:100}]},action:'copy',targetRootId:'r2',targetFolder:'归档',renameTemplate:'{stem}.{ext}'};
  const op=(id:string,state='ready')=>({id,source:id+'.pdf',target:'归档/'+id+'.pdf',sourceRootId:'r',targetRootId:'r2',targetRootName:'其他目录',rule:'组合规则',matchedRules:['组合规则'],action:'copy',size:100,state,reasons:[]});
  const batch=(id='p')=>({id,rootId:'r',profileId:'default',profileName:'当前方案',createdAt:Date.now()/1000,expiresAt:Date.now()/1000+900,status:id==='h'||completed?'completed':'preview',token:'token',archived:id==='h'&&archived});
  const preview=(id='p',filter='all',offset=0)=>({batch:batch(id),rows:id==='h'?[op('history','done')]:filter==='blocked'?[op('blocked','blocked')]:[op('a',completed?'done':'ready'),op('blocked','blocked')],counts:completed?{done:2,blocked:1}:{ready:2,blocked:1},total:filter==='blocked'?1:3,offset});
  const emit=(event:string,payload:any)=>{for(const id of listeners.get(event)||[])callbacks.get(id)?.({event,id,payload});};
  Object.assign(window,{flowCalls:calls,flowEmit:emit,updateFlowRule:(changes:any)=>{Object.assign(rule,changes);emit('fileflow:configuration-changed',null);},sendFlowRequest:(unknown=false)=>{request={id:'request',paths:['D:\来源\甲.txt'],authorizationRoots:['D:\来源'],origin:'contextMenu',profileId:'office',requiresAuthorization:unknown};emit('fileflow:drop-proposal',request);}});
  Object.assign(window,{sendKnownFlowRequest:()=>{request={id:'known',paths:[roots[0].path+'\\a.pdf'],authorizationRoots:[roots[0].path],origin:'contextMenu',requiresAuthorization:false};emit('fileflow:drop-proposal',request);}});
  Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:()=>{}}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:(fn:any)=>{callbacks.set(++seq,fn);return seq;},invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});if(cmd==='plugin:event|listen'){listeners.set(args.event,[...(listeners.get(args.event)||[]),args.handler]);return args.handler;}if(cmd==='plugin:event|unlisten')return;
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);if((window as any).fileflowEntryFixture[cmd])return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='root_list')return roots;if(cmd==='profiles_list')return profiles;if(cmd==='profile_save'){const current=profiles.find(p=>p.id===args.profile.id);if(current)Object.assign(current,args.profile);else profiles.push(args.profile);return;}if(cmd==='profile_templates')return[];if(cmd==='rules_list')return[rule];if(['queue_list','preview_list','monitor_status','folder_monitor_list','folder_monitor_latest_runs','folder_monitor_attention'].includes(cmd))return[];
   if(cmd==='pending_summary')return{discovered:0,ready:0,expired:0};if(cmd==='drop_list')return request?[request]:[];if(cmd==='drop_pending')return request;if(cmd==='drop_dismiss'){request=null;return;}
   if(cmd==='drop_preview'){request=null;return[preview()];}if(cmd==='scan_latest')return null;
   if(cmd==='scan_start')return{id:'scan',rootId:args.rootId,entries:[{path:'',parent:'',name:'工作资料',directory:true,size:100,files:1,categories:{}},{path:'a.pdf',parent:'',name:'a.pdf',directory:false,size:100,files:0,category:'文档',categories:{文档:100}}],warnings:[],skipped:0,cancelled:false,timestamp:Date.now()/1000};
   if(cmd==='empty_folders_clean')return{removed:args.folders,skipped:[]};if(cmd==='profile_simulate')return{rootId:'r',rootName:'工作资料',totalFiles:1,matchedFiles:1,unmatchedFiles:0,skipped:0,scannedAt:Date.now()/1000,byRule:[],unmatchedSamples:[]};if(cmd==='rule_test')return{testId:'draft-test',scannedAt:Date.now()/1000,matched:0,total:0,offset:0,rows:[]};if(cmd==='empty_folders_scan')return {ticket:'empty-ticket',expiresAt:Date.now()/1000+900,folders:[{path:'空目录',directEmpty:true}]};if(cmd==='scan_progress')return null;if(cmd==='preview_create'||cmd==='preview_rebuild'||cmd==='preview_regenerate'||cmd==='batch_retry')return preview();if(cmd==='preview_resume')return preview(args.id);
   if(cmd==='preview_blocked_write_roots')return[];if(cmd==='preview_page')return preview(args.id,args.filter,args.offset);if(cmd==='preview_ready_ids')return['a','c'];
   if(cmd==='preview_selection')return{...preview(),rows:args.selected.map((id:string)=>op(id)),total:args.selected.length,offset:args.offset};
   if(cmd==='plan_execute'){if(!args.confirmed)throw Error('confirmation required');completed=true;return preview();}
   if(cmd==='history_list'||cmd==='exception_list')return{items:[{batch:batch('h'),counts:{done:1}}],total:1,offset:0,limit:50};if(cmd==='history_archive'){archived=args.archived;return;}
   if(cmd==='desktop_close')return args.exit?'confirmExit':'hidden';if(cmd==='desktop_status')return{trayReady:true,monitoringPaused:false};if(cmd==='app_info')return{version:'3.1.0',buildTimestamp:'1796371200',executable:'FileFlow.exe',dataDirectory:'data'};if(cmd==='shell_status')return{installed:false,needsUpdate:false};
   if(['retention_hold','retention_release','dropzone_viewed'].includes(cmd))return;throw Error('Unexpected flow command '+cmd);
  }}});
 });await page.goto('/');
});

test('AND OR and action-chain conversion preserve content, support restore, and native close protects rule drafts',async({page})=>{
 await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'编辑规则：组合规则',exact:true}).click();const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await editor.getByRole('combobox',{name:'文件属性',exact:true}).first().selectOption('any');await expect(editor.getByRole('combobox',{name:'文件属性',exact:true})).toHaveCount(3);await expect(editor.getByRole('spinbutton',{name:'字节数',exact:true})).toHaveValue('100');
 await editor.getByRole('combobox',{name:'文件属性',exact:true}).first().selectOption('not');await editor.getByRole('combobox',{name:'文件属性',exact:true}).first().selectOption('all');await expect(editor.getByRole('combobox',{name:'文件属性',exact:true}).nth(1)).toHaveValue('not');
 await editor.getByRole('checkbox',{name:'多个动作（高级）',exact:true}).check();await editor.getByRole('button',{name:'添加动作',exact:true}).click();await expect(editor.locator('.action-step')).toHaveCount(2);await editor.getByRole('checkbox',{name:'多个动作（高级）',exact:true}).click();const switcher=page.getByRole('dialog',{name:'改为单动作',exact:true});await expect(switcher).toBeVisible();await switcher.getByRole('button',{name:'保留第一步并切换',exact:true}).click();await editor.getByRole('button',{name:'恢复原动作链',exact:true}).click();await expect(editor.locator('.action-step')).toHaveCount(2);
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();await page.evaluate(()=>(window as any).flowEmit('fileflow:desktop-request','exit'));const guard=page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true});await expect(guard).toContainText('组合规则');await guard.getByRole('button',{name:'返回编辑',exact:true}).click();await expect(editor).toBeVisible();await expect(editor.locator('.action-step')).toHaveCount(2);
});

test('external requests do not change a rule editor or its profile and remain queued for explicit review',async({page})=>{
 await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'编辑规则：组合规则',exact:true}).click();const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByRole('textbox',{name:'规则名称'}).fill('未保存编辑');await page.evaluate(()=>(window as any).sendFlowRequest(true));await expect(editor).toBeVisible();await expect(editor.getByRole('textbox',{name:'规则名称'})).toHaveValue('未保存编辑');await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();await expect(page.getByRole('button',{name:'编辑规则：未保存编辑',exact:true})).toBeVisible();await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();await page.getByRole('button',{name:'检查投递',exact:true}).click();const intake=page.getByRole('dialog',{name:'选择整理方案',exact:true});await expect(intake.getByRole('button',{name:'生成整理预览',exact:true})).toBeEnabled();await intake.getByRole('button',{name:'稍后处理',exact:true}).click();expect((await page.evaluate(()=>(window as any).flowCalls)).some((c:any)=>c.cmd==='plan_execute'||c.cmd==='drop_preview')).toBe(false);
});

test('filtering preserves selection with a compact hidden-count, cross-page selection has a manifest, execution stays on results and can return to the source',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();await page.getByRole('button',{name:'扫描',exact:true}).click();await page.getByRole('button',{name:'生成整理预览',exact:true}).click();await page.getByRole('combobox',{name:'预览状态筛选'}).selectOption('blocked');const hidden=page.getByText('另有 1 项未显示',{exact:true});await expect(hidden).toBeVisible();await expect(hidden).toHaveClass('lh-page-stat');await expect(hidden).toHaveCSS('font-size','12px');await expect(page.getByRole('button',{name:'执行所选 1 项',exact:true})).toBeEnabled();await page.getByRole('combobox',{name:'预览状态筛选'}).selectOption('all');await page.getByRole('button',{name:'选择全部可执行项',exact:true}).click();await page.getByRole('button',{name:'执行所选 2 项',exact:true}).click();const confirm=page.getByRole('dialog',{name:'确认执行整理',exact:true});await expect(confirm.locator('.selection-manifest')).toContainText('c.pdf');await confirm.getByRole('button',{name:'确认执行',exact:true}).click();await expect(page.locator('.execution-result')).toContainText('成功 2 项');await expect(page.locator('.organizer-page')).toBeVisible();await page.getByRole('button',{name:'返回文件扫描',exact:true}).click();await expect(page.getByPlaceholder('筛选文件名或路径…')).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).flowCalls);expect(calls.filter((c:any)=>c.cmd==='plan_execute').at(-1).args.selected).toEqual(['a','c']);
});

test('history and exceptions keep independent filters and archived records can be restored from the inclusive view',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^历史与恢复/}).click();await page.getByRole('tab',{name:/^异常中心/}).click();await page.getByRole('textbox',{name:'搜索历史或异常'}).fill('异常查询');await page.getByRole('tab',{name:'全部历史',exact:true}).click();await expect(page.getByRole('textbox',{name:'搜索历史或异常'})).toHaveValue('');await page.getByText('日期与归档',{exact:true}).click();await page.getByRole('combobox',{name:'历史归档范围'}).selectOption('all');await page.getByRole('button',{name:'查看详情',exact:true}).click();const details=page.getByRole('dialog',{name:'操作批次详情',exact:true});await details.getByRole('button',{name:'归档管理…',exact:true}).click();const archive=page.getByRole('dialog',{name:'归档记录',exact:true});await archive.getByRole('button',{name:'恢复到常用历史',exact:true}).click();expect((await page.evaluate(()=>(window as any).flowCalls)).filter((c:any)=>c.cmd==='history_archive').at(-1).args.archived).toBe(false);
 await page.getByRole('tab',{name:/^异常中心/}).click();await expect(page.getByRole('textbox',{name:'搜索历史或异常'})).toHaveValue('异常查询');
});

test('profile saves do not switch the active scheme and profile drafts are protected on exit',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'管理规则方案',exact:true}).click();const manager=page.getByRole('dialog',{name:'管理规则方案',exact:true});await manager.getByRole('button',{name:/^投递专用/}).click();await manager.getByRole('textbox',{name:'方案名称',exact:true}).fill('修改后的方案');await page.evaluate(()=>(window as any).flowEmit('fileflow:desktop-request','exit'));const guard=page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true});await expect(guard).toContainText('修改后的方案');await guard.getByRole('button',{name:'返回编辑',exact:true}).click();await manager.getByRole('button',{name:'保存方案',exact:true}).click();await expect(manager).not.toBeVisible();await page.getByRole('button',{name:'管理规则方案',exact:true}).click();await expect(manager.getByRole('button',{name:/^当前方案/})).toContainText('当前');await manager.getByRole('button',{name:/^修改后的方案/}).click();await expect(manager.getByRole('button',{name:'使用此方案',exact:true})).toBeDisabled();await expect(manager.getByRole('button',{name:/^当前方案/})).toContainText('当前');
});

test('scanner filter and selection contexts are separate per directory',async({page})=>{
 const sidebar=page.locator('aside'),filter=page.getByPlaceholder('筛选文件名或路径…');await sidebar.getByRole('button',{name:/^工作资料/}).click();await filter.fill('资料A');await sidebar.getByRole('button',{name:/^其他目录/}).click();await expect(filter).toHaveValue('');await filter.fill('资料B');await sidebar.getByRole('button',{name:/^工作资料/}).click();await expect(filter).toHaveValue('资料A');await sidebar.getByRole('button',{name:/^其他目录/}).click();await expect(filter).toHaveValue('资料B');
});


test('saved rule refresh does not invent dirty drafts and never replaces an actual user draft',async({page})=>{
 await page.getByRole('tab',{name:'整理规则'}).click();
 await page.evaluate(()=>(window as any).updateFlowRule({priority:101}));
 await page.getByRole('button',{name:'编辑规则：组合规则',exact:true}).click();const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await editor.locator('.rule-editor-scope > summary').click();
 await expect(editor.getByRole('spinbutton',{name:'优先级',exact:true})).toHaveValue('101');
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();await page.evaluate(()=>(window as any).flowEmit('fileflow:desktop-request','exit'));
 await expect(page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true})).not.toBeVisible();await page.getByRole('dialog',{name:'确认退出 FileFlow',exact:true}).getByRole('button',{name:'继续运行',exact:true}).click();
 await page.getByRole('button',{name:'编辑规则：组合规则',exact:true}).click();await editor.getByLabel('规则名称',{exact:true}).fill('真正的用户草稿');await page.evaluate(()=>(window as any).updateFlowRule({priority:102}));
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('真正的用户草稿');await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();await page.evaluate(()=>(window as any).flowEmit('fileflow:desktop-request','exit'));await expect(page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true})).toBeVisible();
});


test('filtered file cannot remain an invisible action target; unrelated root event does not stale the scan',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();
 await page.getByRole('button',{name:'扫描',exact:true}).click();
 await page.locator('.file-row-name').getByText('a.pdf',{exact:true}).click();
 await expect(page.getByRole('button',{name:'快速预览',exact:true})).toBeVisible();
 await page.getByPlaceholder('筛选文件名或路径…').fill('missing');
 await expect(page.getByRole('button',{name:'快速预览',exact:true})).toHaveCount(0);
 await expect(page.locator('.lh-storage-strip')).toContainText('筛选结果 0 项');
 await page.evaluate(()=>(window as any).flowEmit('fileflow:files-changed',{rootIds:['r2']}));
 await expect(page.locator('.lh-storage-strip')).not.toContainText('历史快照');
 await page.evaluate(()=>(window as any).flowEmit('fileflow:files-changed',{rootIds:['r']}));
 await expect(page.locator('.lh-storage-strip')).toContainText('历史快照');
});
test('empty folder command starts no scan until requested and selects nothing by default',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();
 await expect(page.getByRole('button',{name:'清理空目录',exact:true})).toHaveCount(0);
 await page.keyboard.press('Control+k');await page.getByRole('option',{name:/^检查空文件夹/}).click();
 const dialog=page.getByRole('dialog',{name:'检查空文件夹'});
 await expect(dialog).toBeVisible();
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='empty_folders_scan'))).toBe(false);
 await dialog.getByRole('button',{name:'开始检查'}).click();
 await expect(dialog.getByRole('checkbox')).not.toBeChecked();
 await expect(dialog.getByRole('button',{name:'永久移除所选 0 个空文件夹'})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='empty_folders_clean'))).toBe(false);
});
test('scanner more menu exposes empty folder check without starting a scan, supports keyboard and fits the narrow window',async({page})=>{
 await page.setViewportSize({width:1000,height:650});
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();
 const trigger=page.getByRole('button',{name:'更多文件操作'}),menu=page.getByRole('menu',{name:'文件夹操作'});
 await expect(trigger).toBeVisible();await trigger.focus();await page.keyboard.press('Enter');
 await expect(menu).toBeInViewport({ratio:1});await expect(trigger).toHaveAttribute('aria-expanded','true');
 await expect(menu.getByRole('menuitem',{name:'检查空文件夹'})).toBeFocused();
 await page.keyboard.press('Escape');await expect(menu).toHaveCount(0);await expect(trigger).toBeFocused();
 await trigger.click();await expect(menu).toBeVisible();await page.getByPlaceholder('筛选文件名或路径…').click();await expect(menu).toHaveCount(0);
 await page.getByRole('button',{name:'切换为深色模式'}).click();await trigger.click();
 await expect(menu).toBeInViewport({ratio:1});
 const themeSurface=await page.evaluate(()=>{const sample=document.createElement('span');sample.style.backgroundColor='var(--ff-surface)';document.body.append(sample);const color=getComputedStyle(sample).backgroundColor;sample.remove();return color;});
 await expect(menu).toHaveCSS('background-color',themeSurface);
 await menu.getByRole('menuitem',{name:'检查空文件夹'}).click();const dialog=page.getByRole('dialog',{name:'检查空文件夹'});
 await expect(dialog).toContainText('D:\\工作资料');
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='empty_folders_scan'||c.cmd==='empty_folders_clean'))).toBe(false);
 await dialog.getByRole('button',{name:'关闭',exact:true}).click();await expect(dialog).not.toBeVisible();await expect(menu).toHaveCount(0);
});
test('sidebar context menu checks the right-clicked authorization without switching the current workspace',async({page})=>{
 const sidebar=page.locator('aside'),current=sidebar.getByRole('button',{name:/^工作资料/}),other=sidebar.getByRole('button',{name:/^其他目录/});
 await current.click();await page.getByRole('button',{name:'扫描',exact:true}).click();await page.getByPlaceholder('筛选文件名或路径…').fill('a.pdf');
 await other.click({button:'right'});const menu=page.getByRole('menu',{name:'文件夹操作'});
 await expect(menu).toBeInViewport({ratio:1});await expect(other).toHaveAttribute('aria-expanded','true');
 await menu.getByRole('menuitem',{name:'检查空文件夹'}).click();const dialog=page.getByRole('dialog',{name:'检查空文件夹'});
 await expect(dialog).toContainText('D:\\其他目录');
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='empty_folders_scan'))).toBe(false);
 await dialog.getByRole('button',{name:'开始检查'}).click();await expect(dialog.getByRole('checkbox')).not.toBeChecked();
 expect(await page.evaluate(()=>(window as any).flowCalls.find((c:any)=>c.cmd==='empty_folders_scan').args.rootId)).toBe('r2');
 await dialog.getByRole('button',{name:'关闭',exact:true}).click();await expect(current).toHaveAttribute('aria-current','location');
 await expect(page.getByPlaceholder('筛选文件名或路径…')).toHaveValue('a.pdf');
 await other.focus();await page.keyboard.press('Shift+F10');await expect(menu).toBeVisible();await page.keyboard.press('Escape');await expect(menu).toHaveCount(0);await expect(other).toBeFocused();
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='empty_folders_clean'))).toBe(false);
});
test('known single dedicated intake skips redundant selection but requires known-only backend preview',async({page})=>{
 await page.evaluate(()=>(window as any).sendKnownFlowRequest());
 await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();
 await page.getByRole('button',{name:'生成整理预览',exact:true}).click();
 await expect(page.getByRole('tab',{name:'整理预览'})).toHaveAttribute('aria-selected','true');
 expect(await page.evaluate(()=>(window as any).flowCalls.find((c:any)=>c.cmd==='drop_preview').args)).toMatchObject({profileId:'default',knownOnly:true,confirmed:true});
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='plan_execute'))).toBe(false);
});

test('hiding to tray preserves a rule draft while a real exit still requests a decision',async({page})=>{
 await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'编辑规则：组合规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByLabel('规则名称',{exact:true}).fill('托盘恢复的草稿');
 await page.evaluate(()=>(window as any).flowEmit('fileflow:desktop-request','close'));
 await expect.poll(()=>page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='desktop_close'&&!c.args.exit&&!c.args.confirmed))).toBe(true);
 await expect(page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true})).toHaveCount(0);await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('托盘恢复的草稿');
 await page.evaluate(()=>(window as any).flowEmit('fileflow:desktop-request','exit'));await expect(page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true})).toBeVisible();
});
test('saved-rule checks do not silently include an unsaved draft and the editor tests its current condition',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'编辑规则：组合规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByRole('textbox',{name:'匹配值',exact:true}).fill('jpg');
 await editor.getByRole('button',{name:'测试当前草稿',exact:true}).click();
 expect((await page.evaluate(()=>(window as any).flowCalls.find((c:any)=>c.cmd==='rule_test'))).args.rule.condition.conditions[0].value).toBe('jpg');
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();await expect(page.locator('.lh-draft-banner')).toContainText('使用已保存规则');
 await page.getByRole('button',{name:'检查已保存规则',exact:true}).click();
 const saved=await page.evaluate(async()=> (await (window as any).__TAURI_INTERNALS__.invoke('rules_list'))[0]);expect(saved.condition.conditions[0].value).toBe('pdf');
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='rule_save'))).toBe(false);
});
test('permanent empty-folder removal waits for its separate checked confirmation',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();await page.keyboard.press('Control+k');
 const cmd=page.getByRole('dialog',{name:'快速命令面板'});await cmd.getByRole('textbox',{name:'搜索命令'}).fill('空文件夹');await cmd.getByRole('option').first().click();
 const modal=page.getByRole('dialog',{name:'检查空文件夹',exact:true});await modal.getByRole('button',{name:'开始检查',exact:true}).click();await modal.locator('.empty-folder-item input').check();
 await modal.getByRole('button',{name:'永久移除所选 1 个空文件夹',exact:true}).click();
 const confirm=page.getByRole('dialog',{name:'确认永久移除空文件夹',exact:true});await expect(confirm.getByRole('button',{name:'确认永久移除 1 个目录',exact:true})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).flowCalls.some((c:any)=>c.cmd==='empty_folders_clean'))).toBe(false);
 await confirm.getByRole('checkbox').check();await confirm.getByRole('button',{name:'确认永久移除 1 个目录',exact:true}).click();await expect(confirm).toHaveCount(0);
 expect((await page.evaluate(()=>(window as any).flowCalls.filter((c:any)=>c.cmd==='empty_folders_clean')))).toHaveLength(1);
});

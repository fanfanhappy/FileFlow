import {test,expect,type Page} from '@playwright/test';
import {openPickerMetrics} from '../tools/select_geometry.mjs';
import {settingsFixture,entryFixture} from './settings-fixture';
async function mount(page:Page,surface=false){
 await page.addInitScript(({settings,entry,surface})=>{
  const state:any=structuredClone(entry),calls:any[]=[];let proposal:any=null;const callbacks=new Map<number,any>(),listeners=new Map<string,Set<number>>();let sequence=0;
  state.dropzone_status.profiles.push({id:'office',name:'中文办公资料 · 下载与归档方案',enabled:true});state.dropzone_status.profiles.push({id:'photos',name:'照片整理',enabled:true},{id:'archive',name:'归档备份',enabled:true});state.dropzone_status.profiles.push({id:'disabled',name:'停用方案',enabled:false});
  state.dropzone_status.bookmarks=[{id:'1',profileId:'default',shortName:'默认',monitor:null,edge:'right',color:'blue',position:24,visible:true,expanded:false,state:'idle',message:'拖入文件，先生成预览',count:0,requestId:null,unread:false}];state.dropzone_status.bookmarkId='1';state.dropzone_status.monitors=['DISPLAY1'];
  const emit=(event:string,payload:any)=>{for(const id of listeners.get(event)||[])callbacks.get(id)?.({event,id,payload});};
  Object.assign(window,{entryCalls:calls,entryState:state,emitEntry:emit,foreignShortcut:false,dropFailure:false,setProposal:(known:boolean)=>{proposal={id:'native-ticket',paths:['D:\资料\甲.txt'],authorizationRoots:['D:\资料'],origin:'floatingDrop',profileId:'office',requiresAuthorization:!known};state.dropzone_status.requestId=proposal.id;emit('fileflow:drop-proposal',proposal);}});
  Object.defineProperty(window,'__FILEFLOW_SURFACE__',{value:surface?'dropzone':undefined});Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:(event:string,id:number)=>listeners.get(event)?.delete(id)}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{metadata:{currentWindow:{label:surface?'dropzone':'main'},currentWebview:{label:surface?'dropzone':'main'}},transformCallback:(fn:any)=>{callbacks.set(++sequence,fn);return sequence;},invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});if(cmd==='plugin:event|listen'){const ids=listeners.get(args.event)||new Set<number>();ids.add(args.handler);listeners.set(args.event,ids);return args.handler;}if(cmd==='plugin:event|unlisten')return;
   if(cmd==='settings_get')return structuredClone(settings);if(state[cmd])return structuredClone(state[cmd]);
   if(cmd==='dropzone_configure'){if(args.visible!=null)state.dropzone_status.visible=args.visible;if(args.bookmarks)state.dropzone_status.bookmarks=args.bookmarks.map((b:any)=>({...b,expanded:false,state:'idle',count:0,requestId:null,unread:false}));if(args.profileId)state.dropzone_status.bookmarks[0].profileId=args.profileId;state.dropzone_status.profileId=state.dropzone_status.bookmarks[0].profileId;return structuredClone(state.dropzone_status);}
   if(cmd==='dropzone_expand'){state.dropzone_status.bookmarks[0].expanded=args.expanded;return;}if(cmd==='dropzone_hide'||cmd==='dropzone_open'||cmd==='dropzone_viewed')return;
   if(cmd==='sendto_change'){if(!args.confirmed)throw Error('需确认');if((window as any).foreignShortcut)throw Error('同名快捷方式不属于FileFlow，未覆盖或移除');state.sendto_status.installed=args.install;return structuredClone(state.sendto_status);}
   if(cmd==='sendto_open'||cmd==='desktop_action')return;
   if(cmd==='modern_menu_change'){if(!args.confirmed||!state.modern_menu_status.packageReady)throw Error('缺少签名身份包');state.modern_menu_status.installed=args.install;return structuredClone(state.modern_menu_status);}
   if(cmd==='dropzone_submit'){if((window as any).dropFailure)throw Error('当前方案已停用，请重新选择');Object.assign(state.dropzone_status,{state:'processing',message:'正在生成整理预览',count:args.paths.length});Object.assign(state.dropzone_status.bookmarks[0],{state:'processing',count:args.paths.length,unread:true});return structuredClone(state.dropzone_status);}
   if(cmd==='dropzone_feedback'){if(args.id===state.dropzone_status.requestId)Object.assign(state.dropzone_status,{state:args.state,message:'预览已生成，请在主窗口确认'});return;}
   if(cmd==='root_list')return[{id:'r',name:'资料',path:'D:\资料',access:'readWrite'}];
   if(cmd==='profiles_list')return state.dropzone_status.profiles.map((p:any)=>({...p,rootIds:[],monitorEnabled:false,intervalSeconds:60}));
   if(['rules_list','queue_list','preview_list','authorization_overview','history_list','monitor_status'].includes(cmd))return[];
   if(cmd==='scan_latest')return null;if(cmd==='drop_pending')return proposal;if(cmd==='drop_dismiss'){proposal=null;return;}
   if(cmd==='drop_preview'){proposal=null;return[{batch:{id:'b',rootId:'r',profileId:args.profileId,profileName:'中文办公资料',createdAt:Date.now()/1000,expiresAt:Date.now()/1000+900,status:'preview',token:'t'},rows:[{id:'op',source:'甲.txt',target:'归档/甲.txt',sourceRootId:'r',targetRootId:'r',targetRootName:'资料',rule:'文档归档',matchedRules:['文档归档'],action:'copy',size:10,state:'ready',reasons:[]}],counts:{ready:1},total:1,offset:0}];}
   if(cmd==='app_info')return{version:'1.10.0',buildTimestamp:'1796371200',executable:'FileFlow.exe',dataDirectory:'data',upgradeMode:'手动升级'};
   if(cmd==='shell_status')return{installed:false,needsUpdate:false,command:null};throw Error('Unexpected entry command '+cmd);
  }}});
 },{settings:settingsFixture,entry:entryFixture,surface});await page.goto('/');
 if(!surface){await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'设置分组：投递与系统入口',exact:true}).click();}
}
test('floating preference and SendTo integration remain clear and require confirmed installation',async({page})=>{
 await mount(page);await page.getByRole('button',{name:'配置投递书签',exact:true}).click();await page.getByRole('button',{name:'显示投递书签',exact:true}).click();await expect(page.getByRole('button',{name:'隐藏全部书签',exact:true})).toBeVisible();await page.getByRole('button',{name:'配置书签 1',exact:true}).click();await page.getByRole('combobox',{name:'书签 1 绑定方案',exact:true}).selectOption('office');await page.getByRole('button',{name:'保存书签',exact:true}).click();
 await page.getByRole('dialog',{name:'配置投递书签',exact:true}).getByRole('button',{name:'完成',exact:true}).click();await page.locator('#setting-sendto>summary').click();await page.getByRole('button',{name:'安装发送到入口',exact:true}).click();const dialog=page.getByRole('dialog',{name:'安装或更新发送到入口',exact:true});await expect(dialog.getByRole('button',{name:'确认变更入口',exact:true})).toBeDisabled();await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();await expect(dialog).not.toBeVisible();await expect(page.getByRole('button',{name:'更新发送到入口',exact:true})).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).entryCalls);expect(calls.some((c:any)=>c.cmd==='sendto_change'&&c.args.confirmed===true)).toBe(true);expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
 for(const [name,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){await page.setViewportSize({width,height});await page.locator('#setting-dropzone').scrollIntoViewIfNeeded();expect(await page.locator('.settings-controller').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);await page.screenshot({path:`work/entry-points/integration-${name}.png`,fullPage:true});}
});
test('foreign SendTo link is preserved and unsigned modern menu is never presented as installable',async({page})=>{
 await mount(page);await page.locator('.advanced-entry>summary').click();await page.locator('#setting-modernMenu>summary').click();await page.locator('#setting-sendto>summary').click();await expect(page.getByRole('button',{name:'安装现代菜单',exact:true})).toBeDisabled();await expect(page.getByText('待签名发布',{exact:true})).toBeVisible();
 await page.evaluate(()=>(window as any).foreignShortcut=true);await page.getByRole('button',{name:'安装发送到入口',exact:true}).click();const dialog=page.getByRole('dialog',{name:'安装或更新发送到入口',exact:true});await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();await expect(dialog.getByRole('alert')).toContainText('未覆盖或移除');await dialog.getByRole('button',{name:'取消',exact:true}).click();
 const calls=await page.evaluate(()=>(window as any).entryCalls);expect(calls.some((c:any)=>c.cmd==='modern_menu_change')).toBe(false);
});
test('bookmark is compact, expands for native drag, preserves errors and has a keyboard menu',async({page})=>{
 await page.setViewportSize({width:34,height:84});await mount(page,true);
 await expect(page.locator('.bookmark-detail')).toHaveCount(0);await page.screenshot({path:'work/bookmarks/collapsed-right.png'});
 await page.locator('.bookmark-trigger').hover();await expect(page.locator('.floating-drop')).toHaveClass(/is-expanded/);await page.setViewportSize({width:196,height:112});await expect(page.locator('.bookmark-detail')).toBeVisible();
 expect(await page.locator('.floating-drop').evaluate(el=>el.scrollHeight<=el.clientHeight&&el.scrollWidth<=el.clientWidth)).toBe(true);
 await page.evaluate(()=>{const w=window as any;w.emitEntry('tauri://drag-enter',{paths:['D:\资料\甲.txt'],position:{x:5,y:5}});});await expect(page.getByText('松开生成预览')).toBeVisible();
 await page.evaluate(()=>{const w=window as any;w.emitEntry('tauri://drag-drop',{paths:['D:\资料\甲.txt','D:\资料\乙.txt'],position:{x:5,y:5}});});
 await expect.poll(()=>page.evaluate(()=>(window as any).entryCalls.filter((c:any)=>c.cmd==='dropzone_submit').length)).toBe(1);
 await page.evaluate(()=>{const w=window as any;Object.assign(w.entryState.dropzone_status.bookmarks[0],{expanded:true,state:'ready',count:2,unread:true,message:'预览已生成'});w.emitEntry('fileflow:dropzone-changed',null);});await expect(page.getByRole('status')).toContainText('2 项');await page.screenshot({path:'work/bookmarks/expanded-ready.png'});
 await page.getByRole('button',{name:'查看本次投递',exact:true}).click();expect(await page.evaluate(()=>(window as any).entryCalls.some((c:any)=>c.cmd==='dropzone_open'))).toBe(true);
 await page.evaluate(()=>{const w=window as any;w.entryState.dropzone_status.bookmarks[0].attentionCount=1;w.emitEntry('fileflow:dropzone-changed',null);});await expect(page.getByText('预览需处理 · 点击查看',{exact:true})).toBeVisible();await expect(page.getByRole('status')).toContainText('1 项受阻或冲突');
 await page.evaluate(()=>{const w=window as any;w.dropFailure=true;w.emitEntry('tauri://drag-drop',{paths:['D:\资料\甲.txt'],position:{x:5,y:5}});});await expect(page.getByRole('alert')).toContainText('当前方案已停用');
 await page.locator('.bookmark-trigger').focus();await page.keyboard.press('Shift+F10');await expect(page.getByRole('menu',{name:'书签操作'})).toBeVisible();await page.keyboard.press('Escape');await expect(page.getByRole('menu')).toHaveCount(0);
});

test('four bookmarks have distinct schemes and colours, enforce the limit and keep editing compact',async({page})=>{
 await mount(page);await page.getByRole('button',{name:'配置投递书签',exact:true}).click();for(const profile of ['office','photos','archive']){await page.getByRole('combobox',{name:'新书签方案'}).selectOption(profile);await page.getByRole('button',{name:'添加书签',exact:true}).click();}
 await expect(page.locator('.bookmark-config')).toHaveCount(4);await expect(page.getByRole('button',{name:'添加书签',exact:true})).toBeDisabled();
 expect(await page.locator('.bookmark-config').evaluateAll(els=>new Set(els.map(el=>el.className)).size)).toBe(4);
 await page.getByRole('button',{name:'配置书签 2',exact:true}).click();expect(await page.getByRole('combobox',{name:'书签 2 绑定方案',exact:true}).locator('option').count()).toBe(1);
 for(const select of await page.locator('.bookmark-config-form select:enabled').all()){await select.click();const {rect}=await openPickerMetrics(page);expect(rect.top).toBeGreaterThanOrEqual(0);expect(rect.bottom).toBeLessThanOrEqual(page.viewportSize()!.height);await page.keyboard.press('Escape');}
 await page.getByRole('textbox',{name:'书签简称'}).fill('办公');await page.getByRole('button',{name:'配置书签 1',exact:true}).click();await expect(page.getByText('请先保存当前书签，或放弃本次修改后再切换。',{exact:true})).toBeVisible();await page.evaluate(()=>(window as any).emitEntry('fileflow:dropzone-changed',null));await expect(page.getByRole('textbox',{name:'书签简称'})).toHaveValue('办公');await page.getByRole('combobox',{name:'书签停靠边'}).selectOption('left');await page.getByRole('radio',{name:'紫色',exact:true}).check();await page.getByRole('button',{name:'保存书签',exact:true}).click();
 await expect(page.locator('.bookmark-config-form')).toHaveCount(0);
 for(const [name,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){await page.setViewportSize({width,height});expect(await page.getByRole('dialog',{name:'配置投递书签',exact:true}).locator('.workflow-dialog-content').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);await page.screenshot({path:`work/bookmarks/settings-${name}.png`,fullPage:true});}
 await page.getByRole('button',{name:'配置书签 2',exact:true}).click();await page.getByRole('button',{name:'移除',exact:true}).click();await expect(page.getByRole('button',{name:'确认移除书签'})).toBeVisible();await page.getByRole('button',{name:'确认移除书签'}).click();await expect(page.locator('.bookmark-config')).toHaveCount(3);
});

test('top bookmark and unavailable schemes retain meaning without a silent fallback',async({page})=>{
 await page.setViewportSize({width:84,height:34});await mount(page,true);
 await page.evaluate(()=>{const w=window as any;Object.assign(w.entryState.dropzone_status.bookmarks[0],{edge:'top',color:'amber',shortName:'归档',profileId:'disabled'});w.emitEntry('fileflow:dropzone-changed',null);});await expect(page.locator('.floating-drop')).toHaveClass(/edge-top.*tone-amber/);
 await page.screenshot({path:'work/bookmarks/collapsed-top.png'});await page.locator('.bookmark-trigger').focus();await page.setViewportSize({width:196,height:112});await expect(page.getByText('方案已停用',{exact:true})).toBeVisible();await page.screenshot({path:'work/bookmarks/disabled-top.png'});
 await page.evaluate(()=>{const w=window as any;w.entryState.dropzone_status.profiles=[];w.emitEntry('fileflow:configuration-changed',null);});await expect(page.getByText('方案已删除',{exact:true}).first()).toBeVisible();
 await page.getByRole('button',{name:'管理不可用方案',exact:true}).click();expect(await page.evaluate(()=>(window as any).entryCalls.some((c:any)=>c.cmd==='desktop_action'&&c.args.action==='bookmarks'))).toBe(true);
});

test('bookmark size is saved independently and runtime adaptation does not overwrite preferences',async({page})=>{
 await mount(page);await page.getByRole('button',{name:'配置投递书签',exact:true}).click();await page.getByRole('button',{name:'配置书签 1',exact:true}).click();
 const size=page.getByRole('combobox',{name:'书签尺寸',exact:true});await expect(size).toHaveValue('standard');await size.selectOption('compact');
 await expect(page.getByText('跟随系统显示缩放；空间不足时自动紧凑或分列，保留你的尺寸偏好。',{exact:true})).toBeVisible();
 await page.getByRole('button',{name:'保存书签',exact:true}).click();
 await expect(page.locator('.bookmark-config-form')).toHaveCount(0);
 expect(await page.evaluate(()=>(window as any).entryState.dropzone_status.bookmarks[0].size)).toBe('compact');
 await page.evaluate(()=>{const w=window as any;Object.assign(w.entryState.dropzone_status.bookmarks[0],{size:'standard',effectiveSize:'compact',layoutNote:'空间不足，自动紧凑排列',actualMonitor:'DISPLAY1'});w.emitEntry('fileflow:dropzone-changed',null);});
 await expect(page.getByText('空间不足，自动紧凑排列',{exact:true})).toBeVisible();await page.getByRole('button',{name:'配置书签 1',exact:true}).click();await expect(size).toHaveValue('standard');
 await page.getByRole('button',{name:'保存书签',exact:true}).click();
 const saved=await page.evaluate(()=>(window as any).entryCalls.filter((c:any)=>c.cmd==='dropzone_configure').at(-1).args.bookmarks[0]);expect(saved.size).toBe('standard');expect(saved).not.toHaveProperty('effectiveSize');expect(saved).not.toHaveProperty('actualMonitor');
});

test('compact bookmark and its menu fit their native target dimensions on each edge',async({page})=>{
 await page.setViewportSize({width:30,height:72});await mount(page,true);
 for(const edge of ['right','left','top']){
  await page.evaluate(edge=>{const w=window as any;Object.assign(w.entryState.dropzone_status.bookmarks[0],{size:'compact',effectiveSize:'compact',edge,expanded:false});w.emitEntry('fileflow:dropzone-changed',null);},edge);
  await page.setViewportSize(edge==='top'?{width:72,height:30}:{width:30,height:72});await expect(page.locator('.bookmark-surface')).toHaveClass(/size-compact/);
  expect(await page.locator('.bookmark-surface').evaluate(el=>el.scrollWidth<=el.clientWidth&&el.scrollHeight<=el.clientHeight)).toBe(true);
  await page.setViewportSize({width:184,height:104});await page.evaluate(()=>{const w=window as any;w.entryState.dropzone_status.bookmarks[0].expanded=true;w.emitEntry('fileflow:dropzone-changed',null);});
  await expect(page.locator('.bookmark-detail')).toBeVisible();expect(await page.locator('.bookmark-content').evaluate(el=>el.scrollWidth<=el.clientWidth&&el.scrollHeight<=el.clientHeight)).toBe(true);
  await page.locator('.bookmark-trigger').focus();await page.keyboard.press('Shift+F10');await expect(page.getByRole('menu',{name:'书签操作'})).toBeVisible();expect(await page.getByRole('menu').evaluate(el=>el.scrollWidth<=el.clientWidth&&el.scrollHeight<=el.clientHeight)).toBe(true);await page.keyboard.press('Escape');
 }
 await page.screenshot({path:'work/bookmarks/compact-top-adaptive.png'});
});

test('known input queues without navigation and uses its own profile after user review',async({page})=>{
 await mount(page);await page.evaluate(()=>(window as any).setProposal(true));await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();await page.getByRole('button',{name:/^待处理/}).click();await page.getByRole('button',{name:'检查投递',exact:true}).click();await page.getByRole('dialog',{name:'选择整理方案',exact:true}).getByRole('button',{name:'生成整理预览',exact:true}).click();await page.locator('.operation-explanation>summary').click();await expect(page.getByText('文档归档',{exact:true})).toBeVisible();const calls=await page.evaluate(()=>(window as any).entryCalls);expect(calls.filter((c:any)=>c.cmd==='drop_preview')).toHaveLength(1);expect(calls.find((c:any)=>c.cmd==='drop_preview').args.profileId).toBe('office');expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
});
test('unknown floating input still needs read consent and cancellation is reported to the dropzone',async({page})=>{
 await mount(page);await page.evaluate(()=>(window as any).setProposal(false));await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();await page.getByRole('button',{name:/^待处理/}).click();await page.getByRole('button',{name:'检查投递',exact:true}).click();const dialog=page.getByRole('dialog',{name:'选择整理方案',exact:true});await expect(dialog).toBeVisible();await expect(dialog.getByRole('button',{name:'生成整理预览',exact:true})).toBeDisabled();expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='drop_preview')).toBe(false);await dialog.getByRole('button',{name:'取消',exact:true}).click();expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='drop_dismiss'&&c.args.id==='native-ticket')).toBe(true);
});


test('upgrade review updates only outdated installed entries after explicit confirmation',async({page})=>{
 await mount(page);await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,old=api.invoke;let shellOld=true,sendOld=true;(window as any).upgraded=[];api.invoke=async(cmd:string,args:any)=>{if(cmd==='shell_status')return{installed:true,needsUpdate:shellOld,command:'old'};if(cmd==='sendto_status')return{installed:true,needsUpdate:sendOld,conflict:false,directory:'SendTo'};if(cmd==='shell_install'){(window as any).upgraded.push({cmd,args});shellOld=false;return{installed:true,needsUpdate:false};}if(cmd==='sendto_change'){(window as any).upgraded.push({cmd,args});sendOld=false;return{installed:true,needsUpdate:false,conflict:false,directory:'SendTo'};}return old(cmd,args);};});
 await page.getByRole('button',{name:'文件扫描 分析目录与存储空间',exact:true}).click();await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'更新已安装入口…',exact:true}).click();const dialog=page.getByRole('dialog',{name:'安装或更新已安装入口',exact:true});await expect(dialog).toContainText('更新 2 项');await expect(dialog.getByRole('button',{name:'确认变更入口',exact:true})).toBeDisabled();await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();await expect(page.getByRole('button',{name:'更新已安装入口…',exact:true})).toHaveCount(0);expect((await page.evaluate(()=>(window as any).upgraded)).map((c:any)=>c.cmd)).toEqual(['shell_install','sendto_change']);
});

test('bookmark editing owns its save and protects dialog and native close while preserving ordinary preferences',async({page})=>{
 await mount(page);await page.getByRole('button',{name:'设置分组：基础与启动',exact:true}).click();await page.getByRole('combobox',{name:'启动页面',exact:true}).selectOption('history');await expect(page.locator('.settings-savebar')).toBeVisible();
 await page.getByRole('button',{name:'设置分组：投递与系统入口',exact:true}).click();await page.getByRole('button',{name:'配置投递书签',exact:true}).click();const editor=page.getByRole('dialog',{name:'配置投递书签',exact:true});await expect(page.locator('.settings-savebar')).not.toBeVisible();await editor.getByRole('button',{name:'配置书签 1',exact:true}).click();await editor.getByRole('textbox',{name:'书签简称'}).fill('新稿');
 await editor.getByRole('button',{name:'完成',exact:true}).click();const guard=page.getByRole('dialog',{name:'尚有未保存的修改',exact:true});await guard.getByRole('button',{name:'继续编辑',exact:true}).click();await expect(editor.getByRole('textbox',{name:'书签简称'})).toHaveValue('新稿');
 await page.evaluate(()=>(window as any).emitEntry('fileflow:desktop-request','close'));const native=page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true});await expect(native).toBeVisible();await expect(native.getByRole('button',{name:/保存并/})).toHaveCount(0);await native.getByRole('button',{name:'留在设置',exact:true}).click();
 await editor.getByRole('button',{name:'完成',exact:true}).click();await guard.getByRole('button',{name:'放弃修改并继续',exact:true}).click();await expect(editor).not.toBeVisible();await expect(page.locator('.settings-savebar')).toBeVisible();
 expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='dropzone_configure')).toBe(false);
});

test('bookmark context navigation opens the editor once and later settings visits stay compact',async({page})=>{
 await mount(page);await page.evaluate(()=>(window as any).emitEntry('fileflow:bookmark-settings',null));const editor=page.getByRole('dialog',{name:'配置投递书签',exact:true});await expect(editor).toBeVisible();await editor.getByRole('button',{name:'完成',exact:true}).click();
 await page.getByRole('button',{name:'设置分组：基础与启动',exact:true}).click();await page.getByRole('button',{name:'设置分组：投递与系统入口',exact:true}).click();await expect(editor).not.toBeVisible();
 await page.getByRole('textbox',{name:'搜索全部设置',exact:true}).fill('投递书签');await page.locator('.settings-search-results>button').filter({hasText:'侧边投递书签'}).click();await expect(editor).toBeVisible();await editor.getByRole('button',{name:'完成',exact:true}).click();
 await page.getByRole('button',{name:'设置分组：基础与启动',exact:true}).click();await page.getByRole('button',{name:'设置分组：投递与系统入口',exact:true}).click();await expect(editor).not.toBeVisible();
});

import {test,expect,type Page} from '@playwright/test';
import {settingsFixture,entryFixture} from './settings-fixture';
async function mount(page:Page,surface=false){
 await page.addInitScript(({settings,entry,surface})=>{
  const state:any=structuredClone(entry),calls:any[]=[];let proposal:any=null;const callbacks=new Map<number,any>(),listeners=new Map<string,Set<number>>();let sequence=0;
  state.dropzone_status.profiles.push({id:'office',name:'中文办公资料 · 下载与归档方案',enabled:true});state.dropzone_status.profiles.push({id:'disabled',name:'停用方案',enabled:false});
  const emit=(event:string,payload:any)=>{for(const id of listeners.get(event)||[])callbacks.get(id)?.({event,id,payload});};
  Object.assign(window,{entryCalls:calls,entryState:state,emitEntry:emit,foreignShortcut:false,dropFailure:false,setProposal:(known:boolean)=>{proposal={id:'native-ticket',paths:['D:\资料\甲.txt'],authorizationRoots:['D:\资料'],origin:'floatingDrop',profileId:'office',requiresAuthorization:!known};state.dropzone_status.requestId=proposal.id;emit('fileflow:drop-proposal',proposal);}});
  Object.defineProperty(window,'__FILEFLOW_SURFACE__',{value:surface?'dropzone':undefined});Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:(event:string,id:number)=>listeners.get(event)?.delete(id)}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{metadata:{currentWindow:{label:surface?'dropzone':'main'},currentWebview:{label:surface?'dropzone':'main'}},transformCallback:(fn:any)=>{callbacks.set(++sequence,fn);return sequence;},invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});if(cmd==='plugin:event|listen'){const ids=listeners.get(args.event)||new Set<number>();ids.add(args.handler);listeners.set(args.event,ids);return args.handler;}if(cmd==='plugin:event|unlisten')return;
   if(cmd==='settings_get')return structuredClone(settings);if(state[cmd])return structuredClone(state[cmd]);
   if(cmd==='dropzone_configure'){if(args.visible!==null)state.dropzone_status.visible=args.visible;if(args.profileId)state.dropzone_status.profileId=args.profileId;return structuredClone(state.dropzone_status);}
   if(cmd==='sendto_change'){if(!args.confirmed)throw Error('需确认');if((window as any).foreignShortcut)throw Error('同名快捷方式不属于FileFlow，未覆盖或移除');state.sendto_status.installed=args.install;return structuredClone(state.sendto_status);}
   if(cmd==='sendto_open'||cmd==='desktop_action')return;
   if(cmd==='modern_menu_change'){if(!args.confirmed||!state.modern_menu_status.packageReady)throw Error('缺少签名身份包');state.modern_menu_status.installed=args.install;return structuredClone(state.modern_menu_status);}
   if(cmd==='dropzone_submit'){if((window as any).dropFailure)throw Error('当前方案已停用，请重新选择');Object.assign(state.dropzone_status,{state:'processing',message:'正在生成整理预览',count:args.paths.length});return structuredClone(state.dropzone_status);}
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
 if(!surface){await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'设置分组：集成与高级',exact:true}).click();}
}
test('floating preference and SendTo integration remain clear and require confirmed installation',async({page})=>{
 await mount(page);await page.getByRole('button',{name:'显示悬浮投递',exact:true}).click();await expect(page.getByRole('button',{name:'收起悬浮投递',exact:true})).toBeVisible();await page.getByRole('combobox',{name:'投递使用方案',exact:true}).selectOption('office');
 await page.getByRole('button',{name:'安装发送到入口',exact:true}).click();const dialog=page.getByRole('dialog',{name:'安装或更新发送到入口',exact:true});await expect(dialog.getByRole('button',{name:'确认变更入口',exact:true})).toBeDisabled();await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();await expect(dialog).not.toBeVisible();await expect(page.getByRole('button',{name:'更新发送到入口',exact:true})).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).entryCalls);expect(calls.some((c:any)=>c.cmd==='sendto_change'&&c.args.confirmed===true)).toBe(true);expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
 for(const [name,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){await page.setViewportSize({width,height});await page.locator('#setting-dropzone').scrollIntoViewIfNeeded();expect(await page.locator('.settings-controller').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);await page.screenshot({path:`work/entry-points/integration-${name}.png`,fullPage:true});}
});
test('foreign SendTo link is preserved and unsigned modern menu is never presented as installable',async({page})=>{
 await mount(page);await expect(page.getByRole('button',{name:'安装现代菜单',exact:true})).toBeDisabled();await expect(page.getByText('待签名发布',{exact:true})).toBeVisible();
 await page.evaluate(()=>(window as any).foreignShortcut=true);await page.getByRole('button',{name:'安装发送到入口',exact:true}).click();const dialog=page.getByRole('dialog',{name:'安装或更新发送到入口',exact:true});await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();await expect(dialog.getByRole('alert')).toContainText('未覆盖或移除');await dialog.getByRole('button',{name:'取消',exact:true}).click();
 const calls=await page.evaluate(()=>(window as any).entryCalls);expect(calls.some((c:any)=>c.cmd==='modern_menu_change')).toBe(false);
});
test('floating surface fits 264 by 174 with Chinese profile, native drag feedback and recoverable errors',async({page})=>{
 await page.setViewportSize({width:264,height:174});await mount(page,true);await page.getByRole('combobox',{name:'投递使用方案',exact:true}).selectOption('office');
 expect(await page.locator('.floating-drop').evaluate(el=>el.scrollHeight<=el.clientHeight&&el.scrollWidth<=el.clientWidth)).toBe(true);await page.screenshot({path:'work/entry-points/floating-idle.png'});
 await expect.poll(()=>page.evaluate(()=>{const w=window as any;w.emitEntry('tauri://drag-drop',{paths:['D:\资料\甲.txt','D:\资料\乙.txt'],position:{x:5,y:5}});return w.entryCalls.filter((c:any)=>c.cmd==='dropzone_submit').length;})).toBeGreaterThan(0);await expect(page.getByRole('status')).toContainText('2 项');
 await page.evaluate(()=>{const w=window as any;Object.assign(w.entryState.dropzone_status,{state:'ready',message:'预览已生成，请在主窗口确认'});w.emitEntry('fileflow:dropzone-changed',null);});await expect(page.getByRole('status')).toContainText('预览已生成');await page.screenshot({path:'work/entry-points/floating-ready.png'});
 await page.evaluate(()=>{const w=window as any;w.dropFailure=true;w.emitEntry('tauri://drag-drop',{paths:['D:\资料\甲.txt'],position:{x:5,y:5}});});await expect(page.getByRole('alert')).toContainText('当前方案已停用');await expect(page.getByRole('button',{name:'收起悬浮投递',exact:true})).toBeInViewport();await page.screenshot({path:'work/entry-points/floating-error.png'});
});
test('known floating input automatically previews the selected profile and never executes',async({page})=>{
 await mount(page);await page.evaluate(()=>(window as any).setProposal(true));await expect(page.getByText('文档归档',{exact:true})).toBeVisible();const calls=await page.evaluate(()=>(window as any).entryCalls);expect(calls.filter((c:any)=>c.cmd==='drop_preview')).toHaveLength(1);expect(calls.find((c:any)=>c.cmd==='drop_preview').args.profileId).toBe('office');expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
});
test('unknown floating input still needs read consent and cancellation is reported to the dropzone',async({page})=>{
 await mount(page);await page.evaluate(()=>(window as any).setProposal(false));const dialog=page.getByRole('dialog',{name:'选择整理方案',exact:true});await expect(dialog).toBeVisible();await expect(dialog.getByRole('button',{name:'生成整理预览',exact:true})).toBeDisabled();expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='drop_preview')).toBe(false);await dialog.getByRole('button',{name:'取消',exact:true}).click();expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='dropzone_feedback'&&c.args.state==='cancelled')).toBe(true);
});

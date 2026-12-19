import {test,expect,type Page} from '@playwright/test';
import {settingsFixture,entryFixture} from './settings-fixture';

async function mount(page:Page){
 await page.addInitScript(({settings,entry})=>{
  const state:any=structuredClone(entry),calls:any[]=[];
  let proposal:any=null;
  const callbacks=new Map<number,any>(),listeners=new Map<string,Set<number>>();
  let sequence=0;
  const profiles=[
   {id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60},
   {id:'office',name:'中文办公资料 · 下载与归档方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60},
  ];
  const emit=(event:string,payload:any)=>{for(const id of listeners.get(event)||[])callbacks.get(id)?.({event,id,payload});};
  Object.assign(window,{
   entryCalls:calls,
   entryState:state,
   emitEntry:emit,
   foreignShortcut:false,
   setProposal:(known:boolean)=>{
    proposal={id:'native-ticket',paths:['D:\\资料\\甲.txt'],authorizationRoots:['D:\\资料'],origin:'contextMenu',profileId:'office',requiresAuthorization:!known};
    emit('fileflow:drop-proposal',proposal);
   },
  });
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:(event:string,id:number)=>listeners.get(event)?.delete(id)}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{
   metadata:{currentWindow:{label:'main'},currentWebview:{label:'main'}},
   transformCallback:(fn:any)=>{callbacks.set(++sequence,fn);return sequence;},
   invoke:async(cmd:string,args:any)=>{
    calls.push({cmd,args});
    if(cmd==='plugin:event|listen'){const ids=listeners.get(args.event)||new Set<number>();ids.add(args.handler);listeners.set(args.event,ids);return args.handler;}
    if(cmd==='plugin:event|unlisten')return;
    if(cmd==='settings_get')return structuredClone(settings);
    if(state[cmd])return structuredClone(state[cmd]);
    if(cmd==='sendto_change'){
     if(!args.confirmed)throw Error('需确认');
     if((window as any).foreignShortcut)throw Error('同名快捷方式不属于FileFlow，未覆盖或移除');
     state.sendto_status.installed=args.install;
     return structuredClone(state.sendto_status);
    }
    if(cmd==='sendto_open'||cmd==='desktop_action'||cmd==='retention_hold'||cmd==='retention_release')return;
    if(cmd==='modern_menu_change'){
     if(!args.confirmed||!state.modern_menu_status.packageReady)throw Error('缺少签名身份包');
     state.modern_menu_status.installed=args.install;
     return structuredClone(state.modern_menu_status);
    }
    if(cmd==='root_list')return[{id:'r',name:'资料',path:'D:\\资料',access:'readWrite'}];
    if(cmd==='profiles_list')return structuredClone(profiles);
    if(['rules_list','queue_list','preview_list','authorization_overview','history_list','monitor_status','folder_monitor_list','folder_monitor_attention'].includes(cmd))return[];
    if(cmd==='pending_summary')return{discovered:0,ready:0,expired:0};
    if(cmd==='attention_summary')return{total:0,batches:0,monitors:0,items:[]};
    if(cmd==='desktop_status')return{trayReady:true,windowVisible:true,monitoringPaused:false,quitting:false,error:''};
    if(cmd==='autostart_status')return false;
    if(cmd==='onboarding_status')return{needsSetup:false,showUpgrade:false,revision:1,version:'4.3.0'};
    if(cmd==='scan_latest')return null;
    if(cmd==='drop_pending')return proposal;
    if(cmd==='drop_list')return proposal?[proposal]:[];
    if(cmd==='drop_dismiss'){proposal=null;return;}
    if(cmd==='drop_preview'){
     proposal=null;
     return[{batch:{id:'b',rootId:'r',profileId:args.profileId,profileName:'中文办公资料',createdAt:Date.now()/1000,expiresAt:Date.now()/1000+900,status:'preview',token:'t'},rows:[{id:'op',source:'甲.txt',target:'归档/甲.txt',sourceRootId:'r',targetRootId:'r',targetRootName:'资料',rule:'文档归档',matchedRules:['文档归档'],action:'copy',size:10,state:'ready',reasons:[]}],counts:{ready:1},total:1,offset:0}];
    }
    if(cmd==='app_info')return{version:'4.3.0',buildTimestamp:'1796371200',executable:'FileFlow.exe',dataDirectory:'data',upgradeMode:'手动升级'};
    if(cmd==='shell_status')return{installed:false,needsUpdate:false,command:null};
    throw Error('Unexpected entry command '+cmd);
   },
  }});
 },{settings:settingsFixture,entry:entryFixture});
 await page.goto('/');
 await page.getByRole('button',{name:'设置与授权',exact:true}).click();
 await page.getByRole('button',{name:'设置分组：系统右键与入口',exact:true}).click();
}

test('SendTo and Explorer integration remain clear, bookmark-free, and require confirmed installation',async({page})=>{
 await mount(page);
 await expect(page.getByText('侧边投递书签')).toHaveCount(0);
 await page.getByRole('button',{name:'安装发送到入口',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'安装或更新发送到入口',exact:true});
 await expect(dialog.getByRole('button',{name:'确认变更入口',exact:true})).toBeEnabled();
 await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();
 await expect(dialog).not.toBeVisible();
 await expect(page.getByRole('button',{name:'更新发送到入口',exact:true})).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).entryCalls);
 expect(calls.some((c:any)=>c.cmd==='sendto_change'&&c.args.confirmed===true)).toBe(true);
 expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
 for(const [width,height] of [[1440,1000],[1000,650]] as const){
  await page.setViewportSize({width,height});
  expect(await page.locator('.settings-controller').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
 }
});

test('foreign SendTo link is preserved and unsigned modern menu is never presented as installable',async({page})=>{
 await mount(page);
 await expect(page.getByRole('button',{name:'安装现代菜单',exact:true})).toHaveCount(0);
 await page.evaluate(()=>(window as any).foreignShortcut=true);
 await page.getByRole('button',{name:'安装发送到入口',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'安装或更新发送到入口',exact:true});
 await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();
 await expect(dialog.getByRole('alert')).toContainText('未覆盖或移除');
 await dialog.getByRole('button',{name:'取消',exact:true}).click();
 const calls=await page.evaluate(()=>(window as any).entryCalls);
 expect(calls.some((c:any)=>c.cmd==='modern_menu_change')).toBe(false);
});

test('known external input queues without navigation and uses its own profile after user review',async({page})=>{
 await mount(page);
 await page.evaluate(()=>(window as any).setProposal(true));
 await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();
 await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();
 await page.getByRole('button',{name:'检查投递',exact:true}).click();
 await page.getByRole('dialog',{name:'选择整理方案',exact:true}).getByRole('button',{name:'生成整理预览',exact:true}).click();
 await expect(page.getByText('文档归档',{exact:true}).first()).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).entryCalls);
 expect(calls.filter((c:any)=>c.cmd==='drop_preview')).toHaveLength(1);
 expect(calls.find((c:any)=>c.cmd==='drop_preview').args.profileId).toBe('office');
 expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
});

test('unknown external input still needs read consent and supports defer or dismiss',async({page})=>{
 await mount(page);
 await page.evaluate(()=>(window as any).setProposal(false));
 await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();
 await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();
 await page.getByRole('button',{name:'检查投递',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'选择整理方案',exact:true});
 await expect(dialog).toBeVisible();
 await expect(dialog.getByRole('button',{name:'生成整理预览',exact:true})).toBeEnabled();
 expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='drop_preview')).toBe(false);
 await dialog.getByRole('button',{name:'稍后处理',exact:true}).click();
 expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='drop_dismiss')).toBe(false);
 await page.getByRole('button',{name:'检查投递',exact:true}).click();
 await expect(dialog).toBeVisible();
 await dialog.getByRole('button',{name:'放弃投递',exact:true}).click();
 expect((await page.evaluate(()=>(window as any).entryCalls)).some((c:any)=>c.cmd==='drop_dismiss'&&c.args.id==='native-ticket')).toBe(true);
});

test('upgrade review updates only outdated installed entries after explicit confirmation',async({page})=>{
 await mount(page);
 await page.evaluate(()=>{
  const api=(window as any).__TAURI_INTERNALS__,old=api.invoke;
  let shellOld=true,sendOld=true;
  (window as any).upgraded=[];
  api.invoke=async(cmd:string,args:any)=>{
   if(cmd==='shell_status')return{installed:true,needsUpdate:shellOld,command:'old'};
   if(cmd==='sendto_status')return{installed:true,needsUpdate:sendOld,conflict:false,directory:'SendTo'};
   if(cmd==='shell_install'){(window as any).upgraded.push({cmd,args});shellOld=false;return{installed:true,needsUpdate:false};}
   if(cmd==='sendto_change'){(window as any).upgraded.push({cmd,args});sendOld=false;return{installed:true,needsUpdate:false,conflict:false,directory:'SendTo'};}
   return old(cmd,args);
  };
 });
 await page.locator('aside').getByRole('button',{name:/^资料/}).click();
 await page.getByRole('button',{name:'设置与授权',exact:true}).click();
 await page.getByRole('button',{name:'更新已安装入口…',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'安装或更新已安装入口',exact:true});
 await expect(dialog).toContainText('更新 2 项');
 await expect(dialog.getByRole('button',{name:'确认变更入口',exact:true})).toBeEnabled();
 await dialog.getByRole('button',{name:'确认变更入口',exact:true}).click();
 await expect(page.getByRole('button',{name:'更新已安装入口…',exact:true})).toHaveCount(0);
 expect((await page.evaluate(()=>(window as any).upgraded)).map((c:any)=>c.cmd)).toEqual(['shell_install','sendto_change']);
});

test('4-tab Help & About exposes quickstart sandbox, searchable FAQ, copyable variables, and clean about tab',async({page})=>{
 await mount(page);
 await page.getByRole('button',{name:'设置分组：帮助与关于',exact:true}).click();
 await expect(page.getByRole('tab',{name:'快速上手'})).toHaveAttribute('aria-selected','true');
 await expect(page.getByRole('button',{name:'创建安全演练目录（推荐）'})).toBeVisible();
 await page.getByRole('tab',{name:'常见问题'}).click();
 await page.getByPlaceholder(/搜索问题关键词/).fill('只读');
 await expect(page.getByText('为什么预览里提示“当前为默认安全只读模式”或“受限”？')).toBeVisible();
 await page.getByRole('tab',{name:'快捷键与变量'}).click();
 await expect(page.getByText('{exif_year} / {exif_month}')).toBeVisible();
 await page.getByRole('tab',{name:'关于与诊断'}).click();
 await expect(page.getByRole('button',{name:'检查更新',exact:true})).toBeVisible();
});

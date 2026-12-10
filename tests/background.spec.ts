import {test,expect} from '@playwright/test';
import {settingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{
 await page.addInitScript(initial=>{
  let config=structuredClone(initial),paused=false,hidden=false,exited=false;const calls:any[]=[],callbacks=new Map<number,any>(),listeners=new Map<string,Set<number>>();let sequence=0;
  const emit=(event:string,payload:any)=>{for(const id of listeners.get(event)||[])callbacks.get(id)?.({event,id,payload});};
  Object.assign(window,{requestDesktop:(exit:boolean)=>emit('fileflow:desktop-request',exit?'exit':'close'),desktopResult:()=>({hidden,exited,paused,calls})});
  Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:(event:string,id:number)=>listeners.get(event)?.delete(id)}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:(fn:any)=>{callbacks.set(++sequence,fn);return sequence;},invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});if(cmd==='plugin:event|listen'){const ids=listeners.get(args.event)||new Set<number>();ids.add(args.handler);listeners.set(args.event,ids);return args.handler;}if(cmd==='plugin:event|unlisten')return;
   if(cmd==='settings_get')return structuredClone(config);if(cmd==='settings_set'){config={...config,revision:config.revision+1,values:structuredClone(args.values)};return structuredClone(config);}
   if(cmd==='folder_monitor_list'||cmd==='folder_monitor_latest_runs'||cmd==='folder_monitor_attention')return[];
   if(cmd==='root_list'||cmd==='rules_list'||cmd==='queue_list'||cmd==='preview_list'||cmd==='authorization_overview')return[];
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='app_info')return{version:'1.9.0',buildTimestamp:'1796371200',executable:'FileFlow.exe',dataDirectory:'data',upgradeMode:'手动升级'};
   if(cmd==='shell_status')return{installed:false,needsUpdate:false,command:null};
   if(cmd==='desktop_status')return{trayReady:true,monitoringPaused:paused,quitting:false,running:2,paused:1,stopped:1,legacy:1,pending:4,error:''};
   if(cmd==='desktop_action'){paused=args.action==='pause';return;}
   if(cmd==='desktop_close'){if(!args.exit&&config.values.closeBehavior==='tray'){hidden=true;return'hidden';}if(!args.confirmed)return'confirmExit';exited=true;return'quitting';}
   throw Error('Unexpected background command '+cmd);
  }}});
 },settingsFixture);await page.goto('/');await page.getByRole('button',{name:'设置与授权',exact:true}).click();
});
test('closing with drafts allows staying and then saves before hiding in tray',async({page})=>{
 await page.getByRole('button',{name:'设置分组：常规与默认',exact:true}).click();
 const more=page.locator('.settings-flat-details');if(!await more.evaluate(el=>(el as HTMLDetailsElement).open))await more.locator(':scope>summary').click();
 await page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true}).fill('20');
 await page.evaluate(()=>(window as any).requestDesktop(false));const draft=page.getByRole('dialog',{name:'全局设置尚未保存',exact:true});await expect(draft).toBeVisible();await draft.getByRole('button',{name:'留在设置',exact:true}).click();expect((await page.evaluate(()=>(window as any).desktopResult())).hidden).toBe(false);
 await page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true}).fill('25');
 await page.evaluate(()=>(window as any).requestDesktop(false));await draft.getByRole('button',{name:'保存并关闭',exact:true}).click();await expect(draft).not.toBeVisible();expect((await page.evaluate(()=>(window as any).desktopResult())).hidden).toBe(true);expect((await page.evaluate(()=>(window as any).desktopResult())).exited).toBe(false);
});
test('exit from tray preserves settings draft and requires explicit final confirmation',async({page})=>{
 await page.getByRole('button',{name:'设置分组：常规与默认',exact:true}).click();
 const more=page.locator('.settings-flat-details');if(!await more.evaluate(el=>(el as HTMLDetailsElement).open))await more.locator(':scope>summary').click();
 await page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true}).fill('20');await page.evaluate(()=>(window as any).requestDesktop(true));
 await page.getByRole('dialog',{name:'全局设置尚未保存',exact:true}).getByRole('button',{name:'放弃并关闭',exact:true}).click();const exit=page.getByRole('dialog',{name:'确认退出 FileFlow',exact:true});await expect(exit).toBeVisible();await exit.getByRole('button',{name:'继续运行',exact:true}).click();expect((await page.evaluate(()=>(window as any).desktopResult())).exited).toBe(false);
 await page.evaluate(()=>(window as any).requestDesktop(true));await exit.getByRole('button',{name:'确认退出',exact:true}).click();await expect(page.getByRole('dialog',{name:'正在安全退出',exact:true})).toBeVisible();expect((await page.evaluate(()=>(window as any).desktopResult())).exited).toBe(true);
});
test('live global pause stays in monitoring while defaults link opens the owning preference',async({page})=>{
 await page.getByRole('button',{name:'文件夹监控 稳定检测与自动整理',exact:true}).click();
 await page.getByRole('button',{name:'暂停全部监控',exact:true}).click();await expect(page.getByRole('button',{name:'恢复全部监控',exact:true})).toBeVisible();
 await page.locator('.folder-monitor-page .panel-more-menu>summary').click();await page.getByRole('button',{name:'新监控默认值',exact:true}).click();await expect(page.getByRole('spinbutton',{name:'新监控默认稳定时间（秒）',exact:true})).toBeVisible();
 await page.getByRole('spinbutton',{name:'新监控默认稳定时间（秒）',exact:true}).fill('90');await expect(page.locator('.settings-savebar')).toBeVisible();
 await expect(page.getByRole('button',{name:'恢复全部监控',exact:true})).toHaveCount(0);
 await page.getByRole('button',{name:'放弃修改',exact:true}).click();expect((await page.evaluate(()=>(window as any).desktopResult())).paused).toBe(true);
 await page.getByRole('button',{name:'文件夹监控 稳定检测与自动整理',exact:true}).click();await page.getByRole('button',{name:'恢复全部监控',exact:true}).click();
 for(const [name,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){await page.setViewportSize({width,height});expect(await page.locator('section.folder-monitor-page').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);await expect(page.getByRole('button',{name:'暂停全部监控',exact:true})).toBeInViewport();await page.screenshot({path:`work/background/${name}.png`,fullPage:true});}
 const calls=(await page.evaluate(()=>(window as any).desktopResult())).calls;expect(calls.some((c:any)=>['folder_monitor_save','rule_save','root_permissions','plan_execute'].includes(c.cmd))).toBe(false);
});

import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{
 await installSettingsFixture(page);
 await page.addInitScript(()=>{
  const w=window as any,callbacks=new Map<number,Function>(),events=new Map<string,number[]>();let next=1;
  Object.assign(w,{navigationReply:{total:3,urgent:1,monitorAttention:1},navigationFail:false,navigationDelayed:false,navigationCalls:[],navigationEmit:()=>{for(const id of events.get('fileflow:queue-updated')||[])callbacks.get(id)?.({event:'fileflow:queue-updated',payload:null});}});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:()=>{}}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:(fn:Function)=>{const id=next++;callbacks.set(id,fn);return id;},unregisterCallback:(id:number)=>callbacks.delete(id),invoke:async(cmd:string,args:any)=>{
   w.navigationCalls.push(cmd);
   if(cmd==='plugin:event|listen'){events.set(args.event,[...(events.get(args.event)||[]),args.handler]);return args.handler;}
   if(cmd==='plugin:event|unlisten')return;
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone(w.fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone(w.fileflowSettingsFixture);
   if(cmd==='app_info')return{version:'9.8.7'};
   if(cmd==='attention_summary'){if(w.navigationFail)throw Error('统计暂不可用');if(w.navigationDelayed)await new Promise(resolve=>setTimeout(resolve,100));return structuredClone(w.navigationReply);}
   if(['root_list','rules_list','preview_list','folder_monitor_list','folder_monitor_latest_runs'].includes(cmd))return[];
   if(cmd==='queue_list')return{items:[],total:5000};
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='exception_list')return{items:[],total:0};if(cmd==='drop_pending')return null;
   throw Error('Unexpected sidebar command '+cmd);
  }}});
 });await page.goto('/');
});
test('navigation retains order with folder rail, divider and bounded badges at compact heights',async({page})=>{
 const sidebar=page.locator('.app-sidebar'),nav=sidebar.getByRole('navigation',{name:'全局功能'});
 await expect(nav.getByRole('button')).toHaveText(['待处理队列999+','文件夹监控','历史与恢复','3']);
 await expect(sidebar.locator('.lh-side-divider')).toHaveCount(1);await expect(sidebar.getByLabel('版本 9.8.7')).toHaveText('9.8');
 await expect(page.locator('footer')).toContainText('V9.8.7');await expect(page.getByTestId('exception-count')).toHaveClass(/is-red/);
 for(const [width,height] of [[1440,1000],[1000,650]]){
  await page.setViewportSize({width,height});for(const button of await nav.getByRole('button').all())await expect(button).toBeInViewport();
  await expect(sidebar.getByRole('button',{name:'设置与授权',exact:true})).toBeInViewport();
  expect(await sidebar.evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);await page.screenshot({path:`work/sidebar/navigation-${width}.png`});
 }
});
test('counts clear after resolution, amber differs from failure and monitor attention is independent',async({page})=>{
 await expect(page.getByTestId('exception-count')).toHaveText('3');
 await page.evaluate(()=>{const w=window as any;w.navigationReply={total:2,urgent:0,monitorAttention:0};w.navigationEmit();});
 await expect(page.getByTestId('exception-count')).toHaveText('2');await expect(page.getByTestId('exception-count')).toHaveClass(/is-amber/);await expect(page.getByTestId('monitor-attention')).toHaveCount(0);
 await page.evaluate(()=>{const w=window as any;w.navigationReply={total:0,urgent:0,monitorAttention:0};w.navigationEmit();});await expect(page.getByTestId('exception-count')).toHaveCount(0);
 const history=page.locator('aside').getByRole('button',{name:/^历史与恢复/});await history.click();await expect(history).toHaveAttribute('aria-current','page');
 expect(await page.evaluate(()=>(window as any).navigationCalls.some((cmd:string)=>/plan_execute|batch_undo|root_permissions/.test(cmd)))).toBe(false);
});
test('status errors preserve last known counts with an explicit description and recover on the next update',async({page})=>{
 await expect(page.getByTestId('exception-count')).toHaveText('3');
 await page.evaluate(()=>{const w=window as any;w.navigationFail=true;w.navigationEmit();});
 const history=page.locator('aside').getByRole('button',{name:/^历史与恢复/});await expect(history).toHaveAttribute('title',/上次结果/);await expect(page.getByTestId('exception-count')).toHaveText('3');
 await page.evaluate(()=>{const w=window as any;w.navigationFail=false;w.navigationReply={total:1,urgent:0,monitorAttention:0};w.navigationEmit();});await expect(page.getByTestId('exception-count')).toHaveText('1');await expect(history).not.toHaveAttribute('title',/上次结果/);
});

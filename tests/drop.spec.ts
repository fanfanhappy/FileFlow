import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('native drop proposal needs explicit read permission and opens a scoped read-only preview',async({page})=>{
 await page.addInitScript(()=>{
  const callbacks=new Map<number,(event:any)=>void>(),listeners=new Map<string,Set<number>>();let sequence=0,accepted=0,queued=false;
  Object.assign(window,{acceptedDrops:()=>accepted,emitNativeDrop:()=>{const ids=listeners.get('fileflow:drop-proposal');if(!ids?.size)return false;for(const id of ids)callbacks.get(id)?.({event:'fileflow:drop-proposal',id,payload:{id:'opaque-native-ticket',paths:['D:\\Temporary\\only.pdf'],authorizationRoots:['D:\\Temporary']}});return true;}});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:(event:string,id:number)=>listeners.get(event)?.delete(id)}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:(callback:any)=>{callbacks.set(++sequence,callback);return sequence;},invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='preview_blocked_write_roots')return [];if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='plugin:event|listen'){const set=listeners.get(args.event)||new Set<number>();set.add(args.handler);listeners.set(args.event,set);return args.handler;}
   if(cmd==='plugin:event|unlisten')return;
   if(cmd==='preview_list')return[];if(cmd==='scan_latest')return null;if(cmd==='duplicates_latest')return null;
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='root_list')return queued?[{id:'root',name:'Temporary',path:'D:\\Temporary',access:'readOnly'}]:[];
   if(cmd==='rules_list'||cmd==='monitor_status')return[];
   if(cmd==='queue_list')return queued?[{id:'task',rootId:'root',rootName:'Temporary',profileId:'default',profileName:'默认方案',createdAt:1796260000,state:'pending'}]:[];
   if(cmd==='drop_preview'){if(args.id!=='opaque-native-ticket'||!args.confirmed)throw Error('invalid permission');accepted++;queued=true;return[{batch:{id:'preview',rootId:'root',profileId:'default',profileName:'默认方案',createdAt:1796260000,expiresAt:9999999999,status:'preview',token:'opaque'},rows:[{id:'op',source:'only.pdf',target:'归档/only.pdf',sourceRootId:'root',targetRootId:'root',targetRootName:'Temporary',rule:'PDF',matchedRules:['PDF'],action:'move',size:100,state:'blocked',reasons:['来源只读']}],counts:{blocked:1},total:1,offset:0}];}
   if(cmd==='drop_dismiss')return;
   throw Error('unexpected command '+cmd);
  }}});
 });
 await page.goto('/');await expect.poll(()=>page.evaluate(()=>(window as any).emitNativeDrop())).toBe(true);
 await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();await page.getByRole('button',{name:'检查投递',exact:true}).click();
 const modal=page.getByRole('dialog',{name:'选择整理方案',exact:true});
 await expect(modal).toContainText('D:\\Temporary');
 await expect(modal.getByRole('button',{name:'生成整理预览'})).toBeDisabled();await modal.getByRole('combobox',{name:'使用整理规则'}).selectOption('default');await expect(modal.getByRole('button',{name:'生成整理预览'})).toBeEnabled();
 expect(await page.evaluate(()=>(window as any).acceptedDrops())).toBe(0);
 await modal.getByRole('button',{name:'生成整理预览'}).click();
 await expect(modal).toHaveCount(0);await expect(page.getByRole('button',{name:'执行所选 0 项',exact:true})).toBeDisabled();await expect(page.getByText('only.pdf',{exact:true})).toBeVisible();
 expect(await page.evaluate(()=>(window as any).acceptedDrops())).toBe(1);
 await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();await expect(page.getByRole('button',{name:/待检查执行/})).toBeVisible();
});

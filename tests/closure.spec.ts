import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('pending preview can be resumed after page reload and explicitly regenerated when expired',async({page})=>{
 await page.addInitScript(()=>{
  const preview={batch:{id:'persisted',rootId:'r',profileId:'default',profileName:'默认方案',createdAt:1796260000,expiresAt:0,status:'preview',token:'token'},rows:[],counts:{ready:2},total:0,offset:0};
  Object.assign(window,{resumes:[]});Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='preview_blocked_write_roots')return [];if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return[{id:'r',path:'D:\\test',name:'test'}];if(cmd==='rules_list'||cmd==='queue_list'||cmd==='monitor_status')return[];
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];if(cmd==='scan_latest')return null;
   if(cmd==='preview_list')return[{batch:preview.batch,counts:preview.counts}];
   if(cmd==='preview_resume')throw Error('预览已过期或规则已变化；请点击重新生成');
   if(cmd==='preview_regenerate'){(window as any).resumes.push(args.id);return{...preview,batch:{...preview.batch,id:'renewed'}};}
   throw Error(cmd);
  }}});
 });
 await page.goto('/');await page.reload();await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();
 await page.getByRole('button',{name:/^需重新检查/}).click();await expect(page.getByText('已过期，需重新生成',{exact:true})).toBeVisible();
 await expect(page.getByRole('button',{name:'继续检查',exact:true})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).resumes)).toEqual([]);
 await page.getByRole('button',{name:'重新生成',exact:true}).click();await expect(page.locator('.lh-organizer-page')).toBeVisible();
 expect(await page.evaluate(()=>(window as any).resumes)).toEqual(['persisted']);
});
test('duplicate copies leave an original and only create a preview',async({page})=>{
 await page.addInitScript(()=>{
  const result={id:'dup',rootId:'r',createdAt:1796260000,cancelled:false,groups:[{hash:'abc',size:4,files:[{path:'original.pdf'},{path:'copy.pdf'}]}],total:1,offset:0,reclaimableBytes:4,warnings:[],filesHashed:2,bytesHashed:8};
  Object.assign(window,{duplicatePreviews:[],fileExecutions:0});Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return[{id:'r',path:'D:\\test',name:'test'}];if(cmd==='rules_list'||cmd==='queue_list'||cmd==='preview_list')return[];
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];if(cmd==='scan_latest'||cmd==='duplicates_latest')return null;
   if(cmd==='duplicates_start')return result;
   if(cmd==='duplicates_preview'){(window as any).duplicatePreviews.push(args);return{batch:{id:'isolation',rootId:'r',profileId:'default',profileName:'默认方案'},rows:[],counts:{blocked:1},total:0,offset:0};}
   if(cmd==='plan_execute'){(window as any).fileExecutions++;throw Error('unexpected execution');}
   throw Error(cmd);
  }}});
 });
 await page.goto('/');await page.locator('aside').getByRole('button',{name:/^test/}).click();
 await page.getByRole('tab',{name:'查重'}).click();await page.getByRole('button',{name:'开始检测',exact:true}).click();
 await expect(page.getByText('2 份相同内容',{exact:true})).toBeVisible();
 await page.getByRole('button',{name:'选择本页副本',exact:true}).click();
 await expect(page.getByRole('checkbox',{name:'隔离 copy.pdf',exact:true})).toBeChecked();
 await expect(page.getByRole('checkbox',{name:'隔离 original.pdf',exact:true})).not.toBeChecked();
 await expect(page.getByRole('checkbox',{name:'隔离 original.pdf',exact:true})).toBeDisabled();
 await page.screenshot({path:'work/duplicates-working.png',fullPage:true});
 await page.getByRole('button',{name:'生成隔离预览（1）',exact:true}).click();
 expect((await page.evaluate(()=>(window as any).duplicatePreviews))[0].selected).toEqual(['copy.pdf']);
 expect(await page.evaluate(()=>(window as any).fileExecutions)).toBe(0);
 await expect(page.getByRole('button',{name:'执行所选 0 项',exact:true})).toBeDisabled();
});

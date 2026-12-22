import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';

test.beforeEach(async({page})=>{
 await installSettingsFixture(page);await page.addInitScript(()=>{
  const calls:any[]=[];let failDuplicate=false;let expired=Array.from({length:61},(_,i)=>({batch:{id:'p'+i,rootId:'r',profileId:'default',profileName:'办公规则',createdAt:Date.now()/1000-2000,expiresAt:Date.now()/1000-100,status:'preview'},counts:{ready:1}}));
  const report={id:'dup',rootId:'r',createdAt:Date.now()/1000,cancelled:false,total:1,offset:0,reclaimableBytes:4,warnings:[],filesHashed:2,bytesHashed:8,groups:[{hash:'same',size:4,files:[{path:'原件.pdf',modified:1},{path:'副本.pdf',modified:2}]}]};
  Object.assign(window,{recoveryCalls:calls,failDuplicateRefresh:(v:boolean)=>{failDuplicate=v;}});
  Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return[{id:'r',name:'工作资料',path:'D:\\工作资料',access:'readWrite'}];
   if(cmd==='profiles_list')return[{id:'default',name:'办公规则',rootIds:['r'],enabled:true,monitorEnabled:false,intervalSeconds:60}];
   if(['rules_list','folder_monitor_list','folder_monitor_latest_runs','folder_monitor_attention','drop_list','monitor_status'].includes(cmd))return[];
   if(cmd==='queue_list')return{items:[],total:0};if(cmd==='pending_summary')return{discovered:0,ready:0,expired:expired.length};
   if(cmd==='preview_list'){const rows=args?.query?.status==='expired'?expired:[];return{items:structuredClone(rows.slice(args?.query?.offset||0,(args?.query?.offset||0)+50)),total:rows.length};}
   if(cmd==='preview_discard'){expired=expired.filter(p=>p.batch.id!==args.id);return;}
   if(cmd==='scan_latest')return null;if(cmd==='desktop_status')return{trayReady:true,monitoringPaused:false};
   if(cmd==='duplicates_latest')return structuredClone(report);
   if(cmd==='duplicates_start'){if(failDuplicate)throw Error('模拟目录读取失败');return structuredClone({...report,id:'fresh',createdAt:Date.now()/1000});}
   if(cmd==='duplicates_page')return structuredClone({...report,id:args.id,offset:args.offset});
   if(cmd==='duplicates_progress')return{filesHashed:1,candidates:2,bytesHashed:4};
   if(['retention_hold','retention_release'].includes(cmd))return;
   if((window as any).fileflowEntryFixture[cmd])return structuredClone((window as any).fileflowEntryFixture[cmd]);
   throw Error('Unexpected recovery fixture command '+cmd);
  }}});
 });await page.goto('/');
});

test('discarding the last expired page returns to a valid page without suggesting the whole queue is empty',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();await page.getByRole('button',{name:/^需重新检查/}).click();
 await expect(page.locator('.pending-table tbody tr')).toHaveCount(50);await page.getByRole('button',{name:'下一页',exact:true}).click();await expect(page.locator('.pending-table tbody tr')).toHaveCount(11);
 await page.getByRole('button',{name:'清空本页已过期',exact:true}).click();await expect(page.locator('.pending-table tbody tr')).toHaveCount(50);await expect(page.getByRole('button',{name:'下一页',exact:true})).toHaveCount(0);expect((await page.evaluate(()=>(window as any).recoveryCalls.filter((c:any)=>c.cmd==='preview_list').at(-1))).args.query.offset).toBe(0);
 expect(await page.evaluate(()=>(window as any).recoveryCalls.some((c:any)=>['plan_execute','batch_undo'].includes(c.cmd)))).toBe(false);
});

test('duplicate refresh failure preserves the last report and filters but blocks isolation until successful refresh',async({page})=>{
 await page.locator('aside').getByRole('button',{name:/^工作资料/}).click();await page.getByRole('tab',{name:'查重',exact:true}).click();await expect(page.getByText('2 份相同内容',{exact:true})).toBeVisible();
 await page.getByRole('combobox',{name:'按文件类型筛选',exact:true}).selectOption('文档');await page.evaluate(()=>(window as any).failDuplicateRefresh(true));
 await page.getByRole('button',{name:'开始检测',exact:true}).click();await expect(page.getByRole('alert')).toContainText('已保留上次结果');await expect(page.getByText('2 份相同内容',{exact:true})).toBeVisible();
 await expect(page.getByRole('combobox',{name:'按文件类型筛选',exact:true})).toHaveValue('文档');await expect(page.getByRole('button',{name:'选择本页副本',exact:true})).toBeDisabled();
 await page.evaluate(()=>(window as any).failDuplicateRefresh(false));await page.getByRole('button',{name:'开始检测',exact:true}).click();await expect(page.getByRole('button',{name:'选择本页副本',exact:true})).toBeEnabled();await expect(page.getByRole('combobox',{name:'按文件类型筛选',exact:true})).toHaveValue('文档');
 expect(await page.evaluate(()=>(window as any).recoveryCalls.some((c:any)=>c.cmd==='duplicates_preview'))).toBe(false);
});

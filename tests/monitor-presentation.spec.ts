import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test.use({timezoneId:'Asia/Hong_Kong'});
test.beforeEach(async({page})=>{
 await page.addInitScript(()=>{
  const roots=[
   {id:'downloads',name:'下载目录',path:'\\\\?\\D:\\AI_Work\\FileFlow_Test\\下载资料与待整理文件\\输入',access:'readWrite'},
   {id:'office',name:'办公文件',path:'D:\\工作资料\\项目文件',access:'readWrite'},
   {id:'photos',name:'照片归档',path:'\\\\?\\UNC\\家庭存储\\共享照片\\2026',access:'readOnly'}
  ];
  const profiles=[{id:'default',name:'下载目录分类',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60},{id:'work',name:'办公文件归档',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
  const monitors=[
   {id:'m1',rootId:'downloads',profileId:'default',state:'running',intervalSeconds:30,stableSeconds:15,recursive:true,excluded:['临时下载','备份'],automatic:false},
   {id:'m2',rootId:'office',profileId:'work',state:'paused',intervalSeconds:60,stableSeconds:30,recursive:false,excluded:[],automatic:true},
   {id:'m3',rootId:'photos',profileId:'default',state:'stopped',intervalSeconds:120,stableSeconds:60,recursive:true,excluded:['原始文件'],automatic:false}
  ];
  const now=Math.floor(Date.parse('2026-12-04T10:17:45+08:00')/1000);
  const runs=[
   {id:'observe',monitorId:'m1',createdAt:now,status:'observing',message:'未发现新的稳定文件，继续观察。',stableFiles:0,batchId:null},
   {id:'pending',monitorId:'m1',createdAt:now-6,status:'preview',message:'发现3个稳定文件，已生成待确认预览。',stableFiles:3,batchId:'preview-batch'},
   {id:'error',monitorId:'m2',createdAt:now-12,status:'error',message:'自动整理授权已失效，请重新检查方案并确认授权。',stableFiles:2,batchId:null},
   {id:'done',monitorId:'m2',createdAt:now-18,status:'completed',message:'成功整理4个文件，操作已记录。',stableFiles:4,batchId:'completed-batch'},
   {id:'review',monitorId:'m3',createdAt:now-24,status:'review',message:'目标目录中存在同名文件，请检查冲突后再处理。',stableFiles:1,batchId:'review-batch'},
   {id:'idle',monitorId:'m1',createdAt:now-30,status:'unmatched',message:'文件未命中当前方案，无需处理。',stableFiles:0,batchId:null}
  ].map(run=>{const m=monitors.find(m=>m.id===run.monitorId)!;const root=roots.find(r=>r.id===m.rootId)!;return{...run,rootName:root.name,rootPath:root.path,profileName:profiles.find(p=>p.id===m.profileId)!.name};});
  const archivedRun={...runs[0],id:'old-log',monitorId:'removed',rootName:'旧下载目录',rootPath:'D:\\历史下载',status:'completed',message:'旧监控已处理完成',stableFiles:1,batchId:'old-batch'};
  Object.assign(window,{presentationCalls:[],delayMonitor:false});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   (window as any).presentationCalls.push({cmd,args});
   if(['rules_list','queue_list','preview_list'].includes(cmd))return[];
   if(cmd==='root_list')return roots;if(cmd==='profiles_list')return profiles;
   if(cmd==='scan_latest')return null;if(cmd==='folder_monitor_list')return monitors;if(cmd==='folder_monitor_latest_runs')return monitors.map(m=>runs.find(r=>r.monitorId===m.id)).filter(Boolean);
   if(cmd==='folder_monitor_archives')return[archivedRun];
   if(cmd==='history_list')return[];
   if(cmd==='folder_monitor_runs'){if(args?.monitorId==='m1'&&(window as any).delayMonitor)await new Promise<void>(resolve=>{(window as any).releaseMonitorRecords=resolve;});return [...runs,archivedRun].filter(r=>!args?.monitorId||r.monitorId===args.monitorId);}
   if(cmd==='preview_resume')return{batch:{id:args.id,rootId:'downloads',profileId:'default',profileName:profiles[0].name,status:'preview',token:'test',expiresAt:9999999999},rows:[],counts:{ready:0},total:0,offset:0};
   throw Error(cmd);
  }}});
 });
 await page.goto('/');await page.locator('aside').getByRole('button',{name:/^下载目录/}).click();
 await page.locator('aside').getByRole('button',{name:/^文件夹监控/}).click();
 await expect(page.locator('.monitor-card')).toHaveCount(3);
});

test('directory records are opened from their card and only preview the selected directory',async({page})=>{
 await expect(page.getByRole('table')).toHaveCount(0);
 await page.getByRole('button',{name:'查看下载目录的运行记录',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'目录运行记录',exact:true});
 const table=dialog.getByRole('table'),filter=dialog.getByRole('combobox',{name:'筛选运行记录'});
 await expect(table.locator('tbody tr')).toHaveCount(3);
 await expect(dialog).not.toContainText('自动整理授权已失效');
 await filter.selectOption('attention');await expect(table.locator('tbody tr')).toHaveCount(0);
 await filter.selectOption('pending');await expect(table.locator('tbody tr')).toHaveCount(1);
 await filter.selectOption('all');await expect(table.locator('tbody tr')).toHaveCount(3);
 await filter.selectOption('pending');await table.getByRole('button',{name:'检查预览',exact:true}).click();
 await expect(dialog).not.toBeVisible();await expect(page.locator('.lh-organizer-page')).toBeVisible();await expect(page.locator('.lh-workspace-bar')).toContainText('下载目录');
 await page.getByRole('button',{name:'返回监控记录 · 下载目录',exact:true}).click();await expect(dialog).toBeVisible();await expect(filter).toHaveValue('pending');
 const calls=await page.evaluate(()=>(window as any).presentationCalls);
 expect(calls.filter((c:any)=>c.cmd==='preview_resume').map((c:any)=>c.args.id)).toEqual(['preview-batch']);
 expect(calls.filter((c:any)=>c.cmd==='folder_monitor_runs').every((c:any)=>c.args.monitorId==='m1')).toBe(true);
 expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
});

test('multiple monitor states and long paths fit wide and compact desktop layouts',async({page})=>{
 const cards=page.locator('.monitor-cards');
 await expect(cards.getByText('监控中',{exact:true})).toBeVisible();
 await expect(cards.getByText('已暂停',{exact:true})).toBeVisible();
 await expect(cards.getByText('已停止',{exact:true})).toBeVisible();
 await expect(cards.locator('.monitor-path').first()).toHaveText('D:\\AI_Work\\FileFlow_Test\\下载资料与待整理文件\\输入');
 await expect(cards.locator('.monitor-path').nth(2)).toHaveText('\\\\家庭存储\\共享照片\\2026');
 await page.setViewportSize({width:1440,height:1000});
 const cardBounds=await cards.locator('.monitor-card').evaluateAll(elements=>elements.map(el=>{const r=el.getBoundingClientRect();return {top:Math.round(r.top),width:Math.round(r.width)};}));
 expect(new Set(cardBounds.map(b=>b.top)).size).toBe(3);
 expect(new Set(cardBounds.map(b=>b.width)).size).toBe(1);
 await page.screenshot({path:'work/monitor-layout-wide.png',fullPage:true});
 await page.setViewportSize({width:1000,height:650});
 await expect.poll(()=>page.locator('.monitor-workspace').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
 await expect(page.getByRole('table')).toHaveCount(0);
 await page.screenshot({path:'work/monitor-layout-compact.png',fullPage:true});
 await page.getByRole('button',{name:'查看下载目录的运行记录',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'目录运行记录',exact:true});
 await expect(dialog.getByRole('table').locator('tbody tr')).toHaveCount(3);
 const tableWrap=dialog.locator('.monitor-record-table-wrap');
 expect(await tableWrap.evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
 for(const button of await dialog.getByRole('button').all()){
  const bounds=await button.boundingBox();if(bounds)expect(bounds.x+bounds.width).toBeLessThanOrEqual(1000);
 }
 await page.screenshot({path:'work/monitor-records-compact.png',fullPage:true});
});


test('switching cards resets filters and footer settings do not open records',async({page})=>{
 const dialog=page.getByRole('dialog',{name:'目录运行记录',exact:true});
 await page.getByRole('button',{name:'查看下载目录的运行记录',exact:true}).click();
 await dialog.getByRole('combobox',{name:'筛选运行记录'}).selectOption('pending');
 await dialog.getByRole('button',{name:'关闭',exact:true}).click();
 await page.getByRole('button',{name:'查看办公文件的运行记录',exact:true}).click();
 await expect(dialog.getByRole('combobox',{name:'筛选运行记录'})).toHaveValue('all');
 await expect(dialog.getByRole('table').locator('tbody tr')).toHaveCount(2);
 await expect(dialog).toContainText('自动整理授权已失效');await expect(dialog).not.toContainText('发现3个稳定文件');
 await dialog.getByRole('button',{name:'历史记录',exact:true}).click();
 await expect(dialog).not.toBeVisible();await expect(page.locator('.history-page:visible')).toBeVisible();await expect(page.getByRole('tab',{name:'全部历史',exact:true})).toHaveAttribute('aria-selected','true');
 await page.getByRole('button',{name:'返回监控运行记录',exact:true}).click();await expect(dialog).toBeVisible();await dialog.getByRole('button',{name:'关闭',exact:true}).click();
 await page.locator('[data-monitor-id="m2"]').getByRole('button',{name:'设置',exact:true}).click();
 await expect(page.getByRole('dialog',{name:'设置文件夹监控',exact:true})).toBeVisible();
 await expect(dialog).not.toBeVisible();
});

test('late responses from a closed directory cannot replace another directory records',async({page})=>{
 await page.evaluate(()=>{(window as any).delayMonitor=true;});
 await page.getByRole('button',{name:'查看下载目录的运行记录',exact:true}).click();
 await expect.poll(()=>page.evaluate(()=>typeof (window as any).releaseMonitorRecords)).toBe('function');
 const dialog=page.getByRole('dialog',{name:'目录运行记录',exact:true});
 await dialog.getByRole('button',{name:'关闭',exact:true}).click();
 await page.getByRole('button',{name:'查看办公文件的运行记录',exact:true}).click();
 await expect(dialog.getByRole('table').locator('tbody tr')).toHaveCount(2);
 await page.evaluate(()=>(window as any).releaseMonitorRecords());
 await expect(dialog).toContainText('自动整理授权已失效');await expect(dialog).not.toContainText('发现3个稳定文件');
});

test('removed monitor records remain accessible without restarting that monitor',async({page})=>{
 await page.locator('.folder-monitor-page .panel-more-menu>summary').click();await page.getByRole('button',{name:'已移除监控',exact:true}).click();
 const archive=page.getByRole('dialog',{name:'已移除的监控',exact:true});
 await archive.locator('.monitor-archive-list button').click();
 const dialog=page.getByRole('dialog',{name:'目录运行记录',exact:true});
 await expect(archive).not.toBeVisible();await expect(dialog).toContainText('旧下载目录');await expect(dialog).toContainText('已移除');await expect(dialog).toContainText('最后方案');
 await expect(dialog.getByRole('table').locator('tbody tr')).toHaveCount(1);
 await expect(dialog).toContainText('旧监控已处理完成');
 await dialog.getByRole('button',{name:'返回已移除监控',exact:true}).click();await expect(archive).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).presentationCalls);
 expect(calls.some((c:any)=>['plan_execute','folder_monitor_control','folder_monitor_save'].includes(c.cmd))).toBe(false);
});

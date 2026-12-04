import {test,expect} from '@playwright/test';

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
  Object.assign(window,{presentationCalls:[]});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   (window as any).presentationCalls.push({cmd,args});
   if(['rules_list','queue_list','preview_list'].includes(cmd))return[];
   if(cmd==='root_list')return roots;if(cmd==='profiles_list')return profiles;
   if(cmd==='scan_latest')return null;if(cmd==='folder_monitor_list')return monitors;if(cmd==='folder_monitor_runs')return runs;
   if(cmd==='preview_resume')return{batch:{id:args.id,rootId:'downloads',profileId:'default',profileName:profiles[0].name,status:'preview',token:'test',expiresAt:9999999999},rows:[],counts:{ready:0},total:0,offset:0};
   throw Error(cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('downloads');
 await page.getByRole('button',{name:'文件夹监控 稳定检测与自动整理',exact:true}).click();
 await expect(page.locator('.monitor-card')).toHaveCount(3);
});

test('monitor records filter by attention and confirmation without losing rows or executing files',async({page})=>{
 const table=page.getByRole('table');const filter=page.getByRole('combobox',{name:'筛选运行记录'});
 await expect(table.locator('tbody tr')).toHaveCount(6);
 await filter.selectOption('attention');await expect(table.locator('tbody tr')).toHaveCount(2);
 await expect(table).toContainText('检查失败');await expect(table).toContainText('需人工检查');
 await filter.selectOption('pending');await expect(table.locator('tbody tr')).toHaveCount(1);
 await filter.selectOption('all');await expect(table.locator('tbody tr')).toHaveCount(6);
 await filter.selectOption('pending');await table.getByRole('button',{name:'检查预览',exact:true}).click();
 await expect(page.getByText('方案：下载目录分类',{exact:true})).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).presentationCalls);
 expect(calls.filter((c:any)=>c.cmd==='preview_resume').map((c:any)=>c.args.id)).toEqual(['preview-batch']);
 expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
});

test('multiple monitor states and long paths fit wide and compact desktop layouts',async({page})=>{
 const cards=page.locator('.monitor-cards');
 await expect(cards.getByText('监控中',{exact:true})).toBeVisible();
 await expect(cards.getByText('已暂停',{exact:true})).toBeVisible();
 await expect(cards.getByText('已关闭',{exact:true})).toBeVisible();
 await expect(cards.locator('.monitor-path').first()).toHaveText('D:\\AI_Work\\FileFlow_Test\\下载资料与待整理文件\\输入');
 await expect(cards.locator('.monitor-path').nth(2)).toHaveText('\\\\家庭存储\\共享照片\\2026');
 await page.setViewportSize({width:1440,height:1000});
 const cardBounds=await cards.locator('.monitor-card').evaluateAll(elements=>elements.map(el=>el.getBoundingClientRect().top));
 expect(new Set(cardBounds).size).toBe(1);
 await page.screenshot({path:'work/monitor-layout-wide.png',fullPage:true});
 await page.setViewportSize({width:1000,height:650});
 await expect.poll(()=>page.locator('.monitor-workspace').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
 const tableWrap=page.locator('.monitor-record-table-wrap');
 await tableWrap.scrollIntoViewIfNeeded();
 expect(await tableWrap.evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
 for(const button of await page.getByRole('region',{name:'运行记录'}).getByRole('button').all()){
  const bounds=await button.boundingBox();if(bounds)expect(bounds.x+bounds.width).toBeLessThanOrEqual(1000);
 }
 await page.screenshot({path:'work/monitor-layout-compact.png',fullPage:true});
});

import {test,expect} from '@playwright/test';
import {settingsFixture,entryFixture,openMaintenance} from './settings-fixture';
test.beforeEach(async({page})=>{
 await page.addInitScript(({settings,entry})=>{
  const calls:any[]=[];let plan=0,automatic=false;
  const inventory=()=>({policy:{automatic,snapshotKeep:3,snapshotDays:30,previewDays:7,observingLimit:500,observingDays:30,archiveDays:90,warningMb:500},groups:[{kind:'scans',label:'扫描快照',records:20,bytes:100000,reclaimableRecords:10,reclaimableBytes:50000,protectedRecords:10}],protections:[{reason:'执行历史与恢复凭据保留',records:10,bytes:50000}],candidates:[{kind:'scans',id:'old',revision:1,bytes:50000,action:'delete',reason:'旧快照'}],reclaimableBytes:50000,reclaimableRecords:10,archiveRecords:0,protectedBytes:50000,logicalBytes:100000,reusableBytes:4096,databaseBytes:100000,warning:false,recoveryReview:0,limited:false,checkedAt:Date.now()/1000});
  Object.assign(window,{maintenanceCalls:calls,staleMaintenance:false});
  const callbacks=new Map<number,any>(),listeners=new Map<string,number>();let seq=0;Object.assign(window,{requestDesktop:()=>{const id=listeners.get('fileflow:desktop-request');if(id)callbacks.get(id)?.({event:'fileflow:desktop-request',id,payload:'close'});}});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:(fn:any)=>{callbacks.set(++seq,fn);return seq;},invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});if(cmd==='plugin:event|listen'){listeners.set(args.event,args.handler);return args.handler;}if(cmd==='plugin:event|unlisten')return;
   if(cmd==='settings_get')return structuredClone(settings);if((entry as any)[cmd])return structuredClone((entry as any)[cmd]);
   if(cmd==='root_list'||cmd==='rules_list'||cmd==='queue_list'||cmd==='preview_list'||cmd==='monitor_status'||cmd==='authorization_overview')return[];
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='scan_latest'||cmd==='drop_pending')return null;if(cmd==='retention_hold'||cmd==='retention_discard')return;
   if(cmd==='app_info')return{version:'1.0.0',buildTimestamp:'1796371200',executable:'FileFlow.exe',dataDirectory:'data'};
   if(cmd==='shell_status')return{installed:false,needsUpdate:false};if(cmd==='pending_summary')return{discovered:0,ready:0,expired:0};
   if(cmd==='maintenance_overview')return{databaseBytes:100000,databaseWalBytes:4096,schemaVersion:10,historyBatches:10,pendingPreviews:2,scanSnapshots:20,profiles:1,rules:1,profileBackups:0,monitors:0,backups:[],backupIssues:0,backupListLimited:false};
   if(cmd==='retention_inventory')return inventory();
   if(cmd==='retention_prepare')return{ticket:'plan-'+ ++plan,expiresAt:Date.now()/1000+300,inventory:inventory()};
   if(cmd==='retention_execute'){if(!args.confirmed)throw Error('需要确认');if((window as any).staleMaintenance)throw Error('引用或保护状态已变化，未执行清理，请重新预览');return{id:args.ticket,deleted:10,archived:0,estimatedBytes:50000};}
   if(cmd==='retention_policy'){if(args.policy.automatic&&!args.confirmed)throw Error('必须确认');automatic=args.policy.automatic;return structuredClone(args.policy);}
   if(cmd==='maintenance_compact'){if(!args.confirmed)throw Error('必须确认');return;}
   if(cmd==='history_list'||cmd==='exception_list'){const total=args.query.search?1:210;return{items:[{batch:{id:'batch-'+args.query.offset,rootId:'r',profileId:'default',profileName:args.query.search||'中文办公方案',createdAt:Date.now()/1000,expiresAt:0,status:'completed',token:'t'},counts:{done:12,failed:3}}],total,offset:args.query.offset,limit:50};}
   throw Error('Unexpected retention command '+cmd);
  }}});
 },{settings:settingsFixture,entry:entryFixture});
 await page.goto('/');await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'设置分组：备份与维护',exact:true}).click();await openMaintenance(page);
});
test('maintenance previews protection and stale rejection before a confirmed retry',async({page})=>{
 await expect(page.locator('.settings-maintenance-summary')).toBeVisible();
 await page.getByRole('button',{name:'预览记录维护',exact:true}).click();const dialog=page.getByRole('dialog',{name:'确认记录维护',exact:true});
 await expect(dialog.getByRole('button',{name:'确认维护应用记录'})).toBeDisabled();await dialog.getByText('为什么这些数据会保留',{exact:true}).click();await expect(dialog).toContainText('执行历史与恢复凭据保留');
 await page.evaluate(()=>(window as any).staleMaintenance=true);await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认维护应用记录'}).click();await expect(dialog.getByRole('alert')).toContainText('未执行清理');
 await page.evaluate(()=>(window as any).staleMaintenance=false);await dialog.getByRole('button',{name:'重新生成预览'}).click();await expect(dialog.getByRole('checkbox')).not.toBeChecked();await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认维护应用记录'}).click();await expect(dialog).not.toBeVisible();await expect(page.getByText(/已回收 10 条应用记录/)).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).maintenanceCalls);expect(calls.some((c:any)=>['plan_execute','batch_undo','root_permissions'].includes(c.cmd))).toBe(false);
});
test('automatic maintenance and physical compaction need separate explicit confirmation and remain bounded',async({page})=>{
 await page.getByRole('button',{name:'调整保留策略…',exact:true}).click();await page.getByRole('checkbox',{name:'空闲时每日自动维护应用记录（默认关闭）'}).check();await page.getByRole('button',{name:'保存保留策略'}).click();
 const auto=page.getByRole('dialog',{name:'启用每日记录维护'});await expect(auto.getByRole('button',{name:'确认启用'})).toBeDisabled();await auto.getByRole('checkbox').check();await auto.getByRole('button',{name:'确认启用'}).click();await expect(auto).not.toBeVisible();
 await page.getByRole('button',{name:'调整保留策略…',exact:true}).click();await page.getByRole('spinbutton',{name:'旧快照保留天数'}).fill('45');await page.getByRole('button',{name:'保存保留策略'}).click();await expect(auto).toBeVisible();await auto.getByRole('checkbox').check();await auto.getByRole('button',{name:'确认启用'}).click();await expect(auto).not.toBeVisible();
 await page.getByText('数据库空间维护',{exact:true}).click();await page.getByRole('button',{name:'检查并收缩数据库…'}).click();const compact=page.getByRole('dialog',{name:'确认收缩应用数据库'});await expect(compact.getByRole('button',{name:'确认收缩'})).toBeDisabled();await compact.getByRole('button',{name:'取消',exact:true}).click();
 for(const [name,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){await page.setViewportSize({width,height});await page.locator('.retention-panel').scrollIntoViewIfNeeded();expect(await page.locator('.settings-controller').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);await page.screenshot({path:`work/retention/${name}.png`,fullPage:true});}
 expect((await page.evaluate(()=>(window as any).maintenanceCalls)).some((c:any)=>c.cmd==='maintenance_compact')).toBe(false);
});
test('history uses complete totals, searches in the backend and retains partial failure summaries',async({page})=>{
 await page.getByRole('button',{name:'历史记录 扫描记录与操作日志',exact:true}).click();await expect(page.locator('.batch-count-summary')).toContainText('完成 12 项，失败 3 项');await expect(page.locator('.history-page>.workflow-pager')).toContainText('210 批');
 await page.locator('.history-page>.workflow-pager').getByRole('button',{name:'下一页'}).click();await expect.poll(()=>page.evaluate(()=>(window as any).maintenanceCalls.filter((c:any)=>c.cmd==='history_list').at(-1).args.query.offset)).toBe(50);
 await page.getByRole('textbox',{name:'搜索历史或异常'}).fill('中文报表');await expect(page.locator('.record-title')).toContainText('中文报表');
 const calls=await page.evaluate(()=>(window as any).maintenanceCalls);expect(calls.filter((c:any)=>c.cmd==='history_list').at(-1).args.query.offset).toBe(0);await expect(page.getByRole('combobox',{name:'扫描目录'})).toHaveCount(0);
});


test('retention owns its draft and close guard, without a competing global save',async({page})=>{
 await page.getByRole('button',{name:'设置分组：基础与启动',exact:true}).click();await page.getByRole('combobox',{name:'启动页面',exact:true}).selectOption('history');await expect(page.locator('.settings-savebar')).toBeVisible();
 await page.getByRole('button',{name:'设置分组：备份与维护',exact:true}).click();await page.getByRole('button',{name:'调整保留策略…',exact:true}).click();const policy=page.getByRole('dialog',{name:'保留策略与自动维护',exact:true});
 await expect(page.locator('.settings-savebar')).not.toBeVisible();await policy.getByRole('spinbutton',{name:'旧快照保留天数',exact:true}).fill('60');
 await policy.getByRole('button',{name:'取消',exact:true}).click();const guard=page.getByRole('dialog',{name:'尚有未保存的修改',exact:true});await expect(guard).toBeVisible();await guard.getByRole('button',{name:'继续编辑',exact:true}).click();await expect(policy.getByRole('spinbutton',{name:'旧快照保留天数',exact:true})).toHaveValue('60');
 await page.evaluate(()=>(window as any).requestDesktop());const exitGuard=page.getByRole('dialog',{name:'编辑内容尚未保存',exact:true});await expect(exitGuard).toBeVisible();await expect(exitGuard.getByRole('button',{name:/保存并/})).toHaveCount(0);await exitGuard.getByRole('button',{name:'留在设置',exact:true}).click();
 await page.keyboard.press('Escape');await guard.getByRole('button',{name:'放弃修改并继续',exact:true}).click();await expect(policy).not.toBeVisible();await expect(page.locator('.settings-savebar')).toBeVisible();
 await page.getByRole('button',{name:'调整保留策略…',exact:true}).click();await expect(policy.getByRole('spinbutton',{name:'旧快照保留天数',exact:true})).toHaveValue('30');expect((await page.evaluate(()=>(window as any).maintenanceCalls)).some((c:any)=>c.cmd==='retention_policy')).toBe(false);
});

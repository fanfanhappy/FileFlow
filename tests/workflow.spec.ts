import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test('execution and undo each require a separate checked confirmation; queued tasks only preview',async({page})=>{
 await page.addInitScript(()=>{
  const root={id:'root',name:'测试目录',path:'D:\\Disposable',access:'readWrite'};
  const profile={id:'default',name:'默认方案',rootIds:['root'],monitorEnabled:true,intervalSeconds:30};
  let preview={batch:{id:'batch',rootId:'root',profileId:'default',profileName:'默认方案',scanId:'scan',createdAt:1796260000,expiresAt:Math.floor(Date.now()/1000)+900,status:'preview',token:'secret'},rows:[{id:'op',source:'a.pdf',target:'docs\\a.pdf',sourceRootId:'root',targetRootId:'root',targetRootName:'测试目录',rule:'PDF',matchedRules:['PDF'],action:'move',size:16,state:'ready',reasons:[]}],counts:{ready:1} as Record<string,number>,total:1,offset:0};
  const calls:{cmd:string;args:any}[]=[]; let queued=true;
  Object.assign(window,{workflowCalls:calls});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   calls.push({cmd,args});
   if(cmd==='root_list')return[root];if(cmd==='rules_list')return[];if(cmd==='preview_list')return[];if(cmd==='duplicates_latest')return null;
   if(cmd==='profiles_list')return[profile];if(cmd==='scan_latest')return null;
   if(cmd==='queue_list')return queued?[{id:'queue',rootId:'root',rootName:'测试目录',profileId:'default',profileName:'默认方案',createdAt:1796260000,state:'pending'}]:[];
   if(cmd==='monitor_status')return[{rootId:'root',profileId:'default',checkedAt:1796260000,error:null}];
   if(cmd==='queue_preview'){queued=false;return structuredClone(preview);}
   if(cmd==='preview_create'||cmd==='preview_page')return structuredClone(preview);
   if(cmd==='preview_ready_ids')return['op'];
   if(cmd==='plan_execute'){if(!args.confirmed||args.token!=='secret'||args.selected.join()!=='op')throw Error('bad confirmation');preview={...preview,batch:{...preview.batch,status:'completed'},rows:preview.rows.map(r=>({...r,state:'done'})),counts:{done:1}};return structuredClone(preview);}
   if(cmd==='history_list')return preview.batch.status==='preview'?[]:[{batch:preview.batch,counts:preview.counts}];
   if(cmd==='batch_undo'){if(!args.confirmed||args.token!=='secret')throw Error('bad undo confirmation');preview={...preview,batch:{...preview.batch,status:'undone'},rows:preview.rows.map(r=>({...r,state:'undone'})),counts:{undone:1}};return structuredClone(preview);}
   if(cmd==='operation_progress')return null;
   throw Error('unexpected command '+cmd);
  }}});
 });
 await page.goto('/');
 await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();await page.getByRole('button',{name:/^待生成预览/}).click();
 await page.getByRole('button',{name:'检查并生成预览',exact:true}).click();
 await expect(page.getByText('docs\\a.pdf',{exact:true})).toBeVisible();
 expect(await page.evaluate(()=>(window as any).workflowCalls.filter((c:any)=>c.cmd==='plan_execute').length)).toBe(0);
 await page.getByRole('button',{name:'执行所选 1 项',exact:true}).click();
 let modal=page.getByRole('dialog',{name:'确认执行整理',exact:true});
 await expect(modal.getByRole('button',{name:'确认执行',exact:true})).toBeEnabled();
 await modal.getByRole('button',{name:'返回检查'}).click();
 expect(await page.evaluate(()=>(window as any).workflowCalls.filter((c:any)=>c.cmd==='plan_execute').length)).toBe(0);
 await page.getByRole('button',{name:'执行所选 1 项',exact:true}).click();
 await modal.getByRole('button',{name:'确认执行',exact:true}).click();
 await page.getByRole('button',{name:'查看本次历史',exact:true}).click();await expect(page.getByText('完成 1 项')).toBeVisible();
 await expect(page.getByRole('dialog',{name:'操作批次详情',exact:true})).toBeVisible();
 await page.getByRole('button',{name:'撤销本批次…',exact:true}).click();
 modal=page.getByRole('dialog',{name:'确认撤销本批次',exact:true});
 await expect(modal.getByRole('button',{name:'确认撤销',exact:true})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).workflowCalls.filter((c:any)=>c.cmd==='batch_undo').length)).toBe(0);
 await modal.getByRole('checkbox').check();await modal.getByRole('button',{name:'确认撤销',exact:true}).click();
 await expect(page.getByRole('dialog',{name:'操作批次详情',exact:true})).toContainText('已撤销');
 await page.getByRole('button',{name:'关闭',exact:true}).click();
 await expect(page.getByText('已撤销 1 项')).toBeVisible();
});

test('write access requires confirmation; compound rule and monitored profile save coherently',async({page})=>{
 await page.addInitScript(()=>{
  let roots=[{id:'root',name:'测试目录',path:'D:\\Disposable',access:'readOnly'}];
  let profiles=[{id:'default',name:'默认方案',rootIds:[] as string[],monitorEnabled:false,intervalSeconds:60}];let rules:any[]=[];
  Object.assign(window,{savedProfiles:()=>structuredClone(profiles),savedRules:()=>structuredClone(rules),grants:0});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return structuredClone(roots);if(cmd==='preview_list')return[];if(cmd==='duplicates_latest')return null;
   if(cmd==='profiles_list')return structuredClone(profiles);if(cmd==='rules_list')return structuredClone(rules);if(cmd==='scan_latest')return null;if(cmd==='queue_list'||cmd==='monitor_status')return[];
   if(cmd==='app_info')return{version:'1.1.0',buildTimestamp:'1796260000',executable:'D:\\FileFlow.exe',dataDirectory:'D:\\data',upgradeMode:'关闭后替换程序'};
   if(cmd==='authorization_overview')return roots.map(root=>({root,profiles:[],monitors:[],rules:[],pendingBatches:0,historyBatches:0,queuedTasks:0,scanCount:0,lastScanAt:null,unused:true,token:'test-token'}));
   if(cmd==='authorization_probe')return{state:'available',message:'目录可访问',driveType:'local',availableBytes:100000,totalBytes:200000,checkedAt:1};
   if(cmd==='authorization_change'){if(!args.confirmed)throw Error('confirmation required');(window as any).grants++;roots=roots.map(r=>({...r,access:args.action}));return structuredClone(roots);}
   if(cmd==='root_permissions'){if(!args.confirmed)throw Error('confirmation required');(window as any).grants++;roots=roots.map(r=>({...r,access:args.access}));return structuredClone(roots);}
   if(cmd==='profile_save'){profiles=[...profiles.filter(p=>p.id!==args.profile.id),args.profile];return;}
   if(cmd==='rule_save'){rules=[...rules.filter(r=>r.id!==args.rule.id),args.rule];return;}
   throw Error('unexpected command '+cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('button',{name:'设置与授权',exact:true}).click();await page.getByRole('button',{name:'设置分组：目录与权限',exact:true}).click();
 await page.getByRole('button',{name:'授予写入权限…',exact:true}).click();
 const permissions=page.getByRole('dialog',{name:'确认目录权限变更',exact:true});
 await expect(permissions.getByRole('button',{name:'确认变更'})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).grants)).toBe(0);
 await permissions.getByRole('checkbox').check();await permissions.getByRole('button',{name:'确认变更'}).click();
 await expect(page.getByText('读写授权',{exact:true})).toBeVisible();
 await expect(page.getByRole('status')).toContainText('自动整理需重新授权');
 await page.locator('aside').getByRole('button',{name:/^测试目录/}).click();await page.getByRole('button',{name:'管理规则方案',exact:true}).click();
 const scheme=page.getByRole('dialog',{name:'管理规则方案',exact:true});
 await scheme.getByRole('button',{name:'＋ 新建方案'}).click();await scheme.getByLabel('方案名称',{exact:true}).fill('发票方案');
 await scheme.getByLabel('D:\\Disposable',{exact:true}).check();await scheme.locator('.legacy-monitor-details > summary').click();await scheme.getByLabel('监听目录变化，仅生成待确认任务').check();
 await scheme.getByLabel('检查间隔（秒，最小30）').fill('30');await scheme.getByRole('button',{name:'保存方案'}).click();
 await expect(scheme).toHaveCount(0);await expect(page.getByRole('combobox',{name:'当前规则方案',exact:true})).toHaveValue('default');await page.getByRole('combobox',{name:'当前规则方案',exact:true}).selectOption(await page.evaluate(()=>(window as any).savedProfiles()[1].id));
 await page.getByRole('button',{name:'新建规则',exact:true}).click();const rule=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await rule.getByLabel('规则名称',{exact:true}).fill('多条件归档');await rule.getByRole('combobox',{name:'文件属性',exact:true}).selectOption('all');
 await rule.getByRole('combobox',{name:'文件属性',exact:true}).nth(1).selectOption('extensions');await rule.getByLabel('扩展名（用逗号分隔）').fill('pdf,docx');
 await rule.getByRole('button',{name:'添加条件',exact:true}).click();await rule.getByRole('combobox',{name:'文件属性',exact:true}).nth(2).selectOption('nameGlob');
 await rule.getByLabel('匹配值',{exact:true}).fill('发票*');await rule.getByRole('combobox',{name:'处理动作',exact:true}).selectOption('copy');
 await rule.getByLabel('目标文件夹',{exact:true}).fill('归档/{year}/{month}');await rule.getByLabel('命名模板',{exact:true}).fill('{seq:3}_{name}');
 await rule.getByRole('combobox',{name:'目标冲突',exact:true}).selectOption('autoRename');
 await page.screenshot({path:'work/expanded-rule-editor.png',fullPage:true});
 await rule.getByRole('button',{name:'验证并保存'}).click();await expect(rule).toHaveCount(0);
 const saved=await page.evaluate(()=>(window as any).savedRules()[0]);expect(saved.condition).toEqual({type:'all',conditions:[{type:'extensions',values:['pdf','docx']},{type:'nameGlob',value:'发票*'}]});expect(saved.action).toBe('copy');expect(saved.conflict).toBe('autoRename');
 const monitored=await page.evaluate(()=>(window as any).savedProfiles()[1]);expect(monitored.monitorEnabled).toBe(true);expect(monitored.rootIds).toEqual(['root']);
});

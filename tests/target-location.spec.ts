import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{
 await installSettingsFixture(page);
 await page.addInitScript(()=>{
  let roots=[{id:'source',name:'下载',path:'D:\\下载',access:'readOnly'},{id:'archive',name:'资料库',path:'D:\\资料库',access:'readOnly'}];
  let rules:any[]=[];let pick='child',failGrant=false;const calls:{cmd:string;args:any}[]=[];
  const preview=(id:string,ready:boolean)=>({batch:{id,rootId:'source',profileId:'default',profileName:'默认方案',scanId:'selected-input',createdAt:Math.floor(Date.now()/1000),expiresAt:Math.floor(Date.now()/1000)+900,status:'preview',token:`token-${id}`},rows:[{id:'op',source:'仅投递.pdf',target:'归档/仅投递.pdf',sourceRootId:'source',targetRootId:'archive',targetRootName:'资料库',rule:'PDF归档',ruleId:'rule',matchedRules:['PDF归档'],action:'copy',size:10,state:ready?'ready':'blocked',reasons:ready?[]:['目标目录只有读取权限']}],counts:ready?{ready:1}:{blocked:1},total:1,offset:0});
  Object.assign(window,{rejectTargetGrant:(v:boolean)=>{failGrant=v;},targetCalls:calls,setTargetPick:(v:string)=>{pick=v;},targetRules:()=>rules});
  Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='preview_blocked_write_roots')return roots.find(r=>r.id==='archive')?.access==='readOnly'?['archive']:[];if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return structuredClone(roots);
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:['source'],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='rules_list')return structuredClone(rules);
   if(cmd==='queue_list'||cmd==='preview_list')return[];if(cmd==='scan_latest'||cmd==='drop_pending')return null;
   if(cmd==='target_pick')return pick==='child'?{ticket:'child-ticket',path:'D:\\资料库\\中文子目录',rootId:'archive',folder:'中文子目录',access:'readOnly'}:{ticket:'new-ticket',path:'E:\\新目标',rootId:null,folder:'.',access:null};
   if(cmd==='target_discard')return;
   if(cmd==='target_authorize'){if(!args.confirmed)throw Error('missing consent');roots.push({id:'new',name:'新目标',path:'E:\\新目标',access:'readOnly'});return{ticket:'new-ticket',path:'E:\\新目标',rootId:'new',folder:'.',access:'readOnly'};}
   if(cmd==='authorization_overview')return roots.map(root=>({root,token:'review-'+root.id,monitors:[],pendingBatches:1}));
   if(cmd==='target_grant'){if(failGrant)throw Error('模拟写入权限失败');if(!args.confirmed||args.selection.token!=='review-'+args.selection.id)throw Error('bad consent');roots=roots.map(r=>r.id===args.selection.id?{...r,access:'readWrite'}:r);return{roots:structuredClone(roots),invalidatedBatches:['original']};}
   if(cmd==='rule_save'){rules=[{...args.rule}];return;}
   if(cmd==='rule_test')return{testId:'test',scannedAt:Math.floor(Date.now()/1000),matched:0,total:0,offset:0,rows:[]};
   if(cmd==='preview_create')return preview('original',false);
   if(cmd==='preview_rebuild'){if(args.id!=='original'||args.token!=='token-original')throw Error('original task lost');return preview('rebuilt',true);}
   throw Error('unexpected '+cmd);
  }}});
 });
 await page.goto('/');await page.locator('aside').getByRole('button',{name:/^下载/}).click();
});
async function editor(page:any){await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();return page.getByRole('dialog',{name:'编辑规则',exact:true});}
test('choose an unscanned child, keep draft and source, save a readonly target',async({page})=>{
 const dialog=await editor(page);await dialog.getByLabel('规则名称',{exact:true}).fill('中文归档草稿');
 await dialog.getByRole('button',{name:'选择文件夹…',exact:true}).click();
 await expect(dialog.getByRole('combobox',{name:'目标授权目录',exact:true})).toHaveValue('archive');await expect(dialog.getByLabel('目标文件夹',{exact:true})).toHaveValue('中文子目录');
 await expect(dialog.locator('.target-destination')).toContainText('D:\\资料库\\中文子目录');await expect(dialog.locator('.target-access')).toContainText('目标只读');
 await dialog.getByRole('button',{name:'验证并保存',exact:true}).click();await expect(dialog).toHaveCount(0);
 const saved=await page.evaluate(()=>(window as any).targetRules()[0]);expect(saved.name).toBe('中文归档草稿');expect(saved.targetRootId).toBe('archive');
 await page.getByRole('tab',{name:'文件'}).click();await expect(page.locator('.lh-folder-crumb strong')).toHaveText('下载');
 expect(await page.evaluate(()=>(window as any).targetCalls.some((c:any)=>['target_authorize','target_grant','scan_start','plan_execute'].includes(c.cmd)))).toBe(false);
});
test('new target has separate readonly and write confirmations and retains the rule draft',async({page})=>{
 const dialog=await editor(page);await dialog.getByLabel('规则名称',{exact:true}).fill('保持草稿');await page.evaluate(()=>(window as any).setTargetPick('new'));
 await dialog.getByRole('button',{name:'选择文件夹…',exact:true}).click();let consent=page.getByRole('dialog',{name:'添加目标目录',exact:true});
 await expect(consent.getByRole('checkbox')).not.toBeChecked();await expect(consent.getByRole('button',{name:'确认只读授权并选择'})).toBeEnabled();await consent.getByRole('checkbox').check();await expect(consent.getByRole('button',{name:'确认添加并授予写入'})).toBeEnabled();await consent.getByRole('button',{name:'取消',exact:true}).click();
 expect(await page.evaluate(()=>(window as any).targetCalls.filter((c:any)=>c.cmd==='target_authorize').length)).toBe(0);
 await dialog.getByRole('button',{name:'选择文件夹…',exact:true}).click();await consent.getByRole('checkbox').uncheck();await consent.getByRole('button',{name:'确认只读授权并选择'}).click();await expect(consent).toHaveCount(0);
 await expect(dialog.getByLabel('规则名称',{exact:true})).toHaveValue('保持草稿');await expect(dialog.locator('.target-access')).toContainText('目标只读');
 await dialog.getByRole('button',{name:'授予写入…',exact:true}).click();consent=page.getByRole('dialog',{name:'授予目录写入权限',exact:true});await expect(consent).toContainText('E:\\新目标');await expect(consent.getByRole('button',{name:'确认授予写入'})).toBeDisabled();
 await consent.getByRole('checkbox').check();await consent.getByRole('button',{name:'确认授予写入'}).click();await expect(consent).toHaveCount(0);await expect(dialog.locator('.target-access')).toContainText('已授权读写');
 expect(await page.evaluate(()=>(window as any).targetCalls.some((c:any)=>['scan_start','plan_execute','rule_save'].includes(c.cmd)))).toBe(false);
});
test('test source is selectable without a scan and does not change global source',async({page})=>{
 const dialog=await editor(page);await dialog.getByRole('combobox',{name:'本次试算来源',exact:true}).selectOption('archive');await dialog.getByRole('button',{name:'测试当前草稿',exact:true}).click();
 expect(await page.evaluate(()=>(window as any).targetCalls.find((c:any)=>c.cmd==='rule_test').args.rootId)).toBe('archive');
 await dialog.getByRole('button',{name:'关闭编辑',exact:true}).click();await page.getByRole('tab',{name:'文件'}).click();await expect(page.locator('.lh-folder-crumb strong')).toHaveText('下载');
});
test('permission repair rebuilds original scoped preview and execution still requires a new confirmation',async({page})=>{
 await page.getByRole('tab',{name:/^整理预览/}).click();await page.getByRole('button',{name:'生成预览',exact:true}).click();await page.getByRole('button',{name:'授予目标写入',exact:true}).click();
 const grant=page.getByRole('dialog',{name:'授予目录写入权限',exact:true});await grant.getByRole('checkbox').check();await grant.getByRole('button',{name:'确认授予写入'}).click();await expect(grant).toHaveCount(0);
 await expect(page.locator('.organizer-table tbody tr')).toHaveCount(1);await expect(page.locator('.organizer-table')).toContainText('仅投递.pdf');await page.getByRole('button',{name:'执行所选 1 项',exact:true}).click();
 await expect(page.getByRole('dialog',{name:'确认执行整理',exact:true}).getByRole('button',{name:'确认执行',exact:true})).toBeVisible();
 const calls=await page.evaluate(()=>(window as any).targetCalls);expect(calls.filter((c:any)=>c.cmd==='preview_rebuild').map((c:any)=>c.args)).toEqual([{id:'original',token:'token-original'}]);expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
});
test('editing a rule from a preview returns to that original task after saving',async({page})=>{
 const dialog=await editor(page);await dialog.getByLabel('规则名称',{exact:true}).fill('PDF归档');await dialog.getByRole('button',{name:'验证并保存',exact:true}).click();
 await page.getByRole('tab',{name:/^整理预览/}).click();await page.getByRole('button',{name:/^(重新)?生成预览$/}).click();await page.locator('.organizer-table tbody tr').first().hover();await page.getByRole('button',{name:'改规则',exact:true}).click();
 // Legacy/unknown rule IDs deliberately filter the list instead of guessing a card.
 await page.getByRole('button',{name:'编辑规则：PDF归档',exact:true}).click();const edit=page.getByRole('dialog',{name:'编辑规则',exact:true});await edit.getByLabel('目标文件夹',{exact:true}).fill('新的归档');await edit.getByRole('button',{name:'验证并保存',exact:true}).click();
 await page.getByRole('button',{name:'返回原任务重新预览',exact:true}).click();await expect(page.locator('.organizer-table')).toContainText('仅投递.pdf');
 const calls=await page.evaluate(()=>(window as any).targetCalls);expect(calls.filter((c:any)=>c.cmd==='preview_rebuild').map((c:any)=>c.args)).toEqual([{id:'original',token:'token-original'}]);expect(calls.some((c:any)=>c.cmd==='plan_execute')).toBe(false);
});
test('action chain target uses the same child selector and the following step follows its root',async({page})=>{
 const dialog=await editor(page);await dialog.getByLabel('多个动作（高级）',{exact:true}).check();const steps=dialog.locator('.action-step');await steps.first().getByRole('button',{name:'选择文件夹…',exact:true}).click();await dialog.getByRole('button',{name:'添加动作',exact:true}).click();
 await expect(steps.nth(1).locator('.target-destination')).toContainText('D:\\资料库');await expect(steps.nth(1).locator('.target-access')).toContainText('目标只读');
 await dialog.getByRole('button',{name:'验证并保存',exact:true}).click();expect((await page.evaluate(()=>(window as any).targetRules()[0])).actions[0].targetRootId).toBe('archive');
});

test('partial target authorization explains a failed write grant and preserves the readonly target and rule draft',async({page})=>{
 const dialog=await editor(page);await dialog.getByLabel('规则名称',{exact:true}).fill('仍然保留的草稿');
 await page.evaluate(()=>{(window as any).setTargetPick('new');(window as any).rejectTargetGrant(true);});
 await dialog.getByRole('button',{name:'选择文件夹…',exact:true}).click();const consent=page.getByRole('dialog',{name:'添加目标目录',exact:true});
 await consent.getByRole('checkbox').check();await consent.getByRole('button',{name:'确认添加并授予写入',exact:true}).click();
 await expect(consent).toHaveCount(0);await expect(dialog.getByRole('alert')).toContainText('目录已添加，但写入授权失败');await expect(dialog.locator('.target-access')).toContainText('目标只读');
 await expect(dialog.getByLabel('规则名称',{exact:true})).toHaveValue('仍然保留的草稿');
 expect(await page.evaluate(()=>(window as any).targetCalls.some((c:any)=>['plan_execute','rule_save'].includes(c.cmd)))).toBe(false);
});

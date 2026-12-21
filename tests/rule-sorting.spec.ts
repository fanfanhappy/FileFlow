import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test.beforeEach(async({page})=>{
 await page.addInitScript(()=>{
  let rules=['文档归档','文档备份','图片归档'].map((name,i)=>({id:`r${i}`,name,enabled:true,priority:100-i*10,condition:{type:'extension',value:'pdf'},targetFolder:'归档',renameTemplate:'{name}'}));
  if(location.search.includes('emptyRules'))rules=[];
  let failId='';const requests:string[]=[];const sortCalls:any[]=[];let sortFailure=false,hold:((value?:unknown)=>void)|null=null,delaySort=false;
  Object.assign(window,{sortCalls,setSortFailure:(v:boolean)=>sortFailure=v,holdSort:()=>delaySort=true,releaseSort:()=>{delaySort=false;hold?.();},ruleSaves:[]});
  Object.assign(window,{ruleDeletes:requests,failDeletion:(id:string)=>{failId=id;}});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='preview_list')return[];if(cmd==='duplicates_latest')return null;
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='root_list'||cmd==='queue_list')return[];
   if(cmd==='rules_list')return structuredClone(rules);
   if(cmd==='rule_delete'){requests.push(args.id);if(failId===args.id)throw Error('测试：删除失败');rules=rules.filter(r=>r.id!==args.id);return;}
   if(cmd==='rule_save'){(window as any).ruleSaves.push(args.rule);rules=[...rules.filter(r=>r.id!==args.rule.id),args.rule];return;}
   if(cmd==='rules_reorder'){sortCalls.push(structuredClone(args));if(delaySort)await new Promise(r=>hold=r);if(sortFailure)throw Error('测试：排序写入失败');rules=rules.map(r=>({...r,priority:args.items.find((x:any)=>x.id===r.id).priority}));return;}
   throw Error('Unexpected '+cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('tab',{name:'整理规则'}).click();
});


async function ids(page:import('@playwright/test').Page){return page.locator('.lh-rule-row:visible').evaluateAll(rows=>rows.map(r=>(r as HTMLElement).dataset.ruleId));}
async function drag(page:import('@playwright/test').Page,from:number,to:number,side:'before'|'after'='before',release=true){
 const rows=page.locator('.lh-rule-row:visible'),handle=rows.nth(from).getByRole('button',{name:/^调整规则顺序/});
 const a=(await handle.boundingBox())!,b=(await rows.nth(to).boundingBox())!;
 await page.mouse.move(a.x+a.width/2,a.y+a.height/2);await page.mouse.down();
 await page.mouse.move(b.x+150,b.y+(side==='before'?8:b.height-8),{steps:12});
 await expect(rows.nth(to)).toHaveClass(new RegExp('sort-'+side));
 if(release)await page.mouse.up();
}
test('pointer drag reorders saved rules with one atomic save and no full rule overwrite',async({page})=>{
 await drag(page,2,0);await expect.poll(()=>ids(page)).toEqual(['r2','r0','r1']);
 const calls=await page.evaluate(()=>(window as any).sortCalls);expect(calls).toHaveLength(1);
 expect(calls[0].items.map((r:any)=>r.id)).toEqual(['r2','r0','r1']);expect(calls[0].expected).toHaveLength(3);
 expect(await page.evaluate(()=>(window as any).ruleSaves)).toEqual([]);
 await expect(page.getByRole('dialog',{name:'编辑规则',exact:true})).toHaveCount(0);
 await drag(page,0,2,'after');await expect.poll(()=>ids(page)).toEqual(['r0','r1','r2']);
});
test('Escape, pointer cancellation and release outside list preserve the original order',async({page})=>{
 await drag(page,2,0,'before',false);await page.keyboard.press('Escape');await page.mouse.up();
 expect(await ids(page)).toEqual(['r0','r1','r2']);
 await drag(page,2,0,'before',false);await page.mouse.move(10,10);await page.mouse.up();
 expect(await ids(page)).toEqual(['r0','r1','r2']);
 await drag(page,2,0,'before',false);await page.evaluate(()=>window.dispatchEvent(new PointerEvent('pointercancel')));await page.mouse.up();
 expect(await ids(page)).toEqual(['r0','r1','r2']);
 expect(await page.evaluate(()=>(window as any).sortCalls)).toEqual([]);
 await expect(page.locator('.rule-pointer-sorting')).toHaveCount(0);
});
test('failure leaves order unchanged and saving prevents overlapping gestures',async({page})=>{
 await page.evaluate(()=>(window as any).setSortFailure(true));await drag(page,2,0);
 await expect(page.getByRole('alert')).toContainText('原顺序已保留');expect(await ids(page)).toEqual(['r0','r1','r2']);
 await page.evaluate(()=>{(window as any).setSortFailure(false);(window as any).holdSort();});await drag(page,2,0);
 await expect(page.locator('.lh-sort-handle').first()).toBeDisabled();
 await expect(page.getByRole('textbox',{name:'搜索规则',exact:true})).toBeDisabled();
 expect((await page.evaluate(()=>(window as any).sortCalls)).length).toBe(2);
 await page.evaluate(()=>(window as any).releaseSort());await expect.poll(()=>ids(page)).toEqual(['r2','r0','r1']);
});
test('filtered rules cannot reorder hidden rules; keyboard ordering works on the handle',async({page})=>{
 const search=page.getByRole('textbox',{name:'搜索规则',exact:true});await search.fill('文档');
 await expect(page.locator('.lh-rule-row:visible .lh-sort-handle').first()).toBeDisabled();
 await expect(page.locator('.lh-sort-feedback')).toContainText('清空搜索');await search.fill('');
 await page.locator('.lh-rule-row').nth(1).getByRole('button',{name:/^调整规则顺序/}).press('Alt+ArrowUp');
 await expect.poll(()=>ids(page)).toEqual(['r1','r0','r2']);
});
test('drafts keep edited content and chosen position after sorting and saving',async({page})=>{
 await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await editor.getByLabel('规则名称',{exact:true}).fill('中文草稿');await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 const before=await ids(page),draft=before[3];await drag(page,3,1);
 await expect.poll(()=>ids(page)).toEqual(['r0',draft,'r1','r2']);
 await page.locator(`[data-rule-id="${draft}"]`).getByRole('button',{name:'编辑规则：中文草稿',exact:true}).click();
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('中文草稿');
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();
 await expect(editor).toHaveCount(0);await expect.poll(()=>ids(page)).toEqual(['r0',draft,'r1','r2']);
 expect((await page.evaluate(()=>(window as any).ruleSaves))[0].priority).toBe(30);
});
test('unsaved edits on saved rules survive priority-only refresh',async({page})=>{
 const first=page.locator('[data-rule-id="r0"]');await first.getByRole('button',{name:/^编辑规则/}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByLabel('规则名称',{exact:true}).fill('未保存的新名称');await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await drag(page,0,2,'after');await expect.poll(()=>ids(page)).toEqual(['r1','r2','r0']);
 await first.getByRole('button',{name:'编辑规则：未保存的新名称',exact:true}).click();await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('未保存的新名称');
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();await expect.poll(()=>ids(page)).toEqual(['r1','r2','r0']);
});

test('multiple drafts reorder without saving them or altering the stored rule order',async({page})=>{
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 for(const name of ['草稿甲','草稿乙']){await page.getByRole('button',{name:'新建规则',exact:true}).click();await editor.getByLabel('规则名称',{exact:true}).fill(name);await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();}
 const before=await ids(page);await drag(page,4,3);
 await expect.poll(()=>ids(page)).toEqual([...before.slice(0,3),before[4],before[3]]);
 expect(await page.evaluate(()=>(window as any).ruleSaves)).toEqual([]);
 await page.locator(`[data-rule-id="${before[4]}"]`).getByRole('button',{name:'编辑规则：草稿乙',exact:true}).click();
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('草稿乙');
});

test('an all-draft list sorts locally and a newly saved draft stays in its displayed position',async({page})=>{
 await page.goto('/?emptyRules=1');await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 for(const name of ['草稿甲','草稿乙']){await page.getByRole('button',{name:'新建规则',exact:true}).click();await editor.getByLabel('规则名称',{exact:true}).fill(name);await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();}
 const before=await ids(page);await drag(page,1,0);await expect.poll(()=>ids(page)).toEqual([before[1],before[0]]);
 expect(await page.evaluate(()=>(window as any).sortCalls)).toEqual([]);expect(await page.evaluate(()=>(window as any).ruleSaves)).toEqual([]);
 await page.locator(`[data-rule-id="${before[0]}"]`).getByRole('button',{name:'编辑规则：草稿甲',exact:true}).click();await editor.getByRole('button',{name:'验证并保存',exact:true}).click();
 await expect.poll(()=>ids(page)).toEqual([before[1],before[0]]);
});

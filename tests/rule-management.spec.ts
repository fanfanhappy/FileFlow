import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test.beforeEach(async({page})=>{
 await page.addInitScript(()=>{
  let rules=['文档归档','文档备份','图片归档'].map((name,i)=>({id:`r${i}`,name,enabled:true,priority:100,condition:{type:'extension',value:'pdf'},targetFolder:'归档',renameTemplate:'{name}'}));
  let failId='';const requests:string[]=[];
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
   if(cmd==='rule_save'){rules=rules.map(r=>r.id===args.rule.id?args.rule:r);return;}
   throw Error('Unexpected '+cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('tab',{name:'整理规则'}).click();
});

test('card deletion can be cancelled and retried without opening the editor',async({page})=>{
 const cards=page.locator('.compact-rule-card');
 await cards.first().getByRole('button',{name:'删除规则：文档归档',exact:true}).click();
 const confirm=page.getByRole('dialog',{name:'删除规则',exact:true});
 await expect(confirm).toContainText('文档归档');await expect(confirm).toContainText('不会删除或修改任何文件');
 await expect(page.getByRole('dialog',{name:'编辑规则',exact:true})).toHaveCount(0);
 await confirm.getByRole('button',{name:'取消',exact:true}).click();await expect(cards).toHaveCount(3);
 expect(await page.evaluate(()=>(window as any).ruleDeletes)).toEqual([]);
 await page.evaluate(()=>(window as any).failDeletion('r0'));
 await cards.first().getByRole('button',{name:'删除规则：文档归档',exact:true}).click();
 await confirm.getByRole('button',{name:'确认删除',exact:true}).click();
 await expect(confirm.getByRole('alert')).toContainText('删除失败');await expect(cards).toHaveCount(3);
 await page.evaluate(()=>(window as any).failDeletion(''));
 await confirm.getByRole('button',{name:'确认删除',exact:true}).click();
 await expect(confirm).toHaveCount(0);await expect(cards).toHaveCount(2);
 await expect(page.getByRole('status')).toContainText('已删除 1 条规则');
});

test('batch delete only selects filtered cards and handles partial failure without retrying deleted rules',async({page})=>{
 await page.locator('.lh-sub-bar .panel-more-menu > summary').click();await page.getByRole('button',{name:'批量管理规则',exact:true}).click();
 await page.getByRole('textbox',{name:'搜索规则',exact:true}).fill('文档');
 await page.getByRole('button',{name:'全选',exact:true}).click();
 await expect(page.getByText('已选 2',{exact:true})).toBeVisible();
 await page.getByRole('button',{name:'删除所选规则',exact:true}).click();
 const batch=page.getByRole('dialog',{name:'批量删除规则',exact:true});
 await expect(batch).toContainText('文档归档');await expect(batch).toContainText('文档备份');await expect(batch).not.toContainText('图片归档');
 await page.evaluate(()=>(window as any).failDeletion('r1'));
 await batch.getByRole('button',{name:'确认删除',exact:true}).click();
 const remaining=page.getByRole('dialog',{name:'删除规则',exact:true});
 await expect(remaining.getByRole('alert')).toContainText('已删除 1 条');
 await expect(remaining.locator('.rule-delete-list')).toHaveText('文档备份');
 await page.evaluate(()=>(window as any).failDeletion(''));
 await remaining.getByRole('button',{name:'确认删除',exact:true}).click();
 await page.getByRole('textbox',{name:'搜索规则',exact:true}).fill('');
 await expect(page.locator('.compact-rule-card')).toHaveCount(1);await expect(page.locator('.compact-rule-card')).toContainText('图片归档');
 expect(await page.evaluate(()=>(window as any).ruleDeletes)).toEqual(['r0','r1','r1']);
});

test('editor uses single-column Hazel flow and keeps save and validation feedback visible at compact desktop sizes',async({page})=>{
 await page.locator('.compact-rule-card').first().getByRole('button',{name:/^编辑规则/}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await expect(editor.getByRole('switch')).toHaveCount(0);
 await expect(editor.locator('.rule-card-heading')).toHaveCount(0);
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveCount(1);
 expect((await editor.boundingBox())!.width).toBeGreaterThanOrEqual(700);
 const match=await editor.locator('.rule-editor-match').boundingBox(),action=await editor.locator('.rule-editor-action').boundingBox();
 expect(match!.y+match!.height).toBeLessThanOrEqual(action!.y+2);
 await expect(editor.getByRole('combobox',{name:'目标冲突',exact:true})).toBeInViewport();
 await page.screenshot({path:'work/rule-editor-redesign.png',fullPage:true});
 await page.setViewportSize({width:1000,height:650});
 await editor.locator('.editable-rule-card').evaluate(el=>{el.scrollTop=el.scrollHeight;});
 await expect(editor.getByRole('button',{name:'验证并保存',exact:true})).toBeInViewport();
 await expect(editor.getByRole('button',{name:'删除规则',exact:true})).toBeInViewport();
 await page.screenshot({path:'work/rule-editor-redesign-compact.png',fullPage:true});
 await editor.getByRole('button',{name:'高级 JSON',exact:true}).click();
 await editor.getByRole('textbox',{name:'规则JSON',exact:true}).fill('{broken');
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();
 await expect(editor.getByRole('alert')).toBeInViewport();
 await editor.getByRole('button',{name:'删除规则',exact:true}).click();
 await page.getByRole('dialog',{name:'删除规则',exact:true}).getByRole('button',{name:'取消',exact:true}).click();
 await expect(editor.getByRole('textbox',{name:'规则JSON',exact:true})).toHaveValue('{broken');
});

test('shell and dialogs share a consistent corner scale and fit a compact desktop',async({page})=>{
 const card=page.locator('.compact-rule-card').first();
 expect(await card.evaluate(el=>getComputedStyle(el).borderTopLeftRadius)).toBe('0px');
 expect(await page.locator('aside .lh-side-item').first().evaluate(el=>getComputedStyle(el).borderTopLeftRadius)).toBe('6px');
 await card.getByRole('button',{name:/^编辑规则/}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 expect(await editor.evaluate(el=>getComputedStyle(el).borderTopLeftRadius)).toBe('10px');
 expect(await editor.getByLabel('规则名称',{exact:true}).evaluate(el=>getComputedStyle(el).borderTopLeftRadius)).toBe('6px');
 await page.setViewportSize({width:1000,height:650});
 await expect(editor.getByRole('button',{name:'验证并保存',exact:true})).toBeInViewport();
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await expect(page.getByRole('button',{name:'设置与授权',exact:true})).toBeInViewport();
 expect(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth)).toBe(true);
 await card.getByRole('button',{name:/^删除规则：/}).click();
 const confirm=page.getByRole('dialog',{name:'删除规则',exact:true});
 expect(await confirm.evaluate(el=>getComputedStyle(el).borderTopLeftRadius)).toBe('10px');
 await expect(confirm.getByRole('button',{name:'确认删除',exact:true})).toBeInViewport();
});


test('optional naming variables stay compact and persist through save without requiring JSON',async({page})=>{
 await page.locator('.compact-rule-card').first().getByRole('button',{name:/^编辑规则/}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 const advanced=editor.locator('.rule-editor-advanced');
 await expect(advanced).not.toHaveAttribute('open','');
 await advanced.locator(':scope > summary').click();
 const variables=advanced.getByRole('textbox');
 await expect(variables).toBeVisible();
 const bounds=await variables.boundingBox();expect(bounds!.height).toBeLessThan(120);
 await variables.fill('没有等号的变量');
 await editor.getByLabel('规则名称',{exact:true}).click();
 await editor.getByRole('combobox',{name:'处理动作',exact:true}).selectOption('recycle');
 await expect(advanced).toHaveCount(1);
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();
 await expect(editor.getByRole('alert')).toContainText('自定义变量格式');
 await variables.fill('项目=客户甲\n批次=冬季');
 await editor.getByLabel('规则名称',{exact:true}).click();
 await editor.getByRole('combobox',{name:'处理动作',exact:true}).selectOption('move');
 await advanced.locator(':scope > summary').click();
 await editor.getByLabel('规则名称',{exact:true}).click();
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();
 await expect(editor).not.toBeVisible();
 await page.locator('.compact-rule-card').first().getByRole('button',{name:/^编辑规则/}).click();
 await expect(advanced.getByRole('textbox')).toHaveValue('项目=客户甲\n批次=冬季');
 await editor.getByRole('combobox',{name:'处理动作',exact:true}).selectOption('recycle');
 await expect(advanced).toHaveCount(0);
 await expect(editor.getByRole('textbox',{name:'规则JSON',exact:true})).toHaveCount(0);
 await page.screenshot({path:'work/dialogs/rule-recycle-wide.png',fullPage:true});
 await page.setViewportSize({width:1000,height:650});
 await expect(editor.getByRole('button',{name:'验证并保存',exact:true})).toBeInViewport();
 await page.screenshot({path:'work/dialogs/rule-recycle-compact.png',fullPage:true});
});


test('rule mode switches keep the dialog, tabs and save button in the same place',async({page})=>{
 await page.locator('.compact-rule-card').first().getByRole('button',{name:/^编辑规则/}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 for(const [size,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){
  await page.setViewportSize({width,height});
  const frame=await editor.boundingBox(),tabs=await editor.locator('.rule-mode-tabs').boundingBox(),save=await editor.getByRole('button',{name:'验证并保存',exact:true}).boundingBox();
  async function stable(){
   expect(await editor.boundingBox()).toEqual(frame);
   expect(await editor.locator('.rule-mode-tabs').boundingBox()).toEqual(tabs);
   const current=await editor.getByRole('button',{name:'验证并保存',exact:true}).boundingBox();
   for(const key of ['x','y','width','height'] as const)expect(Math.abs(current![key]-save![key])).toBeLessThan(1);
   expect(await editor.locator('.editable-rule-card').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);
  }
  await editor.getByLabel('规则名称',{exact:true}).fill('切换后保留的草稿');
  await editor.getByRole('combobox',{name:'处理动作',exact:true}).selectOption('recycle');await stable();
  await editor.getByRole('button',{name:'高级 JSON',exact:true}).click();
  const json=editor.getByRole('textbox',{name:'规则JSON',exact:true});await expect(json).toBeVisible();await stable();
  await page.screenshot({path:`work/stable-dialogs/rule-json-${size}.png`,fullPage:true});
  const value=await json.inputValue();await json.fill('{broken');
  await editor.getByRole('button',{name:'可视化',exact:true}).click();await expect(json).toBeVisible();await stable();
  await json.fill(value);await editor.getByRole('button',{name:'可视化',exact:true}).click();
  await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('切换后保留的草稿');await stable();
  await editor.locator('.editable-rule-card').evaluate(el=>{el.scrollTop=el.scrollHeight;});await stable();
  await page.screenshot({path:`work/stable-dialogs/rule-visual-${size}.png`,fullPage:true});
 }
});

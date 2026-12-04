import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('Chinese action chain can be configured, reordered and saved',async({page})=>{
 await page.addInitScript(()=>{let rules:any[]=[];Object.assign(window,{chainRules:()=>rules});Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
  if(cmd==='root_list'||cmd==='queue_list'||cmd==='preview_list')return[];if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];if(cmd==='rules_list')return rules;if(cmd==='rule_save'){rules=[args.rule];return;}throw Error(cmd);
 }}});});
 await page.goto('/');await page.getByRole('button',{name:'规则管理'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await editor.getByLabel('使用多个动作，按顺序处理',{exact:true}).check();const steps=editor.locator('.action-step');await steps.first().getByRole('combobox',{name:'动作',exact:true}).selectOption('rename');await steps.first().getByLabel('命名模板',{exact:true}).fill('日期_{name}');await editor.getByRole('button',{name:'添加动作',exact:true}).click();await steps.nth(1).getByLabel('目标文件夹',{exact:true}).fill('归档/{year}');
 await editor.getByRole('button',{name:'上移第2步',exact:true}).click();await expect(steps.first().getByRole('combobox',{name:'动作',exact:true})).toHaveValue('move');await editor.getByRole('button',{name:'下移第1步',exact:true}).click();
 await editor.getByRole('button',{name:'验证并保存',exact:true}).click();await expect(editor).toHaveCount(0);const saved=await page.evaluate(()=>(window as any).chainRules()[0]);expect(saved.actions.map((s:any)=>s.action)).toEqual(['rename','move']);expect(saved.actions[0].renameTemplate).toBe('日期_{name}');expect(saved.actions[1].targetFolder).toBe('归档/{year}');
});

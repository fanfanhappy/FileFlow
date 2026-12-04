import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('visual advanced condition and tester show unmatched reasons without executing',async({page})=>{
 await page.addInitScript(()=>{Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
  if(cmd==='root_list')return[{id:'r',path:'D:\\sample',name:'sample'}];if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];if(['rules_list','queue_list','preview_list'].includes(cmd))return[];if(cmd==='scan_latest')return null;
  if(cmd==='rule_test')return{matched:0,total:1,offset:0,rows:[{operation:{id:'o',source:'invoice.pdf',target:'',targetRootName:'sample',state:'unmatched',action:'ignore',reasons:['创建时间不在区间'],matchedRules:[]},explanation:{condition:JSON.stringify(args.rule.condition),matched:false,actual:'创建时间：2026-01-01',children:[]}}]};throw Error(cmd);
 }}});});
 await page.goto('/');await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('r');await page.getByRole('button',{name:'规则管理'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByRole('combobox',{name:'文件属性',exact:true}).selectOption('createdPeriod');await editor.getByRole('combobox',{name:'选项',exact:true}).selectOption('month');
 await editor.getByRole('button',{name:'试算当前扫描目录',exact:true}).click();await expect(editor.locator('.rule-test-report')).toContainText('invoice.pdf');await expect(editor.locator('.rule-test-report')).toContainText('不执行');await editor.getByText('查看条件判断',{exact:true}).click();await expect(editor.locator('.test-fail')).toContainText('不满足');
 await editor.getByRole('combobox',{name:'测试结果筛选',exact:true}).selectOption('unmatched');await expect(editor.locator('.rule-test-report')).toContainText('创建时间不在区间');
});

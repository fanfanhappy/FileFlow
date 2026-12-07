import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
import {openPickerMetrics} from '../tools/select_geometry.mjs';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('rule testing refreshes explicitly but reuses one session for filters and pages without saving drafts',async({page})=>{
 await page.addInitScript(()=>{
  let revision=0;const calls:{cmd:string;args:any}[]=[];Object.assign(window,{freshnessCalls:calls});
  Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return[{id:'r',path:'D:\\sample',name:'sample'}];
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(['rules_list','queue_list','preview_list'].includes(cmd))return[];if(cmd==='scan_latest')return null;
   if(cmd==='rule_test'){const id=args.testId||`test-${++revision}`;return{testId:id,scannedAt:Math.floor(Date.now()/1000),matched:120,total:120,offset:args.offset,rows:Array.from({length:args.offset?20:100},(_,i)=>({operation:{id:`o${args.offset+i}`,source:`${id}-${args.offset+i}.pdf`,target:'归档',targetRootName:'sample',state:'blocked',action:'copy',reasons:['目录只有只读权限'],matchedRules:[]},explanation:{condition:JSON.stringify(args.rule.condition),matched:true,actual:'PDF',children:[]}}))};}
   throw Error(cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('r');await page.getByRole('button',{name:'规则管理'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByLabel('规则名称',{exact:true}).fill('我的未保存草稿');
 await editor.getByRole('button',{name:'试算所选目录',exact:true}).click();await expect(editor.locator('.rule-test-report')).toContainText('test-1-0.pdf');
 await editor.getByRole('button',{name:'下一页',exact:true}).click();await expect(editor.locator('.rule-test-report')).toContainText('test-1-100.pdf');
 await editor.getByRole('combobox',{name:'测试结果筛选',exact:true}).selectOption('matched');await expect(editor.locator('.rule-test-report')).toContainText('test-1-0.pdf');
 await editor.getByRole('button',{name:'试算所选目录',exact:true}).click();await expect(editor.locator('.rule-test-report')).toContainText('test-2-0.pdf');
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('我的未保存草稿');
 const calls=await page.evaluate(()=>(window as any).freshnessCalls);const requests=calls.filter((c:any)=>c.cmd==='rule_test');
 expect(requests.map((c:any)=>c.args.testId)).toEqual([null,'test-1','test-1',null]);
 expect(calls.some((c:any)=>['rule_save','plan_execute','scan_start'].includes(c.cmd))).toBe(false);
});
test('visual advanced condition and tester show unmatched reasons without executing',async({page})=>{
 await page.addInitScript(()=>{Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
  if(cmd==='root_list')return[{id:'r',path:'D:\\sample',name:'sample'}];if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];if(['rules_list','queue_list','preview_list'].includes(cmd))return[];if(cmd==='scan_latest')return null;
  if(cmd==='rule_test')return{matched:0,total:1,offset:0,rows:[{operation:{id:'o',source:'invoice.pdf',target:'',targetRootName:'sample',state:'unmatched',action:'ignore',reasons:['创建时间不在区间'],matchedRules:[]},explanation:{condition:JSON.stringify(args.rule.condition),matched:false,actual:'创建时间：2026-01-01',children:[]}}]};throw Error(cmd);
 }}});});
 await page.goto('/');await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('r');await page.getByRole('button',{name:'规则管理'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByRole('combobox',{name:'文件属性',exact:true}).selectOption('createdPeriod');await editor.getByRole('combobox',{name:'选项',exact:true}).selectOption('month');
 await editor.getByRole('button',{name:'试算所选目录',exact:true}).click();await expect(editor.locator('.rule-test-report')).toContainText('invoice.pdf');await expect(editor.locator('.rule-test-report')).toContainText('不执行');await editor.getByText('查看条件判断',{exact:true}).click();await expect(editor.locator('.test-fail')).toContainText('不满足');
 const filter=editor.getByRole('combobox',{name:'测试结果筛选',exact:true});await filter.click();expect((await openPickerMetrics(page)).rect.bottom).toBeLessThanOrEqual(page.viewportSize()!.height);await page.keyboard.press('Escape');
 await filter.selectOption('unmatched');await expect(editor.locator('.rule-test-report')).toContainText('创建时间不在区间');
});

test('long rule test results scroll inside the report while filters, paging and save stay visible',async({page})=>{
 await page.addInitScript(()=>{
  const now=Math.floor(Date.now()/1000);
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return[{id:'r',path:'D:\\示例资料',name:'示例资料'}];
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(['rules_list','queue_list','preview_list'].includes(cmd))return[];
   if(cmd==='scan_latest'||cmd==='drop_pending')return null;
   if(cmd==='rule_test')return{matched:80,total:80,offset:0,rows:Array.from({length:80},(_,i)=>({operation:{id:'test-'+i,source:'资料/中文文档'+i+'.pdf',target:'归档/中文文档'+i+'.pdf',targetRootName:'示例资料',state:'ready',action:'move',reasons:[],matchedRules:[]},explanation:{condition:JSON.stringify(args.rule.condition),matched:true,actual:'修改时间：'+now,children:[]}}))};
   throw Error('Unexpected rule-scroll command '+cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('r');
 await page.getByRole('button',{name:'规则管理'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});await editor.getByRole('button',{name:'试算所选目录',exact:true}).click();
 for(const [width,height] of [[1440,1000],[1000,650]]){
  await page.setViewportSize({width,height});const report=editor.locator('.rule-test-report'),table=report.locator('.record-table-wrap');
  await report.scrollIntoViewIfNeeded();
  // Move inside the visible table without locator.hover() re-centering its scroll ancestor.
  await expect(report.getByRole('combobox',{name:'测试结果筛选'})).toBeInViewport();await expect(report.locator('.workflow-pager')).toBeInViewport();
  const target=await table.boundingBox();expect(target).not.toBeNull();await page.mouse.move(target!.x+20,target!.y+Math.min(40,target!.height/2));await page.mouse.wheel(0,900);
  await expect.poll(()=>table.evaluate(el=>el.scrollTop)).toBeGreaterThan(100);
  await expect(report.getByRole('combobox',{name:'测试结果筛选'})).toBeInViewport();await expect(report.locator('.workflow-pager')).toBeInViewport();
  await expect(editor.getByRole('button',{name:'验证并保存',exact:true})).toBeInViewport();
  // Read both rectangles in one browser frame; wheel/resize can still be settling.
  await expect.poll(()=>table.evaluate(el=>Math.abs(el.querySelector('th')!.getBoundingClientRect().y-el.getBoundingClientRect().y))).toBeLessThan(8);
  await page.screenshot({path:`work/scrolling/rule-report-${width}.png`,fullPage:true});
 }
});

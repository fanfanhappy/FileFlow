import {openPreferences} from './settings-fixture';
import {test,expect,type Page,type Locator} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
import {openPickerMetrics} from '../tools/select_geometry.mjs';

const browserErrors=new WeakMap<Page,string[]>();
test.beforeEach(async({page})=>{
 const errors:string[]=[];browserErrors.set(page,errors);page.on('pageerror',error=>errors.push(error.message));page.on('console',message=>{if(message.type()==='error')errors.push(message.text());});
 await page.route('**/favicon.ico',route=>route.fulfill({status:204}));
 await installSettingsFixture(page);
 await page.addInitScript(()=>{
  const roots=Array.from({length:40},(_,i)=>({id:'root-'+i,name:'中文授权目录'+i,path:'D:\\项目资料\\'+('很长的中文目录与归档资料\\'.repeat(10))+i,access:'readOnly'}));
  const profiles=Array.from({length:35},(_,i)=>({id:i?'profile-'+i:'default',name:i?'中文办公与资料分类归档方案 '+i:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}));
  let deep:any={type:'extension',value:'pdf'};for(let i=0;i<8;i++)deep={type:'all',conditions:[deep]};
  const rules=[{id:'deep',name:'深层组合条件',enabled:true,priority:100,profileId:'default',condition:deep,action:'ignore',targetFolder:'',renameTemplate:'{name}',actions:[],variables:{}}];
  Object.assign(window,{selectCalls:[]});Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:()=>{}}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:()=>1,unregisterCallback:()=>{},invoke:async(cmd:string,args:any)=>{
   (window as any).selectCalls.push({cmd,args});
   if(cmd.startsWith('plugin:event|'))return 1;
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='settings_set')return {...structuredClone((window as any).fileflowSettingsFixture),values:args.values,revision:args.revision+1};
   if(cmd==='root_list')return roots;if(cmd==='profiles_list')return profiles;if(cmd==='rules_list')return rules;
   if(['queue_list','preview_list','folder_monitor_list','folder_monitor_latest_runs','folder_monitor_archives'].includes(cmd))return[];
   if(['scan_latest','drop_pending','duplicates_latest'].includes(cmd))return null;
   throw Error('Unexpected dropdown command '+cmd);
  }}});
 });
 await page.goto('/');
});
test.afterEach(async({page})=>{expect(browserErrors.get(page)).toEqual([]);});

async function boundedPicker(page:Page,select:Locator){
 await select.click();await expect.poll(()=>select.evaluate(el=>el.matches(':open'))).toBe(true);
 const metrics=await openPickerMetrics(page),viewport=page.viewportSize()!,trigger=(await select.boundingBox())!,rect=metrics.rect;
 expect(rect.top).toBeGreaterThanOrEqual(0);expect(rect.left).toBeGreaterThanOrEqual(0);
 expect(rect.bottom).toBeLessThanOrEqual(viewport.height);expect(rect.right).toBeLessThanOrEqual(viewport.width);
 expect(rect.height).toBeLessThanOrEqual(301);expect(metrics.scrollWidth).toBeLessThanOrEqual(metrics.clientWidth+1);
 expect(rect.bottom<=trigger.y||rect.top>=trigger.y+trigger.height).toBe(true);
 return metrics;
}

test('rule condition picker scrolls inside the window, flips above low controls and leaves the dialog in place',async({page})=>{
 await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true}),select=editor.getByRole('combobox',{name:'文件属性',exact:true});
 for(const [width,height] of [[1440,1000],[1000,650],[1000,560]]){
  await page.setViewportSize({width,height});await select.scrollIntoViewIfNeeded();
  const before=await editor.boundingBox(),metrics=await boundedPicker(page,select);
  expect(metrics.scrollHeight).toBeGreaterThan(metrics.clientHeight*2);
  const scrollOwner=editor.locator('.editable-rule-card'),scrollBefore=await scrollOwner.evaluate(el=>el.scrollTop);
  await page.mouse.move(metrics.rect.x+metrics.rect.width/2,metrics.rect.y+metrics.rect.height/2);await page.mouse.wheel(0,3000);
  await expect.poll(async()=>(await openPickerMetrics(page)).scrollTop).toBeGreaterThan(0);
  expect(await scrollOwner.evaluate(el=>el.scrollTop)).toBe(scrollBefore);
  await page.screenshot({path:`work/selects/condition-${width}-${height}.png`});
  await page.keyboard.press('Escape');await expect(editor).toBeVisible();await expect(select).toHaveValue('extension');
  expect(await editor.boundingBox()).toEqual(before);
 }
 // Test the lowest reachable field: its long menu must flip upwards.
 await editor.getByRole('combobox',{name:'处理动作',exact:true}).selectOption('copy');
 const conflict=editor.getByRole('combobox',{name:'目标冲突',exact:true});await conflict.scrollIntoViewIfNeeded();
 const metrics=await boundedPicker(page,conflict);expect(metrics.rect.bottom).toBeLessThanOrEqual((await conflict.boundingBox())!.y);
 await page.keyboard.press('Escape');await expect(editor.getByRole('button',{name:'验证并保存',exact:true})).toBeInViewport();
});

test('keyboard opens, navigates and commits a rule choice, while Escape only dismisses the picker',async({page})=>{
 await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true}),select=editor.getByRole('combobox',{name:'文件属性',exact:true});
 await select.focus();await page.keyboard.press('Space');await expect.poll(()=>select.evaluate(el=>el.matches(':open'))).toBe(true);
 await page.keyboard.press('Home');await page.keyboard.press('ArrowDown');await page.keyboard.press('Enter');
 await expect(select).toHaveValue('extensions');await expect(select).toBeFocused();
 await select.click();await page.keyboard.press('End');await page.keyboard.press('Escape');
 await expect(select).toHaveValue('extensions');await expect(editor).toBeVisible();
 await select.click();await select.getByRole('option',{name:'文件名结尾为',exact:true}).click();await expect(select).toHaveValue('nameEndsWith');
 expect(await page.evaluate(()=>(window as any).selectCalls.some((call:any)=>/execute|rule_save/.test(call.cmd)))).toBe(false);
});

test('deep conditions retain disabled combination choices and native keyboard skips them',async({page})=>{
 await page.setViewportSize({width:1000,height:650});
 await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'编辑规则：深层组合条件',exact:true}).click();
 const select=page.getByRole('dialog',{name:'编辑规则',exact:true}).getByRole('combobox',{name:'文件属性',exact:true}).last();
 await boundedPicker(page,select);await expect(select.locator('option:disabled')).toHaveCount(3);
 expect((await select.boundingBox())!.width).toBeGreaterThan(140);await page.screenshot({path:'work/selects/deep-condition.png'});
 await page.keyboard.press('End');await page.keyboard.press('Enter');await expect(select).toHaveValue('system');
});

test('workspace profile menu wraps long names without widening the workspace and stays bounded after resize',async({page})=>{
 await page.getByRole('button',{name:'文件夹监控',exact:false}).click();await page.getByRole('button',{name:'新建监控',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'设置文件夹监控',exact:true});
 const profile=dialog.getByRole('combobox',{name:'适用规则（旧方案兼容）',exact:true});
 for(const [width,height] of [[1380,810],[1000,650]]){
  await page.setViewportSize({width,height});await boundedPicker(page,profile);
  await page.screenshot({path:`work/selects/directory-${width}.png`});await page.keyboard.press('End');await page.keyboard.press('Enter');
  await expect(profile).toHaveValue('profile-34');
  expect(await page.evaluate(()=>document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  await page.screenshot({path:`work/selects/directory-closed-${width}.png`});
 }
 await profile.click();await page.setViewportSize({width:1120,height:600});
 const rect=(await openPickerMetrics(page)).rect;expect(rect.bottom).toBeLessThanOrEqual(600);expect(rect.right).toBeLessThanOrEqual(1120);
 await page.keyboard.press('Escape');
});

test('monitor configuration and global settings share the bounded picker inside scrolling and modal containers',async({page})=>{
 await page.setViewportSize({width:1000,height:650});
 await page.getByRole('button',{name:'文件夹监控',exact:false}).click();await page.getByRole('button',{name:'新建监控',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'设置文件夹监控',exact:true});
 for(const select of await dialog.getByRole('combobox').all()){await boundedPicker(page,select);await page.keyboard.press('Escape');await expect(dialog).toBeVisible();}
 await dialog.getByRole('button',{name:'关闭对话框',exact:true}).click();
 await page.getByRole('button',{name:'设置与授权',exact:true}).click();await openPreferences(page);
 const batch=page.locator('#control-previewPageSize');await boundedPicker(page,batch);await batch.getByRole('option',{name:'500 项',exact:true}).click();
 await expect(batch).toHaveValue('500');await expect(page.locator('.settings-autosaved-pill')).toBeVisible();
});

test('classic rendering fallback preserves native options, labels and selected values',async({page})=>{
 // Simulate the classic appearance path; this does not replace testing an old runtime.
 await page.addStyleTag({content:'select,select::picker(select){appearance:auto!important}'});
 await page.getByRole('button',{name:'文件夹监控',exact:false}).click();await page.getByRole('button',{name:'新建监控',exact:true}).click();
 const profile=page.getByRole('dialog',{name:'设置文件夹监控',exact:true}).getByRole('combobox',{name:'适用规则（旧方案兼容）',exact:true});await profile.selectOption('profile-34');
 await expect(profile).toHaveValue('profile-34');await expect(profile.locator('option')).toHaveCount(36);
 expect((await profile.boundingBox())!.x+(await profile.boundingBox())!.width).toBeLessThanOrEqual(page.viewportSize()!.width);
});

import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('Chinese monitor requires explicit automatic authority and supports pause/resume/close/removal',async({page})=>{
 await page.addInitScript(()=>{let monitors:any[]=[];Object.assign(window,{monitorWrites:[],monitorControls:[]});Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
 if(['rules_list','queue_list','preview_list','folder_monitor_runs','folder_monitor_latest_runs','folder_monitor_archives'].includes(cmd))return[];
 if(cmd==='root_list')return[{id:'r',name:'下载',path:'D:\\测试\\下载',access:'readWrite'}];
 if(cmd==='profiles_list')return[{id:'default',name:'下载整理',rootIds:[],enabled:true,monitorEnabled:false,intervalSeconds:60}];
 if(cmd==='folder_monitor_list')return monitors;
 if(cmd==='folder_monitor_save'){if(args.monitor.automatic&&!args.confirmed)throw Error('需要明确授权');(window as any).monitorWrites.push(args);monitors=[args.monitor];return;}
 if(cmd==='folder_monitor_control'){(window as any).monitorControls.push(args.state);monitors=monitors.map(m=>({...m,state:args.state}));return;}
 if(cmd==='folder_monitor_delete'){if(!args.confirmed)throw Error('需要确认');monitors=[];return;}
 throw Error(cmd);
 }}});});
 await page.goto('/');await page.locator('aside').getByRole('button',{name:/^文件夹监控/}).click();await page.getByRole('button',{name:'新建监控',exact:true}).click();const dialog=page.getByRole('dialog',{name:'设置文件夹监控',exact:true});
 await dialog.getByText('高级：扫描与文件稳定时间',{exact:true}).click();await dialog.getByLabel('文件稳定时间（秒）',{exact:true}).fill('45');await dialog.getByLabel('排除目录', {exact:false}).fill('临时下载\n备份');await dialog.getByLabel('扫描子文件夹',{exact:true}).uncheck();
 await dialog.getByLabel('自动整理稳定文件，无需逐次确认',{exact:true}).check();const save=dialog.getByRole('button',{name:'确认授权并保存',exact:true});await expect(save).toBeDisabled();await dialog.getByLabel('我明确授权此监控按当前方案自动整理上述范围内的稳定文件。',{exact:true}).check();await expect(save).toBeEnabled();
 // Changing the scope invalidates the checkbox confirmation.
 await dialog.getByLabel('文件稳定时间（秒）',{exact:true}).fill('30');await expect(save).toBeDisabled();await dialog.getByLabel('我明确授权此监控按当前方案自动整理上述范围内的稳定文件。',{exact:true}).check();await save.click();await expect(dialog).toHaveCount(0);
 const writes=await page.evaluate(()=>(window as any).monitorWrites);expect(writes[0].confirmed).toBe(true);expect(writes[0].monitor.excluded).toEqual(['临时下载','备份']);expect(writes[0].monitor.recursive).toBe(false);
 await page.getByRole('button',{name:'暂停此目录',exact:true}).click();await expect(page.getByText('已暂停',{exact:true})).toBeVisible();await page.getByRole('button',{name:'恢复此目录',exact:true}).click();await page.locator('.monitor-card-more>summary').click();await page.getByRole('button',{name:'停止监控（保留配置）',exact:true}).click();await expect(page.getByText('已停止',{exact:true})).toBeVisible();
 await page.getByRole('button',{name:'移除',exact:true}).click();await page.getByRole('dialog',{name:'移除监控配置',exact:true}).getByRole('button',{name:'取消',exact:true}).click();await expect(page.locator('.monitor-card')).toHaveCount(1);await page.locator('.monitor-card-more>summary').click();await page.getByRole('button',{name:'移除',exact:true}).click();await page.getByRole('dialog',{name:'移除监控配置',exact:true}).getByRole('button',{name:'确认移除',exact:true}).click();await expect(page.locator('.monitor-card')).toHaveCount(0);
});

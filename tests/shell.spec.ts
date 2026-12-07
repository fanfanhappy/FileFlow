import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('Explorer integration installs and removes only after explicit Chinese confirmation',async({page})=>{
 await page.addInitScript(()=>{let installed=false;Object.assign(window,{shellWrites:[]});Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
 if(['root_list','rules_list','queue_list','preview_list'].includes(cmd))return[];if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
 if(cmd==='app_info')return{version:'1.7.0',buildTimestamp:'1796260000',executable:'D:\\FileFlow.exe',dataDirectory:'D:\\test',upgradeMode:'手动升级'};
 if(cmd==='authorization_overview')return[];
 if(cmd==='shell_status')return{installed,needsUpdate:false,command:null};
 if(cmd==='shell_install'||cmd==='shell_remove'){if(!args.confirmed)throw Error('需要确认');(window as any).shellWrites.push(cmd);installed=cmd==='shell_install';return{installed,needsUpdate:false,command:null};}
 throw Error(cmd);
 }}});});
 await page.goto('/');await page.getByRole('button',{name:'设置与授权目录',exact:true}).click();await page.getByRole('button',{name:'设置分组：投递与系统入口',exact:true}).click();await page.locator('#setting-integration>summary').click();await page.getByRole('button',{name:'安装右键菜单',exact:true}).click();const dialog=page.getByRole('dialog',{name:'安装或更新右键菜单',exact:true});await expect(dialog.getByRole('button',{name:'确认变更',exact:true})).toBeDisabled();await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'确认变更',exact:true}).click();await expect(page.getByText('右键菜单已安装',{exact:true})).toBeVisible();
 await page.getByRole('button',{name:'移除右键菜单',exact:true}).click();const removal=page.getByRole('dialog',{name:'移除右键菜单',exact:true});await removal.getByRole('button',{name:'取消',exact:true}).click();expect(await page.evaluate(()=>(window as any).shellWrites)).toEqual(['shell_install']);await page.getByRole('button',{name:'移除右键菜单',exact:true}).click();await removal.getByRole('checkbox').check();await removal.getByRole('button',{name:'确认变更',exact:true}).click();expect(await page.evaluate(()=>(window as any).shellWrites)).toEqual(['shell_install','shell_remove']);
});

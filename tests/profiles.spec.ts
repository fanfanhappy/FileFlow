import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('Chinese profile manager enables/disables, creates templates and confirms deletion',async({page})=>{
 await page.addInitScript(()=>{let profiles=[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];Object.assign(window,{profileWrites:[]});Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
 if(cmd==='root_list'||cmd==='rules_list'||cmd==='queue_list'||cmd==='preview_list')return[];if(cmd==='profiles_list')return profiles;
 if(cmd==='profile_templates')return[{id:'photos',name:'照片整理',description:'按文件修改时间分类，尚不读取拍摄时间'}];
 if(cmd==='profile_from_template'){profiles.push({id:'photos-profile',name:'照片整理',enabled:false,rootIds:[],monitorEnabled:false,intervalSeconds:60});return'photos-profile';}
 if(cmd==='profile_save'){(window as any).profileWrites.push(args.profile);profiles=profiles.map(p=>p.id===args.profile.id?args.profile:p);return;}
 if(cmd==='profile_delete'){if(!args.confirmed)throw Error('需确认');profiles=profiles.filter(p=>p.id!==args.id);return;}
 throw Error(cmd);
 }}});});
 await page.goto('/');await page.getByRole('tab',{name:'规则流'}).click();await page.getByRole('button',{name:'管理规则方案',exact:true}).click();let dialog=page.getByRole('dialog',{name:'管理规则方案',exact:true});
 await dialog.getByLabel('启用此方案',{exact:true}).uncheck();await dialog.getByRole('button',{name:'保存方案',exact:true}).click();expect((await page.evaluate(()=>(window as any).profileWrites))[0].enabled).toBe(false);
 await page.getByRole('button',{name:'管理规则方案',exact:true}).click();await dialog.getByRole('button',{name:'常用模板',exact:true}).click();await expect(dialog).toContainText('尚不读取拍摄时间');await dialog.getByRole('button',{name:'创建模板副本',exact:true}).click();await expect(dialog).toHaveCount(0);
 await page.getByRole('button',{name:'管理规则方案',exact:true}).click();await dialog.getByRole('button',{name:/^照片整理/}).click();await expect(dialog.getByLabel('启用此方案',{exact:true})).not.toBeChecked();await dialog.getByRole('button',{name:'删除方案',exact:true}).click();await expect(dialog).toContainText('删除前自动备份');await dialog.getByRole('button',{name:'取消删除',exact:true}).click();await expect(dialog.getByLabel('方案名称',{exact:true})).toHaveValue('照片整理');await dialog.getByRole('button',{name:'删除方案',exact:true}).click();await dialog.getByRole('button',{name:'确认删除方案',exact:true}).click();await expect(dialog).toHaveCount(0);
});

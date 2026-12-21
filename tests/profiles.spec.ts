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
 await page.goto('/');await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'管理规则方案',exact:true}).click();let dialog=page.getByRole('dialog',{name:'管理规则方案',exact:true});
 await dialog.getByLabel('启用此方案',{exact:true}).uncheck();await dialog.getByRole('button',{name:'保存方案',exact:true}).click();expect((await page.evaluate(()=>(window as any).profileWrites))[0].enabled).toBe(false);
 await page.getByRole('button',{name:'管理规则方案',exact:true}).click();await dialog.getByRole('button',{name:'常用模板',exact:true}).click();await expect(dialog).toContainText('尚不读取拍摄时间');await dialog.getByRole('button',{name:'创建模板副本',exact:true}).click();await expect(dialog).toHaveCount(0);
 await page.getByRole('button',{name:'管理规则方案',exact:true}).click();await dialog.getByRole('button',{name:/^照片整理/}).click();await expect(dialog.getByLabel('启用此方案',{exact:true})).not.toBeChecked();await dialog.getByRole('button',{name:'删除方案',exact:true}).click();await expect(dialog).toContainText('删除前自动备份');await dialog.getByRole('button',{name:'取消删除',exact:true}).click();await expect(dialog.getByLabel('方案名称',{exact:true})).toHaveValue('照片整理');await dialog.getByRole('button',{name:'删除方案',exact:true}).click();await dialog.getByRole('button',{name:'确认删除方案',exact:true}).click();await expect(dialog).toHaveCount(0);
});

test('folders keep independent rules without leaking sibling profiles and support direct template import or copy',async({page})=>{
 await page.addInitScript(()=>{
  const roots=[{id:'pic',name:'Pictures',path:'D:\\Pictures',access:'readOnly'},{id:'vid',name:'Videos',path:'D:\\Videos',access:'readOnly'}];
  let profiles=[
   {id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60},
   {id:'pic-prof',name:'Pictures 规则',enabled:true,rootIds:['pic'],monitorEnabled:false,intervalSeconds:60},
  ];
  let rules:any[]=[
   {id:'r-pic',name:'照片按拍摄年月整理',enabled:true,priority:100,profileId:'pic-prof',condition:{type:'fileType',value:'image'},action:'move',targetFolder:'照片/{exif_year}/{exif_month}',renameTemplate:'{name}'},
  ];
  const templateImports:any[]=[];
  Object.assign(window,{folderIsoState:()=>({profiles,rules,templateImports})});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='root_list')return roots;
   if(cmd==='profiles_list')return structuredClone(profiles);
   if(cmd==='rules_list')return structuredClone(rules);
   if(['queue_list','preview_list','folder_monitor_list','folder_monitor_latest_runs','folder_monitor_attention'].includes(cmd))return[];
   if(['scan_latest','drop_pending','duplicates_latest'].includes(cmd))return null;
   if(cmd==='profile_templates')return[{id:'wechat',name:'微信 / QQ 文件按月归档',description:'按类型与月份归档'}];
   if(cmd==='profile_save'){profiles=[...profiles.filter(p=>p.id!==args.profile.id),args.profile];return;}
   if(cmd==='rule_save'){rules=[...rules.filter(r=>r.id!==args.rule.id),args.rule];return;}
   if(cmd==='profile_import_template_rules'){
    templateImports.push(args);
    rules.push({id:'imp-1',name:'视频按月归档',enabled:true,priority:180,profileId:args.profileId,condition:{type:'fileType',value:'video'},action:'move',targetFolder:'视频/{year}/{month}',renameTemplate:'{name}'});
    return 1;
   }
   throw Error('unexpected '+cmd);
  }}});
 });
 await page.goto('/');
 // Top bar must not show the legacy global profile dropdown
 await expect(page.getByRole('combobox',{name:'当前规则方案',exact:true})).toHaveCount(0);
 // Selecting Pictures shows Pictures' own rule
 await page.locator('aside').getByRole('button',{name:/^Pictures/}).click();
 await page.getByRole('tab',{name:'整理规则'}).click();
 await expect(page.getByRole('button',{name:'编辑规则：照片按拍摄年月整理',exact:true})).toBeVisible();
 // Switching to Videos MUST NOT leak Pictures' profile or rules
 await page.locator('aside').getByRole('button',{name:/^Videos/}).click();
 await expect(page.locator('.lh-rules-page').getByText('「Videos」还没有整理规则')).toBeVisible();
 await expect(page.getByRole('button',{name:'编辑规则：照片按拍摄年月整理',exact:true})).toHaveCount(0);
 // Empty state hides redundant bottom footer button and uses unambiguous label
 await expect(page.getByRole('button',{name:'新建自定义规则'})).toBeVisible();
 await expect(page.getByRole('button',{name:'添加规则卡片'})).toHaveCount(0);
 // Importing template directly into Videos creates Videos' dedicated profile without creating a junk template profile
 await page.getByRole('button',{name:'套用场景模板…'}).click();
 const dlg=page.getByRole('dialog',{name:'管理规则方案',exact:true});
 await dlg.getByRole('button',{name:'导入到当前目录',exact:true}).click();
 await expect(dlg).toHaveCount(0);
 await expect(page.getByText('视频按月归档')).toBeVisible();
 const state=await page.evaluate(()=>(window as any).folderIsoState());
 expect(state.templateImports).toHaveLength(1);
 const vidProfile=state.profiles.find((p:any)=>p.rootIds?.includes('vid'));
 expect(vidProfile?.name).toBe('Videos 规则');
 expect(state.profiles.some((p:any)=>p.name.includes('微信'))).toBe(false);
});

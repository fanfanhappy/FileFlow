import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test.beforeEach(async({page})=>{
 await page.addInitScript(()=>{
  const callbacks=new Map<number,(event:any)=>void>(),listeners=new Map<string,Set<number>>();let sequence=0;
  let profile={id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60};
  const root={id:'r',name:'测试资料',path:'D:\\隔离测试',access:'readWrite'};
  const entry={path:'',parent:'',name:'测试资料',extension:'',directory:true,size:0,files:0,modified:1796260000,categories:{}};
  const scan={id:'old',rootId:'r',entries:[entry],warnings:[],skipped:0,cancelled:false,timestamp:1796260000};
  Object.assign(window,{nextScan:'success',previewSeconds:900,executions:0,profileWrites:0,
   changeConfiguration:(enabled:boolean)=>{profile={...profile,enabled};for(const id of listeners.get('fileflow:configuration-changed')||[])callbacks.get(id)?.({event:'fileflow:configuration-changed',id,payload:null});}
  });
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:(event:string,id:number)=>listeners.get(event)?.delete(id)}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{transformCallback:(fn:any)=>{callbacks.set(++sequence,fn);return sequence;},invoke:async(cmd:string,args:any)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='plugin:event|listen'){const ids=listeners.get(args.event)||new Set<number>();ids.add(args.handler);listeners.set(args.event,ids);return args.handler;}
   if(cmd==='plugin:event|unlisten')return;
   if(cmd==='root_list')return[root];if(cmd==='profiles_list')return[profile];
   if(['rules_list','queue_list','preview_list'].includes(cmd))return[];
   if(cmd==='scan_latest')return scan;
   if(cmd==='scan_start'){if((window as any).nextScan==='fail')throw Error('读取目录失败');return {...scan,id:'new',timestamp:1796263600,cancelled:(window as any).nextScan==='cancel'};}
   if(cmd==='profile_save'){(window as any).profileWrites++;profile=args.profile;return;}
   if(cmd==='duplicates_latest')return {id:'incomplete',rootId:'r',createdAt:1796260000,cancelled:true,groups:[{hash:'abc',size:4,files:[{path:'原件.pdf'},{path:'副本.pdf'}]}],total:1,offset:0,reclaimableBytes:4,warnings:[],filesHashed:2,bytesHashed:8};
   if(cmd==='preview_create')return {batch:{id:'p',rootId:'r',profileId:'default',profileName:profile.name,status:'preview',token:'t',createdAt:Date.now()/1000,expiresAt:Date.now()/1000+(window as any).previewSeconds},rows:[{id:'op',source:'中文.pdf',target:'归档/中文.pdf',targetRootName:root.name,action:'copy',rule:'文档',matchedRules:['文档'],state:'ready',reasons:[]}],counts:{ready:1},total:1,offset:0};
   if(cmd==='plan_execute'){(window as any).executions++;throw Error('本回归不允许执行文件操作');}
   throw Error(cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('r');
});

test('restored snapshots show time, successful refresh clears history marker and failed refresh preserves it',async({page})=>{
 const status=page.getByRole('status',{name:'扫描快照状态'});
 await expect(status).toContainText('历史快照');await expect(status).toContainText('上次扫描：');
 await expect(status).toContainText('2026');await expect(status).toHaveAttribute('data-source','restored');
 await page.getByRole('button',{name:'扫描',exact:true}).click();
 await expect(status).toContainText('扫描结果');await expect(status).toHaveAttribute('data-source','current');
 const refreshedTime=await status.textContent();
 await page.evaluate(()=>{(window as any).nextScan='fail';});
 await page.getByRole('button',{name:'扫描',exact:true}).click();
 await expect(page.getByRole('alert')).toContainText('读取目录失败');await expect(status).toContainText('历史快照');
 await expect(status).toContainText('文件可能已变化');expect(refreshedTime).toContain('本次扫描：');expect(refreshedTime).not.toContain('文件可能已变化');
 await page.reload();await page.getByRole('combobox',{name:'扫描目录',exact:true}).selectOption('r');
 await expect(status).toContainText('历史快照');
 await page.setViewportSize({width:1000,height:650});
 await expect(status).toBeVisible();
 const bounds=await status.boundingBox();expect(bounds!.x+bounds!.width).toBeLessThanOrEqual(1000);
});

test('cancelled scan is explicitly incomplete',async({page})=>{
 await page.evaluate(()=>{(window as any).nextScan='cancel';});
 await page.getByRole('button',{name:'扫描',exact:true}).click();
 await expect(page.getByRole('status',{name:'扫描快照状态'})).toContainText('扫描未完成');
});

test('Chinese profile name length validation explains the boundary before saving',async({page})=>{
 await page.getByRole('button',{name:'规则管理 自定义文件整理规则',exact:true}).click();
 await page.getByRole('button',{name:'管理方案',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'管理规则方案',exact:true});
 await dialog.getByLabel('方案名称',{exact:true}).fill('中'.repeat(51));
 await dialog.getByRole('button',{name:'保存方案',exact:true}).click();
 await expect(dialog.getByRole('alert')).toContainText('超过长度上限');
 expect(await page.evaluate(()=>(window as any).profileWrites)).toBe(0);
 await dialog.getByLabel('方案名称',{exact:true}).fill('😀'.repeat(38));
 await dialog.getByRole('button',{name:'保存方案',exact:true}).click();
 await expect(dialog.getByRole('alert')).toContainText('超过长度上限');
 await dialog.getByLabel('方案名称',{exact:true}).fill('中'.repeat(50));
 await dialog.getByRole('button',{name:'保存方案',exact:true}).click();
 await expect(dialog).not.toBeVisible();expect(await page.evaluate(()=>(window as any).profileWrites)).toBe(1);
});

test('backend configuration event invalidates open confirmation and disables a stopped profile',async({page})=>{
 await page.getByRole('button',{name:'文件整理 检查整理前后的变化',exact:true}).click();
 await page.getByRole('button',{name:'生成预览',exact:true}).click();
 await page.getByRole('button',{name:'执行所选 1 项',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'确认执行整理',exact:true});await dialog.getByRole('checkbox').check();
 await page.evaluate(()=>(window as any).changeConfiguration(false));
 await expect(dialog).not.toBeVisible();await expect(page.getByRole('button',{name:'生成预览',exact:true})).toBeDisabled();
 await expect(page.getByRole('button',{name:'执行所选 0 项',exact:true})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).executions)).toBe(0);
 await page.evaluate(()=>(window as any).changeConfiguration(true));
 await expect(page.getByRole('button',{name:'生成预览',exact:true})).toBeEnabled();
 await expect(page.getByRole('button',{name:'执行所选 0 项',exact:true})).toBeDisabled();
});

test('preview expiry closes confirmation without executing and requires regeneration',async({page})=>{
 await page.clock.install();await page.evaluate(()=>{(window as any).previewSeconds=2;});
 await page.getByRole('button',{name:'文件整理 检查整理前后的变化',exact:true}).click();
 await page.getByRole('button',{name:'生成预览',exact:true}).click();
 await page.getByRole('button',{name:'执行所选 1 项',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'确认执行整理',exact:true});await expect(dialog).toBeVisible();
 await page.clock.fastForward(4000);
 await expect(dialog).not.toBeVisible();await expect(page.getByRole('status').filter({hasText:'预览已过期'})).toBeVisible();
 await expect(page.getByRole('button',{name:'执行所选 0 项',exact:true})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).executions)).toBe(0);
});

test('restored cancelled duplicate results cannot select copies or generate isolation',async({page})=>{
 await page.getByRole('button',{name:'重复文件 内容校验与安全隔离',exact:true}).click();
 await expect(page.getByText('检测已取消，结果不完整，不能生成隔离预览。',{exact:true})).toBeVisible();
 await expect(page.getByRole('button',{name:'选择本页副本，保留每组首份',exact:true})).toBeDisabled();
 await expect(page.getByRole('button',{name:'生成隔离预览（0）',exact:true})).toBeDisabled();
 await expect(page.getByRole('checkbox',{name:'隔离 副本.pdf',exact:true})).toBeDisabled();
 expect(await page.evaluate(()=>(window as any).executions)).toBe(0);
});

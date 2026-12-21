import {test,expect} from '@playwright/test';
import {settingsFixture,entryFixture} from './settings-fixture';
test.beforeEach(async({page})=>{
 await page.addInitScript(({settings,entry})=>{
  const saved=JSON.parse(localStorage.getItem('setup-fixture')||'null'),upgrade=new URLSearchParams(location.search).has('upgrade');
  let done=saved?.done||upgrade,revision=saved?.revision||0,news=!!saved?.done,snapshot=structuredClone(settings);if(upgrade){snapshot.values.closeBehavior='exit';snapshot.values.previewTtlMinutes=37;}
  const roots:any[]=[],profiles:any[]=[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}],calls:any[]=[];
  Object.assign(window,{setupCalls:calls,failSetupRefresh:false});Object.defineProperty(window,'isTauri',{value:true});Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});if(cmd==='onboarding_status')return{needsSetup:!done,showUpgrade:upgrade&&!news,revision,version:'2.1.0'};
   if(cmd==='onboarding_dismiss'){done=true;news=true;revision++;localStorage.setItem('setup-fixture',JSON.stringify({done,revision}));return{needsSetup:false,showUpgrade:false,revision,version:'2.1.0'};}
   if(cmd==='onboarding_configure'){if(!args.input.confirmed)throw Error('必须确认');done=true;news=true;revision++;snapshot.revision++;snapshot.values.closeBehavior=args.input.closeBehavior;if(args.input.template){profiles.push({id:'created',name:'办公文件整理',enabled:true,rootIds:args.input.rootIds,monitorEnabled:false,intervalSeconds:60});snapshot.values.defaultProfileId='created';}localStorage.setItem('setup-fixture',JSON.stringify({done,revision}));return{settings:snapshot,profileId:snapshot.values.defaultProfileId,rootId:args.input.rootIds[0]||null};}
   if(cmd==='settings_get')return structuredClone(snapshot);if((entry as any)[cmd])return structuredClone((entry as any)[cmd]);
   if(cmd==='root_list'){if(new URLSearchParams(location.search).has('slow-bootstrap'))await new Promise(r=>setTimeout(r,1000));if(done&&(window as any).failSetupRefresh){(window as any).failSetupRefresh=false;throw Error('模拟保存后列表刷新失败');}return roots;}
   if(cmd==='select_directory'){const root={id:'r',path:'D:/测试资料/中文下载目录',name:'中文下载目录',access:'readOnly'};if(!roots.length)roots.push(root);return root;}
   if(cmd==='profiles_list')return profiles;if(cmd==='rules_list'||cmd==='queue_list'||cmd==='preview_list')return[];
   if(cmd==='drop_pending')return(window as any).deferredInput?{id:'input',paths:['D:/投递/合同.pdf'],authorizationRoots:['D:/投递'],requiresAuthorization:true}:null;
   if(cmd==='scan_latest')return null;if(cmd==='scan_start')return{id:'s',rootId:'r',timestamp:Date.now()/1000,entries:[{path:'',parent:'',name:'中文下载目录',directory:true,size:0,files:0,categories:{},modified:null}],warnings:[],skipped:0,cancelled:false};
   if(cmd==='app_info')return{version:'2.1.0',buildTimestamp:String(Date.now()/1000),executable:'FileFlow.exe',dataDirectory:'test-only',upgradeMode:'保留数据'};
   if(cmd==='attention_summary')return{total:0,urgent:0,monitorAttention:0};if(cmd==='pending_summary')return{discovered:0,ready:0,expired:0};if(cmd==='retention_hold')return;
   throw Error('Onboarding fixture does not allow '+cmd);
  }}});
 },{settings:settingsFixture,entry:entryFixture});
});
test('three setup steps keep a fixed window, show readonly scope and only scan after confirmed save',async({page})=>{
 for(const [width,height] of [[1440,1000],[1000,650]]){
  await page.setViewportSize({width,height});await page.goto('/');await page.getByRole('button',{name:'开始配置',exact:true}).click();const dialog=page.getByRole('dialog',{name:'欢迎使用 FileFlow',exact:true});await expect(dialog).toBeVisible();const initial=await dialog.boundingBox();
  for(let step=0;step<3;step++){
   if(step===0){await dialog.getByRole('button',{name:'添加目录',exact:true}).click();await expect(dialog.locator('.setup-root')).toContainText('只读');}
   if(step===1)await dialog.locator('[data-purpose="office"]').click();
   await expect(dialog.getByRole('region',{name:`首次设置第${step+1}步`,exact:true})).toBeVisible();expect(await dialog.boundingBox()).toEqual(initial);expect(await dialog.locator('.setup-content').evaluate(el=>el.scrollWidth<=el.clientWidth+1)).toBe(true);for(const button of await dialog.locator('.workflow-dialog-actions button').all())await expect(button).toBeInViewport();await page.screenshot({path:`work/setup/step-${step+1}-${width}.png`});if(step<2)await dialog.getByRole('button',{name:'下一步',exact:true}).click();
  }
  await expect(dialog.getByRole('button',{name:'保存并扫描首个目录',exact:true})).toBeDisabled();expect((await page.evaluate(()=>(window as any).setupCalls)).some((c:any)=>c.cmd==='scan_start')).toBe(false);await dialog.getByRole('checkbox').check();await dialog.getByRole('button',{name:'保存并扫描首个目录',exact:true}).click();await expect(dialog).not.toBeVisible();await expect(page.getByText(/扫描完成/)).toBeVisible();const calls=await page.evaluate(()=>(window as any).setupCalls);expect(calls.find((c:any)=>c.cmd==='onboarding_configure').args.input.template).toBe('office');expect(calls.some((c:any)=>['plan_execute','folder_monitor_save','root_permissions'].includes(c.cmd))).toBe(false);await page.evaluate(()=>localStorage.clear());
 }
});
test('skip persists and the wizard can be reopened from settings without changing preferences',async({page})=>{
 await page.goto('/');await page.getByRole('button',{name:'开始配置',exact:true}).click();let dialog=page.getByRole('dialog',{name:'欢迎使用 FileFlow',exact:true});await dialog.getByRole('button',{name:'暂时跳过',exact:true}).click();await page.getByRole('dialog',{name:'暂时跳过设置？',exact:true}).getByRole('button',{name:'跳过并进入应用',exact:true}).click();await page.reload();await expect(dialog).not.toBeVisible();await page.getByRole('button',{name:'设置与授权',exact:true}).click();await page.getByRole('button',{name:'设置分组：帮助与关于',exact:true}).click();await page.getByRole('button',{name:'重新打开首次配置向导',exact:true}).click();await expect(dialog).toBeVisible();expect((await page.evaluate(()=>(window as any).setupCalls)).some((c:any)=>c.cmd==='onboarding_configure')).toBe(false);
});
test('upgrades show a dismissible introduction and preserve the saved preferences',async({page})=>{
 await page.goto('/?upgrade');await expect(page.getByRole('dialog',{name:'欢迎使用 FileFlow',exact:true})).not.toBeVisible();await expect(page.locator('.upgrade-strip')).toContainText('欢迎升级 FileFlow 2.1');await page.getByRole('button',{name:'了解本次更新',exact:true}).click();const dialog=page.getByRole('dialog',{name:'FileFlow 2.1.0 · 更新说明',exact:true});await expect(dialog).toContainText('原有配置');await dialog.getByRole('button',{name:'知道了',exact:true}).click();await expect(page.locator('.upgrade-strip')).not.toBeVisible();expect((await page.evaluate(()=>(window as any).setupCalls)).some((c:any)=>c.cmd==='onboarding_configure')).toBe(false);
});
test('a saved setup with failed refresh retries the result without creating another profile',async({page})=>{
 await page.goto('/');await page.getByRole('button',{name:'开始配置',exact:true}).click();const dialog=page.getByRole('dialog',{name:'欢迎使用 FileFlow',exact:true});await dialog.getByRole('button',{name:'下一步',exact:true}).click();await dialog.locator('[data-purpose="office"]').click();await dialog.getByRole('button',{name:'下一步',exact:true}).click();await dialog.getByRole('checkbox').check();await page.evaluate(()=>(window as any).failSetupRefresh=true);await dialog.getByRole('button',{name:'保存并进入应用',exact:true}).click();await expect(dialog.getByRole('alert')).toContainText('刷新失败');await dialog.getByRole('button',{name:'保存并进入应用',exact:true}).click();await expect(dialog).not.toBeVisible();expect((await page.evaluate(()=>(window as any).setupCalls)).filter((c:any)=>c.cmd==='onboarding_configure')).toHaveLength(1);
});


test('first setup defers an incoming Explorer confirmation until the guide is dismissed',async({page})=>{
 await page.goto('/');await page.evaluate(()=>(window as any).deferredInput=true);await page.getByRole('button',{name:'开始配置',exact:true}).click();const wizard=page.getByRole('dialog',{name:'欢迎使用 FileFlow',exact:true});await expect(wizard).toBeVisible();await page.waitForTimeout(1100);await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();await wizard.getByRole('button',{name:'暂时跳过',exact:true}).click();await page.getByRole('dialog',{name:'暂时跳过设置？',exact:true}).getByRole('button',{name:'跳过并进入应用',exact:true}).click();await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).not.toBeVisible();await page.locator('aside').getByRole('button',{name:/^待处理队列/}).click();await page.getByRole('button',{name:'检查投递',exact:true}).click();await expect(page.getByRole('dialog',{name:'选择整理方案',exact:true})).toBeVisible();expect((await page.evaluate(()=>(window as any).setupCalls)).some((c:any)=>c.cmd==='drop_preview')).toBe(false);
});


test('first welcome waits for a ready workspace and later skips without creating or scanning anything',async({page})=>{
 await page.goto('/?slow-bootstrap');const welcome=page.getByRole('dialog',{name:'FileFlow 已准备就绪',exact:true});await expect(welcome).not.toBeVisible();await expect(welcome).toBeVisible();await expect(welcome.getByRole('button',{name:'开始配置',exact:true})).toBeVisible();await expect(page.getByRole('dialog',{name:'欢迎使用 FileFlow',exact:true})).not.toBeVisible();await page.screenshot({path:'work/setup/first-launch-choice.png'});await welcome.getByRole('button',{name:'稍后再说',exact:true}).click();await expect(welcome).not.toBeVisible();const calls=await page.evaluate(()=>(window as any).setupCalls);expect(calls.some((c:any)=>['onboarding_configure','select_directory','scan_start','plan_execute'].includes(c.cmd))).toBe(false);await page.reload();await expect(welcome).not.toBeVisible();await expect(page.getByRole('dialog',{name:'欢迎使用 FileFlow',exact:true})).not.toBeVisible();
});

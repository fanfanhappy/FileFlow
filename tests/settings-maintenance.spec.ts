import {test,expect} from '@playwright/test';
import {openPickerMetrics} from '../tools/select_geometry.mjs';
import {settingsFixture,installEntryFixture,openPreferences,openMaintenance} from './settings-fixture';
test.use({timezoneId:'Asia/Hong_Kong'});
test.beforeEach(async({page})=>{
 await installEntryFixture(page);
 await page.addInitScript(initial=>{
  let snapshot=structuredClone(initial);let failSave=false;const calls:any[]=[];let backups:any[]=[];let rules:any[]=[];let profiles=[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
  const roots=[{id:'r',name:'测试资料',path:'D:\\测试资料',access:'readWrite'}];
  Object.assign(window,{rejectSettingsSave:(value:boolean)=>{failSave=value;},settingsCalls:calls,readSavedSettings:()=>structuredClone(snapshot),externalSettingsUpdate:()=>{snapshot.revision++;snapshot.values.previewTtlMinutes=25;}});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:any)=>{
   calls.push({cmd,args});
   if(cmd==='desktop_status')return{trayReady:true,monitoringPaused:false,quitting:false,running:2,paused:1,stopped:0,legacy:0,pending:3,error:''};
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='settings_get')return structuredClone(snapshot);
   if(cmd==='settings_set'){if(failSave)throw Error('模拟保存失败');if(args.revision!==snapshot.revision)throw Error('设置已被其他操作更新，请重新加载');if(args.values.previewTtlMinutes<5||args.values.previewTtlMinutes>60)throw Error('新预览有效期应为5至60分钟');snapshot={...snapshot,values:structuredClone(args.values),revision:snapshot.revision+1};return structuredClone(snapshot);}
   if(cmd==='settings_reset'){const groups:Record<string,string[]>={general:['startupPage','defaultProfileId','closeBehavior','desktopNotifications'],scan:['includeSpecial','scanPageSize','previewPageSize','previewTtlMinutes','restoreSnapshot'],safety:['defaultConflict'],monitor:['monitorIntervalSeconds','monitorStableSeconds','monitorRecursive','monitorExcluded'],behavior:['includeSpecial','scanPageSize','previewPageSize','previewTtlMinutes','restoreSnapshot','defaultConflict','monitorIntervalSeconds','monitorStableSeconds','monitorRecursive','monitorExcluded']};const values=structuredClone(args.values);for(const key of groups[args.group])values[key]=(snapshot.defaults as any)[key];return values;}
   if(cmd==='root_list')return roots;if(cmd==='profiles_list')return profiles;if(cmd==='rules_list')return rules;
   if(cmd==='queue_list'||cmd==='preview_list'||cmd==='history_list')return[];
   if(cmd==='scan_latest')return null;
   if(cmd==='scan_start')return{id:'s',rootId:'r',entries:[{path:'',parent:'',name:'测试资料',directory:true,size:0,files:0,modified:null,category:'其他',categories:{}}],timestamp:1796371200,warnings:[],skipped:0,cancelled:false};
   if(cmd==='scan_progress')return null;
   if(cmd==='app_info')return{version:'1.8.8',buildTimestamp:'1796371200',executable:'D:\\FileFlow.exe',dataDirectory:'D:\\data',upgradeMode:'手动升级'};
   if(cmd==='shell_status')return{installed:false,needsUpdate:false,command:null};
   if(cmd==='authorization_overview')return roots.map(root=>({root,profiles:[],monitors:[],rules:[],pendingBatches:0,historyBatches:0,queuedTasks:0,scanCount:0,lastScanAt:null,unused:true,token:'t'}));
   if(cmd==='authorization_probe')return{state:'available',message:'可访问',driveType:'local',availableBytes:10000,totalBytes:20000,checkedAt:1796371200};
   if(cmd==='folder_monitor_list'||cmd==='folder_monitor_latest_runs')return[];
   if(cmd==='maintenance_overview')return{databaseBytes:524288,databaseWalBytes:8192,schemaVersion:9,historyBatches:14,pendingPreviews:2,scanSnapshots:7,profiles:profiles.length,rules:rules.length,profileBackups:3,monitors:0,backups:structuredClone(backups),backupIssues:0,backupListLimited:false};
   if(cmd==='maintenance_backup'){backups.unshift({id:'local',createdAt:1796371200,bytes:1234,profiles:1,rules:2});return'local';}
   if(cmd==='maintenance_export')return true;
   if(cmd==='maintenance_prepare_restore')return{ticket:'ticket',createdAt:1796371200,version:'1.8.8',profileNames:['办公归档备份'],ruleCount:2};
   if(cmd==='maintenance_discard_restore')return;
   if(cmd==='maintenance_restore'){if(!args.confirmed)throw Error('需确认');profiles.push({id:'restored',name:'办公归档备份（恢复）',enabled:false,rootIds:[],monitorEnabled:false,intervalSeconds:60});return{profileIds:['restored'],suggestedSettings:{...snapshot.defaults,previewTtlMinutes:20}};}
   if(cmd==='maintenance_areas')return[{kind:'overwrite',state:'ready',bytes:5120,files:2,message:'只读统计，不提供清空操作'},{kind:'recycle',state:'ready',bytes:10240,files:3,message:'只读统计，不提供清空操作'},{kind:'duplicates',state:'absent',bytes:0,files:0,message:'尚未创建'}];
   if(cmd==='maintenance_open')return;
   if(cmd==='profile_backups'||cmd==='profile_templates')return[];
   throw Error('Unexpected settings command '+cmd);
  }}});
 },settingsFixture);
 await page.goto('/');await page.getByRole('button',{name:'设置与授权',exact:true}).click();
});

test('search locates settings, drafts survive groups and navigation requires a decision',async({page})=>{
 await page.getByRole('textbox',{name:'搜索全部设置'}).fill('隐藏文件');await page.getByRole('button',{name:'默认包含隐藏和系统项 常规与默认',exact:true}).click();
 await page.getByRole('checkbox',{name:'默认包含隐藏和系统项',exact:true}).check();
 await expect.poll(()=>page.evaluate(()=>(window as any).readSavedSettings().values.includeSpecial)).toBe(true);
 await openPreferences(page);await page.getByRole('spinbutton',{name:'新监控默认稳定时间（秒）',exact:true}).fill('75');
 await page.getByRole('spinbutton',{name:'新监控默认稳定时间（秒）',exact:true}).blur();
 await expect.poll(()=>page.evaluate(()=>(window as any).readSavedSettings().values.monitorStableSeconds)).toBe(75);
 await page.getByRole('button',{name:'恢复常规默认值',exact:true}).click();await expect(page.getByRole('spinbutton',{name:'新监控默认稳定时间（秒）',exact:true})).toHaveValue('30');
 await expect.poll(()=>page.evaluate(()=>(window as any).readSavedSettings().values.monitorStableSeconds)).toBe(30);
});

test('invalid and conflicting saves preserve the draft and reload needs explicit discard',async({page})=>{
 await openPreferences(page);const ttl=page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true});await ttl.fill('4');
 await page.locator('aside').getByRole('button',{name:/^历史与恢复/}).click();await page.getByRole('dialog',{name:'全局设置尚未保存',exact:true}).getByRole('button',{name:'保存并离开',exact:true}).click();
 await expect(page.locator('#error-previewTtlMinutes')).toContainText('5–60');await expect(ttl).toHaveValue('4');await ttl.fill('10');
 await page.evaluate(()=>(window as any).externalSettingsUpdate());await page.getByRole('button',{name:'立即保存',exact:true}).click();await expect(page.getByRole('alert')).toContainText('重新加载');await expect(ttl).toHaveValue('10');
 await page.locator('.settings-header-more>summary').click();await page.getByRole('button',{name:'重新加载设置',exact:true}).click();const confirm=page.getByRole('dialog',{name:'重新加载已保存设置',exact:true});await confirm.getByRole('button',{name:'保留当前',exact:true}).click();await expect(ttl).toHaveValue('10');
 await page.locator('.settings-header-more>summary').click();await page.getByRole('button',{name:'重新加载设置',exact:true}).click();await confirm.getByRole('button',{name:'放弃并重新加载',exact:true}).click();await expect(ttl).toHaveValue('25');await expect(page.locator('.settings-savebar')).not.toBeVisible();
});

test('saved defaults are consumed by scan, new rule and new monitor without modifying existing data',async({page})=>{
 await openPreferences(page);await page.getByRole('checkbox',{name:'默认包含隐藏和系统项',exact:true}).check();await page.getByRole('checkbox',{name:'恢复上次扫描快照',exact:true}).uncheck();
 await page.getByRole('combobox',{name:'新规则默认冲突策略',exact:true}).selectOption('autoRename');
 await page.getByRole('spinbutton',{name:'新监控默认扫描间隔（秒）',exact:true}).fill('80');await page.getByRole('textbox',{name:'新监控默认排除目录',exact:true}).fill('临时\n备份');await page.getByRole('textbox',{name:'新监控默认排除目录',exact:true}).blur();await expect(page.locator('.settings-savebar')).not.toBeVisible();
 await page.locator('aside').getByRole('button',{name:/^测试资料/}).click();await page.getByRole('tab',{name:'文件'}).click();await page.getByRole('button',{name:'扫描',exact:true}).click();
 const calls=await page.evaluate(()=>(window as any).settingsCalls);expect(calls.find((c:any)=>c.cmd==='scan_start').args.includeSpecial).toBe(true);expect(calls.some((c:any)=>c.cmd==='scan_latest')).toBe(false);
 await page.getByRole('tab',{name:'整理规则'}).click();await page.getByRole('button',{name:'新建规则',exact:true}).click();const rule=page.getByRole('dialog',{name:'编辑规则',exact:true});await expect(rule.getByRole('combobox',{name:'目标冲突',exact:true})).toHaveValue('autoRename');await rule.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await page.locator('aside').getByRole('button',{name:/^文件夹监控/}).click();await page.getByRole('button',{name:'新建监控',exact:true}).click();const monitor=page.getByRole('dialog',{name:'设置文件夹监控',exact:true});await monitor.getByText('高级：扫描与文件稳定时间',{exact:true}).click();await expect(monitor.getByRole('spinbutton',{name:'定期扫描间隔（秒）',exact:true})).toHaveValue('80');await expect(monitor.getByRole('textbox',{name:/排除目录/})).toHaveValue('临时\n备份');
});

test('maintenance backup, safe restore, draft defaults and area statistics are separate from execution',async({page})=>{
 await page.getByRole('button',{name:'设置分组：备份与数据空间',exact:true}).click();await page.getByRole('button',{name:'立即备份配置',exact:true}).click();await page.locator('.backup-history>summary').click();await expect(page.getByRole('button',{name:'检查并恢复',exact:true})).toBeVisible();
 await page.getByRole('button',{name:'检查并恢复',exact:true}).click();const restore=page.getByRole('dialog',{name:'确认恢复配置副本',exact:true});await expect(restore.getByRole('button',{name:'确认恢复为新方案',exact:true})).toBeDisabled();
 await restore.getByRole('checkbox',{name:/同时恢复备份中的全局默认值/}).check();await restore.getByRole('checkbox',{name:/我确认恢复为停用的新方案/}).check();await restore.getByRole('button',{name:'确认恢复为新方案',exact:true}).click();await expect(restore).not.toBeVisible();
 await expect.poll(()=>page.evaluate(()=>(window as any).readSavedSettings().values.previewTtlMinutes)).toBe(20);
 const areaRoot=page.getByRole('combobox',{name:'维护统计授权目录',exact:true});await areaRoot.click();expect((await openPickerMetrics(page)).rect.bottom).toBeLessThanOrEqual(page.viewportSize()!.height);await page.keyboard.press('Escape');
 await page.getByRole('button',{name:'统计此目录空间',exact:true}).click();await expect(page.getByText('10 KB',{exact:true})).toBeVisible();await expect(page.getByRole('button',{name:/清空|永久删除/})).toHaveCount(0);
 await page.getByRole('button',{name:'设置分组：帮助与关于',exact:true}).click();await page.getByRole('button',{name:'导出脱敏诊断报告',exact:true}).click();const calls=await page.evaluate(()=>(window as any).settingsCalls);expect(calls.some((c:any)=>['plan_execute','batch_undo','root_permissions','authorization_change'].includes(c.cmd))).toBe(false);
});

test('global forms, search, save bar and maintenance fit wide and compact settings workspaces',async({page})=>{
 for(const [size,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){
  await page.setViewportSize({width,height});
  await openPreferences(page);await page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true}).fill('4');await expect(page.getByRole('button',{name:'立即保存',exact:true})).toBeInViewport();
  expect(await page.locator('.settings-controller').evaluate(el=>el.scrollWidth<=el.clientWidth)).toBe(true);await page.screenshot({path:`work/settings-center/defaults-${size}.png`,fullPage:true});await page.getByRole('button',{name:'放弃修改',exact:true}).click();
  await page.getByRole('button',{name:'设置分组：备份与数据空间',exact:true}).click();await expect(page.locator('.retention-flat-bar')).toBeVisible();await page.screenshot({path:`work/settings-center/maintenance-${size}.png`,fullPage:true});
  await page.locator('#setting-configurationBackups').scrollIntoViewIfNeeded();await page.screenshot({path:`work/settings-center/maintenance-actions-${size}.png`,fullPage:true});
 }
});


test('configuration backup pages load metadata first and validate only the chosen restore',async({page})=>{
 await page.evaluate(()=>{const api=(window as any).__TAURI_INTERNALS__,old=api.invoke;const entries=Array.from({length:25},(_,i)=>({id:'backup-'+i,createdAt:Date.now()/1000-i*60,bytes:1000,profiles:0,rules:0,validated:false}));api.invoke=async(cmd:string,args:any)=>{if(cmd==='maintenance_overview')return{...await old(cmd,args),backups:entries.slice(0,20),backupTotal:25};if(cmd==='maintenance_backups')return{items:entries.slice(args.offset,args.offset+20),total:25,offset:args.offset,limited:false};if(cmd==='maintenance_prepare_restore')(window as any).chosenRestore=args.id;return old(cmd,args);};});
 await page.getByRole('button',{name:'设置与授权',exact:true}).click();await page.getByRole('button',{name:'设置分组：备份与数据空间',exact:true}).click();await page.locator('.backup-history>summary').click();await expect(page.locator('.configuration-backup-list>article')).toHaveCount(20);expect(await page.evaluate(()=>(window as any).chosenRestore)).toBeUndefined();await page.getByRole('button',{name:'下一页备份',exact:true}).click();await expect(page.locator('.configuration-backup-list>article')).toHaveCount(5);await page.locator('.configuration-backup-list>article').first().getByRole('button',{name:'检查并恢复',exact:true}).click();await expect(page.getByRole('dialog',{name:'确认恢复配置副本',exact:true})).toBeVisible();expect(await page.evaluate(()=>(window as any).chosenRestore)).toBe('backup-20');
});

test('settings landing pages prioritize tasks, expose six honest destinations and keep advanced controls closed',async({page})=>{
 const nav=page.getByRole('navigation',{name:'设置分组',exact:true});await expect(nav.getByRole('button')).toHaveText(['常规与默认','目录与权限','系统右键与入口','备份与数据空间','帮助与关于']);
 await expect(page.locator('.settings-main-head').getByRole('button',{name:/添加目录|重新加载/})).toHaveCount(0);
 for(const [size,width,height] of [['wide',1440,1000],['compact',1000,650]] as const){
  await page.setViewportSize({width,height});await page.getByRole('button',{name:'设置分组：常规与默认',exact:true}).click();await expect(page.locator('.global-setting-row:visible')).toHaveCount(9);await expect(page.getByRole('spinbutton',{name:'新监控默认稳定时间（秒）'})).not.toBeVisible();await page.screenshot({path:`work/settings-center/general-home-${size}.png`});
  await page.getByRole('button',{name:'设置分组：备份与数据空间',exact:true}).click();await expect(page.getByRole('button',{name:'立即备份配置',exact:true})).toBeInViewport();await expect(page.getByRole('button',{name:'保存保留规则'})).not.toBeVisible();await expect(page.locator('.workflow-pager:visible')).toHaveCount(0);await page.screenshot({path:`work/settings-center/maintenance-home-${size}.png`});
  await page.getByRole('button',{name:'设置分组：系统右键与入口',exact:true}).click();await expect(page.getByRole('button',{name:'安装发送到入口',exact:true})).toBeInViewport();await expect(page.getByRole('button',{name:'更新已安装入口…',exact:true})).toHaveCount(0);await page.screenshot({path:`work/settings-center/entries-home-${size}.png`});
  await page.getByRole('button',{name:'设置分组：目录与权限',exact:true}).click();await expect(page.getByRole('checkbox',{name:/选择授权目录：/})).toHaveCount(0);await expect(page.locator('.auth-access')).toBeVisible();await expect(page.getByRole('button',{name:'添加目录',exact:true})).toBeInViewport();
 }
 const search=page.getByRole('textbox',{name:'搜索全部设置',exact:true});
 await search.fill('稳定');await page.locator('.settings-search-results>button').filter({hasText:'新监控默认稳定时间'}).click();await expect(page.getByRole('spinbutton',{name:'新监控默认稳定时间（秒）'})).toBeFocused();
 await search.fill('暂存');await page.locator('.settings-search-results>button').filter({hasText:'文件暂存与隔离空间'}).click();await expect(page.getByRole('button',{name:'统计此目录空间',exact:true})).toBeVisible();
 await expect(page.getByRole('button',{name:/清空|永久删除/})).toHaveCount(0);
});

test('search opens the actual retention editor and technical disclosure without misleading capabilities',async({page})=>{
 const search=page.getByRole('textbox',{name:'搜索全部设置',exact:true});await search.fill('保留天数');await page.locator('.settings-search-results>button').filter({hasText:'自定义保留规则'}).click();const policy=page.getByRole('dialog',{name:'自定义保留规则',exact:true});await expect(policy).toBeVisible();await expect(page.locator('.settings-savebar')).not.toBeVisible();await policy.getByRole('button',{name:'取消',exact:true}).click();
 await search.fill('exe');await page.locator('.settings-search-results>button').filter({hasText:'版本与运行信息'}).click();await expect(page.locator('#setting-runtimeInfo')).toHaveAttribute('open','');await expect(page.getByText('D:\\FileFlow.exe',{exact:true})).toBeVisible();
});

test('an invalid numeric draft does not block another preference and never shows all-saved feedback',async({page})=>{
 await openPreferences(page);const ttl=page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true});await ttl.fill('4');await ttl.blur();
 await expect(page.locator('#error-previewTtlMinutes')).toContainText('5–60');
 await page.getByRole('checkbox',{name:'默认包含隐藏和系统项',exact:true}).check();
 await expect.poll(()=>page.evaluate(()=>(window as any).readSavedSettings().values.includeSpecial)).toBe(true);
 expect(await page.evaluate(()=>(window as any).readSavedSettings().values.previewTtlMinutes)).toBe(15);
 await expect(ttl).toHaveValue('4');await expect(page.locator('.settings-autosaved-pill')).not.toBeVisible();
 await ttl.fill('22');await ttl.blur();await expect.poll(()=>page.evaluate(()=>(window as any).readSavedSettings().values.previewTtlMinutes)).toBe(22);
 await expect(page.locator('.settings-savebar')).not.toBeVisible();
});
test('a failed autosave retains input and retries without overwriting unrelated saved preferences',async({page})=>{
 await openPreferences(page);await page.evaluate(()=>(window as any).rejectSettingsSave(true));
 const ttl=page.getByRole('spinbutton',{name:'新预览有效期（分钟）',exact:true});await ttl.fill('23');await ttl.blur();
 await expect(page.locator('.settings-group-content>.error')).toContainText('输入已保留');await expect(ttl).toHaveValue('23');
 expect(await page.evaluate(()=>(window as any).readSavedSettings().values.previewTtlMinutes)).toBe(15);
 await page.evaluate(()=>(window as any).rejectSettingsSave(false));await page.getByRole('button',{name:'立即保存',exact:true}).click();
 await expect.poll(()=>page.evaluate(()=>(window as any).readSavedSettings().values.previewTtlMinutes)).toBe(23);
});

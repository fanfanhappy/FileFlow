import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';

test.beforeEach(async({page})=>{await installSettingsFixture(page);});

test('Route A: large-file view with virtual scroll, nested condition group + live sample debug, duplicate preferred dir, and notification setting',async({page})=>{
 await page.addInitScript(()=>{
  window.localStorage.setItem('fileflow.themeMode','light');
  const roots=[{id:'r1',name:'工作盘',path:'D:\\Work',access:'readWrite'}];
  const entries:any[]=[
   {path:'',parent:'',name:'工作盘',extension:'',directory:true,size:500000000,files:180,modified:1796260000,readonly:false,category:'其他',categories:{'视频':300000000,'文档':200000000}},
   {path:'归档',parent:'',name:'归档',extension:'',directory:true,size:200000000,files:90,modified:1796260000,readonly:false,category:'文档',categories:{'文档':200000000}},
   {path:'归档/4K_演示视频.mp4',parent:'归档',name:'4K_演示视频.mp4',extension:'mp4',directory:false,size:300000000,files:1,modified:1796260000,readonly:false,category:'视频',categories:{'视频':300000000}},
  ];
  for(let i=0;i<180;i++){
   entries.push({path:`归档/doc_${i}.pdf`,parent:'归档',name:`doc_${i}.pdf`,extension:'pdf',directory:false,size:1000+i*10,files:1,modified:1796260000,readonly:false,category:'文档',categories:{'文档':1000+i*10}});
  }
  const scan={id:'s1',rootId:'r1',timestamp:1796260000,cancelled:false,skipped:0,warnings:[],entries};
  const rules=[{id:'rule1',name:'财务归档',enabled:true,priority:100,condition:{type:'extension',value:'pdf'},targetFolder:'财务',renameTemplate:'{stem}.{ext}',profileId:'default',action:'move'}];
  const dup={
   id:'d1',rootId:'r1',createdAt:1796260000,cancelled:false,
   groups:[{hash:'h1',size:4096000,files:[{path:'下载/合同.pdf'},{path:'归档/合同.pdf'}]}],
   total:1,offset:0,reclaimableBytes:4096000,warnings:[],filesHashed:2,bytesHashed:8192000
  };
  let settings=structuredClone((window as any).fileflowSettingsFixture);
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:()=>{}}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{
   transformCallback:()=>1,
   metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{
    if(cmd==='plugin:event|listen'||cmd==='plugin:event|unlisten')return 1;
    if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
    if(cmd==='settings_get')return structuredClone(settings);
    if(cmd==='settings_set'){settings={...settings,values:structuredClone(args.values),revision:settings.revision+1};return structuredClone(settings);}
    if(cmd==='app_info')return{version:'4.3.0',buildTimestamp:'1796260000',executable:'D:\\FileFlow.exe',dataDirectory:'D:\\Data',upgradeMode:'installer'};
    if(cmd==='onboarding_status')return{needsSetup:false,showUpgrade:false,version:'4.3.0',revision:1};
    if(cmd==='root_list')return roots;
    if(cmd==='profiles_list')return[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
    if(cmd==='rules_list')return rules;
    if(cmd==='scan_latest')return scan;
    if(cmd==='rule_sample_files')return['归档/4K_演示视频.mp4','归档/doc_0.pdf'];
    if(cmd==='rule_template_preview')return{target:'财务/季度报告.pdf',warnings:[]};
    if(cmd==='rule_inspect_sample'){
     const isPdf=String(args.relativePath||'').endsWith('.pdf');
     const c=args.rule?.condition;
     if(c?.type==='all'){
      return{condition:JSON.stringify(c),matched:isPdf,outcome:isPdf?'matched':'unmatched',hint:'',actual:'测试样本',children:[
       {condition:JSON.stringify(c.conditions[0]),matched:isPdf,outcome:isPdf?'matched':'unmatched',hint:isPdf?'.pdf':'.mp4',actual:'扩展名',children:[]},
       {condition:JSON.stringify(c.conditions[1]),matched:isPdf,outcome:isPdf?'matched':'unmatched',hint:'',actual:'子组',children:[{condition:JSON.stringify(c.conditions[1].conditions[0]),matched:isPdf,outcome:isPdf?'matched':'unmatched',hint:isPdf?'.pdf':'.mp4',actual:'子项',children:[]}]}
      ]};
     }
     return{condition:JSON.stringify(c),matched:isPdf,outcome:isPdf?'matched':'unmatched',hint:isPdf?'.pdf':'.mp4',actual:'单条件样本',children:[]};
    }
    if(cmd==='duplicates_latest'||cmd==='duplicates_page')return dup;
    if(cmd==='folder_monitor_list'||cmd==='folder_monitor_latest_runs'||cmd==='folder_monitor_attention'||cmd==='preview_list'||cmd==='drop_list')return[];
    if(cmd==='queue_list'||cmd==='exception_list'||cmd==='history_list')return{items:[],total:0};
    if(cmd==='pending_summary')return{discovered:0,ready:0,expired:0};
    if(cmd==='attention_summary')return{total:0,urgent:0,monitorAttention:0};
    if(cmd==='desktop_status'||cmd==='background_status')return{monitoringPaused:false,paused:false,trayAvailable:true};
    if(cmd==='shell_status')return{installed:false,needsUpdate:false,command:null};
    if(cmd==='autostart_status')return false;
    return null;
   }
  }});
 });

 await page.goto('/');
 // Select root from quick-pick card
 await page.locator('.lh-empty-root-row').first().click();
 await expect(page.getByRole('button',{name:'大文件',exact:true})).toBeVisible();

 // 1. Switch to Large-File view & verify rank #1 is 4K_演示视频.mp4 + virtualized DOM count << 181
 await page.getByRole('button',{name:'大文件',exact:true}).click();
 await expect(page.locator('.file-table tbody tr:not(.lh-vspacer)').first()).toContainText('4K_演示视频.mp4');
 await expect(page.locator('.file-table tbody tr:not(.lh-vspacer)').first()).toContainText('#1');
 const domRows=await page.locator('.file-table tbody tr:not(.lh-vspacer)').count();
 expect(domRows).toBeLessThan(90);

 // 2. Rules: open rule editor, add nested condition group, select live sample & see green/red live pills
 await page.locator('.lh-workspace-tabs').getByRole('tab',{name:'整理规则'}).click();
 await page.getByRole('button',{name:/编辑规则：财务归档/}).click();
 await page.getByRole('button',{name:'+ 条件组',exact:true}).click();
 await expect(page.locator('.lh-cond-node.is-group[data-depth="1"]')).toBeVisible();
 await page.getByLabel('单文件命中检查',{exact:true}).selectOption('归档/4K_演示视频.mp4');
 await expect(page.locator('.lh-re-sample-chip')).toContainText('4K_演示视频.mp4');
 await expect(page.locator('.lh-cond-live-badge.is-unmatched').first()).toContainText('不命中');
 await page.getByLabel('单文件命中检查',{exact:true}).selectOption('归档/doc_0.pdf');
 await expect(page.locator('.lh-cond-live-badge.is-matched').first()).toContainText('命中');
 await page.getByRole('button',{name:'关闭编辑'}).click();

 // 3. Duplicates: switch keep preference to 指定目录优先保留 -> choose 归档 -> verify 归档/合同.pdf becomes index 0 (建议保留原件)
 await page.locator('.lh-workspace-tabs').getByRole('tab',{name:'查重'}).click();
 await page.getByLabel('查重保留偏好').selectOption('preferDir');
 const dirSelect=page.getByLabel('优先保留的目录');
 await expect(dirSelect).toBeVisible();
 await dirSelect.selectOption('归档');
 const firstDupRow=page.locator('.duplicate-file-table tbody tr').first();
 await expect(firstDupRow).toContainText('归档/合同.pdf');
 await expect(firstDupRow).toContainText(/建议保留/);

 // 4. Settings: verify desktopNotifications checkbox exists and toggles cleanly
 await page.locator('aside').getByRole('button',{name:/设置与授权/}).click();
 const notifyBox=page.locator('#control-desktopNotifications');
 await expect(notifyBox).toBeChecked();
 await notifyBox.click();
 await expect(notifyBox).not.toBeChecked();
});

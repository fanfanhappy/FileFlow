import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';

test('one-off scope is explicit and duplicate keep preference survives pagination',async({page})=>{
 await installSettingsFixture(page);
 await page.addInitScript(()=>{
  const roots=[{id:'r1',name:'工作盘',path:'D:\Work',access:'readWrite'}];
  const entries=[
   {path:'',parent:'',name:'工作盘',extension:'',directory:true,size:30,files:2,modified:1796260000,readonly:false,category:'其他',categories:{'文档':30}},
   {path:'a.pdf',parent:'',name:'a.pdf',extension:'pdf',directory:false,size:20,files:1,modified:1796260000,readonly:false,category:'文档',categories:{'文档':20}},
   {path:'b.pdf',parent:'',name:'b.pdf',extension:'pdf',directory:false,size:10,files:1,modified:1796260000,readonly:false,category:'文档',categories:{'文档':10}}
  ];
  const scan={id:'s1',rootId:'r1',timestamp:1796260000,cancelled:false,skipped:0,warnings:[],entries};
  const report=(offset:number)=>({id:'d1',rootId:'r1',createdAt:1796260000,cancelled:false,total:51,offset,reclaimableBytes:20,warnings:[],filesHashed:4,bytesHashed:40,protection:{revision:1,managed:['originals'],prefixes:['originals']},
   groups:[{hash:offset?'h2':'h1',size:10,files:offset?[{path:'other/a.pdf'},{path:'other/b.pdf'}]:[{path:'downloads/a.pdf'},{path:'originals/a.pdf'}]}]});
  const calls:any[]=[];(window as any).manualCalls=calls;
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_EVENT_PLUGIN_INTERNALS__',{value:{unregisterListener:()=>{}}});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{
   transformCallback:()=>1,metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
   invoke:async(cmd:string,args:any)=>{
    calls.push({cmd,args});
    if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
    if(cmd==='onboarding_status')return{needsSetup:false,showUpgrade:false,version:'4.3.1',revision:1};
    if(cmd==='root_list')return roots;
    if(cmd==='profiles_list')return[{id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60}];
    if(cmd==='scan_latest')return scan;
    if(cmd==='duplicates_latest'||cmd==='duplicates_page')return report(args?.offset||0);
    if(cmd==='one_off_preview')return{batch:{id:'manual',rootId:'r1',profileId:'__fileflow_one_off__',profileName:'一次性整理',scanId:'s1',createdAt:1796260000,expiresAt:9999999999,status:'preview',token:'token',oneOff:true},rows:[],counts:{},total:0,offset:0};
    if(cmd==='pending_summary')return{discovered:0,ready:0,expired:0};
    if(cmd==='attention_summary')return{total:0,urgent:0,monitorAttention:0};
    if(cmd==='queue_list'||cmd==='exception_list'||cmd==='history_list')return{items:[],total:0};
    if(cmd==='desktop_status'||cmd==='background_status')return{monitoringPaused:false,paused:false,trayAvailable:true};
    if(['rules_list','folder_monitor_list','folder_monitor_latest_runs','folder_monitor_attention','preview_list','drop_list'].includes(cmd))return[];
    return null;
   }
  }});
 });
 await page.goto('/');
 await page.locator('.lh-empty-root-row').first().click();
 await page.getByText('a.pdf',{exact:true}).click();
 await page.getByText('b.pdf',{exact:true}).click({modifiers:['Control']});
 await page.getByRole('button',{name:'整理所选 2 项…',exact:true}).click();
 const modal=page.getByRole('dialog',{name:'一次性整理'});
 await expect(modal.getByText(/已选择 2 项/)).toBeVisible();
 await modal.getByRole('button',{name:'生成预览'}).click();
 await expect.poll(()=>page.evaluate(()=> (window as any).manualCalls.find((x:any)=>x.cmd==='one_off_preview')?.args.request.paths)).toEqual(['a.pdf','b.pdf']);
 expect(await page.evaluate(()=> (window as any).manualCalls.some((x:any)=>x.cmd==='plan_execute'||x.cmd==='rule_save'))).toBe(false);
 await page.locator('.lh-workspace-tabs').getByRole('tab',{name:'查重'}).click();
 await expect(page.getByRole('checkbox',{name:'隔离 originals/a.pdf'})).toBeDisabled();
 await page.getByLabel('查重保留偏好').selectOption('preferDir');
 await page.getByLabel('优先保留的目录').selectOption('originals');
 await page.getByRole('button',{name:'下一页'}).click();
 await expect(page.getByRole('checkbox',{name:'隔离 other/a.pdf'})).toBeVisible();
 await expect(page.getByLabel('优先保留的目录')).toHaveValue('originals');
 await page.getByRole('button',{name:'上一页'}).click();
 await expect(page.getByRole('checkbox',{name:'隔离 originals/a.pdf'})).toBeDisabled();
});

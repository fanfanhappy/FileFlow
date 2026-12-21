import {test,expect} from '@playwright/test';
import {installSettingsFixture} from './settings-fixture';
test.beforeEach(async({page})=>{await installSettingsFixture(page);});
test('desktop shell, scanner hierarchy, rule saving and preview require explicit execution',async({page})=>{
 await page.addInitScript(()=>{
  const root={id:'fixture',path:'D:\\FileFlow 测试',name:'FileFlow 测试'};
  const file={path:'资料\\report.pdf',parent:'资料',name:'report.pdf',extension:'pdf',directory:false,size:1024,files:1,modified:1796260000,readonly:false,category:'文档',categories:{文档:1024}};
  const folder={...file,path:'资料',parent:'',name:'资料',directory:true};
  const scan={id:'scan',rootId:'fixture',entries:[{...folder,path:'',name:root.name},folder,file],warnings:[],skipped:0,cancelled:false,timestamp:1796260000};
  const rules:unknown[]=[];const profiles=[{id:'default',name:'默认方案',rootIds:[] as string[],monitorEnabled:false,intervalSeconds:60}];
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:Record<string,any>)=>{
   if(['dropzone_status','sendto_status','modern_menu_status'].includes(cmd))return structuredClone((window as any).fileflowEntryFixture[cmd]);
   if(cmd==='preview_blocked_write_roots')return [];if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='preview_list')return[];if(cmd==='duplicates_latest')return null;switch(cmd){case 'profiles_list':return profiles;case 'profile_make_dedicated':profiles.push({id:'dedicated',name:args.name,rootIds:[args.rootId],monitorEnabled:false,intervalSeconds:60});return 'dedicated';case 'root_list':return[root];case 'rules_list':return rules;case 'scan_latest':case 'scan_start':return scan;case 'rule_save':rules.push(args.rule);return;case 'preview_create':return{batch:{id:'batch',rootId:'fixture',profileId:args.profileId,profileName:'文件夹规则',status:'preview',token:'token'},rows:[{id:'op',source:file.path,target:'文档归档\\report.pdf',targetRootName:root.name,rule:'PDF 文档归档',state:'blocked',action:'move',matchedRules:['PDF 文档归档'],reasons:['目标目录只有只读权限']}],counts:{blocked:1},total:1,offset:0};default:throw new Error('Unexpected command: '+cmd);}
  }}});
 });
 await page.goto('/');await page.locator('aside').getByRole('button',{name:/^FileFlow 测试/}).click();await page.getByRole('tab',{name:'文件',exact:true}).click();
 await expect(page.getByText('资料',{exact:true})).toBeVisible();
 await expect(page.getByText('report.pdf',{exact:true})).toHaveCount(0);
 await page.getByRole('button',{name:'展开',exact:true}).click();
 await expect(page.getByText('report.pdf',{exact:true})).toBeVisible();
 await page.screenshot({path:'work/scanner.png',fullPage:true});
 await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 await page.getByRole('button',{name:'新建规则',exact:true}).click();
 await page.getByLabel('规则名称',{exact:true}).fill('PDF 文档归档');
 await page.getByRole('button',{name:'验证并保存'}).click();
 await expect(page.getByRole('dialog',{name:'编辑规则',exact:true})).toHaveCount(0);
 await expect(page.locator('.rules-grid')).toContainText('PDF 文档归档');
 await page.screenshot({path:'work/rules-cards.png',fullPage:true});
 await page.setViewportSize({width:1000,height:650});
 await page.screenshot({path:'work/rules-cards-compact.png',fullPage:true});
 await page.setViewportSize({width:1380,height:810});
 await page.getByRole('tab',{name:/^整理预览/}).click();
 await page.getByRole('button',{name:'生成预览'}).click();
 await expect(page.getByText('文档归档\\report.pdf',{exact:true})).toBeVisible();
 await expect(page.getByRole('button',{name:'执行所选 0 项',exact:true})).toBeDisabled();
 await page.getByRole('tab',{name:'查重',exact:true}).click();
 await expect(page.getByRole('button',{name:'开始检测',exact:true})).toBeEnabled();
});

test('rule cards preserve independent drafts, save independently and keep JSON errors local',async({page})=>{
 await page.addInitScript(()=>{
  let rules=['文档归档','图片归档','研究资料'].map((name,i)=>({id:`rule-${i}`,name,enabled:true,priority:100-i,condition:{type:'extension',value:'pdf'},targetFolder:name,renameTemplate:'{stem}.{ext}'}));
  if(sessionStorage.getItem('reverseRuleOrder')==='yes')rules.reverse();
  const saves:string[]=[];
  Object.assign(window,{savedRuleIds:saves});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:Record<string,any>)=>{
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='preview_list')return[];if(cmd==='duplicates_latest')return null;
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='root_list')return[];
   if(cmd==='rules_list')return structuredClone(rules);
   if(cmd==='rule_save'){if(args.rule.targetFolder==='../outside')throw Error('目标必须为授权目录内的相对文件夹');rules=[...rules.filter(r=>r.id!==args.rule.id),args.rule].sort((a,b)=>a.id.localeCompare(b.id));saves.push(args.rule.id);return;}
   if(cmd==='rule_delete'){rules=rules.filter(r=>r.id!==args.id);return;}
   throw Error('unexpected command '+cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 const cards=page.locator('.compact-rule-card');
 const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await expect(cards).toHaveCount(3);
 const originalColors=await cards.evaluateAll(items=>items.map(item=>item.getAttribute('data-tone')));
 expect(new Set(originalColors).size).toBe(3);
 const colorIdentity=await cards.evaluateAll(items=>Object.fromEntries(items.map(item=>[item.getAttribute('data-rule-id'),item.getAttribute('data-tone')])));
 await expect(editor).toHaveCount(0);
 await expect(page.getByLabel('规则名称',{exact:true}).first()).not.toBeVisible();
 await cards.nth(0).getByRole('button',{name:/^编辑规则/}).click();
 await editor.getByLabel('规则名称',{exact:true}).fill('文档归档（未保存）');
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await cards.nth(1).getByRole('button',{name:/^编辑规则/}).click();
 await editor.getByLabel('目标文件夹',{exact:true}).fill('图片/新归档');
 await editor.getByRole('button',{name:'验证并保存'}).click();
 await expect(editor).toHaveCount(0);
 expect(await cards.evaluateAll(items=>items.map(item=>item.getAttribute('data-tone')))).toEqual(originalColors);
 expect(await page.evaluate(()=>(window as unknown as {savedRuleIds:string[]}).savedRuleIds)).toEqual(['rule-1']);
 await expect(cards.nth(0)).toContainText('文档归档（未保存）');
 await page.getByRole('tab',{name:'文件',exact:true}).click();
 await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 await cards.nth(0).getByRole('button',{name:/^编辑规则/}).click();
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('文档归档（未保存）');
 await page.keyboard.press('Escape');
 await expect(editor).toHaveCount(0);
 await expect(cards.nth(0).getByRole('button',{name:/^编辑规则/})).toBeFocused();
 await cards.nth(2).getByRole('button',{name:/^编辑规则/}).click();
 await editor.getByRole('button',{name:'高级 JSON',exact:true}).click();
 const original=JSON.parse(await editor.getByRole('textbox',{name:'规则JSON'}).inputValue());
 await editor.getByRole('textbox',{name:'规则JSON'}).fill('{broken');
 await editor.getByRole('button',{name:'验证并保存'}).click();
 await expect(editor.getByRole('alert')).toBeVisible();
 await editor.getByRole('textbox',{name:'规则JSON'}).fill(JSON.stringify({...original,name:'研究资料（JSON）'},null,2));
 await editor.getByRole('button',{name:'可视化',exact:true}).click();
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('研究资料（JSON）');
 await editor.getByLabel('目标文件夹',{exact:true}).fill('../outside');
 await editor.getByRole('button',{name:'验证并保存'}).click();
 await expect(editor.getByRole('alert')).toContainText('授权目录');
 await editor.getByLabel('目标文件夹',{exact:true}).fill('研究资料');
 await page.screenshot({path:'work/rule-dialog.png',fullPage:true});
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await page.locator('.rules-grid-scroll').evaluate(el=>{(document.activeElement as HTMLElement)?.blur();el.scrollTop=0;});
 await page.screenshot({path:'work/rules-grid.png',fullPage:true});
 await page.setViewportSize({width:1000,height:650});
 await page.locator('.rules-grid-scroll').evaluate(el=>{el.scrollTop=0;});
 await page.screenshot({path:'work/rules-grid-compact.png',fullPage:true});
 await page.setViewportSize({width:1380,height:810});
 await page.getByRole('button',{name:'新建规则',exact:true}).click();
 await expect(cards).toHaveCount(4);
 await editor.getByRole('button',{name:'移除卡片'}).click();
 await expect(cards).toHaveCount(3);
 await cards.nth(1).getByRole('button',{name:/^编辑规则/}).click();
 await editor.getByRole('button',{name:'删除规则',exact:true}).click();
 await page.getByRole('dialog',{name:'删除规则',exact:true}).getByRole('button',{name:'确认删除',exact:true}).click();
 await expect(cards).toHaveCount(2);
 await cards.nth(0).getByRole('button',{name:/^编辑规则/}).click();
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('文档归档（未保存）');
 await page.evaluate(()=>sessionStorage.setItem('reverseRuleOrder','yes'));
 await page.reload();await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 await expect(cards).toHaveCount(3);
 expect(await cards.evaluateAll(items=>Object.fromEntries(items.map(item=>[item.getAttribute('data-rule-id'),item.getAttribute('data-tone')])))).toEqual(colorIdentity);
});
test('rule switches save status only, block duplicate requests and roll back failures',async({page})=>{
 await page.addInitScript(()=>{
  const types=[['文档归档','pdf'],['图片归档','png'],['音乐归档','mp3'],['视频归档','mp4'],['压缩包归档','zip'],['大文件整理','size'],['关键词整理','name'],['研究文档','pdf']];
  let rules=types.map(([name,ext],i)=>({id:`color-${i}`,name,enabled:true,priority:100-i,condition:ext==='size'?{type:'sizeGreater',value:1024}:ext==='name'?{type:'nameContains',value:'研究'}:{type:'extension',value:ext},targetFolder:name,renameTemplate:'{stem}.{ext}'}));
  const requests:unknown[]=[];
  Object.assign(window,{toggleRequests:requests,persistedRules:()=>structuredClone(rules)});
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string,args:Record<string,any>)=>{
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='preview_list')return[];if(cmd==='duplicates_latest')return null;
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='root_list')return[];if(cmd==='rules_list')return structuredClone(rules);
   if(cmd==='rule_set_enabled'){requests.push(structuredClone(args));return new Promise((resolve,reject)=>{Object.assign(window,{finishToggle:(success:boolean)=>{if(!success){reject('测试：数据库写入失败');return;}rules=rules.map(r=>r.id===args.id?{...r,enabled:args.enabled}:r);resolve(structuredClone(rules.find(r=>r.id===args.id)));}});});}
   throw Error('unexpected command '+cmd);
  }}});
 });
 await page.goto('/');await page.getByRole('tab',{name:'整理规则',exact:true}).click();
 const cards=page.locator('.compact-rule-card');const editor=page.getByRole('dialog',{name:'编辑规则',exact:true});
 await expect(cards).toHaveCount(8);
 await page.screenshot({path:'work/rules-color.png',fullPage:true});
 await cards.nth(0).getByRole('button',{name:/^编辑规则/}).click();
 await editor.getByLabel('规则名称',{exact:true}).fill('尚未保存的名称');
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 const toggle=cards.nth(0).getByRole('switch');await toggle.click();
 await expect(toggle).toHaveAttribute('aria-checked','false');await expect(toggle).toBeDisabled();
 await expect(editor).toHaveCount(0);await toggle.dispatchEvent('click');
 expect(await page.evaluate(()=>(window as any).toggleRequests.length)).toBe(1);
 await page.evaluate(()=>(window as any).finishToggle(true));
 await expect(toggle).toBeEnabled();await expect(toggle).toHaveAttribute('aria-checked','false');
 await expect(page.locator('.lh-rules-page .lh-page-stat')).toContainText('7 / 8 启用');
 const persisted=await page.evaluate(()=>(window as any).persistedRules()[0]);
 expect(persisted.name).toBe('文档归档');expect(persisted.enabled).toBe(false);
 await cards.nth(0).getByRole('button',{name:/^编辑规则/}).click();
 await expect(editor.getByLabel('规则名称',{exact:true})).toHaveValue('尚未保存的名称');
 await expect(editor.getByRole('switch')).toHaveCount(0);
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await toggle.click();await expect(toggle).toHaveAttribute('aria-checked','true');
 await page.evaluate(()=>(window as any).finishToggle(false));
 await expect(toggle).toBeEnabled();await expect(toggle).toHaveAttribute('aria-checked','false');
 await expect(cards.nth(0).getByRole('alert')).toContainText('已恢复');
 await page.getByRole('button',{name:'新建规则',exact:true}).click();
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await cards.last().getByRole('switch').click();
 await expect(cards.last().getByRole('switch')).toHaveAttribute('aria-checked','false');
 await cards.last().getByRole('button',{name:/^编辑规则/}).click();
 expect(await page.evaluate(()=>(window as any).toggleRequests.length)).toBe(2);
 await expect(editor.locator('.rule-dialog-note')).toContainText('新规则需保存');
 await editor.getByRole('button',{name:'高级 JSON',exact:true}).click();
 await editor.getByRole('button',{name:'关闭编辑',exact:true}).click();
 await cards.last().getByRole('switch').click();
 await cards.last().getByRole('button',{name:/^编辑规则/}).click();
 expect(JSON.parse(await editor.getByRole('textbox',{name:'规则JSON'}).inputValue()).enabled).toBe(true);
 await expect(editor.getByRole('switch')).toHaveCount(0);
 expect(await page.evaluate(()=>(window as any).toggleRequests.length)).toBe(2);
});

test('browser cannot request local filesystem access',async({page})=>{await page.goto('/');await page.getByRole('button',{name:'选择本地文件夹',exact:true}).click();await expect(page.getByRole('alert')).toContainText('请通过 Windows 桌面版运行');});

test('long scans show live counts and elapsed time and remain cancellable',async({page})=>{
 await page.addInitScript(()=>{
  let finish:((value:unknown)=>void)|undefined;
  Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:{invoke:async(cmd:string)=>{
   if(cmd==='settings_get')return structuredClone((window as any).fileflowSettingsFixture);
   if(cmd==='preview_list')return[];if(cmd==='duplicates_latest')return null;
   if(cmd==='profiles_list')return[{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}];
   if(cmd==='root_list')return[{id:'fixture',path:'D:\\fixture',name:'fixture'}];
   if(cmd==='rules_list')return[];
   if(cmd==='scan_latest')return null;
   if(cmd==='scan_start')return new Promise(resolve=>{finish=resolve;});
   if(cmd==='scan_progress')return{rootId:'fixture',entries:1300,files:1234,bytes:4096,elapsedMs:200,stage:'scanning'};
   if(cmd==='scan_cancel'){finish?.({id:'cancelled',rootId:'fixture',entries:[],warnings:[],skipped:0,cancelled:true,timestamp:1796260000});return;}
   throw Error('unexpected command '+cmd);
  }}});
 });
 await page.goto('/');await page.locator('aside').getByRole('button',{name:/^fixture/}).click();await page.getByRole('tab',{name:'文件',exact:true}).click();
 await page.getByRole('button',{name:'扫描',exact:true}).click();
 await expect(page.getByRole('status')).toContainText('1,234 个文件');
 await expect(page.getByRole('button',{name:'取消扫描',exact:true})).toBeVisible();
 await page.getByRole('button',{name:'取消扫描',exact:true}).click();
 await expect(page.locator('footer')).toContainText('扫描已取消');
 await expect(page.locator('.scan-progress')).toHaveCount(0);
 await expect(page.getByRole('status',{name:'扫描快照状态'})).toContainText('扫描未完成');
 await expect(page.getByRole('button',{name:'扫描',exact:true})).toBeEnabled();
});

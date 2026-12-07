import type {Page} from '@playwright/test';
export const settingsFixture={schemaVersion:1,revision:0,values:{startupPage:'scanner',closeBehavior:'tray',defaultProfileId:'default',includeSpecial:false,scanPageSize:500,previewPageSize:200,previewTtlMinutes:15,restoreSnapshot:true,defaultConflict:'skip',monitorIntervalSeconds:60,monitorStableSeconds:30,monitorRecursive:true,monitorExcluded:[]},defaults:{startupPage:'scanner',closeBehavior:'tray',defaultProfileId:'default',includeSpecial:false,scanPageSize:500,previewPageSize:200,previewTtlMinutes:15,restoreSnapshot:true,defaultConflict:'skip',monitorIntervalSeconds:60,monitorStableSeconds:30,monitorRecursive:true,monitorExcluded:[]}};
export async function installSettingsFixture(page:Page){await installEntryFixture(page);await page.addInitScript(value=>{(window as any).fileflowSettingsFixture=value;},settingsFixture);}

export const entryFixture={dropzone_status:{visible:false,profileId:'default',profiles:[{id:'default',name:'默认方案',enabled:true}],state:'idle',message:'拖入文件，先生成预览',count:0,requestId:null},sendto_status:{installed:false,needsUpdate:false,conflict:false,directory:'D:/示例发送到'},modern_menu_status:{supported:true,extensionReady:true,packageReady:false,installed:false,needsUpdate:false,message:'扩展已提供，正式安装还需要受信任的签名身份包'}};
export async function installEntryFixture(page:Page){await page.addInitScript(value=>{(window as any).fileflowEntryFixture=value;},entryFixture);}

export async function openPreferences(page:Page){
 await page.getByRole('button',{name:'设置分组：扫描与整理',exact:true}).click();
 const advanced=page.locator('.global-settings-fields>.settings-preference-details');
 if(!await advanced.evaluate(el=>(el as HTMLDetailsElement).open))await advanced.locator(':scope>summary').click();
 for(const item of await advanced.locator(':scope>.settings-preference-details').all())if(!await item.evaluate(el=>(el as HTMLDetailsElement).open))await item.locator(':scope>summary').click();
}
export async function openMaintenance(page:Page){
 const details=page.locator('.maintenance-details');
 if(!await details.evaluate(el=>(el as HTMLDetailsElement).open))await details.locator(':scope>summary').click();
}

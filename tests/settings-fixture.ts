import type {Page} from '@playwright/test';
export const settingsFixture={schemaVersion:1,revision:0,values:{startupPage:'scanner',closeBehavior:'tray',defaultProfileId:'default',includeSpecial:false,scanPageSize:500,previewPageSize:200,previewTtlMinutes:15,restoreSnapshot:true,defaultConflict:'skip',monitorIntervalSeconds:60,monitorStableSeconds:30,monitorRecursive:true,monitorExcluded:[],desktopNotifications:true},defaults:{startupPage:'scanner',closeBehavior:'tray',defaultProfileId:'default',includeSpecial:false,scanPageSize:500,previewPageSize:200,previewTtlMinutes:15,restoreSnapshot:true,defaultConflict:'skip',monitorIntervalSeconds:60,monitorStableSeconds:30,monitorRecursive:true,monitorExcluded:[],desktopNotifications:true}};
export async function installSettingsFixture(page:Page){await installEntryFixture(page);await page.addInitScript(value=>{(window as any).fileflowSettingsFixture=value;},settingsFixture);}

export const entryFixture={dropzone_status:{visible:false,profileId:'default',profiles:[{id:'default',name:'默认方案',enabled:true}],state:'idle',message:'拖入文件，先生成预览',count:0,requestId:null},sendto_status:{installed:false,needsUpdate:false,conflict:false,directory:'D:/示例发送到'},modern_menu_status:{supported:true,extensionReady:true,packageReady:false,installed:false,needsUpdate:false,message:'扩展已提供，正式安装还需要受信任的签名身份包'}};
export async function installEntryFixture(page:Page){await page.addInitScript(value=>{(window as any).fileflowEntryFixture=value;},entryFixture);}

export async function openPreferences(page:Page){
 await page.getByRole('button',{name:'设置分组：常规与默认',exact:true}).click();
 const more=page.locator('.settings-flat-details');
 if(await more.count()&&!await more.evaluate(el=>(el as HTMLDetailsElement).open))await more.locator(':scope>summary').click();
}
export async function openMaintenance(page:Page){
 await page.getByRole('button',{name:'设置分组：备份与数据空间',exact:true}).click();
}

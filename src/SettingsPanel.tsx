import {Select} from './Select';
import {useEffect,useRef,useState,type ReactNode} from 'react';
import {isTauri} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {Modal} from './Modal';
import {StatusTag} from './Presentation';
import {DirectoryCenter} from './DirectoryCenter';
import {EntryPointsPanel} from './EntryPointsPanel';
import {MaintenancePanel} from './MaintenancePanel';
import {ProfilesManager} from './ProfilesManager';
import {HelpCenter,type HelpTab} from './HelpCenter';
import {settingsGroups,settingsCatalog,normalizedSettings,type SettingsSnapshot,type SettingsValues,type SettingsActions} from './settings';
import {PanelTop,Info,Search,Save,RotateCcw,ArrowRight,Settings2,FolderOpen,Check} from 'lucide-react';
import type {AppInfo,Call,Root,Profile} from './domain';
import './settings-center.css';
type ShellStatus={installed:boolean;needsUpdate:boolean;command:string|null};
type UpdateCheckResult={currentVersion:string;latestVersion:string;hasUpdate:boolean;publishedAt:string;notes:string;sha256:string;source:string;giteeUrl:string;githubUrl:string};
function readStartupUpdatePref(){try{return window.localStorage.getItem('fileflow.updateCheckOnStartup')==='1';}catch{return false;}}
function writeStartupUpdatePref(v:boolean){try{window.localStorage.setItem('fileflow.updateCheckOnStartup',v?'1':'0');}catch{/* ignore */}}
function settingErrors(v:SettingsValues):Partial<Record<keyof SettingsValues,string>>{
 const result:Partial<Record<keyof SettingsValues,string>>={};
 const ranges:[keyof SettingsValues,string,number,number][]=[['previewTtlMinutes','预览有效期',5,60],['monitorIntervalSeconds','扫描间隔',5,86400],['monitorStableSeconds','稳定时间',5,86400],['scanPageSize','扫描显示批量',1,100000],['previewPageSize','预览每页条数',1,10000]];
 for(const [key,label,min,max]of ranges){const value=v[key];if(typeof value!=='number'||!Number.isSafeInteger(value)||value<min||value>max)result[key]=`${label}请填写 ${min}–${max} 范围内的整数，原有效设置仍保留。`;}
 return result;
}
function Field({id,title,description,children,reset,error}:{id:string;title:string;description?:string;children:ReactNode;reset?:()=>void;error?:string}){return <div className={`global-setting-row${error?' has-error':''}`} id={`setting-${id}`} tabIndex={-1}><div><div className="global-setting-title"><label htmlFor={`control-${id}`}>{title}</label>{reset&&<button className="setting-item-reset" aria-label={`恢复默认：${title}`} title="恢复此项为默认值" onClick={reset}><RotateCcw size={12}/></button>}</div>{description&&<p>{description}</p>}{error&&<p id={`error-${id}`} className="setting-field-error" role="alert">{error}</p>}</div><div className="global-setting-control">{children}</div></div>;}
export function SettingsPanel({themeMode='light',onThemeModeChange,onSetup,onReplayGuide,onOpenHistory,onOpenPage,hasSandbox=false,onLaunchSandbox,onCleanupSandbox,active,roots,profiles,profileId,busy,call,onPick,onRootsChange,snapshot,onSaved,onStatus,onActions,onRefreshProfiles,onProfileChange,monitorDefaultsRequest=0,directoriesRequest=0,helpRequest=0}:{themeMode?:'light'|'dark'|'system';onThemeModeChange?:(mode:'light'|'dark'|'system')=>void;active:boolean;roots:Root[];profiles:Profile[];profileId:string;busy:boolean;call:Call;onPick:()=>void;onRootsChange:(roots:Root[])=>void;snapshot:SettingsSnapshot|null;onSaved:(value:SettingsSnapshot)=>void;onStatus:(dirty:boolean,working:boolean,localDirty:boolean)=>void;onActions:(actions:SettingsActions)=>void;onRefreshProfiles:()=>Promise<void>;onProfileChange:(id:string)=>void;monitorDefaultsRequest?:number;directoriesRequest?:number;helpRequest?:number;onSetup?:()=>void;onReplayGuide?:()=>void;onOpenHistory?:()=>void;onOpenPage?:(page:string)=>void;hasSandbox?:boolean;onLaunchSandbox?:()=>Promise<void>;onCleanupSandbox?:()=>Promise<void>}){
 useEffect(()=>{if(monitorDefaultsRequest){setGroup('general');setQuery('');setFocusKey('monitorIntervalSeconds');}},[monitorDefaultsRequest]);
 useEffect(()=>{if(directoriesRequest){setGroup('directories');setQuery('');}},[directoriesRequest]);
 useEffect(()=>{if(helpRequest){setGroup('help');setHelpTab('start');setQuery('');}},[helpRequest]);
 const [reloadConfirm,setReloadConfirm]=useState(false),[group,setGroup]=useState('general'),[helpTab,setHelpTab]=useState<HelpTab>('start'),[query,setQuery]=useState(''),[focusKey,setFocusKey]=useState('');
 const [base,setBase]=useState<SettingsSnapshot|null>(snapshot),[draft,setDraft]=useState<SettingsValues|null>(snapshot?.values||null),[manageProfiles,setManageProfiles]=useState(false);
 const baseRef=useRef<SettingsSnapshot|null>(snapshot);
 const draftRef=useRef<SettingsValues|null>(draft);
 const saveQueue=useRef(Promise.resolve(true));
 const [savedBadge,setSavedBadge]=useState(false);
 const savedTimer=useRef<ReturnType<typeof setTimeout>|null>(null);
 const [shell,setShell]=useState<ShellStatus|null>(null),[shellAction,setShellAction]=useState<'install'|'remove'|null>(null);
 const [autostart,setAutostart]=useState(false),[autostartBusy,setAutostartBusy]=useState(false);
 const [startupUpdateCheck,setStartupUpdateCheck]=useState<boolean>(()=>readStartupUpdatePref());
 const [updateChecking,setUpdateChecking]=useState(false),[updateResult,setUpdateResult]=useState<UpdateCheckResult|null>(null),[updateError,setUpdateError]=useState(''),[updateDownloading,setUpdateDownloading]=useState(false),[updateProgress,setUpdateProgress]=useState<{downloaded:number;total:number;channel:string}|null>(null),[verifiedInstaller,setVerifiedInstaller]=useState<{path:string;sha256:string;bytes:number;channel?:string}|null>(null),[installConfirm,setInstallConfirm]=useState(false);
 useEffect(()=>{if(!isTauri())return;let live=true,stop:(()=>void)|undefined;void listen<{downloaded:number;total:number;channel:string}>('fileflow:update-progress',e=>{if(live)setUpdateProgress(e.payload);}).then(fn=>{if(live)stop=fn;else fn();}).catch(()=>{});return()=>{live=false;stop?.();};},[]);
 const [info,setInfo]=useState<AppInfo|null>(null),[error,setError]=useState(''),[notice,setNotice]=useState(''),[saving,setSaving]=useState(false),[autoSavingCount,setAutoSavingCount]=useState(0),[maintenanceWorking,setMaintenanceWorking]=useState(false);
 const [maintenanceDirty,setMaintenanceDirty]=useState(false),[localEditor,setLocalEditor]=useState(false);const discardMaintenance=useRef<()=>void>(()=>{}),openMaintenance=useRef<()=>void>(()=>{});
 const working=saving||maintenanceWorking||updateDownloading||autostartBusy,locked=busy||working;
 const normalized=draft?normalizedSettings(draft):null,dirty=!!base&&!!normalized&&JSON.stringify(normalized)!==JSON.stringify(base.values);
 const fieldErrors=draft?settingErrors(draft):{},invalidCount=Object.keys(fieldErrors).length;
 const statusRef=useRef(onStatus);statusRef.current=onStatus;
 useEffect(()=>{statusRef.current(dirty||maintenanceDirty,working,maintenanceDirty);},[dirty,maintenanceDirty,working]);
 useEffect(()=>{if(snapshot&&(!baseRef.current||snapshot.revision>baseRef.current.revision)){baseRef.current=snapshot;setBase(snapshot);if(!dirty){draftRef.current=snapshot.values;setDraft(snapshot.values);}}},[snapshot]);
 useEffect(()=>()=>{if(savedTimer.current)clearTimeout(savedTimer.current);},[]);
 function flashSaved(){setSavedBadge(true);if(savedTimer.current)clearTimeout(savedTimer.current);savedTimer.current=setTimeout(()=>setSavedBadge(false),2200);}
 async function persistValues(nextValues:SettingsValues,successNotice?:string,keys?: (keyof SettingsValues)[],silentImmediate=false):Promise<boolean>{
  const chosen=keys||Object.keys(nextValues) as (keyof SettingsValues)[],errors=settingErrors(nextValues),invalid=chosen.some(key=>!!errors[key]);
  setSavedBadge(false);
  if(invalid){setError('部分输入无效，修改尚未保存；请修正标记的输入项。');return false;}
  const updates=Object.fromEntries(chosen.map(key=>[key,nextValues[key]]));
  if(silentImmediate)setAutoSavingCount(c=>c+1);
  const task=saveQueue.current.catch(()=>false).then(async()=>{
   const curBase=baseRef.current;if(!curBase)return false;
   // Save only the edited fields, so an unfinished numeric input cannot block another switch.
   const norm=normalizedSettings({...curBase.values,...updates});
   if(JSON.stringify(norm)===JSON.stringify(curBase.values))return true;
   setSaving(true);setError('');
   try{
    const result=await call<SettingsSnapshot>('settings_set',{values:norm,revision:curBase.revision});
    baseRef.current=result;setBase(result);
    const current=draftRef.current;
    const merged=current?{...current}:result.values;
    if(current){for(const key of chosen){if(JSON.stringify(current[key])===JSON.stringify(nextValues[key]))Object.assign(merged,{[key]:result.values[key]});}}
    draftRef.current=merged;setDraft(merged);onSaved(result);flashSaved();
    if(successNotice)setNotice(JSON.stringify(normalizedSettings(merged))===JSON.stringify(result.values)?successNotice:'本次偏好已保存，另有输入尚未保存，请核对标记项。');
    return true;
   }catch(e){setSavedBadge(false);setError('保存未完成，输入已保留；请重试或重新加载核对：'+String(e));return false;}
   finally{setSaving(false);}
  }).finally(()=>{if(silentImmediate)setAutoSavingCount(c=>Math.max(0,c-1));});
  saveQueue.current=task;return task;
 }
 async function saveField(key:keyof SettingsValues){const cur=draftRef.current;if(cur&&!busy)await persistValues(cur,undefined,[key]);}
 function edit<K extends keyof SettingsValues>(key:K,value:SettingsValues[K],immediate=false){
  const cur=draftRef.current;
  if(!cur)return;
  const next={...cur,[key]:value};
  draftRef.current=next;
  setDraft(next);
  setError('');
  setNotice('');
  if(immediate)void persistValues(next,undefined,[key],true);
 }
 async function saveOrdinary(){
  const cur=draftRef.current;
  if(!cur||!baseRef.current||busy)return false;
  return persistValues(cur,'全局默认值已保存；已有规则、监控和预览保持原配置。');
 }
 async function save(){
  if(dirty&&!(await saveOrdinary()))return false;
  if(maintenanceDirty){setGroup('maintenance');setQuery('');setNotice('普通偏好已保存；保留策略仍有未保存修改，请在面板内保存或放弃。');openMaintenance.current();return false;}
  return true;
 }
 function discard(){if(working)return;discardMaintenance.current();if(base){setDraft(base.values);draftRef.current=base.values;}else if(snapshot){setBase(snapshot);baseRef.current=snapshot;setDraft(snapshot.values);draftRef.current=snapshot.values;}setError('');setNotice('已放弃未保存修改。');}
 const actions=useRef<SettingsActions>({save,discard});actions.current={save,discard};
 useEffect(()=>{onActions({save:()=>actions.current.save(),discard:()=>actions.current.discard()});},[]);
 useEffect(()=>{if(active)void call<AppInfo>('app_info').then(setInfo).catch(e=>setError(String(e)));},[active]);
 useEffect(()=>{if(active)void call<ShellStatus>('shell_status').then(setShell).catch(e=>setError(`右键菜单状态检查失败：${String(e)}`));},[active]);
 useEffect(()=>{if(active)void call<boolean>('autostart_status').then(v=>setAutostart(!!v)).catch(e=>setError(`开机自启状态读取失败：${String(e)}`));},[active]);
 async function toggleAutostart(next:boolean){setAutostartBusy(true);setError('');try{const saved=await call<boolean>('autostart_set',{enabled:next});setAutostart(!!saved);flashSaved();setNotice(saved?'已开启开机自启（登录后将静默最小化到托盘）':'已关闭开机自启');}catch(e){setError(String(e));}finally{setAutostartBusy(false);}}
 async function checkUpdates(){setUpdateChecking(true);setUpdateError('');setVerifiedInstaller(null);setUpdateProgress(null);try{setUpdateResult(await call<UpdateCheckResult>('update_check'));}catch(e){setUpdateError(String(e));}finally{setUpdateChecking(false);}}
 async function openUpdateDownload(channel:'gitee'|'github',url?:string){setUpdateError('');try{await call('update_open_download',{channel,url});}catch(e){setUpdateError(String(e));}}
 async function downloadVerifiedUpdate(channel:'gitee'|'github'){if(!updateResult?.sha256)return;setUpdateDownloading(true);setUpdateError('');setVerifiedInstaller(null);setUpdateProgress(null);try{const res=await call<{path:string;sha256:string;bytes:number;channel?:string}>('update_download_and_verify',{channel,version:updateResult.latestVersion});setVerifiedInstaller(res);setNotice(`安装包已从 ${res.channel==='github'?'GitHub':'Gitee'} 下载并通过 SHA-256 完整性校验（${(res.bytes/1048576).toFixed(1)} MB）。`);}catch(e){setUpdateError(String(e));}finally{setUpdateDownloading(false);setUpdateProgress(null);}}
 async function launchVerifiedInstaller(){if(!verifiedInstaller)return;setUpdateError('');try{await call('update_launch_installer',{path:verifiedInstaller.path,confirmed:true});setInstallConfirm(false);setNotice('已启动安装程序并正在安全退出当前 FileFlow，请按安装向导完成覆盖升级。');}catch(e){setUpdateError(String(e));}}
 const contentRef=useRef<HTMLDivElement>(null);
 useEffect(()=>{if(!focusKey&&contentRef.current)contentRef.current.scrollTop=0;},[group,query]);
 useEffect(()=>{if(!focusKey||query)return;const timer=requestAnimationFrame(()=>{const element=document.getElementById(`setting-${focusKey}`);if(element){let parent:HTMLElement|null=element;while(parent){if(parent instanceof HTMLDetailsElement)parent.open=true;parent=parent.parentElement;}}element?.scrollIntoView({block:'center'});(document.getElementById(`control-${focusKey}`)||element)?.focus({preventScroll:true});if(focusKey==='retentionPolicy')openMaintenance.current();setFocusKey('');});return()=>cancelAnimationFrame(timer);},[focusKey,group,query]);
 async function reloadSettings(){setSaving(true);setError('');try{const result=await call<SettingsSnapshot>('settings_get');baseRef.current=result;setBase(result);setDraft(result.values);draftRef.current=result.values;onSaved(result);setNotice('已重新加载已保存的全局默认值。');}catch(e){setError(String(e));}finally{setReloadConfirm(false);setSaving(false);}}
 async function resetAll(){
  if(!draftRef.current)return;
  const task=saveQueue.current.catch(()=>false).then(async()=>{
   const cur=draftRef.current;if(!cur||!baseRef.current)return false;
   setSaving(true);setError('');
   try{
    const step1=await call<SettingsValues>('settings_reset',{values:normalizedSettings(cur),group:'general'});
    const step2=await call<SettingsValues>('settings_reset',{values:normalizedSettings(step1),group:'behavior'});
    const norm=normalizedSettings(step2);
    const result=await call<SettingsSnapshot>('settings_set',{values:norm,revision:baseRef.current.revision});
    baseRef.current=result;setBase(result);draftRef.current=result.values;setDraft(result.values);onSaved(result);flashSaved();
    setNotice('已恢复常规与默认参数为出厂默认值。');
    return true;
   }catch(e){setError(String(e));return false;}
   finally{setSaving(false);}
  });
  saveQueue.current=task;await task;
 }
 async function changeShell(){if(!shellAction)return;setSaving(true);setError('');try{setShell(await call<ShellStatus>(shellAction==='install'?'shell_install':'shell_remove',{confirmed:true}));setShellAction(null);setNotice(shellAction==='install'?'已安装或更新资源管理器右键菜单。':'已移除资源管理器右键菜单。');}catch(e){setError(String(e));}finally{setSaving(false);}}
 const matches=settingsCatalog.filter(item=>`${item.title} ${item.aliases} ${settingsGroups.find(g=>g[0]===item.group)?.[1]}`.toLowerCase().includes(query.trim().toLowerCase()));
 return <section className="workflow-page settings-page" hidden={!active}>
  <div className="panel-head settings-main-head" data-tauri-drag-region><b data-tauri-drag-region>设置与授权</b><div className="lh-drag-spacer" data-tauri-drag-region/><label className="settings-global-search"><Search size={14}/><input disabled={working} aria-label="搜索全部设置" value={query} placeholder="搜索设置：隐藏、备份、间隔…" onChange={e=>setQuery(e.target.value)}/></label><details className="settings-header-more"><summary>更多</summary><button disabled={locked} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');dirty?setReloadConfirm(true):void reloadSettings();}}>重新加载设置</button></details></div>
  <div className={`workflow-body settings-controller ${group==='directories'&&!query.trim()?'is-directory-group':''}`}><nav className="settings-navigation" aria-label="设置分组">{settingsGroups.map(([id,name])=><button key={id} className={group===id&&!query?'is-active':''} aria-label={`设置分组：${name}`} aria-current={group===id?'page':undefined} disabled={maintenanceWorking} onClick={()=>{setQuery('');setNotice('');setError('');setGroup(id);}}>{name}</button>)}</nav><div ref={contentRef} className="settings-group-content">
   {error&&<div className="error" role="alert">{error}</div>}{notice&&<div className="settings-notice" role="status"><span>{notice}</span><button type="button" className="settings-notice-close" aria-label="关闭提示" onClick={()=>setNotice('')}>×</button></div>}
   {query.trim()?<section className="settings-section settings-search-results"><h3><Search size={17}/>搜索结果 <span>{matches.length}</span></h3><p>搜索设置名称与中文别名，点击后定位到对应选项。</p>{matches.map(item=><button key={item.key} onClick={()=>{setGroup(item.group);setQuery('');if(item.key==='about'||item.key==='runtimeInfo')setHelpTab('about');else if(item.key==='help')setHelpTab('start');setFocusKey(item.key);}}><span><strong>{item.title}</strong><small>{settingsGroups.find(g=>g[0]===item.group)?.[1]}</small></span><ArrowRight size={15}/></button>)}{!matches.length&&<div className="settings-empty-note">没有找到相关设置，可尝试“备份”“权限”“隐藏文件”或“间隔”。</div>}</section>:<>
   {group==='general'&&<>
    <section className="settings-section global-settings-card"><div className="settings-card-title"><h3><Settings2 size={17}/>常规与默认偏好</h3><div className="settings-card-title-right">{autoSavingCount>0?<span className="settings-autosaved-pill" role="status">保存中…</span>:savedBadge&&!dirty&&<span className="settings-autosaved-pill" role="status"><Check size={12}/>已自动保存</span>}<button disabled={locked||!draft} onClick={()=>void resetAll()}><RotateCcw size={12}/>恢复常规默认值</button></div></div><p className="settings-scope">开关与选择项立即保存，文本和数值失焦保存；失败时保留输入，不影响已有规则与监控。</p>
    {!draft?<div className="settings-empty-note">设置加载中，请稍候。</div>:<fieldset className="global-settings-fields" disabled={busy||maintenanceWorking}>
     {onThemeModeChange&&<Field id="themeMode" title="界面外观"><Select id="control-themeMode" value={themeMode} onChange={e=>{onThemeModeChange(e.target.value as 'light'|'dark'|'system');flashSaved();}}><option value="light">浅色模式</option><option value="dark">深色模式</option><option value="system">跟随系统</option></Select></Field>}
     <Field id="closeBehavior" title="关闭主窗口" reset={()=>{if(base)edit('closeBehavior',base.defaults.closeBehavior,true);}}><Select id="control-closeBehavior" value={draft.closeBehavior} onChange={e=>edit('closeBehavior',e.target.value as SettingsValues['closeBehavior'],true)}><option value="tray">转入托盘，继续监控</option><option value="exit">确认后退出软件</option></Select></Field>
     <Field id="startupPage" reset={()=>{if(base)edit('startupPage',base.defaults.startupPage,true);}} title="启动页面"><Select id="control-startupPage" value={draft.startupPage} onChange={e=>edit('startupPage',e.target.value,true)}>{[['scanner','文件（目录扫描）'],['rules','整理规则'],['organizer','预览（文件整理）'],['monitor','文件夹监控'],['tasks','待处理队列'],['duplicates','查重（重复文件）'],['history','历史与恢复']].map(([id,name])=><option key={id} value={id}>{name}</option>)}</Select></Field>
     <Field id="defaultProfileId" reset={()=>{if(base)edit('defaultProfileId',base.defaults.defaultProfileId,true);}} title="默认方案" description="仅用于外部右键/拖入投递与新监控兜底；各文件夹在「整理规则」各自独立配置规则"><Select id="control-defaultProfileId" value={draft.defaultProfileId} onChange={e=>edit('defaultProfileId',e.target.value,true)}>{!profiles.some(p=>p.id===draft.defaultProfileId)&&<option value={draft.defaultProfileId}>原方案已移除，请重新选择</option>}{profiles.map(p=><option key={p.id} value={p.id}>{p.name}{p.enabled===false?'（已停用）':''}</option>)}</Select></Field>
     <Field id="autostart-toggle" title="开机自动启动（静默到托盘）" description="登录后驻留托盘，保持后台文件夹监控持续运行"><input id="control-autostart-toggle" type="checkbox" disabled={locked||autostartBusy} checked={autostart} onChange={e=>void toggleAutostart(e.target.checked)}/></Field>
     <Field id="desktopNotifications" reset={()=>{if(base)edit('desktopNotifications',base.defaults.desktopNotifications??true,true);}} title="后台监控系统通知" description="监控自动整理完成、生成预览或发现异常时通过 Windows 通知提醒"><input id="control-desktopNotifications" type="checkbox" checked={draft.desktopNotifications!==false} onChange={e=>edit('desktopNotifications',e.target.checked,true)}/></Field>
     <Field id="defaultConflict" reset={()=>{if(base)edit('defaultConflict',base.defaults.defaultConflict,true);}} title="新规则默认冲突策略"><Select id="control-defaultConflict" value={draft.defaultConflict} onChange={e=>edit('defaultConflict',e.target.value as SettingsValues['defaultConflict'],true)}><option value="skip">跳过，保留已有文件</option><option value="autoRename">自动添加序号</option><option value="backupReplace">先备份原目标再替换</option></Select></Field>
     <Field id="includeSpecial" reset={()=>{if(base)edit('includeSpecial',base.defaults.includeSpecial,true);}} title="默认包含隐藏和系统项" description="扫描页可临时切换"><input id="control-includeSpecial" type="checkbox" checked={draft.includeSpecial} onChange={e=>edit('includeSpecial',e.target.checked,true)}/></Field>
     <Field id="restoreSnapshot" reset={()=>{if(base)edit('restoreSnapshot',base.defaults.restoreSnapshot,true);}} title="恢复上次扫描快照"><input id="control-restoreSnapshot" type="checkbox" checked={draft.restoreSnapshot} onChange={e=>edit('restoreSnapshot',e.target.checked,true)}/></Field>
    </fieldset>}</section>
    {draft&&<details className="settings-section settings-flat-details"><summary>更多默认参数<span>监控默认值、分页与更新</span></summary>
     <div className="settings-flat-details-body">
      <div className="settings-sub-divider">新监控默认值</div>
      <fieldset className="global-settings-fields" disabled={busy||maintenanceWorking}>
       <Field error={fieldErrors.monitorIntervalSeconds} id="monitorIntervalSeconds" reset={()=>{if(base)edit('monitorIntervalSeconds',base.defaults.monitorIntervalSeconds,true);}} title="新监控默认扫描间隔（秒）" description="5–86400 秒"><input id="control-monitorIntervalSeconds" aria-invalid={!!fieldErrors.monitorIntervalSeconds} aria-describedby={fieldErrors.monitorIntervalSeconds?'error-monitorIntervalSeconds':undefined} type="number" min="5" max="86400" value={draft.monitorIntervalSeconds} onChange={e=>edit('monitorIntervalSeconds',Number(e.target.value))} onBlur={()=>void saveField('monitorIntervalSeconds')}/></Field>
       <Field error={fieldErrors.monitorStableSeconds} id="monitorStableSeconds" reset={()=>{if(base)edit('monitorStableSeconds',base.defaults.monitorStableSeconds,true);}} title="新监控默认稳定时间（秒）" description="文件停止变化满此时长后处理"><input id="control-monitorStableSeconds" aria-invalid={!!fieldErrors.monitorStableSeconds} aria-describedby={fieldErrors.monitorStableSeconds?'error-monitorStableSeconds':undefined} type="number" min="5" max="86400" value={draft.monitorStableSeconds} onChange={e=>edit('monitorStableSeconds',Number(e.target.value))} onBlur={()=>void saveField('monitorStableSeconds')}/></Field>
       <Field id="monitorRecursive" reset={()=>{if(base)edit('monitorRecursive',base.defaults.monitorRecursive,true);}} title="新监控默认扫描子文件夹"><input id="control-monitorRecursive" type="checkbox" checked={draft.monitorRecursive} onChange={e=>edit('monitorRecursive',e.target.checked,true)}/></Field>
       <Field id="monitorExcluded" reset={()=>{if(base)edit('monitorExcluded',base.defaults.monitorExcluded,true);}} title="新监控默认排除目录" description="每行一个相对目录"><textarea id="control-monitorExcluded" rows={3} value={draft.monitorExcluded.join('\n')} onChange={e=>edit('monitorExcluded',e.target.value.split(/\r?\n/))} onBlur={()=>void saveField('monitorExcluded')}/></Field>
      </fieldset>
      <div className="settings-sub-divider">分页、时效与更新</div>
      <fieldset className="global-settings-fields" disabled={busy||maintenanceWorking}>
       <Field id="scanPageSize" reset={()=>{if(base)edit('scanPageSize',base.defaults.scanPageSize,true);}} title="扫描列表显示批量"><Select id="control-scanPageSize" value={draft.scanPageSize} onChange={e=>edit('scanPageSize',Number(e.target.value),true)}>{[200,500,1000].map(n=><option key={n} value={n}>{n} 项</option>)}</Select></Field>
       <Field id="previewPageSize" reset={()=>{if(base)edit('previewPageSize',base.defaults.previewPageSize,true);}} title="整理预览每页条数"><Select id="control-previewPageSize" value={draft.previewPageSize} onChange={e=>edit('previewPageSize',Number(e.target.value),true)}>{[200,500].map(n=><option key={n} value={n}>{n} 项</option>)}</Select></Field>
       <Field error={fieldErrors.previewTtlMinutes} id="previewTtlMinutes" reset={()=>{if(base)edit('previewTtlMinutes',base.defaults.previewTtlMinutes,true);}} title="新预览有效期（分钟）" description="5–60 分钟"><input id="control-previewTtlMinutes" aria-invalid={!!fieldErrors.previewTtlMinutes} aria-describedby={fieldErrors.previewTtlMinutes?'error-previewTtlMinutes':undefined} type="number" min="5" max="60" value={draft.previewTtlMinutes} onChange={e=>edit('previewTtlMinutes',Number(e.target.value))} onBlur={()=>void saveField('previewTtlMinutes')}/></Field>
       <Field id="startup-update-toggle" title="启动时检查新版本（可选）" description="默认关闭；开启后仅查询官方版本清单，不上传数据"><input id="control-startup-update-toggle" type="checkbox" disabled={locked} checked={startupUpdateCheck} onChange={e=>{const next=e.target.checked;setStartupUpdateCheck(next);writeStartupUpdatePref(next);flashSaved();setNotice(next?'已开启启动检查更新':'已关闭启动检查更新');}}/></Field>
      </fieldset>
     </div>
    </details>}
   </>}
   <div id="setting-directories" tabIndex={-1}><DirectoryCenter onWorking={setMaintenanceWorking} active={active&&group==='directories'} roots={roots} busy={locked} call={call} onPick={onPick} onRootsChange={onRootsChange}/></div>
   {group==='integration'&&<EntryPointsPanel shell={shell||undefined} onShellChanged={async()=>setShell(await call<ShellStatus>('shell_status'))} active={active&&group==='integration'} call={call} busy={locked} onWorking={setMaintenanceWorking}><section className="settings-section compact-entry" id="setting-integration" tabIndex={-1}><div className="settings-card-title"><div><h3><PanelTop size={17}/>资源管理器右键菜单</h3><p className="settings-scope">右键文件或文件夹 → 使用 FileFlow 整理（Windows 11 位于「显示更多选项」内，仅生成预览）。</p></div>{shell&&<StatusTag state={shell.needsUpdate?'expired':shell.installed?'enabled':'stopped'} label={shell.needsUpdate?'需要更新':shell.installed?'已安装':'未安装'}/>}</div>{shell&&<div className="settings-inline-actions"><button className="button-accent" disabled={locked} onClick={()=>setShellAction('install')}>{shell.installed||shell.needsUpdate?'更新右键菜单':'安装右键菜单'}</button><button className="button-danger-quiet" disabled={locked||(!shell.installed&&!shell.needsUpdate)} onClick={()=>setShellAction('remove')}>移除右键菜单</button></div>}</section></EntryPointsPanel>}
   {group==='help'&&<div className="help-about-stack">
    <HelpCenter call={call} locked={locked||dirty||maintenanceDirty} activeTab={helpTab} onTabChange={setHelpTab} appVersion={info?.version} hasSandbox={hasSandbox} onLaunchSandbox={onLaunchSandbox} onCleanupSandbox={onCleanupSandbox} onReplayGuide={()=>onReplayGuide?.()} onSetup={onSetup} onOpenHistory={()=>onOpenHistory?.()} onOpenMaintenance={()=>{setQuery('');setGroup('maintenance');}} onOpenIntegration={()=>{setQuery('');setGroup('integration');}} onOpenPage={onOpenPage} aboutSection={info&&<section className="settings-section settings-app-info" id="setting-about" tabIndex={-1}><div className="settings-card-title"><div><h3><Info size={17}/>FileFlow <span className="app-version">v{info.version}</span></h3><p className="settings-scope">本地文件整理工具 · GPL-3.0-only · 文件处理在本机完成</p></div><div className="settings-inline-actions"><button type="button" className="button-accent" disabled={locked||updateChecking} onClick={()=>void checkUpdates()}>{updateChecking?'检查中…':'检查更新'}</button><button type="button" disabled={locked} onClick={()=>void call('maintenance_open',{location:'data',rootId:null}).catch(e=>setError(String(e)))}><FolderOpen size={13}/>打开数据目录</button></div></div>{updateError&&<div className="error" role="alert">{updateError}</div>}{updateResult&&<div className="settings-readonly-facts" role="status"><strong>{updateResult.hasUpdate?`发现新版本 v${updateResult.latestVersion}`:`当前已是最新版本 v${updateResult.currentVersion}`}</strong><p>来源：{updateResult.source}{updateResult.publishedAt?` · 发布日期 ${updateResult.publishedAt}`:''}</p>{updateResult.notes&&<p>{updateResult.notes}</p>}{updateResult.sha256&&<p>安装包 SHA-256：<code>{updateResult.sha256}</code></p>}{updateResult.hasUpdate&&<div className="help-actions">{updateResult.sha256&&<><button type="button" className="button-accent" disabled={updateDownloading} onClick={()=>void downloadVerifiedUpdate('gitee')}>{updateDownloading?`正在校验下载…${updateProgress?` ${(updateProgress.downloaded/1048576).toFixed(1)}${updateProgress.total?` / ${(updateProgress.total/1048576).toFixed(1)}`:''} MB`:''}`:'应用内校验下载（推荐）'}</button><button type="button" disabled={updateDownloading} onClick={()=>void downloadVerifiedUpdate('github')}>GitHub 直连校验下载</button></>}{verifiedInstaller&&<button type="button" className="primary" onClick={()=>setInstallConfirm(true)}>校验通过 · 立即运行安装程序…</button>}<button type="button" disabled={updateDownloading} onClick={()=>void openUpdateDownload('gitee',updateResult.giteeUrl)}>浏览器 Gitee</button><button type="button" disabled={updateDownloading} onClick={()=>void openUpdateDownload('github',updateResult.githubUrl)}>浏览器 GitHub</button></div>}</div>}<details className="settings-more" id="setting-runtimeInfo" tabIndex={-1}><summary>版本与运行路径</summary><dl className="settings-facts"><div><dt>构建时间</dt><dd>{new Date(Number(info.buildTimestamp)*1000).toLocaleString('zh-CN',{hour12:false})}</dd></div><div><dt>当前程序</dt><dd><code>{info.executable}</code></dd></div><div><dt>本地数据</dt><dd><code>{info.dataDirectory}</code></dd></div><div><dt>升级方式</dt><dd>{info.upgradeMode}</dd></div></dl></details></section>}/>
   </div>}
   </>}
   <MaintenancePanel ordinaryDirty={dirty} onEditorOpen={setLocalEditor} onDraft={(changed,discard,open)=>{setMaintenanceDirty(changed);discardMaintenance.current=discard;openMaintenance.current=open;}} active={active&&group==='maintenance'&&!query.trim()} roots={roots} busy={busy||saving} call={call} onLoadDefaults={values=>{if(!baseRef.current){setError('全局设置尚未载入，方案已恢复；请重新加载设置后再载入默认值。');return;}setError('');draftRef.current=values;setDraft(values);void persistValues(values,'备份中的全局默认值已恢复并自动保存。');}} onRestored={onRefreshProfiles} onManageProfiles={()=>setManageProfiles(true)} onDirectories={()=>setGroup('directories')} onWorking={setMaintenanceWorking}/>
  </div></div>
  {dirty&&!localEditor&&!(autoSavingCount>0&&!error&&!invalidCount)&&<div className="settings-savebar"><div><strong>{saving?'正在保存修改':'有未保存修改'}</strong><span>{saving?'正在自动保存，请稍候。':invalidCount?`${invalidCount} 项输入无效，请修正后重试。`:error?'保存未完成，输入已保留，可重试。':'输入完成并离开字段后自动保存，也可立即保存。'}</span></div><button disabled={working} onClick={discard}>放弃修改</button><button className="primary" disabled={locked} onClick={()=>void save()}><Save size={14}/>{saving?'正在保存…':'立即保存'}</button></div>}
  <Modal open={active&&reloadConfirm} title="重新加载已保存设置" tone="warning" busy={saving} onClose={()=>setReloadConfirm(false)} actions={<><button disabled={saving} onClick={()=>setReloadConfirm(false)}>保留当前</button><button disabled={saving} onClick={()=>void reloadSettings()}>放弃并重新加载</button></>}><p>放弃当前未保存输入，重新读取已保存的全局默认值。</p></Modal>
  <ProfilesManager page="settings" open={manageProfiles&&active} profiles={profiles} roots={roots} currentId={profileId} call={call} onRefresh={onRefreshProfiles} onSelect={onProfileChange} onClose={()=>setManageProfiles(false)}/>
  <Modal open={active&&!!shellAction} title={shellAction==='remove'?'移除右键菜单':'安装或更新右键菜单'} tone="warning" busy={saving} onClose={()=>setShellAction(null)} actions={<><button disabled={saving} onClick={()=>setShellAction(null)}>取消</button><button className="primary" disabled={saving} onClick={()=>void changeShell()}>确认变更</button></>}><p>{shellAction==='remove'?'仅移除当前用户的 FileFlow 右键菜单，不影响文件。':'为当前用户添加 FileFlow 右键菜单；移动程序或升级后可重新更新。'}</p>{error&&<div className="workflow-dialog-error">{error}</div>}</Modal>
  <Modal open={active&&installConfirm&&!!verifiedInstaller} title="确认启动新版安装程序" tone="warning" busy={saving} onClose={()=>setInstallConfirm(false)} actions={<><button onClick={()=>setInstallConfirm(false)}>取消</button><button className="primary" onClick={()=>void launchVerifiedInstaller()}>确认退出并安装</button></>}><p>安装包已通过 SHA-256 校验（{verifiedInstaller?`${(verifiedInstaller.bytes/1048576).toFixed(1)} MB`:''}）。启动安装程序后，FileFlow 将自动安全退出以允许覆盖升级，原有授权、规则与历史记录全部保留。</p>{verifiedInstaller&&<p>校验值：<code>{verifiedInstaller.sha256}</code></p>}{updateError&&<div className="workflow-dialog-error" role="alert">{updateError}</div>}</Modal>
 </section>;
}

import './tokens.css';
import {captureScroll,restoreScroll,type ScrollPosition} from './ViewContext';
import {useEditSessions} from './EditSessions';
import type {SetupStatus,SetupResult} from './SetupWizard';
import React, {useCallback,useEffect,useMemo,useRef,useState,useLayoutEffect} from 'react';
import {invoke,isTauri} from '@tauri-apps/api/core';
import {emit,listen} from '@tauri-apps/api/event';
import {Folder,FolderOpen,ScanLine,ChevronsUpDown,ChevronsDownUp,Play,ChevronRight,ChevronDown,File,Search,Plus,ArrowRight,Ellipsis} from 'lucide-react';
import {displayPath} from './Presentation';
import './style.css';
import {Modal} from './Modal';
import type {SettingsSnapshot,SettingsActions} from './settings';
import {RulesPanel,type Rule} from './RulesPanel';
import './scan-progress.css';
import './workflow.css';
import './visual-system.css';
import './workspace.css';
import './dialogs.css';
import './scroll-layout.css';
import './select.css';
import './interaction.css';
import {TasksPanel} from './TasksPanel';
import {useRecordLease} from './RecordLease';
import {SnapshotStatus} from './SnapshotStatus';
import {Sidebar} from './Sidebar';
import {FolderActionsMenu,type FolderActionsAnchor} from './FolderActionsMenu';
import type {ProtectionTarget,OneOffTarget} from './ManualActions';
import type {DraftSeed} from './RulesPanel';
import {WindowControls} from './WindowControls';
import {useNavigationStatus} from './useNavigationStatus';
import {RootWriteAccess,type AuthorizationChange} from './RootWriteAccess';
import type {Root,Profile,Preview,Operation} from './domain';
import './theme.css';
import './linear-hazel.css';
import './experience.css';
type Entry={path:string;parent:string;name:string;extension:string;directory:boolean;size:number;files:number;modified:number|null;readonly:boolean;category:string;categories:Record<string,number>};
type Scan={id:string;rootId:string;entries:Entry[];warnings:string[];skipped:number;cancelled:boolean;timestamp:number;durationMs?:number;metadataMs?:number;storageMs?:number};
type ScanProgress={rootId:string;entries:number;files:number;bytes:number;elapsedMs:number;stage:'scanning'|'saving';previewEntries?:Entry[]};
const colors:Record<string,string>={'音乐':'#eab308','图片':'#38bdf8','视频':'#4ade80','文档':'#818cf8','压缩包':'#f59e0b','其他':'#94a3b8'};
const zhCollator=new Intl.Collator('zh-CN');
function bytes(n:number){if(!n)return '0 B';const i=Math.min(4,Math.floor(Math.log(n)/Math.log(1024)));return `${(n/1024**i).toLocaleString('zh-CN',{maximumFractionDigits:i?2:0})} ${['B','KB','MB','GB','TB'][i]}`;}
const SetupWizard=React.lazy(()=>import('./SetupWizard').then(m=>({default:m.SetupWizard})));
const FirstRunWelcome=React.lazy(()=>import('./FirstRunWelcome').then(m=>({default:m.FirstRunWelcome})));
const OrganizerPanel=React.lazy(()=>import('./OrganizerPanel').then(m=>({default:m.OrganizerPanel})));
const HistoryPanel=React.lazy(()=>import('./HistoryPanel').then(m=>({default:m.HistoryPanel})));
const SettingsPanel=React.lazy(()=>import('./SettingsPanel').then(m=>({default:m.SettingsPanel})));
const DuplicatesPanel=React.lazy(()=>import('./DuplicatesPanel').then(m=>({default:m.DuplicatesPanel})));
const FolderMonitorPanel=React.lazy(()=>import('./FolderMonitorPanel').then(m=>({default:m.FolderMonitorPanel})));
const SpotlightTour=React.lazy(()=>import('./SpotlightTour').then(m=>({default:m.SpotlightTour})));
const QuickLookModal=React.lazy(()=>import('./QuickLookModal').then(m=>({default:m.QuickLookModal})));
const EmptyFoldersModal=React.lazy(()=>import('./EmptyFoldersModal').then(m=>({default:m.EmptyFoldersModal})));
const CommandPalette=React.lazy(()=>import('./CommandPalette').then(m=>({default:m.CommandPalette})));
const ProtectionModal=React.lazy(()=>import('./ManualActions').then(m=>({default:m.ProtectionModal})));
const OneOffModal=React.lazy(()=>import('./ManualActions').then(m=>({default:m.OneOffModal})));
const FileExplainModal=React.lazy(()=>import('./ManualActions').then(m=>({default:m.FileExplainModal})));
export function App(){
 const editSessions=useEditSessions();const [editorExit,setEditorExit]=useState<boolean|null>(null);
 const [setupChecking,setSetupChecking]=useState(isTauri()),[welcomeOpen,setWelcomeOpen]=useState(false),[workspaceReady,setWorkspaceReady]=useState(false);
 const pendingSetupClose=useRef<boolean|null>(null);const [setupCloseRequest,setSetupCloseRequest]=useState(0),[setupWorking,setSetupWorking]=useState(false);
 const [setupStatus,setSetupStatus]=useState<SetupStatus|null>(null),[setupOpen,setSetupOpen]=useState(false),[upgradeOpen,setUpgradeOpen]=useState(false),[setupScan,setSetupScan]=useState<string|null>(null);
 const call=useCallback(async <T,>(cmd:string,args?:Record<string,unknown>):Promise<T>=>{if(!isTauri())throw new Error('请通过 Windows 桌面版运行，以访问本地目录。网页模式仅展示界面。');return invoke<T>(cmd,args);},[]);
 useEffect(()=>{if(!isTauri())return;let live=true;void call<SetupStatus>('onboarding_status').then(value=>{if(live&&value&&typeof value.needsSetup==='boolean'){setSetupStatus(value);setWelcomeOpen(value.needsSetup);}}).catch(()=>{}).finally(()=>{if(live)setSetupChecking(false);});return()=>{live=false;};},[]);
 async function completeSetup(result:SetupResult,scanFirst:boolean){pendingSetupClose.current=null;const [r,ru,p]=await Promise.all([call<Root[]>('root_list'),call<Rule[]>('rules_list'),call<Profile[]>('profiles_list')]);setRoots(r);setRules(ru);setProfiles(p);applyConfiguration(result.settings);setProfileId(result.profileId);if(result.rootId){setRootId(result.rootId);if(result.profileId)bindFolderProfile(result.rootId,result.profileId);}setPage('scanner');userNavigated.current=true;setSetupOpen(false);setSetupStatus(current=>current?{...current,needsSetup:false,showUpgrade:false}:null);setMessage(scanFirst&&result.rootId?'配置已保存 · 扫描完成后可点击「整理预览」查看分类效果':'基本配置已保存 · 文件整理仍需独立确认');if(scanFirst&&result.rootId)setSetupScan(result.rootId);}
 const [tourOpen,setTourOpen]=useState(false);
 const [helpRequest,setHelpRequest]=useState(0);
 const [availableUpdate,setAvailableUpdate]=useState<{latestVersion:string;notes:string;giteeUrl:string;githubUrl:string}|null>(null);
 useEffect(()=>{if(!isTauri())return;let enabled=false;try{enabled=window.localStorage.getItem('fileflow.updateCheckOnStartup')==='1';}catch{enabled=false;}if(!enabled)return;let live=true;const timer=setTimeout(()=>{void call<{hasUpdate:boolean;latestVersion:string;notes:string;giteeUrl:string;githubUrl:string}>('update_check').then(res=>{if(live&&res?.hasUpdate)setAvailableUpdate(res);}).catch(()=>{});},3500);return()=>{live=false;clearTimeout(timer);};},[]);
 function replayGuide(){if(!navigate('scanner'))return;setTourOpen(true);}
 function openHelp(){if(!navigate('settings'))return;setHelpRequest(v=>v+1);}
 async function dismissUpgrade(){if(!setupStatus)return;await action(async()=>{setSetupStatus(await call<SetupStatus>('onboarding_dismiss',{revision:setupStatus.revision}));setUpgradeOpen(false);});}
 const [configuration,setConfiguration]=useState<SettingsSnapshot|null>(null),[settingsDirty,setSettingsDirty]=useState(false),[settingsLocalDirty,setSettingsLocalDirty]=useState(false),[monitorDefaultsRequest,setMonitorDefaultsRequest]=useState(0),[settingsWorking,setSettingsWorking]=useState(false),[pendingNavigation,setPendingNavigation]=useState<string|null>(null),[leaving,setLeaving]=useState(false),[exitConfirm,setExitConfirm]=useState(false),[quitting,setQuitting]=useState(false);
 const settingsActions=useRef<SettingsActions|null>(null),configurationRef=useRef<SettingsSnapshot|null>(null),userNavigated=useRef(false);
 const settingsState=useRef({dirty:settingsDirty,working:settingsWorking});settingsState.current={dirty:settingsDirty,working:settingsWorking};
 const [previewOrigin,setPreviewOrigin]=useState<{page:string;label:string;rootId:string;profileId:string;scroll:ScrollPosition[]}|null>(null),[historyOpenRequest,setHistoryOpenRequest]=useState<{id:string;undo?:boolean;revision:number}>(),[fileRevision,setFileRevision]=useState(0);
 const [restoredScan,setRestoredScan]=useState(false);
 const [scanAttempt,setScanAttempt]=useState<'idle'|'cancelled'|'failed'>('idle');
 const [historyOrigin,setHistoryOrigin]=useState<{page:string;label:string;rootId:string;profileId:string;scroll:ScrollPosition[]}|null>(null);
 const [incomingDrop,setIncomingDrop]=useState<{origin:string;count:number}|null>(null);
 const [folderProfiles,setFolderProfiles]=useState<Record<string,string>>(()=>{try{const raw=window.localStorage.getItem('fileflow.folderProfiles');return raw?JSON.parse(raw):{};}catch{return{};}});
 const [directoriesRequest,setDirectoriesRequest]=useState(0);
 const [includeSpecial,setIncludeSpecial]=useState(false);
 const [queueCount,setQueueCount]=useState(0);
 const [profiles,setProfiles]=useState<Profile[]>([{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}]),[profileId,setProfileId]=useState('default'),[taskBusy,setTaskBusy]=useState(false),[historyRefresh,setHistoryRefresh]=useState(0),[initialPreview,setInitialPreview]=useState<Preview|null>(null);
 const [permissionUpdate,setPermissionUpdate]=useState<{revision:number;invalidatedBatches:string[]}>({revision:0,invalidatedBatches:[]});
 const [returnTask,setReturnTask]=useState<Preview['batch']|null>(null),[ruleOpenRequest,setRuleOpenRequest]=useState<{id:string|null;name:string;revision:number}>();
 const [ruleDraftSeed,setRuleDraftSeed]=useState<DraftSeed|undefined>();
 const [monitorCreateRequest,setMonitorCreateRequest]=useState<{rootId:string;profileId:string;revision:number}|undefined>();
 const [profileManagerRequest,setProfileManagerRequest]=useState<{tab:'settings'|'templates'|'backups';revision:number}|undefined>();
 const [monitoredRootIds,setMonitoredRootIds]=useState<Set<string>>(()=>new Set());
 const [monitorSummaries,setMonitorSummaries]=useState<{rootId:string;profileId:string;state:string;automatic:boolean}[]>([]);
 function openMonitorFor(targetRootId:string,targetProfileId:string){if(!targetProfileId||!rules.some(r=>(r.profileId||'default')===targetProfileId&&r.enabled)){setRootId(targetRootId);navigate('rules');setMessage('请先添加并启用此文件夹的整理规则，再开启监控。');return;}if(!navigate('monitor'))return;setMonitorCreateRequest({rootId:targetRootId,profileId:targetProfileId,revision:Date.now()});}
 function createRuleFromFilePath(filePath:string,mode:'ext'|'keyword'|'dir'|'exact',batch?:Preview['batch']){
  const norm=filePath.replace(/\\/g,'/');
  const parts=norm.split('/').filter(Boolean);
  const fileName=parts[parts.length-1]||norm;
  const parentDir=parts.length>1?parts.slice(0,-1).join('/'):'';
  const dot=fileName.lastIndexOf('.');
  const ext=dot>0?fileName.slice(dot+1).toLowerCase():'';
  const stem=dot>0?fileName.slice(0,dot):fileName;
  const rev=Date.now();
  let seed:{name:string;condition:Record<string,unknown>;targetFolder:string;revision:number};
  if(mode==='dir'&&parentDir){
   const leafDir=parts[parts.length-2]||parentDir;
   seed={name:`整理目录：${leafDir}`,condition:{type:'subdirectory',value:parentDir},targetFolder:`${leafDir}归档`,revision:rev};
  }else if(mode==='exact'){
   seed={name:`整理文件：${fileName}`,condition:{type:'nameEquals',value:fileName},targetFolder:'指定文件归档',revision:rev};
  }else if(mode==='keyword'){
   const token=stem.split(/[_\-\s.()（）【】[\]]+/).find(s=>s.length>=2)||stem.slice(0,12);
   seed={name:`包含「${token}」的文件`,condition:{type:'nameContains',value:token},targetFolder:`${token}归档`,revision:rev};
  }else if(ext){
   seed={name:`按类型整理 .${ext}`,condition:{type:'extension',value:ext},targetFolder:`${ext.toUpperCase()}归档`,revision:rev};
  }else{
   seed={name:`整理文件：${fileName}`,condition:{type:'nameEquals',value:fileName},targetFolder:'文件归档',revision:rev};
  }
  if(!navigate('rules'))return;
  if(batch){setRootId(batch.rootId);const bound=findBoundProfile(batch.rootId,profiles,folderProfiles,roots.length);if(bound===batch.profileId){setReturnTask(batch);}else{setReturnTask(null);setMessage('原任务使用旧规则，请为当前文件夹保存规则后生成新的整理预览。');}setProfileId(bound||'default');}
  setRuleDraftSeed(seed);
 }
 function createRuleFromSelected(mode:'ext'|'keyword'|'dir'|'exact'='ext'){
  if(!selected||!scan)return;
  const entry=scan.entries.find(e=>e.path===selected);
  if(!entry)return;
  if(entry.directory){
   if(!navigate('rules'))return;
   setRuleDraftSeed({name:`整理目录：${entry.name}`,condition:{type:'subdirectory',value:entry.path},targetFolder:`${entry.name}归档`,revision:Date.now()});
   return;
  }
  createRuleFromFilePath(entry.path,mode);
 }
 function inlineRoots(value:Root[]){setRoots(value);setRootId(id=>value.some(r=>r.id===id)?id:'');}
 function editTaskRule(op:Operation,preview:Preview){if(!navigate('rules'))return;setRootId(preview.batch.rootId);const bound=findBoundProfile(preview.batch.rootId,profiles,folderProfiles,roots.length);if(bound!==preview.batch.profileId){setReturnTask(null);setProfileId(bound||'default');setMessage('此任务使用历史规则方案。请编辑当前文件夹规则并生成新预览，原任务记录保持不变。');return;}const matches=rules.filter(r=>op.ruleId?r.id===op.ruleId:r.name===op.rule&&(r.profileId||'default')===preview.batch.profileId);const rule=matches.length===1?matches[0]:null;setReturnTask(preview.batch);setProfileId(rule?.profileId||preview.batch.profileId);setRuleOpenRequest(current=>({id:rule?.id||null,name:op.rule,revision:(current?.revision||0)+1}));}
 async function returnToTask(){if(!returnTask)return;const p=await call<Preview>('preview_rebuild',{id:returnTask.id,token:returnTask.token});setRootId(p.batch.rootId);setProfileId(p.batch.profileId);setInitialPreview(p);setReturnTask(null);navigate('organizer');setMessage('原任务已重新生成预览，请核对后单独确认执行');}
 useEffect(()=>{if(!isTauri())return;let live=true;let stop:(()=>void)|undefined;void listen<AuthorizationChange>('fileflow:inline-authorization-changed',event=>{if(!live)return;inlineRoots(event.payload.roots);setPermissionUpdate(current=>({revision:current.revision+1,invalidatedBatches:event.payload.invalidatedBatches}));setHistoryRefresh(v=>v+1);}).then(fn=>{if(live)stop=fn;else fn();}).catch(()=>{});return()=>{live=false;stop?.();};},[]);
 async function refreshRules(){const [rules,profiles]=await Promise.all([call<Rule[]>('rules_list'),call<Profile[]>('profiles_list')]);setRules(rules);setProfiles(profiles);setInitialPreview(null);setPlanRevision(v=>v+1);if(!profiles.some(p=>p.id===profileId))setProfileId(findBoundProfile(rootId,profiles,folderProfiles,roots.length)||'default');}
 function filesChanged(){setInitialPreview(null);setRestoredScan(true);setPlanRevision(v=>v+1);setHistoryRefresh(v=>v+1);setFileRevision(v=>v+1);setMessage('任务已记录，可查看本次结果或返回来源');}

 const [progress,setProgress]=useState<ScanProgress|null>(null),[elapsed,setElapsed]=useState(0);
 const [page,setPage]=useState('scanner'),[visitedPages,setVisitedPages]=useState<Set<string>>(()=>new Set(['scanner'])),[roots,setRoots]=useState<Root[]>([]),[rootId,setRootId]=useState(''),[scan,setScan]=useState<Scan|null>(null),[rules,setRules]=useState<Rule[]>([]),[planRevision,setPlanRevision]=useState(0),[busy,setBusy]=useState(false),[message,setMessage]=useState('就绪 · 请选择一个目录'),[error,setError]=useState(''),[query,setQuery]=useState(''),[categoryFilter,setCategoryFilter]=useState(''),[scanViewMode,setScanViewMode]=useState<'tree'|'largest'>('tree'),[sortBy,setSortBy]=useState<{key:'name'|'files'|'size'|'modified';dir:'asc'|'desc'}>({key:'size',dir:'desc'}),[open,setOpen]=useState(new Set([''])),[selected,setSelected]=useState(''),[limit,setLimit]=useState(0);
 useEffect(()=>{setVisitedPages(current=>current.has(page)?current:new Set([...current,page]));},[page]);
 const tableScrollRef=useRef<HTMLDivElement|null>(null),scrollRaf=useRef<number|null>(null);
 const [vScrollTop,setVScrollTop]=useState(0),[vViewportH,setVViewportH]=useState(640);
 const [quickLook,setQuickLook]=useState<{rootId:string;relativePath:string}|null>(null);
 const [emptyFolderRootId,setEmptyFolderRootId]=useState<string|null>(null);
 const [protectionTarget,setProtectionTarget]=useState<ProtectionTarget|null>(null),[protectionRevision,setProtectionRevision]=useState(0);
 const [oneOffTarget,setOneOffTarget]=useState<OneOffTarget|null>(null),[explainTarget,setExplainTarget]=useState<{rootId:string;profileId:string;path:string}|null>(null);
 async function saveOneOffRule(id:string){await action(async()=>{const rule=await call<Rule>('one_off_rule_draft',{id});if(!navigate('rules'))return;setProfileId(findBoundProfile(rootId,profiles,folderProfiles,roots.length)||'default');setRuleDraftSeed({name:rule.name,condition:rule.condition,targetFolder:rule.targetFolder,rule,revision:Date.now()});setMessage('已打开停用的规则草稿 · 请核对匹配范围与目标，保存后再决定是否启用');});}
 const [folderActions,setFolderActions]=useState<FolderActionsAnchor|null>(null);
 const [writeAccessRootId,setWriteAccessRootId]=useState<string|null>(null);
 const [cmdkOpen,setCmdkOpen]=useState(false);
 const folderActionsBlocked=busy||taskBusy||settingsWorking||editSessions.some(s=>s.busy)||setupOpen||welcomeOpen||tourOpen;
 function showFolderActions(anchor:FolderActionsAnchor){
  if(folderActionsBlocked||!roots.some(r=>r.id===anchor.rootId))return;
  setFolderActions(anchor);
 }
 function openWriteAccess(targetRootId:string){
  if(folderActionsBlocked||!roots.some(r=>r.id===targetRootId))return;
  setFolderActions(null);setWriteAccessRootId(targetRootId);
 }
 function openEmptyFolders(targetRootId:string){
  if(folderActionsBlocked||!roots.some(r=>r.id===targetRootId))return;
  setFolderActions(null);setEmptyFolderRootId(targetRootId);
 }
 useEffect(()=>{setFolderActions(null);},[page,rootId,folderActionsBlocked,cmdkOpen]);
 const [themeMode,setThemeMode]=useState<'light'|'dark'|'system'>(()=>{try{const v=window.localStorage.getItem('fileflow.themeMode');return v==='dark'||v==='light'||v==='system'?v:'light';}catch{return 'light';}});
 const [resolvedTheme,setResolvedTheme]=useState<'light'|'dark'>('light');
 const startRef=useRef<()=>Promise<void>>(async()=>{}),scanJob=useRef("");
 useEffect(()=>{
  try{window.localStorage.setItem('fileflow.themeMode',themeMode);}catch{}
  const apply=()=>{
   const resolved=themeMode==='system'?(window.matchMedia?.('(prefers-color-scheme: dark)').matches?'dark':'light'):themeMode;
   document.documentElement.dataset.theme=resolved;
   setResolvedTheme(resolved);
   if(isTauri())void emit('fileflow:theme-changed',resolved).catch(()=>{});
  };
  apply();
  if(themeMode!=='system'||!window.matchMedia)return;
  const mq=window.matchMedia('(prefers-color-scheme: dark)');
  mq.addEventListener?.('change',apply);
  return()=>mq.removeEventListener?.('change',apply);
 },[themeMode]);
 useEffect(()=>{
  const POPOVER_SEL='details.panel-more-menu[open], details.lh-split-dropdown[open], details.monitor-card-more[open], details.scan-record-options[open], details.settings-header-more[open]';
  const onGlobalKey=(e:KeyboardEvent)=>{
   if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='k'){
    if(setupOpen||welcomeOpen||tourOpen)return;
    if(!cmdkOpen&&document.querySelector('dialog[open]'))return;
    e.preventDefault();
    setCmdkOpen(v=>!v);
    return;
   }
   if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='f'){
    if(setupOpen||welcomeOpen||tourOpen||document.querySelector('dialog[open]'))return;
    const input=document.querySelector<HTMLInputElement>('section:not([hidden]) input[placeholder*="搜索"], section:not([hidden]) input[placeholder*="筛选"], .table-options input');
    if(input){e.preventDefault();input.focus();input.select();}
    return;
   }
   if(e.key==='F5'&&page==='scanner'&&rootId&&!busy&&!taskBusy&&configuration&&!document.querySelector('dialog[open]')){
    e.preventDefault();
    void startRef.current();
    return;
   }
   if(e.key==='Escape'){
    document.querySelectorAll<HTMLDetailsElement>(POPOVER_SEL).forEach(d=>d.removeAttribute('open'));
   }
  };
  const onPointerDown=(e:MouseEvent)=>{
   const target=e.target as Node|null;
   document.querySelectorAll<HTMLDetailsElement>(POPOVER_SEL).forEach(d=>{
    if(!target||!d.contains(target))d.removeAttribute('open');
   });
  };
  window.addEventListener('keydown',onGlobalKey);
  window.addEventListener('mousedown',onPointerDown);
  return()=>{window.removeEventListener('keydown',onGlobalKey);window.removeEventListener('mousedown',onPointerDown);};
 },[page,rootId,busy,taskBusy,configuration,cmdkOpen,setupOpen,welcomeOpen,tourOpen]);
 const selectedEntry=useMemo(()=>selected&&scan?scan.entries.find(e=>e.path===selected)||null:null,[selected,scan]);
 useEffect(()=>{
  if(page!=='scanner'||!selectedEntry||selectedEntry.directory||!rootId||quickLook)return;
  const onKey=(e:KeyboardEvent)=>{
   if(e.key!==' '||e.ctrlKey||e.metaKey||e.altKey)return;
   const el=document.activeElement as HTMLElement|null;
   if(el&&(el.tagName==='INPUT'||el.tagName==='TEXTAREA'||el.tagName==='SELECT'||el.tagName==='BUTTON'||el.isContentEditable))return;
   if(document.querySelector('dialog[open]'))return;
   e.preventDefault();
   setQuickLook({rootId,relativePath:selectedEntry.path});
  };
  window.addEventListener('keydown',onKey);
  return()=>window.removeEventListener('keydown',onKey);
 },[page,selectedEntry,rootId,quickLook]);
 function toggleSort(key:'name'|'files'|'size'|'modified'){setIndexOffset(0);setSortBy(cur=>cur.key===key?{key,dir:cur.dir==='desc'?'asc':'desc'}:{key,dir:key==='name'?'asc':'desc'});}
 const [indexOffset,setIndexOffset]=useState(0),[multiSelected,setMultiSelected]=useState<Set<string>>(new Set());
 const scanView=useRef({query,selected,open,limit,categoryFilter,scanViewMode,sortBy,scroll:vScrollTop,indexOffset,multiSelected}),scanViews=useRef(new Map<string,typeof scanView.current>()),pendingScanScroll=useRef<number|null>(null);scanView.current={query,selected,open,limit,categoryFilter,scanViewMode,sortBy,scroll:vScrollTop,indexOffset,multiSelected};
 useLayoutEffect(()=>{const id=rootId;return()=>{if(id)scanViews.current.set(id,{...scanView.current,open:new Set(scanView.current.open)});};},[rootId]);
 function applyConfiguration(value:SettingsSnapshot){configurationRef.current=value;setConfiguration(value);setIncludeSpecial(value.values.includeSpecial);setLimit(value.values.scanPageSize);}
 function navigate(target:string){userNavigated.current=true;if(page==='settings'&&settingsWorking){setMessage('请等待设置或维护操作完成');return false;}if(page==='settings'&&settingsDirty&&target!=='settings'){setPendingNavigation(target);return false;}if(target==='tasks')setIncomingDrop(null);setPage(target);return true;}
 function openPreview(p:Preview,label:string){const fromPage=page;if(!navigate('organizer'))return;if(fromPage!=='organizer')setPreviewOrigin({page:fromPage,label,rootId,profileId,scroll:captureScroll()});setRootId(p.batch.rootId);setProfileId(p.batch.profileId);setInitialPreview(p);}
 function returnToSource(){if(!previewOrigin||taskBusy)return;const source=previewOrigin;setRootId(source.rootId);setProfileId(source.profileId);setPage(source.page);restoreScroll(source.scroll);setPreviewOrigin(null);}
 function viewHistory(id:string,undo=false){const origin={page,label:({organizer:'整理预览',monitor:'监控运行记录',tasks:'待处理队列',duplicates:'查重'} as Record<string,string>)[page]||'来源页面',rootId,profileId,scroll:captureScroll()};if(!navigate('history'))return;if(!['history','exceptions'].includes(origin.page))setHistoryOrigin(origin);setHistoryOpenRequest(v=>({id,undo,revision:(v?.revision||0)+1}));}
 function returnFromHistory(){if(!historyOrigin||taskBusy)return;const source=historyOrigin;setRootId(source.rootId);setProfileId(source.profileId);setPage(source.page);restoreScroll(source.scroll);setHistoryOrigin(null);}
 function bindFolderProfile(rId:string,pId:string){
  if(!rId||!pId)return;
  setFolderProfiles(cur=>{
   if(cur[rId]===pId)return cur;
   const next={...cur,[rId]:pId};
   try{window.localStorage.setItem('fileflow.folderProfiles',JSON.stringify(next));}catch{}
   return next;
  });
 }
 function findBoundProfile(rId:string,list:Profile[],map:Record<string,string>,rootCount:number){
  if(!rId)return null;
  const owned=list.find(p=>Array.isArray(p.rootIds)&&p.rootIds.length===1&&p.rootIds[0]===rId);
  if(owned)return owned.id;
  const saved=map[rId];
  if(saved){
   const target=list.find(p=>p.id===saved);
   if(target&&!(Array.isArray(target.rootIds)&&target.rootIds.length>0&&!target.rootIds.includes(rId)))return target.id;
  }
  const multi=list.find(p=>Array.isArray(p.rootIds)&&p.rootIds.includes(rId));
  if(multi)return multi.id;
  if(rootCount<=1)return list.find(p=>p.id==='default'&&(!p.rootIds.length||p.rootIds.includes(rId)))?.id||null;
  return null;
 }
 function handleProfileChange(nextId:string){
  if(rootId){
   const next=profiles.find(p=>p.id===nextId);
   const owned=profiles.find(p=>p.rootIds.length===1&&p.rootIds[0]===rootId);
   if(!next||(next.rootIds.length>0&&!next.rootIds.includes(rootId))){setError('该方案不适用于当前目录，请复制所需规则到当前目录');return;}
   if(owned&&owned.id!==nextId){setError('当前目录已有独立方案，请通过复制规则或管理该方案调整，不直接替换绑定');return;}
  }
  setInitialPreview(null);
  setProfileId(nextId);
  if(rootId)bindFolderProfile(rootId,nextId);
 }
 function uniqueProfileName(base:string,list:Profile[]){
  const clean=(base.trim()||'专属方案').slice(0,32);
  if(!list.some(p=>p.name===clean))return clean;
  for(let i=2;i<50;i++){
   const candidate=`${clean.slice(0,28)} ${i}`;
   if(!list.some(p=>p.name===candidate))return candidate;
  }
  return `${clean.slice(0,24)} ${Date.now()%1000}`;
 }
 async function ensureDedicatedProfile(targetRootId:string):Promise<string>{
  const owned=profiles.find(p=>p.rootIds.length===1&&p.rootIds[0]===targetRootId);
  if(owned)return owned.id;
  const existing=findBoundProfile(targetRootId,profiles,folderProfiles,roots.length);
  const targetRoot=roots.find(r=>r.id===targetRootId);
  const folderLabel=targetRoot?(targetRoot.name||displayPath(targetRoot.path).split(/[\\/]/).filter(Boolean).pop()||displayPath(targetRoot.path)):'目录';
  const name=uniqueProfileName(`${folderLabel} 规则`,profiles);
  const id=existing?await call<string>('profile_make_dedicated',{rootId:targetRootId,sourceId:existing,name}):crypto.randomUUID();
  if(!existing)await call('profile_save',{profile:{id,name,enabled:true,rootIds:[targetRootId],monitorEnabled:false,intervalSeconds:60}});
  await refreshRules();
  bindFolderProfile(targetRootId,id);
  setProfileId(id);
  return id;
 }
 async function duplicateAsDedicated(){
  if(!rootId||!profileId)return;
  const folderLabel=activeFolderName||'目录';
  await action(async()=>{
   const newId=await ensureDedicatedProfile(rootId);
   setInitialPreview(null);
   setProfileId(newId);
   setMessage(`已将「${folderLabel}」转为独立规则；若原先有监控，请在监控页核对并恢复。`);
  });
 }
 async function importTemplateIntoFolder(templateId:string){
  if(!rootId){
   await action(async()=>{
    const newId=await call<string>('profile_from_template',{id:templateId});
    const latest=await call<Profile[]>('profiles_list');
    const created=latest.find(p=>p.id===newId);
    if(created)await call('profile_save',{profile:{...created,enabled:true}});
    await refreshRules();
    setProfileId(newId);
    setMessage('已创建并启用模板方案');
   });
   return;
  }
  await action(async()=>{
   const targetId=await ensureDedicatedProfile(rootId);
   const count=await call<number>('profile_import_template_rules',{templateId,profileId:targetId,rootId});
   await refreshRules();
   setInitialPreview(null);
   setPlanRevision(v=>v+1);
   setMessage(`已为「${activeFolderName||'当前目录'}」导入 ${count} 条模板规则（仅对当前目录生效）`);
  });
 }
 async function copyRulesFromSource(sourceProfileId:string,sourceLabel:string){
  if(!rootId)return;
  const sourceRules=rules.filter(r=>(r.profileId||'default')===sourceProfileId);
  if(!sourceRules.length){setMessage(`「${sourceLabel}」暂无可复制的规则`);return;}
  await action(async()=>{
   const targetId=await ensureDedicatedProfile(rootId);
   const count=await call<number>('profile_copy_folder_rules',{rootId,sourceId:sourceProfileId,targetId});
   await refreshRules();
   setInitialPreview(null);
   setPlanRevision(v=>v+1);
   setMessage(`已从「${sourceLabel}」复制 ${count} 条独立规则到「${activeFolderName||'当前目录'}」，后续修改互不影响`);
  });
 }
 async function previewScanned(targetRootId?:string,label='文件扫描'){const target=targetRootId||rootId;if(!target||taskBusy)return;const bound=findBoundProfile(target,profiles,folderProfiles,roots.length);if(roots.length>1&&!bound){setPage('rules');setMessage(`「${activeFolderName||'当前目录'}」还没有整理规则，请先添加规则或套用场景模板`);return;}const effectiveProfile=bound||profileId;setTaskBusy(true);setError('');try{openPreview(await call<Preview>('preview_create',{rootId:target,profileId:effectiveProfile}),label);}catch(e){setError(String(e));}finally{setTaskBusy(false);}}
 async function finishNavigation(save:boolean){if(!pendingNavigation)return;setLeaving(true);try{if(save&&!(await settingsActions.current?.save())){setPendingNavigation(null);return;}if(!save)settingsActions.current?.discard();const target=pendingNavigation;setPendingNavigation(null);if(target==='__close__')await closeDesktop(false);else if(target==='__exit__')setExitConfirm(true);else setPage(target);}catch(e){setError(String(e));}finally{setLeaving(false);}}
 useEffect(()=>{if(!isTauri())return;let live=true;void call<SettingsSnapshot>('settings_get').then(value=>{if(!live)return;applyConfiguration(value);if(!userNavigated.current)setPage(value.values.startupPage);}).catch(e=>{if(live)setError(`全局设置加载失败：${String(e)}`);});let stop:(()=>void)|undefined;void listen<SettingsSnapshot>('fileflow:settings-changed',event=>{if(live)applyConfiguration(event.payload);}).then(fn=>{if(!live)fn();else stop=fn;}).catch(()=>{});return()=>{live=false;stop?.();};},[]);
 async function closeDesktop(exit:boolean,confirmed=false){try{const result=await call<string>('desktop_close',{exit,confirmed});if(result==='confirmExit')setExitConfirm(true);if(result==='quitting'){setQuitting(true);setExitConfirm(false);}if(result==='hidden')setMessage('已转入系统托盘，监控在后台继续运行');}catch(e){setError(String(e));}}
 async function requestDesktop(exit:boolean){if(setupOpen){if(setupWorking){setMessage('请等待引导配置保存完成');return;}pendingSetupClose.current=exit;setSetupCloseRequest(v=>v+1);return;}if(editSessions.some(s=>s.busy)){setMessage('请等待当前编辑或试算完成后关闭');return;}if(!exit&&configurationRef.current?.values.closeBehavior==='tray'){try{const status=await call<{trayReady:boolean}>('desktop_status');if(status.trayReady){const result=await call<string>('desktop_close',{exit:false,confirmed:false});if(result==='hidden'){setMessage('已转入托盘，未保存编辑保留，恢复窗口可继续');return;}}}catch{setMessage('托盘暂不可用，请处理未保存内容后退出');}}if(editSessions.some(s=>s.dirty)){setEditorExit(exit);return;}if(settingsState.current.working){setMessage('请等待设置或维护操作完成后关闭');return;}if(settingsState.current.dirty){setPendingNavigation(exit?'__exit__':'__close__');return;}if(exit)setExitConfirm(true);else void closeDesktop(false);}
 const desktopRequest=useRef(requestDesktop);desktopRequest.current=requestDesktop;
 useEffect(()=>{if(!isTauri())return;let live=true;let stop:(()=>void)|undefined;void listen<string>('fileflow:desktop-request',event=>desktopRequest.current(event.payload==='exit')).then(fn=>{if(live)stop=fn;else fn();}).catch(()=>{});return()=>{live=false;stop?.();};},[]);

 const changeContext=useRef({rootId,roots,rules,profileId,initialPreview});changeContext.current={rootId,roots,rules,profileId,initialPreview};
 useEffect(()=>{if(!isTauri())return;let disposed=false;let stop:(()=>void)|undefined;
  void listen<{rootIds?:string[]}|null>('fileflow:files-changed',event=>{
   const context=changeContext.current,ids=event.payload?.rootIds;
   const normal=(path:string)=>displayPath(path).replace(/\\/g,'/').replace(/\/+$/,'').toLowerCase();
   const affected=(id:string)=>!ids||ids.includes(id)||ids.some(other=>{
    const a=context.roots.find(r=>r.id===id),b=context.roots.find(r=>r.id===other);
    if(!a||!b)return false;
    const x=normal(a.path),y=normal(b.path);return x===y||x.startsWith(y+'/')||y.startsWith(x+'/');
   });
   setHistoryRefresh(v=>v+1);
   const sourceChanged=!!context.rootId&&affected(context.rootId);
   const targets=context.rules.filter(r=>(r.profileId||'default')===(context.initialPreview?.batch.profileId||context.profileId)).flatMap(r=>[r.targetRootId,...(r.actions||[]).map(a=>a.targetRootId)]).filter((id):id is string=>!!id);
   const targetChanged=targets.some(affected)||(context.initialPreview?.rows||[]).some(op=>affected(op.sourceRootId)||affected(op.targetRootId));
   if(sourceChanged){setRestoredScan(true);setFileRevision(v=>v+1);}
   if(sourceChanged||targetChanged){setInitialPreview(null);setPlanRevision(v=>v+1);setMessage('相关文件已变化 · 请重新检查整理预览');}
  }).then(fn=>{if(disposed)fn();else stop=fn;}).catch(()=>{});return()=>{disposed=true;stop?.();};},[]);
 const navigateRef=useRef(navigate);navigateRef.current=navigate;
 useEffect(()=>{if(!isTauri())return;let live=true;const stops:(()=>void)[]=[];void listen('fileflow:open-attention',()=>navigateRef.current('exceptions')).then(fn=>live?stops.push(fn):fn()).catch(()=>{});void listen('fileflow:open-monitor',()=>navigateRef.current('monitor')).then(fn=>live?stops.push(fn):fn()).catch(()=>{});void listen<{origin?:string;paths?:string[]}>('fileflow:drop-proposal',e=>{if(!live)return;const origin=e.payload?.origin==='contextMenu'?'右键菜单':e.payload?.origin==='sendTo'?'发送到':e.payload?.origin==='modernMenu'?'现代菜单':e.payload?.origin==='commandLine'?'命令行':'窗口拖放';const count=e.payload?.paths?.length||0;setIncomingDrop({origin,count});setMessage(`收到${origin}投递（${count} 项）· 可在「待处理队列」选择方案生成预览`);}).then(fn=>live?stops.push(fn):fn()).catch(()=>{});return()=>{live=false;stops.forEach(fn=>fn());};},[]);
 useRecordLease(call,'scans',scan?.id,page==='scanner');
 const generation=useRef(0);const root=roots.find(r=>r.id===rootId);const emptyFolderRoot=roots.find(r=>r.id===emptyFolderRootId);const total=scan?.entries[0];
 useEffect(()=>{if(!isTauri())return;let disposed=false;let stop:(()=>void)|undefined;let revision=0;
  void listen('fileflow:configuration-changed',()=>{const request=++revision;setInitialPreview(null);setPlanRevision(v=>v+1);setMessage('配置已变化 · 请重新生成预览；用于自动整理的监控需重新确认授权');
   void Promise.all([call<Root[]>('root_list'),call<Rule[]>('rules_list'),call<Profile[]>('profiles_list')]).then(([roots,rules,profiles])=>{if(disposed||request!==revision)return;setRoots(roots);setRules(rules);setProfiles(profiles);setRootId(id=>roots.some(r=>r.id===id)?id:'');setProfileId(id=>profiles.some(p=>p.id===id)?id:'default');}).catch(e=>{if(!disposed)setError(String(e));});
  }).then(fn=>{if(disposed)fn();else stop=fn;}).catch(()=>{});return()=>{disposed=true;stop?.();};
 },[]);
 useEffect(()=>{if(!isTauri())return;let alive=true,generation=0,lastRefresh=0;const stops:(()=>void)[]=[];
  const refresh=async(force=false)=>{const now=Date.now();if(!force&&now-lastRefresh<2000)return;lastRefresh=now;const n=++generation;try{const [monitors,status]=await Promise.all([call<{rootId:string;profileId:string;state:string;automatic:boolean}[]>('folder_monitor_list'),call<{monitoringPaused:boolean}>('desktop_status')]);if(alive&&n===generation){setMonitorSummaries(monitors);setMonitoredRootIds(new Set(status.monitoringPaused?[]:monitors.filter(m=>m.state==='running').map(m=>m.rootId)));}}catch{/* Preserve the last known state until a successful refresh. */}};
  void refresh(true);for(const name of ['fileflow:background-changed','fileflow:configuration-changed'])void listen(name,()=>void refresh(true)).then(stop=>alive?stops.push(stop):stop()).catch(()=>{});const onFocus=()=>void refresh(false);window.addEventListener('focus',onFocus);return()=>{alive=false;stops.forEach(stop=>stop());window.removeEventListener('focus',onFocus);};
 },[]);
 const navigationStatus=useNavigationStatus(call,historyRefresh);
 async function action(fn:()=>Promise<void>){setError('');try{await fn();}catch(e){setError(String(e));}}
 useEffect(()=>{if(isTauri())void action(async()=>{const [roots,rules,profiles]=await Promise.all([call<Root[]>('root_list'),call<Rule[]>('rules_list'),call<Profile[]>('profiles_list')]);setRoots(roots);setRules(rules);setProfiles(profiles);let savedRoot='';try{savedRoot=window.localStorage.getItem('fileflow.lastRootId')||'';}catch{}if(savedRoot&&roots.some(r=>r.id===savedRoot)){setRootId(prev=>prev||savedRoot);const bound=findBoundProfile(savedRoot,profiles,folderProfiles,roots.length);if(bound)setProfileId(bound);}else{if(savedRoot){try{window.localStorage.removeItem('fileflow.lastRootId');}catch{}}const prefId=configurationRef.current?.values.defaultProfileId;if(!userNavigated.current&&prefId){setProfileId(profiles.find(p=>p.id===prefId&&p.enabled!==false)?.id||profiles.find(p=>p.enabled!==false)?.id||'default');}}setWorkspaceReady(true);});},[]);
 useEffect(()=>{if(!configuration||!workspaceReady||userNavigated.current||rootId)return;const prefId=configuration.values.defaultProfileId;setProfileId(profiles.find(p=>p.id===prefId&&p.enabled!==false)?.id||profiles.find(p=>p.enabled!==false)?.id||'default');},[configuration?.values.defaultProfileId,workspaceReady]);
 useEffect(()=>{if(!rootId)return;try{window.localStorage.setItem('fileflow.lastRootId',rootId);}catch{}},[rootId]);
 // Preserve the legacy single-folder association before another directory is added.
 useEffect(()=>{if(!workspaceReady||roots.length!==1)return;const id=roots[0].id;if(folderProfiles[id])return;const bound=findBoundProfile(id,profiles,folderProfiles,1);if(bound)bindFolderProfile(id,bound);},[workspaceReady,roots,profiles,folderProfiles]);
 const loadedScanRoot=useRef('');
 useEffect(()=>{generation.current++;loadedScanRoot.current='';setScan(null);setRestoredScan(false);setScanAttempt('idle');setPlanRevision(v=>v+1);const view=scanViews.current.get(rootId);pendingScanScroll.current=view?.scroll??0;setIndexOffset(view?.indexOffset??0);setMultiSelected(new Set(view?.multiSelected||[]));setCategoryFilter(view?.categoryFilter||'');setScanViewMode(view?.scanViewMode||'tree');setSortBy(view?.sortBy||{key:'size',dir:'desc'});setQuery(view?.query||'');setSelected(view?.selected||'');setOpen(view?.open||new Set(['']));setLimit(view?.limit||configurationRef.current?.values.scanPageSize||0);},[rootId]);
 useEffect(()=>{if(!rootId||!configuration||!configuration.values.restoreSnapshot||page!=='scanner'||loadedScanRoot.current===rootId)return;loadedScanRoot.current=rootId;const g=++generation.current;void action(async()=>{const s=await call<Scan|null>('scan_latest',{rootId});if(g===generation.current){setScan(s);setRestoredScan(!!s);if(s)setMessage(s.cancelled?'已恢复未完成的扫描结果 · 请重新扫描':'已恢复历史扫描快照 · 文件可能已变化');}});},[rootId,!!configuration,page]);
 async function pick(){if(busy||taskBusy)return;await action(async()=>{if(roots.length===1){const old=findBoundProfile(roots[0].id,profiles,folderProfiles,1);if(old)bindFolderProfile(roots[0].id,old);}const r=await call<Root|null>('select_directory');if(r){const nextRoots=await call<Root[]>('root_list');setRoots(nextRoots);setRootId(r.id);const bound=findBoundProfile(r.id,profiles,folderProfiles,nextRoots.length);setProfileId(bound||'default');if(!isFolderWorkspace)setPage('scanner');setMessage('目录已授权 · 只读');}});}
 async function launchSandbox(){await action(async()=>{const res=await call<{root:Root;roots:Root[];createdFiles:number;path:string}>('sandbox_create');setRoots(res.roots);setRootId(res.root.id);const [nextRules,nextProfiles]=await Promise.all([call<Rule[]>('rules_list'),call<Profile[]>('profiles_list')]);setRules(nextRules);setProfiles(nextProfiles);const bound=findBoundProfile(res.root.id,nextProfiles,folderProfiles,res.roots.length);setProfileId(bound||'default');if(bound)bindFolderProfile(res.root.id,bound);setSetupScan(res.root.id);setPage('scanner');setMessage('安全演练目录已就绪（含 8 个示例文件、1 组重复文件与专属示例规则），可直接点「生成整理预览」体验完整闭环');});}
 async function cleanupSandbox(){await action(async()=>{const nextRoots=await call<Root[]>('sandbox_cleanup',{confirmed:true});setRoots(nextRoots);setRootId(id=>nextRoots.some(r=>r.id===id)?id:'');setPlanRevision(v=>v+1);setMessage('安全演练目录及示例文件已安全移除');});}
 const hasSandbox=roots.some(r=>r.name==='FileFlow_安全演练');
 async function start(){
  if(!rootId||busy||taskBusy||!configuration||scanJob.current)return;
  const jobId=crypto.randomUUID();scanJob.current=jobId;
  const g=++generation.current;setInitialPreview(null);setBusy(true);setScanAttempt('idle');setPlanRevision(v=>v+1);setProgress(null);setElapsed(0);setMessage('正在扫描目录…');
  const started=performance.now();let active=true,polling=false;
  const timer=setInterval(()=>{
   setElapsed((performance.now()-started)/1000);
   if(polling)return;polling=true;
   void call<ScanProgress|null>('scan_progress',{rootId,jobId}).then(p=>{if(active&&p)setProgress(p);}).catch(()=>{}).finally(()=>{polling=false;});
  },200);
  try{setError('');const s=await call<Scan>('scan_start',{rootId,includeSpecial,jobId});if(g===generation.current){if(s.cancelled&&scan){setRestoredScan(true);setScanAttempt('cancelled');}else{setScan(s);setRestoredScan(false);setIndexOffset(0);}setLimit(previous=>previous||configurationRef.current?.values.scanPageSize||s.entries.length);setMessage(s.cancelled?(scan?'扫描已取消 · 保留上次完整快照':'扫描已取消 · 当前结果不完整'):`扫描完成 · ${((performance.now()-started)/1000).toFixed(2)} 秒 · ${s.skipped} 项已跳过`);}}
  catch(e){if(g===generation.current){if(scan)setRestoredScan(true);setScanAttempt('failed');setError(String(e));setMessage('扫描失败 · 如有列表则仍为上次结果，请重试');}}
  finally{active=false;clearInterval(timer);if(scanJob.current===jobId){scanJob.current="";setBusy(false);setProgress(null);}}
 }
 startRef.current=start;
 useEffect(()=>{if(setupScan&&rootId===setupScan&&configuration&&!busy&&!taskBusy){setSetupScan(null);void start();}},[setupScan,rootId,configuration]);
 async function cancelScan(){const jobId=scanJob.current;if(!jobId)return;setMessage('正在取消…');await action(async()=>{await call('scan_cancel',{jobId});});}
 // Build and sort once per snapshot / sort change, rather than again on every expand/filter.
 const compareEntries=useCallback((a:Entry,b:Entry)=>{
  const dirDiff=Number(b.directory)-Number(a.directory);
  if(dirDiff!==0)return dirDiff;
  const mult=sortBy.dir==='asc'?1:-1;
  let cmp=0;
  if(sortBy.key==='name')cmp=zhCollator.compare(a.name,b.name);
  else if(sortBy.key==='files')cmp=a.files-b.files;
  else if(sortBy.key==='modified')cmp=(a.modified||0)-(b.modified||0);
  else cmp=a.size-b.size;
  return cmp!==0?cmp*mult:zhCollator.compare(a.name,b.name);
 },[sortBy]);
 const flatMode=scanViewMode==='largest'||!!query||!!categoryFilter;
 const children=useMemo(()=>{const map=new Map<string,Entry[]>();if(!scan||flatMode)return map;for(let i=1;i<scan.entries.length;i++){const e=scan.entries[i];let list=map.get(e.parent);if(!list){list=[];map.set(e.parent,list);}list.push(e);}return map;},[scan,flatMode]);
 const sortedChildren=useMemo(()=>new Map<string,Entry[]>(),[children,compareEntries]);
 const directoryCount=useMemo(()=>scan?.entries.reduce((n,e)=>n+Number(e.directory),0)||0,[scan]);
 const [debouncedQuery,setDebouncedQuery]=useState(query);
 useEffect(()=>{const timer=setTimeout(()=>setDebouncedQuery(query),160);return()=>clearTimeout(timer);},[query]);
 const entryByPath=useMemo(()=>new Map(scan?.entries.map(e=>[e.path,e])||[]),[scan]);
 const searchable=useMemo(()=>!scan||!flatMode?[]:scan.entries.slice(1).map(entry=>({entry,key:entry.path.toLowerCase()})),[scan,flatMode]);
 const indexLimit=Math.min(1000,Math.max(100,configuration?.values.scanPageSize||500));
 const indexSignature=JSON.stringify([scan?.id,rootId,query,categoryFilter,scanViewMode,sortBy,indexOffset,indexLimit]);
 type IndexResult={paths:string[];total:number;offset:number};
 const [indexed,setIndexed]=useState<{signature:string;result:IndexResult|null}|null>(null);
 useEffect(()=>{if(!scan||!flatMode||query!==debouncedQuery||page!=='scanner')return;if(sortBy.key==='name'){setIndexed({signature:indexSignature,result:null});return;}let live=true;void call<IndexResult|null>('scan_index_page',{query:{rootId,scanId:scan.id,query:debouncedQuery,category:categoryFilter,filesOnly:scanViewMode==='largest'||!!categoryFilter,sort:sortBy.key,direction:sortBy.dir,offset:indexOffset,limit:indexLimit}}).then(result=>{if(live)setIndexed({signature:indexSignature,result});}).catch(()=>{if(live)setIndexed({signature:indexSignature,result:null});});return()=>{live=false;};},[indexSignature,debouncedQuery,page,flatMode]);
 const activeIndex=flatMode&&indexed?.signature===indexSignature?indexed.result:null;
 useEffect(()=>{if(activeIndex&&activeIndex.offset>0&&activeIndex.offset>=activeIndex.total){setIndexOffset(activeIndex.total?Math.floor((activeIndex.total-1)/indexLimit)*indexLimit:0);}},[activeIndex,indexLimit]);
 const indexPending=!!scan&&flatMode&&indexed?.signature!==indexSignature;
 const rows=useMemo(()=>{if(!scan||indexPending)return [];if(activeIndex)return activeIndex.paths.flatMap(path=>{const entry=entryByPath.get(path);return entry?[{entry,depth:0}]:[];});const out:{entry:Entry;depth:number}[]=[];function walk(p:string,d:number){let list=sortedChildren.get(p);if(!list){const raw=children.get(p);list=raw?[...raw].sort(compareEntries):[];sortedChildren.set(p,list);}for(const e of list){out.push({entry:e,depth:d});if(e.directory&&open.has(e.path))walk(e.path,d+1);}}if(flatMode){const needle=debouncedQuery.toLowerCase();const matched=searchable.filter(({entry:e,key})=>!((scanViewMode==='largest'||categoryFilter)&&e.directory)&&(!categoryFilter||e.category===categoryFilter)&&(!needle||key.includes(needle))).map(x=>x.entry);matched.sort(compareEntries);for(const e of matched)out.push({entry:e,depth:0});}else walk('',0);return out;},[scan,indexPending,activeIndex,entryByPath,children,sortedChildren,open,debouncedQuery,categoryFilter,scanViewMode,compareEntries,flatMode,searchable]);
 const visibleRows=useMemo(()=>activeIndex||scanViewMode==='largest'||!limit||rows.length<=limit?rows:rows.slice(0,limit),[rows,limit,scanViewMode,activeIndex]);
 const partialRows=useMemo(()=>{const needle=debouncedQuery.toLowerCase();return (progress?.previewEntries||[]).filter(e=>!needle||e.path.toLowerCase().includes(needle)).sort(compareEntries);},[progress,debouncedQuery,compareEntries]);
 const ROW_HEIGHT=28,V_OVERSCAN=18;
 const shouldVirtualize=visibleRows.length>80;
 const vStart=shouldVirtualize?Math.max(0,Math.floor(Math.max(0,vScrollTop-30)/ROW_HEIGHT)-V_OVERSCAN):0;
 const vEnd=shouldVirtualize?Math.min(visibleRows.length,Math.ceil((vScrollTop+vViewportH)/ROW_HEIGHT)+V_OVERSCAN):visibleRows.length;
 const renderedRows=useMemo(()=>visibleRows.slice(vStart,vEnd),[visibleRows,vStart,vEnd]);
 useEffect(()=>{if(pendingScanScroll.current!==null){if(scan&&page==='scanner'&&tableScrollRef.current){const top=pendingScanScroll.current;pendingScanScroll.current=null;tableScrollRef.current.scrollTop=top;setVScrollTop(top);}return;}if(tableScrollRef.current)tableScrollRef.current.scrollTop=0;setVScrollTop(0);},[rootId,scan?.id,scanViewMode,categoryFilter,query,sortBy]);
 useLayoutEffect(()=>{if(page==='scanner'&&scan&&tableScrollRef.current){const top=pendingScanScroll.current??vScrollTop;pendingScanScroll.current=null;tableScrollRef.current.scrollTop=top;setVScrollTop(top);}},[page,scan?.id]);
 useEffect(()=>{const el=tableScrollRef.current;if(!el||page!=='scanner'||!scan)return;const measure=()=>setVViewportH(el.clientHeight||640);measure();if(typeof ResizeObserver==='undefined')return;const ro=new ResizeObserver(measure);ro.observe(el);return()=>ro.disconnect();},[page,scan?.id]);
 useEffect(()=>()=>{if(scrollRaf.current!==null)cancelAnimationFrame(scrollRaf.current);},[]);
 const onTableScroll=useCallback(()=>{if(scrollRaf.current!==null)return;scrollRaf.current=requestAnimationFrame(()=>{scrollRaf.current=null;setVScrollTop(tableScrollRef.current?.scrollTop??0);});},[]);
 const scannerFiles=useMemo(()=>rows.filter(r=>!r.entry.directory).map(r=>r.entry.path),[rows]);
 const quickLookIdx=quickLook&&page==='scanner'&&quickLook.rootId===rootId?scannerFiles.indexOf(quickLook.relativePath):-1;
 function stepQuickLook(delta:-1|1){
  if(quickLookIdx<0||!rootId)return;
  const nextPath=scannerFiles[quickLookIdx+delta];
  if(!nextPath)return;
  setSelected(nextPath);
  setQuickLook({rootId,relativePath:nextPath});
 }
 const selectionAnchor=useRef('');
 function selectScanEntry(path:string,mods:{ctrlKey:boolean;metaKey:boolean;shiftKey:boolean}){
  if(mods.shiftKey){const a=rows.findIndex(r=>r.entry.path===(selectionAnchor.current||selected)),b=rows.findIndex(r=>r.entry.path===path);if(a>=0&&b>=0){const range=rows.slice(Math.min(a,b),Math.max(a,b)+1).map(r=>r.entry.path);setMultiSelected(new Set([...(mods.ctrlKey||mods.metaKey?multiSelected:[]),...range].slice(0,10000)));setSelected(path);return;}}
  selectionAnchor.current=path;
  if(mods.ctrlKey||mods.metaKey){const next=new Set(multiSelected.size?multiSelected:(selected?[selected]:[]));if(next.has(path))next.delete(path);else if(next.size<10000)next.add(path);setMultiSelected(next);setSelected(next.has(path)?path:[...next].at(-1)||'');}
  else{setMultiSelected(new Set());setSelected(path);}
 }
 function scanRowKey(e:React.KeyboardEvent<HTMLTableRowElement>,path:string){
  if(e.target!==e.currentTarget)return;
  if(['ArrowDown','ArrowUp','Home','End'].includes(e.key)){e.preventDefault();const index=rows.findIndex(r=>r.entry.path===path),at=e.key==='Home'?0:e.key==='End'?Math.min(rows.length,limit||rows.length)-1:index+(e.key==='ArrowDown'?1:-1),next=rows[at];if(!next)return;selectScanEntry(next.entry.path,{ctrlKey:false,metaKey:false,shiftKey:e.shiftKey});if(tableScrollRef.current&&shouldVirtualize)tableScrollRef.current.scrollTop=Math.max(0,at*ROW_HEIGHT-vViewportH/2);requestAnimationFrame(()=>requestAnimationFrame(()=>{const row=document.querySelector<HTMLElement>(`tr[data-entry-path="${CSS.escape(next.entry.path)}"]`);row?.focus({preventScroll:true});row?.scrollIntoView({block:'nearest'});}));}
  if(e.key==='Enter'){e.preventDefault();const entry=entryByPath.get(path);if(entry?.directory){setOpen(current=>{const next=new Set(current);next.has(path)?next.delete(path):next.add(path);return next;});}else if(entry)setQuickLook({rootId,relativePath:path});}
 }
 function assertRuleScope(id:string){
  if(!rootId)return;
  const existing=rules.find(r=>r.id===id);
  if(!existing)return;
  const bound=findBoundProfile(rootId,profiles,folderProfiles,roots.length);
  if((existing.profileId||'default')!==bound)throw Error('规则不属于当前目录，请刷新后重试');
  const owner=profiles.find(p=>p.id===bound);
  if(roots.length>1&&!(owner?.rootIds.length===1&&owner.rootIds[0]===rootId))throw Error('当前仍为旧版共用方案，请先转为独立规则，再修改已有规则');
 }
 async function saveRule(rule:Rule):Promise<Rule>{let targetProfileId=rule.profileId||profileId;const existing=rules.find(r=>r.id===rule.id);if(rootId){if(existing){assertRuleScope(rule.id);const currentPid=existing.profileId||'default';if(rule.profileId&&rule.profileId!==currentPid&&rule.profileId!=='default')throw Error('当前目录的规则不能直接更换所属方案');targetProfileId=currentPid;}else{targetProfileId=await ensureDedicatedProfile(rootId);}}const savedRule={...rule,profileId:targetProfileId};await call('rule_save',{rule:savedRule});const nextRules=await call<Rule[]>('rules_list');setRules(nextRules);if(rootId)bindFolderProfile(rootId,targetProfileId);setInitialPreview(null);const matchedMonitors=monitorSummaries.filter(m=>m.state!=='stopped'&&(m.profileId===targetProfileId||(rootId&&m.rootId===rootId)));const hasAuto=matchedMonitors.some(m=>m.automatic),hasPreview=matchedMonitors.some(m=>!m.automatic);setMessage(!savedRule.enabled?'规则已保存（已停用）· 启用后才会参与匹配':hasAuto?'规则已保存并启用 · 关联目录的自动整理需在「文件夹监控」重新确认授权':hasPreview?'规则已保存并启用 · 监控仅生成待确认预览，不会自动移动文件':'规则已保存并启用 · 不会自动执行，可点击「生成整理预览」检查效果');setPlanRevision(v=>v+1);return nextRules.find(r=>r.id===rule.id)||savedRule;}
 async function deleteRule(id:string){assertRuleScope(id);await call('rule_delete',{id});setRules(await call<Rule[]>('rules_list'));setInitialPreview(null);setMessage('规则已删除');setPlanRevision(v=>v+1);}
 async function toggleRule(id:string,enabled:boolean){assertRuleScope(id);const updated=await call<Rule>('rule_set_enabled',{id,enabled});setRules(current=>current.map(r=>r.id===id?updated:r));setInitialPreview(null);setPlanRevision(v=>v+1);const matchedMonitors=monitorSummaries.filter(m=>m.state!=='stopped'&&(m.profileId===(updated.profileId||'default')||(rootId&&m.rootId===rootId)));setMessage(enabled?(matchedMonitors.some(m=>m.automatic)?'规则已启用 · 关联自动整理需在「文件夹监控」重新确认授权':'规则已启用 · 下次生成预览时参与匹配（不会立即移动文件）'):'规则已停用 · 不会再参与后续匹配');return updated;}
 const isFolderWorkspace=['scanner','rules','organizer','duplicates'].includes(page);
 const selectFolderFromSidebar=(id:string)=>{if(busy||taskBusy)return;if(id!==rootId){setInitialPreview(null);setRootId(id);const bound=findBoundProfile(id,profiles,folderProfiles,roots.length);setProfileId(bound||'default');}if(!isFolderWorkspace)navigate('scanner');};
 const openDirectories=()=>{if(!navigate('settings'))return;setDirectoriesRequest(v=>v+1);};
 const folderBoundProfileId=rootId?findBoundProfile(rootId,profiles,folderProfiles,roots.length):profileId;
 const folderEmptyMode=!!rootId&&folderBoundProfileId===null;
 const workspaceProfileId=folderBoundProfileId||'default';
 const previewProfileId=initialPreview?.batch.rootId===rootId?initialPreview.batch.profileId:workspaceProfileId;
 const folderHasRules=!!folderBoundProfileId&&rules.some(r=>(r.profileId||'default')===folderBoundProfileId&&r.enabled);
 const selectedVisible=useMemo(()=>!!selectedEntry&&rows.some(row=>row.entry.path===selected),[selectedEntry,selected,rows]);
 const selectedPaths=useMemo(()=>[...(multiSelected.size?multiSelected:(selected?new Set([selected]):new Set<string>()))].filter(path=>entryByPath.has(path)),[multiSelected,selected,entryByPath]);
 const hiddenScanSelection=useMemo(()=>{const visible=new Set(rows.map(row=>row.entry.path));return selectedPaths.reduce((count,path)=>count+(visible.has(path)?0:1),0);},[selectedPaths,rows]);
 const clearScanSelection=()=>{setSelected('');setMultiSelected(new Set());};
 useEffect(()=>{if(scan?.rootId===rootId)setMultiSelected(current=>{const next=new Set([...current].filter(path=>entryByPath.has(path)));return next.size===current.size?current:next;});},[scan?.id,entryByPath,rootId]);
 changeContext.current.profileId=previewProfileId;
 useEffect(()=>{if(scan&&scan.rootId===rootId&&selected&&!selectedEntry)setSelected('');},[scan,rootId,selected,selectedEntry]);
 const sharedRootNames=useMemo(()=>{
  if(!workspaceProfileId||folderEmptyMode)return [] as string[];
  const p=profiles.find(item=>item.id===workspaceProfileId);
  const ids=new Set<string>(p?.rootIds||[]);
  if(p&&!p.rootIds.length)for(const r of roots)ids.add(r.id);
  for(const [rId,pId] of Object.entries(folderProfiles)){if(pId===workspaceProfileId)ids.add(rId);}
  return roots.filter(r=>ids.has(r.id)).map(r=>r.name||displayPath(r.path).split(/[\\/]/).filter(Boolean).pop()||displayPath(r.path));
 },[workspaceProfileId,folderEmptyMode,profiles,folderProfiles,roots]);
 const copySources=useMemo(()=>{
  const out:{profileId:string;label:string;kind:'folder'|'profile';count:number}[]=[];
  const usedProfileIds=new Set<string>();
  if(folderBoundProfileId)usedProfileIds.add(folderBoundProfileId);
  const countByProfile=new Map<string,number>();
  for(const r of rules){const pid=r.profileId||'default';countByProfile.set(pid,(countByProfile.get(pid)||0)+1);}
  for(const r of roots){
   if(r.id===rootId)continue;
   const owned=profiles.find(p=>Array.isArray(p.rootIds)&&p.rootIds.length===1&&p.rootIds[0]===r.id);
   if(owned&&!usedProfileIds.has(owned.id)){
    const count=countByProfile.get(owned.id)||0;
    if(count>0){
     usedProfileIds.add(owned.id);
     const label=r.name||displayPath(r.path).split(/[\\/]/).filter(Boolean).pop()||displayPath(r.path);
     out.push({profileId:owned.id,label,kind:'folder',count});
    }
   }
  }
  for(const p of profiles){
   if(usedProfileIds.has(p.id))continue;
   const count=countByProfile.get(p.id)||0;
   if(count>0){
    usedProfileIds.add(p.id);
    out.push({profileId:p.id,label:p.name,kind:'profile',count});
   }
  }
  return out;
 },[rules,roots,rootId,profiles,folderBoundProfileId]);
 const activeFolderName=root?(root.name||displayPath(root.path).split(/[\\/]/).filter(Boolean).pop()||displayPath(root.path)):'';
 return <div className="app"><WindowControls onClose={()=>requestDesktop(false)}/><Sidebar busy={busy||taskBusy} page={page} onNavigate={navigate} onHelp={openHelp} onCommandPalette={()=>setCmdkOpen(true)} pending={queueCount} {...navigationStatus} roots={roots} rootId={rootId} onSelectRoot={selectFolderFromSidebar} onFolderActions={showFolderActions} folderActionsRootId={folderActions?.align==='start'?folderActions.rootId:undefined} onPickFolder={pick} onManageDirectories={openDirectories} monitoredRootIds={monitoredRootIds} resolvedTheme={resolvedTheme} onToggleTheme={()=>setThemeMode(resolvedTheme==='dark'?'light':'dark')}/>
 <main>{setupStatus?.showUpgrade&&<div className="upgrade-strip"><strong>欢迎升级 FileFlow {setupStatus.version}</strong><span>配置与历史已保留。投递不打断编辑，预览可返回来源，执行前核对完整清单。</span><button onClick={()=>setUpgradeOpen(true)}>了解本次更新</button><button onClick={()=>void dismissUpgrade()}>知道了</button></div>}{availableUpdate&&!setupStatus?.showUpgrade&&<div className="upgrade-strip" role="status"><strong>发现新版本 FileFlow v{availableUpdate.latestVersion}</strong><span>{availableUpdate.notes||'包含体验优化与安全修复，建议升级。'}</span><button className="button-accent" onClick={()=>void call('update_open_download',{channel:'gitee',url:availableUpdate.giteeUrl})}>国内镜像下载（Gitee）</button><button onClick={()=>void call('update_open_download',{channel:'github',url:availableUpdate.githubUrl})}>GitHub 下载</button><button onClick={()=>setAvailableUpdate(null)}>暂不提醒</button></div>}{isFolderWorkspace&&<div className="lh-workspace-bar" data-tauri-drag-region role="region" aria-label="当前目录工作区">
  <div className="lh-folder-crumb" data-tauri-drag-region title={root?displayPath(root.path):'点击左侧添加或选择文件夹'}>
   <FolderOpen size={14}/>
   {root?<><strong data-tauri-drag-region>{activeFolderName}</strong>{root.access!=='readWrite'&&<button type="button" className="lh-crumb-ro is-clickable" title="当前为只读保护，点击原地授予写入权限" aria-label="授予当前目录写入权限" disabled={folderActionsBlocked} onClick={()=>openWriteAccess(root.id)}>只读</button>}</>
   :<button type="button" className="lh-ghost-btn" disabled={busy||taskBusy} onClick={pick}>+ 选择目录</button>}
  </div>
  <span className="lh-bar-sep" aria-hidden="true"/>
  <div className="lh-workspace-tabs" role="tablist" aria-label="目录工作视图">
   <button type="button" role="tab" data-tour="nav-rules" aria-selected={page==='rules'} className={page==='rules'?'is-active':''} onClick={()=>navigate('rules')}>整理规则</button>
   <button type="button" role="tab" data-tour="nav-scanner" aria-selected={page==='scanner'} className={page==='scanner'?'is-active':''} onClick={()=>navigate('scanner')}>文件</button>
   <button type="button" role="tab" aria-selected={page==='organizer'} className={page==='organizer'?'is-active':''} onClick={()=>navigate('organizer')}>整理预览</button>
   <button type="button" role="tab" data-tour="nav-duplicates" aria-selected={page==='duplicates'} className={page==='duplicates'?'is-active':''} onClick={()=>navigate('duplicates')}>查重</button>
  </div>
  <div className="lh-drag-spacer" data-tauri-drag-region/>
 </div>}
 {(page==='scanner'&&(rootId||busy)||busy)&&<div className="lh-sub-bar lh-scanner-bar">
  {scan&&<div className="lh-seg-filters" role="group" aria-label="文件视图模式"><button type="button" className={`lh-seg-btn${scanViewMode==='tree'?' is-active':''}`} aria-pressed={scanViewMode==='tree'} onClick={()=>{setIndexOffset(0);setScanViewMode('tree');}}>目录树</button><button type="button" className={`lh-seg-btn${scanViewMode==='largest'?' is-active':''}`} aria-pressed={scanViewMode==='largest'} onClick={()=>{setIndexOffset(0);setScanViewMode('largest');setSortBy({key:'size',dir:'desc'});}}>大文件</button></div>}
  <label className="lh-search-wrap"><Search size={13}/><input className="lh-flat-search" placeholder="筛选文件名或路径…" value={query} onChange={e=>{setQuery(e.target.value);setIndexOffset(0);setLimit(configuration?.values.scanPageSize||0);}}/></label>
  {selectedPaths.length>0&&<span className="lh-selection-scope" role="status">已选 {selectedPaths.length} 项{hiddenScanSelection>0&&`（${hiddenScanSelection} 项未显示）`}<button type="button" className="lh-ghost-btn" aria-label="清空文件选择" onClick={clearScanSelection}>清空选择</button></span>}
  {categoryFilter&&<button type="button" className="lh-filter-tag" onClick={()=>{setCategoryFilter('');setIndexOffset(0);}}>{categoryFilter} ×</button>}
  {selectedVisible&&rootId&&<span className="lh-inline-selection">{selectedEntry&&!selectedEntry.directory&&<button type="button" className="lh-ghost-btn" disabled={busy||taskBusy} title="快速预览文件（空格）" onClick={()=>setQuickLook({rootId,relativePath:selected})}>快速预览</button>}<button type="button" className="lh-ghost-btn" disabled={busy||taskBusy} onClick={()=>void action(async()=>{await call('reveal_in_explorer',{rootId,relativePath:selected});})}>定位</button><details className="panel-more-menu scan-rule-menu"><summary className="lh-ghost-btn">文件操作</summary><div className="panel-more-popover"><button type="button" disabled={busy||taskBusy||!!scan?.cancelled} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');if(selectedEntry)setOneOffTarget({rootId,path:selectedEntry.path,paths:selectedPaths.length>1?selectedPaths:undefined,directory:selectedEntry.directory});}}>{multiSelected.size>1?`一次性整理所选 ${multiSelected.size} 项…`:'一次性整理此项…'}</button>{selectedEntry&&!selectedEntry.directory&&<button type="button" disabled={busy||taskBusy||!folderHasRules} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setExplainTarget({rootId,profileId:workspaceProfileId,path:selectedEntry.path});}}>查看规则匹配原因…</button>}{selectedEntry?.directory&&<button type="button" disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setProtectionTarget({rootId,initialDir:selectedEntry.path});}}>查重原件保护…</button>}{selectedEntry?.directory?<button type="button" disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');createRuleFromSelected('dir');}}>整理此目录及子目录</button>:<>{selectedEntry?.extension&&<button type="button" disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');createRuleFromSelected('ext');}}>按同类扩展名（.{selectedEntry.extension.toLowerCase()}）</button>}<button type="button" disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');createRuleFromSelected('keyword');}}>按文件名关键词建规则</button><button type="button" disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');createRuleFromSelected('exact');}}>仅匹配此单个文件</button>{selectedEntry?.parent&&<button type="button" disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');createRuleFromSelected('dir');}}>按所在子目录建规则</button>}</>}</div></details></span>}
  <div className="lh-sub-bar-right">
   {scan&&scanViewMode==='tree'&&<><button type="button" className="lh-icon-btn" title="展开全部文件夹" aria-label="展开全部文件夹" onClick={()=>setOpen(new Set(scan.entries.filter(e=>e.directory).map(e=>e.path)))}><ChevronsUpDown size={14}/></button>
   <button type="button" className="lh-icon-btn" title="折叠全部文件夹" aria-label="折叠全部文件夹" onClick={()=>setOpen(new Set(['']))}><ChevronsDownUp size={14}/></button></>}
   <label className="lh-inline-check" title="下次扫描时包含隐藏与系统文件"><input type="checkbox" checked={includeSpecial} disabled={busy||taskBusy} onChange={e=>setIncludeSpecial(e.target.checked)}/>扫描隐藏项</label>
   {rootId&&<button type="button" className="lh-icon-btn lh-folder-actions-trigger" title="更多文件操作" aria-label="更多文件操作" aria-haspopup="menu" aria-expanded={folderActions?.align==='end'} disabled={folderActionsBlocked} onClick={e=>{if(folderActions?.trigger===e.currentTarget){setFolderActions(null);return;}const rect=e.currentTarget.getBoundingClientRect();showFolderActions({rootId,x:rect.right,y:rect.bottom+6,align:'end',trigger:e.currentTarget});}}><Ellipsis size={16}/></button>}
   {busy?<button type="button" className="primary lh-compact-primary" onClick={()=>void cancelScan()}>取消扫描</button>:<button type="button" data-tour="scan-btn" className="primary lh-compact-primary" disabled={!rootId||taskBusy} onClick={start}><Play size={12}/>扫描</button>}
  </div>
 </div>}
 {page==='scanner'&&scan&&<section className="lh-storage-strip" aria-label="存储分类占比">
  <div className="lh-storage-head">
   <span className="lh-storage-total"><strong title="授权目录总量">{bytes(total?.size||0)}</strong><span>{total?.files.toLocaleString()||0} 文件 · {directoryCount} 文件夹{(query||categoryFilter)&&` · 筛选结果 ${(activeIndex?.total??rows.length).toLocaleString()} 项`}</span></span>
   <div className="lh-storage-legend">
    {Object.keys(colors).map(cat=>{const val=total?.categories[cat]||0;if(!val&&categoryFilter!==cat)return null;const activeCat=categoryFilter===cat;return <button key={cat} type="button" className={`lh-legend-item${activeCat?' is-active':''}`} onClick={()=>{setCategoryFilter(activeCat?'':cat);setIndexOffset(0);setLimit(configuration?.values.scanPageSize||500);}}><i style={{background:colors[cat]}}/><span>{cat}</span><small>{bytes(val)}</small></button>;})}
   </div>
   <div className="lh-storage-meta">
    <SnapshotStatus timestamp={scan.timestamp} restored={restoredScan} cancelled={scan.cancelled} scanning={busy} refreshState={scanAttempt}/>
    <details className="scan-record-options"><summary>快照</summary><div className="scan-record-popover"><button disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');void action(async()=>{await call('retention_pin',{kind:'scans',id:scan.id,value:true});setMessage('已固定这份快照；只保留应用记录，不代表源文件不会变化');});}}>固定这份快照</button><button disabled={busy||taskBusy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');void action(async()=>{await call('retention_pin',{kind:'scans',id:scan.id,value:false});setMessage('已解除固定；仍有任务引用时继续保留');});}}>解除固定</button></div></details>
   </div>
  </div>
  <div className="lh-storage-bar" role="presentation">{Object.keys(colors).map(cat=>{const val=total?.categories[cat]||0;const pct=total?.size?(val/total.size)*100:0;if(pct<0.2)return null;return <i key={cat} title={`${cat}：${bytes(val)}`} style={{width:`${pct}%`,background:colors[cat],opacity:!categoryFilter||categoryFilter===cat?1:0.25}} onClick={()=>{setCategoryFilter(categoryFilter===cat?'':cat);setIndexOffset(0);setLimit(configuration?.values.scanPageSize||500);}}/>;})}</div>
 </section>}
 {busy&&<div className="scan-progress" role="status"><span className="scan-spinner"/><span>{progress?.stage==='saving'?'正在保存扫描结果':'正在扫描'} · 已发现 {(progress?.entries||0).toLocaleString()} 项，{(progress?.files||0).toLocaleString()} 个文件 · {bytes(progress?.bytes||0)}</span><span>{elapsed.toFixed(1)} 秒</span></div>}
 {error&&<div role="alert" className="error">{error}</div>}
 {page==='scanner'&&<div ref={tableScrollRef} onScroll={onTableScroll} className={`table-scroll lh-edge-table-scroll${!scan?' is-empty':''}`}>{scan&&<table className="file-table lh-file-table"><thead><tr><th className="sortable-th" tabIndex={0} aria-sort={sortBy.key==='name'?(sortBy.dir==='asc'?'ascending':'descending'):'none'} onKeyDown={e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();toggleSort('name');}}} onClick={()=>toggleSort('name')}>名称 {sortBy.key==='name'?(sortBy.dir==='asc'?'↑':'↓'):''}</th><th className="sortable-th" tabIndex={0} aria-sort={sortBy.key==='files'?(sortBy.dir==='asc'?'ascending':'descending'):'none'} onKeyDown={e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();toggleSort('files');}}} onClick={()=>toggleSort('files')}>{scanViewMode==='largest'?'排行':'文件数'} {scanViewMode==='tree'&&sortBy.key==='files'?(sortBy.dir==='asc'?'↑':'↓'):''}</th><th className="sortable-th" tabIndex={0} aria-sort={sortBy.key==='size'?(sortBy.dir==='asc'?'ascending':'descending'):'none'} onKeyDown={e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();toggleSort('size');}}} onClick={()=>toggleSort('size')}>大小 {sortBy.key==='size'?(sortBy.dir==='asc'?'↑':'↓'):''}</th><th>占比</th><th className="sortable-th" tabIndex={0} aria-sort={sortBy.key==='modified'?(sortBy.dir==='asc'?'ascending':'descending'):'none'} onKeyDown={e=>{if(e.key==='Enter'||e.key===' '){e.preventDefault();toggleSort('modified');}}} onClick={()=>toggleSort('modified')}>修改时间 {sortBy.key==='modified'?(sortBy.dir==='asc'?'↑':'↓'):''}</th></tr></thead><tbody>{vStart>0&&<tr className="lh-vspacer" aria-hidden="true"><td colSpan={5} style={{height:vStart*ROW_HEIGHT}}/></tr>}{renderedRows.map(({entry:e,depth},idx)=><tr key={e.path} title={e.path} className={selected===e.path||multiSelected.has(e.path)?'selected':''} data-entry-path={e.path} tabIndex={selected===e.path||(!selected&&idx===0)?0:-1} aria-selected={selected===e.path||multiSelected.has(e.path)} onKeyDown={ev=>scanRowKey(ev,e.path)} onClick={ev=>selectScanEntry(e.path,ev)}><td colSpan={5} className="row-cell"><div className="capacity" style={{width:`${total?.size?Math.max(.15,e.size/total.size*100):0}%`}}>{Object.keys(colors).map(c=><i key={c} style={{background:colors[c],width:`${e.size?(e.categories[c]||0)/e.size*100:0}%`}}/>)}</div><div className="file-row"><div style={{paddingLeft:12+depth*18}}>{scanViewMode==='tree'&&<button className="expander" disabled={!e.directory} aria-label={open.has(e.path)?'折叠':'展开'} onClick={ev=>{ev.stopPropagation();const next=new Set(open);next.has(e.path)?next.delete(e.path):next.add(e.path);setOpen(next);}}>{e.directory&&(open.has(e.path)?<ChevronDown size={13}/>:<ChevronRight size={13}/>)}</button>}{e.directory?<Folder size={15} className="folder-icon"/>:<File size={14} className="file-icon"/>}<span className="file-row-name">{e.name}{(scanViewMode==='largest'||query||categoryFilter)&&e.parent&&<small className="file-row-parent" title={e.parent}>{e.parent}</small>}</span></div><span>{scanViewMode==='largest'?`#${(activeIndex?.offset||0)+vStart+idx+1}`:(e.directory?e.files:'—')}</span><span>{bytes(e.size)}</span><span>{total?.size?(e.size/total.size*100).toFixed(1):'0'}%</span><span>{e.modified?new Date(e.modified*1000).toLocaleString('zh-CN',{hour12:false}):'—'}</span></div></td></tr>)}{vEnd<visibleRows.length&&<tr className="lh-vspacer" aria-hidden="true"><td colSpan={5} style={{height:(visibleRows.length-vEnd)*ROW_HEIGHT}}/></tr>}</tbody></table>}{!scan&&busy&&!!progress?.previewEntries?.length?<div><div className="lh-inline-banner" role="status">正在读取 · 首批已发现文件（最多 512 项，仅供浏览，完整扫描结果稍后显示）</div><table className="file-table lh-file-table"><thead><tr><th>文件路径</th><th>大小</th></tr></thead><tbody>{partialRows.map(e=><tr key={e.path}><td title={e.path}>{e.path}</td><td>{bytes(e.size)}</td></tr>)}</tbody></table></div>:!scan&&<div className="lh-empty-stage">
  {rootId?<div className="lh-empty-card">
   <div className="lh-empty-icon is-lg" aria-hidden="true"><FolderOpen size={22} strokeWidth={1.6}/></div>
   <h3>{activeFolderName}</h3>
   {root&&<p className="lh-empty-path" title={displayPath(root.path)}>{displayPath(root.path)}</p>}
   <p className="lh-empty-sub">只读分析目录结构与存储占比，不修改源文件</p>
   <div className="lh-empty-actions">
    <button type="button" className="primary lh-empty-primary" disabled={busy||taskBusy||!configuration} onClick={start}><Play size={13} aria-hidden="true"/>立即扫描当前目录</button>
   </div>
   <div className="lh-empty-shortcuts">
    <button type="button" className="lh-ghost-btn" disabled={busy||taskBusy} onClick={()=>navigate('rules')}>直接编辑规则</button>
    <span className="lh-empty-dot" aria-hidden="true"/>
    <button type="button" className="lh-ghost-btn" disabled={busy||taskBusy||!profiles.some(p=>p.id===profileId&&p.enabled!==false)} onClick={()=>void previewScanned()}>直接生成整理预览</button>
   </div>
  </div>:roots.length>0?<div className="lh-empty-card is-picker">
   <div className="lh-empty-icon" aria-hidden="true"><FolderOpen size={19} strokeWidth={1.7}/></div>
   <h3>选择一个文件夹开始</h3>
   <p className="lh-empty-sub">点击下方目录进入工作区，或添加新的本地文件夹</p>
   <div className="lh-empty-roots" role="list" aria-label="已授权目录快捷入口">
    {roots.slice(0,5).map(r=>{const label=r.name||displayPath(r.path).split(/[\\/]/).filter(Boolean).pop()||displayPath(r.path);const monitored=monitoredRootIds.has(r.id);return <button key={r.id} type="button" role="listitem" className="lh-empty-root-row" disabled={busy||taskBusy} onClick={()=>selectFolderFromSidebar(r.id)}><Folder size={14} className="lh-empty-root-ico" aria-hidden="true"/><span className="lh-empty-root-meta"><strong>{label}</strong><small title={displayPath(r.path)}>{displayPath(r.path)}</small></span>{monitored?<span className="lh-empty-root-dot" title="后台监控运行中"/>:r.access!=='readWrite'&&<span className="lh-empty-root-ro">只读</span>}<ChevronRight size={13} className="lh-empty-root-arrow" aria-hidden="true"/></button>;})}
   </div>
   <div className="lh-empty-actions">
    <button type="button" className="lh-subtle-btn" disabled={busy||taskBusy} onClick={pick}><Plus size={13} aria-hidden="true"/>选择本地文件夹</button>
    <span className="lh-empty-kbd">按 <kbd>Ctrl+K</kbd> 快速跳转</span>
   </div>
   {((navigationStatus.attention?.total||0)>0||queueCount>0)&&<div className="lh-empty-status-strip">
    {(navigationStatus.attention?.total||0)>0&&<button type="button" className="lh-empty-status-link is-alert" onClick={()=>navigate('exceptions')}><i aria-hidden="true"/><span>{navigationStatus.attention?.total} 个异常批次待核对</span><ArrowRight size={12} aria-hidden="true"/></button>}
    {queueCount>0&&<button type="button" className="lh-empty-status-link" onClick={()=>navigate('tasks')}><i aria-hidden="true"/><span>{queueCount} 个待处理任务</span><ArrowRight size={12} aria-hidden="true"/></button>}
   </div>}
  </div>:<div className="lh-empty-card">
   <div className="lh-empty-icon is-lg" aria-hidden="true"><ScanLine size={22} strokeWidth={1.6}/></div>
   <h3>从一个文件夹开始</h3>
   <p className="lh-empty-sub">只读分析空间占比与目录结构，预览核对后再执行整理</p>
   <div className="lh-empty-actions">
    <button type="button" className="primary lh-empty-primary" disabled={busy||taskBusy} onClick={pick}>选择本地文件夹</button>
    <button type="button" className="lh-subtle-btn" disabled={busy||taskBusy} onClick={()=>void launchSandbox()}>创建安全演练目录</button>
   </div>
   <div className="lh-empty-hints" aria-label="核心特性">
    <span>默认只读授权</span><i aria-hidden="true"/><span>内置微信 / 下载 / 发票模板</span><i aria-hidden="true"/><span>操作全程可撤销</span>
   </div>
  </div>}
 </div>}{scan&&indexPending?<div className="empty" role="status">正在筛选…</div>:scan&&rows.length===0&&<div className="empty">没有符合条件的文件</div>}{!activeIndex&&scanViewMode==='tree'&&rows.length>limit&&<div className="lh-load-more-bar"><button type="button" className="load-more" onClick={()=>setLimit(limit+(configuration?.values.scanPageSize||500))}>显示更多（已显示 {limit} / {rows.length} 项）</button><button type="button" className="lh-ghost-btn" onClick={()=>setLimit(rows.length)}>加载全部（虚拟滚动）</button></div>}{activeIndex&&(activeIndex.total>indexLimit||activeIndex.offset>0)&&<div className="workflow-pager"><span>{activeIndex.total?Math.min(activeIndex.offset+1,activeIndex.total):0}–{Math.min(activeIndex.offset+indexLimit,activeIndex.total)} / {activeIndex.total} 项</span><button disabled={activeIndex.offset===0} onClick={()=>{setIndexOffset(Math.max(0,activeIndex.offset-indexLimit));if(tableScrollRef.current)tableScrollRef.current.scrollTop=0;setVScrollTop(0);}}>上一页</button><button disabled={activeIndex.offset+indexLimit>=activeIndex.total} onClick={()=>{setIndexOffset(activeIndex.offset+indexLimit);if(tableScrollRef.current)tableScrollRef.current.scrollTop=0;setVScrollTop(0);}}>下一页</button></div>}</div>}
 {page==='scanner'&&rootId&&!busy&&<div className="lh-scan-foot"><span title={root?displayPath(root.path):''}>{root?.name||(root?displayPath(root.path):'')}</span><div className="lh-scan-foot-actions"><button type="button" className="lh-ghost-btn" title="选择文件后可直接整理；Ctrl+单击可多选" disabled={taskBusy} onClick={()=>setOneOffTarget(selectedPaths.length?{rootId,path:selectedPaths[0],paths:selectedPaths,directory:entryByPath.get(selectedPaths[0])?.directory}:{rootId})}>{selectedPaths.length?`整理所选 ${selectedPaths.length} 项…`:'一次性整理…'}</button>{folderHasRules&&<button type="button" className="lh-ghost-btn" disabled={taskBusy} onClick={()=>openMonitorFor(rootId,workspaceProfileId)}>监控此目录</button>}<button type="button" className="lh-subtle-btn" disabled={taskBusy||!!(folderHasRules&&profiles.find(p=>p.id===workspaceProfileId)?.enabled===false)} onClick={()=>folderHasRules?void previewScanned():navigate('rules')}>{folderHasRules?'生成整理预览':'设置整理规则'}</button></div></div>}
 <RulesPanel onFolderChange={selectFolderFromSidebar} profileManagerRequest={profileManagerRequest} onPreviewProfile={targetRootId=>{if(targetRootId)setRootId(targetRootId);void previewScanned(targetRootId,'规则管理');}} draftSeed={ruleDraftSeed} onDraftSeedHandled={()=>setRuleDraftSeed(undefined)} openRequest={ruleOpenRequest} returnTaskLabel={returnTask?.profileName} onReturnTask={returnToTask} onRootsChange={inlineRoots} defaults={configuration?.values} active={page==='rules'} rules={rules} roots={roots} rootId={rootId} activeFolderName={activeFolderName} folderEmptyMode={folderEmptyMode} sharedRootNames={sharedRootNames} copySources={copySources} onCopyRulesFromSource={copyRulesFromSource} onImportTemplateIntoFolder={importTemplateIntoFolder} onDuplicateAsDedicated={duplicateAsDedicated} profiles={profiles} profileId={rootId?workspaceProfileId:profileId} call={call} onProfileChange={handleProfileChange} onRefresh={refreshRules} onSave={saveRule} onDelete={deleteRule} onToggle={toggleRule} onDuplicate={async id=>{assertRuleScope(id);await call('rule_duplicate',{id});await refreshRules();}}/>
 {page==='organizer'&&previewOrigin&&<div className="preview-origin"><span>{previewOrigin.label} / 整理预览</span><button disabled={taskBusy} onClick={returnToSource}>返回{previewOrigin.label}</button></div>}
 {(page==='organizer'||visitedPages.has('organizer')||!!initialPreview)&&<React.Suspense fallback={null}><OrganizerPanel onSaveOneOffRule={id=>void saveOneOffRule(id)} onQuickLook={(rId,rel)=>setQuickLook({rootId:rId,relativePath:rel})} onHistory={id=>viewHistory(id,false)} onUndoBatch={id=>viewHistory(id,true)} onMonitor={openMonitorFor} onOpenFolder={id=>{void call('authorization_open',{id}).catch(e=>setError(String(e)));}} onCleanEmpty={id=>openEmptyFolders(id)} onCreateRuleFromFile={(op,preview,mode)=>createRuleFromFilePath(op.source,mode,preview.batch)} onReturnDuplicates={()=>navigate('duplicates')} onManageProtection={id=>setProtectionTarget({rootId:id})} onReopenOneOff={rId=>setOneOffTarget(selectedPaths.length&&rId===rootId?{rootId:rId,path:selectedPaths[0],paths:selectedPaths,directory:entryByPath.get(selectedPaths[0])?.directory}:{rootId:rId})} roots={roots} permissionUpdate={permissionUpdate} onRootsChange={inlineRoots} onEditRule={editTaskRule} onEditRules={()=>navigate('rules')} rootPath={roots.find(r=>r.id===rootId)?.path} activeFolderName={activeFolderName} folderHasNoRules={(folderEmptyMode||!folderHasRules)&&!initialPreview} pageSize={configuration?.values.previewPageSize||200} active={page==='organizer'} rootId={rootId} profileId={previewProfileId} profileEnabled={profiles.find(p=>p.id===previewProfileId)?.enabled!==false} contextKey={`${rootId}|${previewProfileId}|${scan?.id}|${planRevision}`} call={call} onBusy={setTaskBusy} onFinished={filesChanged} initialPreview={initialPreview}/></React.Suspense>}
 <TasksPanel onBusy={setTaskBusy} deferInput={setupOpen||welcomeOpen||setupChecking} active={page==='tasks'} roots={roots} call={call} profiles={profiles} profileId={profileId} onProfile={handleProfileChange} onCount={setQueueCount} onAccepted={async()=>{setRoots(await call<Root[]>('root_list'));}} onPreview={p=>{openPreview(p,'待处理');setMessage('所选内容的预览已生成；其他目录预览保留在待处理');}}/>
 {(page==='monitor'||visitedPages.has('monitor'))&&<React.Suspense fallback={null}><FolderMonitorPanel currentRootId={rootId} currentProfileId={workspaceProfileId} createRequest={monitorCreateRequest} onCreateRequestHandled={()=>setMonitorCreateRequest(undefined)} onDefaults={()=>{setMonitorDefaultsRequest(v=>v+1);navigate('settings');}} defaults={configuration?.values} active={page==='monitor'} call={call} roots={roots} profiles={profiles} rules={rules} onPick={pick} onRootsChange={inlineRoots} onPreview={p=>openPreview(p,'监控记录 · '+(roots.find(r=>r.id===p.batch.rootId)?.name||'目录'))} onHistory={batchId=>{if(batchId)viewHistory(batchId);else{setHistoryRefresh(v=>v+1);navigate('history');}}}/></React.Suspense>}
 {(page==='history'||page==='exceptions')&&<div className="lh-workspace-bar" data-tauri-drag-region role="region" aria-label="历史与恢复视图"><div className="lh-folder-crumb" data-tauri-drag-region><strong data-tauri-drag-region>历史与恢复</strong></div><span className="lh-bar-sep" aria-hidden="true"/><div className="lh-workspace-tabs" role="tablist" aria-label="历史与异常视图"><button type="button" role="tab" aria-selected={page==='history'} className={page==='history'?'is-active':''} onClick={()=>navigate('history')}>全部历史</button><button type="button" role="tab" aria-selected={page==='exceptions'} className={page==='exceptions'?'is-active':''} onClick={()=>navigate('exceptions')}>异常中心{!!navigationStatus.attention?.total&&<span className="lh-tab-count">{navigationStatus.attention.total>999?'999+':navigationStatus.attention.total}</span>}</button></div><div className="lh-drag-spacer" data-tauri-drag-region/>{historyOrigin&&<button type="button" className="lh-ghost-btn" disabled={taskBusy} onClick={returnFromHistory}>返回{historyOrigin.label}</button>}</div>}
 {(page==='history'||page==='exceptions'||visitedPages.has('history')||visitedPages.has('exceptions'))&&<React.Suspense fallback={null}><HistoryPanel roots={roots} onOpenRequestHandled={()=>setHistoryOpenRequest(undefined)} openRequest={historyOpenRequest} pageSize={configuration?.values.previewPageSize||200} active={page==='history'||page==='exceptions'} exceptions={page==='exceptions'} onPreview={p=>openPreview(p,page==='exceptions'?'异常中心':'历史记录')} refreshKey={historyRefresh} call={call} onBusy={setTaskBusy} onChanged={filesChanged}/></React.Suspense>}
 {(page==='duplicates'||visitedPages.has('duplicates'))&&<React.Suspense fallback={null}><DuplicatesPanel onManageProtection={setProtectionTarget} protectionRevision={protectionRevision} onQuickLook={(rId,rel)=>setQuickLook({rootId:rId,relativePath:rel})} fileRevision={fileRevision} active={page==='duplicates'} rootId={rootId} rootAccess={root?.access} profileId={workspaceProfileId} call={call} onBusy={setTaskBusy} onPreview={p=>openPreview(p,'重复文件检测')}/></React.Suspense>}
 {(page==='settings'||visitedPages.has('settings'))&&<React.Suspense fallback={null}><SettingsPanel themeMode={themeMode} onThemeModeChange={setThemeMode} monitorDefaultsRequest={monitorDefaultsRequest} directoriesRequest={directoriesRequest} helpRequest={helpRequest} onSetup={()=>setSetupOpen(true)} onReplayGuide={replayGuide} onOpenHistory={()=>navigate('history')} onOpenPage={navigate} hasSandbox={hasSandbox} onLaunchSandbox={launchSandbox} onCleanupSandbox={cleanupSandbox} snapshot={configuration} onSaved={applyConfiguration} profiles={profiles} profileId={profileId} onProfileChange={handleProfileChange} onRefreshProfiles={refreshRules} onStatus={(dirty,working,localDirty)=>{setSettingsDirty(dirty);setSettingsWorking(working);setSettingsLocalDirty(localDirty);}} onActions={actions=>{settingsActions.current=actions;}} active={page==='settings'} roots={roots} busy={busy||taskBusy} call={call} onPick={pick} onRootsChange={value=>{setRoots(value);setRootId(id=>value.some(r=>r.id===id)?id:'');setPlanRevision(v=>v+1);}}/></React.Suspense>}
 {scan&&scan.warnings.length>0&&page==='scanner'&&<details className="warnings"><summary>{scan.warnings.length} 条扫描异常（最多保留 500 条）</summary>{scan.warnings.map((w,i)=><div key={i}>{w}</div>)}</details>}
 <Modal open={editorExit!==null} title="编辑内容尚未保存" onClose={()=>setEditorExit(null)} actions={<><button onClick={()=>setEditorExit(null)}>继续使用</button><button className="button-danger-quiet" onClick={()=>{const exit=editorExit;editSessions.filter(s=>s.dirty).forEach(s=>s.discard());setEditorExit(null);if(settingsState.current.dirty)setPendingNavigation(exit?'__exit__':'__close__');else if(exit)setExitConfirm(true);else void closeDesktop(false);}}>放弃这些草稿并关闭</button></>}><ul>{editSessions.filter(s=>s.dirty).map(s=><li key={s.id}><span>{s.label}</span><button onClick={()=>{setEditorExit(null);setPage(s.page);requestAnimationFrame(s.show);}}>返回编辑</button></li>)}</ul><p>放弃草稿不影响已保存的规则与文件。</p></Modal>
 <Modal open={!!pendingNavigation} title={settingsLocalDirty?'编辑内容尚未保存':'全局设置尚未保存'} tone="warning" busy={leaving||settingsWorking} onClose={()=>setPendingNavigation(null)} actions={<><button disabled={leaving||settingsWorking} onClick={()=>setPendingNavigation(null)}>留在设置</button><button disabled={leaving||settingsWorking} onClick={()=>void finishNavigation(false)}>{['__close__','__exit__'].includes(pendingNavigation||'')?'放弃并关闭':'放弃并离开'}</button>{!settingsLocalDirty&&<button className="primary" disabled={leaving||settingsWorking} onClick={()=>void finishNavigation(true)}>{['__close__','__exit__'].includes(pendingNavigation||'')?'保存并关闭':'保存并离开'}</button>}</>}><p>{settingsLocalDirty?'保留策略有未保存修改，请先保存或放弃。':'当前偏好有未保存修改；已确认的权限与备份不受影响。'}</p></Modal>
 <Modal open={exitConfirm||quitting} title={quitting?'正在安全退出':'确认退出 FileFlow'} tone="warning" busy={quitting} onClose={()=>setExitConfirm(false)} actions={!quitting&&<><button onClick={()=>setExitConfirm(false)}>继续运行</button><button className="button-danger-quiet" onClick={()=>void closeDesktop(true,true)}>确认退出</button></>}><p>{quitting?'等待当前文件操作安全结束，请稍候…':'退出将停止全部后台监控，未执行的预览与历史记录会保留。'}</p></Modal>
 {welcomeOpen&&workspaceReady&&!!configuration&&<React.Suspense fallback={null}><FirstRunWelcome open={true} onStart={()=>{setWelcomeOpen(false);setSetupOpen(true);}} onLater={async()=>{if(!setupStatus)throw Error('首次使用状态尚未载入，请稍后重试');const value=await call<SetupStatus>('onboarding_dismiss',{revision:setupStatus.revision});setSetupStatus(value);setWelcomeOpen(false);}}/></React.Suspense>}
 {setupOpen&&<React.Suspense fallback={<div className="upgrade-strip" role="status">正在打开配置向导…</div>}><SetupWizard closeRequest={setupCloseRequest} onWorking={setSetupWorking} onStay={()=>{pendingSetupClose.current=null;}} open={setupOpen} call={call} onClose={value=>{setSetupStatus(value);setSetupOpen(false);if(pendingSetupClose.current!==null){const exit=pendingSetupClose.current;pendingSetupClose.current=null;if(exit)setExitConfirm(true);else void closeDesktop(false);}}} onComplete={completeSetup}/></React.Suspense>}
 <Modal open={upgradeOpen} title={`FileFlow ${setupStatus?.version||navigationStatus.version} · 更新说明`} description="升级保留原有配置，不自动增加目录或开启监控" onClose={()=>setUpgradeOpen(false)} actions={<><button onClick={()=>setUpgradeOpen(false)}>稍后查看</button><button className="primary" onClick={()=>void dismissUpgrade()}>知道了</button></>}><section className="dialog-section"><h3>Linear × Hazel 6 全新无边框界面与深色模式</h3><p>升级一体化 44px 无边框顶栏与以文件夹为中心的工作区导航；重构居中式「如果 → 则」规则编辑器与双栏方案管理；补齐浅色／深色／跟随系统主题与全站文案瘦身。</p></section><section className="dialog-section"><h3>智能规则、快速预览、命令面板与空目录清理</h3><p>新增 JPEG EXIF 拍摄日期/相机、文本正文关键词与浏览器下载来源条件；支持空格快速预览（QuickLook）、Ctrl+K 命令面板、安全空文件夹清理与全方案只读试跑。</p></section><section className="dialog-section"><h3>安全底线与底层性能全面加固</h3><p>恢复全量 SHA-256 完整性校验与规则三值逻辑（防读取失败误命中否定条件），默认跳过云盘未下载占位文件，加固应用内校验下载与空目录一次性清理凭据。</p></section><p className="dialog-note">已有方案、授权与监控状态保持原样，升级不执行文件整理。</p></Modal>
 {tourOpen&&!welcomeOpen&&!setupOpen&&!upgradeOpen&&<React.Suspense fallback={null}><SpotlightTour open={true} page={page} onNavigate={p=>{navigate(p);}} onClose={()=>{setTourOpen(false);}}/></React.Suspense>}
 {!!quickLook&&<React.Suspense fallback={null}><QuickLookModal target={quickLook} call={call} onClose={()=>setQuickLook(null)} onStep={quickLookIdx>=0?stepQuickLook:undefined} canPrev={quickLookIdx>0} canNext={quickLookIdx>=0&&quickLookIdx<scannerFiles.length-1}/></React.Suspense>}
  {folderActions&&roots.some(r=>r.id===folderActions.rootId)&&<FolderActionsMenu anchor={folderActions} isReadOnly={roots.find(r=>r.id===folderActions.rootId)?.access!=='readWrite'} onClose={()=>setFolderActions(null)} onGrantWrite={openWriteAccess} onManageDirectories={openDirectories} onCheckEmptyFolders={openEmptyFolders} onManageProtection={id=>setProtectionTarget({rootId:id})}/>}
  <RootWriteAccess rootId={writeAccessRootId} call={call} onClose={()=>setWriteAccessRootId(null)} onGranted={change=>{inlineRoots(change.roots);setPermissionUpdate(current=>({revision:current.revision+1,invalidatedBatches:change.invalidatedBatches}));setInitialPreview(null);setPlanRevision(v=>v+1);setHistoryRefresh(v=>v+1);setMessage('目录已授予写入权限 · 旧预览需重新生成');}}/>
  {protectionTarget&&roots.some(r=>r.id===protectionTarget.rootId)&&<React.Suspense fallback={null}><ProtectionModal key={protectionTarget.rootId} target={protectionTarget} root={roots.find(r=>r.id===protectionTarget.rootId)!} call={call} onClose={()=>setProtectionTarget(null)} onChanged={()=>{setProtectionRevision(v=>v+1);setInitialPreview(null);setPlanRevision(v=>v+1);setMessage('原件保护已更新 · 旧查重隔离预览已失效');}}/></React.Suspense>}
  {oneOffTarget&&<React.Suspense fallback={null}><OneOffModal page={page} onRootsChange={inlineRoots} target={oneOffTarget} roots={roots} profileId={folderEmptyMode?undefined:workspaceProfileId} folderRules={folderEmptyMode?[]:rules.filter(r=>(r.profileId||'default')===workspaceProfileId&&(!(r.sourceRootIds||[]).length||(r.sourceRootIds||[]).includes(oneOffTarget.rootId))).sort((a,b)=>b.priority-a.priority)} call={call} onBusy={setTaskBusy} onClose={()=>setOneOffTarget(null)} onPreview={p=>openPreview(p,'文件扫描')}/></React.Suspense>}
  {explainTarget&&<React.Suspense fallback={null}><FileExplainModal target={explainTarget} call={call} onClose={()=>setExplainTarget(null)}/></React.Suspense>}
  {!!emptyFolderRoot&&<React.Suspense fallback={null}><EmptyFoldersModal open={true} root={emptyFolderRoot} call={call} onClose={()=>setEmptyFolderRootId(null)} onCleaned={n=>{if(emptyFolderRootId===rootId)setRestoredScan(true);setMessage(`已移除 ${n} 个空文件夹${emptyFolderRootId===rootId?' · 扫描结果需要刷新':''}`);}}/></React.Suspense>}
  {cmdkOpen&&<React.Suspense fallback={null}><CommandPalette open={true} onClose={()=>setCmdkOpen(false)} onNavigate={p=>{navigate(p);}} roots={roots} rootId={rootId} onRootChange={id=>{if(busy||taskBusy||settingsWorking||editSessions.some(s=>s.busy))return;if(!navigate('scanner'))return;selectFolderFromSidebar(id);}} onOpenProfileManager={()=>{if(busy||taskBusy||settingsWorking||editSessions.some(s=>s.busy))return;if(!navigate('rules'))return;setProfileManagerRequest({tab:'settings',revision:Date.now()});}} themeMode={themeMode} resolvedTheme={resolvedTheme} busy={busy||taskBusy||settingsWorking||editSessions.some(s=>s.busy)} onToggleTheme={()=>setThemeMode(resolvedTheme==='dark'?'light':'dark')} onScan={()=>{if(!navigate('scanner'))return;void startRef.current();}} onEmptyFolders={()=>openEmptyFolders(rootId)} onReplayGuide={replayGuide} onOpenHelp={openHelp}/></React.Suspense>}
 <footer><span className={busy?'status-dot busy':'status-dot'}/><span>{message}</span>{incomingDrop&&page!=='tasks'&&<button type="button" className="footer-action-link" onClick={()=>{setIncomingDrop(null);navigate('tasks');}}>前往待处理队列检查</button>}<span className="footer-right">{selected&&<span>{selected}</span>}<span>FileFlow V{navigationStatus.version}</span></span></footer></main></div>;
}


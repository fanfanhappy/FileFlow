import {useEditSession} from './EditSessions';
import {useDraftGuard} from './useDraftGuard';
import {Select} from './Select';
import {useEffect,useRef,useState} from 'react';
import {Folder,History,Settings2,Pause,Play,Square,Trash2,ChevronRight,Info,RefreshCw,Plus,Archive,MoreHorizontal,PauseCircle} from 'lucide-react';
import {useRecordLease} from './RecordLease';
import {Modal} from './Modal';
import {RootWriteAccess,type AuthorizationChange} from './RootWriteAccess';
import {cleanTextPath,formatRootLabel} from './Presentation';
import type {Call,Root,Profile,Preview} from './domain';
import type {SettingsValues} from './settings';
import './folder-monitor.css';

type Monitor={id:string;rootId:string;profileId:string;state:string;intervalSeconds:number;stableSeconds:number;recursive:boolean;excluded:string[];automatic:boolean;approval?:string;cleanEmptyFolders?:boolean;approvalValid?:boolean;approvalIssue?:string|null};
type Run={id:string;monitorId:string;createdAt:number;status:string;message:string;stableFiles:number;batchId:string|null;rootName?:string;rootPath?:string;profileName?:string;firstAt?:number;lastAt?:number;observations?:number;important?:Run|null};
type HistorySelection={id:string;name:string;path:string;profileName:string;archived?:boolean};

type RunFilter='all'|'attention'|'pending'|'completed'|'observing';
const statuses:Record<string,string>={running:'监控中',paused:'已暂停',globalPaused:'全局暂停',stopped:'已停止',archived:'已移除',observing:'观察稳定性',preview:'待确认',review:'需人工检查',executing:'自动整理开始',completed:'自动整理完成',cancelled:'已取消',failed:'部分失败',error:'检查失败',unmatched:'无需处理',fallback:'定期扫描模式'};
const filters:{value:RunFilter;label:string}[]=[{value:'all',label:'全部记录'},{value:'pending',label:'待确认'},{value:'attention',label:'需关注'},{value:'completed',label:'已完成'},{value:'observing',label:'观察记录'}];
function runGroup(status:string):RunFilter{
 if(['error','failed','review'].includes(status))return 'attention';
 if(status==='preview')return 'pending';
 if(status==='completed')return 'completed';
 if(['observing','unmatched','fallback'].includes(status))return 'observing';
 return 'all';
}
function tone(status:string){
 if(['error','failed'].includes(status))return 'red';
 if(status==='review')return 'amber';
 if(['completed','running'].includes(status))return 'green';
 if(['preview','executing'].includes(status))return 'blue';
 return 'slate';
}
function StatusBadge({status,automatic,approvalValid}:{status:string;automatic?:boolean;approvalValid?:boolean}){
 const expiredAuto=status==='running'&&automatic===true&&approvalValid===false;
 const label=expiredAuto?'授权已失效 · 需重新确认'
  :status==='running'&&automatic!==undefined
  ?(automatic?'运行中 · 自动整理':'观察中 · 仅生成预览')
  :status==='globalPaused'?'全局已暂停 · 暂不处理'
  :status==='paused'?'已暂停 · 暂不处理'
  :(statuses[status]||'其他状态');
 const badgeTone=expiredAuto?'amber':status==='running'&&automatic===false?'blue':tone(status);
 return <span className={`monitor-status tone-${badgeTone}`}><i aria-hidden="true"/>{label}</span>;
}
function displayPath(path=''){
 if(path.startsWith('\\\\?\\UNC\\'))return '\\\\'+path.slice(8);
 return path.startsWith('\\\\?\\')?path.slice(4):path;
}
function runDate(timestamp:number){return new Date(timestamp*1000).toLocaleDateString('zh-CN',{year:'numeric',month:'2-digit',day:'2-digit'});}
function runTime(timestamp:number){return new Date(timestamp*1000).toLocaleTimeString('zh-CN',{hour12:false,hour:'2-digit',minute:'2-digit',second:'2-digit'});}

export function FolderMonitorPanel({defaults,active,call,roots,profiles,rules=[],currentRootId='',currentProfileId='',createRequest,onCreateRequestHandled,onPick,onRootsChange,onPreview,onHistory,onDefaults}:{defaults?:SettingsValues;active:boolean;call:Call;roots:Root[];profiles:Profile[];rules?:{profileId?:string;enabled:boolean;subfolderMode?:string}[];currentRootId?:string;currentProfileId?:string;createRequest?:{rootId:string;profileId:string;revision:number};onCreateRequestHandled?:()=>void;onPick:()=>Promise<void>;onRootsChange?:(roots:Root[])=>void;onPreview:(p:Preview)=>void;onHistory:(batchId?:string|null)=>void;onDefaults?:()=>void}){
 const [onlyAttention,setOnlyAttention]=useState(false),[attentionIds,setAttentionIds]=useState<string[]>([]),[batchMode,setBatchMode]=useState(false),[chosen,setChosen]=useState(new Set<string>()),[bulk,setBulk]=useState<'paused'|'stopped'|null>(null),[writeRootId,setWriteRootId]=useState<string|null>(null);
 const [globalPaused,setGlobalPaused]=useState(false),[monitorActive,setMonitorActive]=useState(false),[globalStatusError,setGlobalStatusError]=useState(''),[globalReady,setGlobalReady]=useState(false);
 useEffect(()=>{if(!active)return;let live=true,polling=false;async function refresh(){if(polling)return;polling=true;try{const value=await call<{monitoringPaused:boolean;monitorActive?:boolean}>('desktop_status');if(live&&value){setGlobalPaused(value.monitoringPaused);setMonitorActive(!!value.monitorActive);setGlobalReady(true);setGlobalStatusError('');}}catch(e){if(live){setGlobalReady(false);setGlobalStatusError('全局监控状态暂不可用：'+String(e));}}finally{polling=false;}}void refresh();const timer=setInterval(()=>void refresh(),3000);return()=>{live=false;clearInterval(timer);};},[active]);
 const [items,setItems]=useState<Monitor[]>([]),[runs,setRuns]=useState<Run[]>([]),[draft,setDraft]=useState<Monitor|null>(null),[excluded,setExcluded]=useState(''),[confirmed,setConfirmed]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState(''),[removing,setRemoving]=useState<Monitor|null>(null);
 const [refreshError,setRefreshError]=useState('');
 const [baseline,setBaseline]=useState('');
 useEffect(()=>{setBaseline(draft?JSON.stringify({draft,excluded}):'');},[draft?.id]);
 const draftGuard=useDraftGuard(!!draft&&!!baseline&&JSON.stringify({draft,excluded})!==baseline,busy);
 useEditSession({id:'monitor-editor',label:'监控配置',page:'monitor',dirty:!!draft&&!!baseline&&JSON.stringify({draft,excluded})!==baseline,busy:busy&&!!draft,show:()=>{},discard:()=>setDraft(null)});
 const [selectedHistory,setSelectedHistory]=useState<HistorySelection|null>(null),[historyRows,setHistoryRows]=useState<Run[]>([]),[historyLoading,setHistoryLoading]=useState(false),[historyError,setHistoryError]=useState(''),[historyRevision,setHistoryRevision]=useState(0);
 const [archiveOpen,setArchiveOpen]=useState(false),[archived,setArchived]=useState<Run[]>([]),[archiveLoading,setArchiveLoading]=useState(false),[archiveError,setArchiveError]=useState('');
 const [runFilter,setRunFilter]=useState<RunFilter>('all'),[runOffset,setRunOffset]=useState(0),[runTotal,setRunTotal]=useState(0),[runCounts,setRunCounts]=useState<Record<string,number>>({}),[includeArchived,setIncludeArchived]=useState(false);
 useRecordLease(call,'monitor',selectedHistory?.id,active);
 const aliveRef=useRef(true),pollingRef=useRef(false),rerunRefreshRef=useRef(false),refreshGenRef=useRef(0),historyGenRef=useRef(0),prevHistoryIdRef=useRef<string|null>(null);
 useEffect(()=>{aliveRef.current=true;return()=>{aliveRef.current=false;};},[]);
 async function refresh(force=false){
  if(pollingRef.current){if(force)rerunRefreshRef.current=true;return;}
  pollingRef.current=true;
  const gen=++refreshGenRef.current;
  try{
   const ids=await call<string[]>('folder_monitor_attention').catch(()=>null);
   const [m,r]=await Promise.all([call<Monitor[]>('folder_monitor_list'),call<Run[]>('folder_monitor_latest_runs')]);
   if(!aliveRef.current||gen!==refreshGenRef.current)return;
   if(ids)setAttentionIds(ids);setItems(m);setRuns(r);setRefreshError('');setChosen(current=>new Set([...current].filter(id=>m.some(item=>item.id===id))));
  }catch(e){if(aliveRef.current&&gen===refreshGenRef.current)setRefreshError(String(e));}
  finally{
   pollingRef.current=false;
   if(rerunRefreshRef.current&&aliveRef.current){rerunRefreshRef.current=false;void refresh(true);}
  }
 }
 useEffect(()=>{if(!active)return;void refresh();const timer=setInterval(()=>void refresh(),5000);return()=>clearInterval(timer);},[active]);
 function openHistory(selection:HistorySelection){setHistoryRows([]);setHistoryError('');setRunFilter('all');setRunOffset(0);setIncludeArchived(false);setSelectedHistory(selection);}
 useEffect(()=>{if(!active){setArchiveOpen(false);}},[active]);
 useEffect(()=>{
  if(!active||!selectedHistory)return;
  let live=true,pending=false;const id=selectedHistory.id;const gen=++historyGenRef.current;if(prevHistoryIdRef.current!==id){prevHistoryIdRef.current=id;setHistoryRows([]);setRunTotal(0);setRunCounts({});}setHistoryLoading(true);setHistoryError('');
  async function load(){if(pending)return;pending=true;try{const value=await call<Run[]|{items:Run[];total:number;counts:Record<string,number>}>('folder_monitor_runs',{monitorId:id,query:{filter:runFilter,archive:includeArchived?'all':'',offset:runOffset,limit:50}});if(live&&gen===historyGenRef.current){const rows=Array.isArray(value)?value:value.items;const scoped=rows.filter(r=>r.monitorId===id);const nextTotal=Array.isArray(value)?scoped.length:value.total;setHistoryRows(scoped);setRunTotal(nextTotal);setRunCounts(Array.isArray(value)?{}:value.counts);if(runOffset>0&&runOffset>=nextTotal)setRunOffset(nextTotal?Math.floor((nextTotal-1)/50)*50:0);}}catch(e){if(live&&gen===historyGenRef.current)setHistoryError(String(e));}finally{pending=false;if(live&&gen===historyGenRef.current)setHistoryLoading(false);}}
  void load();const timer=setInterval(()=>void load(),5000);return()=>{live=false;clearInterval(timer);};
 },[active,selectedHistory?.id,historyRevision,runFilter,runOffset,includeArchived]);
 useEffect(()=>{
  if(!archiveOpen)return;let live=true;setArchiveLoading(true);setArchiveError('');
  void call<Run[]>('folder_monitor_archives').then(rows=>{if(live)setArchived(rows);}).catch(e=>{if(live)setArchiveError(String(e));}).finally(()=>{if(live)setArchiveLoading(false);});
  return()=>{live=false;};
 },[archiveOpen]);
 async function inspectRun(r:Run){if(!r.batchId)return;setBusy(true);setHistoryError('');try{const p=await call<Preview>('preview_resume',{id:r.batchId});onPreview(p);}catch(e){setHistoryError(String(e));}finally{setBusy(false);}}
 function profileForRoot(rId:string){
  if(!rId)return '';
  const owned=profiles.find(p=>Array.isArray(p.rootIds)&&p.rootIds.length===1&&p.rootIds[0]===rId);
  if(owned)return owned.id;
  const multi=profiles.find(p=>p.enabled!==false&&Array.isArray(p.rootIds)&&p.rootIds.includes(rId));
  return multi?multi.id:'';
 }
 function fallbackProfileFor(rId:string,preferred?:string){
  const isForeign=(p:Profile)=>Array.isArray(p.rootIds)&&p.rootIds.length>0&&!p.rootIds.includes(rId);
  const owned=profileForRoot(rId);
  if(owned)return owned;
  if(roots.length===1&&preferred){
   const target=profiles.find(p=>p.id===preferred&&p.enabled!==false&&!isForeign(p));
   if(target)return target.id;
  }
  return roots.length===1?(profiles.find(p=>p.id===defaults?.defaultProfileId&&p.enabled!==false&&!isForeign(p))?.id||''):'';
 }
 function edit(m?:Monitor,seed?:{rootId?:string;profileId?:string}){
  if(!m&&!defaults)return;
  const preferredRoot=(seed?.rootId&&roots.some(r=>r.id===seed.rootId)?seed.rootId:'')||(currentRootId&&roots.some(r=>r.id===currentRootId)?currentRootId:'')||roots[0]?.id||'';
  const preferredProfile=profileForRoot(preferredRoot)||(seed?.profileId&&profiles.some(p=>p.id===seed.profileId&&p.enabled!==false&&(!p.rootIds?.length||p.rootIds.includes(preferredRoot)))?seed.profileId:'')||fallbackProfileFor(preferredRoot,currentProfileId);
  setDraft(m?{...m}:{id:crypto.randomUUID(),rootId:preferredRoot,profileId:preferredProfile,state:'running',intervalSeconds:defaults!.monitorIntervalSeconds,stableSeconds:defaults!.monitorStableSeconds,recursive:defaults!.monitorRecursive,excluded:[...defaults!.monitorExcluded],automatic:false,cleanEmptyFolders:false});
  setExcluded((m?.excluded||defaults?.monitorExcluded||[]).join('\n'));
  setConfirmed(false);setError('');
 }
 useEffect(()=>{
  if(!active||!createRequest||!defaults)return;
  edit(undefined,{rootId:createRequest.rootId,profileId:createRequest.profileId});
  onCreateRequestHandled?.();
 },[active,createRequest?.revision,!!defaults]);
 async function action(fn:()=>Promise<unknown>){setBusy(true);setError('');try{await fn();await refresh(true);}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function save(){if(!draft)return;await action(async()=>{await call('folder_monitor_save',{monitor:{...draft,excluded:excluded.split(/\r?\n/).map(x=>x.trim()).filter(Boolean)},confirmed});setDraft(null);});}
 const selectedRoot=roots.find(r=>r.id===draft?.rootId);
 const dedicated=profiles.find(p=>p.rootIds.length===1&&p.rootIds[0]===draft?.rootId);
 const visibleRuns=runFilter==='all'?historyRows:historyRows.filter(r=>runGroup(r.status)===runFilter);
 const countFor=(filter:RunFilter)=>{const sum=Object.entries(runCounts).filter(([s])=>filter==='all'||runGroup(s)===filter).reduce((n,[,c])=>n+c,0);if(filter==='all')return Math.max(sum,runFilter==='all'?runTotal:0,historyRows.length);return Object.keys(runCounts).length?sum:historyRows.filter(r=>runGroup(r.status)===filter).length;};
 return <><section className="workflow-page folder-monitor-page" hidden={!active}>
  <div className="panel-head" data-tauri-drag-region><b data-tauri-drag-region>文件夹监控</b><div className="lh-drag-spacer" data-tauri-drag-region/><div className="workflow-toolbar">
   {monitorActive&&<button className="rule-danger-button" onClick={()=>void call('folder_monitor_cancel_active').then(()=>refresh(true)).catch(e=>setError(String(e)))}>取消当前后台任务</button>}
   <button className={globalPaused?'button-accent':undefined} disabled={busy||!globalReady} onClick={()=>void action(async()=>{await call('desktop_action',{action:globalPaused?'resume':'pause'});const value=await call<{monitoringPaused:boolean}>('desktop_status');setGlobalPaused(value.monitoringPaused);})}>{globalPaused?'恢复全部监控':'暂停全部监控'}</button>
   <button disabled={busy} onClick={()=>void refresh(true)}><RefreshCw size={14}/>刷新</button>
   <details className="panel-more-menu"><summary aria-label="更多监控操作"><MoreHorizontal size={15}/>更多</summary><div className="panel-more-popover"><button disabled={busy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');onDefaults?.();}}><Settings2 size={14}/>新监控默认值</button><button disabled={busy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setArchiveOpen(true);}}><Archive size={14}/>已移除监控</button><button disabled={busy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');void onPick();}}><Folder size={14}/>添加授权目录</button></div></details>
   <button className="primary" disabled={busy||!roots.length||!defaults} onClick={()=>edit()}><Plus size={15}/>新建监控</button>
  </div></div>
  {error&&!draft&&<div className="error" role="alert">{error}</div>}
  <div className="workflow-body monitor-workspace">
   {globalStatusError&&<p className="settings-maintenance-warning" role="status">{globalStatusError}；目录列表保留，将自动重试。</p>}
   {globalPaused&&<div className="monitor-global-banner" role="status"><PauseCircle size={15} aria-hidden="true"/><span><strong>全局监控已暂停</strong> · 已启用的目录暂不开始新轮次，原有配置保留，可在右上角随时恢复。</span></div>}
   <section className="monitor-directory-section" aria-label="监控目录">
    <div className="monitor-section-heading">
     <div className="monitor-heading-left">
      <h3>监控目录 <span>{items.length}</span></h3>
      <p>{items.filter(m=>m.state==='running').length} 启用<span>·</span>{items.filter(m=>m.state==='paused').length} 暂停</p>
     </div>
     <div className="monitor-heading-right">
      <label className="monitor-attention-toggle"><input type="checkbox" checked={onlyAttention} onChange={e=>{setOnlyAttention(e.target.checked);setChosen(new Set());}}/>只看需关注（{attentionIds.length}）</label>
      {items.length>0&&<button type="button" className="monitor-batch-toggle" aria-pressed={batchMode} disabled={busy} onClick={()=>{setBatchMode(v=>!v);setChosen(new Set());}}>{batchMode?'完成批量':'批量管理'}</button>}
     </div>
    </div>
    {batchMode&&items.length>0&&<div className="monitor-list-tools"><span>已选 {chosen.size} 个监控</span><button disabled={busy||!chosen.size} onClick={()=>{setBulk('paused');setError('');}}>批量暂停…</button><button disabled={busy||!chosen.size} onClick={()=>{setBulk('stopped');setError('');}}>批量停止…</button></div>}
    <div className="monitor-cards">{items.filter(m=>!onlyAttention||attentionIds.includes(m.id)).sort((a,b)=>Number(attentionIds.includes(b.id))-Number(attentionIds.includes(a.id))).map(m=>{
     const root=roots.find(r=>r.id===m.rootId),profile=profiles.find(p=>p.id===m.profileId),latest=runs.find(r=>r.monitorId===m.id),important=latest?.important||(latest&&!['observing','fallback'].includes(latest.status)?latest:null);
     const effectiveStatus=globalPaused&&m.state==='running'?'globalPaused':m.state;
     const eventTone=tone(important?.status||'observing');
     const checkAt=latest?(latest.lastAt||latest.createdAt):null;
     const eventTimeText=important?runTime(important.createdAt):(checkAt?`最近检查 ${runTime(checkAt)}`:'等待首次检查');
     const openRecords=()=>openHistory({id:m.id,name:root?.name||latest?.rootName||'授权目录已移除',path:displayPath(root?.path||latest?.rootPath),profileName:profile?.name||latest?.profileName||'方案已删除'});
     return <article className={`monitor-card ${m.state}${globalPaused&&m.state==='running'?' global-paused':''}`} key={m.id} data-monitor-id={m.id} aria-label={`监控：${root?.name||'授权目录已移除'}`}>
      <div className="monitor-row-top">
       {batchMode&&<label className="workflow-check monitor-row-check"><input type="checkbox" aria-label={`选择监控：${root?.name||m.id}`} checked={chosen.has(m.id)} disabled={busy} onChange={e=>setChosen(current=>{const next=new Set(current);e.target.checked?next.add(m.id):next.delete(m.id);return next;})}/></label>}
       <div className="monitor-row-main" onClick={openRecords}>
        <span className="monitor-folder-icon"><Folder size={18}/></span>
        <div className="monitor-card-identity">
         <b>{root?.name||'授权目录已移除'}</b>
         <p className="monitor-path" title={displayPath(root?.path)}>{displayPath(root?.path)||m.rootId}</p>
        </div>
       </div>
       <div className="monitor-row-controls">
        <StatusBadge status={effectiveStatus} automatic={m.automatic} approvalValid={m.approvalValid}/>
        {m.state==='running'&&<button type="button" disabled={busy} title={m.automatic?'立即运行一轮自动整理':'立即检查目录并生成待确认预览'} onClick={()=>void action(()=>call('folder_monitor_run_now',{id:m.id}))}><RefreshCw size={12}/>{m.automatic?'立即自动整理':'立即生成预览'}</button>}
        <button className={`monitor-toggle${m.state==='running'?' is-running':' is-paused'}`} disabled={busy} onClick={()=>void action(()=>call('folder_monitor_control',{id:m.id,state:m.state==='running'?'paused':'running'}))}>{m.state==='running'?<Pause size={13}/>:<Play size={13}/>}{m.state==='running'?'暂停此目录':m.state==='stopped'?'启动此目录':'恢复此目录'}</button>
        <button disabled={busy} onClick={()=>edit(m)}><Settings2 size={13}/>{m.automatic&&m.approvalValid===false?'重新授权':'设置'}</button>
        <details className="monitor-card-more"><summary aria-label="更多操作" title="更多操作"><MoreHorizontal size={15}/></summary><div className="monitor-card-more-menu">{m.state!=='stopped'&&<button disabled={busy} onClick={()=>void action(()=>call('folder_monitor_control',{id:m.id,state:'stopped'}))}><Square size={12}/>停止监控（保留配置）</button>}<button className="monitor-remove" disabled={busy} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setRemoving(m);}}><Trash2 size={13}/>移除</button></div></details>
       </div>
      </div>
      <button className="monitor-card-open" aria-label={`查看${root?.name||'此目录'}的运行记录`} onClick={openRecords}>
       <span className="monitor-meta-scheme" title={profile?.name}>{profile?.name||'方案已删除'}</span>
       <span className="monitor-meta-dot" aria-hidden="true">·</span>
       <span className={`monitor-meta-mode${m.automatic&&m.approvalValid!==false?' is-auto':''}`}>{m.automatic?(m.approvalValid===false?'自动授权已失效（需重新确认）':'自动整理（已授权）'):'新文件进待处理队列'}</span>
       <span className="monitor-meta-divider" aria-hidden="true"/>
       <span className={`monitor-activity-dot tone-${m.automatic&&m.approvalValid===false?'amber':eventTone}`} aria-hidden="true"/>
       <span className="monitor-activity-time" title={checkAt?`最近检查 ${runTime(checkAt)}`:undefined}>{eventTimeText}</span>
       <span className={`monitor-latest tone-${m.automatic&&m.approvalValid===false?'amber':eventTone}`} title={cleanTextPath(m.approvalIssue||important?.message||'')}>{cleanTextPath(m.approvalIssue||important?.message||'')||'暂无处理事件，目录将持续观察'}</span>
       <span className="monitor-activity-link">运行记录<ChevronRight size={13}/></span>
      </button>
     </article>;
    })}</div>
    {!items.length&&<div className="monitor-empty"><Folder size={26}/><b>添加第一个监控目录</b><p>{roots.length?'为目录绑定规则方案，先通过预览检查整理结果。':'请先添加一个授权目录，再为其开启文件夹监控。'}</p>{roots.length?<button disabled={busy||!defaults} onClick={()=>edit()}>创建第一个监控</button>:<button className="button-accent" disabled={busy} onClick={()=>void onPick()}>先添加授权目录</button>}</div>}
    {items.length>0&&onlyAttention&&!items.some(m=>attentionIds.includes(m.id))&&<p className="monitor-empty">当前没有需要关注的目录，可取消筛选查看全部监控。</p>}</section>
   <details className="monitor-help"><summary><Info size={14}/>监控说明与注意事项</summary><ul><li>Windows 事件监听配合定期扫描补漏，文件连续稳定后才加入处理。</li><li>每个监控自动优先关联对应文件夹的独立规则；开启自动整理前仍需单独授权确认。</li><li>下载临时文件默认跳过。大小与修改时间稳定不代表下载已完成，建议使用临时扩展名，下载完成后再改为最终名称。</li></ul></details>
  </div>
 </section>
 <Modal open={active&&!!bulk} title={bulk==='paused'?'批量暂停监控':'批量停止监控'} description="仅停止后续轮次，不取消已完成操作" busy={busy} tone="warning" onClose={()=>setBulk(null)} actions={<><button disabled={busy} onClick={()=>setBulk(null)}>取消</button><button className="primary" disabled={busy} onClick={()=>void action(async()=>{await call('folder_monitor_bulk_stop',{ids:[...chosen],state:bulk,confirmed:true});setBulk(null);setChosen(new Set());})}>确认{bulk==='paused'?'暂停':'停止'} {chosen.size} 个监控</button></>}><p>将影响以下 {chosen.size} 个监控。不会启用任何目录，也不会删除文件和运行记录；当前轮次正在执行时会拒绝更改。</p><ul>{items.filter(m=>chosen.has(m.id)).map(m=><li key={m.id}>{roots.find(r=>r.id===m.rootId)?.name||'目录已移除'} · {profiles.find(p=>p.id===m.profileId)?.name||'方案已移除'}</li>)}</ul>{error&&<p className="workflow-dialog-error" role="alert">{error}</p>}</Modal>
 <Modal open={active&&!!selectedHistory} title="目录运行记录" layout="workspace" className="folder-monitor-records-dialog folder-monitor-page" busy={busy} onClose={()=>setSelectedHistory(null)} actions={<>{selectedHistory?.archived&&<button disabled={busy} onClick={()=>{setSelectedHistory(null);setArchiveOpen(true);}}>返回已移除监控</button>}<button disabled={busy||historyLoading} onClick={()=>setHistoryRevision(v=>v+1)}>刷新记录</button><button disabled={busy} onClick={()=>setSelectedHistory(null)}>关闭</button></>}>
  {selectedHistory&&(()=>{const activeMon=items.find(m=>m.id===selectedHistory.id);return <><div className="monitor-history-context"><Folder size={20}/><div><strong>{selectedHistory.name}</strong><p>{selectedHistory.path||'原目录路径未记录'}</p><small>{selectedHistory.archived?'最后方案':'当前方案'}：{selectedHistory.profileName}</small></div>{selectedHistory.archived||!activeMon?<StatusBadge status="archived"/>:<StatusBadge status={globalPaused&&activeMon.state==='running'?'globalPaused':activeMon.state} automatic={activeMon.automatic} approvalValid={activeMon.approvalValid}/>}</div>
   <section className="monitor-records" aria-label="该目录的运行记录">
    <div className="monitor-records-header"><div><h3><History size={17}/>运行记录 <span>{runTotal}</span></h3><p>每页 50 条 · 撤销操作请前往历史记录</p></div>{countFor('attention')>0&&runFilter!=='attention'&&<button className="monitor-attention-jump" onClick={()=>{setRunFilter('attention');setRunOffset(0);}}>需关注 {countFor('attention')}</button>}<label className="monitor-record-filter">显示<Select aria-label="筛选运行记录" value={runFilter} onChange={e=>{setRunFilter(e.target.value as RunFilter);setRunOffset(0);}}>{filters.map(f=><option key={f.value} value={f.value}>{f.label}（{countFor(f.value)}）</option>)}</Select></label></div>
    {historyError&&<div className="error" role="alert">{historyError}</div>}
    {historyLoading&&<div className="monitor-record-loading" role="status">正在读取此目录的记录…</div>}
    {visibleRuns.length>0?<div className="monitor-record-table-wrap"><table className="monitor-record-table"><colgroup><col className="run-time-col"/><col className="run-state-col"/><col className="run-count-col"/><col/><col className="run-action-col"/></colgroup><thead><tr><th>检查时间</th><th>状态</th><th>稳定文件</th><th>处理结果</th><th>操作</th></tr></thead><tbody>{visibleRuns.map(r=><tr key={r.id} data-run-id={r.id} data-tone={tone(r.status)}>
     <td><time dateTime={Number.isFinite(r.createdAt)?new Date(r.createdAt*1000).toISOString():undefined}><strong>{runTime(r.createdAt)}</strong><small>{runDate(r.createdAt)}</small></time></td>
     <td><StatusBadge status={r.status}/></td><td><span className={`run-file-count ${r.stableFiles?'has-files':''}`}>{r.stableFiles}<small> 个</small></span></td>
     <td><p className="run-message">{cleanTextPath(r.message)}</p>{r.rootPath&&displayPath(r.rootPath)!==selectedHistory.path&&<small className="run-record-profile">当时目录：{displayPath(r.rootPath)}</small>}{r.profileName&&<small className="run-record-profile">方案：{r.profileName}</small>}</td>
     <td>{r.batchId?(['preview','review'].includes(r.status)?<button className="run-preview-action" disabled={busy} onClick={()=>void inspectRun(r)}>检查预览<ChevronRight size={12}/></button>:<button disabled={busy} onClick={()=>{onHistory(r.batchId);}}>历史记录<ChevronRight size={12}/></button>):<span className="run-no-action">—</span>}</td>
    </tr>)}</tbody></table></div>:!historyLoading&&!historyError&&<div className="monitor-record-empty"><History size={22}/><p>{historyRows.length?'此分类暂无运行记录':'该目录暂无运行记录'}</p>{runFilter!=='all'&&<button onClick={()=>{setRunFilter('all');setRunOffset(0);}}>查看全部记录</button>}</div>}
    <div className="workflow-pager"><label><input type="checkbox" checked={includeArchived} onChange={e=>{setIncludeArchived(e.target.checked);setRunOffset(0);}}/>含归档记录</label><span>{runTotal?runOffset+1:0}–{Math.min(runOffset+historyRows.length,runTotal)} / {runTotal}</span><button disabled={busy||historyLoading||!runOffset} onClick={()=>setRunOffset(Math.max(0,runOffset-50))}>上一页</button><button disabled={busy||historyLoading||runOffset+historyRows.length>=runTotal} onClick={()=>setRunOffset(runOffset+50)}>下一页</button></div>
   </section></>;})()}
 </Modal>
 <Modal open={active&&archiveOpen} title="已移除的监控" layout="workspace" description="旧记录保留，按原监控目录查阅" className="monitor-archives-dialog" onClose={()=>setArchiveOpen(false)} actions={<button onClick={()=>setArchiveOpen(false)}>关闭</button>}>
  <p className="monitor-archive-note">旧记录按原监控目录保留。选择一项查看记录，不会恢复监控或执行整理。</p>
  {archiveLoading&&<p role="status">正在读取已移除监控…</p>}{archiveError&&<div className="error" role="alert">{archiveError}</div>}
  {!archiveLoading&&!archiveError&&archived.length===0&&<div className="monitor-record-empty">暂无已移除监控的记录。</div>}
  <div className="monitor-archive-list">{archived.map(r=><button key={r.monitorId} onClick={()=>{setArchiveOpen(false);openHistory({id:r.monitorId,name:r.rootName||'已移除目录',path:displayPath(r.rootPath),profileName:r.profileName||'方案未记录',archived:true});}}><Folder size={18}/><span><strong>{r.rootName||'已移除目录'}</strong><small>{displayPath(r.rootPath)||'原目录路径未记录'}</small><small>最后记录：{runDate(r.createdAt)} {runTime(r.createdAt)}</small></span><ChevronRight size={15}/></button>)}</div>
 </Modal>

 <Modal open={active&&!!draft} title="设置文件夹监控" layout="workspace" className="monitor-settings-dialog" busy={busy} onClose={()=>draftGuard.request(()=>setDraft(null))} actions={<><button disabled={busy} onClick={()=>draftGuard.request(()=>setDraft(null))}>取消</button><button className="primary" disabled={busy||!draft?.rootId||!draft?.profileId||(!!dedicated&&draft.profileId!==dedicated.id)||!profiles.some(p=>p.id===draft.profileId&&p.enabled!==false&&(!p.rootIds?.length||p.rootIds.includes(draft.rootId)))||(draft?.automatic&&(!confirmed||selectedRoot?.access!=='readWrite'))} onClick={()=>void save()}>{draft?.automatic?'确认授权并保存':'保存监控'}</button></>}>
 {draft&&<>
  <section className="dialog-section"><h3>监控范围</h3><div className="monitor-form-grid">
   <label>监控目录<Select value={draft.rootId} disabled={busy} onChange={e=>{const nextRootId=e.target.value;const nextProfile=fallbackProfileFor(nextRootId,draft.profileId);setDraft({...draft,rootId:nextRootId,profileId:nextProfile});setConfirmed(false);}}>{roots.map(r=><option key={r.id} value={r.id} title={displayPath(r.path)}>{formatRootLabel(r,roots)}{r.access!=='readWrite'?'（只读）':''}</option>)}</Select></label>
   {dedicated&&draft.profileId===dedicated.id?<div className="monitor-selected-path"><span>使用此文件夹的整理规则</span><em>{dedicated.enabled===false?'已停用':dedicated.name}</em></div>:<label>适用规则（旧方案兼容）<Select value={draft.profileId} disabled={busy} onChange={e=>{setDraft({...draft,profileId:e.target.value});setConfirmed(false);}}><option value="" disabled>请选择适用方案</option>{profiles.map(p=>{const ownedHere=Array.isArray(p.rootIds)&&p.rootIds.length===1&&p.rootIds[0]===draft.rootId;const ownedElsewhere=Array.isArray(p.rootIds)&&p.rootIds.length>0&&!p.rootIds.includes(draft.rootId);const suffix=p.enabled===false?'（已停用）':ownedHere?'（此目录专属）':ownedElsewhere?'（其他目录专属）':'';return <option key={p.id} value={p.id} disabled={p.enabled===false||ownedElsewhere||!!(dedicated&&p.id!==dedicated.id)}>{p.name}{suffix}</option>;})}</Select></label>}
  </div>{selectedRoot&&<div className="monitor-selected-path" title={displayPath(selectedRoot.path)}><span>{displayPath(selectedRoot.path)}</span><em>{selectedRoot.access==='readWrite'?'读写':'只读'}</em></div>}{selectedRoot&&roots.length>1&&!profileForRoot(selectedRoot.id)&&<p className="dialog-note">此目录尚未建立独立规则。建议先配置整理规则；仅在兼容旧配置时手动选择适用方案。</p>}</section>
  <section className="dialog-section"><h3>处理范围</h3><details className="rule-editor-advanced lh-re-disclosure"><summary>高级：扫描与文件稳定时间</summary><div className="monitor-form-grid">
   <label>定期扫描间隔（秒）<input type="number" min="5" max="86400" value={draft.intervalSeconds} onChange={e=>{setDraft({...draft,intervalSeconds:Number(e.target.value)});setConfirmed(false);}}/></label>
   <label>文件稳定时间（秒）<input type="number" min="5" max="86400" value={draft.stableSeconds} onChange={e=>{setDraft({...draft,stableSeconds:Number(e.target.value)});setConfirmed(false);}}/></label>
  </div><p>文件停止变化满稳定时间后触发，事件监听辅以定期补漏。</p></details>
   <label className="workflow-check"><input type="checkbox" checked={draft.recursive} onChange={e=>{setDraft({...draft,recursive:e.target.checked,cleanEmptyFolders:e.target.checked?draft.cleanEmptyFolders:false});setConfirmed(false);}}/>扫描子文件夹</label>
   {draft.recursive&&<label className="workflow-check"><input type="checkbox" checked={!!draft.cleanEmptyFolders} onChange={e=>{setDraft({...draft,cleanEmptyFolders:e.target.checked});setConfirmed(false);}}/>自动整理移出文件后顺手清理产生的空子目录</label>}
   <label>排除目录（相对路径，每行一项）<textarea rows={3} placeholder={'例如：临时下载\n备份\n照片/原始文件'} value={excluded} onChange={e=>{setExcluded(e.target.value);setConfirmed(false);}}/></label>
  </section>
  <section className="dialog-section"><h3>处理方式</h3>
   <label className="workflow-check"><input type="radio" name="monitor-handling" checked={!draft.automatic} onChange={()=>{setDraft({...draft,automatic:false});setConfirmed(false);}}/>发现新文件后生成待确认预览</label><label className="workflow-check"><input type="radio" name="monitor-handling" checked={draft.automatic} onChange={()=>{setDraft({...draft,automatic:true});setConfirmed(false);}}/>自动整理稳定文件，无需逐次确认</label>
   {draft.automatic?<div className="monitor-authority"><b>确认自动整理范围</b><p>目录：{displayPath(selectedRoot?.path)}<br/>方案：{profiles.find(p=>p.id===draft.profileId)?.name}</p><p>将按当前规则自动执行并写入可撤销历史；规则或方案变动后自动授权会失效。</p>{rules.some(r=>r.enabled&&(r.profileId||'default')===draft.profileId&&r.subfolderMode==='topLevelWithFolders')&&<p className="monitor-authority-folder-note"><strong>包含「含文件夹整体」规则</strong>：符合条件的一级子文件夹将作为整体同盘自动移动，保留内部结构并记录清单校验凭据。</p>}{selectedRoot?.access!=='readWrite'&&<p className="monitor-error">需先授予读写权限，才能开启自动整理。{selectedRoot&&onRootsChange&&<button type="button" className="button-accent" style={{marginLeft:8}} disabled={busy} onClick={()=>setWriteRootId(selectedRoot.id)}>就地授予写入权限…</button>}</p>}<label className="workflow-check"><input type="checkbox" disabled={busy||selectedRoot?.access!=='readWrite'} checked={confirmed} onChange={e=>setConfirmed(e.target.checked)}/>我明确授权此监控按当前方案自动整理上述范围内的稳定文件。</label></div>:<p className="dialog-note">当前仅生成待确认预览。</p>}
  </section>{error&&<div role="alert" className="workflow-dialog-error">{error}</div>}
 </>}

 </Modal><RootWriteAccess rootId={active?writeRootId:null} call={call} onClose={()=>setWriteRootId(null)} onGranted={(change:AuthorizationChange)=>{onRootsChange?.(change.roots);setWriteRootId(null);}}/><Modal open={active&&!!removing} title="移除监控配置" tone="danger" busy={busy} onClose={()=>setRemoving(null)} actions={<><button disabled={busy} onClick={()=>setRemoving(null)}>取消</button><button className="rule-danger-button" disabled={busy} onClick={()=>void action(async()=>{await call('folder_monitor_delete',{id:removing?.id,confirmed:true});setRemoving(null);})}>确认移除</button></>}><p>将停止并移除此监控，保留运行记录与历史，不删除文件。</p></Modal>{draftGuard.prompt}</>;
}

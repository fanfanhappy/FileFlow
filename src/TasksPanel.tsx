import {Select} from './Select';
import {Inbox} from 'lucide-react';
import {useEffect,useRef,useState} from 'react';
import {listen,type UnlistenFn} from '@tauri-apps/api/event';
import {isTauri} from '@tauri-apps/api/core';
import {Modal} from './Modal';
import {StatusTag,DateStamp,SectionHeading,InfoBanner,displayPath,formatRootLabel} from './Presentation';
import type {Call,Preview,Profile,HistoryItem,Root} from './domain';
type Task={id:string;rootId:string;rootName:string;profileId:string;profileName:string;createdAt:number;state:string};
type Proposal={id:string;paths:string[];authorizationRoots:string[];origin?:string;profileId?:string|null;requiresAuthorization?:boolean;error?:string|null};
type Monitor={rootId:string;profileId:string;checkedAt:number;error:string|null};
export function TasksPanel({deferInput=false,active,roots,call,profiles,profileId,onPreview,onAccepted,onCount,onBusy,focusIds=[],onClearFocus}:{deferInput?:boolean;active:boolean;roots:Root[];call:Call;profiles:Profile[];profileId:string;onProfile:(id:string)=>void;onPreview:(preview:Preview)=>void;onAccepted:()=>Promise<void>;onCount:(count:number)=>void;onBusy?:(busy:boolean)=>void;focusIds?:string[];onClearFocus?:()=>void}){
 const [stage,setStage]=useState<'review'|'discover'|'expired'>('review'),[offset,setOffset]=useState(0),[total,setTotal]=useState(0),[totals,setTotals]=useState<{discovered:number;ready:number;expired:number;actionable?:number}>({discovered:0,ready:0,expired:0});const request=useRef(0);
 const stageChosen=useRef(false);
 const [refreshError,setRefreshError]=useState('');
 const requestListGeneration=useRef(0);
 const [requests,setRequests]=useState<Proposal[]>([]),[intakeProfile,setIntakeProfile]=useState(profileId);
 const [previews,setPreviews]=useState<HistoryItem[]>([]);
 const [items,setItems]=useState<Task[]>([]),[monitors,setMonitors]=useState<Monitor[]>([]),[proposal,setProposal]=useState<Proposal|null>(null),[busy,setBusy]=useState(false),[error,setError]=useState(''),[notice,setNotice]=useState('');
 const busyCallback=useRef(onBusy);busyCallback.current=onBusy;
 useEffect(()=>{busyCallback.current?.(busy);return()=>busyCallback.current?.(false);},[busy]);
 async function runTask(fn:()=>Promise<void>){if(busy)return;setBusy(true);setError('');try{await fn();}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function refresh(){
  const id=++request.current;
  try{
   if(!active){
    try{
     const fastSummary=await call<typeof totals>('pending_summary');
     if(id===request.current)setTotals(fastSummary);
     return;
    }catch{/* Fall back to full list queries for legacy test fixtures without pending_summary. */}
   }
   const [taskResult,pendingResult,summaryResult,monitorResult]=await Promise.all([
    call<Task[]|{items:Task[];total:number}>('queue_list',{query:{offset:stage==='discover'?offset:0,limit:50}}),
    call<HistoryItem[]|{items:HistoryItem[];total:number}>('preview_list',{query:{status:focusIds.length?'':stage==='expired'?'expired':'pending',ids:focusIds.length?focusIds:null,offset:stage==='discover'?0:offset,limit:50}}),
    call<typeof totals>('pending_summary').catch(()=>null),
    active?call<Monitor[]>('monitor_status').catch(()=>null):Promise.resolve(null),
   ]);
   const tasks=Array.isArray(taskResult)?taskResult:taskResult.items;
   const pending=Array.isArray(pendingResult)?pendingResult:pendingResult.items;
   if(id!==request.current)return;
   setItems(tasks);setPreviews(pending);
   setTotal(stage==='discover'?(Array.isArray(taskResult)?tasks.length:taskResult.total):(Array.isArray(pendingResult)?pending.filter(p=>focusIds.length?focusIds.includes(p.batch.id):stage==='expired'?p.batch.expiresAt<Date.now()/1000:p.batch.expiresAt>=Date.now()/1000).length:pendingResult.total));
   const summary:typeof totals=summaryResult||{discovered:Array.isArray(taskResult)?tasks.length:taskResult.total,ready:pending.filter(p=>p.batch.expiresAt>=Date.now()/1000).length,expired:pending.filter(p=>p.batch.expiresAt<Date.now()/1000).length};
   setTotals(summary);
   if(active){if(monitorResult)setMonitors(monitorResult);setRefreshError('');}
  }catch(e){if(active&&id===request.current)setRefreshError(String(e));}
 }
 useEffect(()=>{if(offset>0&&offset>=total)setOffset(total?Math.floor((total-1)/50)*50:0);},[total]);
 const currentRefresh=useRef(refresh);currentRefresh.current=refresh;
 useEffect(()=>{void refresh();if(!active)return()=>{request.current++;};const timer=setInterval(()=>void refresh(),10000);return()=>{clearInterval(timer);request.current++;};},[active,stage,offset,focusIds.join(',')]);
 useEffect(()=>{if(focusIds.length){setStage('review');setOffset(0);}},[focusIds.join(',')]);
 useEffect(()=>{if(!isTauri())return;let disposed=false;const stops:UnlistenFn[]=[];async function bind(){const a=await listen<Proposal>('fileflow:drop-proposal',event=>{setRequests(current=>current.some(p=>p.id===event.payload.id)?current:[...current,event.payload]);});if(disposed)a();else stops.push(a);const b=await listen('fileflow:queue-updated',()=>{void currentRefresh.current();void currentRequests.current();});if(disposed)b();else stops.push(b);const c=await listen<string>('fileflow:input-error',event=>setError(event.payload));if(disposed)c();else stops.push(c);}void bind().catch(()=>{});return()=>{disposed=true;stops.forEach(stop=>stop());};},[]);
 async function refreshRequests(){const generation=++requestListGeneration.current;try{const list=await call<Proposal[]>('drop_list');if(generation===requestListGeneration.current)setRequests(list);}catch{try{const p=await call<Proposal|null>('drop_pending');if(generation===requestListGeneration.current)setRequests(p?[p]:[]);}catch{/* Pending count remains visible if a transient refresh fails. */}}}
 const currentRequests=useRef(refreshRequests);currentRequests.current=refreshRequests;
 useEffect(()=>{if(!isTauri())return;void refreshRequests();if(!active)return;const timer=setInterval(()=>void refreshRequests(),3000);return()=>clearInterval(timer);},[active]);
 useEffect(()=>{if(active&&!stageChosen.current&&requests.length&&totals.ready===0){setStage('discover');setOffset(0);}},[active,requests.length,totals.ready]);
 const actionableReadyCount=totals.actionable??totals.ready;
 useEffect(()=>{onCount(totals.discovered+actionableReadyCount+requests.length);},[totals.discovered,actionableReadyCount,requests.length]);
 function directProfile(p:Proposal){
  if(p.requiresAuthorization!==false||p.error||!p.paths.length)return undefined;
  const norm=(v:string)=>displayPath(v).replace(/[\\/]+$/,'').replace(/\\/g,'/').toLowerCase();
  const matches=p.paths.map(path=>roots.filter(r=>{const a=norm(r.path),b=norm(path);return a&&(a===b||b.startsWith(a+'/'));}).sort((a,b)=>norm(b.path).length-norm(a.path).length)[0]);
  if(!matches[0]||matches.some(r=>r?.id!==matches[0]?.id))return undefined;
  const owner=profiles.find(v=>v.enabled!==false&&v.rootIds.length===1&&v.rootIds[0]===matches[0].id);
  return owner&&(!p.profileId||p.profileId===owner.id)?owner:undefined;
 }
 async function prepareDirect(p:Proposal,owner:Profile){
  setBusy(true);setError('');
  try{const pages=await call<Preview[]>('drop_preview',{id:p.id,profileId:owner.id,confirmed:true,knownOnly:true});await onAccepted();await refreshRequests();await refresh();if(pages.length){onPreview(pages[0]);if(pages.length>1)setNotice(`已生成 ${pages.length} 个目录预览；当前打开第一个，其余保留在待处理队列。`);}}
  catch(e){setError(String(e));await refreshRequests();}
  finally{setBusy(false);}
 }
 function inspectRequest(p:Proposal){
  const direct=directProfile(p);
  if(direct){void prepareDirect(p,direct);return;}
  const enabled=profiles.filter(item=>item.enabled!==false);
  const norm=(v:string)=>displayPath(v).replace(/[\\/]+$/,'').toLowerCase();
  const candidates=[...(p.authorizationRoots||[]),...(p.paths||[])].map(norm);
  const matchedRoot=roots.find(r=>{const rp=norm(r.path);return rp&&candidates.some(c=>c===rp||c.startsWith(rp+'\\')||c.startsWith(rp+'/'));});
  const ownedProfile=matchedRoot?enabled.find(item=>Array.isArray(item.rootIds)&&item.rootIds.includes(matchedRoot.id)):undefined;
  const preferred=p.profileId||ownedProfile?.id||'';
  const chosen=enabled.some(item=>item.id===preferred)?preferred:'';
  setProposal(p);setIntakeProfile(chosen);setError('');
 }
 async function accept(){if(!proposal)return;setBusy(true);setError('');try{const pages=await call<Preview[]>('drop_preview',{id:proposal.id,profileId:intakeProfile,confirmed:true});setProposal(null);await onAccepted();await refreshRequests();await refresh();if(pages.length){onPreview(pages[0]);if(pages.length>1)setNotice(`已生成 ${pages.length} 个目录预览；当前打开第一个，其余保留在待处理队列。`);}}catch(e){setError(`${String(e)}。请求保留，可检查后重试。`);}finally{setBusy(false);}}
 const shownPreviews=focusIds.length?previews.filter(p=>focusIds.includes(p.batch.id)):previews.filter(p=>stage==='expired'?p.batch.expiresAt<Date.now()/1000:p.batch.expiresAt>=Date.now()/1000);
 async function dismissProposal(){if(busy)return;setBusy(true);setError('');try{if(proposal)await call('drop_dismiss',{id:proposal.id});setProposal(null);await refreshRequests();}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function discardExpiredPage(){if(busy||!shownPreviews.length)return;setBusy(true);setError('');try{for(const item of shownPreviews)await call('preview_discard',{id:item.batch.id});await refresh();}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function resume(id:string,regenerate=false){setBusy(true);setError('');try{onPreview(await call<Preview>(regenerate?'preview_regenerate':'preview_resume',{id}));}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function preview(id:string){setBusy(true);setError('');try{onPreview(await call<Preview>('queue_preview',{id}));await refresh();}catch(e){setError(String(e));}finally{setBusy(false);}}
 return <><section className="workflow-page tasks-page records-page" hidden={!active}>
  <div className="panel-head lh-tasks-bar" data-tauri-drag-region>
   <div className="lh-panel-crumb" data-tauri-drag-region><strong data-tauri-drag-region>待处理队列</strong></div>
   <span className="lh-bar-sep" aria-hidden="true"/>
   <div className="lh-tasks-tabs" role="group" aria-label="任务处理阶段">{([['discover','待准备',totals.discovered+requests.length],['review','待检查执行',totals.ready],['expired','需重新检查',totals.expired]] as const).map(([id,label,count])=><button key={id} type="button" className={stage===id?'is-active':''} aria-pressed={stage===id} onClick={()=>{stageChosen.current=true;setStage(id);setOffset(0);onClearFocus?.();}}>{label}{count>0&&<span className="lh-tab-count">{count>999?'999+':count}</span>}</button>)}</div>
   <div className="lh-drag-spacer" data-tauri-drag-region/>
   <div className="lh-sub-bar-right"><button type="button" className="lh-ghost-btn" disabled={busy} onClick={()=>{void refresh();void refreshRequests();}}>刷新</button></div>
  </div>
  {notice&&<div className="notice" role="status">{notice}</div>}{(error||refreshError)&&<div className="error" role="alert">{error||refreshError}</div>}
  <div className={`workflow-body workspace-content${!requests.length&&!(monitors?.length)&&((stage==='discover'&&!items.length)||(stage!=='discover'&&!shownPreviews.length))?' is-empty-body':''}`}>

   {requests.length>0&&stage!=='discover'&&<div className="tasks-incoming-summary"><span>{requests.length} 个外部投递待准备</span><button type="button" onClick={()=>{setStage('discover');setOffset(0);onClearFocus?.();}}>查看待准备</button></div>}
   {requests.length>0&&stage==='discover'&&<section className="surface-section incoming-requests" aria-label="外部投递请求"><SectionHeading title="外部投递" count={requests.length} description="来自右键菜单、发送到或窗口拖入的待检查请求。"/>{requests.map(p=><article className="incoming-request" key={p.id}><div><strong>{p.origin==='sendTo'?'发送到':p.origin==='contextMenu'?'右键菜单':p.origin==='modernMenu'?'现代菜单':'拖入 / 命令行'} · {p.paths.length} 项</strong><small>{p.error|| (p.requiresAuthorization===false?'来源已授权 · 等待准备或检查预览':'等待只读访问确认')}</small><details><summary>查看来源路径</summary>{p.paths.map(path=><p key={path}>{displayPath(path)}</p>)}</details></div><button disabled={busy||deferInput} onClick={()=>inspectRequest(p)}>{p.error?'检查并重试':directProfile(p)?'生成整理预览':'检查投递'}</button><button disabled={busy} onClick={()=>void runTask(async()=>{await call('drop_dismiss',{id:p.id});await refreshRequests();})}>忽略请求</button></article>)}</section>}
   <section hidden={stage==='discover'} className="surface-section pending-preview-section" aria-label="未执行预览">
    {stage==='expired'&&shownPreviews.length>0&&<div className="tasks-inline-bar"><span>已过期预览不能直接执行，可重新生成或清理</span><button className="button-danger-quiet" disabled={busy} onClick={()=>void discardExpiredPage()}>清空本页已过期</button></div>}
    {focusIds.length>0&&<div className="notice">当前仅显示本次筛选的预览。<button onClick={onClearFocus}>显示全部预览</button></div>}{shownPreviews.length>0?<div className="record-table-wrap"><table className="record-table pending-table"><colgroup><col/><col className="count-col"/><col className="pending-status-col"/><col className="pending-actions-col"/></colgroup><thead><tr><th>目录 / 规则 / 时间</th><th>就绪项</th><th>状态</th><th>操作</th></tr></thead><tbody>{shownPreviews.map(item=>{
     const expired=item.batch.expiresAt<Date.now()/1000,root=roots.find(r=>r.id===item.batch.rootId);
     const readyN=item.counts.ready||0,blockedN=(item.counts.blocked||0)+(item.counts.conflict||0);
     const tagState=expired?'expired':readyN>0?'preview':blockedN>0?'blocked':'skipped';
     const tagLabel=expired?'已过期，需重新生成':readyN>0?'等待确认':blockedN>0?`${blockedN} 项待解锁/冲突`:'无命中项（可丢弃）';
     const folderTitle=root?formatRootLabel(root,roots):'授权目录已移除';
     const originLabel=item.batch.oneOff?'一次性整理':item.batch.profileName==='重复文件隔离'?'重复文件隔离':item.batch.profileName;
     return <tr key={item.batch.id} data-state={expired?'expired':'preview'}>
      <td><strong className="record-title" title={displayPath(root?.path)}>{folderTitle}</strong><span className="record-secondary">{originLabel}</span><span className="record-secondary record-timestamp">{new Date(item.batch.createdAt*1000).toLocaleString('zh-CN',{hour12:false})}</span></td>
      <td><span className={`number-chip ${readyN>0?'number-blue':''}`}>{readyN}</span></td>
      <td><StatusTag state={tagState} label={tagLabel}/></td>
      <td><div className="record-actions"><button className={expired?'':'button-accent'} disabled={busy||expired} title={expired?'预览已过期，请重新生成':'继续检查此预览，不执行文件操作'} onClick={()=>void resume(item.batch.id)}>继续检查</button><button className={expired?'button-accent':''} disabled={busy} onClick={()=>void resume(item.batch.id,true)}>重新生成</button><button className="button-danger-quiet" disabled={busy} title="仅丢弃预览，不修改文件" onClick={()=>void runTask(async()=>{await call('preview_discard',{id:item.batch.id});await refresh();})}>丢弃预览</button></div></td>
     </tr>;
    })}</tbody></table></div>:<div className="workspace-empty compact-empty"><span className="lh-empty-icon is-lg" aria-hidden="true"><Inbox size={22} strokeWidth={1.6}/></span><strong>{stage==='expired'?'暂无已过期预览':'暂无未执行预览'}</strong><p>{stage==='expired'?'已过期的整理计划会归入此处，可随时清理或重新生成。':totals.expired>0?`当前没有待执行的有效预览，但有 ${totals.expired} 个已过期任务等待重新检查或清理。`:'生成的整理计划会保存在这里，等待你检查和确认。'}</p>{stage==='review'&&(totals.expired>0||(totals.discovered+requests.length)>0)&&<div className="lh-empty-jump-actions">{totals.expired>0&&<button type="button" className="lh-subtle-btn" onClick={()=>{stageChosen.current=true;setStage('expired');setOffset(0);onClearFocus?.();}}>查看 {totals.expired} 个已过期预览</button>}{(totals.discovered+requests.length)>0&&<button type="button" className="lh-ghost-btn" onClick={()=>{stageChosen.current=true;setStage('discover');setOffset(0);onClearFocus?.();}}>查看 {totals.discovered+requests.length} 个待准备任务</button>}</div>}{stage==='expired'&&(totals.ready>0||(totals.discovered+requests.length)>0)&&<div className="lh-empty-jump-actions">{totals.ready>0&&<button type="button" className="lh-subtle-btn" onClick={()=>{stageChosen.current=true;setStage('review');setOffset(0);onClearFocus?.();}}>查看 {totals.ready} 个待检查执行</button>}{(totals.discovered+requests.length)>0&&<button type="button" className="lh-ghost-btn" onClick={()=>{stageChosen.current=true;setStage('discover');setOffset(0);onClearFocus?.();}}>查看 {totals.discovered+requests.length} 个待准备任务</button>}</div>}</div>}
   </section>
   <section hidden={stage!=='discover'} className="surface-section" aria-label="新发现的任务">
    {items.length>0?<div className="record-table-wrap"><table className="record-table queue-table"><thead><tr><th>来源目录</th><th>规则方案</th><th>发现时间</th><th>处理</th></tr></thead><tbody>{items.map(item=><tr key={item.id} data-state="preview"><td><strong className="record-title">{item.rootName}</strong></td><td>{item.profileName}</td><td><DateStamp timestamp={item.createdAt}/></td><td><div className="record-actions"><button className="button-accent" disabled={busy} onClick={()=>void preview(item.id)}>检查并生成预览</button><button className="button-danger-quiet" disabled={busy} onClick={()=>void runTask(async()=>{await call('queue_dismiss',{id:item.id});await refresh();})}>忽略此任务</button></div></td></tr>)}</tbody></table></div>:<div className="workspace-empty compact-empty"><span className="lh-empty-icon is-lg" aria-hidden="true"><Inbox size={22} strokeWidth={1.6}/></span><strong>{totals.ready||totals.expired?'暂无新发现的任务':'暂无待确认任务'}</strong><p>{totals.ready?'已生成的预览可在「待检查执行」中继续检查。':totals.expired?`另有 ${totals.expired} 个已过期预览可在「需重新检查」中处理。`:'可通过右键菜单、拖入文件到窗口，或在「文件夹监控」中开启目录监控。'}</p>{(totals.ready>0||totals.expired>0)&&<div className="lh-empty-jump-actions">{totals.ready>0&&<button type="button" className="lh-subtle-btn" onClick={()=>{stageChosen.current=true;setStage('review');setOffset(0);onClearFocus?.();}}>查看 {totals.ready} 个待检查执行</button>}{totals.expired>0&&<button type="button" className="lh-ghost-btn" onClick={()=>{stageChosen.current=true;setStage('expired');setOffset(0);onClearFocus?.();}}>查看 {totals.expired} 个已过期预览</button>}</div>}</div>}
   </section>

   {monitors.length>0&&<details className="surface-section legacy-monitor-section"><summary>历史旧版监听记录 · {monitors.length}{monitors.some(m=>m.error)?' · 有异常':''}</summary><p className="settings-muted">仅保留历史兼容展示；日常目录监控请统一使用左侧「文件夹监控」。</p><div className="legacy-monitor-list">{monitors.map(m=><div key={`${m.rootId}:${m.profileId}`} className="legacy-monitor-row"><div><strong>{profiles.find(p=>p.id===m.profileId)?.name||'方案已移除'}</strong><span className="record-secondary">{new Date(m.checkedAt*1000).toLocaleString('zh-CN',{hour12:false})}</span></div><StatusTag state={m.error?'error':'done'} label={m.error?'检查异常':'检查正常'}/><p>{m.error||'正常，仅准备待确认任务'}</p></div>)}</div></details>}
  </div>
   {(total>(stage==='discover'?items.length:shownPreviews.length)||offset>0)&&<div className="workflow-pager"><span>{total?offset+1:0}–{Math.min(offset+(stage==='discover'?items.length:shownPreviews.length),total)} / {total} 项</span><button disabled={busy||!offset} onClick={()=>setOffset(Math.max(0,offset-50))}>上一页</button><button disabled={busy||offset+(stage==='discover'?items.length:shownPreviews.length)>=total} onClick={()=>setOffset(offset+50)}>下一页</button></div>}
 </section>
 <Modal open={active&&!deferInput&&!!proposal} title="选择整理方案" busy={busy} onClose={()=>{if(!busy)setProposal(null);}} actions={<><button className="button-danger-quiet" disabled={busy} onClick={()=>void dismissProposal()}>放弃投递</button><button disabled={busy} onClick={()=>setProposal(null)}>稍后处理</button><button className="primary" disabled={busy||!profiles.some(p=>p.id===intakeProfile&&p.enabled!==false)} onClick={()=>void accept()}>生成整理预览</button></>}><p>{proposal?.origin==='contextMenu'?'右键菜单':proposal?.origin==='commandLine'?'命令行':proposal?.origin==='sendTo'?'发送到':proposal?.origin==='modernMenu'?'现代菜单':'窗口拖放'} · {proposal?.paths.length} 项（仅生成预览）。</p><details><summary>查看所选路径</summary><ul>{proposal?.paths.slice(0,20).map(path=><li key={path}>{displayPath(path)}</li>)}</ul>{(proposal?.paths.length||0)>20&&<p>另有 {(proposal?.paths.length||0)-20} 项</p>}</details><p>{proposal?.requiresAuthorization===false?'来源目录已授权：':'将以只读方式添加来源目录：'}</p><ul>{proposal?.authorizationRoots.map(path=><li key={path}>{displayPath(path)}</li>)}</ul><label>使用整理规则<Select value={intakeProfile} disabled={busy} onChange={e=>setIntakeProfile(e.target.value)}><option value="" disabled>请选择适用规则</option>{profiles.filter(profile=>profile.enabled!==false||profile.id===intakeProfile).map(profile=><option key={profile.id} value={profile.id} disabled={profile.enabled===false}>{profile.name}{profile.enabled===false?'（已停用）':''}</option>)}</Select></label>{error&&<div className="workflow-dialog-error">{error}</div>}</Modal></>;
}

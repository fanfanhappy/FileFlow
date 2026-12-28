import {Select} from './Select';
import {Search,History,CheckCircle2} from 'lucide-react';
import {useEffect,useRef,useState,useLayoutEffect} from 'react';
import {useRecordLease} from './RecordLease';
import {Modal} from './Modal';
import {StatusTag,displayPath,humanizeReason} from './Presentation';
import {actionLabels,type Call,type HistoryItem,type Preview,type Root} from './domain';
export function HistoryPanel({pageSize,active,refreshKey,call,onBusy,onChanged,exceptions=false,onPreview,openRequest,onOpenRequestHandled,roots=[]}:{onOpenRequestHandled?:()=>void;openRequest?:{id:string;undo?:boolean;revision:number};pageSize:number;active:boolean;refreshKey:number;call:Call;onBusy:(busy:boolean)=>void;onChanged:()=>void;exceptions?:boolean;onPreview?:(p:Preview)=>void;roots?:Root[]}){
 const batchFolderName=(rootId:string)=>{const r=roots.find(item=>item.id===rootId);return r?(r.name||displayPath(r.path).split(/[\\/]/).filter(Boolean).pop()||displayPath(r.path)):'';};
 const batchStatusDisplay=(status:string,counts:Record<string,number>)=>{
  if(status==='completed'&&(counts.failed||0)>0)return {state:'failed',label:'处理结束 · 含失败项'};
  if(status==='partialUndo'&&!(counts.undone||0))return {state:'partialUndo',label:'撤销受阻（文件未动）'};
  return {state:status,label:undefined};
 };
 type UndoSourceIssue={rootId:string;role?:'source'|'target'|'both';name:string;path:string;kind:'missing'|'replaced'|'readonly'|'revoked';canRecreate:boolean;canAcceptReplaced:boolean;itemCount:number};
 type UndoPreflight={ready:boolean;totalItems:number;issues:UndoSourceIssue[]};
 type UndoProgress={done:number;total:number;currentFile?:string;phase?:string;fileBytesDone?:number;fileBytesTotal?:number;cancelling?:boolean};
 type Review={revision:number;reviewed:boolean;allowed:boolean;retryOf:string|null};
 const [review,setReview]=useState<Review|null>(null),[reviewOpen,setReviewOpen]=useState(false);
 async function openReview(){if(!details||busy||detailLoading)return;const request=detailRequest.current;setBusy(true);setError('');try{const next=await call<Review>('attention_review_state',{id:details.batch.id});if(request!==detailRequest.current)return;setReview(next);setChecked(false);setReviewOpen(true);}catch(e){if(request===detailRequest.current)setError(String(e));}finally{setBusy(false);}}
 async function saveReview(){if(!details||!review)return;setBusy(true);try{await call('attention_review',{id:details.batch.id,revision:review.revision,reviewed:!review.reviewed,confirmed:true});setReviewOpen(false);await refresh();window.dispatchEvent(new Event('focus'));}catch(e){setError(String(e));}finally{setBusy(false);}}
 const request=useRef(0),detailRequest=useRef(0),resumeJob=useRef(""),undoJob=useRef("");
 const [undoProgress,setUndoProgress]=useState<UndoProgress|null>(null),[undoCancelling,setUndoCancelling]=useState(false);
 function formatBytes(n?:number){if(!n)return '0 B';if(n<1024)return `${n} B`;const i=Math.min(4,Math.floor(Math.log(n)/Math.log(1024)));return `${(n/1024**i).toLocaleString('zh-CN',{maximumFractionDigits:1})} ${['B','KB','MB','GB','TB'][i]}`;}
 function undoProgressSummary(p:UndoProgress){
  const cur=Math.min(p.done+(p.currentFile?1:0),Math.max(p.total,1));
  const phase=p.phase==='copying'?'正在跨盘移回':p.phase==='hashing'?'正在校验文件':p.phase==='verifying'?'回读校验':'正在还原';
  const bytes=p.fileBytesTotal&&p.fileBytesTotal>=1024*1024?` · ${formatBytes(p.fileBytesDone)} / ${formatBytes(p.fileBytesTotal)} (${Math.min(100,Math.round(((p.fileBytesDone||0)/p.fileBytesTotal)*100))}%)`:'';
  const tail=p.cancelling||undoCancelling?' · 正在安全中止当前文件…':'';
  return p.currentFile?`第 ${cur} / ${p.total} 项 · ${phase} ${p.currentFile}${bytes}${tail}`:`撤销进度 ${p.done} / ${p.total}${tail}`;
 }
 const [detailLoading,setDetailLoading]=useState(false),[detailFilter,setDetailFilter]=useState<'all'|'attention'|'done'|'unmatched'>('all');
 function closeDetails(){detailRequest.current++;setDetails(null);setDetailLoading(false);setDetailFilter('all');setError('');}
 const isDetailAttention=(state:string)=>['failed','conflict','blocked','copied'].includes(state);
 const isDetailDone=(state:string)=>['done','undone'].includes(state);
 const detailPriority=(state:string)=>state==='failed'?0:state==='conflict'||state==='blocked'?1:state==='done'||state==='undone'?2:3;
 function splitFileDisplay(rel:string){const clean=displayPath(rel);const idx=Math.max(clean.lastIndexOf('\\'),clean.lastIndexOf('/'));return idx>=0?{dir:clean.slice(0,idx+1),name:clean.slice(idx+1)}:{dir:'',name:clean};}
 useEffect(()=>{if(!active){detailRequest.current++;setDetailLoading(false);setConfirmation(false);setResuming(false);setArchiveConfirm(false);setReviewOpen(false);}},[active]);
 const [search,setSearch]=useState(''),[stateFilter,setStateFilter]=useState(''),[archiveFilter,setArchiveFilter]=useState(''),[from,setFrom]=useState(''),[until,setUntil]=useState(''),[offset,setOffset]=useState(0),[total,setTotal]=useState(0),[archiveConfirm,setArchiveConfirm]=useState(false);
 const [resuming,setResuming]=useState(false);
 const [items,setItems]=useState<HistoryItem[]>([]),[details,setDetails]=useState<Preview|null>(null),[confirmation,setConfirmation]=useState(false),[checked,setChecked]=useState(false),[rescueChecked,setRescueChecked]=useState(false),[undoPreflight,setUndoPreflight]=useState<UndoPreflight|null>(null),[busy,setBusy]=useState(false),[error,setError]=useState('');
 const modeViews=useRef(new Map<boolean,{search:string;stateFilter:string;archiveFilter:string;from:string;until:string;offset:number;details:Preview|null}>()),previousMode=useRef(exceptions),modeView=useRef({search,stateFilter,archiveFilter,from,until,offset,details});modeView.current={search,stateFilter,archiveFilter,from,until,offset,details};
 useLayoutEffect(()=>{if(previousMode.current===exceptions)return;detailRequest.current++;setDetailLoading(false);setDetailFilter('all');setConfirmation(false);setResuming(false);setArchiveConfirm(false);setReviewOpen(false);modeViews.current.set(previousMode.current,modeView.current);const v=modeViews.current.get(exceptions);setSearch(v?.search||'');setStateFilter(v?.stateFilter||'');setArchiveFilter(v?.archiveFilter||'');setFrom(v?.from||'');setUntil(v?.until||'');setOffset(v?.offset||0);setDetails(v?.details||null);previousMode.current=exceptions;},[exceptions]);
 useEffect(()=>{if(active&&details&&!openRequest)void view(details.batch.id,details.offset);},[active]);
 useEffect(()=>{if(active&&openRequest){void view(openRequest.id,0,'all',!!openRequest.undo);onOpenRequestHandled?.();}},[active,openRequest?.revision]);
 useRecordLease(call,'batches',details?.batch.id,active);
 async function refresh(){const id=++request.current;try{const result=await call<HistoryItem[]|{items:HistoryItem[];total:number}>(exceptions?'exception_list':'history_list',{query:{search,status:stateFilter,profileId:'',archive:archiveFilter,after:from?Math.floor(new Date(from+'T00:00:00').getTime()/1000):null,before:until?Math.floor(new Date(until+'T23:59:59').getTime()/1000):null,offset,limit:50}});if(id!==request.current)return;setItems(Array.isArray(result)?result:result.items);setTotal(Array.isArray(result)?result.length:result.total);setError('');if(!Array.isArray(result)&&offset>=result.total&&offset>0)setOffset(Math.max(0,Math.floor((result.total-1)/50)*50));}catch(e){if(id===request.current)setError(String(e));}}
 useEffect(()=>{if(!active)return;const timer=setTimeout(()=>void refresh(),180);return()=>{clearTimeout(timer);request.current++;};},[active,refreshKey,exceptions,search,stateFilter,archiveFilter,from,until,offset]);
 const preflightReq=useRef(0);
 const [preflightLoading,setPreflightLoading]=useState(false),[preflightError,setPreflightError]=useState('');
 async function openUndoDialog(batchId:string){
  const req=++preflightReq.current;
  setChecked(false);setRescueChecked(false);setUndoPreflight(null);setPreflightError('');setPreflightLoading(true);setError('');setConfirmation(true);
  try{
   const pre=await call<UndoPreflight>('batch_undo_preflight',{id:batchId});
   if(req===preflightReq.current)setUndoPreflight(pre);
  }catch(e){
   if(req===preflightReq.current){setUndoPreflight(null);setPreflightError(`撤销前检查失败，请返回重试：${String(e)}`);}
  }finally{
   if(req===preflightReq.current)setPreflightLoading(false);
  }
 }
 async function view(id:string,offset=0,filter:'all'|'attention'|'done'|'unmatched'=detailFilter,autoUndo=false){
  const request=++detailRequest.current;
  setDetailFilter(filter);
  const backendFilter=filter==='all'?'all':filter==='attention'?'history_attention':filter==='done'?'history_done':'history_unmatched';
  setDetailLoading(true);setError('');
  try{const result=await call<Preview>('preview_page',{id,offset,filter:backendFilter});if(request===detailRequest.current){setDetails(result);if(autoUndo&&['completed','cancelled','paused','interrupted','partialUndo'].includes(result.batch.status)){void openUndoDialog(result.batch.id);}}}
  catch(e){if(request===detailRequest.current)setError(String(e));}
  finally{if(request===detailRequest.current)setDetailLoading(false);}
 }
 async function recover(id:string){const request=++detailRequest.current;setBusy(true);onBusy(true);setError('');try{const next=await call<Preview>('batch_recover',{id});if(request===detailRequest.current){setDetails(next);setDetailLoading(false);}await refresh();}catch(e){if(request===detailRequest.current)setError(String(e));}finally{setBusy(false);onBusy(false);}}
 const undoIssues=undoPreflight?.issues||[];
 const undoNeedsRescue=undoIssues.length>0;
 const undoCanRescue=undoNeedsRescue&&undoIssues.every(i=>i.canRecreate||i.canAcceptReplaced);
 const undoHasMissing=undoIssues.some(i=>i.kind==='missing');
 const undoHasTargetLost=undoIssues.some(i=>(i.role==='target'||i.role==='both')&&(i.kind==='missing'||i.kind==='replaced'));
 const undoCanSubmit=!busy&&!detailLoading&&!preflightLoading&&!preflightError&&!!undoPreflight&&checked&&(!undoNeedsRescue||(undoCanRescue&&rescueChecked));
 async function undo(){
  if(!details||!undoCanSubmit||undoJob.current)return;
  const jobId=crypto.randomUUID();
  undoJob.current=jobId;
  setBusy(true);onBusy(true);setError('');setUndoProgress(null);setUndoCancelling(false);
  let live=true;
  const timer=setInterval(()=>{
   void call<UndoProgress>('operation_progress',{jobId}).then(p=>{if(live&&p)setUndoProgress(p);}).catch(()=>{});
  },200);
  try{
   const payload=undoNeedsRescue&&rescueChecked?{id:details.batch.id,token:details.batch.token,confirmed:true,allowRecreateSource:true,jobId}:{id:details.batch.id,token:details.batch.token,confirmed:true,jobId};
   const result=await call<Preview>('batch_undo',payload);
   setConfirmation(false);setUndoPreflight(null);setDetails(result);await refresh();onChanged();
  }catch(e){setError(String(e));}
  finally{live=false;clearInterval(timer);undoJob.current='';setUndoProgress(null);setUndoCancelling(false);setBusy(false);onBusy(false);}
 }
 return <section className={`workflow-page history-page records-page lh-history-page ${exceptions?'exceptions-page':''}`} hidden={!active}>
  <div className="lh-sub-bar lh-history-bar">
   <label className="lh-search-wrap"><Search size={13}/><input className="lh-flat-search" aria-label="搜索历史或异常" placeholder="搜索目录、规则、路径或错误…" value={search} onChange={e=>{setSearch(e.target.value);setOffset(0);}}/></label>
   <Select className="short-options lh-compact-select" aria-label="筛选历史或异常状态" value={stateFilter} onChange={e=>{setStateFilter(e.target.value);setOffset(0);}}>{[['','全部状态'],['failed','失败'],['blocked','权限或条件阻止'],['conflict','冲突'],['paused','暂停'],['interrupted','中断'],['partialUndo','部分撤销'],['completed','已完成']].map(([id,name])=><option key={id} value={id}>{name}</option>)}</Select>
   <details className="lh-history-more-filter"><summary className="lh-ghost-btn">日期与归档</summary><div className="history-extra-filters"><label>开始日期<input type="date" aria-label="历史开始日期" value={from} onChange={e=>{setFrom(e.target.value);setOffset(0);}}/></label><label>结束日期<input type="date" aria-label="历史结束日期" value={until} onChange={e=>{setUntil(e.target.value);setOffset(0);}}/></label><label>归档范围<Select aria-label="历史归档范围" value={archiveFilter} onChange={e=>{setArchiveFilter(e.target.value);setOffset(0);}}><option value="">未归档</option><option value="all">含归档</option><option value="archived">仅归档</option></Select></label></div></details>
   <span className="lh-page-stat">共 {total} 批</span>
   <div className="lh-sub-bar-right"><button type="button" className="lh-ghost-btn" disabled={busy} onClick={()=>void refresh()}>刷新记录</button></div>
  </div>
  {error&&<div className="error" role="alert">{error}</div>}
  <div className={`workflow-body workspace-content${items.length===0?' is-empty-body':''}`}>
   <section className="surface-section">
    {items.length>0?<div className="record-table-wrap"><table className="record-table history-table batch-history-table"><colgroup><col className="history-meta-col"/><col/><col className="history-state-col"/><col className="history-actions-col"/></colgroup><thead><tr><th>目录 / 时间</th><th>逐项结果</th><th>批次状态</th><th>操作</th></tr></thead><tbody>{items.map(item=>{const folderName=batchFolderName(item.batch.rootId);const primaryTitle=folderName||item.batch.profileName;const showRuleSub=!!folderName&&!!item.batch.profileName&&item.batch.profileName!==folderName;return <tr key={item.batch.id} data-state={item.counts.failed?'failed':item.batch.status}>
     <td><strong className="record-title">{primaryTitle}</strong><span className="record-secondary record-timestamp">{showRuleSub?`${item.batch.profileName} · `:''}{new Date(item.batch.createdAt*1000).toLocaleString('zh-CN',{hour12:false})}</span></td>
     <td><span className="batch-count-summary">{(()=>{const unexecuted=['preview','expired','discarded'].includes(item.batch.status)&&!(item.counts.done||0)&&!(item.counts.failed||0)&&!(item.counts.undone||0);if(unexecuted){const parts:string[]=[];if(item.counts.blocked)parts.push(`预览受阻 ${item.counts.blocked} 项`);if(item.counts.conflict)parts.push(`预览冲突 ${item.counts.conflict} 项`);if(item.counts.ready)parts.push(`就绪 ${item.counts.ready} 项`);return parts.length?`${parts.join('，')}，尚未执行`:'预览尚未执行';}if(item.batch.status==='partialUndo'){return item.counts.undone?`已撤销 ${item.counts.undone} 项，未撤销 ${item.counts.done||0} 项`:`完成 ${item.counts.done||0} 项 · 撤销未执行`;}return `${item.counts.undone?`已撤销 ${item.counts.undone} 项`:`完成 ${item.counts.done||0} 项`}${item.counts.failed?`，失败 ${item.counts.failed} 项`:''}${item.counts.blocked?`，阻止 ${item.counts.blocked} 项`:''}${item.counts.conflict?`，冲突 ${item.counts.conflict} 项`:''}`;})()}</span>{(item.counts.copied||0)>0&&<small className="record-secondary">源文件保留副本 {item.counts.copied}</small>}</td>
     <td>{(()=>{const st=batchStatusDisplay(item.batch.status,item.counts);return <StatusTag state={st.state} label={st.label}/>;})()}</td>
     <td><div className="record-actions"><button className="button-accent" disabled={busy} onClick={()=>void view(item.batch.id,0,'all')}>查看详情</button>{(['interrupted','partialUndo'].includes(item.batch.status)||!!item.counts.failed||!!item.counts.copied)&&<button disabled={busy} onClick={()=>void recover(item.batch.id)}>核对执行状态</button>}</div></td>
    </tr>;})}</tbody></table></div>:<div className="workspace-empty"><span className="lh-empty-icon is-lg" aria-hidden="true">{exceptions?<CheckCircle2 size={22} strokeWidth={1.6}/>:<History size={22} strokeWidth={1.6}/>}</span><strong>{search||stateFilter||from||until||archiveFilter?'没有符合筛选条件的记录':exceptions?'暂无需要关注的批次':'还没有执行记录'}</strong><p>{search||stateFilter||from||until||archiveFilter?'可调整关键词、状态、日期或归档范围。':exceptions?'冲突、失败、暂停和中断批次会在这里保留处理入口。':'实际执行后，每个文件的结果都会记录在这里。'}</p></div>}
   </section>
  </div>{(total>items.length||offset>0)&&<div className="workflow-pager"><span>{total?offset+1:0}–{Math.min(offset+items.length,total)} / {total} 批</span><button disabled={busy||!offset} onClick={()=>setOffset(Math.max(0,offset-50))}>上一页</button><button disabled={busy||offset+items.length>=total} onClick={()=>setOffset(offset+50)}>下一页</button></div>}
  <Modal className="history-detail-dialog" open={active&&!!details&&!confirmation&&!resuming&&!archiveConfirm&&!reviewOpen} title="操作批次详情" layout="workspace" description="核对逐项操作结果，再决定重试或撤销" busy={busy||detailLoading} onClose={closeDetails} actions={<><div className="detail-actions-left"><button className="detail-quiet-btn" disabled={busy||detailLoading} onClick={()=>void openReview()}>关注状态…</button><button className="detail-quiet-btn" disabled={busy||detailLoading||!details||!['completed','cancelled','undone'].includes(details.batch.status)} onClick={()=>{setChecked(false);setArchiveConfirm(true);}}>归档管理…</button></div><button className={details?.batch.status==='partialUndo'&&(details.counts.done||0)>0?'primary':undefined} disabled={busy||detailLoading||!details||!['completed','cancelled','paused','interrupted','partialUndo'].includes(details.batch.status)} onClick={()=>{if(details)void openUndoDialog(details.batch.id);}}>撤销本批次…</button>{details?.batch.status==='paused'&&<button className="primary" disabled={busy} onClick={()=>{setChecked(false);setResuming(true);}}>继续任务…</button>}{details&&onPreview&&<button className={details.batch.status==='preview'||details.counts.failed||details.counts.ready?'primary':''} disabled={busy||detailLoading||!(details.batch.status==='preview'||details.counts.failed||details.counts.ready)} onClick={()=>void (async()=>{if(busy||detailLoading)return;setBusy(true);onBusy(true);setError('');try{const p=details.batch.status==='preview'?details:await call<Preview>('batch_retry',{id:details.batch.id});onPreview(p);}catch(e){setError(String(e));}finally{setBusy(false);onBusy(false);}})()}>检查 / 重试未完成项</button>}<button disabled={busy} onClick={closeDetails}>关闭</button></>}>
   {details&&(()=>{
    const totalAll=Object.values(details.counts).reduce((a,b)=>a+b,0)||details.total;
    const attentionCount=(details.counts.failed||0)+(details.counts.conflict||0)+(details.counts.blocked||0)+(details.counts.copied||0);
    const doneCount=(details.counts.done||0)+(details.counts.undone||0);
    const doneLabel=(details.counts.undone||0)>0&&!(details.counts.done||0)?`已撤销 ${doneCount}`:(details.counts.undone||0)>0?`完成 / 已撤销 ${doneCount}`:`成功 ${doneCount}`;
    const unmatchedCount=(details.counts.unmatched||0)+(details.counts.ignored||0)+(details.counts.skipped||0);
    const sortedRows=[...details.rows].sort((a,b)=>detailPriority(a.state)-detailPriority(b.state));
    const shownRows=detailFilter==='all'?sortedRows:detailFilter==='attention'?sortedRows.filter(op=>isDetailAttention(op.state)):detailFilter==='done'?sortedRows.filter(op=>isDetailDone(op.state)):sortedRows.filter(op=>!isDetailAttention(op.state)&&!isDetailDone(op.state));
    const detailStatus=batchStatusDisplay(details.batch.status,details.counts);
    return <>{detailLoading&&<p role="status">正在读取批次详情…</p>}{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}<div className="detail-batch-heading"><div className="detail-batch-title"><strong>{batchFolderName(details.batch.rootId)||details.batch.profileName}</strong>{batchFolderName(details.batch.rootId)&&details.batch.profileName&&<span className="record-secondary">{details.batch.profileName}</span>}<StatusTag state={detailStatus.state} label={detailStatus.label}/></div><div className="detail-filter-pills" role="tablist" aria-label="按结果筛选">{([['all',`全部 ${totalAll}`],...(attentionCount?[['attention',`失败 / 异常 ${attentionCount}`]]:[]),...(doneCount?[['done',doneLabel]]:[]),...(unmatchedCount?[['unmatched',`未命中 ${unmatchedCount}`]]:[])] as ['all'|'attention'|'done'|'unmatched',string][]).map(([key,label])=><button key={key} type="button" role="tab" aria-selected={detailFilter===key} className={`detail-filter-pill tone-${key} ${detailFilter===key?'is-active':''}`} onClick={()=>void view(details.batch.id,0,key)}>{label}</button>)}</div></div><div className="record-table-wrap"><table className="record-table operation-detail-table"><colgroup><col className="detail-col-file"/><col className="detail-col-action"/><col className="detail-col-result"/></colgroup><thead><tr><th>文件与去向</th><th className="col-center">动作</th><th>结果与原因</th></tr></thead><tbody>{shownRows.map(op=>{const hasTarget=!!op.target&&op.target!=='—'&&op.state!=='unmatched';const src=splitFileDisplay(op.source);return <tr key={op.id} data-state={op.state}><td><div className="detail-path-pair"><div className="detail-source-line" title={displayPath(op.source)}>{op.directory&&<span className="lh-folder-badge" aria-label="文件夹">📁</span>}{src.dir&&<span className="detail-dir-prefix">{src.dir}</span>}<strong className="detail-file-name">{src.name||displayPath(op.source)}</strong>{op.directory&&!!op.fileCount&&<small className="record-secondary">（{op.fileCount} 个文件）</small>}</div>{hasTarget?<div className="detail-target-line" title={displayPath(op.target)}><span className="detail-arrow" aria-hidden="true">↳</span><span>{displayPath(op.target)}</span></div>:<div className="detail-target-muted">无匹配规则，保持原位</div>}</div></td><td className="col-center"><span className="detail-action-text">{actionLabels[op.action]||op.action}</span>{op.directory&&<small className="record-secondary">整目录</small>}{op.chainId&&<small className="record-secondary">第{op.stepIndex}步</small>}</td><td><div className="detail-result-head"><StatusTag state={op.state}/>{['done','copied','undone','ready','failed','conflict','blocked'].includes(op.state)&&<button className="reveal-btn detail-locate-btn" disabled={busy} title="在资源管理器中定位文件" onClick={()=>void call('reveal_in_explorer',{rootId:op.state==='done'?op.targetRootId:op.sourceRootId,relativePath:op.state==='done'?op.target:op.source}).catch(e=>setError(String(e)))}>定位</button>}</div>{op.reasons.length>0&&<div className="detail-reason-list">{op.reasons.map((r,i)=>{const h=humanizeReason(r);return <div key={i} className="detail-reason-item"><p className="detail-reason-summary">{h.summary}</p>{h.detail&&<details className="detail-tech-toggle"><summary>技术详情</summary><p>{h.detail}</p></details>}</div>;})}</div>}</td></tr>;})}{shownRows.length===0&&<tr><td colSpan={3} className="detail-empty-row">此分类暂无条目，可切换「全部」查看。</td></tr>}</tbody></table></div>{(details.total>details.rows.length||details.offset>0)&&<div className="workflow-pager"><span>{details.total?details.offset+1:0}–{Math.min(details.offset+details.rows.length,details.total)} / {details.total}</span><button disabled={details.offset===0||busy} onClick={()=>void view(details.batch.id,Math.max(0,details.offset-pageSize),detailFilter)}>上一页</button><button disabled={details.offset+details.rows.length>=details.total||busy} onClick={()=>void view(details.batch.id,details.offset+details.rows.length,detailFilter)}>下一页</button></div>}</>;
   })()}
  </Modal>
  <Modal open={active&&confirmation} title="确认撤销本批次" tone="warning" busy={busy} onClose={()=>setConfirmation(false)} actions={<><button disabled={busy} onClick={()=>setConfirmation(false)}>返回详情</button>{busy&&<button disabled={undoCancelling} onClick={()=>{setUndoCancelling(true);void call('operation_cancel',{jobId:undoJob.current}).catch(e=>{setUndoCancelling(false);setError(String(e));});}}>{undoCancelling?'正在安全中止…':'请求取消'}</button>}<button className="primary" disabled={!undoCanSubmit} onClick={()=>void undo()}>{busy?'正在撤销…':undoNeedsRescue&&undoCanRescue?(undoHasMissing?'重建并还原':'确认还原至此目录'):'确认撤销'}</button></>}>
   <p>将逆序恢复本批次移动、暂存或重命名的文件，并移除创建的副本；若原位被占或内容已变动则自动跳过。新建空目录保留。</p>
   {preflightLoading&&<p role="status">正在核对源目录与目标目录状态…</p>}
   {preflightError&&<div className="workflow-dialog-error" role="alert">{preflightError}</div>}
   {busy&&undoProgress&&<div className="execute-progress-box" role="status"><div className="execute-progress-text">{undoProgressSummary(undoProgress)}</div>{(undoProgress.total>0||(undoProgress.fileBytesTotal||0)>=1024*1024)&&<div className="execute-progress-track"><div className="execute-progress-fill" style={{width:`${Math.min(100,Math.round(undoProgress.fileBytesTotal&&undoProgress.fileBytesTotal>=1024*1024?((undoProgress.fileBytesDone||0)/undoProgress.fileBytesTotal)*100:(undoProgress.done/Math.max(undoProgress.total,1))*100))}%`}}/></div>}</div>}
   {undoNeedsRescue&&<div className="undo-rescue-box" role="note">
    <strong>{undoCanRescue?(undoHasMissing?'原目录已不存在，文件目前仍完好保留在目标目录':'原目录已被重建或身份变化，文件目前仍完好保留在目标目录'):undoHasTargetLost?'目标目录已不存在或已变化，无法安全找回原已移动文件':'相关目录权限不足或授权已变更，暂不能撤销'}</strong>
    <ul>{undoIssues.map(issue=>{const isTarget=issue.role==='target'||issue.role==='both';const roleTag=issue.role==='target'?'目标目录':issue.role==='both'?'源/目标目录':'原目录';return <li key={issue.rootId}><b>{issue.name}</b>（{roleTag}{issue.path?` · ${displayPath(issue.path)}`:''}）· 涉及 {issue.itemCount} 项：{issue.kind==='missing'?(isTarget?'目标文件夹已删除，无法从中取回已移动文件（请先从系统回收站或备份恢复该目录）':'原文件夹已删除（若在系统回收站中还原可直接原样撤销）'):issue.kind==='replaced'?(isTarget?'目标文件夹已被删除并重建，系统身份已变化，无法安全校验文件':'目录已被删除并重建，系统目录身份已变化'):issue.kind==='readonly'?'目录当前仅有读取权限，请先在「目录与权限」授予写入':'目录授权已移除或路径无效，请先重新授权'}</li>;})}</ul>
    {undoCanRescue?<label className="workflow-check"><input type="checkbox" checked={rescueChecked} disabled={busy} onChange={e=>setRescueChecked(e.target.checked)}/>{undoHasMissing?'我确认允许在原路径自动重建缺失的源目录，并按本批次精确清单将文件安全移回。':'我确认上述当前目录为预期还原位置，按本批次精确清单将文件安全移回。'}</label>:<p className="undo-rescue-hint">{undoHasTargetLost?'当前目标目录已缺失或重建，无法自动还原；请先恢复目标目录或手动核对文件位置。':'当前存在权限不足或未授权的目录，请先在「设置与授权 → 目录与权限」补齐写入权限后再重试撤销。'}</p>}
   </div>}
   <label className="workflow-check"><input type="checkbox" checked={checked} disabled={busy} onChange={e=>setChecked(e.target.checked)}/>我确认撤销此批次，并移除本次创建的副本。</label>
   {error&&<div className="workflow-dialog-error">{error}</div>}
  </Modal>
 <Modal open={active&&archiveConfirm} title="归档记录" busy={busy} onClose={()=>setArchiveConfirm(false)} actions={<><button disabled={busy} onClick={()=>setArchiveConfirm(false)}>取消</button><button className="primary" disabled={busy} onClick={()=>void (async()=>{if(!details)return;setBusy(true);onBusy(true);try{await call('history_archive',{id:details.batch.id,archived:!(details.batch.archived??archiveFilter==='archived'),confirmed:true});setArchiveConfirm(false);setDetails(null);await refresh();}catch(e){setError(String(e));}finally{setBusy(false);onBusy(false);}})()}>{(details?.batch.archived??archiveFilter==='archived')?'恢复到常用历史':'确认归档'}</button></>}><p>归档仅收纳显示，不影响记录查询与撤销凭据；可通过「日期与归档」随时查回。</p>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</Modal>
 <Modal open={active&&resuming} title="确认继续任务" tone="warning" busy={busy} onClose={()=>setResuming(false)} actions={<><button disabled={busy} onClick={()=>setResuming(false)}>取消</button>{busy&&<><button onClick={()=>void call('operation_pause',{jobId:resumeJob.current}).catch(e=>setError(String(e)))}>请求暂停</button><button onClick={()=>void call('operation_cancel',{jobId:resumeJob.current}).catch(e=>setError(String(e)))}>请求取消</button></>}<button className="primary" disabled={busy||!checked} onClick={()=>void (async()=>{if(!details||resumeJob.current)return;const jobId=crypto.randomUUID();resumeJob.current=jobId;setBusy(true);onBusy(true);try{setDetails(await call<Preview>('plan_resume',{id:details.batch.id,token:details.batch.token,confirmed:true,jobId}));setResuming(false);await refresh();onChanged();}catch(e){setError(String(e));}finally{resumeJob.current='';setBusy(false);onBusy(false);}})()}>确认继续</button></>}><p>仅继续尚未完成的操作，已完成步骤不重复；规则与文件状态将重新校验。</p><label className="workflow-check"><input type="checkbox" disabled={busy} checked={checked} onChange={e=>setChecked(e.target.checked)}/>我确认继续执行剩余操作。</label>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</Modal>
 <Modal open={active&&reviewOpen} title="处理异常关注状态" busy={busy} onClose={()=>setReviewOpen(false)} actions={<><button disabled={busy} onClick={()=>setReviewOpen(false)}>返回详情</button><button className="primary" disabled={busy||(!review?.reviewed&&!review?.allowed)} onClick={()=>void saveReview()}>{review?.reviewed?'重新关注此批次':'标记已处理'}</button></>}><p>{review?.reviewed?'此批次已标记处理，可重新加入关注列表。':'标记已处理仅消除异常角标，原始记录与撤销凭据继续保留。'}</p>{review?.retryOf&&<p>重试来源批次：{review.retryOf}</p>}{!review?.allowed&&!review?.reviewed&&<p>请先完成暂停、中断或未完成的恢复，再标记已处理。</p>}{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</Modal></section>;
}

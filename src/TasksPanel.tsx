import {useEffect,useState} from 'react';
import {listen,type UnlistenFn} from '@tauri-apps/api/event';
import {isTauri} from '@tauri-apps/api/core';
import {Modal} from './Modal';
import {StatusTag,DateStamp,SectionHeading,InfoBanner,displayPath} from './Presentation';
import type {Call,Preview,Profile,HistoryItem,Root} from './domain';
type Task={id:string;rootId:string;rootName:string;profileId:string;profileName:string;createdAt:number;state:string};
type Proposal={id:string;paths:string[];authorizationRoots:string[];origin?:string;profileId?:string|null;requiresAuthorization?:boolean};
type Monitor={rootId:string;profileId:string;checkedAt:number;error:string|null};
export function TasksPanel({active,roots,call,profiles,profileId,onProfile,onPreview,onAccepted,onCount}:{active:boolean;roots:Root[];call:Call;profiles:Profile[];profileId:string;onProfile:(id:string)=>void;onPreview:(preview:Preview)=>void;onAccepted:()=>Promise<void>;onCount:(count:number)=>void}){
 const [previews,setPreviews]=useState<HistoryItem[]>([]);
 const [items,setItems]=useState<Task[]>([]),[monitors,setMonitors]=useState<Monitor[]>([]),[proposal,setProposal]=useState<Proposal|null>(null),[checked,setChecked]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState('');
 async function refresh(){try{const tasks=await call<Task[]>('queue_list');setItems(tasks);onCount(tasks.length);const pending=await call<HistoryItem[]>('preview_list');setPreviews(pending);onCount(tasks.length+pending.length);if(active)setMonitors(await call<Monitor[]>('monitor_status'));}catch(e){if(active)setError(String(e));}}
 useEffect(()=>{void refresh();const timer=setInterval(()=>void refresh(),10000);return()=>clearInterval(timer);},[active]);
 useEffect(()=>{if(!isTauri())return;let disposed=false;const stops:UnlistenFn[]=[];async function bind(){const a=await listen<Proposal>('fileflow:drop-proposal',event=>{setProposal(current=>current||event.payload);});if(disposed)a();else stops.push(a);const b=await listen('fileflow:queue-updated',()=>void refresh());if(disposed)b();else stops.push(b);const c=await listen<string>('fileflow:input-error',event=>setError(event.payload));if(disposed)c();else stops.push(c);}void bind().catch(()=>{});return()=>{disposed=true;stops.forEach(stop=>stop());};},[]);
 useEffect(()=>{if(!isTauri()||proposal)return;let live=true;const pending=()=>void call<Proposal|null>('drop_pending').then(p=>{if(live&&p)setProposal(p);}).catch(()=>{});pending();const timer=setInterval(pending,1000);return()=>{live=false;clearInterval(timer);};},[proposal?.id]);
 useEffect(()=>{if(!proposal)return;setChecked(proposal.requiresAuthorization===false);setError('');if(proposal.profileId)onProfile(proposal.profileId);},[proposal?.id]);
 async function accept(){if(!proposal||!checked)return;setBusy(true);setError('');try{const pages=await call<Preview[]>('drop_preview',{id:proposal.id,profileId,confirmed:true});setProposal(null);await onAccepted();await refresh();if(pages.length)onPreview(pages[0]);}catch(e){setError(`${String(e)}。请求保留，可检查后重试。`);}finally{setBusy(false);}}
 async function dismissProposal(){if(proposal)await call('drop_dismiss',{id:proposal.id}).catch(()=>{});setProposal(null);}
 async function resume(id:string,regenerate=false){setBusy(true);setError('');try{onPreview(await call<Preview>(regenerate?'preview_regenerate':'preview_resume',{id}));}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function preview(id:string){setBusy(true);setError('');try{onPreview(await call<Preview>('queue_preview',{id}));await refresh();}catch(e){setError(String(e));}finally{setBusy(false);}}
 return <><section className="workflow-page tasks-page records-page" hidden={!active}>
  <div className="panel-head"><b>待确认任务</b><button disabled={busy} onClick={()=>void refresh()}>刷新</button></div>
  {error&&<div className="error" role="alert">{error}</div>}
  <div className="workflow-body workspace-content">
   <InfoBanner title="先检查预览，再确认执行">可将文件或文件夹拖入窗口。拖入和方案中的旧版监听只生成待确认任务。独立文件夹监控可在明确授权后自动整理。</InfoBanner>
   <section className="surface-section pending-preview-section" aria-label="未执行预览">
    <SectionHeading title="未执行预览" count={previews.length} description="最近100项 · 关闭软件后仍保留；过期预览请重新生成。"/>
    {previews.length>0?<div className="record-table-wrap"><table className="record-table pending-table"><colgroup><col/><col className="count-col"/><col className="pending-status-col"/><col className="pending-actions-col"/></colgroup><thead><tr><th>方案 / 来源 / 时间</th><th>就绪项</th><th>状态</th><th>操作</th></tr></thead><tbody>{previews.map(item=>{
     const expired=item.batch.expiresAt<Date.now()/1000,root=roots.find(r=>r.id===item.batch.rootId);
     return <tr key={item.batch.id} data-state={expired?'expired':'preview'}>
      <td><strong className="record-title">{item.batch.profileName}</strong><span className="record-secondary" title={displayPath(root?.path)}>来源：{root?.name||'授权目录已移除'}</span><span className="record-secondary record-timestamp">{new Date(item.batch.createdAt*1000).toLocaleString('zh-CN',{hour12:false})}</span></td>
      <td><span className={`number-chip ${(item.counts.ready||0)>0?'number-blue':''}`}>{item.counts.ready||0}</span></td>
      <td><StatusTag state={expired?'expired':'preview'} label={expired?'已过期，需重新生成':'等待确认'}/></td>
      <td><div className="record-actions"><button className={expired?'':'button-accent'} disabled={busy||expired} title={expired?'预览已过期，请重新生成':'继续检查此预览，不执行文件操作'} onClick={()=>void resume(item.batch.id)}>继续检查</button><button className={expired?'button-accent':''} disabled={busy} onClick={()=>void resume(item.batch.id,true)}>重新生成</button><button className="button-danger-quiet" disabled={busy} title="仅丢弃预览，不修改文件" onClick={()=>void call('preview_discard',{id:item.batch.id}).then(refresh).catch(e=>setError(String(e)))}>丢弃预览</button></div></td>
     </tr>;
    })}</tbody></table></div>:<div className="workspace-empty compact-empty"><strong>暂无未执行预览</strong><p>生成的整理计划会保存在这里，等待你检查和确认。</p></div>}
   </section>
   <section className="surface-section" aria-label="新发现的任务">
    <SectionHeading title="新发现的任务" count={items.length} description="文件拖入或目录监听发现变化后，先检查并生成预览。"/>
    {items.length>0?<div className="record-table-wrap"><table className="record-table queue-table"><thead><tr><th>来源目录</th><th>规则方案</th><th>发现时间</th><th>处理</th></tr></thead><tbody>{items.map(item=><tr key={item.id} data-state="preview"><td><strong className="record-title">{item.rootName}</strong></td><td>{item.profileName}</td><td><DateStamp timestamp={item.createdAt}/></td><td><div className="record-actions"><button className="button-accent" disabled={busy} onClick={()=>void preview(item.id)}>检查并生成预览</button><button className="button-danger-quiet" disabled={busy} onClick={()=>void call('queue_dismiss',{id:item.id}).then(refresh).catch(e=>setError(String(e)))}>忽略此任务</button></div></td></tr>)}</tbody></table></div>:<div className="workspace-empty compact-empty"><p>{previews.length?'没有新发现的任务；上方未执行预览可继续检查。':'暂无待确认任务。可拖入文件，或在规则方案中配置目录监听。'}</p></div>}
   </section>
   {monitors.length>0&&<section className="surface-section legacy-monitor-section"><SectionHeading title="旧版监听最近检查" count={monitors.length} description="这里只生成待办；自动整理请在文件夹监控中单独授权。"/><div className="legacy-monitor-list">{monitors.map(m=><div key={`${m.rootId}:${m.profileId}`} className="legacy-monitor-row"><div><strong>{profiles.find(p=>p.id===m.profileId)?.name||'方案已移除'}</strong><span className="record-secondary">{new Date(m.checkedAt*1000).toLocaleString('zh-CN',{hour12:false})}</span></div><StatusTag state={m.error?'error':'done'} label={m.error?'检查异常':'检查正常'}/><p>{m.error||'正常，仅准备待确认任务'}</p></div>)}</div></section>}
  </div>
 </section>
 <Modal open={!!proposal} title="选择整理方案" description="核对来源范围，选择方案后生成只读预览" busy={busy} onClose={()=>void dismissProposal()} actions={<><button disabled={busy} onClick={()=>void dismissProposal()}>取消</button><button className="primary" disabled={!checked||busy} onClick={()=>void accept()}>生成整理预览</button></>}><p>{proposal?.origin==='contextMenu'?'来自资源管理器右键菜单':proposal?.origin==='commandLine'?'来自命令行':'来自拖放'} · {proposal?.paths.length} 个文件或文件夹。只生成预览，不执行文件操作。</p><details><summary>查看所选路径</summary><ul>{proposal?.paths.slice(0,20).map(path=><li key={path}>{path}</li>)}</ul>{(proposal?.paths.length||0)>20&&<p>另有 {(proposal?.paths.length||0)-20} 项</p>}</details><p>来源授权目录{proposal?.requiresAuthorization===false?'已授权；本次仅扫描选中范围。':'将以只读方式添加，请确认：'}</p><ul>{proposal?.authorizationRoots.map(path=><li key={path}>{path}</li>)}</ul><label>使用方案<select value={profileId} disabled={busy} onChange={e=>onProfile(e.target.value)}>{profiles.map(profile=><option key={profile.id} value={profile.id}>{profile.name}</option>)}</select></label><label className="workflow-check" hidden={proposal?.requiresAuthorization===false}><input type="checkbox" checked={checked} disabled={busy} onChange={e=>setChecked(e.target.checked)}/>我允许只读访问上述来源目录，仅为选中内容生成整理预览。</label>{error&&<div className="workflow-dialog-error">{error}</div>}</Modal></>;
}

import {useEffect,useState} from 'react';
import {Folder,History,ShieldCheck,Settings2,Pause,Play,Square,Trash2,Eye,Zap,ChevronRight,Info,Clock3,RefreshCw,Plus} from 'lucide-react';
import {Modal} from './Modal';
import type {Call,Root,Profile,Preview} from './domain';
import './folder-monitor.css';

type Monitor={id:string;rootId:string;profileId:string;state:string;intervalSeconds:number;stableSeconds:number;recursive:boolean;excluded:string[];automatic:boolean;approval?:string};
type Run={id:string;monitorId:string;createdAt:number;status:string;message:string;stableFiles:number;batchId:string|null;rootName?:string;rootPath?:string;profileName?:string};
type RunFilter='all'|'attention'|'pending'|'completed'|'observing';
const statuses:Record<string,string>={running:'监控中',paused:'已暂停',stopped:'已关闭',observing:'观察稳定性',preview:'待确认',review:'需人工检查',executing:'自动整理开始',completed:'自动整理完成',cancelled:'已取消',failed:'部分失败',error:'检查失败',unmatched:'无需处理',fallback:'定期扫描模式'};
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
 if(['review','paused'].includes(status))return 'amber';
 if(['completed','running'].includes(status))return 'green';
 if(['preview','executing'].includes(status))return 'blue';
 return 'slate';
}
function StatusBadge({status}:{status:string}){
 return <span className={`monitor-status tone-${tone(status)}`}><i aria-hidden="true"/>{statuses[status]||'其他状态'}</span>;
}
function displayPath(path=''){
 if(path.startsWith('\\\\?\\UNC\\'))return '\\\\'+path.slice(8);
 return path.startsWith('\\\\?\\')?path.slice(4):path;
}
function runDate(timestamp:number){return new Date(timestamp*1000).toLocaleDateString('zh-CN',{year:'numeric',month:'2-digit',day:'2-digit'});}
function runTime(timestamp:number){return new Date(timestamp*1000).toLocaleTimeString('zh-CN',{hour12:false,hour:'2-digit',minute:'2-digit',second:'2-digit'});}

export function FolderMonitorPanel({active,call,roots,profiles,onPick,onPreview,onHistory}:{active:boolean;call:Call;roots:Root[];profiles:Profile[];onPick:()=>Promise<void>;onPreview:(p:Preview)=>void;onHistory:()=>void}){
 const [items,setItems]=useState<Monitor[]>([]),[runs,setRuns]=useState<Run[]>([]),[draft,setDraft]=useState<Monitor|null>(null),[excluded,setExcluded]=useState(''),[confirmed,setConfirmed]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState(''),[removing,setRemoving]=useState<Monitor|null>(null);
 const [runFilter,setRunFilter]=useState<RunFilter>('all');
 async function refresh(){try{const [m,r]=await Promise.all([call<Monitor[]>('folder_monitor_list'),call<Run[]>('folder_monitor_runs')]);setItems(m);setRuns(r);}catch(e){setError(String(e));}}
 useEffect(()=>{if(!active)return;void refresh();const timer=setInterval(()=>void refresh(),5000);return()=>clearInterval(timer);},[active]);
 function edit(m?:Monitor){setDraft(m?{...m}:{id:crypto.randomUUID(),rootId:roots[0]?.id||'',profileId:profiles[0]?.id||'default',state:'running',intervalSeconds:60,stableSeconds:30,recursive:true,excluded:[],automatic:false});setExcluded(m?.excluded.join('\n')||'');setConfirmed(false);setError('');}
 async function action(fn:()=>Promise<unknown>){setBusy(true);setError('');try{await fn();await refresh();}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function save(){if(!draft)return;await action(async()=>{await call('folder_monitor_save',{monitor:{...draft,excluded:excluded.split(/\r?\n/).map(x=>x.trim()).filter(Boolean)},confirmed});setDraft(null);});}
 const selectedRoot=roots.find(r=>r.id===draft?.rootId);
 const visibleRuns=runFilter==='all'?runs:runs.filter(r=>runGroup(r.status)===runFilter);
 const countFor=(filter:RunFilter)=>filter==='all'?runs.length:runs.filter(r=>runGroup(r.status)===filter).length;
 return <><section className="workflow-page folder-monitor-page" hidden={!active}>
  <div className="panel-head"><b>文件夹监控</b><div className="workflow-toolbar">
   <button disabled={busy} onClick={()=>void refresh()}><RefreshCw size={14}/>刷新</button>
   <button disabled={busy} onClick={()=>void onPick()}><Folder size={14}/>添加授权目录</button>
   <button className="primary" disabled={busy||!roots.length} onClick={()=>edit()}><Plus size={15}/>新建监控</button>
  </div></div>
  {error&&!draft&&<div className="error" role="alert">{error}</div>}
  <div className="workflow-body monitor-workspace">
   <div className="monitor-intro"><ShieldCheck size={20}/><div><strong>文件稳定后再处理，默认只生成预览</strong><span>自动整理需单独授权；退出 FileFlow 后监控停止。</span></div></div>
   <section className="monitor-directory-section" aria-label="监控目录">
    <div className="monitor-section-heading"><h3>监控目录 <span>{items.length}</span></h3><p>{items.filter(m=>m.state==='running').length} 个监控中<span>·</span>{items.filter(m=>m.state==='paused').length} 个已暂停</p></div>
    <div className="monitor-cards">{items.map(m=>{
     const root=roots.find(r=>r.id===m.rootId),profile=profiles.find(p=>p.id===m.profileId),latest=runs.find(r=>r.monitorId===m.id);
     return <article className={`monitor-card ${m.state}`} key={m.id} aria-label={`监控：${root?.name||'授权目录已移除'}`}>
      <div className="monitor-card-header"><span className="monitor-folder-icon"><Folder size={19}/></span><div className="monitor-card-identity"><b>{root?.name||'授权目录已移除'}</b><p className="monitor-path" title={displayPath(root?.path)}>{displayPath(root?.path)||m.rootId}</p></div><StatusBadge status={m.state}/></div>
      <div className="monitor-plan"><span>规则方案</span><strong title={profile?.name}>{profile?.name||'方案已删除'}</strong><span className={`monitor-mode ${m.automatic?'automatic':'preview'}`}>{m.automatic?<Zap size={12}/>:<Eye size={12}/>}{m.automatic?'已授权自动整理':'仅生成预览'}</span></div>
      <dl className="monitor-config">
       <div><dt>扫描间隔</dt><dd>{m.intervalSeconds}<small> 秒</small></dd></div>
       <div><dt>稳定时间</dt><dd>{m.stableSeconds}<small> 秒</small></dd></div>
       <div><dt>扫描范围</dt><dd>{m.recursive?'含子目录':'仅当前层'}</dd></div>
       <div><dt>排除目录</dt><dd title={m.excluded.join('、')||'未排除任何目录'}>{m.excluded.length}<small> 项</small></dd></div>
      </dl>
      <div className={`monitor-latest-box tone-${tone(latest?.status||'observing')}`}><div className="monitor-latest-label"><Clock3 size={12}/><span>最近记录</span>{latest&&<time dateTime={new Date(latest.createdAt*1000).toISOString()}>{runTime(latest.createdAt)}</time>}</div><p className="monitor-latest" title={latest?.message}>{latest?.message||'等待首次检查，运行结果将显示在这里。'}</p></div>
      <div className="monitor-card-actions">
       <button className="monitor-toggle" disabled={busy} onClick={()=>void action(()=>call('folder_monitor_control',{id:m.id,state:m.state==='running'?'paused':'running'}))}>{m.state==='running'?<Pause size={13}/>:<Play size={13}/>}{m.state==='running'?'暂停':'恢复监控'}</button>
       <button disabled={busy} onClick={()=>edit(m)}><Settings2 size={13}/>设置</button>
       {m.state!=='stopped'&&<button disabled={busy} onClick={()=>void action(()=>call('folder_monitor_control',{id:m.id,state:'stopped'}))}><Square size={12}/>关闭监控</button>}
       <button className="monitor-remove" disabled={busy} onClick={()=>setRemoving(m)}><Trash2 size={13}/>移除</button>
      </div>
     </article>;
    })}</div>
    {!items.length&&<div className="monitor-empty"><Folder size={26}/><b>添加第一个监控目录</b><p>为目录绑定规则方案，先通过预览检查整理结果。</p><button disabled={busy||!roots.length} onClick={()=>edit()}>创建第一个监控</button></div>}
   </section>
   <section className="monitor-records" aria-label="运行记录">
    <div className="monitor-records-header"><div><h3><History size={17}/>运行记录 <span>{runs.length}</span></h3><p>最近200条 · 执行详情及撤销可在历史记录查看</p></div><label className="monitor-record-filter">显示<select aria-label="筛选运行记录" value={runFilter} onChange={e=>setRunFilter(e.target.value as RunFilter)}>{filters.map(f=><option key={f.value} value={f.value}>{f.label}（{countFor(f.value)}）</option>)}</select></label></div>
    <div className="monitor-record-table-wrap"><table className="monitor-record-table"><colgroup><col className="run-time-col"/><col className="run-source-col"/><col className="run-state-col"/><col className="run-count-col"/><col/><col className="run-action-col"/></colgroup><thead><tr><th>检查时间</th><th>目录 / 方案</th><th>状态</th><th>稳定文件</th><th>处理结果</th><th>操作</th></tr></thead><tbody>{visibleRuns.map(r=>{
     const monitor=items.find(m=>m.id===r.monitorId),root=roots.find(root=>root.id===monitor?.rootId);
     return <tr key={r.id} data-run-id={r.id} data-tone={tone(r.status)}>
      <td><time dateTime={new Date(r.createdAt*1000).toISOString()}><strong>{runTime(r.createdAt)}</strong><small>{runDate(r.createdAt)}</small></time></td>
      <td><div className="run-source" title={displayPath(r.rootPath||root?.path)}><Folder size={13}/><strong>{r.rootName||root?.name||'已移除监控'}</strong></div><small className="run-profile" title={r.profileName}>{r.profileName||profiles.find(p=>p.id===monitor?.profileId)?.name||'方案不可用'}</small></td>
      <td><StatusBadge status={r.status}/></td>
      <td><span className={`run-file-count ${r.stableFiles?'has-files':''}`}>{r.stableFiles}<small> 个</small></span></td>
      <td><p className="run-message">{r.message}</p></td>
      <td>{r.batchId?(['preview','review'].includes(r.status)?<button className="run-preview-action" disabled={busy} onClick={()=>void action(async()=>onPreview(await call<Preview>('preview_resume',{id:r.batchId})))}>检查预览<ChevronRight size={12}/></button>:<button disabled={busy} onClick={onHistory}>历史记录<ChevronRight size={12}/></button>):<span className="run-no-action">—</span>}</td>
     </tr>;
    })}</tbody></table></div>
    {!visibleRuns.length&&<div className="monitor-record-empty"><History size={22}/><p>{runs.length?'此分类暂无运行记录':'监控开始检查后，运行记录会显示在这里'}</p>{runFilter!=='all'&&<button onClick={()=>setRunFilter('all')}>查看全部记录</button>}</div>}
   </section>
   <details className="monitor-help"><summary><Info size={14}/>监控说明与注意事项</summary><ul><li>Windows事件监听配合定期扫描补漏，文件连续稳定后才加入处理。</li><li>方案中的旧版监听仅生成待办。相同目录启用独立监控后，建议关闭旧版监听，避免重复提示。</li><li>下载临时文件默认跳过。大小与修改时间稳定不代表下载已完成，建议使用临时扩展名，下载完成后再改为最终名称。</li></ul></details>
  </div>
 </section>
 <Modal open={!!draft} title="设置文件夹监控" busy={busy} onClose={()=>setDraft(null)} actions={<><button disabled={busy} onClick={()=>setDraft(null)}>取消</button><button className="primary" disabled={busy||!draft?.rootId||!draft?.profileId||(draft?.automatic&&!confirmed)} onClick={()=>void save()}>{draft?.automatic?'确认授权并保存':'保存监控'}</button></>}>
 {draft&&<><div className="monitor-form-grid"><label>监控目录<select value={draft.rootId} disabled={busy} onChange={e=>{setDraft({...draft,rootId:e.target.value});setConfirmed(false);}}>{roots.map(r=><option key={r.id} value={r.id}>{r.path}</option>)}</select></label><label>绑定方案<select value={draft.profileId} disabled={busy} onChange={e=>{setDraft({...draft,profileId:e.target.value});setConfirmed(false);}}>{profiles.map(p=><option key={p.id} value={p.id}>{p.name}{p.enabled===false?'（已停用）':''}</option>)}</select></label><label>定期扫描间隔（秒）<input type="number" min="5" max="86400" value={draft.intervalSeconds} onChange={e=>{setDraft({...draft,intervalSeconds:Number(e.target.value)});setConfirmed(false);}}/></label><label>文件稳定时间（秒）<input type="number" min="5" max="86400" value={draft.stableSeconds} onChange={e=>{setDraft({...draft,stableSeconds:Number(e.target.value)});setConfirmed(false);}}/></label></div><p>首次发现、重启、恢复或更改设置后重新观察。大小和修改时间连续不变满稳定时间后才加入处理；事件触发与稳定复查最多每约6秒一次，定期扫描用于补漏。</p><label className="workflow-check"><input type="checkbox" checked={draft.recursive} onChange={e=>{setDraft({...draft,recursive:e.target.checked});setConfirmed(false);}}/>扫描子文件夹</label><label>排除目录（相对监控目录，每行一项，包含其所有子目录）<textarea rows={4} placeholder={'例如：临时下载\n备份\n照片/原始文件'} value={excluded} onChange={e=>{setExcluded(e.target.value);setConfirmed(false);}}/></label><label className="workflow-check"><input type="checkbox" checked={draft.automatic} onChange={e=>{setDraft({...draft,automatic:e.target.checked});setConfirmed(false);}}/>自动整理稳定文件，无需逐次确认</label>{draft.automatic?<div className="monitor-authority"><b>确认自动整理范围</b><p>目录：{selectedRoot?.path}<br/>方案：{profiles.find(p=>p.id===draft.profileId)?.name}</p><p>将按照保存时的规则自动执行移动、复制、重命名或回收暂存。仍检查目录权限、冲突及文件变化；每次操作记入历史，可独立确认撤销。规则或方案改变后，自动授权失效，需重新确认。</p>{selectedRoot?.access!=='readWrite'&&<p className="monitor-error">请先在设置中授予此目录读写权限，再保存自动整理授权。</p>}<label className="workflow-check"><input type="checkbox" checked={confirmed} onChange={e=>setConfirmed(e.target.checked)}/>我明确授权此监控按当前方案自动整理上述范围内的稳定文件。</label></div>:<p>仅生成待确认预览，不修改文件。</p>}{error&&<div role="alert" className="workflow-dialog-error">{error}</div>}</>}
 </Modal><Modal open={!!removing} title="移除监控配置" busy={busy} onClose={()=>setRemoving(null)} actions={<><button disabled={busy} onClick={()=>setRemoving(null)}>取消</button><button disabled={busy} onClick={()=>void action(async()=>{await call('folder_monitor_delete',{id:removing?.id,confirmed:true});setRemoving(null);})}>确认移除</button></>}><p>将停止并移除此监控，保留运行记录和历史，不删除任何文件。</p></Modal></>;
}

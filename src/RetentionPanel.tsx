import {useEffect,useRef,useState} from 'react';
import {Database,RefreshCw,SlidersHorizontal} from 'lucide-react';
import {Modal} from './Modal';
import {useDraftGuard} from './useDraftGuard';
import type {Call} from './domain';
type Policy={automatic:boolean;snapshotKeep:number;snapshotDays:number;previewDays:number;observingLimit:number;observingDays:number;archiveDays:number;warningMb:number};
type Group={kind:string;label:string;records:number;bytes:number;reclaimableRecords:number;reclaimableBytes:number;protectedRecords:number};
type Candidate={kind:string;id:string;revision:number;bytes:number;action:string;reason:string};
type Outcome={id:string;deleted:number;archived:number;estimatedBytes:number;completedAt:number;automatic:boolean;compacted?:boolean;diskFreedBytes?:number};
type Inventory={policy:Policy;groups:Group[];protections:{reason:string;records:number;bytes:number}[];candidates:Candidate[];reclaimableBytes:number;reclaimableRecords:number;archiveRecords:number;protectedBytes:number;logicalBytes:number;reusableBytes:number;databaseBytes:number;walBytes?:number;migrationBackupBytes?:number;migrationBackupCount?:number;warning:boolean;recoveryReview:number;limited:boolean;hasMore?:boolean;checkedAt:number;lastAutoRun?:Outcome|null};
type Plan={ticket:string;expiresAt:number;inventory:Inventory};
function size(n:number|undefined){if(n==null)return '—';if(n<1024)return n+' B';const i=Math.min(4,Math.floor(Math.log(n)/Math.log(1024)));return (n/1024**i).toLocaleString('zh-CN',{maximumFractionDigits:1})+' '+['B','KB','MB','GB','TB'][i];}
export function RetentionPanel({active,call,busy,onWorking,onDraft,onEditorOpen,ordinaryDirty=false}:{ordinaryDirty?:boolean;active:boolean;call:Call;busy:boolean;onWorking:(v:boolean)=>void;onEditorOpen?:(open:boolean)=>void;onDraft?:(dirty:boolean,discard:()=>void,open:()=>void)=>void}){
 const [data,setData]=useState<Inventory|null>(null),[draft,setDraft]=useState<Policy|null>(null),[plan,setPlan]=useState<Plan|null>(null),[working,setWorking]=useState(false),[error,setError]=useState(''),[initialError,setInitialError]=useState(''),[notice,setNotice]=useState(''),[confirm,setConfirm]=useState<'compact'|'backups'|null>(null),[now,setNow]=useState(Date.now()),[compactAfter,setCompactAfter]=useState(true);
 const [policyOpen,setPolicyOpen]=useState(false);
 const editorCallback=useRef(onEditorOpen);editorCallback.current=onEditorOpen;
 useEffect(()=>{editorCallback.current?.(policyOpen);},[policyOpen]);
 const locked=busy||working;
 const dirty=!!draft&&!!data&&JSON.stringify(draft)!==JSON.stringify(data.policy);const dirtyRef=useRef(dirty);dirtyRef.current=dirty;
 const policyGuard=useDraftGuard(dirty,locked);
 function closePolicy(){policyGuard.request(()=>{setDraft(data?.policy||null);setPolicyOpen(false);});}
 const draftCallback=useRef(onDraft);draftCallback.current=onDraft;
 useEffect(()=>{draftCallback.current?.(dirty,()=>{setDraft(data?.policy||null);setPolicyOpen(false);},()=>setPolicyOpen(true));},[dirty,data?.policy]);
 useEffect(()=>{if(!active)return;let live=true;void call<Inventory>('retention_inventory').then(v=>{if(live){setData(v);if(!dirtyRef.current)setDraft(v.policy);setInitialError('');}}).catch(e=>{if(live)setInitialError(String(e));});return()=>{live=false;};},[active]);
 useEffect(()=>{if(!plan)return;const timer=setInterval(()=>setNow(Date.now()),1000);return()=>clearInterval(timer);},[plan?.ticket]);
 useEffect(()=>{if(!active&&plan){void call('retention_discard',{ticket:plan.ticket}).catch(()=>{});setPlan(null);}},[active]);
 async function action(fn:()=>Promise<void>){setWorking(true);onWorking(true);setError('');setNotice('');try{await fn();}catch(e){setError(String(e));}finally{setWorking(false);onWorking(false);}}
 async function refresh(){const v=await call<Inventory>('retention_inventory');setData(v);if(!dirtyRef.current)setDraft(v.policy);setInitialError('');}
 async function prepare(){await action(async()=>{const next=await call<Plan>('retention_prepare');if(plan)void call('retention_discard',{ticket:plan.ticket}).catch(()=>{});setNow(Date.now());setPlan(next);});}
 async function close(){if(plan)void call('retention_discard',{ticket:plan.ticket}).catch(()=>{});setPlan(null);setError('');}
 async function execute(){if(!plan)return;await action(async()=>{const result=await call<{deleted:number;archived:number;estimatedBytes:number;compacted?:boolean;diskFreedBytes?:number}>('retention_execute',{ticket:plan.ticket,confirmed:true,compactAfter});setPlan(null);setNotice(result.compacted?`已清理 ${result.deleted} 条旧缓存记录、归档 ${result.archived} 条历史记录，并已自动收缩数据库空间（实际释放磁盘 ${size(result.diskFreedBytes||0)}）。`:`已清理 ${result.deleted} 条旧缓存记录、归档 ${result.archived} 条历史记录（逻辑释放 ${size(result.estimatedBytes)}）；如需缩减数据库磁盘体积，请点击「优化数据库空间」。`);await refresh();});}
 async function savePolicy(nextPolicy?:Policy){const target=nextPolicy||draft;if(!target)return;await action(async()=>{const p=await call<Policy>('retention_policy',{policy:target,confirmed:true});setDraft(p);setData(current=>current?{...current,policy:p}:current);setPolicyOpen(false);setNotice(p.automatic?'已开启空闲时每日自动清理旧缓存并按需回收磁盘空间（用户文件与恢复凭据始终受保护）。':'已保存保留规则，自动清理已关闭。');await refresh();});}
 async function compact(){await action(async()=>{await call('maintenance_compact',{confirmed:true});setConfirm(null);setNotice('应用数据库空间优化已完成（已压缩旧快照并截断 WAL 日志），用户文件保持原位。');await refresh();});}
 async function cleanBackups(){await action(async()=>{const res=await call<{deleted:number;freedBytes:number}>('maintenance_clean_backups',{confirmed:true});setConfirm(null);setNotice(res.deleted>0?`已清理 ${res.deleted} 个历史版本升级备份，释放 ${size(res.freedBytes)} 磁盘空间。`:'当前没有可清理的历史升级备份。');await refresh();});}
 const fields:[keyof Policy,string,number,number][]=[['snapshotKeep','每范围快照份数',1,20],['snapshotDays','旧快照保留天数',1,365],['previewDays','未执行终态诊断天数',0,90],['observingLimit','每监控普通观察条数',100,10000],['observingDays','普通观察保留天数',7,365],['archiveDays','结束记录归档天数',30,3650],['warningMb','记录占用预警 MB',50,10000]];
 const names=new Map(plan?.inventory.groups.map(g=>[g.kind,g.label])||[]);
 const summary=plan?Array.from(plan.inventory.candidates.reduce((m,r)=>{const key=r.kind+':'+r.action;const v=m.get(key)||{kind:r.kind,action:r.action,count:0,bytes:0};v.count++;v.bytes+=r.bytes;m.set(key,v);return m;},new Map<string,{kind:string;action:string;count:number;bytes:number}>()).values()):[];
 return <section className="settings-section retention-panel" id="setting-recordRetention">
  <div className="settings-card-title"><div><h3><Database size={17}/>应用数据库与缓存清理</h3><p className="settings-scope">仅维护软件内部缓存与旧快照，用户文件与历史撤销凭据始终受保护。</p></div><button disabled={locked} onClick={()=>void action(refresh)}><RefreshCw size={13}/>刷新</button></div>
  <div className="retention-flat-bar">
   <span>主库 <strong>{size(data?.databaseBytes)}</strong></span>
   {(data?.walBytes||0)>=1048576&&<><span className="retention-sep">·</span><span>WAL 日志 <strong>{size(data?.walBytes)}</strong></span></>}
   {(data?.migrationBackupCount||0)>0&&<><span className="retention-sep">·</span><span>历史升级备份 <strong>{size(data?.migrationBackupBytes)}</strong>（{data?.migrationBackupCount} 个）</span></>}
   {(data?.reusableBytes||0)>=1048576&&<><span className="retention-sep">·</span><span>可收缩空闲页 <strong>{size(data?.reusableBytes)}</strong></span></>}
   <span className="retention-sep">·</span>
   <span>可清理缓存 <strong>{size(data?.reclaimableBytes)}</strong>（{data?.reclaimableRecords??'—'} 条）</span>
   <span className="retention-sep">·</span>
   <span>可归档记录 <strong>{data?.archiveRecords??0}</strong> 条</span>
  </div>
  {initialError&&<p className="settings-muted" role="status">统计暂未能读取，可点击刷新重试。</p>}
  {data?.warning&&<p className="settings-maintenance-warning">应用数据总占用已超过预警值，建议清理旧缓存、升级备份或优化数据库空间。</p>}
  <div className="settings-inline-actions">
   <button className="button-accent" disabled={locked||!data} onClick={()=>void prepare()}>清理旧缓存…</button>
   <button disabled={locked||!data} onClick={()=>setConfirm('compact')}>优化数据库空间…</button>
   {(data?.migrationBackupCount||0)>0&&<button disabled={locked} onClick={()=>setConfirm('backups')}>清理升级备份（{size(data?.migrationBackupBytes)}）…</button>}
   <button id="setting-retentionPolicy" disabled={locked||!draft} onClick={()=>setPolicyOpen(true)}><SlidersHorizontal size={13}/>自定义保留规则…</button>
  </div>
  {data&&<label className="workflow-check retention-auto-toggle"><input type="checkbox" disabled={locked} checked={data.policy.automatic} onChange={e=>void savePolicy({...data.policy,automatic:e.target.checked})}/>空闲时每日自动清理旧缓存并按需回收磁盘空间（不影响用户文件与撤销凭据）</label>}
  {data?.lastAutoRun&&<p className="settings-muted">上次自动维护：{new Date(data.lastAutoRun.completedAt*1000).toLocaleString('zh-CN',{hour12:false})} · 清理 {data.lastAutoRun.deleted} 条{data.lastAutoRun.compacted?` · 自动回收磁盘 ${size(data.lastAutoRun.diskFreedBytes||0)}`:''}</p>}
  {notice&&<div className="settings-success" role="status"><span>{notice}</span><span className="settings-success-actions">{(data?.reusableBytes||0)>=1048576&&<button type="button" className="settings-success-link" disabled={locked} onClick={()=>setConfirm('compact')}>立即优化空间</button>}<button type="button" className="settings-banner-close" aria-label="关闭提示" onClick={()=>setNotice('')}>×</button></span></div>}{error&&!plan&&!confirm&&!policyOpen&&<div className="workflow-dialog-error" role="alert">{error}</div>}

  <Modal open={active&&policyOpen} title="自定义保留规则" description="调整旧快照、观察日志与自动归档的保留周期，不按日期删除撤销凭据" layout="workspace" className="retention-policy-dialog" busy={working} onClose={closePolicy} actions={<><span className="settings-dialog-draft">{dirty?'有未保存修改':'当前规则已保存'}</span><button disabled={working} onClick={closePolicy}>取消</button><button className="primary" disabled={locked||!dirty||!draft} onClick={()=>void savePolicy()}>保存保留规则</button></>}>
   {ordinaryDirty&&<p className="draft-scope-note">常规偏好另有待保存输入；此处仅保存保留规则。</p>}{!draft&&<p role="status">正在载入保留规则…</p>}{draft&&<><div className="retention-policy-grid">{fields.map(([key,label,min,max])=><label key={key}>{label}<input type="number" aria-label={label} min={min} max={max} disabled={locked} value={Number(draft[key])} onChange={e=>setDraft({...draft,[key]:Number(e.target.value)})}/></label>)}</div><label className="workflow-check"><input type="checkbox" checked={draft.automatic} disabled={locked} onChange={e=>setDraft({...draft,automatic:e.target.checked})}/>空闲时每日自动清理旧缓存</label><p className="settings-muted">最新完整快照、已固定快照、未处理任务及历史撤销凭据始终受保护，不受天数限制。</p></>}{error&&!confirm&&<div className="workflow-dialog-error" role="alert">{error}</div>}
  </Modal>{policyGuard.prompt}

  <Modal open={active&&!!plan} title="确认清理旧缓存" description="仅清理应用内部缓存与归档旧记录，不触碰任何用户文件" layout="workspace" busy={working} onClose={()=>void close()} actions={<><button disabled={working} onClick={()=>void close()}>取消</button><button disabled={working} onClick={()=>void prepare()}>重新检查</button><button className="primary" disabled={locked||!plan?.inventory.candidates.length||now/1000>(plan?.expiresAt||0)} onClick={()=>void execute()}>确认清理</button></>}>
   {plan&&<><div className="dialog-note">预计回收 {plan.inventory.reclaimableRecords} 条缓存记录、归档 {plan.inventory.archiveRecords} 条已结束记录（逻辑估算约 {size(plan.inventory.reclaimableBytes)}）。</div>{summary.length>0?<table className="retention-table"><thead><tr><th>类别</th><th>处理</th><th>数量</th><th>估算</th></tr></thead><tbody>{summary.map(r=><tr key={r.kind+r.action}><td>{names.get(r.kind)||r.kind}</td><td>{r.action==='archive'?'仅归档':'回收记录'}</td><td>{r.count}</td><td>{r.action==='archive'?'保留恢复凭据':size(r.bytes)}</td></tr>)}</tbody></table>:<div className="settings-empty-note">当前没有可清理的过期缓存记录。</div>}{summary.length>0&&<label className="workflow-check"><input type="checkbox" checked={compactAfter} disabled={locked} onChange={e=>setCompactAfter(e.target.checked)}/>清理完成后自动压缩并回收数据库空闲空间（空闲且磁盘余量充足时执行）</label>}{now/1000>plan.expiresAt&&<p className="workflow-dialog-error">本次检查已过期，请点击「重新检查」。</p>}{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</>}
  </Modal>

  <Modal open={active&&confirm==='compact'} title="优化数据库空间" description="升级旧快照压缩格式、整理空闲页并截断 WAL 日志，用户文件保持原位" tone="warning" busy={working} onClose={()=>setConfirm(null)} actions={<><button disabled={working} onClick={()=>setConfirm(null)}>取消</button><button className="primary" disabled={locked} onClick={()=>void compact()}>确认优化</button></>}><p>当前主库约 {size(data?.databaseBytes)}{(data?.walBytes||0)>=1048576?`，WAL 日志约 ${size(data?.walBytes)}`:''}。优化会将旧扫描和查重快照升级为更紧凑的二进制压缩格式、回收空闲页并截断 WAL 日志，若有正在运行的任务将自动跳过。</p>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</Modal>
  <Modal open={active&&confirm==='backups'} title="清理历史升级备份" description="仅删除旧版本升级前遗留的 fileflow-before-v*.db 文件" tone="warning" busy={working} onClose={()=>setConfirm(null)} actions={<><button disabled={working} onClick={()=>setConfirm(null)}>取消</button><button className="primary" disabled={locked} onClick={()=>void cleanBackups()}>确认清理</button></>}><p>检测到 {data?.migrationBackupCount||0} 个历史版本升级前的数据库快照（共占用 {size(data?.migrationBackupBytes)}）。清理后不影响当前数据库、授权目录、规则方案或任何用户文件。</p>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</Modal>
 </section>;
}

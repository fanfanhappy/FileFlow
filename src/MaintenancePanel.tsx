import {Select} from './Select';
import {useEffect,useRef,useState} from 'react';
import {Archive,FolderOpen,Download,Upload,HardDrive} from 'lucide-react';
import {RetentionPanel} from './RetentionPanel';
import {Modal} from './Modal';
import {displayPath,formatRootLabel,humanizeReason} from './Presentation';
import type {Call,Root} from './domain';
import type {SettingsValues} from './settings';
type Backup={id:string;createdAt:number;bytes:number;profiles:number;rules:number;validated?:boolean};
type Overview={databaseBytes:number;databaseWalBytes:number;schemaVersion:number;historyBatches:number;pendingPreviews:number;scanSnapshots:number;profiles:number;rules:number;profileBackups:number;monitors:number;backups:Backup[];backupIssues:number;backupListLimited:boolean;backupTotal?:number};
type Area={kind:string;state:string;bytes:number|null;files:number|null;message:string};
type RestorePreview={ticket:string;createdAt:number;version:string;profileNames:string[];ruleCount:number};
function bytes(n:number|null|undefined){if(n==null)return '未统计';if(!n)return '0 B';const i=Math.min(4,Math.floor(Math.log(n)/Math.log(1024)));return `${(n/1024**i).toLocaleString('zh-CN',{maximumFractionDigits:1})} ${['B','KB','MB','GB','TB'][i]}`;}
export function MaintenancePanel({active,roots,call,busy,onLoadDefaults,onRestored,onManageProfiles,onDirectories,onWorking,onDraft,onEditorOpen,ordinaryDirty=false}:{ordinaryDirty?:boolean;active:boolean;roots:Root[];call:Call;busy:boolean;onLoadDefaults:(values:SettingsValues)=>void;onRestored:()=>Promise<void>;onManageProfiles:()=>void;onDirectories:()=>void;onWorking:(value:boolean)=>void;onEditorOpen?:(open:boolean)=>void;onDraft?:(dirty:boolean,discard:()=>void,open:()=>void)=>void}){
 const [overview,setOverview]=useState<Overview|null>(null),[loading,setLoading]=useState(false),[working,setWorking]=useState(false),[error,setError]=useState(''),[notice,setNotice]=useState(''),[rootId,setRootId]=useState(''),[areas,setAreas]=useState<Area[]|null>(null),[areaLoading,setAreaLoading]=useState(false),[areaError,setAreaError]=useState(''),[rootHealth,setRootHealth]=useState<Record<string,{state:string;message?:string}>>({});
 const userPickedRoot=useRef(false);
 const [restore,setRestore]=useState<RestorePreview|null>(null),[checked,setChecked]=useState(false),[loadDefaults,setLoadDefaults]=useState(false);const areaGeneration=useRef(0);
 const [trashTarget,setTrashTarget]=useState<{kind:string;name:string;files:number;bytes:number|null}|null>(null),[trashChecked,setTrashChecked]=useState(false);
 const [backupPage,setBackupPage]=useState<{items:Backup[];total:number;offset:number;limited:boolean}|null>(null),[backupLoading,setBackupLoading]=useState(false);const backupGeneration=useRef(0);
 async function loadBackups(offset:number){const g=++backupGeneration.current;setBackupLoading(true);setError('');try{const next=await call<NonNullable<typeof backupPage>>('maintenance_backups',{offset});if(g===backupGeneration.current)setBackupPage(next);}catch(e){if(g===backupGeneration.current)setError(String(e));}finally{if(g===backupGeneration.current)setBackupLoading(false);}}
 const locked=busy||working;
 useEffect(()=>{if(!roots.some(r=>r.id===rootId)){userPickedRoot.current=false;const firstAvailable=roots.find(r=>rootHealth[r.id]?.state==='available');setRootId(firstAvailable?.id||roots[0]?.id||'');}},[roots,rootId,rootHealth]);
 useEffect(()=>{if(!active||!roots.length)return;let live=true,idx=0;const list=[...roots];async function worker(){while(live&&idx<list.length){const r=list[idx++];try{const h=await call<{state:string;message?:string}>('authorization_probe',{id:r.id,refresh:false});if(live)setRootHealth(cur=>({...cur,[r.id]:h}));}catch{if(live)setRootHealth(cur=>({...cur,[r.id]:{state:'unavailable',message:'目录暂不可访问'}}));}}}void Promise.all(Array.from({length:Math.min(4,list.length)},worker));return()=>{live=false;};},[active,roots,call]);
 useEffect(()=>{if(userPickedRoot.current||!rootId)return;const h=rootHealth[rootId];if(h&&h.state!=='available'){const valid=roots.find(r=>rootHealth[r.id]?.state==='available');if(valid)setRootId(valid.id);}},[rootHealth,rootId,roots]);
 useEffect(()=>{areaGeneration.current++;setAreas(null);setAreaLoading(false);setAreaError('');},[rootId]);
 useEffect(()=>{if(!active)return;let live=true;setLoading(true);void call<Overview>('maintenance_overview').then(o=>{if(live)setOverview(o);}).catch(e=>{if(live)setError(String(e));}).finally(()=>{if(live)setLoading(false);});return()=>{live=false;};},[active]);
 useEffect(()=>{if(!active&&restore){void call('maintenance_discard_restore',{ticket:restore.ticket}).catch(()=>{});setRestore(null);}},[active]);
 async function reload(){setOverview(await call<Overview>('maintenance_overview'));setBackupPage(null);backupGeneration.current++;}
 async function action(fn:()=>Promise<void>){setWorking(true);onWorking(true);setError('');setNotice('');try{await fn();}catch(e){setError(String(e));}finally{setWorking(false);onWorking(false);}}
 async function prepare(id?:string){await action(async()=>{const p=await call<RestorePreview|null>('maintenance_prepare_restore',{id:id||null});if(p){setChecked(false);setLoadDefaults(false);setRestore(p);}});}
 async function closeRestore(){if(restore)await call('maintenance_discard_restore',{ticket:restore.ticket}).catch(()=>{});setRestore(null);}
 async function restoreNow(){if(!restore||!checked)return;await action(async()=>{const result=await call<{profileIds:string[];suggestedSettings:SettingsValues}>('maintenance_restore',{ticket:restore.ticket,confirmed:true});if(loadDefaults)onLoadDefaults(result.suggestedSettings);setRestore(null);await onRestored().catch(e=>setError(`方案已恢复，但列表刷新失败：${String(e)}`));setNotice(`已恢复 ${result.profileIds.length} 个停用的新方案；请在方案管理中检查并重新绑定目录。${loadDefaults?'全局默认值已自动恢复。':''}`);await reload().catch(e=>setError(`恢复已完成，但概览刷新失败：${String(e)}`));});}
 async function measure(){if(!rootId)return;const g=++areaGeneration.current;setAreaLoading(true);setAreaError('');setError('');try{const result=await call<Area[]>('maintenance_areas',{rootId});if(g===areaGeneration.current)setAreas(result);}catch(e){if(g===areaGeneration.current){const h=humanizeReason(String(e));setAreaError(h.summary);setAreas(null);}}finally{if(g===areaGeneration.current)setAreaLoading(false);}}
 const areaNames:Record<string,string>={overwrite:'覆盖备份',recycle:'回收暂存',duplicates:'重复隔离'};
 const totalBackups=backupPage?.total??overview?.backupTotal??overview?.backups.length??0;
 return <div className="maintenance-panel" hidden={!active}>
  {error&&<div className="workflow-dialog-error" role="alert">{error}</div>}{notice&&<div className="settings-success" role="status"><span>{notice}</span><button type="button" className="settings-banner-close" aria-label="关闭提示" onClick={()=>setNotice('')}>×</button></div>}
  <section className="settings-section" id="setting-configurationBackups">
   <div className="settings-card-title"><div><h3><Archive size={17}/>配置备份与恢复</h3><p className="settings-scope">备份方案与设置；恢复生成停用副本，不覆盖现有配置。</p></div><span className="settings-backup-latest">{loading?'正在读取…':overview?.backups[0]?`最近备份 ${new Date(overview.backups[0].createdAt*1000).toLocaleString('zh-CN',{hour12:false})}`:'尚无本地备份'}</span></div>
   <div className="settings-inline-actions">
    <button className="button-accent" disabled={locked} onClick={()=>void action(async()=>{await call('maintenance_backup');setNotice('已创建本地配置备份，建议另行导出一份保存。');await reload();})}>立即备份配置</button>
    <button disabled={locked} onClick={()=>void prepare()}><Upload size={13}/>恢复配置…</button>
    <details className="panel-more-menu maintenance-backup-more"><summary>更多备份操作</summary><div className="panel-more-popover" onClick={e=>{if(e.target instanceof Element&&e.target.closest('button'))e.currentTarget.closest('details')?.removeAttribute('open');}}>
    <button disabled={locked} onClick={()=>void action(async()=>{if(await call<boolean>('maintenance_export',{diagnostic:false}))setNotice('已导出独立配置备份文件。');})}><Download size={13}/>导出备份文件</button>
    <button disabled={locked} onClick={()=>void action(async()=>{await call('maintenance_open',{location:'configBackups',rootId:null});})}><FolderOpen size={13}/>打开备份目录</button>
    <button disabled={locked} onClick={onManageProfiles}>单方案备份</button></div></details>
   </div>
   {!!overview?.backupIssues&&<p className="settings-maintenance-warning">有 {overview.backupIssues} 份备份未通过校验，原文件已保留。</p>}
   <details className="settings-more backup-history"><summary>查看本地备份历史（{totalBackups}）</summary>
    <div className="configuration-backup-list">{(backupPage?.items||overview?.backups)?.map(b=><article key={b.id}><div><strong>{new Date(b.createdAt*1000).toLocaleString('zh-CN',{hour12:false})}</strong><small>{b.validated?`${b.profiles} 个方案 · ${b.rules} 条规则 · `:'待校验 · '}{bytes(b.bytes)}</small></div><button disabled={locked} onClick={()=>void prepare(b.id)}>检查并恢复</button></article>)}</div>
    {totalBackups>20&&<div className="workflow-pager"><span>配置备份 {totalBackups} 份 · 第 {Math.floor((backupPage?.offset||0)/20)+1} 页</span><button disabled={locked||backupLoading||!backupPage?.offset} onClick={()=>void loadBackups((backupPage?.offset||0)-20)}>上一页备份</button><button disabled={locked||backupLoading||(backupPage?.offset||0)+20>=totalBackups} onClick={()=>void loadBackups((backupPage?.offset||0)+20)}>下一页备份</button></div>}
    {overview&&!totalBackups&&<div className="settings-empty-note">尚无本地配置备份，点击上方「立即备份配置」即可创建。</div>}
   </details>
  </section>

  <section className="settings-section" id="setting-storageAreas">
   <div className="settings-card-title"><div><h3><HardDrive size={17}/>文件暂存与隔离空间</h3><p className="settings-scope">统计保护区占用，确认后可移入 Windows 系统回收站释放空间。</p></div></div>
   <div className="settings-inline-actions"><Select aria-label="维护统计授权目录" value={rootId} disabled={locked||areaLoading} onChange={e=>{userPickedRoot.current=true;setRootId(e.target.value);}}>{roots.map(r=>{const h=rootHealth[r.id];const bad=h&&h.state!=='available';return <option key={r.id} value={r.id} title={displayPath(r.path)}>{formatRootLabel(r,roots)}{bad?'（目录已失效）':''}</option>;})}</Select><button className="button-accent" disabled={locked||areaLoading||!rootId} onClick={()=>void measure()}>{areaLoading?'统计中…':'统计此目录空间'}</button>{!roots.length&&<button onClick={onDirectories}>添加授权目录</button>}</div>
   {rootId&&rootHealth[rootId]&&rootHealth[rootId].state!=='available'&&!areaError&&<div className="settings-maintenance-warning" role="note"><span>当前所选目录暂不可访问（可能已移动或删除），建议改选其他目录或在「目录与权限」中重新定位。</span><button type="button" className="lh-inline-link-btn" onClick={onDirectories}>前往目录与权限…</button></div>}
   {areaError&&<div className="workflow-dialog-error" role="alert"><span>统计失败：{areaError}。可改选其他目录或在「目录与权限」中重新定位。</span><button type="button" className="lh-inline-link-btn" style={{marginLeft:8}} onClick={onDirectories}>前往目录与权限…</button></div>}
   <div className="maintenance-area-grid">{Object.entries(areaNames).map(([kind,name])=>{const area=areas?.find(a=>a.kind===kind);const hasFiles=!!area&&['ready','partial'].includes(area.state)&&(area.files||0)>0;const activeRoot=roots.find(r=>r.id===rootId);return <article key={kind}><h4>{name}</h4><strong>{bytes(area?.bytes)}</strong><span>{area?.files!=null?`${area.files} 个文件`:'未统计'}</span>{area?.message&&<p>{area.message}</p>}<div style={{display:'flex',gap:8,flexWrap:'wrap'}}><button disabled={locked||!rootId||!area||!['ready','partial'].includes(area.state)} onClick={()=>void action(async()=>{await call('maintenance_open',{location:kind,rootId});})}>打开所在目录</button>{hasFiles&&<button disabled={locked||activeRoot?.access!=='readWrite'} title={activeRoot?.access!=='readWrite'?'需先授予当前目录读写权限后才能清理暂存区':'将暂存区文件移入 Windows 系统回收站'} onClick={()=>{setTrashChecked(false);setTrashTarget({kind,name,files:area!.files||0,bytes:area!.bytes});}}>移入系统回收站…</button>}</div></article>;})}</div>
  </section>

  <RetentionPanel ordinaryDirty={ordinaryDirty} onEditorOpen={onEditorOpen} onDraft={onDraft} active={active} call={call} busy={locked} onWorking={onWorking}/>

  <Modal open={!!trashTarget} title={`清理「${trashTarget?.name||''}」至系统回收站`} tone="warning" busy={working} onClose={()=>setTrashTarget(null)} actions={<><button disabled={working} onClick={()=>setTrashTarget(null)}>取消</button><button className="rule-danger-button" disabled={working||!trashChecked||busy} onClick={()=>void action(async()=>{if(!trashTarget||!rootId)return;const res=await call<{movedEntries:number}>('maintenance_trash_area',{rootId,kind:trashTarget.kind,confirmed:true});setTrashTarget(null);setNotice(`已将「${trashTarget.name}」中的 ${res.movedEntries} 项移入 Windows 系统回收站。`);await measure();})}>确认移入系统回收站</button></>}>
   {trashTarget&&<><p className="dialog-note">将把该目录保护区内的 <strong>{trashTarget.files} 个文件（{bytes(trashTarget.bytes)}）</strong> 移入 Windows 系统回收站，而非直接永久粉碎；移入后无法再通过 FileFlow 历史一键撤销，但仍可在系统回收站中还原。</p><label className="workflow-check"><input type="checkbox" checked={trashChecked} disabled={working} onChange={e=>setTrashChecked(e.target.checked)}/>我确认已核对这些暂存文件，并将其移入 Windows 系统回收站。</label>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</>}
  </Modal>

  <Modal open={!!restore} title="确认恢复配置副本" layout="workspace" tone="warning" className="configuration-restore-dialog" busy={working} onClose={()=>void closeRestore()} actions={<><button disabled={working} onClick={()=>void closeRestore()}>取消</button><button className="primary" disabled={working||!checked||busy} onClick={()=>void restoreNow()}>确认恢复为新方案</button></>}>
   {restore&&<><p className="dialog-note">版本 {restore.version} · {new Date(restore.createdAt*1000).toLocaleString('zh-CN',{hour12:false})} · {restore.profileNames.length} 个方案、{restore.ruleCount} 条规则（恢复后默认停用，不覆盖现有配置）。</p><ul className="configuration-restore-names">{restore.profileNames.map((name,i)=><li key={i}>{name}</li>)}</ul><label className="workflow-check"><input type="checkbox" checked={loadDefaults} disabled={working} onChange={e=>setLoadDefaults(e.target.checked)}/>同时恢复备份中的全局默认值。</label><label className="workflow-check"><input type="checkbox" checked={checked} disabled={working} onChange={e=>setChecked(e.target.checked)}/>我确认恢复为停用的新方案，之后检查规则并重新绑定目录。</label>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</>}
  </Modal>
 </div>;
}

import {useEditSession} from './EditSessions';
import {useDraftGuard} from './useDraftGuard';
import {useEffect,useState,useId} from 'react';
import {Modal} from './Modal';
import {displayPath} from './Presentation';
import {profileNameBytes,profileNameError,PROFILE_NAME_BYTES} from './validation';
import type {Call,Profile,Root} from './domain';
type Backup={id:string;name:string;createdAt:number};type Template={id:string;name:string;description:string};
function compactTailPath(raw:string,name?:string){
 const clean=displayPath(raw).trim();
 if(!clean)return '';
 const normName=(name||'').trim().replace(/[\\/]+$/,'');
 if(normName&&clean.replace(/[\\/]+$/,'').toLowerCase()===normName.toLowerCase())return '';
 if(clean.length<=44)return clean;
 const parts=clean.split(/[\\/]+/).filter(Boolean);
 if(parts.length<=3)return clean;
 return `${parts[0]}\\…\\${parts.slice(-2).join('\\')}`;
}
export function ProfilesManager({open,initialTab='settings',onClose,profiles,roots,currentId,activeRootId='',activeFolderName='',onImportTemplateIntoFolder,call,onRefresh,onSelect,page='rules'}:{page?:string;open:boolean;initialTab?:'settings'|'templates'|'backups';onClose:()=>void;profiles:Profile[];roots:Root[];currentId:string;activeRootId?:string;activeFolderName?:string;onImportTemplateIntoFolder?:(templateId:string)=>Promise<void>;call:Call;onRefresh:()=>Promise<void>;onSelect:(id:string)=>void}){
 const initial=():Profile=>({id:'default',name:'默认方案',enabled:true,rootIds:[],monitorEnabled:false,intervalSeconds:60});
 const [draft,setDraft]=useState<Profile>(initial),[error,setError]=useState(''),[busy,setBusy]=useState(false),[tab,setTab]=useState('settings'),[backups,setBackups]=useState<Backup[]>([]),[templates,setTemplates]=useState<Template[]>([]),[confirmDelete,setConfirmDelete]=useState(false),[notice,setNotice]=useState('');
 useEffect(()=>{if(open){const value=profiles.find(p=>p.id===currentId)||initial();setDraft(value);setBaseline(JSON.stringify(value));setError('');setNotice('');setConfirmDelete(false);setTab(initialTab);if(initialTab==='templates')void call<Template[]>('profile_templates').then(setTemplates).catch(e=>setError(String(e)));if(initialTab==='backups')void loadBackups(0);}},[open,currentId,initialTab]);
 const [baseline,setBaseline]=useState('');
 const guard=useDraftGuard(!!baseline&&JSON.stringify(draft)!==baseline,busy);
 function load(value:Profile){setDraft(value);setBaseline(JSON.stringify(value));setTab('settings');setError('');setConfirmDelete(false);}
 const [backupOffset,setBackupOffset]=useState(0),[backupTotal,setBackupTotal]=useState(0);
 async function loadBackups(offset:number){setBusy(true);setError('');try{const page=await call<{items:Backup[];total:number;offset:number}>('profile_backups_page',{offset});setBackups(page.items);setBackupOffset(page.offset);setBackupTotal(page.total);}catch(e){setError(String(e));}finally{setBusy(false);}}
 const sessionId=useId();useEditSession({id:'profile:'+sessionId,label:'方案：'+draft.name,page,dirty:open&&!!baseline&&JSON.stringify(draft)!==baseline,busy:open&&busy,show:()=>{},discard:()=>{if(baseline){try{setDraft(JSON.parse(baseline));}catch{}}onClose();}});
 const saved=profiles.some(p=>p.id===draft.id);
 const dedicated=profiles.find(p=>p.rootIds.length===1&&p.rootIds[0]===activeRootId);
 const unusable=!!activeRootId&&((draft.rootIds.length>0&&!draft.rootIds.includes(activeRootId))||(!!dedicated&&dedicated.id!==draft.id));
 async function finish(_id:string){await onRefresh();onClose();}
 async function save(){const error=profileNameError(draft.name);if(error){setError(error);return;}setBusy(true);setError('');try{await call('profile_save',{profile:draft});await finish(draft.id);}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function remove(){setBusy(true);setError('');try{await call('profile_delete',{id:draft.id,confirmed:true});setConfirmDelete(false);await onRefresh();if(draft.id===currentId)onSelect('default');onClose();}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function duplicate(){setBusy(true);setError('');try{await finish(await call<string>('profile_duplicate',{id:draft.id}));}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function backup(){setBusy(true);setError('');try{await call('profile_backup',{id:draft.id});setNotice('已备份当前已保存的方案及规则');}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function show(next:string){setTab(next);setError('');setNotice('');try{if(next==='backups')await loadBackups(0);if(next==='templates')setTemplates(await call<Template[]>('profile_templates'));}catch(e){setError(String(e));}}
 async function create(command:string,id:string,activate=false){
  setBusy(true);setError('');
  try{
   const newId=await call<string>(command,{id});
   if(activate){
    const latest=await call<Profile[]>('profiles_list');
    const created=latest.find(p=>p.id===newId);
    if(created){await call('profile_save',{profile:{...created,enabled:true}});}
    await onRefresh();
    onSelect(newId);
    onClose();
    return;
   }
   await finish(newId);
  }catch(e){setError(String(e));}finally{setBusy(false);}
 }
 async function transfer(importing:boolean){setBusy(true);setError('');try{if(importing){const id=await call<string|null>('rules_import');if(id)await finish(id);}else{const done=await call<boolean>('rules_export',{profileId:draft.id});if(done)setNotice('方案及规则已导出，可分享或保存在其他位置');}}catch(e){setError(String(e));}finally{setBusy(false);}}
 return <><Modal open={open} title="管理规则方案" layout="workspace" className="lh-profile-dialog" busy={busy} onClose={()=>guard.request(onClose)} actions={<>{tab==='settings'&&<><button className="lh-re-danger-btn" disabled={busy||!saved||draft.id==='default'} onClick={()=>setConfirmDelete(true)}>删除方案</button><span className="lh-modal-spacer"/><button disabled={busy||!saved||draft.enabled===false||unusable||JSON.stringify(draft)!==baseline} title={unusable?'当前目录已有独立方案或此方案不适用于当前目录，请使用复制规则。':undefined} onClick={()=>{onSelect(draft.id);onClose();}}>使用此方案</button><button className="primary" disabled={busy||tab!=='settings'} onClick={()=>void save()}>保存方案</button></>}{tab!=='settings'&&<><button disabled={busy} onClick={()=>void show('settings')}>返回方案设置</button><button disabled={busy} onClick={()=>guard.request(onClose)}>关闭</button></>}</>}>
 <div className="profile-workspace lh-profile-workspace">
  <aside className="profile-manager-aside lh-profile-aside" aria-label="规则方案列表">
   <div className="profile-list-head"><span>全部方案</span><b>{profiles.length}</b></div>
   <div className="profile-manager-list">{profiles.map(p=>{const off=p.enabled===false,isCurrent=p.id===currentId;return <button key={p.id} className={`${draft.id===p.id?'active':''}${off?' is-disabled':''}`} disabled={busy} onClick={()=>guard.request(()=>load(p))}><span className="profile-item-top"><i className={`profile-item-dot ${off?'is-off':'is-on'}`} aria-hidden="true"/><span className="profile-item-name" title={p.name}>{p.name}</span>{isCurrent&&<em className="profile-current-tag">当前</em>}</span>{(off||p.monitorEnabled)&&<small>{off?'已停用':'已启用'}{p.monitorEnabled?' · 监听':''}</small>}</button>;})}</div>
   <button className="profile-add-btn" disabled={busy} onClick={()=>guard.request(()=>load({...initial(),id:crypto.randomUUID(),name:'新方案'}))}>＋ 新建方案</button>
  </aside>
  <div className="profile-manager-content lh-profile-main">
   <div className="profile-content-head lh-profile-tabs-bar">
    <div className="profile-manager-tabs">{[['settings','方案设置'],['templates','常用模板'],['backups','备份恢复']].map(([id,label])=><button key={id} disabled={busy} aria-pressed={tab===id} onClick={()=>void show(id)}>{label}</button>)}</div>
    {JSON.stringify(draft)!==baseline&&<span className="lh-re-state is-dirty">未保存</span>}
   </div>
   <div className="lh-profile-scroll"><p className="profile-scope-hint">{tab==='settings'?`正在编辑方案：${draft.name||'未命名方案'}`:tab==='templates'?activeFolderName?`全局模板 · 将导入到「${activeFolderName}」`:'全局模板 · 创建新的规则方案':'全部方案的本地备份 · 恢复为独立停用副本，不覆盖左侧方案'}</p>
 {tab==='settings'&&<><section className="dialog-section lh-profile-sec"><div className="lh-profile-sec-head"><h3>名称与状态</h3><div className="lh-profile-tools"><button disabled={busy||!saved} onClick={()=>guard.request(()=>void duplicate())}>复制方案</button><button disabled={busy||!saved} onClick={()=>void backup()}>备份已保存版本</button><button disabled={busy||!saved} onClick={()=>void transfer(false)}>导出方案</button><button disabled={busy} onClick={()=>guard.request(()=>void transfer(true))}>导入共享方案</button></div></div><label className="lh-re-field"><span>方案名称</span><input aria-label="方案名称" value={draft.name} disabled={busy} aria-invalid={profileNameBytes(draft.name)>PROFILE_NAME_BYTES} aria-describedby="profile-name-help" onChange={e=>{setDraft({...draft,name:e.target.value});setError('');}}/>{profileNameBytes(draft.name)>110&&<small id="profile-name-help">{profileNameBytes(draft.name)} / {PROFILE_NAME_BYTES} 字节</small>}</label><label className="workflow-check lh-profile-check"><input type="checkbox" aria-label="启用此方案" checked={draft.enabled!==false} disabled={busy} onChange={e=>setDraft({...draft,enabled:e.target.checked})}/><span>启用此方案<small>停用后暂停计划与监控，历史记录保留</small></span></label></section><section className="dialog-section lh-profile-sec"><div className="lh-profile-sec-head"><h3>绑定文件夹{draft.rootIds.length>0?<small className="lh-profile-sec-count">已绑定 {draft.rootIds.length} 个</small>:<small className="lh-profile-sec-count">未绑定特定文件夹（通用）</small>}</h3>{draft.rootIds.length>0&&<button type="button" className="lh-inline-link-btn" disabled={busy} onClick={()=>setDraft({...draft,rootIds:[]})}>解除绑定</button>}</div><p className="lh-profile-hint">每个文件夹通常各自独立维护规则；此处仅用于高级多目录复用或解绑。</p><div className="workflow-roots lh-profile-roots">{roots.map(root=>{const full=displayPath(root.path),label=root.name||full,sub=compactTailPath(root.path,label);return <label key={root.id} className="workflow-check lh-profile-root-item" title={full}><input type="checkbox" aria-label={full} checked={draft.rootIds.includes(root.id)} disabled={busy} onChange={e=>setDraft({...draft,rootIds:e.target.checked?[...draft.rootIds,root.id]:draft.rootIds.filter(id=>id!==root.id)})}/><strong className="lh-profile-root-name">{label}</strong>{sub&&<small className="lh-profile-root-path">{sub}</small>}</label>;})}{draft.rootIds.filter(id=>!roots.some(root=>root.id===id)).map(id=><label key={id} className="workflow-check lh-profile-root-item"><input type="checkbox" checked={true} disabled={busy} onChange={()=>setDraft({...draft,rootIds:draft.rootIds.filter(value=>value!==id)})}/><strong className="lh-profile-root-name">已移除的目录（{id.slice(0,8)}）</strong><small className="lh-profile-root-path">请取消绑定</small></label>)}{!roots.length&&<small className="lh-profile-hint">请先在左侧添加授权目录</small>}</div></section>{draft.monitorEnabled&&<details className="dialog-section legacy-monitor-details lh-profile-legacy" open><summary><span>旧版方案内目录监听（已由左侧「文件夹监控」取代）</span><small>建议取消勾选以停用旧监听</small></summary><div className="lh-profile-legacy-body"><label className="workflow-check"><input type="checkbox" checked={draft.monitorEnabled} disabled={busy} onChange={e=>setDraft({...draft,monitorEnabled:e.target.checked})}/>监听目录变化，仅生成待确认任务</label><label className="lh-re-field is-narrow"><span>检查间隔（秒，最小30）</span><input type="number" min="30" max="86400" value={draft.intervalSeconds} disabled={busy} onChange={e=>setDraft({...draft,intervalSeconds:Number(e.target.value)})}/></label></div></details>}</>}
 {tab==='templates'&&<div className="lh-profile-list-pane"><p className="lh-profile-hint">{activeFolderName&&onImportTemplateIntoFolder?`点击「导入到当前目录」直接复制模板规则到「${activeFolderName}」，不影响其他文件夹，默认先预览后执行。`:'一键创建常用规则方案，默认仍先预览后执行。'}</p>{templates.map(t=><div className="profile-template lh-profile-row-card" key={t.id}><div className="lh-profile-row-info"><b>{t.name}</b><p>{t.description}</p></div><div className="profile-template-actions">{activeFolderName&&onImportTemplateIntoFolder?<button className="primary" disabled={busy} onClick={()=>guard.request(async()=>{setBusy(true);setError('');try{await onImportTemplateIntoFolder(t.id);onClose();}catch(e){setError(String(e));}finally{setBusy(false);}})}>导入到当前目录</button>:<button className="primary" disabled={busy} onClick={()=>guard.request(()=>void create('profile_from_template',t.id,true))}>创建并启用</button>}<button disabled={busy} onClick={()=>guard.request(()=>void create('profile_from_template',t.id,false))}>创建模板副本</button></div></div>)}</div>}
 {tab==='backups'&&<div className="lh-profile-list-pane"><p className="lh-profile-hint">恢复将生成独立停用方案，不覆盖现有配置。</p>{backups.map(b=><div className="profile-template lh-profile-row-card" key={b.id}><div className="lh-profile-row-info"><b>{b.name}</b><p>{new Date(b.createdAt*1000).toLocaleString('zh-CN',{hour12:false})}</p></div><button disabled={busy} onClick={()=>guard.request(()=>void create('profile_restore',b.id))}>恢复为新方案</button></div>)}{!backups.length&&<p className="lh-profile-hint">暂无本地方案备份。</p>}<div className="workflow-pager"><span>共 {backupTotal} 份</span><button disabled={busy||backupOffset===0} onClick={()=>void loadBackups(backupOffset-50)}>上一页备份</button><button disabled={busy||backupOffset+backups.length>=backupTotal} onClick={()=>void loadBackups(backupOffset+50)}>下一页备份</button></div></div>}
 {confirmDelete&&<div className="workflow-dialog-error"><b>确认删除「{draft.name}」及其全部规则？</b><p>删除前自动备份，未执行预览会作废；历史保留，不操作任何文件。</p><button disabled={busy} onClick={()=>setConfirmDelete(false)}>取消删除</button> <button disabled={busy} onClick={()=>void remove()}>确认删除方案</button></div>}{notice&&<p className="lh-profile-notice" role="status">{notice}</p>}{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}
   </div>
  </div></div>
 </Modal>{guard.prompt}</>;
}

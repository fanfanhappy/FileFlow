// SPDX-License-Identifier: GPL-3.0-only
import {useState,type ReactNode} from 'react';
import {FolderOpen,ShieldCheck} from 'lucide-react';
import {Select} from './Select';
import {Modal} from './Modal';
import {displayPath,formatRootLabel} from './Presentation';
import {RootWriteAccess} from './RootWriteAccess';
import type {Call,Root} from './domain';
import './target-location.css';
type Choice={ticket:string;path:string;rootId:string|null;folder:string;access:string|null};
export function targetFolderError(folder:string){if(!folder.trim())return '请填写子文件夹，或用 . 表示所选位置本身';if(folder==='.')return '';const literal=folder.replace(/\{[^{}]+\}/g,'variable');if(/^[\\/]|^[A-Za-z]:/.test(literal)||literal.split(/[\\/]/).some(s=>!s||s==='.'||s==='..'||/[<>:"|?*\x00-\x1F]/.test(s)||/[ .]$/.test(s)))return '请填写目标位置内的相对子目录；完整路径请用“选择文件夹”';return '';}
export function TargetLocation({roots,sourceRootId,targetRootId,folder,call,onChange,onRootsChange=()=>{},extraSlot}:{roots:Root[];sourceRootId:string;targetRootId?:string|null;folder:string;call:Call;onChange:(value:{targetRootId:string|null;targetFolder:string})=>void;onRootsChange?:(roots:Root[])=>void;extraSlot?:ReactNode}){
 const [busy,setBusy]=useState(false),[error,setError]=useState(''),[choice,setChoice]=useState<Choice|null>(null),[grantWrite,setGrantWrite]=useState(false),[write,setWrite]=useState<string|null>(null),[notice,setNotice]=useState('');
 const id=targetRootId||sourceRootId,root=roots.find(r=>r.id===id),missing=!!targetRootId&&!root,invalid=targetFolderError(folder),dynamic=/\{[^}]+\}/.test(folder);
 const finalPath=root?displayPath(root.path).replace(/[\\/]$/,'')+(folder==='.'?'':'\\'+folder.replaceAll('/','\\')):'';
 async function apply(value:Choice){onRootsChange(await call<Root[]>('root_list'));onChange({targetRootId:value.rootId,targetFolder:value.folder});}
 async function browse(){setBusy(true);setError('');setNotice('');try{const value=await call<Choice|null>('target_pick',{rootId:root?.id||null});if(value){if(value.rootId){await apply(value);await call('target_discard',{ticket:value.ticket});}else{setChoice(value);setGrantWrite(false);}}}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function add(){if(!choice)return;setBusy(true);setError('');setNotice('');let writeFailure='';try{const value=choice.rootId?choice:await call<Choice>('target_authorize',{ticket:choice.ticket,confirmed:true});if(grantWrite&&value.rootId){try{const overview=await call<{root:Root;token:string}[]>('authorization_overview');const entry=overview.find(item=>item.root.id===value.rootId&&item.root.access!=='readWrite');if(entry)await call('target_grant',{selection:{id:entry.root.id,token:entry.token},confirmed:true});}catch(e){writeFailure=String(e);}}setChoice(value);await apply(value);setChoice(null);if(writeFailure)setNotice('目录已添加，但写入授权失败；当前仍为只读，可预览，执行前需重新授权。原因：'+writeFailure);}catch(e){setError(String(e));}finally{setBusy(false);}}
 function cancel(){if(choice)void call('target_discard',{ticket:choice.ticket}).catch(()=>{});setChoice(null);setError('');}
 return <section className="target-location lh-target-loc">
  <div className="lh-target-row">
   <Select className="lh-target-root" aria-label="目标授权目录" value={targetRootId||''} disabled={busy} onChange={e=>{setError('');setNotice('');onChange({targetRootId:e.target.value||null,targetFolder:folder});}}><option value="">当前文件夹</option>{missing&&<option value={targetRootId!}>原目标目录已失效 · 请重新选择</option>}{roots.map(r=><option key={r.id} value={r.id} title={displayPath(r.path)}>{formatRootLabel(r,roots,{withAccess:true})}</option>)}</Select>
   <span className="lh-target-slash" aria-hidden="true">/</span>
   <span className="lh-target-folder-wrap"><input aria-label="目标文件夹" value={folder} disabled={busy} aria-invalid={!!invalid} placeholder="子文件夹，如 文档归档" onChange={e=>onChange({targetRootId:targetRootId||null,targetFolder:e.target.value})}/>{extraSlot}</span>
   <button type="button" className="lh-target-browse" disabled={busy} onClick={()=>void browse()}><FolderOpen size={13}/>选择文件夹…</button>
  </div>
  <div className="lh-target-meta">
   <div className="target-destination"><strong className="target-full-path" title={finalPath}>{missing?'目标授权已失效，请重新选择':finalPath||'跟随本次文件所在目录'}{dynamic?' · 含变量':''}</strong></div>
   <div className={`target-access ${root?.access==='readWrite'?'can-write':''}`}><ShieldCheck size={12}/><span>{missing?'原目标不可用':root?.access==='readWrite'?'目标已授权读写':root?'目标只读':'未指定目录'}</span>{root&&root.access!=='readWrite'&&<button type="button" className="lh-inline-link-btn" disabled={busy} onClick={()=>setWrite(root.id)}>授予写入…</button>}</div>
  </div>
  {notice&&<p className="target-error" role="alert">{notice}</p>}{invalid&&<p className="target-error" role="status">{invalid}</p>}{error&&!choice&&<p className="target-error" role="alert">{error}</p>}
  <Modal open={!!choice} title="添加目标目录" description="添加到授权目录并设为本规则目标，当前草稿会保留" busy={busy} onClose={cancel} actions={<><button disabled={busy} onClick={cancel}>取消</button><button className="primary" disabled={busy} onClick={()=>void add()}>{grantWrite?'确认添加并授予写入':'确认只读授权并选择'}</button></>}><p>所选目标位置：<strong className="target-full-path">{choice&&displayPath(choice.path)}</strong></p><label className="workflow-check"><input type="checkbox" disabled={busy} checked={grantWrite} onChange={e=>setGrantWrite(e.target.checked)}/>同时授予此目录写入权限</label><p className="dialog-note">{grantWrite?'将允许向此目录写入整理后的文件，实际执行仍需预览确认或单独确认自动整理授权。':'取消勾选则仅添加只读访问，执行整理前需另行授予写入权限。'}</p>{error&&<p role="alert" className="workflow-dialog-error">{error}</p>}</Modal>
  <RootWriteAccess rootId={write} call={call} onClose={()=>setWrite(null)} onGranted={async change=>{onRootsChange(change.roots);setNotice('');}}/>
 </section>;
}

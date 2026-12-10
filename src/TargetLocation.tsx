// SPDX-License-Identifier: GPL-3.0-only
import {useState} from 'react';
import {FolderOpen,ShieldCheck} from 'lucide-react';
import {Select} from './Select';
import {Modal} from './Modal';
import {displayPath} from './Presentation';
import {RootWriteAccess} from './RootWriteAccess';
import type {Call,Root} from './domain';
import './target-location.css';
type Choice={ticket:string;path:string;rootId:string|null;folder:string;access:string|null};
export function targetFolderError(folder:string){if(!folder.trim())return '请填写子文件夹，或用 . 表示所选位置本身';if(folder==='.')return '';const literal=folder.replace(/\{[^{}]+\}/g,'variable');if(/^[\\/]|^[A-Za-z]:/.test(literal)||literal.split(/[\\/]/).some(s=>!s||s==='.'||s==='..'||/[<>:"|?*\x00-\x1F]/.test(s)||/[ .]$/.test(s)))return '请填写目标位置内的相对子目录；完整路径请用“选择文件夹”';return '';}
export function TargetLocation({roots,sourceRootId,targetRootId,folder,call,onChange,onRootsChange=()=>{}}:{roots:Root[];sourceRootId:string;targetRootId?:string|null;folder:string;call:Call;onChange:(value:{targetRootId:string|null;targetFolder:string})=>void;onRootsChange?:(roots:Root[])=>void}){
 const [busy,setBusy]=useState(false),[error,setError]=useState(''),[choice,setChoice]=useState<Choice|null>(null),[grantWrite,setGrantWrite]=useState(true),[write,setWrite]=useState<string|null>(null);
 const id=targetRootId||sourceRootId,root=roots.find(r=>r.id===id),missing=!!targetRootId&&!root,invalid=targetFolderError(folder),dynamic=/\{[^}]+\}/.test(folder);
 const finalPath=root?displayPath(root.path).replace(/[\\/]$/,'')+(folder==='.'?'':'\\'+folder.replaceAll('/','\\')):'';
 async function apply(value:Choice){onRootsChange(await call<Root[]>('root_list'));onChange({targetRootId:value.rootId,targetFolder:value.folder});}
 async function browse(){setBusy(true);setError('');try{const value=await call<Choice|null>('target_pick',{rootId:root?.id||null});if(value){if(value.rootId){await apply(value);await call('target_discard',{ticket:value.ticket});}else{setChoice(value);setGrantWrite(true);}}}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function add(){if(!choice)return;setBusy(true);setError('');try{const value=choice.rootId?choice:await call<Choice>('target_authorize',{ticket:choice.ticket,confirmed:true});if(grantWrite&&value.rootId){try{const overview=await call<{root:Root;token:string}[]>('authorization_overview');const entry=overview.find(item=>item.root.id===value.rootId&&item.root.access!=='readWrite');if(entry)await call('target_grant',{selection:{id:entry.root.id,token:entry.token},confirmed:true});}catch{/* Keep newly authorized read-only target if write grant is unavailable. */}}setChoice(value);await apply(value);setChoice(null);}catch(e){setError(String(e));}finally{setBusy(false);}}
 function cancel(){if(choice)void call('target_discard',{ticket:choice.ticket}).catch(()=>{});setChoice(null);setError('');}
 return <section className="target-location"><div className="target-location-heading"><strong><FolderOpen size={15}/>目标位置</strong><button type="button" disabled={busy} onClick={()=>void browse()}>选择文件夹…</button></div>
  <label>存放位置<Select aria-label="目标授权目录" value={targetRootId||''} disabled={busy} onChange={e=>{setError('');onChange({targetRootId:e.target.value||null,targetFolder:folder});}}><option value="">跟随本次文件所在的授权目录</option>{missing&&<option value={targetRootId!}>原目标目录已失效 · 请重新选择</option>}{roots.map(r=><option key={r.id} value={r.id}>{displayPath(r.path)} · {r.access==='readWrite'?'读写':'只读'}</option>)}</Select></label>
  <label>子文件夹或路径模板<input aria-label="目标文件夹" value={folder} disabled={busy} aria-invalid={!!invalid} placeholder="例如：归档/{year}；. 表示所选位置本身" onChange={e=>onChange({targetRootId:targetRootId||null,targetFolder:e.target.value})}/></label>
  <div className="target-destination"><small>{dynamic?'目标目录模板':'将存放到'}</small><strong className="target-full-path">{missing?'目标授权已失效，请重新选择':finalPath||'跟随本次文件所在目录；选择试算来源后可查看位置'}</strong>{dynamic&&<small>日期等变量在生成预览时按实际文件展开，当前显示模板。</small>}</div>
  <div className={`target-access ${root?.access==='readWrite'?'can-write':''}`}><ShieldCheck size={14}/><span>{missing?'原目标不可用':root?.access==='readWrite'?'已授权读写；执行仍需单独确认':root?'目标只读：规则可以保存，执行会被阻止':'选择目标或本次试算来源后核对权限'}</span>{root&&root.access!=='readWrite'&&<button type="button" disabled={busy} onClick={()=>setWrite(root.id)}>授予写入…</button>}</div>
  <small className="target-location-help">已有授权目录无需扫描。选择其子文件夹不会新增授权；未存在的子文件夹将在确认执行时创建。</small>
  {invalid&&<p className="target-error" role="status">{invalid}</p>}{error&&!choice&&<p className="target-error" role="alert">{error}</p>}
  <Modal open={!!choice} title="添加目标目录" description="添加到授权目录并设为本规则目标，当前草稿会保留" busy={busy} onClose={cancel} actions={<><button disabled={busy} onClick={cancel}>取消</button><button className="primary" disabled={busy} onClick={()=>void add()}>{grantWrite?'确认添加并授予写入':'确认只读授权并选择'}</button></>}><p>所选目标位置：<strong className="target-full-path">{choice&&displayPath(choice.path)}</strong></p><label className="workflow-check"><input type="checkbox" disabled={busy} checked={grantWrite} onChange={e=>setGrantWrite(e.target.checked)}/>同时授予此目录写入权限（推荐，后续执行移动/复制无需二次授权）</label><p className="dialog-note">{grantWrite?'将允许向此目录写入整理后的文件，实际执行仍需预览确认或书签确认。':'取消勾选则仅添加只读访问，执行整理前需另行授予写入权限。'}</p>{error&&<p role="alert" className="workflow-dialog-error">{error}</p>}</Modal>
  <RootWriteAccess rootId={write} call={call} onClose={()=>setWrite(null)} onGranted={async change=>onRootsChange(change.roots)}/>
 </section>;
}

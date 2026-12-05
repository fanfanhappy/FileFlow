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
 const [busy,setBusy]=useState(false),[error,setError]=useState(''),[choice,setChoice]=useState<Choice|null>(null),[confirmed,setConfirmed]=useState(false),[write,setWrite]=useState<string|null>(null);
 const id=targetRootId||sourceRootId,root=roots.find(r=>r.id===id),missing=!!targetRootId&&!root,invalid=targetFolderError(folder),dynamic=/\{[^}]+\}/.test(folder);
 const finalPath=root?displayPath(root.path).replace(/[\\/]$/,'')+(folder==='.'?'':'\\'+folder.replaceAll('/','\\')):'';
 async function apply(value:Choice){onRootsChange(await call<Root[]>('root_list'));onChange({targetRootId:value.rootId,targetFolder:value.folder});}
 async function browse(){setBusy(true);setError('');try{const value=await call<Choice|null>('target_pick',{rootId:root?.id||null});if(value){if(value.rootId){await apply(value);await call('target_discard',{ticket:value.ticket});}else{setChoice(value);setConfirmed(false);}}}catch(e){setError(String(e));}finally{setBusy(false);}}
 async function add(){if(!choice||!confirmed)return;setBusy(true);setError('');try{const value=choice.rootId?choice:await call<Choice>('target_authorize',{ticket:choice.ticket,confirmed:true});setChoice(value);await apply(value);setChoice(null);}catch(e){setError(String(e));}finally{setBusy(false);}}
 function cancel(){if(choice)void call('target_discard',{ticket:choice.ticket}).catch(()=>{});setChoice(null);setError('');}
 return <section className="target-location"><div className="target-location-heading"><strong><FolderOpen size={15}/>目标位置</strong><button type="button" disabled={busy} onClick={()=>void browse()}>选择文件夹…</button></div>
  <label>存放位置<Select aria-label="目标授权目录" value={targetRootId||''} disabled={busy} onChange={e=>{setError('');onChange({targetRootId:e.target.value||null,targetFolder:folder});}}><option value="">跟随本次文件所在的授权目录</option>{missing&&<option value={targetRootId!}>原目标目录已失效 · 请重新选择</option>}{roots.map(r=><option key={r.id} value={r.id}>{displayPath(r.path)} · {r.access==='readWrite'?'读写':'只读'}</option>)}</Select></label>
  <label>子文件夹或路径模板<input aria-label="目标文件夹" value={folder} disabled={busy} aria-invalid={!!invalid} placeholder="例如：归档/{year}；. 表示所选位置本身" onChange={e=>onChange({targetRootId:targetRootId||null,targetFolder:e.target.value})}/></label>
  <div className="target-destination"><small>{dynamic?'目标目录模板':'将存放到'}</small><strong className="target-full-path">{missing?'目标授权已失效，请重新选择':finalPath||'跟随本次文件所在目录；选择试算来源后可查看位置'}</strong>{dynamic&&<small>日期等变量在生成预览时按实际文件展开，当前显示模板。</small>}</div>
  <div className={`target-access ${root?.access==='readWrite'?'can-write':''}`}><ShieldCheck size={14}/><span>{missing?'原目标不可用':root?.access==='readWrite'?'已授权读写；执行仍需单独确认':root?'目标只读：规则可以保存，执行会被阻止':'选择目标或本次试算来源后核对权限'}</span>{root&&root.access!=='readWrite'&&<button type="button" disabled={busy} onClick={()=>setWrite(root.id)}>授予写入…</button>}</div>
  <small className="target-location-help">已有授权目录无需扫描。选择其子文件夹不会新增授权；未存在的子文件夹将在确认执行时创建。</small>
  {invalid&&<p className="target-error" role="status">{invalid}</p>}{error&&!choice&&<p className="target-error" role="alert">{error}</p>}
  <Modal open={!!choice} title="添加目标目录" description="仅添加只读访问，不提升权限或切换扫描来源" busy={busy} onClose={cancel} actions={<><button disabled={busy} onClick={cancel}>取消</button><button className="primary" disabled={busy||!confirmed} onClick={()=>void add()}>确认只读授权并选择</button></>}><p>所选位置尚未授权：<strong className="target-full-path">{choice&&displayPath(choice.path)}</strong></p><p>添加后仍是只读；需要执行整理时再单独授予必要的写入权限。当前规则草稿会保留。</p><label className="workflow-check"><input type="checkbox" disabled={busy} checked={confirmed} onChange={e=>setConfirmed(e.target.checked)}/>允许FileFlow只读访问这个目标目录。</label>{error&&<p role="alert" className="workflow-dialog-error">{error}</p>}</Modal>
  <RootWriteAccess rootId={write} call={call} onClose={()=>setWrite(null)} onGranted={async change=>onRootsChange(change.roots)}/>
 </section>;
}

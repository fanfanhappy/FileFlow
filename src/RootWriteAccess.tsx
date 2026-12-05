// SPDX-License-Identifier: GPL-3.0-only
import {useEffect,useState} from 'react';
import {Modal} from './Modal';
import {displayPath} from './Presentation';
import type {Call,Root} from './domain';
export type AuthorizationChange={roots:Root[];invalidatedBatches:string[]};
type Review={root:Root;token:string;monitors:{id:string}[];pendingBatches:number};
export function RootWriteAccess({rootId,call,onClose,onGranted}:{rootId:string|null;call:Call;onClose:()=>void;onGranted:(change:AuthorizationChange)=>Promise<void>|void}){
 const [review,setReview]=useState<Review|null>(null),[checked,setChecked]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState(''),[applied,setApplied]=useState<AuthorizationChange|null>(null);
 useEffect(()=>{let live=true;setReview(null);setChecked(false);setError('');setApplied(null);if(rootId){setBusy(true);void call<Review[]>('authorization_overview').then(rows=>{if(!live)return;const item=rows.find(r=>r.root.id===rootId);if(!item)throw Error('此目录授权已失效，请重新选择目标位置');setReview(item);}).catch(e=>{if(live)setError(String(e));}).finally(()=>{if(live)setBusy(false);});}return()=>{live=false;};},[rootId,call]);
 async function confirm(){if(!review||busy||(!applied&&!checked))return;setBusy(true);setError('');let changed=applied;try{if(!changed){changed=await call<AuthorizationChange>('target_grant',{selection:{id:review.root.id,token:review.token},confirmed:true});setApplied(changed);}await onGranted(changed);onClose();}catch(e){setError(`${changed?'权限已经保存；后续预览未完成，可重试或返回。':''}${String(e)}`);}finally{setBusy(false);}}
 return <Modal open={!!rootId} title="授予目录写入权限" description="核对整个授权范围；此操作不会执行文件整理" tone="warning" busy={busy} onClose={onClose} actions={<><button disabled={busy} onClick={onClose}>{applied?'返回':'取消'}</button><button className="primary" disabled={busy||!review||(!checked&&!applied)} onClick={()=>void confirm()}>{applied?'重试后续预览':'确认授予写入'}</button></>}>
  {review&&<><p>授权目录及其子目录：<strong className="target-full-path">{displayPath(review.root.path)}</strong></p><p>将允许此授权目录范围内经确认的写入、移动、重命名等操作。此处授权范围可能大于你选择的目标子文件夹，请核对完整目录。</p><p className="dialog-note">相关旧预览将失效；现有自动监控授权会撤销并暂停，需另行检查后重新授权。本次不会开启自动整理。</p><label className="workflow-check"><input type="checkbox" disabled={busy||!!applied} checked={checked} onChange={e=>setChecked(e.target.checked)}/>我已核对上述完整目录范围，明确允许授予写入权限。</label></>}
  {busy&&!review&&<p role="status">正在核对目录权限和关联…</p>}{applied&&<p role="status">写入权限已保存。仍需重新检查预览并单独确认执行。</p>}{error&&<div role="alert" className="workflow-dialog-error">{error}</div>}
 </Modal>;
}

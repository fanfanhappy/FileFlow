import {useEffect,useRef,useState} from 'react';
import {FolderX,RefreshCw} from 'lucide-react';
import {Modal} from './Modal';
import {displayPath} from './Presentation';
import type {Call,Root} from './domain';

type EmptyFolderItem={path:string;directEmpty:boolean};
type ScanResult={ticket:string;expiresAt:number;skippedUnreadable?:number;folders:EmptyFolderItem[]};
type CleanResult={removed:string[];skipped:string[]};
const PAGE=100;

export function EmptyFoldersModal({open,root,call,onClose,onCleaned}:{open:boolean;root?:Root;call:Call;onClose:()=>void;onCleaned:(count:number)=>void}){
 const [ticket,setTicket]=useState(''),[expiresAt,setExpiresAt]=useState(0);
 const [folders,setFolders]=useState<EmptyFolderItem[]>([]),[selected,setSelected]=useState<Set<string>>(new Set()),[offset,setOffset]=useState(0);
 const [loading,setLoading]=useState(false),[elapsed,setElapsed]=useState(0),[cleaning,setCleaning]=useState(false),[cancelling,setCancelling]=useState(false);
 const [error,setError]=useState(''),[notice,setNotice]=useState(''),[scanned,setScanned]=useState(false),[result,setResult]=useState<CleanResult|null>(null);
 const [confirmRemove,setConfirmRemove]=useState(false),[removeChecked,setRemoveChecked]=useState(false);
 const [now,setNow]=useState(Date.now());
 const scanGen=useRef(0),job=useRef<string|null>(null);
 useEffect(()=>{
  if(!open||!root){scanGen.current++;setConfirmRemove(false);setRemoveChecked(false);setTicket('');setFolders([]);setSelected(new Set());setError('');setNotice('');setResult(null);setScanned(false);setOffset(0);}
 },[open,root?.id]);
 useEffect(()=>{if(!open)return;const timer=setInterval(()=>setNow(Date.now()),1000);return()=>clearInterval(timer);},[open]);
 const expired=!!ticket&&expiresAt*1000<=now;
 const readOnly=root?.access!=='readWrite',path=root?displayPath(root.path):'';
 const volumeRoot=/^[A-Za-z]:[\\/]?$/.test(path)||/^\\\\[^\\]+\\[^\\]+[\\]?$/.test(path);
 const canClean=!!root&&!readOnly&&!volumeRoot&&!expired&&!!ticket;
 async function scan(){
  if(!root||loading||cleaning)return;
  const gen=++scanGen.current,id=crypto.randomUUID();job.current=id;
  setLoading(true);setElapsed(0);setError('');setNotice('');setResult(null);setTicket('');setExpiresAt(0);setSelected(new Set());setFolders([]);setScanned(false);setOffset(0);
  const started=performance.now(),timer=setInterval(()=>setElapsed((performance.now()-started)/1000),150);
  try{
   const res=await call<ScanResult>('empty_folders_scan',{rootId:root.id,jobId:id});
   if(gen!==scanGen.current)return;
   setTicket(res.ticket);setExpiresAt(res.expiresAt);setNow(Date.now());setFolders(res.folders);setScanned(true);if(res.skippedUnreadable)setNotice(`有 ${res.skippedUnreadable} 项无法完整读取，未纳入候选清单。`);
  }catch(e){
   if(gen!==scanGen.current)return;
   const msg=String(e);
   if(msg.includes('已取消'))setNotice('检查已取消，结果不完整。可以重新检查。');
   else setError(msg);
  }finally{
   clearInterval(timer);if(job.current===id)job.current=null;
   setLoading(false);setCancelling(false);
  }
 }
 async function cancel(){
  if(!loading||!job.current||cancelling)return;
  setCancelling(true);
  try{await call('empty_folders_cancel',{jobId:job.current});}catch(e){setError(String(e));setCancelling(false);}
 }
 function close(){if(cleaning||loading)return;onClose();}
 async function clean(){
  if(!root||!canClean||!selected.size||cleaning||!removeChecked)return;
  setCleaning(true);setError('');
  try{
   const res=await call<CleanResult>('empty_folders_clean',{ticket,rootId:root.id,folders:[...selected],confirmed:true});
   setConfirmRemove(false);setRemoveChecked(false);setResult(res);setTicket('');
   const removed=new Set(res.removed);
   setFolders(cur=>cur.filter(f=>!removed.has(f.path)));setSelected(new Set());setOffset(0);
   if(res.removed.length)onCleaned(res.removed.length);
  }catch(e){setError(String(e));setTicket('');}
  finally{setCleaning(false);}
 }
 const page=folders.slice(offset,offset+PAGE);
 return <><Modal open={open} title="检查空文件夹" description={root?`范围：${path}（整个授权目录，不受文件搜索影响）`:''} tone="warning" busy={loading||cleaning} onClose={close} actions={<>
  <button disabled={cleaning||loading} onClick={close}>关闭</button>
  {loading?<button type="button" disabled={cancelling} onClick={()=>void cancel()}>{cancelling?'正在取消…':'取消检查'}</button>:<button disabled={!root||cleaning} className={!scanned?'primary':undefined} onClick={()=>void scan()}><RefreshCw size={13}/>{scanned?'重新检查':'开始检查'}</button>}
  {folders.length>0&&<button className="button-danger-quiet" disabled={loading||cleaning||!selected.size||!canClean} onClick={()=>{setRemoveChecked(false);setConfirmRemove(true);}}>{cleaning?'正在移除…':`永久移除所选 ${selected.size} 个空文件夹`}</button>}
 </>}>
  <div className="notice lh-ef-notice">只检查无文件的子目录。移除后无法从历史撤销，请保留有用途的空文件夹。隐藏、系统及受保护目录不参与清理。</div>
  {(readOnly||volumeRoot)&&<div className="notice lh-ef-notice">{volumeRoot?'整个磁盘或共享根目录仅用于检查；需要清理时请单独授权具体子文件夹。':'当前为只读授权，仅可检查。'}</div>}
  {!scanned&&!loading&&!notice&&!error&&<div className="lh-ef-empty"><FolderX size={24}/><p>点击「开始检查」查看候选空文件夹。</p></div>}
  {loading&&<div className="lh-ef-loading" role="status"><span className="scan-spinner"/><span>{cancelling?'正在停止检查':'正在检查空文件夹'}… {elapsed.toFixed(1)} 秒</span></div>}
  {notice&&<div className="notice" role="status">{notice}</div>}
  {error&&<div className="error" role="alert">{error}</div>}
  {expired&&<div className="notice" role="status">检查结果已过期，请重新检查后再移除。</div>}
  {scanned&&!loading&&!ticket&&folders.length>0&&<div className="notice" role="status">当前检查凭据已使用或失效，如需继续移除剩余空文件夹，请先点击「重新检查」。</div>}
  {result&&<div className="notice lh-ef-notice" role="status">已移除 {result.removed.length} 个空文件夹{result.skipped.length?`，跳过 ${result.skipped.length} 项`:''}。</div>}
  {result&&result.removed.length>0&&<details className="empty-folder-skipped"><summary>查看已移除目录</summary><ul>{result.removed.map(item=><li key={item}>{item}</li>)}</ul></details>}
  {result&&result.skipped.length>0&&<details className="empty-folder-skipped" open><summary>查看跳过原因</summary><ul>{result.skipped.map((item,i)=><li key={i}>{item}</li>)}</ul></details>}
  {scanned&&!loading&&!error&&folders.length===0&&!result&&<div className="lh-ef-empty"><FolderX size={24}/><p>已检查范围内没有发现可清理的空文件夹。</p></div>}
  {!loading&&folders.length>0&&<>
   <div className="lh-ef-toolbar">
    <button type="button" disabled={cleaning||!canClean} onClick={()=>setSelected(cur=>new Set([...cur,...page.map(f=>f.path)]))}>选择本页</button>
    <button type="button" disabled={cleaning||!selected.size} onClick={()=>setSelected(new Set())}>清空选择</button>
    <span className="lh-ef-count">已选 {selected.size} / {folders.length}</span>
   </div>
   <div className="empty-folder-list">
    {page.map(item=><label key={item.path} className="empty-folder-item"><input type="checkbox" disabled={cleaning||!canClean} checked={selected.has(item.path)} onChange={e=>setSelected(cur=>{const next=new Set(cur);e.target.checked?next.add(item.path):next.delete(item.path);return next;})}/><span title={item.path}>{item.path}</span><small className="empty-folder-kind">{item.directEmpty?'空文件夹':'仅含空子目录'}</small></label>)}
   </div>
   {folders.length>PAGE&&<div className="workflow-pager"><span>{offset+1}–{Math.min(offset+PAGE,folders.length)} / {folders.length}</span><button disabled={offset===0||cleaning} onClick={()=>setOffset(Math.max(0,offset-PAGE))}>上一页</button><button disabled={offset+PAGE>=folders.length||cleaning} onClick={()=>setOffset(offset+PAGE)}>下一页</button></div>}
  </>}
 </Modal><Modal open={open&&confirmRemove} title="确认永久移除空文件夹" description="仅处理已检查并选中的目录，不能从历史撤销" tone="danger" busy={cleaning} onClose={()=>setConfirmRemove(false)} actions={<><button disabled={cleaning} onClick={()=>setConfirmRemove(false)}>返回检查</button><button className="rule-danger-button" disabled={cleaning||!removeChecked||!canClean||!selected.size} onClick={()=>void clean()}>确认永久移除 {selected.size} 个目录</button></>}><p>范围：{path}</p><ul>{[...selected].slice(0,20).map(p=><li key={p}>{p}</li>)}</ul>{selected.size>20&&<p>另有 {selected.size-20} 个目录。</p>}<label className="workflow-check"><input type="checkbox" checked={removeChecked} disabled={cleaning} onChange={e=>setRemoveChecked(e.target.checked)}/>我已核对上述空文件夹，理解此操作不可撤销。</label>{!canClean&&<p role="alert">检查已过期或权限已变化，请返回重新检查。</p>}{error&&<p role="alert">{error}</p>}</Modal></>;
}

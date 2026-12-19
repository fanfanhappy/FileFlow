import {useCallback,useEffect,useRef,useState} from 'react';
import {FolderX,RefreshCw} from 'lucide-react';
import {Modal} from './Modal';
import {displayPath} from './Presentation';
import type {Call,Root} from './domain';

type EmptyFolderItem={path:string;directEmpty:boolean};
type ScanResult={ticket:string;expiresAt:number;folders:EmptyFolderItem[]};
type CleanResult={removed:string[];skipped:string[]};

export function EmptyFoldersModal({open,root,call,onClose,onCleaned}:{open:boolean;root?:Root;call:Call;onClose:()=>void;onCleaned:(count:number)=>void}){
 const [ticket,setTicket]=useState('');
 const [folders,setFolders]=useState<EmptyFolderItem[]>([]);
 const [selected,setSelected]=useState<Set<string>>(new Set());
 const [loading,setLoading]=useState(false);
 const [elapsed,setElapsed]=useState(0);
 const [cleaning,setCleaning]=useState(false);
 const [error,setError]=useState('');
 const [result,setResult]=useState<CleanResult|null>(null);
 const scanGen=useRef(0);

 const scan=useCallback(async(targetRootId:string)=>{
  const gen=++scanGen.current;
  setLoading(true);setElapsed(0);setError('');setResult(null);setTicket('');setSelected(new Set());
  const started=performance.now();
  const timer=setInterval(()=>setElapsed((performance.now()-started)/1000),150);
  try{
   const res=await call<ScanResult>('empty_folders_scan',{rootId:targetRootId});
   if(gen!==scanGen.current)return;
   setTicket(res.ticket);
   setFolders(res.folders);
   setSelected(new Set());
  }catch(e){
   if(gen!==scanGen.current)return;
   const msg=String(e);
   if(!msg.includes('已取消'))setError(msg);
   setFolders([]);
  }finally{
   clearInterval(timer);
   if(gen===scanGen.current)setLoading(false);
  }
 },[call]);

 useEffect(()=>{
  if(!open||!root){scanGen.current++;setTicket('');setFolders([]);setSelected(new Set());setError('');setResult(null);setLoading(false);return;}
  void scan(root.id);
 },[open,root?.id,scan]);

 const handleClose=()=>{
  if(cleaning)return;
  if(loading){
   scanGen.current++;
   setLoading(false);
   void call('scan_cancel').catch(()=>{});
  }
  onClose();
 };

 const handleCancelScan=()=>{
  if(!loading)return;
  scanGen.current++;
  setLoading(false);
  void call('scan_cancel').catch(()=>{});
 };

 async function clean(){
  if(!root||!ticket||!selected.size||cleaning)return;
  setCleaning(true);setError('');
  try{
   const res=await call<CleanResult>('empty_folders_clean',{ticket,rootId:root.id,folders:[...selected],confirmed:true});
   setResult(res);
   setTicket('');
   const removedSet=new Set(res.removed);
   setFolders(cur=>cur.filter(f=>!removedSet.has(f.path)));
   setSelected(new Set());
   if(res.removed.length)onCleaned(res.removed.length);
  }catch(e){
   setError(String(e));
  }finally{
   setCleaning(false);
  }
 }

 const readOnly=root&&root.access!=='readWrite';
 const displayName=root?(root.name||displayPath(root.path)):'';

 return <Modal
  open={open}
  title="清理空文件夹"
  description={root?`扫描范围：${displayName}（将直接永久移除所选空目录，不可从历史撤销；自动保护 .FileFlow_*、隐藏与系统目录，绝不删除任何文件）`:''}
  tone="warning"
  busy={cleaning}
  onClose={handleClose}
  actions={<>
   <button disabled={cleaning} onClick={handleClose}>关闭</button>
   {loading&&<button type="button" onClick={handleCancelScan}>取消检测</button>}
   {root&&!loading&&<button disabled={cleaning} onClick={()=>void scan(root.id)}><RefreshCw size={13}/>重新扫描</button>}
   {folders.length>0&&<button className="primary" disabled={loading||cleaning||!selected.size||!ticket||!!readOnly} onClick={()=>void clean()}>{cleaning?'正在清理…':`永久移除所选 ${selected.size} 个空目录`}</button>}
  </>}
 >
  {readOnly&&<div className="notice lh-ef-notice">当前目录为只读授权，请先在「设置与授权 → 目录与权限」授予写入权限后再清理。</div>}
  {!readOnly&&folders.length>0&&<div className="notice lh-ef-notice">注意：空目录移除后无法从历史撤销（执行前会实时复核确保目录仍为空，绝不删除任何文件）。</div>}
  {loading&&<div className="lh-ef-loading" role="status"><span className="scan-spinner"/><span>正在并行检测空目录… {elapsed.toFixed(1)} 秒</span></div>}
  {error&&<div className="error" role="alert">{error}</div>}
  {result&&<div className="notice lh-ef-notice" role="status">已清理 {result.removed.length} 个空文件夹{result.skipped.length?`，跳过 ${result.skipped.length} 项`:''}。{folders.length>0&&!ticket?' 如需继续清理剩余空目录，请点击「重新扫描」获取新确认凭据。':''}</div>}
  {result&&result.skipped.length>0&&<details className="empty-folder-skipped" open><summary>查看 {result.skipped.length} 项跳过原因</summary><ul>{result.skipped.map((item,i)=><li key={i}>{item}</li>)}</ul></details>}
  {!loading&&!error&&folders.length===0&&<div className="lh-ef-empty"><FolderX size={24}/><p>当前目录下没有可清理的空文件夹。</p></div>}
  {!loading&&folders.length>0&&<>
   <div className="lh-ef-toolbar">
    <button type="button" disabled={cleaning||!ticket||!!readOnly} onClick={()=>setSelected(new Set(folders.map(f=>f.path)))}>全选（{folders.length}）</button>
    <button type="button" disabled={cleaning||!selected.size} onClick={()=>setSelected(new Set())}>清空</button>
    <span className="lh-ef-count">已选 {selected.size} / {folders.length}</span>
   </div>
   <div className="empty-folder-list">
    {folders.map(item=><label key={item.path} className="empty-folder-item"><input type="checkbox" disabled={cleaning||!ticket||!!readOnly} checked={selected.has(item.path)} onChange={e=>setSelected(cur=>{const next=new Set(cur);e.target.checked?next.add(item.path):next.delete(item.path);return next;})}/><span title={item.path}>{item.path}</span><small className="empty-folder-kind">{item.directEmpty?'纯空目录':'仅含空子目录'}</small></label>)}
   </div>
  </>}
 </Modal>;
}

import {useEffect,useState} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {ArrowDownToLine,FolderOpen,GripVertical,X,CheckCircle2,LoaderCircle,ShieldCheck} from 'lucide-react';
import './dropzone.css';
export type DropzoneStatus={visible:boolean;profileId:string|null;profiles:{id:string;name:string;enabled:boolean}[];state:string;message:string;count:number;requestId:string|null};
function readable(error:unknown){return String(error).replace(/^Error:\s*/,'');}
export function DropzoneSurface(){
 const [status,setStatus]=useState<DropzoneStatus|null>(null),[hover,setHover]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState('');
 async function refresh(){setStatus(await invoke<DropzoneStatus>('dropzone_status'));}
 useEffect(()=>{document.documentElement.dataset.surface='dropzone';let live=true;const stops:(()=>void)[]=[];
  const update=()=>void invoke<DropzoneStatus>('dropzone_status').then(v=>{if(live)setStatus(v);}).catch(e=>{if(live)setError(readable(e));});update();
  void listen('fileflow:dropzone-changed',update).then(stop=>{if(live)stops.push(stop);else stop();});
  void listen('fileflow:configuration-changed',update).then(stop=>{if(live)stops.push(stop);else stop();});
  try{void getCurrentWindow().onDragDropEvent(event=>{setHover(event.payload.type==='enter'||event.payload.type==='over');if(event.payload.type==='drop')void submit(event.payload.paths);}).then(stop=>{if(live)stops.push(stop);else stop();});}catch{/* Browser presentation has no native drag-drop window. */}
  return()=>{live=false;stops.forEach(stop=>stop());};
 },[]);
 async function submit(paths:string[]){setBusy(true);setError('');try{setStatus(await invoke<DropzoneStatus>('dropzone_submit',{paths}));}catch(e){setError(readable(e));}finally{setBusy(false);setHover(false);}}
 async function choose(profileId:string){setBusy(true);setError('');try{setStatus(await invoke<DropzoneStatus>('dropzone_configure',{profileId,visible:null}));}catch(e){setError(readable(e));}finally{setBusy(false);}}
 async function hide(){try{await invoke('dropzone_configure',{visible:false,profileId:null});}catch(e){setError(readable(e));}}
 const usable=status?.profiles.some(p=>p.id===status.profileId&&p.enabled),processing=busy||status?.state==='processing';
 return <div className={`floating-drop ${hover?'is-hover':''} ${error?'has-error':''}`}>
  <div className="floating-title" data-tauri-drag-region><GripVertical size={13} aria-hidden="true"/><span data-tauri-drag-region>FileFlow <b>投递</b></span><button aria-label="显示主窗口" title="打开主窗口检查预览" onClick={()=>void invoke('desktop_action',{action:'show'}).catch(e=>setError(readable(e)))}><FolderOpen size={14}/></button><button aria-label="收起悬浮投递" title="收起，可从托盘重新打开" onClick={()=>void hide()}><X size={14}/></button></div>
  <select aria-label="投递使用方案" disabled={busy||!status} value={status?.profileId||''} onChange={e=>void choose(e.target.value)}>{!usable&&<option value={status?.profileId||''}>{status?'请选择已启用方案':'正在读取方案…'}</option>}{status?.profiles.filter(p=>p.enabled).map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</select>
  <div className={`floating-target ${usable?'':'is-unavailable'}`} aria-label="文件投递区域"><ArrowDownToLine size={22}/><div><strong>{hover?'松开以生成预览':usable?'拖入文件或文件夹':'先选择整理方案'}</strong><small>只预览 · 执行仍需确认</small></div></div>
  <div className={`floating-result ${error?'error-text':''}`} role={error?'alert':'status'} title={error||status?.message}>{error?<ShieldCheck size={12}/>:processing?<LoaderCircle size={12} className="rule-saving"/>:status?.state==='ready'?<CheckCircle2 size={12}/>:<ShieldCheck size={12}/>}<span>{error||status?.message||'正在连接 FileFlow…'}{!error&&!!status?.count&&` · ${status.count} 项`}</span>{error&&<button aria-label="刷新投递状态" onClick={()=>{setError('');void refresh().catch(e=>setError(readable(e)));}}>刷新</button>}</div>
 </div>;
}

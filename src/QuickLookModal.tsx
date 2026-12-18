import {useEffect,useState} from 'react';
import {ChevronLeft,ChevronRight,Eye,FileText,FolderOpen} from 'lucide-react';
import {Modal} from './Modal';
import type {Call} from './domain';

export type MediaPreview={
 kind:'image'|'text'|'meta';
 path:string;
 size:number;
 modified?:number|null;
 mime?:string|null;
 dataUri?:string|null;
 width?:number|null;
 height?:number|null;
 text?:string|null;
 truncated?:boolean;
};

function fmtSize(bytes:number){
 if(bytes<1024)return `${bytes.toLocaleString('zh-CN')} B`;
 if(bytes<1048576)return `${(bytes/1024).toFixed(1)} KB`;
 if(bytes<1073741824)return `${(bytes/1048576).toFixed(2)} MB`;
 return `${(bytes/1073741824).toFixed(2)} GB`;
}

export function QuickLookModal({target,call,onClose,onStep,canPrev=false,canNext=false}:{target:{rootId:string;relativePath:string}|null;call:Call;onClose:()=>void;onStep?:(delta:-1|1)=>void;canPrev?:boolean;canNext?:boolean}){
 const [data,setData]=useState<MediaPreview|null>(null);
 const [loading,setLoading]=useState(false);
 const [error,setError]=useState('');

 useEffect(()=>{
  if(!target){setData(null);setError('');return;}
  let live=true;
  setLoading(true);setError('');setData(null);
  void call<MediaPreview>('file_preview_data',{rootId:target.rootId,relativePath:target.relativePath})
   .then(res=>{if(live)setData(res);})
   .catch(e=>{if(live)setError(String(e));})
   .finally(()=>{if(live)setLoading(false);});
  return()=>{live=false;};
 },[target?.rootId,target?.relativePath,call]);

 useEffect(()=>{
  if(!target)return;
  const onKey=(e:KeyboardEvent)=>{
   const el=document.activeElement as HTMLElement|null;
   if(e.key===' '){
    // Allow Space to activate focused buttons/links inside the modal.
    if(el&&(el.tagName==='BUTTON'||el.tagName==='A'||el.tagName==='INPUT'))return;
    e.preventDefault();
    onClose();
   }else if(e.key==='ArrowLeft'&&onStep&&canPrev){
    e.preventDefault();onStep(-1);
   }else if(e.key==='ArrowRight'&&onStep&&canNext){
    e.preventDefault();onStep(1);
   }
  };
  window.addEventListener('keydown',onKey);
  return()=>window.removeEventListener('keydown',onKey);
 },[target,onClose,onStep,canPrev,canNext]);

 const fileName=target?.relativePath.split(/[\\/]/).pop()||target?.relativePath||'';

 return <Modal
  open={!!target}
  title={fileName||'快速预览'}
  description={target?.relativePath||''}
  layout="workspace"
  className="quicklook-dialog"
  onClose={onClose}
  actions={<>
   {onStep&&<><button disabled={!canPrev} title="上一个文件（←）" onClick={()=>onStep(-1)}><ChevronLeft size={14}/>上一个</button><button disabled={!canNext} title="下一个文件（→）" onClick={()=>onStep(1)}>下一个<ChevronRight size={14}/></button></>}
   {target&&<button onClick={()=>void call('reveal_in_explorer',{rootId:target.rootId,relativePath:target.relativePath}).catch(e=>setError(String(e)))}><FolderOpen size={14}/> 在资源管理器中定位</button>}
   <button className="primary" onClick={onClose}>关闭（Esc）</button>
  </>}
 >
  {loading&&<div className="quicklook-loading" role="status"><Eye size={18}/> 正在安全读取预览…</div>}
  {error&&<div className="error" role="alert">{error}</div>}
  {data&&!loading&&<div className="quicklook-body">
   <div className="quicklook-meta">
    <span>大小：{fmtSize(data.size)}</span>
    {data.width&&data.height&&<span>分辨率：{data.width} × {data.height}</span>}
    {data.modified&&<span>修改时间：{new Date(data.modified*1000).toLocaleString('zh-CN',{hour12:false})}</span>}
   </div>
   {data.kind==='image'&&data.dataUri?<div className="quicklook-image-stage"><img src={data.dataUri} alt={fileName}/></div>
    :data.kind==='text'?<div className="quicklook-text-stage"><pre>{data.text||''}</pre>{data.truncated&&<small className="quicklook-trunc">仅展示前 8 KB 内容预览（只读不修改文件）。</small>}</div>
    :<div className="quicklook-meta-only"><FileText size={32}/><p>该文件格式不支持内嵌正文预览，可点击下方按钮在资源管理器中定位查看。</p></div>}
  </div>}
 </Modal>;
}

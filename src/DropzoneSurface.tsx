import {useEffect,useRef,useState,type PointerEvent as ReactPointerEvent} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {ArrowDownToLine,Bookmark as BookmarkIcon,Check,AlertCircle,LoaderCircle,Settings2,EyeOff,FolderOpen,ArrowLeftRight,X,ChevronLeft} from 'lucide-react';
import './dropzone.css';
export type BookmarkConfig={id:string;profileId:string|null;shortName:string;monitor:string|null;edge:'left'|'right'|'top';color:'blue'|'mint'|'amber'|'violet';position:number;visible:boolean;size?:'standard'|'compact'};
export type BookmarkStatus=BookmarkConfig&{expanded:boolean;state:string;message:string;count:number;requestId:string|null;unread:boolean;attentionCount?:number;effectiveSize?:'standard'|'compact';layoutNote?:string;actualMonitor?:string};
export type DropzoneStatus={visible:boolean;profileId:string|null;profiles:{id:string;name:string;enabled:boolean}[];state:string;message:string;count:number;requestId:string|null;bookmarkId?:string;bookmarks?:BookmarkStatus[];monitors?:string[]};
export const bookmarkColors=[['blue','蓝色'],['mint','青绿'],['amber','琥珀'],['violet','紫色']] as const;
export function bookmarkItems(s:DropzoneStatus):BookmarkStatus[]{return s.bookmarks||[{id:'1',profileId:s.profileId,shortName:'',monitor:null,edge:'right',color:'blue',position:24,visible:true,expanded:false,state:s.state,message:s.message,count:s.count,requestId:s.requestId,unread:false}];}
export function bookmarkConfig(b:BookmarkConfig):BookmarkConfig {const {id,profileId,shortName,monitor,edge,color,position,visible}=b;return{id,profileId,shortName,monitor,edge,color,position,visible,size:b.size||'standard'};}
function readable(e:unknown){return String(e).replace(/^Error:\s*/,'');}
export function DropzoneSurface(){
 const fixedCanvas=(window as Window&{__FILEFLOW_DROPZONE_CANVAS__?:string}).__FILEFLOW_DROPZONE_CANVAS__==='fixed';
 const [status,setStatus]=useState<DropzoneStatus|null>(null),[expanded,setExpanded]=useState(false),[collapsing,setCollapsing]=useState(false),[dragging,setDragging]=useState(false),[busy,setBusy]=useState(false),[error,setError]=useState(''),[menu,setMenu]=useState(false),[menuMode,setMenuMode]=useState<'main'|'profile'>('main');
 const timer=useRef<ReturnType<typeof setTimeout>|null>(null),collapseTimer=useRef<ReturnType<typeof setTimeout>|null>(null),alive=useRef(true),wanted=useRef(false),queue=useRef(Promise.resolve()),drag=useRef(false),hold=useRef(0),inside=useRef(false),edgeRef=useRef<'left'|'right'|'top'>('right'),busyRef=useRef(false);
 const dragStart=useRef<{x:number;y:number;moved:boolean}|null>(null);
 function clearTimer(){if(timer.current)clearTimeout(timer.current);timer.current=null;if(collapseTimer.current)clearTimeout(collapseTimer.current);collapseTimer.current=null;}
 function applyStatus(s:DropzoneStatus){setStatus(s);const bookmark=bookmarkItems(s).find(b=>b.id===(s.bookmarkId||'1'));if(bookmark){edgeRef.current=bookmark.edge;if(bookmark.expanded)setCollapsing(false);setExpanded(bookmark.expanded);wanted.current=bookmark.expanded;}}
 function expand(value:boolean){
  clearTimer();
  if(value)setCollapsing(false);
  if(fixedCanvas){
   setExpanded(value);
   if(wanted.current===value)return;
   wanted.current=value;
   const requested=value;
   queue.current=queue.current.catch(()=>{}).then(async()=>{
    if(!alive.current)return;
    await invoke<DropzoneStatus|undefined>('dropzone_expand',{expanded:requested});
   }).catch(e=>{if(alive.current)setError(readable(e));});
   return;
  }
  if(wanted.current===value)return;wanted.current=value;const requested=value;
  queue.current=queue.current.catch(()=>{}).then(async()=>{if(!alive.current)return;const next=await invoke<DropzoneStatus|undefined>('dropzone_expand',{expanded:requested});if(alive.current){if(next)applyStatus(next);else{if(!requested)setCollapsing(false);setExpanded(requested);}}}).catch(e=>{if(alive.current){setCollapsing(false);setError(readable(e));void invoke<DropzoneStatus>('dropzone_status').then(s=>{if(alive.current)applyStatus(s);}).catch(()=>{});}});
 }
 function laterCollapse(delay=fixedCanvas?340:480){
  clearTimer();
  timer.current=setTimeout(()=>{
   if(Date.now()<hold.current){laterCollapse(hold.current-Date.now());return;}
   if(!inside.current&&!drag.current){
    setMenu(false);setMenuMode('main');
    if(fixedCanvas){
     setExpanded(false);
     collapseTimer.current=setTimeout(()=>{if(!inside.current&&!drag.current)expand(false);},260);
    }else if(wanted.current){
     setCollapsing(true);
     collapseTimer.current=setTimeout(()=>{if(!inside.current&&!drag.current)expand(false);else setCollapsing(false);},140);
    }else expand(false);
   }
  },delay);
 }
 function enter(){inside.current=true;clearTimer();setCollapsing(false);if(!expanded)timer.current=setTimeout(()=>expand(true),fixedCanvas?45:150);}
 function leave(){inside.current=false;laterCollapse();}
 async function submit(paths:string[]){if(busyRef.current)return;busyRef.current=true;hold.current=Date.now()+2800;expand(true);setBusy(true);setError('');try{const next=await invoke<DropzoneStatus>('dropzone_submit',{paths});if(alive.current)applyStatus(next);}catch(e){if(alive.current)setError(readable(e));}finally{busyRef.current=false;if(alive.current){setBusy(false);drag.current=false;setDragging(false);laterCollapse(2800);}}}
 useEffect(()=>{let live=true;alive.current=true;document.documentElement.dataset.surface='dropzone';if(fixedCanvas)document.documentElement.dataset.canvas='fixed';const stops:(()=>void)[]=[];
  if(!fixedCanvas){
   const resize=()=>{const value=edgeRef.current==='top'?window.innerHeight>60:window.innerWidth>120;setExpanded(value);wanted.current=value;};window.addEventListener('resize',resize);stops.push(()=>window.removeEventListener('resize',resize));
  }
  const update=()=>void invoke<DropzoneStatus>('dropzone_status').then(s=>{if(live)applyStatus(s);}).catch(e=>{if(live)setError(readable(e));});update();
  for(const name of ['fileflow:dropzone-changed','fileflow:configuration-changed'])void listen(name,update).then(stop=>live?stops.push(stop):stop());
  try{void getCurrentWindow().onDragDropEvent(e=>{if(!live)return;if(e.payload.type==='enter'||e.payload.type==='over'){drag.current=true;setDragging(true);expand(true);}else if(e.payload.type==='leave'){drag.current=false;setDragging(false);laterCollapse();}else if(e.payload.type==='drop')void submit(e.payload.paths);}).then(stop=>live?stops.push(stop):stop());}catch{/* Browser presentation uses matching event payloads. */}
  return()=>{live=false;alive.current=false;clearTimer();stops.forEach(stop=>stop());};
 },[fixedCanvas]);
 const b=status?bookmarkItems(status).find(b=>b.id===(status.bookmarkId||'1')):null,p=status?.profiles.find(p=>p.id===b?.profileId),unavailable=!p?'方案已删除':!p.enabled?'方案已停用':'',short=b?.shortName||Array.from(p?.name||'投递').slice(0,2).join(''),working=busy||b?.state==='processing',pending=b?.state==='authorization'||b?.state==='processing';
 const boundOther=new Set((status?bookmarkItems(status):[]).filter(item=>item.id!==b?.id&&item.profileId).map(item=>item.profileId as string));
 const switchable=(status?.profiles||[]).filter(item=>item.enabled&&item.id!==b?.profileId&&!boundOther.has(item.id));
 async function open(){setMenu(false);setMenuMode('main');try{if(unavailable)await invoke('desktop_action',{action:'bookmarks'});else await invoke('dropzone_open');}catch(e){setError(readable(e));}}
 async function cancelPending(){setMenu(false);setMenuMode('main');setError('');try{const next=await invoke<DropzoneStatus>('dropzone_cancel');if(alive.current)applyStatus(next);}catch(e){if(alive.current)setError(readable(e));}}
 async function switchProfile(profileId:string){setMenu(false);setMenuMode('main');setError('');try{const next=await invoke<DropzoneStatus>('dropzone_switch_profile',{profileId});if(alive.current)applyStatus(next);}catch(e){if(alive.current)setError(readable(e));}}
 function context(){expand(true);setMenuMode('main');setMenu(true);}
 function onHandlePointerDown(e:ReactPointerEvent<HTMLButtonElement>){
  if(!fixedCanvas||e.button!==0)return;
  dragStart.current={x:e.screenX,y:e.screenY,moved:false};
  const onMove=(ev:PointerEvent)=>{
   if(!dragStart.current)return;
   const dist=Math.hypot(ev.screenX-dragStart.current.x,ev.screenY-dragStart.current.y);
   if(dist>8)dragStart.current.moved=true;
  };
  const onUp=(ev:PointerEvent)=>{
   window.removeEventListener('pointermove',onMove);
   window.removeEventListener('pointerup',onUp);
   const start=dragStart.current;dragStart.current=null;
   if(start?.moved){
    const ratio=edgeRef.current==='top'?ev.screenX/Math.max(1,window.screen.availWidth):ev.screenY/Math.max(1,window.screen.availHeight);
    const position=Math.max(8,Math.min(92,Math.round(ratio*100)));
    void invoke<DropzoneStatus>('dropzone_move',{position}).then(next=>{if(alive.current)applyStatus(next);}).catch(err=>{if(alive.current)setError(readable(err));});
   }
  };
  window.addEventListener('pointermove',onMove);
  window.addEventListener('pointerup',onUp);
 }
 const card=<div className={`floating-drop bookmark-surface ${fixedCanvas?'is-fixed-canvas':''} edge-${b?.edge||'right'} tone-${b?.color||'blue'} ${(b?.effectiveSize||b?.size)==='compact'?'size-compact':''} ${expanded?'is-expanded':''} ${collapsing?'is-collapsing':''} ${dragging?'is-dragging':''} ${working?'is-working':''} ${unavailable||error?'has-error':''} ${b?.attentionCount?'needs-attention':''}`}
  onPointerEnter={enter} onPointerLeave={leave} onFocus={()=>{inside.current=true;clearTimer();setCollapsing(false);expand(true);}} onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node|null)){inside.current=false;laterCollapse();}}} onContextMenu={e=>{e.preventDefault();context();}} onKeyDown={e=>{if(e.key==='Escape'){setMenu(false);setMenuMode('main');setCollapsing(false);inside.current=false;expand(false);}if(e.key==='ContextMenu'||(e.shiftKey&&e.key==='F10')){e.preventDefault();context();}}}>
  <button className="bookmark-trigger" aria-label={`投递书签：${p?.name||'方案不可用'}`} title={[p?.name||unavailable,b?.layoutNote,fixedCanvas?'上下拖动可调位置':''].filter(Boolean).join(' · ')} onPointerDown={onHandlePointerDown} onClick={()=>{if(dragStart.current?.moved)return;void open();}}><BookmarkIcon size={15}/><span>{short}</span><i className={`bookmark-dot ${b?.unread?'is-unread':''}`} aria-label={unavailable||error?'不可用':b?.unread?'有待查看结果':'就绪'}>{unavailable||error?<AlertCircle size={9}/>:working?<LoaderCircle size={9}/>:b?.unread?<Check size={9}/>:null}</i></button>
  {(fixedCanvas||expanded)&&<div className="bookmark-detail">
   {menu?(menuMode==='profile'?<div className="bookmark-menu bookmark-menu-profiles" role="menu" aria-label="切换方案"><button role="menuitem" className="bookmark-menu-back" onClick={()=>setMenuMode('main')}><ChevronLeft size={12}/>返回</button><div className="bookmark-profile-list">{switchable.map(item=><button key={item.id} role="menuitem" title={item.name} onClick={()=>void switchProfile(item.id)}><span>{item.name}</span></button>)}</div></div>:<div className="bookmark-menu" role="menu" aria-label="书签操作">{switchable.length>0&&!pending?<div className="bookmark-menu-split"><button role="menuitem" onClick={()=>setMenuMode('profile')}><ArrowLeftRight size={12}/>切换方案</button><button role="menuitem" onClick={()=>void invoke('desktop_action',{action:'bookmarks'}).catch(e=>setError(readable(e)))}><Settings2 size={12}/>设置</button></div>:<button role="menuitem" onClick={()=>void invoke('desktop_action',{action:'bookmarks'}).catch(e=>setError(readable(e)))}><Settings2 size={13}/>方案、外观与位置</button>}{pending?<div className="bookmark-menu-split"><button role="menuitem" onClick={()=>void open()}><FolderOpen size={12}/>查看投递</button><button role="menuitem" className="bookmark-menu-cancel" onClick={()=>void cancelPending()}><X size={12}/>放弃投递</button></div>:<button role="menuitem" onClick={()=>void open()}><FolderOpen size={13}/>查看本次投递</button>}<button role="menuitem" onClick={()=>void invoke('dropzone_hide').catch(e=>setError(readable(e)))}><EyeOff size={13}/>隐藏此书签</button></div>):fixedCanvas?<div className="bookmark-card-body">
    <div className="bookmark-card-top">
     <strong title={p?.name}>{p?.name||'方案已删除'}</strong>
     <div className="bookmark-quick-icons">
      {switchable.length>0&&!pending&&<button type="button" title="快速切换方案" aria-label="快速切换方案" onClick={e=>{e.stopPropagation();setMenu(true);setMenuMode('profile');}}><ArrowLeftRight size={12}/></button>}
      <button type="button" title="书签设置" aria-label="书签设置" onClick={e=>{e.stopPropagation();void invoke('desktop_action',{action:'bookmarks'}).catch(err=>setError(readable(err)));}}><Settings2 size={12}/></button>
      <button type="button" title="隐藏此书签" aria-label="隐藏此书签" onClick={e=>{e.stopPropagation();void invoke('dropzone_hide').catch(err=>setError(readable(err)));}}><EyeOff size={12}/></button>
     </div>
    </div>
    <button className="bookmark-drop-well" onClick={()=>void open()} aria-label={unavailable?'管理不可用方案':'查看本次投递'}>
     <span className="bookmark-prompt">{unavailable||(dragging?'松开立即生成预览':working?'正在准备预览…':b?.state==='authorization'?'需要只读授权':b?.state==='ready'?b.attentionCount?'预览需处理 · 点击查看':'预览已生成 · 点击查看':'拖入文件或文件夹')}</span>
     <span className={`bookmark-status ${error?'is-error':''}`} role={error?'alert':'status'} title={error||b?.message}><ArrowDownToLine size={12}/><span>{error||unavailable&&'点击重新绑定或管理方案'||(b?.state==='ready'?b.attentionCount?`${b.attentionCount} 项受阻或冲突 · 查看原因`:`${b.count} 项 · 执行仍需确认`:b?.state==='authorization'?'点击主窗口确认只读访问':'仅生成预览，执行仍需确认')}</span></span>
    </button>
   </div>:<button className="bookmark-content" onClick={()=>void open()} aria-label={unavailable?'管理不可用方案':'查看本次投递'}><strong title={p?.name}>{p?.name||'方案已删除'}</strong><span className="bookmark-prompt">{unavailable||(dragging?'松开生成预览':working?'正在准备预览':b?.state==='authorization'?'需要只读授权':b?.state==='ready'?b.attentionCount?'预览需处理 · 点击查看':'预览已生成 · 点击查看':'拖入文件或文件夹')}</span><span className={`bookmark-status ${error?'is-error':''}`} role={error?'alert':'status'} title={error||b?.message}><ArrowDownToLine size={11}/><span>{error||unavailable&&'点击重新绑定或管理方案'||(b?.state==='ready'?b.attentionCount?`${b.attentionCount} 项受阻或冲突 · 查看原因`:`${b.count} 项 · 执行仍需确认`:b?.state==='authorization'?'点击主窗口确认只读访问':'仅生成预览，执行仍需确认')}</span></span></button>}
  </div>}
 </div>;
 return fixedCanvas?<div className={`dropzone-stage edge-${b?.edge||'right'}`}>{card}</div>:card;
}

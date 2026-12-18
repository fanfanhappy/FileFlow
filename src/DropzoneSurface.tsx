import {useEffect,useRef,useState,type CSSProperties,type PointerEvent as ReactPointerEvent} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {ArrowDownToLine,Bookmark as BookmarkIcon,Check,AlertCircle,LoaderCircle,Settings2,EyeOff,FolderOpen,ArrowLeftRight,X,ChevronLeft,Zap,Undo2,Play} from 'lucide-react';
import './dropzone.css';
export type BookmarkConfig={id:string;profileId:string|null;shortName:string;monitor:string|null;edge:'left'|'right'|'top';color:'blue'|'mint'|'amber'|'violet';position:number;visible:boolean;size?:string;autoExecute?:boolean};
export type BookmarkStatus=BookmarkConfig&{expanded:boolean;state:string;message:string;count:number;requestId:string|null;unread:boolean;attentionCount?:number;readyCount?:number;quickSummary?:string;canQuickExecute?:boolean;canUndo?:boolean;effectiveSize?:string;layoutNote?:string;actualMonitor?:string};
export type DropzoneStatus={visible:boolean;profileId:string|null;profiles:{id:string;name:string;enabled:boolean}[];state:string;message:string;count:number;requestId:string|null;bookmarkId?:string;bookmarks?:BookmarkStatus[];monitors?:string[]};
export const bookmarkColors=[['blue','蓝色'],['mint','青绿'],['amber','琥珀'],['violet','紫色']] as const;
export function bookmarkScalePercent(size?:string):number{
 if(!size||size==='standard')return 100;
 if(size==='compact')return 85;
 if(size==='large')return 125;
 if(size.startsWith('scale:')){const n=Number(size.slice(6));if(Number.isFinite(n))return Math.max(80,Math.min(140,Math.round(n)));}
 return 100;
}
export function bookmarkSizeToken(pct:number):string{
 const clamped=Math.max(80,Math.min(140,Math.round(pct)));
 if(clamped===85)return 'compact';
 if(clamped===100)return 'standard';
 if(clamped===125)return 'large';
 return `scale:${clamped}`;
}
export function bookmarkItems(s:DropzoneStatus):BookmarkStatus[]{return s.bookmarks||[{id:'1',profileId:s.profileId,shortName:'',monitor:null,edge:'right',color:'blue',position:24,visible:true,expanded:false,state:s.state,message:s.message,count:s.count,requestId:s.requestId,unread:false}];}
export function bookmarkConfig(b:BookmarkConfig):BookmarkConfig {const {id,profileId,shortName,monitor,edge,color,position,visible}=b;return{id,profileId,shortName,monitor,edge,color,position,visible,size:b.size||'standard',autoExecute:!!b.autoExecute};}
function readable(e:unknown){return String(e).replace(/^Error:\s*/,'');}
export function DropzoneSurface(){
 const fixedCanvas=(window as Window&{__FILEFLOW_DROPZONE_CANVAS__?:string}).__FILEFLOW_DROPZONE_CANVAS__==='fixed';
 useEffect(()=>{
  const applyFromStorage=()=>{
   try{
    const mode=window.localStorage.getItem('fileflow.themeMode')||'light';
    const resolved=mode==='system'?(window.matchMedia?.('(prefers-color-scheme: dark)').matches?'dark':'light'):mode==='dark'?'dark':'light';
    document.documentElement.dataset.theme=resolved;
   }catch{/* ignore */}
  };
  applyFromStorage();
  const onStorage=(e:StorageEvent)=>{if(!e.key||e.key==='fileflow.themeMode')applyFromStorage();};
  window.addEventListener('storage',onStorage);
  let live=true,stop:(()=>void)|undefined;
  void listen<string>('fileflow:theme-changed',e=>{if(live&&(e.payload==='dark'||e.payload==='light'))document.documentElement.dataset.theme=e.payload;}).then(fn=>{if(live)stop=fn;else fn();}).catch(()=>{});
  return()=>{live=false;window.removeEventListener('storage',onStorage);stop?.();};
 },[]);
 const [status,setStatus]=useState<DropzoneStatus|null>(null),[expanded,setExpanded]=useState(false),[collapsing,setCollapsing]=useState(false),[dragging,setDragging]=useState(false),[error,setError]=useState(''),[menu,setMenu]=useState(false),[menuMode,setMenuMode]=useState<'main'|'profile'>('main'),[actionBusy,setActionBusy]=useState<'exec'|'undo'|null>(null),[liveScale,setLiveScale]=useState<number|null>(null),[scaling,setScaling]=useState(false);
 const timer=useRef<ReturnType<typeof setTimeout>|null>(null),collapseTimer=useRef<ReturnType<typeof setTimeout>|null>(null),scaleIdleTimer=useRef<ReturnType<typeof setTimeout>|null>(null),alive=useRef(true),wanted=useRef(false),queue=useRef(Promise.resolve()),drag=useRef(false),justDraggedUntil=useRef(0),hold=useRef(0),inside=useRef(false),edgeRef=useRef<'left'|'right'|'top'>('right');
 const dragStart=useRef<{x:number;y:number;moved:boolean}|null>(null);
 function clearTimer(){if(timer.current)clearTimeout(timer.current);timer.current=null;if(collapseTimer.current)clearTimeout(collapseTimer.current);collapseTimer.current=null;}
 function applyStatus(s:DropzoneStatus){setStatus(s);const bookmark=bookmarkItems(s).find(b=>b.id===(s.bookmarkId||'1'));if(bookmark){edgeRef.current=bookmark.edge;if((bookmark.state==='ready'&&bookmark.canQuickExecute)||bookmark.state==='done'){if(Date.now()<hold.current+1500){hold.current=Math.max(hold.current,Date.now()+(bookmark.state==='done'?4800:6000));}}if(bookmark.expanded){setCollapsing(false);setExpanded(true);wanted.current=true;}else if(Date.now()>=hold.current&&!drag.current){setExpanded(false);wanted.current=false;}}}
 function expand(value:boolean){
  clearTimer();
  if(value)setCollapsing(false);
  if(fixedCanvas){
   if(wanted.current===value){setExpanded(value);return;}
   wanted.current=value;
   const requested=value;
   if(!value)setExpanded(false);
   queue.current=queue.current.catch(()=>{}).then(async()=>{
    if(!alive.current)return;
    await invoke<DropzoneStatus|undefined>('dropzone_expand',{expanded:requested});
   }).catch(e=>{if(alive.current)setError(readable(e));});
   if(value)requestAnimationFrame(()=>{if(alive.current&&wanted.current)setExpanded(true);});
   return;
  }
  if(wanted.current===value)return;wanted.current=value;const requested=value;
  queue.current=queue.current.catch(()=>{}).then(async()=>{if(!alive.current)return;const next=await invoke<DropzoneStatus|undefined>('dropzone_expand',{expanded:requested});if(alive.current){if(next)applyStatus(next);else{if(!requested)setCollapsing(false);setExpanded(requested);}}}).catch(e=>{if(alive.current){setCollapsing(false);setError(readable(e));void invoke<DropzoneStatus>('dropzone_status').then(s=>{if(alive.current)applyStatus(s);}).catch(()=>{});}});
 }
 function laterCollapse(delay=fixedCanvas?320:480){
  clearTimer();
  timer.current=setTimeout(()=>{
   if(Date.now()<hold.current){laterCollapse(hold.current-Date.now());return;}
   if(!inside.current&&!drag.current){
    setMenu(false);setMenuMode('main');
    if(fixedCanvas){
     setExpanded(false);
     collapseTimer.current=setTimeout(()=>{if(!inside.current&&!drag.current)expand(false);},250);
    }else if(wanted.current){
     setCollapsing(true);
     collapseTimer.current=setTimeout(()=>{if(!inside.current&&!drag.current)expand(false);else setCollapsing(false);},140);
    }else expand(false);
   }
  },delay);
 }
 function enter(){inside.current=true;clearTimer();setCollapsing(false);if(!expanded)timer.current=setTimeout(()=>expand(true),fixedCanvas?140:110);}
 function leave(){inside.current=false;laterCollapse();}
 useEffect(()=>{let live=true;alive.current=true;document.documentElement.dataset.surface='dropzone';if(fixedCanvas)document.documentElement.dataset.canvas='fixed';const stops:(()=>void)[]=[];
  if(!fixedCanvas){
   const resize=()=>{const value=edgeRef.current==='top'?window.innerHeight>60:window.innerWidth>120;setExpanded(value);wanted.current=value;};window.addEventListener('resize',resize);stops.push(()=>window.removeEventListener('resize',resize));
  }
  const update=()=>void invoke<DropzoneStatus>('dropzone_status').then(s=>{if(live){setLiveScale(null);setScaling(false);applyStatus(s);}}).catch(e=>{if(live)setError(readable(e));});update();
  for(const name of ['fileflow:dropzone-changed','fileflow:configuration-changed'])void listen(name,update).then(stop=>live?stops.push(stop):stop());
  void listen<{scale:number|null}>('fileflow:dropzone-scale',e=>{
   if(!live)return;
   const next=e.payload?.scale??null;
   setLiveScale(next);
   setScaling(next!==null);
   if(scaleIdleTimer.current)clearTimeout(scaleIdleTimer.current);
   if(next!==null){scaleIdleTimer.current=setTimeout(()=>{if(live)setScaling(false);},200);}
  }).then(stop=>live?stops.push(stop):stop());
  try{void getCurrentWindow().onDragDropEvent(e=>{if(!live)return;if(e.payload.type==='enter'||e.payload.type==='over'){drag.current=true;setDragging(true);expand(true);}else if(e.payload.type==='leave'){drag.current=false;setDragging(false);laterCollapse();}else if(e.payload.type==='drop'){drag.current=false;setDragging(false);hold.current=Date.now()+5200;laterCollapse(5200);}}).then(stop=>live?stops.push(stop):stop());}catch{/* Browser presentation uses matching event payloads. */}
  return()=>{live=false;alive.current=false;clearTimer();if(scaleIdleTimer.current)clearTimeout(scaleIdleTimer.current);stops.forEach(stop=>stop());};
 },[fixedCanvas]);
 const b=status?bookmarkItems(status).find(b=>b.id===(status.bookmarkId||'1')):null,p=status?.profiles.find(p=>p.id===b?.profileId),unavailable=!p?'方案已删除':!p.enabled?'方案已停用':'',short=b?.shortName||Array.from(p?.name||'投递').slice(0,2).join(''),working=b?.state==='processing',pending=b?.state==='authorization'||b?.state==='processing';
 const boundOther=new Set((status?bookmarkItems(status):[]).filter(item=>item.id!==b?.id&&item.profileId).map(item=>item.profileId as string));
 const switchable=(status?.profiles||[]).filter(item=>item.enabled&&item.id!==b?.profileId&&!boundOther.has(item.id));
 async function open(){setMenu(false);setMenuMode('main');try{if(unavailable)await invoke('desktop_action',{action:'bookmarks'});else await invoke('dropzone_open');}catch(e){setError(readable(e));}}
 async function quickExecute(){if(actionBusy)return;setActionBusy('exec');setError('');try{const next=await invoke<DropzoneStatus>('dropzone_execute');if(alive.current){hold.current=Date.now()+5000;applyStatus(next);laterCollapse(5000);}}catch(e){if(alive.current)setError(readable(e));}finally{if(alive.current)setActionBusy(null);}}
 async function quickUndo(){if(actionBusy)return;setActionBusy('undo');setError('');try{const next=await invoke<DropzoneStatus>('dropzone_undo');if(alive.current){hold.current=Date.now()+2600;applyStatus(next);laterCollapse(2600);}}catch(e){if(alive.current)setError(readable(e));}finally{if(alive.current)setActionBusy(null);}}
 async function cancelPending(){setMenu(false);setMenuMode('main');setError('');try{const next=await invoke<DropzoneStatus>('dropzone_cancel');if(alive.current)applyStatus(next);}catch(e){if(alive.current)setError(readable(e));}}
 async function switchProfile(profileId:string){setMenu(false);setMenuMode('main');setError('');try{const next=await invoke<DropzoneStatus>('dropzone_switch_profile',{profileId});if(alive.current)applyStatus(next);}catch(e){if(alive.current)setError(readable(e));}}
 function context(){expand(true);setMenuMode('main');setMenu(true);}
 function onHandlePointerDown(e:ReactPointerEvent<HTMLButtonElement>){
  if(e.button!==0)return;
  dragStart.current={x:e.screenX,y:e.screenY,moved:false};
  const onMove=(ev:PointerEvent)=>{
   const st=dragStart.current;
   if(!st||st.moved)return;
   const dist=Math.hypot(ev.screenX-st.x,ev.screenY-st.y);
   if(dist>6){
    st.moved=true;
    dragStart.current=null;
    justDraggedUntil.current=Date.now()+600;
    clearTimer();
    window.removeEventListener('pointermove',onMove);
    window.removeEventListener('pointerup',onUp);
    window.removeEventListener('pointercancel',onUp);
    void invoke('dropzone_start_drag').catch(err=>{if(alive.current)setError(readable(err));});
   }
  };
  const onUp=()=>{
   window.removeEventListener('pointermove',onMove);
   window.removeEventListener('pointerup',onUp);
   window.removeEventListener('pointercancel',onUp);
   if(dragStart.current?.moved)justDraggedUntil.current=Date.now()+350;
   dragStart.current=null;
  };
  window.addEventListener('pointermove',onMove);
  window.addEventListener('pointerup',onUp);
  window.addEventListener('pointercancel',onUp);
 }
 const effectiveSize=b?.effectiveSize||b?.size||'standard';
 const scalePct=bookmarkScalePercent(effectiveSize);
 const scaleFactor=liveScale??(scalePct/100);
 const sizeClass=effectiveSize==='compact'?'size-compact':effectiveSize==='large'?'size-large':'';
 const card=<div style={{'--bm-scale':scaleFactor} as CSSProperties} className={`floating-drop bookmark-surface ${fixedCanvas?'is-fixed-canvas':''} ${scaling?'is-scaling':''} edge-${b?.edge||'right'} tone-${b?.color||'blue'} ${sizeClass} ${expanded?'is-expanded':''} ${collapsing?'is-collapsing':''} ${dragging?'is-dragging':''} ${working||actionBusy?'is-working':''} ${b?.state==='done'?'is-done':''} ${unavailable||error?'has-error':''} ${b?.attentionCount?'needs-attention':''}`}
  onPointerEnter={enter} onPointerLeave={leave} onFocus={()=>{inside.current=true;clearTimer();setCollapsing(false);expand(true);}} onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node|null)){inside.current=false;laterCollapse();}}} onContextMenu={e=>{e.preventDefault();context();}} onKeyDown={e=>{if(e.key==='Escape'){setMenu(false);setMenuMode('main');setCollapsing(false);inside.current=false;expand(false);}if(e.key==='ContextMenu'||(e.shiftKey&&e.key==='F10')){e.preventDefault();context();}}}>
  <button className="bookmark-trigger" aria-label={`投递书签：${p?.name||'方案不可用'}`} title={[p?.name||unavailable,b?.layoutNote,'按住可自由拖动换边或换屏'].filter(Boolean).join(' · ')} onPointerDown={onHandlePointerDown} onClick={()=>{if(Date.now()<justDraggedUntil.current||dragStart.current?.moved)return;void open();}}><BookmarkIcon size={fixedCanvas?15:Math.max(12,Math.round(15*scaleFactor))}/><span>{short}</span><i className={`bookmark-dot ${b?.unread?'is-unread':''}`} aria-label={unavailable||error?'不可用':b?.unread?'有待查看结果':'就绪'}>{unavailable||error?<AlertCircle size={9}/>:working?<LoaderCircle size={9}/>:b?.unread?<Check size={9}/>:null}</i></button>
  {(fixedCanvas||expanded)&&<div className="bookmark-detail">
   {menu?(menuMode==='profile'?<div className="bookmark-menu bookmark-menu-profiles" role="menu" aria-label="切换方案"><button role="menuitem" className="bookmark-menu-back" onClick={()=>setMenuMode('main')}><ChevronLeft size={12}/>返回</button><div className="bookmark-profile-list">{switchable.map(item=><button key={item.id} role="menuitem" title={item.name} onClick={()=>void switchProfile(item.id)}><span>{item.name}</span></button>)}</div></div>:<div className="bookmark-menu" role="menu" aria-label="书签操作">{switchable.length>0&&!pending?<div className="bookmark-menu-split"><button role="menuitem" onClick={()=>setMenuMode('profile')}><ArrowLeftRight size={12}/>切换方案</button><button role="menuitem" onClick={()=>void invoke('desktop_action',{action:'bookmarks'}).catch(e=>setError(readable(e)))}><Settings2 size={12}/>设置</button></div>:<button role="menuitem" onClick={()=>void invoke('desktop_action',{action:'bookmarks'}).catch(e=>setError(readable(e)))}><Settings2 size={13}/>方案、外观与位置</button>}{pending?<div className="bookmark-menu-split"><button role="menuitem" onClick={()=>void open()}><FolderOpen size={12}/>查看投递</button><button role="menuitem" className="bookmark-menu-cancel" onClick={()=>void cancelPending()}><X size={12}/>放弃投递</button></div>:<button role="menuitem" onClick={()=>void open()}><FolderOpen size={13}/>查看本次投递</button>}<button role="menuitem" onClick={()=>void invoke('dropzone_hide').catch(e=>setError(readable(e)))}><EyeOff size={13}/>隐藏此书签</button></div>):<div className="bookmark-card-body">
    <div className="bookmark-card-top">
     <div className="bookmark-card-title"><strong title={p?.name}>{p?.name||'方案已删除'}</strong>{b?.autoExecute&&<span className="bookmark-auto-pill" title="已开启「松手即整理」模式（遇冲突/只读/超量自动暂停）"><Zap size={10}/></span>}</div>
     <div className="bookmark-quick-icons">
      {switchable.length>0&&!pending&&<button type="button" title="快速切换方案" aria-label="快速切换方案" onClick={e=>{e.stopPropagation();setMenu(true);setMenuMode('profile');}}><ArrowLeftRight size={12}/></button>}
      <button type="button" title="书签设置" aria-label="书签设置" onClick={e=>{e.stopPropagation();void invoke('desktop_action',{action:'bookmarks'}).catch(err=>setError(readable(err)));}}><Settings2 size={12}/></button>
      <button type="button" title="隐藏此书签" aria-label="隐藏此书签" onClick={e=>{e.stopPropagation();void invoke('dropzone_hide').catch(err=>setError(readable(err)));}}><EyeOff size={12}/></button>
     </div>
    </div>
    {!unavailable&&!error&&!dragging&&b?.state==='ready'&&b.canQuickExecute?<div className="bookmark-action-panel">
     <span className="bookmark-action-summary" title={b.quickSummary||b.message}>{b.quickSummary||`${b.readyCount||b.count} 项就绪`}</span>
     <div className="bookmark-inline-btns">
      <button type="button" className="bm-btn-primary" disabled={!!actionBusy} onClick={e=>{e.stopPropagation();void quickExecute();}}>{actionBusy==='exec'?<><LoaderCircle size={11} className="bm-spin"/>执行中…</>:<><Play size={11}/>立即执行</>}</button>
      <button type="button" className="bm-btn-ghost" disabled={!!actionBusy} onClick={e=>{e.stopPropagation();void open();}}>核对</button>
     </div>
    </div>:!unavailable&&!error&&!dragging&&b?.state==='done'?<div className="bookmark-action-panel is-done">
     <span className="bookmark-action-summary is-done" title={b.message}><Check size={12}/>{b.message||`已整理 ${b.count} 项`}</span>
     <div className="bookmark-inline-btns">
      {b.canUndo&&<button type="button" className="bm-btn-undo" disabled={!!actionBusy} onClick={e=>{e.stopPropagation();void quickUndo();}}>{actionBusy==='undo'?<><LoaderCircle size={11} className="bm-spin"/>撤销中…</>:<><Undo2 size={11}/>撤销</>}</button>}
      <button type="button" className="bm-btn-ghost" disabled={!!actionBusy} onClick={e=>{e.stopPropagation();void open();}}>查看历史</button>
     </div>
    </div>:<button className="bookmark-drop-well" onClick={()=>void open()} aria-label={unavailable?'管理不可用方案':'查看本次投递'}>
     <span className="bookmark-prompt">{unavailable||(dragging?(b?.autoExecute?'松开立即自动整理':'松开准备整理'):working?'正在分析文件…':b?.state==='authorization'?'需要只读授权':b?.state==='ready'?b.attentionCount?'预览需处理 · 点击查看':'预览已生成 · 点击查看':'拖入文件或文件夹')}</span>
     <span className={`bookmark-status ${error?'is-error':''}`} role={error?'alert':'status'} title={error||b?.message}><ArrowDownToLine size={12}/><span>{error||unavailable&&'点击重新绑定或管理方案'||(b?.state==='ready'?b.attentionCount?`${b.attentionCount} 项受阻或冲突 · 查看原因`:b.message||`${b.count} 项 · 点击查看`:b?.state==='authorization'?'点击主窗口确认只读访问':b?.autoExecute?'松手即自动整理 · 冲突自动暂停':'拖入后抽屉内一键确认')}</span></span>
    </button>}
   </div>}
  </div>}
 </div>;
 return fixedCanvas?<div className={`dropzone-stage edge-${b?.edge||'right'}`}>{card}</div>:card;
}

import {useEffect,useState} from 'react';
import {isTauri} from '@tauri-apps/api/core';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {Minus,Square,Copy,X} from 'lucide-react';

function isDesktopWindow(){
 return isTauri()&&Boolean((window as unknown as {__TAURI_INTERNALS__?:{metadata?:unknown}}).__TAURI_INTERNALS__?.metadata);
}

export function WindowControls({onClose}:{onClose:()=>void}){
 const [maximized,setMaximized]=useState(false);

 useEffect(()=>{
  if(!isDesktopWindow())return;
  const win=getCurrentWindow();
  let live=true;
  let stop:(()=>void)|undefined;
  const sync=()=>{void win.isMaximized().then(v=>{if(live)setMaximized(v);}).catch(()=>{});};
  sync();
  void win.onResized(()=>sync()).then(fn=>{if(live)stop=fn;else fn();}).catch(()=>{});
  return()=>{live=false;stop?.();};
 },[]);

 async function minimize(){
  if(!isDesktopWindow())return;
  try{await getCurrentWindow().minimize();}catch{}
 }

 async function toggleMaximize(){
  if(!isDesktopWindow())return;
  try{
   const win=getCurrentWindow();
   await win.toggleMaximize();
   setMaximized(await win.isMaximized());
  }catch{}
 }

 return <div className="lh-win-controls" aria-label="窗口控制">
  <button type="button" className="lh-win-btn" aria-label="最小化" title="最小化" onClick={()=>void minimize()}><Minus size={14} strokeWidth={1.75}/></button>
  <button type="button" className="lh-win-btn" aria-label={maximized?'向下还原':'最大化'} title={maximized?'向下还原':'最大化'} onClick={()=>void toggleMaximize()}>{maximized?<Copy size={11} strokeWidth={1.85}/>:<Square size={11} strokeWidth={1.85}/>}</button>
  <button type="button" className="lh-win-btn is-close" aria-label="关闭窗口" title="关闭" onClick={onClose}><X size={14} strokeWidth={1.75}/></button>
 </div>;
}

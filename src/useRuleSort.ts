import {useEffect,useRef,useState,type PointerEvent as ReactPointerEvent} from 'react';

type Position={source:string;target:string;side:'before'|'after';x:number;y:number};
/** Internal pointer sorting deliberately avoids HTML5/OLE drag and drop. */
export function useRuleSort(ids:string[],enabled:boolean,context:string,onDrop:(source:string,target:string,side:'before'|'after')=>void){
 const [drag,setDrag]=useState<Position|null>(null);
 const cancel=useRef<()=>void>(()=>{}),latest=useRef({ids,enabled,onDrop});
 latest.current={ids,enabled,onDrop};
 const key=ids.join('|');
 useEffect(()=>()=>cancel.current(),[key,enabled,context]);
 function begin(e:ReactPointerEvent<HTMLButtonElement>,source:string){
  if(e.button!==0||!e.isPrimary||!latest.current.enabled)return;
  cancel.current();e.preventDefault();e.stopPropagation();
  const handle=e.currentTarget,list=handle.closest('.rules-grid-scroll') as HTMLElement|null;
  if(!list)return;
  handle.focus({preventScroll:true});
  const pointerId=e.pointerId,startX=e.clientX,startY=e.clientY;
  let x=startX,y=startY,started=false,position:Position|null=null,frame=0;
  try{handle.setPointerCapture(pointerId);}catch{/* Window listeners still finish the gesture. */}
  function locate(){
   const row=document.elementFromPoint(x,y)?.closest<HTMLElement>('[data-rule-id]');
   const target=row?.dataset.ruleId;
   if(!row||!list!.contains(row)||!target||!latest.current.ids.includes(target)||target===source){position=null;setDrag({source,target:'',side:'before',x,y});return;}
   const rect=row.getBoundingClientRect();
   position={source,target,side:y<rect.top+rect.height/2?'before':'after',x,y};setDrag(position);
  }
  function tick(){
   if(started){const r=list!.getBoundingClientRect();if(x>=r.left&&x<=r.right&&y>=r.top&&y<=r.bottom){const speed=y<r.top+36?-Math.ceil((r.top+36-y)/3):y>r.bottom-36?Math.ceil((y-r.bottom+36)/3):0;if(speed){list!.scrollTop+=speed;locate();}}}
   frame=requestAnimationFrame(tick);
  }
  function cleanup(){
   window.removeEventListener('pointermove',move);window.removeEventListener('pointerup',up);window.removeEventListener('pointercancel',abort);window.removeEventListener('keydown',keyDown,true);window.removeEventListener('blur',abort);
   cancelAnimationFrame(frame);document.documentElement.classList.remove('rule-pointer-sorting');
   try{if(handle.hasPointerCapture(pointerId))handle.releasePointerCapture(pointerId);}catch{/* Removed handle. */}
   setDrag(null);cancel.current=()=>{};
  }
  function move(event:PointerEvent){if(event.pointerId!==pointerId)return;x=event.clientX;y=event.clientY;if(!started&&Math.hypot(x-startX,y-startY)<5)return;event.preventDefault();if(!started){started=true;document.documentElement.classList.add('rule-pointer-sorting');frame=requestAnimationFrame(tick);}locate();}
  function up(event:PointerEvent){if(event.pointerId!==pointerId)return;const drop=position;cleanup();if(started&&drop&&latest.current.enabled)latest.current.onDrop(source,drop.target,drop.side);}
  function abort(){cleanup();}
  function keyDown(event:KeyboardEvent){if(event.key==='Escape'){event.preventDefault();event.stopPropagation();cleanup();}}
  cancel.current=cleanup;
  window.addEventListener('pointermove',move,{passive:false});window.addEventListener('pointerup',up);window.addEventListener('pointercancel',abort);window.addEventListener('keydown',keyDown,true);window.addEventListener('blur',abort);
 }
 return {drag,begin};
}

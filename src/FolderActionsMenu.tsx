import {useEffect,useLayoutEffect,useRef} from 'react';
import {createPortal} from 'react-dom';
import {FolderX} from 'lucide-react';

export type FolderActionsAnchor={rootId:string;x:number;y:number;align:'start'|'end';trigger:HTMLElement};

// Render outside the sidebar's scrolling/clipping container; both entry points
// use the same explicitly bound authorized root ID.
export function FolderActionsMenu({anchor,onClose,onCheckEmptyFolders}:{anchor:FolderActionsAnchor;onClose:()=>void;onCheckEmptyFolders:(rootId:string)=>void}){
 const ref=useRef<HTMLDivElement>(null);
 const item=useRef<HTMLButtonElement>(null);
 useLayoutEffect(()=>{
  const menu=ref.current;if(!menu)return;
  const {width,height}=menu.getBoundingClientRect();const gap=8;
  const left=anchor.align==='end'?anchor.x-width:anchor.x;
  menu.style.left=`${Math.max(gap,Math.min(left,window.innerWidth-width-gap))}px`;
  menu.style.top=`${Math.max(gap,Math.min(anchor.y,window.innerHeight-height-gap))}px`;
  item.current?.focus({preventScroll:true});
 },[anchor]);
 useEffect(()=>{
  const outside=(event:PointerEvent)=>{const target=event.target as Node|null;if(target&&!ref.current?.contains(target)&&!anchor.trigger.contains(target))onClose();};
  const closeOnScroll=(event:Event)=>{if(!(event.target instanceof Node)||!ref.current?.contains(event.target))onClose();};
  const key=(event:KeyboardEvent)=>{
   if(event.key==='Escape'){event.preventDefault();onClose();anchor.trigger.focus({preventScroll:true});}
   else if(event.key==='Tab')onClose();
   else if(['ArrowDown','ArrowUp','Home','End'].includes(event.key)){event.preventDefault();item.current?.focus({preventScroll:true});}
  };
  window.addEventListener('pointerdown',outside);window.addEventListener('scroll',closeOnScroll,true);window.addEventListener('resize',onClose);window.addEventListener('keydown',key);
  return()=>{window.removeEventListener('pointerdown',outside);window.removeEventListener('scroll',closeOnScroll,true);window.removeEventListener('resize',onClose);window.removeEventListener('keydown',key);};
 },[anchor,onClose]);
 return createPortal(<div ref={ref} id="folder-actions-menu" role="menu" aria-label="文件夹操作" className="panel-more-popover lh-folder-actions-menu">
  <button ref={item} type="button" role="menuitem" onClick={()=>{onClose();onCheckEmptyFolders(anchor.rootId);}}><FolderX size={14} aria-hidden="true"/>检查空文件夹</button>
 </div>,document.body);
}

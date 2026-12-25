import {useEffect,useLayoutEffect,useRef,useState} from 'react';
import {ArrowLeft,ArrowRight,Check,Sparkles,X} from 'lucide-react';

export type TourStep={
 id:string;
 act:string;
 page:string;
 selector:string;
 fallbackSelector?:string;
 title:string;
 body:string;
 tip:string;
 prefer?:'bottom'|'top'|'right'|'left';
};

export const tourSteps:TourStep[]=[
 {
  id:'pick-folder',
  act:'第一幕 · 核心闭环',
  page:'scanner',
  selector:'[data-tour="folder-select"]',
  title:'先选一个文件夹',
  body:'在左侧目录栏点选已授权文件夹，或点击「+」添加新目录（建议先拿「下载」或测试目录试手）。',
  tip:'🔒 新目录默认只读授权，绝不改动原文件',
  prefer:'right',
 },
 {
  id:'scan-btn',
  act:'第一幕 · 核心闭环',
  page:'scanner',
  selector:'[data-tour="scan-btn"]',
  fallbackSelector:'[data-tour="nav-scanner"]',
  title:'一键扫描看容量分布',
  body:'点击后几秒看清音乐、图片、视频、文档各自占了多少空间，还能直接定位大文件。',
  tip:'⚡ 仅读取元数据，万级文件也能秒级出彩条',
  prefer:'bottom',
 },
 {
  id:'rules-toolbar',
  act:'第一幕 · 核心闭环',
  page:'rules',
  selector:'[data-tour="rules-toolbar"]',
  title:'定制规则或直接套模板',
  body:'每个文件夹的规则相互独立、互不串台，按顺序自上而下首次命中生效。点「+ 新建规则 ▾」可添加常用积木或套用场景模板，还能点「试跑」先看覆盖率。',
  tip:'💡 内置微信按月归档 / 下载整理 / 发票报销模板',
  prefer:'bottom',
 },
 {
  id:'organizer-toolbar',
  act:'第一幕 · 核心闭环',
  page:'organizer',
  selector:'[data-tour="organizer-toolbar"]',
  title:'先预览核对，再确认执行',
  body:'先点「生成预览」看清每个文件的去向，核对无误并二次勾选确认后才会真正移动。',
  tip:'🛡️ 预览 0 风险；只读目录可一键解锁写入',
  prefer:'bottom',
 },
 {
  id:'nav-monitor',
  act:'第二幕 · 进阶效率',
  page:'organizer',
  selector:'[data-tour="nav-monitor"]',
  title:'高频目录自动托管',
  body:'把下载目录或微信文件夹加进监控，新文件下载稳定后自动生成待办或归档。',
  tip:'🕒 最小化到托盘静默守候，不打断日常工作',
  prefer:'right',
 },
 {
  id:'nav-duplicates',
  act:'第二幕 · 进阶效率',
  page:'organizer',
  selector:'[data-tour="nav-duplicates"]',
  title:'揪出完全相同的重复副本',
  body:'点击顶部「查重」标签，按文件内容（SHA-256）精准查重，快速清理被重复文件占用的磁盘空间。',
  tip:'📦 仅隔离选中的副本、保留原件，不直接永久删除',
  prefer:'bottom',
 },
 {
  id:'nav-settings',
  act:'第二幕 · 进阶效率',
  page:'organizer',
  selector:'[data-tour="nav-settings"]',
  title:'安装 Windows 右键快捷入口',
  body:'在「系统右键与入口」可一键安装资源管理器右键菜单与「发送到」，选中文件右键即可直接预览整理。',
  tip:'✨ 也可直接把文件拖进主窗口快速生成整理预览',
  prefer:'right',
 },
 {
  id:'nav-history',
  act:'第三幕 · 安全兜底',
  page:'organizer',
  selector:'[data-tour="nav-history"]',
  title:'整理错了？随时一键撤销',
  body:'每次整理都有完整日志，点进「历史与恢复」即可一键安全还原；左下角「?」随时可重看本指引。',
  tip:'↩️ 事务日志撤销 + 覆盖备份 + 回收暂存三重保护',
  prefer:'right',
 },
];

type Rect={left:number;top:number;width:number;height:number};
type Side='bottom'|'top'|'right'|'left';

function measureSelector(selector:string):Rect|null{
 const nodes=Array.from(document.querySelectorAll(selector));
 let minX=Infinity,minY=Infinity,maxX=-Infinity,maxY=-Infinity;
 for(const node of nodes){
  const r=node.getBoundingClientRect();
  if(r.width<=0||r.height<=0)continue;
  minX=Math.min(minX,r.left);
  minY=Math.min(minY,r.top);
  maxX=Math.max(maxX,r.right);
  maxY=Math.max(maxY,r.bottom);
 }
 if(!Number.isFinite(minX))return null;
 const pad=6;
 return {
  left:Math.max(4,minX-pad),
  top:Math.max(4,minY-pad),
  width:maxX-minX+pad*2,
  height:maxY-minY+pad*2,
 };
}

export function SpotlightTour({
 open,
 page,
 onNavigate,
 onClose,
}:{
 open:boolean;
 page:string;
 onNavigate:(page:string)=>void;
 onClose:()=>void;
}){
 const [index,setIndex]=useState(0);
 const [rect,setRect]=useState<Rect|null>(null);
 const [cardSize,setCardSize]=useState<{w:number;h:number}>({w:330,h:210});
 const cardRef=useRef<HTMLDivElement|null>(null);
 const previousFocusRef=useRef<HTMLElement|null>(null);
 const step=tourSteps[index]||tourSteps[0];

 useEffect(()=>{
  if(open){
   previousFocusRef.current=document.activeElement instanceof HTMLElement?document.activeElement:null;
   setIndex(0);
   const id=requestAnimationFrame(()=>{
    const target=cardRef.current?.querySelector<HTMLElement>('.tour-btn-next, button:not([disabled])');
    target?.focus();
   });
   return()=>cancelAnimationFrame(id);
  }
  const prev=previousFocusRef.current;
  previousFocusRef.current=null;
  if(prev&&document.contains(prev))prev.focus();
 },[open]);

 useEffect(()=>{
  if(!open)return;
  if(cardRef.current&&!cardRef.current.contains(document.activeElement)){
   const target=cardRef.current.querySelector<HTMLElement>('.tour-btn-next, button:not([disabled])');
   target?.focus();
  }
 },[open,index]);

 useEffect(()=>{
  if(!open)return;
  if(step.page&&page!==step.page){
   onNavigate(step.page);
  }
 },[open,index,step.page]);

 useLayoutEffect(()=>{
  if(!open)return;
  const update=()=>{
   const found=measureSelector(step.selector)||(step.fallbackSelector?measureSelector(step.fallbackSelector):null);
   setRect(found);
   if(cardRef.current){
    const cr=cardRef.current.getBoundingClientRect();
    if(cr.width>0&&cr.height>0)setCardSize({w:cr.width,h:cr.height});
   }
  };
  update();
  const raf=requestAnimationFrame(update);
  const timer=setTimeout(update,90);
  window.addEventListener('resize',update);
  return()=>{cancelAnimationFrame(raf);clearTimeout(timer);window.removeEventListener('resize',update);};
 },[open,index,page,step.selector]);

 useEffect(()=>{
  if(!open)return;
  const onKey=(e:KeyboardEvent)=>{
   const inCard=!!(cardRef.current&&cardRef.current.contains(document.activeElement));
   if(e.key==='Escape'){e.preventDefault();onClose();}
   else if(e.key==='Tab'&&cardRef.current){
    const focusables=Array.from(cardRef.current.querySelectorAll<HTMLElement>('button:not([disabled]), [tabindex]:not([tabindex="-1"])'));
    if(!focusables.length)return;
    const first=focusables[0],last=focusables[focusables.length-1];
    if(e.shiftKey&&(!inCard||document.activeElement===first)){e.preventDefault();last.focus();}
    else if(!e.shiftKey&&(!inCard||document.activeElement===last)){e.preventDefault();first.focus();}
   }else if(e.key===' '&&!inCard){
    e.preventDefault();
   }else if(e.key==='ArrowRight'||(e.key==='Enter'&&!(inCard&&document.activeElement instanceof HTMLButtonElement))){
    e.preventDefault();
    if(index>=tourSteps.length-1)onClose();
    else setIndex(i=>i+1);
   }else if(e.key==='ArrowLeft'){
    e.preventDefault();
    if(index>0)setIndex(i=>i-1);
   }
  };
  window.addEventListener('keydown',onKey);
  return()=>window.removeEventListener('keydown',onKey);
 },[open,index,onClose]);

 if(!open)return null;

 const vw=window.innerWidth;
 const vh=window.innerHeight;
 const gap=14;
 const margin=12;
 const cw=Math.min(cardSize.w||330,vw-margin*2);
 const ch=cardSize.h||210;

 let side:Side=step.prefer||'bottom';
 let cardLeft=(vw-cw)/2;
 let cardTop=(vh-ch)/2;
 let arrowOffset=cw/2;

 if(rect){
  const cx=rect.left+rect.width/2;
  const cy=rect.top+rect.height/2;
  const spaceRight=vw-(rect.left+rect.width);
  const spaceLeft=rect.left;
  const spaceBottom=vh-(rect.top+rect.height);
  const spaceTop=rect.top;

  const fits=(s:Side)=>
   s==='right'?spaceRight>=cw+gap+margin:
   s==='left'?spaceLeft>=cw+gap+margin:
   s==='bottom'?spaceBottom>=ch+gap+margin:
   spaceTop>=ch+gap+margin;

  const order:Side[]=[side,'bottom','right','top','left'];
  side=order.find(fits)||side;

  if(side==='right'){
   cardLeft=Math.min(vw-cw-margin,rect.left+rect.width+gap);
   cardTop=Math.max(margin,Math.min(vh-ch-margin,cy-ch/2));
   arrowOffset=Math.max(22,Math.min(ch-22,cy-cardTop));
  }else if(side==='left'){
   cardLeft=Math.max(margin,rect.left-cw-gap);
   cardTop=Math.max(margin,Math.min(vh-ch-margin,cy-ch/2));
   arrowOffset=Math.max(22,Math.min(ch-22,cy-cardTop));
  }else if(side==='top'){
   cardTop=Math.max(margin,rect.top-ch-gap);
   cardLeft=Math.max(margin,Math.min(vw-cw-margin,cx-cw/2));
   arrowOffset=Math.max(24,Math.min(cw-24,cx-cardLeft));
  }else{
   cardTop=Math.min(vh-ch-margin,rect.top+rect.height+gap);
   cardLeft=Math.max(margin,Math.min(vw-cw-margin,cx-cw/2));
   arrowOffset=Math.max(24,Math.min(cw-24,cx-cardLeft));
  }
 }

 const isLast=index===tourSteps.length-1;

 return <div className="tour-layer" role="dialog" aria-modal="true" aria-label={`新手引导第 ${index+1} 步：${step.title}`}>
  <div className="tour-click-shield"/>
  {rect?<div className="tour-spotlight" style={{left:rect.left,top:rect.top,width:rect.width,height:rect.height}}/>:<div className="tour-backdrop-full"/>}
  <div ref={cardRef} className={`tour-popover side-${side}`} style={{left:cardLeft,top:cardTop}}>
   {rect&&<span className="tour-arrow" style={side==='left'||side==='right'?{top:arrowOffset}:{left:arrowOffset}}/>}
   <div className="tour-popover-head">
    <span className="tour-act"><Sparkles size={12}/>{step.act}</span>
    <span className="tour-counter">{index+1} / {tourSteps.length}</span>
    <button type="button" className="tour-close" aria-label="关闭指引" onClick={onClose}><X size={14}/></button>
   </div>
   <div className="tour-dots" aria-hidden="true">{tourSteps.map((s,i)=><i key={s.id} className={i===index?'is-current':i<index?'is-done':''}/>)}</div>
   <h3 className="tour-title">{step.title}</h3>
   <p className="tour-body">{step.body}</p>
   <div className="tour-tip">{step.tip}</div>
   <div className="tour-footer">
    <button type="button" className="tour-skip" onClick={onClose}>跳过指引</button>
    <div className="tour-nav">
     {index>0&&<button type="button" className="tour-btn-prev" onClick={()=>setIndex(i=>i-1)}><ArrowLeft size={13}/>上一步</button>}
     <button type="button" className="tour-btn-next" onClick={()=>{if(isLast)onClose();else setIndex(i=>i+1);}}>
      {isLast?<><Check size={14}/>开始使用</>:<>下一步<ArrowRight size={13}/></>}
     </button>
    </div>
   </div>
  </div>
 </div>;
}

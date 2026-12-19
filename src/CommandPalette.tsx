import {useEffect,useMemo,useRef,useState} from 'react';
import {Command,Folder,ListFilter,Moon,Play,Search,Settings,Sparkles,Sun,FolderX,HelpCircle,ArrowRight} from 'lucide-react';
import type {Profile,Root} from './domain';
import {displayPath} from './Presentation';

export type PaletteCommand={
 id:string;
 group:string;
 label:string;
 hint?:string;
 keywords?:string;
 icon?:React.ReactNode;
 disabled?:boolean;
 run:()=>void;
};

export function CommandPalette({open,onClose,onNavigate,roots,rootId,onRootChange,profiles,profileId,onProfileChange,themeMode,resolvedTheme,onToggleTheme,busy=false,onScan,onEmptyFolders,onReplayGuide,onOpenHelp}:{
 open:boolean;
 onClose:()=>void;
 onNavigate:(page:string)=>void;
 roots:Root[];
 rootId:string;
 onRootChange:(id:string)=>void;
 profiles:Profile[];
 profileId:string;
 onProfileChange:(id:string)=>void;
 themeMode:'light'|'dark'|'system';
 resolvedTheme:'light'|'dark';
 onToggleTheme:()=>void;
 busy?:boolean;
 onScan:()=>void;
 onEmptyFolders:()=>void;
 onReplayGuide:()=>void;
 onOpenHelp:()=>void;
}){
 const [query,setQuery]=useState('');
 const [activeIndex,setActiveIndex]=useState(0);
 const dialogRef=useRef<HTMLDialogElement>(null);
 const inputRef=useRef<HTMLInputElement>(null);
 const itemRefs=useRef<(HTMLButtonElement|null)[]>([]);

 useEffect(()=>{
  const dlg=dialogRef.current;
  if(!dlg)return;
  if(open){
   setQuery('');setActiveIndex(0);
   if(!dlg.open)dlg.showModal();
   requestAnimationFrame(()=>inputRef.current?.focus());
  }else if(dlg.open){
   dlg.close();
  }
 },[open]);

 const hasRoot=!!rootId&&roots.some(r=>r.id===rootId);

 const commands=useMemo<PaletteCommand[]>(()=>{
  const list:PaletteCommand[]=[
   {id:'nav-scanner',group:'工作区',label:'文件（目录扫描）',hint:'分析目录与存储空间',keywords:'scan 扫描 文件 目录',icon:<ArrowRight size={14}/>,run:()=>onNavigate('scanner')},
   {id:'nav-rules',group:'工作区',label:'规则流',hint:'编辑分类与重命名规则',keywords:'rules 规则 规则管理 模板',icon:<ListFilter size={14}/>,run:()=>onNavigate('rules')},
   {id:'nav-organizer',group:'工作区',label:'预览（文件整理）',hint:'核对目标并确认执行',keywords:'organizer 预览 整理 文件整理',icon:<ArrowRight size={14}/>,run:()=>onNavigate('organizer')},
   {id:'nav-tasks',group:'工作区',label:'待处理队列',hint:'查看拖入文件与待确认任务',keywords:'tasks 待处理 投递 队列',icon:<ArrowRight size={14}/>,run:()=>onNavigate('tasks')},
   {id:'nav-monitor',group:'工作区',label:'文件夹监控',hint:'后台稳定检测与自动整理',keywords:'monitor 监控',icon:<ArrowRight size={14}/>,run:()=>onNavigate('monitor')},
   {id:'nav-duplicates',group:'工作区',label:'查重（重复文件）',hint:'SHA-256 查重与安全隔离',keywords:'duplicates 查重 重复',icon:<ArrowRight size={14}/>,run:()=>onNavigate('duplicates')},
   {id:'nav-history',group:'工作区',label:'历史与恢复',hint:'查看操作批次与一键撤销',keywords:'history 历史 历史记录 撤销 undo',icon:<ArrowRight size={14}/>,run:()=>onNavigate('history')},
   {id:'nav-exceptions',group:'工作区',label:'历史与恢复 · 异常中心',hint:'处理失败、冲突与暂停任务',keywords:'exceptions 异常 失败 冲突',icon:<ArrowRight size={14}/>,run:()=>onNavigate('exceptions')},
   {id:'nav-settings',group:'工作区',label:'设置与授权',hint:'目录权限、右键入口、外观与更新',keywords:'settings 设置 授权 右键',icon:<Settings size={14}/>,run:()=>onNavigate('settings')},
   {id:'nav-help',group:'工作区',label:'帮助与快速上手',hint:'场景配方、变量速查与 FAQ',keywords:'help 帮助 faq 文档',icon:<HelpCircle size={14}/>,run:onOpenHelp},
   {id:'act-scan',group:'快捷操作',label:'立即扫描当前目录',hint:hasRoot?(busy?'任务进行中':'F5'):'请先选择授权目录',keywords:'scan refresh 刷新扫描',icon:<Play size={14}/>,disabled:!hasRoot||busy,run:()=>{onScan();}},
   {id:'act-empty',group:'快捷操作',label:'清理空文件夹',hint:hasRoot?(busy?'任务进行中':'仅删除确认后的空目录'):'请先选择授权目录',keywords:'empty clean 空文件夹',icon:<FolderX size={14}/>,disabled:!hasRoot||busy,run:()=>{onEmptyFolders();}},
   {id:'act-theme',group:'快捷操作',label:resolvedTheme==='dark'?'切换为浅色主题':'切换为深色主题',hint:`当前：${themeMode==='system'?`跟随系统（${resolvedTheme==='dark'?'深色':'浅色'}）`:themeMode==='dark'?'深色':'浅色'}`,keywords:'dark light theme 深色 浅色 暗黑',icon:resolvedTheme==='dark'?<Sun size={14}/>:<Moon size={14}/>,run:onToggleTheme},
   {id:'act-guide',group:'快捷操作',label:'重新播放交互式新手引导',hint:'聚光灯分步演示',keywords:'guide tour 引导 新手',icon:<Sparkles size={14}/>,disabled:busy,run:onReplayGuide},
  ];
  for(const r of roots){
   list.push({
    id:`root-${r.id}`,
    group:'切换授权目录',
    label:r.name||displayPath(r.path),
    hint:r.id===rootId?'当前目录':displayPath(r.path),
    keywords:`root directory 目录 ${r.path}`,
    icon:<Folder size={14}/>,
    disabled:busy,
    run:()=>{onRootChange(r.id);},
   });
  }
  for(const p of profiles){
   list.push({
    id:`profile-${p.id}`,
    group:'切换规则方案',
    label:p.name,
    hint:p.id===profileId?'当前方案':p.enabled===false?'已停用':'点击切换',
    keywords:`profile scheme 方案 ${p.name}`,
    icon:<ListFilter size={14}/>,
    disabled:busy,
    run:()=>onProfileChange(p.id),
   });
  }
  return list;
 },[roots,rootId,hasRoot,busy,profiles,profileId,themeMode,resolvedTheme,onNavigate,onRootChange,onProfileChange,onToggleTheme,onScan,onEmptyFolders,onReplayGuide,onOpenHelp]);

 const filtered=useMemo(()=>{
  const q=query.trim().toLowerCase();
  if(!q)return commands;
  return commands.filter(c=>`${c.group} ${c.label} ${c.hint||''} ${c.keywords||''}`.toLowerCase().includes(q));
 },[commands,query]);

 function nextEnabledIndex(start:number,delta:1|-1){
  if(!filtered.length)return 0;
  for(let step=1;step<=filtered.length;step++){
   const idx=(start+delta*step+filtered.length)%filtered.length;
   if(!filtered[idx]?.disabled)return idx;
  }
  return start;
 }

 useEffect(()=>{
  const first=filtered.findIndex(c=>!c.disabled);
  setActiveIndex(first>=0?first:0);
 },[query,filtered.length]);
 useEffect(()=>{
  if(!open)return;
  itemRefs.current[activeIndex]?.scrollIntoView({block:'nearest'});
 },[activeIndex,open,filtered.length]);

 function runItem(item?:PaletteCommand){
  if(!item||item.disabled)return;
  onClose();
  item.run();
 }

 return <dialog ref={dialogRef} className="cmdk-dialog" aria-label="快速命令面板" onCancel={e=>{e.preventDefault();onClose();}} onMouseDown={e=>{if(e.target===dialogRef.current)onClose();}}>
  <div className="cmdk-panel">
   <div className="cmdk-search-row">
    <Search size={16}/>
    <input
     ref={inputRef}
     value={query}
     placeholder="搜索功能、切换目录或方案、切换深色模式…"
     aria-label="搜索命令"
     onChange={e=>setQuery(e.target.value)}
     onKeyDown={e=>{
      if(e.key==='Escape'){e.preventDefault();onClose();}
      else if(e.key==='ArrowDown'){e.preventDefault();setActiveIndex(i=>nextEnabledIndex(i,1));}
      else if(e.key==='ArrowUp'){e.preventDefault();setActiveIndex(i=>nextEnabledIndex(i,-1));}
      else if(e.key==='Enter'){e.preventDefault();runItem(filtered[activeIndex]);}
     }}
    />
    <kbd>ESC</kbd>
   </div>
   <div className="cmdk-list" role="listbox">
    {filtered.length===0&&<div className="cmdk-empty">没有找到匹配的命令</div>}
    {filtered.map((item,idx)=><button
     key={item.id}
     ref={el=>{itemRefs.current[idx]=el;}}
     type="button"
     role="option"
     disabled={item.disabled}
     aria-selected={idx===activeIndex}
     className={`cmdk-item${idx===activeIndex?' is-active':''}${item.disabled?' is-disabled':''}`}
     onMouseEnter={()=>{if(!item.disabled)setActiveIndex(idx);}}
     onClick={()=>runItem(item)}
    >
     <span className="cmdk-item-icon">{item.icon||<Command size={14}/>}</span>
     <span className="cmdk-item-label">{item.label}</span>
     <span className="cmdk-item-group">{item.group}</span>
     {item.hint&&<span className="cmdk-item-hint">{item.hint}</span>}
    </button>)}
   </div>
   <div className="cmdk-footer"><span>↑↓ 选择</span><span>Enter 执行</span><span>Ctrl+K 随时唤起</span></div>
  </div>
 </dialog>;
}

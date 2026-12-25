import {Folder,FolderOpen,Inbox,History,Settings,Settings2,RefreshCw,ShieldCheck,HelpCircle,Search,Plus,Sun,Moon} from 'lucide-react';
import type {AttentionSummary} from './useNavigationStatus';
import type {Root} from './domain';
import {displayPath} from './Presentation';
import type {FolderActionsAnchor} from './FolderActionsMenu';
import './sidebar.css';

const displayCount=(count:number)=>count>999?'999+':String(count);
const rootDisplayName=(r:Root)=>{const clean=displayPath(r.path);return r.name||clean.split(/[\\/]/).filter(Boolean).pop()||clean;};
const rootParentHint=(r:Root)=>{
 const parts=displayPath(r.path).split(/[\\/]+/).filter(Boolean);
 return parts.length>=2?parts[parts.length-2]:'';
};

export function Sidebar({
 busy=false,
 page,
 onNavigate,
 onHelp,
 onCommandPalette,
 pending,
 version,
 attention,
 stale,
 roots=[],
 rootId='',
 onSelectRoot,
 onFolderActions,
 folderActionsRootId,
 onPickFolder,
 onManageDirectories,
 monitoredRootIds,
 resolvedTheme='light',
 onToggleTheme,
}:{
 busy?:boolean;
 page:string;
 onNavigate:(page:string)=>void;
 onHelp?:()=>void;
 onCommandPalette?:()=>void;
 pending:number;
 version:string;
 attention:AttentionSummary|null;
 stale:boolean;
 roots?:Root[];
 rootId?:string;
 onSelectRoot?:(id:string)=>void;
 onFolderActions?:(anchor:FolderActionsAnchor)=>void;
 folderActionsRootId?:string;
 onPickFolder?:()=>void;
 onManageDirectories?:()=>void;
 monitoredRootIds?:Set<string>;
 resolvedTheme?:'light'|'dark';
 onToggleTheme?:()=>void;
}){
 const exceptionDescription=attention?`${attention.total} 个批次需处理，其中 ${attention.urgent} 个存在执行失败或恢复受阻${stale?'；当前显示上次结果，最新状态暂不可用':''}`:'异常状态暂不可用，打开历史记录中的异常中心检查';
 const monitorDescription=attention?attention.monitorAttention?`${attention.monitorAttention} 个运行中的监控需检查目录、权限或处理结果${stale?'；当前显示上次结果':''}`:'运行中的监控暂无需关注提示；主动暂停不作为异常':'监控提示状态暂不可用';
 const isFolderPage=['scanner','rules','organizer','duplicates'].includes(page);
 const nameCounts=new Map<string,number>();
 roots.forEach(r=>{const n=rootDisplayName(r);nameCounts.set(n,(nameCounts.get(n)||0)+1);});

 return <aside className="app-sidebar lh-sidebar">
  <div className="lh-brand-row" data-tauri-drag-region>
   <div className="lh-brand-identity" data-tauri-drag-region>
    <span className="lh-brand-mark" data-tauri-drag-region aria-hidden="true"><FolderOpen size={12} strokeWidth={2.2}/></span>
    <b data-tauri-drag-region>FileFlow</b>
    <span className="lh-brand-ver" data-tauri-drag-region title={`FileFlow ${version}`} aria-label={`版本 ${version}`}>{version.split('.').slice(0,2).join('.')}</span>
   </div>
   {onToggleTheme&&<button type="button" className="lh-icon-btn" title={resolvedTheme==='dark'?'切换为浅色模式':'切换为深色模式'} aria-label={resolvedTheme==='dark'?'切换为浅色模式':'切换为深色模式'} onClick={onToggleTheme}>{resolvedTheme==='dark'?<Sun size={14}/>:<Moon size={14}/>}</button>}
  </div>

  {onCommandPalette&&<button type="button" className="lh-cmdk-btn" onClick={onCommandPalette} title="快速搜索命令或切换目录（Ctrl+K）"><Search size={12}/><span>快速跳转…</span><kbd>Ctrl+K</kbd></button>}

  <div className="lh-sidebar-body">
   <section className="lh-side-section lh-folder-section" data-tour="folder-select" aria-label="文件夹列表">
    <div className="lh-side-heading">
     <span>文件夹</span>
     <span className="lh-side-heading-actions">
      {onManageDirectories&&roots.length>0&&<button type="button" className="lh-side-heading-action" disabled={busy} title="管理授权目录与权限" aria-label="管理授权目录与权限" onClick={onManageDirectories}><Settings2 size={12}/></button>}
      {onPickFolder&&<button type="button" className="lh-side-heading-action" data-tour="folder-pick" disabled={busy} title="添加文件夹" aria-label="添加文件夹" onClick={onPickFolder}><Plus size={13}/></button>}
     </span>
    </div>
    <div className="lh-folder-scroll">
     {roots.length>0?roots.map(r=>{
      const active=isFolderPage&&r.id===rootId;
      const monitored=monitoredRootIds?.has(r.id);
      const label=rootDisplayName(r);
      const dupParent=(nameCounts.get(label)||0)>1?rootParentHint(r):'';
      return <button key={r.id} type="button" className={`lh-side-item${active?' is-active':''}`} title={`${displayPath(r.path)}${r.access==='readWrite'?' · 可读写':' · 只读'}${monitored?' · 监控中':''}${onFolderActions?' · 右键查看操作':''}`} aria-current={active?'location':undefined} aria-haspopup={onFolderActions?'menu':undefined} aria-expanded={onFolderActions?folderActionsRootId===r.id:undefined} onClick={()=>onSelectRoot?.(r.id)} onContextMenu={event=>{if(!onFolderActions)return;event.preventDefault();const rect=event.currentTarget.getBoundingClientRect();onFolderActions({rootId:r.id,x:event.clientX||rect.left+12,y:event.clientY||rect.bottom,align:'start',trigger:event.currentTarget});}} onKeyDown={event=>{if(!onFolderActions||!(event.key==='ContextMenu'||(event.shiftKey&&event.key==='F10')))return;event.preventDefault();const rect=event.currentTarget.getBoundingClientRect();onFolderActions({rootId:r.id,x:rect.left+12,y:rect.bottom,align:'start',trigger:event.currentTarget});}}>
       {active?<FolderOpen size={14} strokeWidth={1.85}/>:<Folder size={14} strokeWidth={1.75}/>}
       <span className="lh-side-item-label">{label}{dupParent&&<em className="lh-side-parent"> · {dupParent}</em>}</span>
       {r.access!=='readWrite'&&<span className="lh-side-meta">只读</span>}{monitored&&<span className="lh-side-dot is-green" title="监控已启用；是否自动整理以监控设置为准"/>}
      </button>;
     }):<button type="button" className="lh-side-empty-btn" disabled={busy} onClick={onPickFolder}><Plus size={13}/><span>添加本地文件夹</span></button>}
    </div>
   </section>

   <div className="lh-side-divider" aria-hidden="true"/>

   <nav className="lh-side-section lh-side-global" aria-label="全局功能">
    <button type="button" data-tour="nav-organizer" className={`lh-side-item${page==='tasks'?' is-active':''}`} aria-current={page==='tasks'?'page':undefined} title={pending>0?`${pending} 项待处理任务`:'查看待处理预览与投递队列'} onClick={()=>onNavigate('tasks')}>
     <Inbox size={14} strokeWidth={1.75}/>
     <span className="lh-side-item-label">待处理队列</span>
     {pending>0&&<span className="lh-side-meta-count" data-testid="pending-count">{displayCount(pending)}</span>}
    </button>
    <button type="button" data-tour="nav-monitor" className={`lh-side-item${page==='monitor'?' is-active':''}`} aria-current={page==='monitor'?'page':undefined} aria-describedby="monitor-nav-description" title={monitorDescription} onClick={()=>onNavigate('monitor')}>
     <RefreshCw size={14} strokeWidth={1.75}/>
     <span className="lh-side-item-label">文件夹监控</span>
     {!!attention?.monitorAttention&&<span className="lh-side-dot is-amber" data-testid="monitor-attention"/>}
    </button>
    <div className={`lh-side-item-row${page==='history'||page==='exceptions'?' is-active':''}`}>
     <button type="button" data-tour="nav-history" className={`lh-side-item${page==='history'||page==='exceptions'?' is-active':''}`} aria-current={page==='history'?'page':undefined} aria-describedby="exception-nav-description" title={exceptionDescription} onClick={()=>onNavigate('history')}>
      <History size={14} strokeWidth={1.75}/>
      <span className="lh-side-item-label">历史与恢复</span>
     </button>
     {!!attention?.total&&<button type="button" className={`lh-side-meta-count lh-side-count-btn${attention.urgent?' is-red':' is-amber'}`} data-testid="exception-count" aria-label={`查看异常中心（${displayCount(attention.total)} 项需关注）`} title="点击直接查看异常中心" onClick={()=>onNavigate('exceptions')}>{displayCount(attention.total)}</button>}
    </div>
   </nav>
  </div>

  <span className="sidebar-description" id="exception-nav-description">{exceptionDescription}</span>
  <span className="sidebar-description" id="monitor-nav-description">{monitorDescription}</span>

  <div className="lh-side-footer">
   <div className="lh-side-footer-row">
    <button type="button" data-tour="nav-settings" className={`lh-side-item${page==='settings'?' is-active':''}`} aria-current={page==='settings'?'page':undefined} onClick={()=>onNavigate('settings')}>
     <Settings size={14} strokeWidth={1.75}/>
     <span className="lh-side-item-label">设置与授权</span>
    </button>
    {onHelp&&<button type="button" data-tour="nav-help" className="lh-icon-btn" title="使用帮助与快速上手" aria-label="帮助与恢复" onClick={onHelp}><HelpCircle size={14}/></button>}
   </div>
   <div className="lh-side-trust"><ShieldCheck size={11}/><span>本地处理 · 明确授权</span></div>
  </div>
 </aside>;
}

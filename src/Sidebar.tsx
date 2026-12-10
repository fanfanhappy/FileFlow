import {Fragment} from 'react';
import {FolderOpen,ScanLine,ListFilter,Copy,Inbox,History,Settings,RefreshCw,ShieldCheck,HelpCircle} from 'lucide-react';
import type {AttentionSummary} from './useNavigationStatus';
import './sidebar.css';

const items=[['scanner',ScanLine,'文件扫描','分析目录与存储空间'],['rules',ListFilter,'规则管理','自定义文件整理规则'],['organizer',FolderOpen,'文件整理','检查整理前后的变化'],['monitor',RefreshCw,'文件夹监控','稳定检测与自动整理'],['tasks',Inbox,'待处理','拖入文件与目录监听'],['duplicates',Copy,'重复文件','内容校验与安全隔离'],['exceptions',ShieldCheck,'异常中心','冲突、失败与暂停任务'],['history',History,'历史记录','扫描记录与操作日志']] as const;
const groupEnds=new Set(['organizer','tasks','duplicates']);
const displayCount=(count:number)=>count>999?'999+':String(count);
export function Sidebar({page,onNavigate,onHelp,pending,version,attention,stale}:{page:string;onNavigate:(page:string)=>void;onHelp?:()=>void;pending:number;version:string;attention:AttentionSummary|null;stale:boolean}){
 const exceptionDescription=attention?`${attention.total} 个批次需处理，其中 ${attention.urgent} 个存在执行失败或恢复受阻${stale?'；当前显示上次结果，最新状态暂不可用':''}`:'异常状态暂不可用，打开异常中心检查';
 const monitorDescription=attention?attention.monitorAttention?`${attention.monitorAttention} 个运行中的监控需检查目录、权限或处理结果${stale?'；当前显示上次结果':''}`:'运行中的监控暂无需关注提示；主动暂停不作为异常':'监控提示状态暂不可用';
 return <aside className="app-sidebar"><div className="brand"><FolderOpen size={22}/><b>FileFlow</b><span title={`FileFlow ${version}`} aria-label={`版本 ${version}`}>{version.split('.').slice(0,2).join('.')}</span></div>
  <nav aria-label="主要功能">{items.map(([key,Icon,label,sub])=><Fragment key={key}><button data-tour={`nav-${key}`} aria-label={`${label} ${sub}`} aria-current={page===key?'page':undefined} aria-describedby={key==='exceptions'?'exception-nav-description':key==='monitor'?'monitor-nav-description':undefined} title={key==='exceptions'?exceptionDescription:key==='monitor'?monitorDescription:key==='tasks'?`${pending} 项待处理`:undefined} className={page===key?'active':''} onClick={()=>onNavigate(key)}>
   <Icon size={18} strokeWidth={1.75} aria-hidden="true"/><span className="nav-copy"><span className="nav-title">{label}
    {key==='tasks'&&pending>0&&<span className="nav-count tone-blue" aria-hidden="true">{displayCount(pending)}</span>}
    {key==='exceptions'&&!!attention?.total&&<span className={`nav-count ${attention.urgent?'tone-red':'tone-amber'}`} data-testid="exception-count" aria-hidden="true">{displayCount(attention.total)}</span>}
    {key==='monitor'&&!!attention?.monitorAttention&&<span className="nav-attention-dot" data-testid="monitor-attention" aria-hidden="true"/>}
   </span><small>{sub}</small></span></button>{groupEnds.has(key)&&<div className="nav-divider" aria-hidden="true"/>}</Fragment>)}</nav>
  <span className="sidebar-description" id="exception-nav-description">{exceptionDescription}</span><span className="sidebar-description" id="monitor-nav-description">{monitorDescription}</span>
  <div className="side-bottom"><div><ShieldCheck size={15}/> 本地处理 · 明确授权</div><div className="side-bottom-actions"><button data-tour="nav-settings" className={page==='settings'?'active':''} aria-current={page==='settings'?'page':undefined} onClick={()=>onNavigate('settings')}><Settings size={17}/> 设置与授权</button>{onHelp&&<button type="button" data-tour="nav-help" className="side-help-btn" title="使用帮助与快速上手" aria-label="帮助与恢复" onClick={onHelp}><HelpCircle size={15}/><span>帮助</span></button>}</div><small>FILEFLOW · LOCAL FILE MANAGER</small></div>
 </aside>;
}

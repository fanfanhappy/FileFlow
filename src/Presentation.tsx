import type {ReactNode} from 'react';
import {Info} from 'lucide-react';
import {actionLabels,stateLabels,type Action} from './domain';

export function stateTone(state:string){
 if(['failed','blocked','error','interrupted'].includes(state))return 'red';
 if(['conflict','paused','expired','partialUndo','review'].includes(state))return 'amber';
 if(['done','completed','undone','retained','enabled'].includes(state))return 'green';
 if(['ready','preview','executing','running','readOnly'].includes(state))return 'blue';
 return 'slate';
}
export function StatusTag({state,label}:{state:string;label?:string}){
 return <span className={`status-tag status-${stateTone(state)}`}><i aria-hidden="true"/>{label||stateLabels[state]||'其他状态'}</span>;
}
export function ActionTag({action}:{action:Action}){
 return <span className={`action-tag action-${action}`}>{actionLabels[action]}</span>;
}
export function DateStamp({timestamp}:{timestamp:number}){
 const date=new Date(timestamp*1000);
 if(Number.isNaN(date.getTime()))return <span className="record-secondary">时间未记录</span>;
 return <time className="date-stamp" dateTime={date.toISOString()}><strong>{date.toLocaleTimeString('zh-CN',{hour12:false})}</strong><small>{date.toLocaleDateString('zh-CN',{year:'numeric',month:'2-digit',day:'2-digit'})}</small></time>;
}
export function displayPath(path=''){
 if(path.startsWith('\\\\?\\UNC\\'))return '\\\\'+path.slice(8);
 return path.startsWith('\\\\?\\')?path.slice(4):path;
}
export function formatRootLabel(
 root:{id:string;name?:string;path:string;access?:string},
 allRoots:{id:string;name?:string;path:string}[],
 opts?:{withAccess?:boolean},
){
 const baseOf=(r:{name?:string;path:string})=>{
  const clean=displayPath(r.path);
  return r.name||clean.split(/[\\/]+/).filter(Boolean).pop()||clean;
 };
 const parentOf=(r:{path:string})=>{
  const parts=displayPath(r.path).split(/[\\/]+/).filter(Boolean);
  return parts.length>=2?parts[parts.length-2]:'';
 };
 const base=baseOf(root);
 const sameName=allRoots.filter(r=>baseOf(r)===base);
 let label=base;
 if(sameName.length>1){
  const parent=parentOf(root);
  if(parent){
   const sameParent=sameName.filter(r=>parentOf(r)===parent);
   label=sameParent.length>1?`${base}（${displayPath(root.path)}）`:`${base} · ${parent}`;
  }else{
   label=`${base}（${displayPath(root.path)}）`;
  }
 }
 if(opts?.withAccess){
  label+=` · ${root.access==='readWrite'?'读写':'只读'}`;
 }
 return label;
}
export function cleanTextPath(text=''){
 return text.replace(/\\\\\?\\UNC\\/g,'\\\\').replace(/\\\\\?\\/g,'');
}
export function humanizeReason(raw=''){
 const cleaned=cleanTextPath(raw).trim();
 if(/os error 32|另一个程序正在使用此文件|进程无法访问/i.test(cleaned)){
  return {summary:'文件正被其他程序占用，请关闭对应软件后重试',detail:cleaned};
 }
 if(/os error 5|拒绝访问|Access is denied/i.test(cleaned)){
  return {summary:'系统拒绝访问该文件，请检查只读属性或权限',detail:cleaned};
 }
 if(/os error 2|找不到指定的文件|系统找不到/i.test(cleaned)){
  return {summary:'文件已不存在、被移走或已重命名',detail:cleaned};
 }
 if(/os error 112|磁盘空间不足/i.test(cleaned)){
  return {summary:'目标磁盘空间不足，请清理空间后重试',detail:cleaned};
 }
 if(/未获写入授权|目录处于只读|只读授权/.test(cleaned)){
  return {summary:'目录当前为只读保护，请授予写入权限后再执行',detail:cleaned.length>48?cleaned:null};
 }
 if(cleaned.length>64){
  const colonIdx=cleaned.indexOf('：');
  if(colonIdx>4&&colonIdx<36)return {summary:cleaned.slice(0,colonIdx),detail:cleaned};
  return {summary:`${cleaned.slice(0,56)}…`,detail:cleaned};
 }
 return {summary:cleaned,detail:null};
}
export function PathLine({value,label}:{value:string;label?:string}){
 if(value.length>100)return <details className="path-line path-disclosure"><summary title={value}>{label&&<small>{label}</small>}{value.slice(0,30)}…{value.slice(-45)}</summary><span>{value}</span></details>;
 return <div className="path-line" title={value}>{label&&<small>{label}</small>}<span>{value||'—'}</span></div>;
}
export function SectionHeading({title,count,description,actions}:{title:string;count?:number;description?:string;actions?:ReactNode}){
 return <div className="surface-heading"><div><h3>{title}{count!==undefined&&<span className="section-count">{count}</span>}</h3>{description&&<p>{description}</p>}</div>{actions}</div>;
}
export function InfoBanner({title,children}:{title:string;children?:ReactNode}){
 return <div className="info-banner"><Info size={17}/><div><strong>{title}</strong>{children&&<p>{children}</p>}</div></div>;
}

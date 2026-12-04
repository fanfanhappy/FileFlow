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

import {useEffect,useRef,useState} from 'react';
import {isTauri} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {version as buildVersion} from '../package.json';
import type {Call} from './domain';
export type AttentionSummary={total:number;urgent:number;monitorAttention:number};
export function useNavigationStatus(call:Call,revision:number){
 const [version,setVersion]=useState(buildVersion),[attention,setAttention]=useState<AttentionSummary|null>(null),[stale,setStale]=useState(false);
 const refreshRef=useRef<()=>void>(()=>{});
 useEffect(()=>{if(!isTauri())return;let live=true;void call<{version:string}>('app_info').then(value=>{if(live&&/^\d+\.\d+\.\d+(?:[-+].*)?$/.test(value.version))setVersion(value.version);}).catch(()=>{});return()=>{live=false;};},[]);
 useEffect(()=>{
  if(!isTauri())return;let live=true,pending=false,rerun=false;const stops:(()=>void)[]=[];
  async function refresh(){if(!live)return;if(pending){rerun=true;return;}pending=true;try{const value=await call<AttentionSummary>('attention_summary');if(!Number.isSafeInteger(value.total)||!Number.isSafeInteger(value.urgent)||!Number.isSafeInteger(value.monitorAttention)||value.total<0||value.urgent<0||value.urgent>value.total||value.monitorAttention<0)throw Error('状态统计无效');if(live){setAttention(value);setStale(false);}}catch{if(live)setStale(true);}finally{pending=false;if(live&&rerun){rerun=false;void refresh();}}}
  refreshRef.current=()=>void refresh();
  void refresh();const timer=setInterval(()=>void refresh(),5000);const focus=()=>void refresh();window.addEventListener('focus',focus);
  for(const event of ['fileflow:queue-updated','fileflow:files-changed','fileflow:configuration-changed'])void listen(event,focus).then(stop=>{if(live)stops.push(stop);else stop();}).catch(()=>{});
  return()=>{live=false;refreshRef.current=()=>{};clearInterval(timer);window.removeEventListener('focus',focus);stops.forEach(stop=>stop());};
 },[]);
 useEffect(()=>{if(revision>0)refreshRef.current();},[revision]);
 return {version,attention,stale};
}

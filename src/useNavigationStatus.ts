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
  if(!isTauri())return;let live=true,pending=false,rerun=false,lastRefresh=0;const stops:(()=>void)[]=[];
  async function refresh(force=true){if(!live)return;if(!force&&Date.now()-lastRefresh<2000)return;if(pending){rerun=true;return;}pending=true;lastRefresh=Date.now();try{const value=await call<AttentionSummary>('attention_summary');if(!Number.isSafeInteger(value.total)||!Number.isSafeInteger(value.urgent)||!Number.isSafeInteger(value.monitorAttention)||value.total<0||value.urgent<0||value.urgent>value.total||value.monitorAttention<0)throw Error('状态统计无效');if(live){setAttention(value);setStale(false);}}catch{if(live)setStale(true);}finally{pending=false;if(live&&rerun){rerun=false;void refresh(true);}}}
  refreshRef.current=()=>void refresh(true);
  void refresh(true);
  const timer=setInterval(()=>{if(!document.hidden)void refresh(true);},30000);
  const onFocus=()=>void refresh(false);
  const onVisibility=()=>{if(!document.hidden)void refresh(false);};
  const onEvent=()=>void refresh(true);
  window.addEventListener('focus',onFocus);
  document.addEventListener('visibilitychange',onVisibility);
  for(const event of ['fileflow:queue-updated','fileflow:files-changed','fileflow:configuration-changed','fileflow:background-changed','fileflow:records-maintained'])void listen(event,onEvent).then(stop=>{if(live)stops.push(stop);else stop();}).catch(()=>{});
  return()=>{live=false;refreshRef.current=()=>{};clearInterval(timer);window.removeEventListener('focus',onFocus);document.removeEventListener('visibilitychange',onVisibility);stops.forEach(stop=>stop());};
 },[]);
 useEffect(()=>{if(revision>0)refreshRef.current();},[revision]);
 return {version,attention,stale};
}

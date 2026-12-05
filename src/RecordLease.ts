import {useEffect,useRef} from 'react';
import {isTauri} from '@tauri-apps/api/core';
import type {Call} from './domain';
// A renewable lease protects records being inspected without permanently pinning every view.
export function useRecordLease(call:Call,kind:string,id:string|undefined,active:boolean){
 const owner=useRef(crypto.randomUUID());
 const api=useRef(call),queue=useRef(Promise.resolve());api.current=call;
 useEffect(()=>{
  if(!isTauri()||!active||!id)return;
  const send=(items:string[][])=>{queue.current=queue.current.catch(()=>{}).then(()=>api.current('retention_hold',{owner:owner.current,items})).then(()=>{}).catch(()=>{});};
  send([[kind,id]]);const timer=setInterval(()=>send([[kind,id]]),60000);
  return()=>{clearInterval(timer);send([]);};
 },[kind,id,active]);
}

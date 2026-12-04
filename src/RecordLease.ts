import {useEffect,useRef} from 'react';
import {isTauri} from '@tauri-apps/api/core';
import type {Call} from './domain';
// A renewable lease protects records being inspected without permanently pinning every view.
export function useRecordLease(call:Call,kind:string,id:string|undefined,active:boolean){
 const owner=useRef(crypto.randomUUID());
 useEffect(()=>{if(!isTauri())return;let live=true;const update=()=>void call('retention_hold',{owner:owner.current,items:active&&id?[[kind,id]]:[]}).catch(()=>{});update();const timer=setInterval(()=>{if(live)update();},60000);return()=>{live=false;clearInterval(timer);void call('retention_hold',{owner:owner.current,items:[]}).catch(()=>{});};},[call,kind,id,active]);
}

import {useLayoutEffect,useRef,useSyncExternalStore} from 'react';
export type EditSession={id:string;label:string;page:string;dirty:boolean;busy:boolean;show:()=>void;discard:()=>void};
const entries=new Map<string,EditSession>(),listeners=new Set<()=>void>();let snapshot:EditSession[]=[];
function publish(){snapshot=[...entries.values()];listeners.forEach(fn=>fn());}
export function useEditSessions(){return useSyncExternalStore(fn=>{listeners.add(fn);return()=>listeners.delete(fn);},()=>snapshot);}
export function useEditSession(value:EditSession){
 const current=useRef(value);current.current=value;
 useLayoutEffect(()=>{if(!value.dirty&&!value.busy)return;entries.set(value.id,{...value,show:()=>current.current.show(),discard:()=>current.current.discard()});publish();return()=>{entries.delete(value.id);publish();};},[value.id,value.label,value.page,value.dirty,value.busy]);
}

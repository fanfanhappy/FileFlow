import {useState} from 'react';
import {Select} from './Select';
export function SizeInput({label,value,onChange}:{label:string;value:number;onChange:(bytes:number)=>void}){
 const [unit,setUnit]=useState(1);
 return <label>{label}<span className="size-value-control"><input aria-label={label} type="number" min="0" step="any" value={value/unit} onChange={e=>{const bytes=Number(e.target.value)*unit;if(Number.isFinite(bytes))onChange(Math.round(bytes));}}/><Select aria-label={`${label}单位`} value={unit} onChange={e=>setUnit(Number(e.target.value))}>{[[1,'B'],[1024,'KB'],[1048576,'MB'],[1073741824,'GB']].map(([value,name])=><option key={value} value={value}>{name}</option>)}</Select></span><small>{value.toLocaleString('zh-CN')} 字节</small></label>;
}

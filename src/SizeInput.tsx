import {useEffect,useState} from 'react';
import {Select} from './Select';
function initialUnit(bytes:number){if(bytes>=1073741824&&bytes%1073741824===0)return 1073741824;if(bytes>=1048576&&bytes%1048576===0)return 1048576;if(bytes>=1024&&bytes%1024===0)return 1024;return 1;}
export function SizeInput({label,value,onChange}:{label:string;value:number;onChange:(bytes:number)=>void}){
 const [unit,setUnit]=useState(()=>initialUnit(value));
 const [text,setText]=useState(()=>String(value/initialUnit(value)));
 useEffect(()=>{const next=value/unit;setText(current=>Number(current)*unit===value&&current!==''?current:String(next));},[value,unit]);
 return <span className="lh-size-inline" title={`${value.toLocaleString('zh-CN')} 字节`}><span className="size-value-control"><input aria-label={label} type="number" min="0" step="any" value={text} onChange={e=>{const raw=e.target.value;setText(raw);if(raw===''){onChange(0);return;}const parsed=Number(raw);if(Number.isFinite(parsed)&&parsed>=0)onChange(Math.round(parsed*unit));}} onBlur={()=>setText(String(value/unit))}/><Select aria-label={`${label}单位`} value={unit} onChange={e=>{const nextUnit=Number(e.target.value);setUnit(nextUnit);setText(String(value/nextUnit));}}>{[[1,'B'],[1024,'KB'],[1048576,'MB'],[1073741824,'GB']].map(([u,name])=><option key={u} value={u}>{name}</option>)}</Select></span></span>;
}

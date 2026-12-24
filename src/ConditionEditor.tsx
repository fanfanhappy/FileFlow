import {useState} from 'react';
import {Modal} from './Modal';
import {Select} from './Select';
import {SizeInput} from './SizeInput';
import {Plus,Trash2,Layers} from 'lucide-react';
import type {ConditionExplanation} from './RuleTestResults';
type Condition=Record<string,unknown>;
const leaf=():Condition=>({type:'extension',value:'pdf'});
function initial(type:string):Condition{if(type==='always')return{type:'always'};if(type==='all'||type==='any')return{type,conditions:[leaf()]};if(type==='not')return{type,condition:leaf()};if(type==='extensions')return{type,values:['pdf','docx']};if(type==='createdBetween')return{type,min:Math.floor(Date.now()/1000)-86400,max:Math.floor(Date.now()/1000)};if(type==='createdPeriod')return{type,value:'today'};if(type==='fileType')return{type,value:'document'};if(type==='sizeBetween')return{type,min:0,max:10485760};if(['readonly','hidden','system'].includes(type))return{type,value:true};if(['sizeGreater','sizeLess','modifiedBefore','modifiedAfter','olderThanDays'].includes(type))return{type,value:type==='olderThanDays'?30:0};return{type,value:type==='extension'?'pdf':''};}
const typeGroups:[string,[string,string][]][]=[
 ['类型与扩展名',[['extension','扩展名等于'],['extensions','多个扩展名'],['fileType','文件类型'],['always','匹配其余全部文件（兜底）']]],
 ['名称匹配',[['nameContains','文件名包含'],['nameEquals','文件名等于'],['nameStartsWith','文件名开头为'],['nameEndsWith','文件名结尾为'],['nameGlob','文件名通配符'],['nameRegex','文件名正则']]],
 ['路径与目录',[['pathContains','路径包含'],['pathDirectory','所在目录（相对根目录）'],['parentDirectory','父目录名等于'],['subdirectory','目录及其子目录']]],
 ['智能内容与来源',[['downloadUrl','下载来源网址包含'],['contentContains','文本内容包含']]],
 ['大小与时间',[['sizeGreater','大小大于'],['sizeLess','大小小于'],['sizeBetween','大小区间'],['olderThanDays','超过指定天数'],['createdPeriod','创建时间周期'],['createdBetween','创建时间区间'],['modifiedBefore','修改时间早于'],['modifiedAfter','修改时间晚于']]],
 ['文件属性',[['readonly','只读属性'],['hidden','隐藏属性'],['system','系统属性']]],
 ['逻辑组合',[['all','全部满足 AND'],['any','任一满足 OR'],['not','排除 NOT']]],
];
const EXT_PRESETS:[string,string[]][]=[
 ['图片',['jpg','jpeg','png','webp','gif','heic']],
 ['办公文档',['doc','docx','xls','xlsx','ppt','pptx','pdf']],
 ['压缩包',['zip','7z','rar','tar','gz']],
 ['安装包',['exe','msi','dmg','iso']],
 ['视频',['mp4','mov','mkv','avi','webm']],
];
export function ConditionEditor({value,onChange,depth=0,explanation}:{value:Condition;onChange:(value:Condition)=>void;depth?:number;explanation?:ConditionExplanation|null}){
 const type=String(value.type),group=type==='all'||type==='any';
 const [pendingType,setPendingType]=useState(''),[previous,setPrevious]=useState<Condition|null>(null);
 function applyType(next:string){setPrevious(value);if(['all','any'].includes(next))onChange(group?{...value,type:next}:{type:next,conditions:[value]});else if(next==='not')onChange({type:'not',condition:value});else onChange(initial(next));setPendingType('');}
 function switchType(next:string){if(next===type)return;if((group||type==='not')&&!['all','any','not'].includes(next))setPendingType(next);else applyType(next);}
 const children=Array.isArray(value.conditions)?value.conditions as Condition[]:[];
 const multiKeywords=type==='nameContains'?String(value.value??'').split(/[,，、|;；]/).map(s=>s.trim()).filter(Boolean):[];
 const liveState=explanation?(explanation.outcome||(explanation.matched?'matched':'unmatched')):null;
 const liveHint=explanation?.hint?.trim()||'';
 const liveBadge=liveState&&<span className={`lh-cond-live-badge is-${liveState}`} title={explanation?.actual||''}>{liveState==='matched'?'✓ 命中':liveState==='indeterminate'?'? 无法判断':'✕ 不命中'}{!group&&type!=='not'&&liveHint&&liveState!=='matched'&&<small>· {liveHint}</small>}</span>;
 return <div className={`condition-node lh-cond-node ${group||type==='not'?'is-group':''}`} data-depth={depth}>
  <div className="lh-cond-main-row">
   <Select className="lh-cond-type" aria-label="文件属性" value={type} onChange={e=>switchType(e.target.value)}>{typeGroups.map(([groupLabel,items])=><optgroup key={groupLabel} label={groupLabel}>{items.map(([id,label])=><option key={id} value={id} disabled={depth>=8&&['all','any','not'].includes(id)}>{label}</option>)}</optgroup>)}</Select>
   {group?<div className="lh-cond-group-meta"><span>{type==='all'?'同时满足下方所有条件':'满足下方任意一条即可'}</span><span className="lh-cond-group-btns"><button type="button" className="lh-cond-add-inline" disabled={children.length>=50} onClick={()=>onChange({...value,conditions:[...children,leaf()]})}><Plus size={12}/>添加条件</button>{depth<7&&<button type="button" className="lh-cond-add-inline" disabled={children.length>=50} title="插入嵌套条件组（支持最多 8 层）" onClick={()=>{const hasExt=children.some(c=>['extension','extensions'].includes(String(c.type)));const seed:Condition=hasExt?{type:'nameContains',value:''}:leaf();onChange({...value,conditions:[...children,{type:type==='all'?'any':'all',conditions:[seed]}]});}}><Layers size={11}/>条件组</button>}</span></div>
   :type==='not'?<div className="lh-cond-group-meta"><span>排除满足下方条件的文件</span></div>
   :type==='always'?<span className="lh-cond-inline-note">兜底：接住上方规则未命中的其余文件（建议排在末尾）</span>
   :type==='createdPeriod'||type==='fileType'?<Select className="lh-cond-val" aria-label="选项" value={String(value.value)} onChange={e=>onChange({...value,value:e.target.value})}>{(type==='createdPeriod'?[['today','今天'],['week','本周（周一开始）'],['month','本月']]:[['image','图片'],['document','文档'],['video','视频'],['audio','音频'],['archive','压缩包'],['other','其他']]).map(([id,label])=><option key={id} value={id}>{label}</option>)}</Select>
   :type==='createdBetween'?<div className="lh-cond-range">{['min','max'].map(key=>{const ts=Number(value[key]);const local=ts?new Date(ts*1000-new Date(ts*1000).getTimezoneOffset()*60000).toISOString().slice(0,16):'';return <input key={key} aria-label={key==='min'?'创建起点':'创建终点'} type="datetime-local" value={local} onChange={e=>{const parsed=e.target.value?Math.floor(new Date(e.target.value).getTime()/1000):0;onChange({...value,[key]:Number.isFinite(parsed)?parsed:0});}}/>;})}</div>
   :type==='extensions'?<input className="lh-cond-val" aria-label="扩展名（用逗号分隔）" placeholder="pdf, docx, xlsx" value={(value.values as string[]||[]).join(',')} onChange={e=>onChange({...value,values:e.target.value.split(/[,;，；]/).map(v=>v.trim())})}/>
   :type==='sizeBetween'?<div className="lh-cond-range"><SizeInput label="最小字节数" value={Number(value.min||0)} onChange={min=>onChange({...value,min})}/><span className="lh-cond-sep">～</span><SizeInput label="最大字节数" value={Number(value.max||0)} onChange={max=>onChange({...value,max})}/></div>
   :['sizeGreater','sizeLess'].includes(type)?<SizeInput label="字节数" value={Number(value.value||0)} onChange={size=>onChange({...value,value:size})}/>
   :['readonly','hidden','system'].includes(type)?<Select className="lh-cond-val" aria-label="属性状态" value={String(value.value)} onChange={e=>onChange({...value,value:e.target.value==='true'})}><option value="true">是</option><option value="false">否</option></Select>
   :['modifiedBefore','modifiedAfter'].includes(type)?<input className="lh-cond-val" aria-label="日期（本机日期）" type="date" value={Number(value.value)?new Date(Number(value.value)*1000).toLocaleDateString('sv-SE'):''} onChange={e=>onChange({...value,value:e.target.value?Math.floor(new Date(`${e.target.value}T00:00:00`).getTime()/1000):0})}/>
   :<input className="lh-cond-val" aria-label={type==='olderThanDays'?'天数':type==='downloadUrl'?'来源域名或网址关键字':type==='contentContains'?'文本关键字':'匹配值'} type={type==='olderThanDays'?'number':'text'} min="0" value={String(value.value??'')} placeholder={type==='olderThanDays'?'例如：30（天前）':type==='extension'?'例如：pdf':type==='nameContains'?'例如：发票（多个词用逗号隔开可一键拆分）':type==='nameGlob'?'例如：发票_*.pdf':type==='nameRegex'?'例如：^报告.*\\.pdf$':type==='downloadUrl'?'例如：github.com 或 baidu.com':type==='contentContains'?'支持纯文本/代码/PDF/DOCX/XLSX/PPTX/OFD（前 512 KB）':'输入匹配值…'} onChange={e=>onChange({...value,value:type==='olderThanDays'?Number(e.target.value):e.target.value})}/>}
   {liveBadge}
   {!group&&type!=='not'&&type!=='always'&&depth<8&&<div className="lh-cond-quick-ops"><button type="button" className="lh-cond-op-btn" title="添加「且 (AND)」条件" onClick={()=>{setPrevious(value);onChange({type:'all',conditions:[value,{type:'nameContains',value:''}]});}}>+ 且</button><button type="button" className="lh-cond-op-btn" title="添加「或 (OR)」条件" onClick={()=>{setPrevious(value);onChange({type:'any',conditions:[value,leaf()]});}}>+ 或</button></div>}
   {previous&&<button type="button" className="condition-undo lh-cond-undo" onClick={()=>{onChange(previous);setPrevious(null);}}>恢复切换前条件</button>}
  </div>
  <Modal open={!!pendingType} title="替换组合条件" description="组合内已有内容将被替换，可恢复切换前条件" onClose={()=>setPendingType('')} actions={<><button onClick={()=>setPendingType('')}>保留原条件</button><button onClick={()=>applyType(pendingType)}>确认替换条件</button></>}><p>切换为单项条件会替换当前组合及其子条件。AND／OR之间切换会直接保留子条件，不需要替换。</p></Modal>
  {group&&<div className="condition-children lh-cond-children">{children.map((child,index)=><div className="condition-child lh-cond-child" key={index}><ConditionEditor value={child} depth={depth+1} explanation={explanation?.children?.[index]||null} onChange={next=>onChange({...value,conditions:children.map((item,i)=>i===index?next:item)})}/><button type="button" className="condition-remove lh-cond-remove" aria-label="删除此条件" disabled={children.length<=1} onClick={()=>onChange({...value,conditions:children.filter((_,i)=>i!==index)})}><Trash2 size={13}/></button></div>)}</div>}
  {type==='not'&&<div className="condition-children lh-cond-children"><ConditionEditor value={(value.condition as Condition)||leaf()} depth={depth+1} explanation={explanation?.children?.[0]||null} onChange={condition=>onChange({...value,condition})}/></div>}
  {multiKeywords.length>=2&&depth<8&&<button type="button" className="condition-split-btn" onClick={()=>{setPrevious(value);onChange({type:'any',conditions:multiKeywords.map(k=>({type:'nameContains',value:k}))});}}>检测到 {multiKeywords.length} 个关键词 · 点击一键拆分为「包含任一词 (OR)」</button>}
  {(type==='extension'||type==='extensions')&&<div className="condition-preset-chips lh-cond-presets"><span>常用：</span>{EXT_PRESETS.map(([label,exts])=><button key={label} type="button" className="var-chip" title={exts.map(e=>'.'+e).join(' ')} onClick={()=>onChange({type:'extensions',values:exts})}>{label}</button>)}</div>}
  {type==='olderThanDays'&&<small className="lh-cond-hint">修改时间早于当前时间 {String(value.value)} 天（按预览时本机时间计算）。</small>}
  {type==='downloadUrl'&&<small className="lh-cond-hint">读取 Windows 下载标记（Zone.Identifier），适用于浏览器/微信/QQ 下载的文件。</small>}
  {type==='contentContains'&&<small className="lh-cond-hint">支持纯文本、代码、日志以及 PDF / DOCX / XLSX / PPTX / OFD 正文（限前 512 KB）；扫描版图片 PDF 或不可读文件按“无法判断”处理。</small>}
  {type==='createdPeriod'&&<small className="lh-cond-hint">按本机日历判断创建时间；本周从周一零点开始，本月从 1 日零点开始。</small>}
  {type==='createdBetween'&&<small className="lh-cond-hint">按本机时间匹配创建起点至终点，包含边界；起点应早于终点。</small>}
  {['modifiedBefore','modifiedAfter'].includes(type)&&<small className="lh-cond-hint">以所选日期本机零点为分界；需包含整天请选择次日。</small>}
 </div>;
}

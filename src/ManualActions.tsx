import {TargetLocation} from './TargetLocation';
import {useDraftGuard} from './useDraftGuard';
import {useEditSession} from './EditSessions';
import {useEffect,useRef,useState} from 'react';
import {Modal} from './Modal';
import {Select} from './Select';
import type {Call,Root,Preview,Operation} from './domain';
import {actionLabels,stateLabels} from './domain';

export type Protection={revision:number;managed:string[];prefixes:string[]};
export function isProtected(policy:Protection|undefined,path:string){
 const normalized=path.replace(/\\/g,'/').toLowerCase();
 return !!policy?.prefixes.some(p=>!p||normalized===p||normalized.startsWith(p+'/'));
}
export type ProtectionTarget={rootId:string;initialDir?:string;dirs?:string[]};
export function ProtectionModal({target,root,call,onClose,onChanged}:{target:ProtectionTarget;root:Root;call:Call;onClose:()=>void;onChanged:()=>void}){
 const [policy,setPolicy]=useState<Protection|null>(null),[dir,setDir]=useState(target.initialDir??''),[busy,setBusy]=useState(false),[error,setError]=useState(''),[confirm,setConfirm]=useState<string|null>(null);
 useEffect(()=>{let live=true;void call<Protection>('duplicate_protection_get',{rootId:target.rootId}).then(p=>{if(live)setPolicy(p);}).catch(e=>{if(live)setError(String(e));});return()=>{live=false;};},[target.rootId,call]);
 async function change(relativeDir:string,protectedValue:boolean){setBusy(true);setError('');try{setPolicy(await call<Protection>('duplicate_protection_set',{rootId:target.rootId,relativeDir,protected:protectedValue,confirmed:true}));setConfirm(null);onChanged();}catch(e){setError(String(e));}finally{setBusy(false);}}
 const label=(p:string)=>p||'整个授权目录';
 return <Modal open title="查重原件保护" description={root.name||root.path} tone="warning" busy={busy} onClose={onClose} actions={<button disabled={busy} onClick={onClose}>完成</button>}>
 <p className="dialog-note">受保护目录及其子目录中的文件不会被选为隔离副本；重叠授权的目录同样生效。此设置不影响普通整理规则。</p>
 {error&&<div role="alert" className="error">{error}</div>}
 {policy&&<><section className="dialog-section"><h3>添加保护目录</h3><label>相对于当前授权目录的路径（留空保护全部）
 <input value={dir} onChange={e=>setDir(e.target.value)} list="protection-directory-options" placeholder="例如：照片/原件" disabled={busy}/></label>
 <datalist id="protection-directory-options">{(target.dirs||[]).filter(Boolean).map(p=><option key={p} value={p}/>)}</datalist>
 <button className="primary" disabled={busy} onClick={()=>void change(dir.trim(),true)}>保护此目录</button></section>
 <section className="dialog-section"><h3>本目录管理的保护</h3>{!policy.managed.length&&<p>尚未添加保护目录。</p>}{policy.managed.map(p=><div className="workflow-toolbar" key={p}><span>{label(p)}</span>{confirm===p?<><button disabled={busy} onClick={()=>setConfirm(null)}>取消</button><button className="button-danger-quiet" disabled={busy} onClick={()=>void change(p,false)}>确认解除</button></>:<button disabled={busy} onClick={()=>setConfirm(p)}>解除…</button>}</div>)}</section>
 <section className="dialog-section"><h3>实际生效的保护范围</h3><p>{policy.prefixes.length?policy.prefixes.map(label).join('；'):'无'}</p><small>如来自其他授权目录，请在对应目录中管理。变更保护会使旧隔离预览失效。</small></section></>}
 </Modal>;
}
export type OneOffTarget={rootId:string;path?:string;paths?:string[];directory?:boolean};
export function OneOffModal({target,roots,call,onClose,onBusy,onPreview,onRootsChange,page='scanner'}:{target:OneOffTarget;roots:Root[];call:Call;onClose:()=>void;onBusy:(v:boolean)=>void;onPreview:(p:Preview)=>void;onRootsChange?:(roots:Root[])=>void;page?:string}){
 const [scope,setScope]=useState(target.path?'selected':'root'),[kind,setKind]=useState('category'),[targetRootId,setTargetRootId]=useState(target.rootId),[folder,setFolder]=useState(''),[template,setTemplate]=useState('{seq:3}_{name}'),[busy,setBusy]=useState(false),[error,setError]=useState('');
 const root=roots.find(r=>r.id===target.rootId),initial=useRef(JSON.stringify([scope,kind,targetRootId,folder,template]));
 const dirty=initial.current!==JSON.stringify([scope,kind,targetRootId,folder,template]),guard=useDraftGuard(dirty,busy);
 useEditSession({id:'one-off-editor',label:'一次性整理配置',page,dirty,busy,show:()=>{},discard:onClose});
 async function generate(){setBusy(true);onBusy(true);setError('');try{const p=await call<Preview>('one_off_preview',{request:{rootId:target.rootId,scope,paths:scope==='selected'?(target.paths||[target.path]):[],kind,targetRootId,targetFolder:folder,renameTemplate:template}});onClose();onPreview(p);}catch(e){setError(String(e));}finally{setBusy(false);onBusy(false);}}
 return <><Modal open title="一次性整理" description="只生成本次预览，不保存规则，不开启后台监控" busy={busy} onClose={()=>guard.request(onClose)} actions={<><button disabled={busy} onClick={()=>guard.request(onClose)}>取消</button><button className="primary" disabled={busy||!root||(kind==='rename'&&!template.trim())} onClick={()=>void generate()}>{busy?'正在生成预览…':'生成预览'}</button></>}>
  <section className="dialog-section"><h3>整理范围</h3>
   {target.path&&<><label className="lh-inline-check"><input type="radio" name="oneoff-scope" checked={scope==='selected'} disabled={busy} onChange={()=>setScope('selected')}/>{target.paths&&target.paths.length>1?`已选择 ${target.paths.length} 项（含所选文件夹的子目录）`:`${target.directory?'此目录及其子目录':'此文件'}：${target.path}`}</label><details><summary>查看所选路径</summary><ul>{(target.paths||[target.path]).slice(0,20).map(p=><li key={p}>{p}</li>)}</ul>{(target.paths?.length||0)>20&&<p>另有 {(target.paths?.length||0)-20} 项。</p>}</details></>}
   <label className="lh-inline-check"><input type="radio" name="oneoff-scope" checked={scope==='root'} disabled={busy} onChange={()=>setScope('root')}/>整个授权目录：{root?.name||root?.path}</label>
  </section>
  <section className="dialog-section"><h3>整理方式</h3><Select aria-label="本次整理方式" value={kind} disabled={busy} onChange={e=>setKind(e.target.value)}><option value="category">按文件类型归类</option><option value="date">按修改年月归类</option><option value="move">移动到指定文件夹</option><option value="copy">复制到指定文件夹</option><option value="rename">重命名</option></Select>
   {kind==='rename'?<label>命名模板<input value={template} disabled={busy} onChange={e=>setTemplate(e.target.value)}/><small>支持 {'{name}'}（完整原文件名）、{'{seq:3}'}（三位序号）；更改模板时请保留所需扩展名。</small></label>:<TargetLocation roots={roots} sourceRootId={target.rootId} targetRootId={targetRootId} folder={folder||'.'} call={call} onRootsChange={onRootsChange} onChange={next=>{setTargetRootId(next.targetRootId||target.rootId);setFolder(next.targetFolder);}}/>}
   <p className="dialog-note">同名冲突默认跳过；只读目录可以先生成预览。核对并确认后才执行文件操作。</p>
  </section>{error&&<div role="alert" className="error">{error}</div>}
 </Modal>{guard.prompt}</>;
}

type Explanation={condition:string;outcome:string;hint:string;actual:string;children:Explanation[]};
type Decision={path:string;profileName:string;rules:{id:string;name:string;state:string;explanation:Explanation}[];operations:Operation[]};
function ExplanationNode({e}:{e:Explanation}){return <li><span>{e.condition} · {e.outcome==='matched'?'命中':e.outcome==='indeterminate'?'无法判断':'未命中'}</span><small>{e.actual} {e.hint}</small>{!!e.children.length&&<ul>{e.children.map((c,i)=><ExplanationNode e={c} key={i}/>)}</ul>}</li>;}
const ruleStates:Record<string,string>={adopted:'采用',shadowed:'命中但被上方规则覆盖',unmatched:'未命中',indeterminate:'无法判断'};
export function FileExplainModal({target,call,onClose}:{target:{rootId:string;profileId:string;path:string};call:Call;onClose:()=>void}){
 const [result,setResult]=useState<Decision|null>(null),[error,setError]=useState('');
 useEffect(()=>{let live=true;void call<Decision>('file_rule_explain',{rootId:target.rootId,profileId:target.profileId,relativePath:target.path}).then(r=>{if(live)setResult(r);}).catch(e=>{if(live)setError(String(e));});return()=>{live=false;};},[target,call]);
 return <Modal open title="规则匹配解释" description={target.path} onClose={onClose} actions={<button onClick={onClose}>关闭</button>}>
 {error?<div role="alert" className="error">{error}</div>:!result?<p role="status">正在使用当前规则读取文件并试算…</p>:<><section className="dialog-section"><h3>预计结果 · {result.profileName}</h3>{result.operations.map(op=><div key={op.id}><strong>{stateLabels[op.state]||op.state} · {actionLabels[op.action]||op.action}</strong>{op.target&&<p>{op.targetRootName} / {op.target}</p>}{op.reasons.map((r,i)=><small key={i}>{r}；</small>)}</div>)}<p className="dialog-note">单文件实时试算；全批次序号、冲突及实际写入以正式预览为准。</p></section>
 <section className="dialog-section"><h3>规则顺序与匹配原因</h3><p className="dialog-note">仅显示当前目录适用且已启用的规则。</p>{!result.rules.length&&<p>当前目录没有适用的启用规则。</p>}{result.rules.map(r=><details key={r.id} open={r.state==='adopted'}><summary>{r.name} · {ruleStates[r.state]||r.state}</summary><ul><ExplanationNode e={r.explanation}/></ul></details>)}</section></>}
 </Modal>;
}

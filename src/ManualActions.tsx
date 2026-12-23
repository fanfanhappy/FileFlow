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
 {policy&&<><section className="dialog-section"><h3>添加保护目录</h3>
  <div className="ff-modal-field">
   <label className="ff-modal-field-label" htmlFor="protection-dir-input">相对于当前授权目录的路径（留空保护全部）</label>
   <div className="ff-modal-inline-form">
    <input id="protection-dir-input" value={dir} onChange={e=>setDir(e.target.value)} placeholder="例如：照片/原件" disabled={busy}/>
    <button className="primary" disabled={busy} onClick={()=>void change(dir.trim(),true)}>保护此目录</button>
   </div>
  </div>
  {!!(target.dirs||[]).filter(Boolean).length&&<div className="ff-modal-chip-list"><span className="ff-modal-chip-label">快捷选取：</span>{(target.dirs||[]).filter(Boolean).slice(0,12).map(p=><button type="button" key={p} className={`ff-modal-chip${dir.trim()===p?' is-selected':''}`} disabled={busy} onClick={()=>setDir(p)}>{p}</button>)}</div>}
 </section>
 <section className="dialog-section"><h3>本目录管理的保护</h3>{!policy.managed.length?<p className="ff-modal-empty">尚未添加保护目录。</p>:<div className="ff-modal-list">{policy.managed.map(p=><div className="ff-modal-list-row" key={p}><span className="ff-modal-list-path">{label(p)}</span><div className="ff-modal-list-actions">{confirm===p?<><button disabled={busy} onClick={()=>setConfirm(null)}>取消</button><button className="button-danger-quiet" disabled={busy} onClick={()=>void change(p,false)}>确认解除</button></>:<button disabled={busy} onClick={()=>setConfirm(p)}>解除…</button>}</div></div>)}</div>}</section>
 <section className="dialog-section"><h3>实际生效的保护范围</h3>{policy.prefixes.length?<div className="ff-modal-prefix-list">{policy.prefixes.map(p=><span key={p||'*'} className="ff-modal-prefix-tag">{label(p)}</span>)}</div>:<p className="ff-modal-empty">无</p>}<small className="ff-modal-field-hint">如来自其他授权目录，请在对应目录中管理。变更保护会使旧隔离预览失效。</small></section></>}
 </Modal>;
}
export type OneOffTarget={rootId:string;path?:string;paths?:string[];directory?:boolean};
type OneOffRuleOption={id:string;name:string;enabled:boolean;action?:Operation['action'];targetRootId?:string|null;targetFolder:string;actions?:{action:string}[]};
function describeOneOffRule(r:OneOffRuleOption,roots:Root[]){
 if(r.actions?.length)return `${r.actions.length} 步动作链`;
 const act=actionLabels[r.action||'move']||'移动';
 if(r.action==='ignore')return '忽略 · 保持原位';
 if(r.action==='recycle')return '回收暂存 · 应用内安全区';
 if(r.action==='rename')return '仅重命名 · 保留原目录';
 const rootName=r.targetRootId?roots.find(item=>item.id===r.targetRootId)?.name:'';
 const dest=`${rootName?`${rootName}/`:''}${r.targetFolder||'.'}`;
 return `${act} → ${dest}`;
}
export function OneOffModal({target,roots,profileId,folderRules=[],call,onClose,onBusy,onPreview,onRootsChange,page='scanner'}:{target:OneOffTarget;roots:Root[];profileId?:string;folderRules?:OneOffRuleOption[];call:Call;onClose:()=>void;onBusy:(v:boolean)=>void;onPreview:(p:Preview)=>void;onRootsChange?:(roots:Root[])=>void;page?:string}){
 const enabledRules=folderRules.filter(r=>r.enabled);
 const canUseFolderRules=!!profileId&&enabledRules.length>0;
 const [scope,setScope]=useState(target.path?'selected':'root'),[kind,setKind]=useState(canUseFolderRules?'profile':'category'),[targetRootId,setTargetRootId]=useState(target.rootId),[folder,setFolder]=useState(''),[template,setTemplate]=useState('{seq:3}_{name}'),[busy,setBusy]=useState(false),[error,setError]=useState('');
 const root=roots.find(r=>r.id===target.rootId),initial=useRef(JSON.stringify([scope,kind,targetRootId,folder,template]));
 const dirty=initial.current!==JSON.stringify([scope,kind,targetRootId,folder,template]),guard=useDraftGuard(dirty,busy);
 useEditSession({id:'one-off-editor',label:'一次性整理配置',page,dirty,busy,show:()=>{},discard:onClose});
 const isRuleMode=kind==='profile'||kind.startsWith('rule:');
 const chosenRule=kind.startsWith('rule:')?enabledRules.find(r=>r.id===kind.slice(5)):null;
 async function generate(){setBusy(true);onBusy(true);setError('');try{const req=kind==='profile'?{rootId:target.rootId,scope,paths:scope==='selected'?(target.paths||[target.path]):[],kind:'profile',profileId}:kind.startsWith('rule:')?{rootId:target.rootId,scope,paths:scope==='selected'?(target.paths||[target.path]):[],kind:'rule',profileId,ruleId:kind.slice(5)}:{rootId:target.rootId,scope,paths:scope==='selected'?(target.paths||[target.path]):[],kind,targetRootId,targetFolder:folder,renameTemplate:template};const p=await call<Preview>('one_off_preview',{request:req});onClose();onPreview(p);}catch(e){setError(String(e));}finally{setBusy(false);onBusy(false);}}
 return <><Modal open title="一次性整理" description="只生成本次预览，不修改规则配置，不开启后台监控" busy={busy} onClose={()=>guard.request(onClose)} actions={<><button disabled={busy} onClick={()=>guard.request(onClose)}>取消</button><button className="primary" disabled={busy||!root||(kind==='rename'&&!template.trim())||(kind.startsWith('rule:')&&!chosenRule)} onClick={()=>void generate()}>{busy?'正在生成预览…':'生成预览'}</button></>}>
  <section className="dialog-section"><h3>整理范围</h3>
   <div className="ff-modal-radio-stack">
    {target.path&&<label className={`lh-inline-check${scope==='selected'?' is-active':''}`}><input type="radio" name="oneoff-scope" checked={scope==='selected'} disabled={busy} onChange={()=>setScope('selected')}/><span>{target.paths&&target.paths.length>1?`已选择 ${target.paths.length} 项（含所选文件夹的子目录）`:`${target.directory?'此目录及其子目录':'此文件'}：${target.path}`}</span></label>}
    <label className={`lh-inline-check${scope==='root'?' is-active':''}`}><input type="radio" name="oneoff-scope" checked={scope==='root'} disabled={busy} onChange={()=>setScope('root')}/><span>整个授权目录：{root?.name||root?.path}</span></label>
   </div>
   {target.path&&<details className="ff-modal-details"><summary><span>查看所选路径</span><span>{(target.paths||[target.path]).length} 项</span></summary><ul className="ff-modal-path-list">{(target.paths||[target.path]).slice(0,20).map(p=><li key={p}>{p}</li>)}</ul>{(target.paths?.length||0)>20&&<p className="ff-modal-more-note">另有 {(target.paths?.length||0)-20} 项。</p>}</details>}
  </section>
  <section className="dialog-section"><h3>整理方式</h3>
   <div className="ff-modal-field"><Select aria-label="本次整理方式" value={kind} disabled={busy} onChange={e=>setKind(e.target.value)}>{canUseFolderRules&&<optgroup label="当前目录整理规则"><option value="profile">按本目录全部启用规则（共 {enabledRules.length} 条）</option>{enabledRules.map(r=><option key={r.id} value={`rule:${r.id}`}>仅按规则：{r.name}</option>)}</optgroup>}<optgroup label="快捷一次性方式（不依赖规则）"><option value="category">按文件类型归类</option><option value="date">按修改年月归类</option><option value="move">移动到指定文件夹</option><option value="copy">复制到指定文件夹</option><option value="rename">重命名</option></optgroup></Select></div>
   {isRuleMode?<div className="ff-oneoff-rule-summary">{chosenRule?<div className="ff-oneoff-rule-row"><strong>{chosenRule.name}</strong><span>{describeOneOffRule(chosenRule,roots)}</span></div>:<>{enabledRules.slice(0,5).map(r=><div className="ff-oneoff-rule-row" key={r.id}><strong>{r.name}</strong><span>{describeOneOffRule(r,roots)}</span></div>)}{enabledRules.length>5&&<small className="ff-modal-field-hint">其余 {enabledRules.length-5} 条启用规则也将按优先级依次匹配。</small>}</>}</div>:kind==='rename'?<div className="ff-modal-field"><label className="ff-modal-field-label" htmlFor="oneoff-rename-template">命名模板</label><input id="oneoff-rename-template" value={template} disabled={busy} onChange={e=>setTemplate(e.target.value)}/><small className="ff-modal-field-hint">支持 {'{name}'}（完整原文件名）、{'{seq:3}'}（三位序号）；更改模板时请保留所需扩展名。</small></div>:<TargetLocation roots={roots} sourceRootId={target.rootId} targetRootId={targetRootId} folder={folder||'.'} call={call} onRootsChange={onRootsChange} onChange={next=>{setTargetRootId(next.targetRootId||target.rootId);setFolder(next.targetFolder);}}/>}
   <p className="dialog-note">{isRuleMode?'将沿用所选规则的条件、目标目录与冲突策略，仅对上方所选范围生成预览；确认后才执行文件操作。':'同名冲突默认跳过；只读目录可以先生成预览。核对并确认后才执行文件操作。'}</p>
  </section>{error&&<div role="alert" className="error">{error}</div>}
 </Modal>{guard.prompt}</>;
}

type Explanation={condition:string;outcome:string;hint:string;actual:string;children:Explanation[]};
type Decision={path:string;profileName:string;rules:{id:string;name:string;state:string;explanation:Explanation}[];operations:Operation[]};
function ExplanationNode({e}:{e:Explanation}){const cls=e.outcome==='matched'?'is-matched':e.outcome==='indeterminate'?'is-indeterminate':'is-unmatched';return <li><div className="ff-explain-node-row"><span>{e.condition}</span><span className={`ff-explain-badge ${cls}`}>{e.outcome==='matched'?'命中':e.outcome==='indeterminate'?'无法判断':'未命中'}</span></div>{(e.actual||e.hint)&&<small className="ff-explain-node-meta">{[e.actual,e.hint].filter(Boolean).join(' · ')}</small>}{!!e.children.length&&<ul className="ff-explain-tree">{e.children.map((c,i)=><ExplanationNode e={c} key={i}/>)}</ul>}</li>;}
const ruleStates:Record<string,string>={adopted:'采用',shadowed:'命中但被上方规则覆盖',unmatched:'未命中',indeterminate:'无法判断'};
export function FileExplainModal({target,call,onClose}:{target:{rootId:string;profileId:string;path:string};call:Call;onClose:()=>void}){
 const [result,setResult]=useState<Decision|null>(null),[error,setError]=useState('');
 useEffect(()=>{let live=true;void call<Decision>('file_rule_explain',{rootId:target.rootId,profileId:target.profileId,relativePath:target.path}).then(r=>{if(live)setResult(r);}).catch(e=>{if(live)setError(String(e));});return()=>{live=false;};},[target,call]);
 return <Modal open title="规则匹配解释" description={target.path} onClose={onClose} actions={<button onClick={onClose}>关闭</button>}>
 {error?<div role="alert" className="error">{error}</div>:!result?<p role="status">正在使用当前规则读取文件并试算…</p>:<><section className="dialog-section"><h3>预计结果 · {result.profileName}</h3><div className="ff-explain-result-list">{result.operations.map(op=><div className="ff-explain-result-card" key={op.id}><div className="ff-explain-result-head"><span>{stateLabels[op.state]||op.state} · {actionLabels[op.action]||op.action}</span></div>{op.target&&<p className="ff-explain-target-path">{op.targetRootName} / {op.target}</p>}{!!op.reasons.length&&<div className="ff-explain-reasons">{op.reasons.map((r,i)=><span className="ff-explain-reason-chip" key={i}>{r}</span>)}</div>}</div>)}</div><p className="dialog-note">单文件实时试算；全批次序号、冲突及实际写入以正式预览为准。</p></section>
 <section className="dialog-section"><h3>规则顺序与匹配原因</h3><p className="dialog-note">仅显示当前目录适用且已启用的规则。</p>{!result.rules.length?<p className="ff-modal-empty">当前目录没有适用的启用规则。</p>:<div className="ff-explain-rules">{result.rules.map(r=><details className="ff-modal-details" key={r.id} open={r.state==='adopted'}><summary><span>{r.name}</span><span className={`ff-explain-badge is-${r.state}`}>{ruleStates[r.state]||r.state}</span></summary><ul className="ff-explain-tree"><ExplanationNode e={r.explanation}/></ul></details>)}</div>}</section></>}
 </Modal>;
}

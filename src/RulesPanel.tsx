import {useEffect,useRef,useState} from 'react';
import {ArrowRight,Check,FileText,Folder,ListFilter,LoaderCircle,Plus,Trash2,X} from 'lucide-react';
import {Modal} from './Modal';
import {RuleTestResults,type RuleTestResult} from './RuleTestResults';
import {ActionChainEditor,type ActionStep} from './ActionChainEditor';
import {ConditionEditor} from './ConditionEditor';
import {ProfilesManager} from './ProfilesManager';
import type {Call,Profile,Root} from './domain';
import './rules.css';
import './rules-compact.css';
import './rules-colors.css';
import './rules-refinement.css';
import './rules-editor.css';

export type Rule={id:string;name:string;enabled:boolean;priority:number;condition:Record<string,unknown>;targetFolder:string;renameTemplate:string;action?:'move'|'copy'|'rename'|'recycle'|'ignore';actions?:ActionStep[];profileId?:string;sourceRootIds?:string[];targetRootId?:string|null;variables?:Record<string,string>;conflict?:'skip'|'autoRename'|'backupReplace';preserveStructure?:boolean};
type Props={active:boolean;rules:Rule[];roots:Root[];rootId:string;profiles:Profile[];profileId:string;call:Call;onProfileChange:(id:string)=>void;onRefresh:()=>Promise<void>;onSave:(rule:Rule)=>Promise<void>;onDelete:(id:string)=>Promise<void>;onToggle:(id:string,enabled:boolean)=>Promise<Rule>;onDuplicate:(id:string)=>Promise<void>};
const CARD_COLORS=['violet','cyan','gold','green','orange','rose','teal','indigo'];
const COLOR_STORAGE_KEY='fileflow.rule-colors.v1';
function loadCardColors():Map<string,string>{try{const value:unknown=JSON.parse(localStorage.getItem(COLOR_STORAGE_KEY)||'[]');if(!Array.isArray(value))return new Map();return new Map(value.filter((entry):entry is [string,string]=>Array.isArray(entry)&&entry.length===2&&typeof entry[0]==='string'&&typeof entry[1]==='string'&&CARD_COLORS.includes(entry[1])).slice(0,5000));}catch{return new Map();}}
function RuleSwitch({enabled,busy,disabled,label,onToggle}:{enabled:boolean;busy:boolean;disabled?:boolean;label:string;onToggle:()=>void}){return <button type="button" role="switch" aria-label={label} aria-checked={enabled} aria-busy={busy} disabled={disabled||busy} className={`rule-switch ${enabled?'is-on':''}`} title={busy?'正在保存状态':enabled?'点击停用规则':'点击启用规则'} onClick={e=>{e.stopPropagation();onToggle();}}><span className="rule-switch-track">{busy?<LoaderCircle size={11} className="rule-saving"/>:<span/>}</span><span>{busy?'保存中':enabled?'已启用':'已停用'}</span></button>;}
const createRule=(profileId:string):Rule=>({id:crypto.randomUUID(),name:'新规则',enabled:true,priority:100,condition:{type:'extension',value:'pdf'},targetFolder:'文档归档',renameTemplate:'{stem}.{ext}',profileId,action:'move',sourceRootIds:[],targetRootId:null,conflict:'skip',preserveStructure:false});
function parseRule(json:string,id:string):Rule {
 const value:unknown=JSON.parse(json);
 if(!value||typeof value!=='object'||Array.isArray(value))throw Error('规则配置必须是一个对象');
 const rule=value as Partial<Rule>;
 if(rule.id!==id)throw Error('请保留当前卡片的规则 ID');
 if(typeof rule.name!=='string'||typeof rule.enabled!=='boolean'||!Number.isInteger(rule.priority)||typeof rule.targetFolder!=='string'||typeof rule.renameTemplate!=='string'||!rule.condition||typeof rule.condition!=='object'||Array.isArray(rule.condition))throw Error('请填写完整的规则名称、状态、优先级、条件与动作');
 return rule as Rule;
}
const signature=(value:Rule)=>JSON.stringify(value,(_key,item)=>item&&typeof item==='object'&&!Array.isArray(item)?Object.fromEntries(Object.entries(item).sort(([a],[b])=>a.localeCompare(b))):item);
function RuleCard({rule,color,saved,visible,expanded,onOpen,onClose,onSave,onDelete,onToggle,roots,rootId,profiles,call,onDuplicate,selectionMode,selected,onSelect}:{rule:Rule;color:string;saved:boolean;visible:boolean;expanded:boolean;onOpen:()=>void;onClose:()=>void;onSave:Props['onSave'];onDelete:()=>void;selectionMode:boolean;selected:boolean;onSelect:()=>void;onToggle:Props['onToggle'];roots:Root[];rootId:string;profiles:Profile[];call:Call;onDuplicate:Props['onDuplicate']}){
 const dialog=useRef<HTMLDialogElement>(null);
 useEffect(()=>{const element=dialog.current;if(!element)return;if(expanded&&!element.open)element.showModal();else if(!expanded&&element.open)element.close();},[expanded]);
 const [variableError,setVariableError]=useState('');
 const [draft,setDraft]=useState(rule),[advanced,setAdvanced]=useState(false),[json,setJson]=useState(''),[pending,setPending]=useState(false),[error,setError]=useState(''),[notice,setNotice]=useState('');
 const [toggling,setToggling]=useState(false),[optimisticEnabled,setOptimisticEnabled]=useState<boolean|null>(null),[toggleError,setToggleError]=useState('');
 const toggleLock=useRef(false),enabled=optimisticEnabled??(saved?rule.enabled:draft.enabled),working=pending||toggling;
 let dirty=!saved;try{dirty=dirty||signature(advanced?parseRule(json,rule.id):draft)!==signature(rule);}catch{dirty=true;}
 const [testResult,setTestResult]=useState<RuleTestResult|null>(null),[testFilter,setTestFilter]=useState('all');
 const testGeneration=useRef(0);useEffect(()=>{testGeneration.current++;setTestResult(null);},[rootId]);
 const change=(value:Rule)=>{setTestResult(null);setDraft(value);setError('');setNotice('');};
 function switchMode(value:boolean){if(value===advanced)return;try{if(value)setJson(JSON.stringify(draft,null,2));else setDraft(parseRule(json,rule.id));setAdvanced(value);setError('');}catch(e){setError(String(e));}}
 async function save(){setError('');setToggleError('');setNotice('');setPending(true);try{if(!advanced&&variableError)throw Error(variableError);const value=advanced?parseRule(json,rule.id):draft;await onSave(value);setDraft(value);if(advanced)setJson(JSON.stringify(value,null,2));setNotice('已保存');onClose();}catch(e){setError(String(e));}finally{setPending(false);}}
 function remove(){onDelete();}
 async function duplicate(){setPending(true);setError('');try{await onDuplicate(rule.id);onClose();}catch(e){setError(String(e));}finally{setPending(false);}}
 async function testRule(offset=0,filter='all'){const generation=++testGeneration.current;setPending(true);setError('');try{const r=advanced?parseRule(json,rule.id):draft;const result=await call<RuleTestResult>('rule_test',{rootId,rule:r,offset,filter});if(generation===testGeneration.current){setTestResult(result);setTestFilter(filter);}}catch(e){setError(String(e));}finally{setPending(false);}}
 async function toggle(){
  if(working||toggleLock.current)return;
  if(!saved){try{const current=advanced?parseRule(json,rule.id):draft;const next={...current,enabled:!current.enabled};change(next);setToggleError('');if(advanced)setJson(JSON.stringify(next,null,2));}catch{setToggleError('请先修正 JSON，再设置新规则的启用状态');}return;}
  toggleLock.current=true;const next=!rule.enabled;setOptimisticEnabled(next);setToggling(true);setToggleError('');
  try{const updated=await onToggle(rule.id,next);setDraft(current=>({...current,enabled:updated.enabled}));if(advanced)setJson(current=>{try{const parsed=parseRule(current,rule.id);return JSON.stringify({...parsed,enabled:updated.enabled},null,2);}catch{return current;}});setNotice(next?'已启用，下次预览生效':'已停用，下次预览生效');}
  catch(e){setToggleError(`状态未保存，已恢复：${String(e)}`);}
  finally{setOptimisticEnabled(null);setToggling(false);toggleLock.current=false;}
 }
 const summary=draft.condition.type==='extension'?`扩展名等于 .${String(draft.condition.value??'').replace(/^\./,'')}`:draft.condition.type==='nameContains'?`文件名包含「${String(draft.condition.value??'')}」`:draft.condition.type==='sizeGreater'?`文件大小 > ${Number(draft.condition.value||0).toLocaleString()} 字节`:'自定义组合条件';
 return <><article hidden={!visible} className={`compact-rule-card ${dirty?'has-changes':''} ${enabled?'':'is-off'} ${selected?'is-selected':''}`} data-tone={color} data-rule-id={rule.id}>
 <button className="compact-rule-open" disabled={toggling} onClick={onOpen} aria-label={`编辑规则：${draft.name||'未命名规则'}`} aria-haspopup="dialog"><span className="compact-rule-top"><span className="rule-card-icon"><FileText size={18}/></span><strong title={draft.name}>{draft.name||'未命名规则'}</strong></span><span className="compact-rule-condition" title={summary}><ListFilter size={13}/><span>{summary}</span></span><span className="compact-rule-target" title={draft.targetFolder}><Folder size={13}/><span>{draft.targetFolder||'未设置目标目录'}</span></span><span className="compact-rule-bottom"><span>优先级 {draft.priority}{dirty?' · 未保存':''}</span><span>点击编辑 <ArrowRight size={12}/></span></span></button>
 <div className="compact-rule-controls"><RuleSwitch enabled={enabled} busy={toggling} disabled={pending} label={`启用规则：${draft.name||'未命名规则'}`} onToggle={()=>void toggle()}/></div><div className="compact-rule-manage">{selectionMode&&<label><input type="checkbox" aria-label={`选择规则：${draft.name}`} checked={selected} disabled={working} onChange={onSelect}/>选择</label>}<button className="rule-delete-shortcut" aria-label={`删除规则：${draft.name}`} title="删除规则" disabled={working} onClick={remove}><Trash2 size={13}/><span>删除</span></button></div>{toggleError&&<div className="compact-rule-toggle-error" role="alert">{toggleError}</div>}</article>
 <dialog ref={dialog} className="rule-dialog" data-tone={color} aria-label="编辑规则" onCancel={e=>{e.preventDefault();if(!working)onClose();}} onClose={onClose}><div className="rule-dialog-bar"><span className="rule-editor-title"><FileText size={17}/><span>{saved?'编辑规则':'新建规则'}<small>{!saved?'尚未保存':dirty?'有未保存的修改':'已保存'}</small></span></span><button aria-label="关闭编辑" disabled={working} onClick={onClose}><X size={17}/></button></div>
 <article className={`editable-rule-card ${dirty?'has-changes':''}`} aria-label={`规则卡片：${draft.name||'未命名规则'}`}>
  <div className="rule-mode-tabs" aria-label="编辑方式"><button aria-pressed={!advanced} disabled={working} onClick={()=>switchMode(false)}>可视化</button><button aria-pressed={advanced} disabled={working} onClick={()=>switchMode(true)}>高级 JSON</button></div>
  <fieldset className={`rule-card-fields rule-editor-grid ${advanced?'is-json':''}`} disabled={working}>
   {advanced?<label className="rule-json-label">规则配置<textarea aria-label="规则JSON" spellCheck={false} value={json} onChange={e=>{setJson(e.target.value);setTestResult(null);setError('');setNotice('');}}/><small>支持 AND / OR / NOT 组合条件</small></label>:<>
    <div className="rule-name-row rule-editor-basics"><label>规则名称<input autoFocus value={draft.name} onChange={e=>change({...draft,name:e.target.value})}/></label><label>优先级<input type="number" value={draft.priority} onChange={e=>change({...draft,priority:Number(e.target.value)})}/></label><label>所属方案<select value={draft.profileId||'default'} onChange={e=>change({...draft,profileId:e.target.value})}>{profiles.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</select></label></div>
    <section className="rule-card-section rule-editor-match"><h4><ListFilter size={13}/> 匹配条件</h4><ConditionEditor value={draft.condition} onChange={condition=>change({...draft,condition})}/></section>
    <section className="rule-card-section rule-editor-action" data-action={draft.action||'move'}><h4><Folder size={13}/> 整理方式</h4>
     <label className="workflow-check"><input type="checkbox" checked={!!draft.actions?.length} onChange={e=>change({...draft,actions:e.target.checked?[{action:draft.action||'move',targetRootId:draft.targetRootId,targetFolder:draft.targetFolder,renameTemplate:draft.renameTemplate}]:[]})}/>使用多个动作，按顺序处理</label>
     {draft.actions?.length?<ActionChainEditor steps={draft.actions} roots={roots} onChange={actions=>change({...draft,actions})}/>:<>     <label>处理动作<select value={draft.action||'move'} onChange={e=>change({...draft,action:e.target.value as Rule['action']})}><option value="move">移动（可同时重命名）</option><option value="copy">复制</option><option value="rename">仅重命名，保留原目录</option><option value="ignore">忽略匹配文件</option><option value="recycle">回收暂存（应用内，可撤销）</option></select></label>
     {!['rename','ignore','recycle'].includes(draft.action||'move')&&<><label>目标授权目录<select value={draft.targetRootId||''} onChange={e=>change({...draft,targetRootId:e.target.value||null})}><option value="">与源目录相同</option>{roots.map(root=><option key={root.id} value={root.id}>{root.path}</option>)}</select></label><label>目标文件夹<input placeholder="例如：资料/{year}/{month}；. 表示根目录" value={draft.targetFolder} onChange={e=>change({...draft,targetFolder:e.target.value})}/></label><label className="workflow-check"><input type="checkbox" checked={draft.preserveStructure||false} onChange={e=>change({...draft,preserveStructure:e.target.checked})}/>保留源目录层级</label></>}
     {!['ignore','recycle'].includes(draft.action||'move')&&<><label>命名模板<input value={draft.renameTemplate} onChange={e=>change({...draft,renameTemplate:e.target.value})}/></label><label>目标冲突<select value={draft.conflict||'skip'} onChange={e=>change({...draft,conflict:e.target.value as Rule['conflict']})}><option value="skip">保留已有文件，冲突项不执行</option><option value="backupReplace">先备份原目标再替换（可撤销，仅单动作）</option><option value="autoRename">自动添加序号，例如 文件 (2).pdf</option></select></label></>}
</>}
     <details className="rule-template-details"><summary>命名变量说明</summary><small className="rule-template-help">变量：{'{filename} {extension} {year} {month} {day} {created} {modified} {counter} {counter:4} {parent} {subdir} {name} {stem} {ext} {seq:3}'}。filename 不含扩展名；counter 默认三位补零。支持 {'{filename|upper} {filename|lower} {filename|replace:空格:_}'}。年月日取文件修改时间、本机时区；created/modified 输出本机时区的日期与时间。</small></details>
     <label>自定义变量（每行 名称=值；使用 {'{env:项目}'}）<textarea rows={3} defaultValue={Object.entries(draft.variables||{}).map(([k,v])=>`${k}=${v}`).join('\n')} key={draft.id} onBlur={e=>{try{const variables:Record<string,string>={};for(const line of e.target.value.split(/\r?\n/).filter(x=>x.trim())){const pos=line.indexOf('=');if(pos<1)throw Error();const key=line.slice(0,pos).trim();if(Object.prototype.hasOwnProperty.call(variables,key))throw Error();variables[key]=line.slice(pos+1).trim();}setVariableError('');change({...draft,variables});}catch{setVariableError('请修正自定义变量格式：每行一个 名称=值，名称不能重复');e.target.setCustomValidity('每行填写 名称=值，例如 项目=客户甲');e.target.reportValidity();}}} onInput={e=>e.currentTarget.setCustomValidity('')}/></label><small>自定义变量随规则保存，不读取系统环境变量。目标始终为授权根内的相对路径；网络位置请先通过目录选择器授权。备份替换会增加一项备份步骤，需完整选择。</small>
    </section>
    <details className="rule-editor-scope"><summary>适用源目录 <span>默认跟随方案，可单独限制</span></summary>     <label>适用源目录（不选择则跟随方案）</label><div className="rule-root-scope">{roots.map(root=><label key={root.id}><input type="checkbox" checked={(draft.sourceRootIds||[]).includes(root.id)} onChange={e=>change({...draft,sourceRootIds:e.target.checked?[...(draft.sourceRootIds||[]),root.id]:(draft.sourceRootIds||[]).filter(id=>id!==root.id)})}/>{root.name}</label>)}{!roots.length&&<small>先添加目录后，可限制这条规则的适用范围。</small>}</div>
</details>
   </>}
  </fieldset>
  <div className="rule-card-fields"><button className="rule-test-button" disabled={!rootId||working} onClick={()=>void testRule()}>试算当前扫描目录</button>{testResult&&<RuleTestResults result={testResult} filter={testFilter} busy={working} onPage={(offset,filter)=>void testRule(offset,filter)}/>}</div>
 </article><div className="rule-editor-footer"><div className="rule-card-feedback">{error||toggleError?<span className="rule-card-error" role="alert">{error||toggleError}</span>:notice?<span className="rule-card-success"><Check size={12}/>{notice}</span>:<span>{dirty?'修改后请保存此卡片':'按优先级首次匹配'}</span>}</div>
  <div className="rule-card-actions"><button className="primary" disabled={working} onClick={()=>void save()}>{pending?<LoaderCircle size={14} className="rule-saving"/>:<Check size={14}/>} 验证并保存</button>{saved&&<button disabled={working} onClick={()=>void duplicate()}>复制规则</button>}<button disabled={working} title={saved?'删除此规则':'丢弃未保存的卡片'} onClick={()=>void remove()}><Trash2 size={14}/>{saved?'删除规则':'移除卡片'}</button></div>
 <div className="rule-dialog-note">{saved?'启停在卡片上设置；其他修改点击保存后生效。':'新规则需保存后生效。'}关闭面板保留草稿。</div></div></dialog></>;
}
export function RulesPanel({active,rules,onSave,onDelete,onToggle,roots,rootId,profiles,profileId,call,onProfileChange,onRefresh,onDuplicate}:Props){
 const [newRules,setNewRules]=useState<Rule[]>([]),[openId,setOpenId]=useState<string|null>(null);
 const [search,setSearch]=useState(''),[manageProfiles,setManageProfiles]=useState(false),[pageError,setPageError]=useState('');
 const [selectionMode,setSelectionMode]=useState(false),[selectedIds,setSelectedIds]=useState(new Set<string>()),[deleting,setDeleting]=useState<Rule[]>([]),[deleteBusy,setDeleteBusy]=useState(false),[deleteError,setDeleteError]=useState(''),[deleteNotice,setDeleteNotice]=useState('');
 const deleteLock=useRef(false);
 useEffect(()=>{setSelectedIds(new Set());},[profileId,search]);
 const cardColors=useRef<Map<string,string>|null>(null);
 if(cardColors.current===null)cardColors.current=loadCardColors();
 const colorMap=cardColors.current;
 const savedIds=new Set(rules.map(r=>r.id));
 const cards=[...rules,...newRules.filter(r=>!savedIds.has(r.id))];
 for(const rule of cards)if(!colorMap.has(rule.id))colorMap.set(rule.id,CARD_COLORS[colorMap.size%CARD_COLORS.length]);
 const colorAssignments=JSON.stringify([...colorMap]);
 useEffect(()=>{try{localStorage.setItem(COLOR_STORAGE_KEY,colorAssignments);}catch{/* Keep in-memory colors if local preferences cannot be saved. */}},[colorAssignments]);
 const add=()=>{const rule=createRule(profileId);setNewRules(current=>[...current,rule]);setOpenId(rule.id);};
 const isVisible=(rule:Rule)=>(rule.profileId||'default')===profileId&&`${rule.name} ${rule.targetFolder}`.toLowerCase().includes(search.toLowerCase());
 const visibleCards=cards.filter(isVisible);
 const selectedVisible=visibleCards.filter(r=>selectedIds.has(r.id));
 function requestDelete(items:Rule[]){setDeleteNotice('');setDeleteError('');setDeleting(items);}
 async function confirmDelete(){if(deleteLock.current)return;deleteLock.current=true;setDeleteBusy(true);setDeleteError('');const remaining=[...deleting];let removed=0;try{for(const rule of deleting){if(savedIds.has(rule.id))await onDelete(rule.id);setNewRules(current=>current.filter(r=>r.id!==rule.id));setSelectedIds(current=>{const next=new Set(current);next.delete(rule.id);return next;});setOpenId(current=>current===rule.id?null:current);remaining.shift();removed++;}setDeleting([]);setDeleteNotice(`已删除 ${removed} 条规则，未修改任何文件`);}catch(e){setDeleting(remaining);setDeleteError(`${removed?`已删除 ${removed} 条；`:''}其余规则未删除：${String(e)}`);}finally{deleteLock.current=false;setDeleteBusy(false);}}
 async function transferRules(importing:boolean){setPageError('');try{if(importing){const id=await call<string|null>('rules_import');await onRefresh();if(id)onProfileChange(id);}else await call('rules_export',{profileId});}catch(e){setPageError(String(e));}}
 return <section className="rules rules-card-page" hidden={!active}>
  <div className="panel-head"><b>整理规则 <span>{rules.filter(r=>(r.profileId||'default')===profileId).length} 条已保存</span><span className="rule-enabled-count">{rules.filter(r=>r.enabled&&(r.profileId||'default')===profileId).length} 条启用</span></b><div className="workflow-toolbar"><select aria-label="规则方案" value={profileId} onChange={e=>onProfileChange(e.target.value)}>{profiles.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</select><button onClick={()=>setManageProfiles(true)}>管理方案</button><button onClick={()=>void transferRules(true)}>导入</button><button onClick={()=>void transferRules(false)}>导出</button><button aria-pressed={selectionMode} onClick={()=>{setSelectionMode(!selectionMode);setSelectedIds(new Set());}}>{selectionMode?'完成管理':'批量管理'}</button><button onClick={add}><Plus size={15}/> 新建规则</button></div></div>
  <div className="workflow-summary"><input className="rules-search" aria-label="搜索规则" placeholder="搜索规则名称或目标目录" value={search} onChange={e=>setSearch(e.target.value)}/><span>当前方案：{profiles.find(p=>p.id===profileId)?.name||'默认方案'}{profiles.find(p=>p.id===profileId)?.enabled===false?' · 已停用':''}</span>{selectionMode&&<div className="rule-batch-actions"><button onClick={()=>setSelectedIds(new Set(visibleCards.map(r=>r.id)))}>全选当前结果</button><button disabled={!selectedVisible.length} onClick={()=>setSelectedIds(new Set())}>清空选择</button><span>已选 {selectedVisible.length} 条</span><button className="rule-danger-button" disabled={!selectedVisible.length} onClick={()=>requestDelete(selectedVisible)}>删除所选规则</button></div>}</div>{deleteNotice&&<div className="rule-delete-notice" role="status">{deleteNotice}</div>}{pageError&&<div className="error" role="alert">{pageError}</div>}
  <div className="rules-grid-caption"><span>点击规则卡片，打开编辑面板</span><span>保存规则不会执行文件操作</span></div>
  <div className="rules-grid-scroll"><div className="rules-grid" aria-label="规则卡片网格">
   {cards.map(rule=><RuleCard key={rule.id} rule={rule} color={colorMap.get(rule.id)!} visible={isVisible(rule)} saved={savedIds.has(rule.id)} expanded={active&&isVisible(rule)&&openId===rule.id} roots={roots} rootId={rootId} profiles={profiles} call={call} onDuplicate={onDuplicate} selectionMode={selectionMode} selected={selectionMode&&selectedIds.has(rule.id)} onSelect={()=>setSelectedIds(current=>{const next=new Set(current);next.has(rule.id)?next.delete(rule.id):next.add(rule.id);return next;})} onOpen={()=>setOpenId(rule.id)} onClose={()=>setOpenId(current=>current===rule.id?null:current)} onSave={onSave} onToggle={onToggle} onDelete={()=>{if(!savedIds.has(rule.id)){setNewRules(current=>current.filter(r=>r.id!==rule.id));setOpenId(null);}else requestDelete([rule]);}}/>)}
   <button className="add-rule-tile" aria-label="添加规则卡片" onClick={add}><span><Plus size={25}/></span><b>{cards.length?'添加规则':'创建第一条规则'}</b><small>点击创建并编辑</small></button>
  </div></div>
  <Modal open={active&&deleting.length>0} title={deleting.length>1?'批量删除规则':'删除规则'} busy={deleteBusy} onClose={()=>{setDeleting([]);setDeleteError('');}} actions={<><button disabled={deleteBusy} onClick={()=>{setDeleting([]);setDeleteError('');}}>取消</button><button className="rule-danger-button" disabled={deleteBusy} onClick={()=>void confirmDelete()}>{deleteBusy?'正在删除…':'确认删除'}</button></>}><p>确定删除以下 <b>{deleting.length}</b> 条规则？</p><ul className="rule-delete-list">{deleting.map(rule=><li key={rule.id}>{rule.name||'未命名规则'}</li>)}</ul><p>仅删除规则配置，不会删除或修改任何文件。删除后无法恢复，请确认所选规则。</p>{deleteError&&<div className="workflow-dialog-error" role="alert">{deleteError}</div>}</Modal>
  <ProfilesManager open={active&&manageProfiles} onClose={()=>setManageProfiles(false)} profiles={profiles} roots={roots} currentId={profileId} call={call} onRefresh={onRefresh} onSelect={onProfileChange}/>
 </section>;
}

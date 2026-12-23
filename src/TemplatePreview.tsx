import {useEffect,useMemo,useRef,useState} from 'react';
import type {Call} from './domain';
import type {Rule} from './RulesPanel';
export function TemplatePreview({active,rule,call}:{active:boolean;rule:Rule;call:Call}){
 const [paths,setPaths]=useState<string[]>([]),[error,setError]=useState(''),[updating,setUpdating]=useState(false);
 const ruleRef=useRef(rule);ruleRef.current=rule;
 const templateKey=useMemo(()=>JSON.stringify({action:rule.action,actions:rule.actions,targetRootId:rule.targetRootId,targetFolder:rule.targetFolder,renameTemplate:rule.renameTemplate,variables:rule.variables,preserveStructure:rule.preserveStructure,conflict:rule.conflict}),[rule.action,rule.actions,rule.targetRootId,rule.targetFolder,rule.renameTemplate,rule.variables,rule.preserveStructure,rule.conflict]);
 useEffect(()=>{if(!active)return;let live=true;setUpdating(true);const timer=setTimeout(()=>void call<string[]>('rule_template_preview',{rule:ruleRef.current}).then(value=>{if(live){setPaths(value);setError('');setUpdating(false);}}).catch(e=>{if(live){setPaths([]);setError(String(e));setUpdating(false);}}),280);return()=>{live=false;clearTimeout(timer);};},[active,templateKey,call]);
 return <aside className="template-preview lh-tpl-preview"><span className="lh-tpl-label">示意预览</span><div className={`lh-tpl-items${updating?' is-updating':''}`}>{paths.length?paths.map((path,index)=><span key={index} className="lh-tpl-step">{paths.length>1&&<em>#{index+1}</em>}<code>{path}</code></span>):error?<span className="rule-card-error">{error}</span>:<span className="lh-tpl-muted">输入目标或命名模板后实时演示</span>}</div><span className="lh-tpl-note">{updating?'正在更新…':'示意文件，非实际操作'}</span></aside>;
}

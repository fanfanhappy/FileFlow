import {useEffect,useMemo,useRef,useState} from 'react';
import type {Call} from './domain';
import type {Rule} from './RulesPanel';
export function TemplatePreview({active,rule,call}:{active:boolean;rule:Rule;call:Call}){
 const [paths,setPaths]=useState<string[]>([]),[error,setError]=useState('');
 const ruleRef=useRef(rule);ruleRef.current=rule;
 const templateKey=useMemo(()=>JSON.stringify({action:rule.action,actions:rule.actions,targetRootId:rule.targetRootId,targetFolder:rule.targetFolder,renameTemplate:rule.renameTemplate,variables:rule.variables,preserveStructure:rule.preserveStructure,conflict:rule.conflict}),[rule.action,rule.actions,rule.targetRootId,rule.targetFolder,rule.renameTemplate,rule.variables,rule.preserveStructure,rule.conflict]);
 useEffect(()=>{if(!active)return;let live=true;const timer=setTimeout(()=>void call<string[]>('rule_template_preview',{rule:ruleRef.current}).then(value=>{if(live){setPaths(value);setError('');}}).catch(e=>{if(live){setPaths([]);setError(String(e));}}),280);return()=>{live=false;clearTimeout(timer);};},[active,templateKey,call]);
 return <aside className="template-preview"><strong>路径与命名示例</strong><small>示例目录 / 季度报告.pdf · 150 KB · 日期使用本机当前时间，序号为001</small>{paths.map((path,index)=><p key={index}>第 {index+1} 步：<code>{path}</code></p>)}{error&&<p className="rule-card-error">{error}</p>}<small>仅演示模板，不读取文件。目标授权、实际文件日期及冲突以整理预览为准。</small></aside>;
}

import {useRuleSort} from './useRuleSort';
import './rule-sort.css';
import {useEditSession} from './EditSessions';
import {TargetLocation} from './TargetLocation';
import {RootWriteAccess} from './RootWriteAccess';
import {TemplatePreview} from './TemplatePreview';
import {Select} from './Select';
import React, {useCallback,useEffect,useMemo,useRef,useState} from 'react';
import {AlertTriangle,ArrowDown,ArrowRight,ArrowUp,Check,ChevronDown,Copy,GripVertical,LoaderCircle,MoreHorizontal,Play,Plus,Search,SlidersHorizontal,Sparkles,Trash2,X} from 'lucide-react';
import {Modal} from './Modal';
import {displayPath,formatRootLabel} from './Presentation';
import {RuleTestResults,type RuleTestResult,type ConditionExplanation} from './RuleTestResults';
import {ActionChainEditor,type ActionStep} from './ActionChainEditor';
import {ConditionEditor} from './ConditionEditor';
const ProfilesManager=React.lazy(()=>import('./ProfilesManager').then(m=>({default:m.ProfilesManager})));
import type {Call,Profile,Root} from './domain';
import type {SettingsValues} from './settings';
import './rules.css';
import './rules-compact.css';
import './rules-colors.css';
import './rules-refinement.css';
import './rules-editor.css';

export type SubfolderMode='recursiveFiles'|'topLevelOnly'|'topLevelWithFolders';
export type Rule={id:string;name:string;enabled:boolean;priority:number;condition:Record<string,unknown>;targetFolder:string;renameTemplate:string;action?:'move'|'copy'|'rename'|'recycle'|'ignore';actions?:ActionStep[];profileId?:string;sourceRootIds?:string[];targetRootId?:string|null;variables?:Record<string,string>;conflict?:'skip'|'autoRename'|'backupReplace';preserveStructure?:boolean;subfolderMode?:SubfolderMode};
export type DraftSeed={name:string;condition:Record<string,unknown>;targetFolder:string;revision:number;rule?:Rule};
type RuleHitSummary={ruleId:string;ruleName:string;enabled:boolean;matched:number;sampleFiles:string[]};
type ProfileSimulation={rootId:string;rootName:string;totalFiles:number;matchedFiles:number;unmatchedFiles:number;skipped:number;scannedAt:number;byRule:RuleHitSummary[];unmatchedSamples:string[]};
type RuleWarning={kind:'catchall'|'shadowed'|'duplicate';message:string;fix?:'toBottom'|'above';targetRuleId?:string};
type CopySource={profileId:string;label:string;kind:'folder'|'profile';count:number};
type Props={onFolderChange?:(id:string)=>void;profileManagerRequest?:{tab:'settings'|'templates'|'backups';revision:number};draftSeed?:DraftSeed;onDraftSeedHandled?:()=>void;openRequest?:{id:string|null;name:string;revision:number};returnTaskLabel?:string;onReturnTask?:()=>Promise<void>;onPreviewProfile?:(targetRootId?:string)=>void;onRootsChange?:(roots:Root[])=>void;defaults?:SettingsValues;active:boolean;rules:Rule[];roots:Root[];rootId:string;activeFolderName?:string;folderEmptyMode?:boolean;sharedRootNames?:string[];copySources?:CopySource[];onCopyRulesFromSource?:(sourceProfileId:string,sourceLabel:string)=>Promise<void>;onImportTemplateIntoFolder?:(templateId:string)=>Promise<void>;onDuplicateAsDedicated?:()=>Promise<void>;profiles:Profile[];profileId:string;call:Call;onProfileChange:(id:string)=>void;onRefresh:()=>Promise<void>;onSave:(rule:Rule)=>Promise<Rule|void>;onDelete:(id:string)=>Promise<void>;onToggle:(id:string,enabled:boolean)=>Promise<Rule>;onDuplicate:(id:string)=>Promise<void>};

const FILE_TYPE_EXTS:Record<string,Set<string>>={
 image:new Set(['jpg','jpeg','png','gif','webp','svg','bmp','tif','tiff','heic']),
 document:new Set(['pdf','doc','docx','txt','md','xls','xlsx','ppt','pptx','csv','rtf']),
 video:new Set(['mp4','mov','avi','mkv','webm']),
 audio:new Set(['mp3','wav','flac','aac','ogg','m4a']),
 archive:new Set(['zip','7z','rar','tar','gz','bz2','xz']),
};

function ruleExts(c:Rule['condition']):string[]|null{
 if(c.type==='extension'&&typeof c.value==='string'){const v=c.value.trim().replace(/^\./,'').toLowerCase();return v?[v]:null;}
 if(c.type==='extensions'&&Array.isArray(c.values)){const list=(c.values as string[]).map(s=>String(s).trim().replace(/^\./,'').toLowerCase()).filter(Boolean);return list.length?list:null;}
 return null;
}

function sameScope(a:Rule,b:Rule){
 const sa=(a.sourceRootIds||[]).slice().sort().join(',');
 const sb=(b.sourceRootIds||[]).slice().sort().join(',');
 return sa===''||sa===sb;
}

function analyzeRuleWarnings(orderedSaved:Rule[]):Map<string,RuleWarning>{
 const warnings=new Map<string,RuleWarning>();
 const enabled=orderedSaved.filter(r=>r.enabled);
 for(let i=0;i<enabled.length;i++){
  const cur=enabled[i];
  if(cur.condition.type==='always'){
   const shadowedBelow=enabled.slice(i+1).filter(next=>sameScope(cur,next));
   if(shadowedBelow.length>0){
    warnings.set(cur.id,{kind:'catchall',message:`兜底规则排在第 #${i+1} 位，会提前拦截下方 ${shadowedBelow.length} 条规则`,fix:'toBottom'});
   }
  }
  for(let j=0;j<i;j++){
   const prev=enabled[j];
   if(!sameScope(prev,cur))continue;
   if(prev.condition.type==='always'){
    warnings.set(cur.id,{kind:'shadowed',message:`已被上方 #${j+1}「${prev.name}」（兜底）提前拦截，本规则不会生效`,fix:'above',targetRuleId:prev.id});
    break;
   }
   if(prev.condition.type==='fileType'&&typeof prev.condition.value==='string'){
    const exts=ruleExts(cur.condition);
    const set=FILE_TYPE_EXTS[prev.condition.value];
    if(exts&&set&&exts.every(e=>set.has(e))){
     warnings.set(cur.id,{kind:'shadowed',message:`上方 #${j+1}「${prev.name}」已覆盖此扩展名，建议移到其上方`,fix:'above',targetRuleId:prev.id});
     break;
    }
   }
   const prevExts=ruleExts(prev.condition),curExts=ruleExts(cur.condition);
   if(prevExts&&curExts&&curExts.every(e=>prevExts.includes(e))&&JSON.stringify(prev.condition)!==JSON.stringify(cur.condition)){
    warnings.set(cur.id,{kind:'shadowed',message:`上方 #${j+1}「${prev.name}」已覆盖此扩展名，建议移到其上方`,fix:'above',targetRuleId:prev.id});
    break;
   }
   if(JSON.stringify(prev.condition)===JSON.stringify(cur.condition)){
    warnings.set(cur.id,{kind:'duplicate',message:`与上方 #${j+1}「${prev.name}」条件完全相同，本规则不会被触发`});
    break;
   }
  }
 }
 return warnings;
}

type RulePreset={id:string;label:string;desc:string;name:string;condition:Record<string,unknown>;targetFolder:string;renameTemplate?:string;priority?:number;subfolderMode?:SubfolderMode};
const RULE_PRESETS:RulePreset[]=[
 {id:'preset-images',label:'图片按年月归类',desc:'jpg / png / webp → 图片/{year}/{month}（不拆散子文件夹）',name:'图片按年月归类',condition:{type:'fileType',value:'image'},targetFolder:'图片/{year}/{month}',subfolderMode:'topLevelOnly'},
 {id:'preset-exif',label:'照片按拍摄年月整理',desc:'优先读取 EXIF 拍摄时间，无 EXIF 自动按修改年月归档',name:'照片按拍摄年月整理',condition:{type:'fileType',value:'image'},targetFolder:'照片/{photo_year}/{photo_month}',subfolderMode:'recursiveFiles'},
 {id:'preset-keywords',label:'发票 / 合同 / 报销归档',desc:'文件名包含任一关键词自动归入财务目录',name:'发票与合同归档',condition:{type:'any',conditions:[{type:'nameContains',value:'发票'},{type:'nameContains',value:'合同'},{type:'nameContains',value:'报销'}]},targetFolder:'财务票据/{year}/{month}',subfolderMode:'recursiveFiles'},
 {id:'preset-installers',label:'安装包与镜像整理',desc:'exe / msi / dmg / iso → 安装包（不拆散子文件夹）',name:'安装包整理',condition:{type:'extensions',values:['exe','msi','dmg','iso']},targetFolder:'安装包',subfolderMode:'topLevelOnly'},
 {id:'preset-old',label:'30 天以上旧文件归档',desc:'长期未修改文件按年份归档，一级子文件夹整体移入不拆散',name:'历史旧文件归档',condition:{type:'olderThanDays',value:30},targetFolder:'历史归档/{year}',subfolderMode:'topLevelWithFolders'},
 {id:'preset-catchall',label:'其余文件兜底归档',desc:'放在末尾，兜底接住未命中顶层文件（不拆散子文件夹）',name:'其余文件兜底',condition:{type:'always'},targetFolder:'其他文件',priority:1,subfolderMode:'topLevelOnly'},
];

function seedFromFilePath(filePath:string,mode:'ext'|'keyword'|'dir'):{name:string;condition:Record<string,unknown>;targetFolder:string}{
 const norm=filePath.replace(/\\/g,'/');
 const parts=norm.split('/').filter(Boolean);
 const fileName=parts[parts.length-1]||norm;
 const parentDir=parts.length>1?parts.slice(0,-1).join('/'):'';
 const dot=fileName.lastIndexOf('.');
 const ext=dot>0?fileName.slice(dot+1).toLowerCase():'';
 const stem=dot>0?fileName.slice(0,dot):fileName;
 if(mode==='dir'&&parentDir){
  const leafDir=parts[parts.length-2]||parentDir;
  return {name:`整理目录：${leafDir}`,condition:{type:'subdirectory',value:parentDir},targetFolder:`${leafDir}归档`};
 }
 if(mode==='keyword'){
  const token=stem.split(/[_\-\s.()（）【】[\]]+/).find(s=>s.length>=2)||stem.slice(0,12);
  return {name:`包含「${token}」的文件`,condition:{type:'nameContains',value:token},targetFolder:`${token}归档`};
 }
 if(ext){
  return {name:`按类型整理 .${ext}`,condition:{type:'extension',value:ext},targetFolder:`${ext.toUpperCase()}归档`};
 }
 return {name:`整理文件：${fileName}`,condition:{type:'nameEquals',value:fileName},targetFolder:'文件归档'};
}
const CARD_COLORS=['violet','cyan','gold','green','orange','rose','teal','indigo'];
const COLOR_STORAGE_KEY='fileflow.rule-colors.v1';
function loadCardColors():Map<string,string>{try{const value:unknown=JSON.parse(localStorage.getItem(COLOR_STORAGE_KEY)||'[]');if(!Array.isArray(value))return new Map();return new Map(value.filter((entry):entry is [string,string]=>Array.isArray(entry)&&entry.length===2&&typeof entry[0]==='string'&&typeof entry[1]==='string'&&CARD_COLORS.includes(entry[1])).slice(0,5000));}catch{return new Map();}}
function RuleSwitch({enabled,busy,disabled,label,onToggle}:{enabled:boolean;busy:boolean;disabled?:boolean;label:string;onToggle:()=>void}){return <button type="button" role="switch" aria-label={label} aria-checked={enabled} aria-busy={busy} disabled={disabled||busy} className={`lh-rule-check${enabled?' is-on':''}`} title={busy?'正在保存状态':enabled?'已启用（点击停用）':'已停用（点击启用）'} onClick={e=>{e.stopPropagation();onToggle();}}>{busy?<LoaderCircle size={11} className="rule-saving"/>:enabled?<Check size={11} strokeWidth={2.6}/>:null}</button>;}

function renderConditionPills(c:Rule['condition']){
 const v=String(c.value??'').trim();
 if(c.type==='always')return <span className="lh-cond-tag is-catchall">其余全部文件</span>;
 if(c.type==='extension'&&v)return <><span className="lh-cond-tag">.{v.replace(/^\./,'')}</span></>;
 if(c.type==='extensions'&&Array.isArray(c.values)){
  const list=(c.values as string[]).map(x=>String(x).trim().replace(/^\./,'')).filter(Boolean);
  return <>{list.slice(0,4).map(ext=><span key={ext} className="lh-cond-tag">.{ext}</span>)}{list.length>4&&<span className="lh-cond-tag is-text">+{list.length-4}</span>}</>;
 }
 if(c.type==='fileType'&&v)return <span className="lh-cond-tag is-text">{fileTypeZh[v]||v}</span>;
 if(c.type==='nameContains'&&v)return <><span>名称含</span><span className="lh-cond-tag is-text">{v}</span></>;
 if(c.type==='any'&&Array.isArray(c.conditions)){
  const list=c.conditions as Rule['condition'][];
  if(list.length>0&&list.every(item=>item.type==='nameContains'&&typeof item.value==='string')){
   return <><span>名称含</span>{list.slice(0,3).map((item,idx)=><span key={idx} className="lh-cond-tag is-text">{String(item.value)}</span>)}{list.length>3&&<span className="lh-cond-tag is-text">+{list.length-3}</span>}</>;
  }
 }
 return <span>{summarizeCondition(c)}</span>;
}

function describeDest(draft:Rule,roots:Root[]){
 if(draft.actions?.length)return {actionLabel:`${draft.actions.length} 步动作`,isRecycle:false,targetText:'按顺序执行'};
 const act=draft.action||'move';
 if(act==='recycle')return {actionLabel:'回收暂存',isRecycle:true,targetText:'应用内安全区'};
 if(act==='ignore')return {actionLabel:'忽略',isRecycle:false,targetText:'保持原位'};
 if(act==='rename')return {actionLabel:'重命名',isRecycle:false,targetText:draft.renameTemplate||'原目录'};
 const prefix=draft.targetRootId?`${roots.find(r=>r.id===draft.targetRootId)?.name||'指定目录'}/`:'';
 return {actionLabel:act==='copy'?'复制':'移至',isRecycle:false,targetText:`${prefix}${draft.targetFolder||'所选位置'}`};
}
const createRule=(profileId:string,defaults:SettingsValues):Rule=>({id:crypto.randomUUID(),name:'新规则',enabled:true,priority:100,condition:{type:'extension',value:'pdf'},targetFolder:'文档归档',renameTemplate:'{name}',profileId,action:'move',sourceRootIds:[],targetRootId:null,conflict:defaults.defaultConflict,preserveStructure:false,subfolderMode:'topLevelOnly'});
function parseRule(json:string,id:string):Rule {
 const value:unknown=JSON.parse(json);
 if(!value||typeof value!=='object'||Array.isArray(value))throw Error('规则配置必须是一个对象');
 const rule=value as Partial<Rule>;
 if(rule.id!==id)throw Error('请保留当前卡片的规则 ID');
 if(typeof rule.name!=='string'||typeof rule.enabled!=='boolean'||!Number.isInteger(rule.priority)||typeof rule.targetFolder!=='string'||typeof rule.renameTemplate!=='string'||!rule.condition||typeof rule.condition!=='object'||Array.isArray(rule.condition))throw Error('请填写完整的规则名称、状态、优先级、条件与动作');
 return rule as Rule;
}
const signature=(value:Rule)=>JSON.stringify(value,(_key,item)=>item&&typeof item==='object'&&!Array.isArray(item)?Object.fromEntries(Object.entries(item).sort(([a],[b])=>a.localeCompare(b))):item);
const formatVariables=(variables?:Record<string,string>)=>Object.entries(variables||{}).map(([k,v])=>`${k}=${v}`).join('\n');
function parseVariables(text:string):Record<string,string>{const variables:Record<string,string>={};for(const line of text.split(/\r?\n/).filter(x=>x.trim())){const pos=line.indexOf('=');if(pos<1)throw Error('请修正自定义变量格式：每行一个 名称=值，名称不能重复');const key=line.slice(0,pos).trim();if(!key||Object.prototype.hasOwnProperty.call(variables,key))throw Error('请修正自定义变量格式：每行一个 名称=值，名称不能重复');variables[key]=line.slice(pos+1).trim();}return variables;}
function fmtBytesShort(n:number){if(!Number.isFinite(n)||n<=0)return '0 B';const units=['B','KB','MB','GB','TB'];const i=Math.min(units.length-1,Math.floor(Math.log(n)/Math.log(1024)));return `${(n/1024**i).toFixed(i?1:0).replace(/\.0$/,'')} ${units[i]}`;}
const fileTypeZh:Record<string,string>={image:'图片',document:'文档',video:'视频',audio:'音频',archive:'压缩包',other:'其他'};
function fmtEpochDate(raw:unknown){const n=Number(raw);if(!Number.isFinite(n)||n<=0)return '?';return new Date(n*1000).toLocaleDateString('sv-SE');}
function summarizeCondition(c:Rule['condition']):string{
 const v=String(c.value??'').trim();
 switch(c.type){
  case 'always':return '兜底：匹配其余全部文件';
  case 'extension':return `扩展名等于 .${v.replace(/^\./,'')}`;
  case 'extensions':{const vals=Array.isArray(c.values)?(c.values as string[]):[];return `扩展名属于 ${vals.slice(0,4).map(x=>'.'+String(x).replace(/^\./,'')).join(' / ')}${vals.length>4?'…':''}`;}
  case 'fileType':return `文件类型：${fileTypeZh[v]||v}`;
  case 'nameEquals':return `文件名等于「${v}」`;
  case 'nameStartsWith':return `文件名以「${v}」开头`;
  case 'nameEndsWith':return `文件名以「${v}」结尾`;
  case 'nameContains':return `文件名包含「${v}」`;
  case 'nameGlob':return `通配符匹配「${v}」`;
  case 'nameRegex':return `正则匹配 /${v}/`;
  case 'pathContains':return `路径包含「${v}」`;
  case 'pathDirectory':return `所在路径等于「${v}」`;
  case 'parentDirectory':return `父目录为「${v}」`;
  case 'subdirectory':return `子目录位于「${v}」`;
  case 'sizeGreater':return `大小 > ${fmtBytesShort(Number(c.value||0))}`;
  case 'sizeLess':return `大小 < ${fmtBytesShort(Number(c.value||0))}`;
  case 'sizeBetween':return `大小 ${fmtBytesShort(Number(c.min||0))} ～ ${fmtBytesShort(Number(c.max||0))}`;
  case 'olderThanDays':return `超过 ${Number(c.days||c.value||0)} 天未修改`;
  case 'createdPeriod':return `创建于${v==='today'?'今天':v==='week'?'本周':v==='month'?'本月':v}`;
  case 'createdBetween':return `创建于 ${fmtEpochDate(c.min)} ～ ${fmtEpochDate(c.max)}`;
  case 'modifiedBefore':return `修改早于 ${fmtEpochDate(c.value)}`;
  case 'modifiedAfter':return `修改晚于 ${fmtEpochDate(c.value)}`;
  case 'hidden':return c.value===false?'非隐藏文件':'隐藏文件';
  case 'system':return c.value===false?'非系统文件':'系统文件';
  case 'readonly':return c.value===false?'可写文件':'只读文件';
  case 'downloadUrl':return `下载来源包含「${v}」`;
  case 'contentContains':return `文本内容包含「${v}」`;
  case 'all':{const list=(Array.isArray(c.conditions)?c.conditions as Rule['condition'][]:[]).map(summarizeCondition).filter(Boolean);if(!list.length)return '同时满足多个条件';if(list.length===1)return list[0];return `(${list.slice(0,3).join(' 且 ')}${list.length>3?` 等 ${list.length} 项`:''})`;}
  case 'any':{const list=(Array.isArray(c.conditions)?c.conditions as Rule['condition'][]:[]).map(summarizeCondition).filter(Boolean);if(!list.length)return '满足任一条件';if(list.length===1)return list[0];return `(${list.slice(0,3).join(' 或 ')}${list.length>3?` 等 ${list.length} 项`:''})`;}
  case 'not':return c.condition&&typeof c.condition==='object'?`排除：${summarizeCondition(c.condition as Rule['condition'])}`:'取反条件';
  default:return '自定义组合条件';
 }
}
const QUICK_VARS:[string,string,string?][]=[['{year}','年份'],['{month}','月份'],['{day}','日期'],['{photo_year}','照片年份','优先读取 EXIF 拍摄年份，缺失时自动回退文件修改年份'],['{photo_month}','照片月份','优先读取 EXIF 拍摄月份，缺失时自动回退文件修改月份'],['{ext}','扩展名'],['{stem}','原文件名'],['{counter}','序号'],['{parent}','父目录'],['{exif_year}','仅EXIF年','严格读取 EXIF 拍摄年份，缺失时归入未知年份'],['{exif_month}','仅EXIF月','严格读取 EXIF 拍摄月份，缺失时归入未知月份'],['{exif_camera}','相机型号']];
function describeRulePlain(rule:Rule,roots:Root[]){
 const cond=summarizeCondition(rule.condition);
 const conflictMap:Record<string,string>={skip:'重名时跳过保留原文件',autoRename:'重名时自动加序号',backupReplace:'重名时先备份原目标再替换'};
 const conflictText=conflictMap[rule.conflict||'skip']||'重名时跳过';
 const mode:SubfolderMode=rule.subfolderMode||'recursiveFiles';
 const scopePart=mode==='topLevelOnly'?'（仅直属文件，不拆子文件夹）':mode==='topLevelWithFolders'?'（含一级子文件夹整体移动）':rule.preserveStructure?'（递归子文件夹并保留原层级）':'';
 if(rule.actions?.length){
  return `当文件满足「${cond}」时${scopePart}，依次执行 ${rule.actions.length} 步动作链（${conflictText}）。`;
 }
 const action=rule.action||'move';
 if(action==='ignore')return `当${mode==='topLevelWithFolders'?'文件或一级子文件夹':'文件'}满足「${cond}」时${scopePart}，保持原位并忽略，不执行整理。`;
 if(action==='recycle')return `当文件满足「${cond}」时${scopePart}，移入应用内「回收暂存」区（可随时撤销恢复）。`;
 const renamePart=rule.renameTemplate&&rule.renameTemplate!=='{name}'&&rule.renameTemplate!=='{stem}.{ext}'?`按「${rule.renameTemplate}」重命名`:'保留原名称';
 if(action==='rename')return `当${mode==='topLevelWithFolders'?'文件或一级子文件夹':'文件'}满足「${cond}」时${scopePart}，在原目录内${renamePart}，${conflictText}。`;
 const rootPrefix=rule.targetRootId?`${roots.find(r=>r.id===rule.targetRootId)?.name||'指定目录'}/`:'';
 const dest=`${rootPrefix}${rule.targetFolder||'.'}`;
 return `当${mode==='topLevelWithFolders'?'文件或一级子文件夹':'文件'}满足「${cond}」时${scopePart}，${action==='copy'?'复制':'移动'}到「${dest}」，${renamePart}，${conflictText}。`;
}
function RuleCard({rule,orderRank,warning,hitInfo,onFixWarning,color,saved,visible,expanded,onOpen,onRestoreOpen,onClose,onSave,onDelete,onToggle,onMovePriority,canMoveUp,canMoveDown,onSortPointer,sortDisabled,sorting,sortPosition,isSortingSource,onDraftState,roots,rootId,profiles,call,onDuplicate,selectionMode,selected,onSelect,onRootsChange}:{orderRank?:number;warning?:RuleWarning;hitInfo?:RuleHitSummary;onFixWarning?:()=>void;onRootsChange?:Props['onRootsChange'];onMovePriority?:(delta:-1|1)=>void;canMoveUp?:boolean;canMoveDown?:boolean;onSortPointer:(e:import('react').PointerEvent<HTMLButtonElement>)=>void;sortDisabled:boolean;sorting:boolean;sortPosition?:'before'|'after';isSortingSource:boolean;onDraftState:(id:string,dirty:boolean)=>void;rule:Rule;color:string;saved:boolean;visible:boolean;expanded:boolean;onOpen:()=>void;onRestoreOpen:()=>void;onClose:()=>void;onSave:Props['onSave'];onDelete:()=>void;selectionMode:boolean;selected:boolean;onSelect:()=>void;onToggle:Props['onToggle'];roots:Root[];rootId:string;profiles:Profile[];call:Call;onDuplicate:Props['onDuplicate']}){
 const dialog=useRef<HTMLDialogElement>(null),content=useRef<HTMLElement>(null);
 useEffect(()=>{const element=dialog.current;if(!element)return;if(expanded&&!element.open)element.showModal();else if(!expanded&&element.open)element.close();},[expanded]);
 const [variableError,setVariableError]=useState('');
 const [variablesText,setVariablesText]=useState(()=>formatVariables(rule.variables));
 const [draft,setDraft]=useState(rule),[advanced,setAdvanced]=useState(false),[json,setJson]=useState(''),[pending,setPending]=useState(false),[error,setError]=useState(''),[notice,setNotice]=useState('');
 const [toggling,setToggling]=useState(false),[optimisticEnabled,setOptimisticEnabled]=useState<boolean|null>(null),[toggleError,setToggleError]=useState('');
 const toggleLock=useRef(false),enabled=optimisticEnabled??(saved?rule.enabled:draft.enabled),working=pending||toggling||sorting;
 const ruleBaseline=useRef(rule);
 let dirty=!saved;try{dirty=dirty||signature(advanced?parseRule(json,rule.id):draft)!==signature(ruleBaseline.current);}catch{dirty=true;}
 useEffect(()=>{let current:Rule;try{current=advanced?parseRule(json,rule.id):draft;}catch{return;}if(signature(current)===signature(ruleBaseline.current)||signature(current)===signature(rule)){ruleBaseline.current=rule;setDraft(rule);setVariablesText(formatVariables(rule.variables));if(advanced)setJson(JSON.stringify(rule,null,2));}else if(current.priority===ruleBaseline.current.priority&&signature({...rule,priority:ruleBaseline.current.priority})===signature(ruleBaseline.current)){ruleBaseline.current=rule;const merged={...current,priority:rule.priority};setDraft(merged);if(advanced)setJson(JSON.stringify(merged,null,2));}else setNotice('已保存的规则有更新，当前编辑草稿仍保留；请核对后再保存。');},[signature(rule)]);
 useEffect(()=>{onDraftState(rule.id,dirty);return()=>onDraftState(rule.id,false);},[rule.id,dirty,onDraftState]);
 useEditSession({id:'rule:'+rule.id,label:'规则：'+(draft.name||rule.name),page:'rules',dirty,busy:pending||toggling,show:onRestoreOpen,discard:()=>{if(!saved)onDelete();else{ruleBaseline.current=rule;setDraft(rule);setVariablesText(formatVariables(rule.variables));setJson(JSON.stringify(rule,null,2));setError('');setVariableError('');}}});
 const [singleConfirm,setSingleConfirm]=useState(false),[actionUndo,setActionUndo]=useState<Rule['actions']>(),[varMenu,setVarMenu]=useState<'dir'|'tpl'|null>(null);
 useEffect(()=>{if(!varMenu)return;const onDown=(e:MouseEvent)=>{const el=e.target instanceof Element?e.target:null;if(el?.closest('.lh-var-popover,.lh-var-btn'))return;setVarMenu(null);};document.addEventListener('pointerdown',onDown);return()=>document.removeEventListener('pointerdown',onDown);},[varMenu]);
 function singleAction(){const first=draft.actions?.[0];setActionUndo(draft.actions);change({...draft,...first,actions:[]});setSingleConfirm(false);}
 const [testRootId,setTestRootId]=useState(rootId);
 const [sourceWriteId,setSourceWriteId]=useState<string|null>(null);
 const [testResult,setTestResult]=useState<RuleTestResult|null>(null),[testFilter,setTestFilter]=useState('matched'),[testing,setTesting]=useState(false);
 const [sampleFiles,setSampleFiles]=useState<string[]>([]),[samplePath,setSamplePath]=useState(''),[liveExplain,setLiveExplain]=useState<ConditionExplanation|null>(null);
 const testGeneration=useRef(0),sampleGeneration=useRef(0),testJob=useRef("");
 useEffect(()=>{setTestRootId(rootId);testGeneration.current++;setTestResult(null);setSamplePath('');setLiveExplain(null);},[rootId]);
 useEffect(()=>{
  if(!expanded||!testRootId||!roots.some(r=>r.id===testRootId)){setSampleFiles([]);return;}
  let alive=true;
  void call<string[]>('rule_sample_files',{rootId:testRootId,limit:40}).then(list=>{if(alive&&Array.isArray(list))setSampleFiles(list);}).catch(()=>{if(alive)setSampleFiles([]);});
  return()=>{alive=false;};
 },[expanded,testRootId,roots]);
 const conditionSignature=useMemo(()=>{try{return JSON.stringify(draft.condition);}catch{return '';}},[draft.condition]);
 useEffect(()=>{
  if(!expanded||advanced||!samplePath||!testRootId||!roots.some(r=>r.id===testRootId)){sampleGeneration.current++;setLiveExplain(null);return;}
  const gen=++sampleGeneration.current;
  const timer=setTimeout(()=>{
   void call<ConditionExplanation>('rule_inspect_sample',{rootId:testRootId,relativePath:samplePath,rule:draft}).then(exp=>{if(gen===sampleGeneration.current)setLiveExplain(exp);}).catch(()=>{if(gen===sampleGeneration.current)setLiveExplain(null);});
  },180);
  return()=>{clearTimeout(timer);sampleGeneration.current++;};
 },[expanded,advanced,samplePath,testRootId,conditionSignature]);
 const change=(value:Rule)=>{testGeneration.current++;setTestResult(null);setDraft(value);setError('');setNotice('');};
 function switchMode(value:boolean){if(value===advanced)return;try{if(value){const synced=variableError?draft:{...draft,variables:parseVariables(variablesText)};setJson(JSON.stringify(synced,null,2));}else{const parsed=parseRule(json,rule.id);setDraft(parsed);setVariablesText(formatVariables(parsed.variables));setVariableError('');}setAdvanced(value);content.current?.scrollTo({top:0});setError('');}catch(e){setError(String(e));}}
 async function save(){setError('');setToggleError('');setNotice('');setPending(true);try{let value:Rule;if(advanced)value=parseRule(json,rule.id);else{const variables=parseVariables(variablesText);setVariableError('');value={...draft,variables};}const savedRule=(await onSave(value))||value;ruleBaseline.current=savedRule;setDraft(savedRule);setVariablesText(formatVariables(savedRule.variables));if(advanced)setJson(JSON.stringify(savedRule,null,2));setNotice('已保存');onClose();}catch(e){setError(String(e));}finally{setPending(false);}}
 function remove(){onDelete();}
 async function duplicate(){setPending(true);setError('');try{await onDuplicate(rule.id);onClose();}catch(e){setError(String(e));}finally{setPending(false);}}
 async function testRule(offset=0,filter='matched',reuse=false){if(testJob.current)return;const jobId=crypto.randomUUID();testJob.current=jobId;const generation=++testGeneration.current;setPending(true);setTesting(true);if(!reuse)setTestResult(null);setError('');try{const r=advanced?parseRule(json,rule.id):{...draft,variables:parseVariables(variablesText)};const result=await call<RuleTestResult>('rule_test',{rootId:testRootId,rule:r,offset,filter,testId:reuse?testResult?.testId:null,jobId});if(generation===testGeneration.current){setTestResult(result);setTestFilter(filter);if(!reuse)requestAnimationFrame(()=>{content.current?.scrollTo({top:content.current.scrollHeight,behavior:'smooth'});});}}catch(e){if(generation===testGeneration.current)setError(String(e));}finally{if(testJob.current===jobId){testJob.current="";setPending(false);setTesting(false);}}}
 async function toggle(){
  if(working||toggleLock.current)return;
  if(!saved){try{const current=advanced?parseRule(json,rule.id):draft;const next={...current,enabled:!current.enabled};change(next);setToggleError('');if(advanced)setJson(JSON.stringify(next,null,2));}catch{setToggleError('请先修正 JSON，再设置新规则的启用状态');}return;}
  toggleLock.current=true;const next=!rule.enabled;setOptimisticEnabled(next);setToggling(true);setToggleError('');
  try{const updated=await onToggle(rule.id,next);ruleBaseline.current={...ruleBaseline.current,enabled:updated.enabled};setDraft(current=>({...current,enabled:updated.enabled}));if(advanced)setJson(current=>{try{const parsed=parseRule(current,rule.id);return JSON.stringify({...parsed,enabled:updated.enabled},null,2);}catch{return current;}});setNotice(next?'已启用，下次预览生效':'已停用，下次预览生效');}
  catch(e){setToggleError(`状态未保存，已恢复：${String(e)}`);}
  finally{setOptimisticEnabled(null);setToggling(false);toggleLock.current=false;}
 }
 const supportsTemplates=draft.actions?.length?draft.actions.some(step=>['move','copy','rename'].includes(step.action)):!['ignore','recycle'].includes(draft.action||'move');
 const testRoot=roots.find(r=>r.id===testRootId);
 const needsSourceWrite=draft.actions?.length?draft.actions.some(step=>step.action!=='copy'&&step.action!=='ignore'):!['copy','ignore'].includes(draft.action||'move');
 const needsTargetWrite=draft.actions?.length?draft.actions.some(step=>step.action==='move'||step.action==='copy'):['move','copy'].includes(draft.action||'move');
 const effTargetRoot=needsTargetWrite&&!draft.actions?.length?roots.find(r=>r.id===(draft.targetRootId||testRootId||rootId)):null;
 const sourcePermBlocked=!!testRoot&&needsSourceWrite&&testRoot.access!=='readWrite';
 const targetPermBlocked=!!effTargetRoot&&needsTargetWrite&&effTargetRoot.access!=='readWrite';
 const summary=summarizeCondition(draft.condition);
 const dest=describeDest(draft,roots);
 const isCatchAll=draft.condition?.type==='always';
 const canDrag=!sortDisabled&&!working&&!selectionMode;
 const rankText=!saved?'草稿':!enabled?'—':isCatchAll?'兜底':orderRank?String(orderRank).padStart(2,'0'):'—';
 return <><article hidden={!visible} className={`compact-rule-card lh-rule-row ${dirty?'has-changes':''} ${enabled?'':'is-off'} ${selected?'is-selected':''} ${isSortingSource?'is-sort-source':''} ${sortPosition?'sort-'+sortPosition:''} ${warning?'has-warning':''}`} data-tone={color} data-rule-id={rule.id}>
 <div className="lh-rule-main">
  <RuleSwitch enabled={enabled} busy={toggling} disabled={pending||sorting} label={`启用规则：${draft.name||'未命名规则'}`} onToggle={()=>void toggle()}/>
  <button type="button" className="lh-rank-cell lh-sort-handle" disabled={!canDrag} aria-label={`调整规则顺序：${draft.name||'未命名规则'}`} title={sortDisabled?'清空搜索、退出批量管理后可排序':'按住拖动排序；也可按 Alt + ↑ / ↓；Escape 取消拖动'} onPointerDown={onSortPointer} onKeyDown={e=>{if(e.altKey&&(e.key==='ArrowUp'||e.key==='ArrowDown')){e.preventDefault();onMovePriority?.(e.key==='ArrowUp'?-1:1);}}}>
   <span className={`lh-rank-num${canDrag?' is-draggable':''}${isCatchAll&&enabled?' is-catchall':''}`}>{rankText}</span>
   <span className={`lh-rank-grip${canDrag?' is-draggable':''}`} aria-hidden="true"><GripVertical size={13}/></span>
  </button>
  <button className="compact-rule-open lh-rule-trigger" disabled={working} onClick={onOpen} aria-label={`编辑规则：${draft.name||'未命名规则'}`} aria-haspopup="dialog">
   <span className="lh-rule-identity">
    <span className="compact-rule-top">
     <strong title={draft.name}>{draft.name||'未命名规则'}</strong>
     {draft.subfolderMode==='topLevelWithFolders'&&<span className="lh-cond-tag is-text" title="一级子文件夹作为整体移动，保留内部结构">整体</span>}
     {(!draft.subfolderMode||draft.subfolderMode==='recursiveFiles')&&<span className="lh-cond-tag" title="深入各级子文件夹逐个整理内部文件">含子目录</span>}
     {saved&&dirty&&<span className="lh-draft-label">未保存</span>}
    </span>
    <span className="lh-cond-line" title={summary}>{renderConditionPills(draft.condition)}</span>
   </span>
   <span className="lh-rule-dest" title={`${dest.actionLabel} · ${dest.targetText}`}>
    <ArrowRight size={12} className="lh-dest-arrow" aria-hidden="true"/>
    <span className="lh-dest-action">{dest.actionLabel}</span>
    <span className="lh-dest-path">{dest.targetText}</span>
   </span>
  </button>
  <div className="lh-rule-aside">
   {hitInfo&&<span className={`lh-hit-count${hitInfo.matched>0?' has-hits':''}`} title={hitInfo.sampleFiles.length?`示例命中：${hitInfo.sampleFiles.join('、')}`:'当前试跑目录未命中任何文件'}>{hitInfo.matched>0?`${hitInfo.matched} 项`:'0'}</span>}
   <div className={`lh-hover-actions${selectionMode?' is-selection':''}`}>
    {selectionMode&&<label><input type="checkbox" aria-label={`选择规则：${draft.name}`} checked={selected} disabled={working} onChange={onSelect}/></label>}
    {onMovePriority&&<><button type="button" className="rule-order-btn" aria-label={`提高优先级：${draft.name}`} title="上移" disabled={!canDrag||!canMoveUp} onClick={()=>onMovePriority(-1)}><ArrowUp size={13}/></button><button type="button" className="rule-order-btn" aria-label={`降低优先级：${draft.name}`} title="下移" disabled={!canDrag||!canMoveDown} onClick={()=>onMovePriority(1)}><ArrowDown size={13}/></button></>}
    <button type="button" className="rule-delete-shortcut" aria-label={`删除规则：${draft.name}`} title="删除规则" disabled={working} onClick={remove}><Trash2 size={13}/></button>
   </div>
  </div>
 </div>
 {warning&&<div className="lh-rule-warning" role="note"><AlertTriangle size={12}/><span>{warning.message}</span>{warning.fix&&onFixWarning&&<button type="button" className="lh-rule-warning-btn" disabled={!canDrag} onClick={onFixWarning}>{warning.fix==='toBottom'?'移至末尾':'移至上方'}</button>}</div>}
 {toggleError&&<div className="compact-rule-toggle-error" role="alert">{toggleError}</div>}</article>
 <dialog ref={dialog} className="rule-dialog lh-rule-drawer" data-tone={color} aria-label="编辑规则" onCancel={e=>{if(e.target!==e.currentTarget)return;e.preventDefault();if(varMenu){setVarMenu(null);return;}if(!working)onClose();}} onClose={e=>{if(e.target===e.currentTarget){setVarMenu(null);onClose();}}}>
  <div className="rule-dialog-bar lh-re-header">
   <div className="lh-re-title-wrap">
    <input className="lh-re-title-input" aria-label="规则名称" autoFocus disabled={working} value={draft.name} placeholder="输入规则名称…" onChange={e=>change({...draft,name:e.target.value})}/>
    {(!saved||dirty)&&<span className="lh-re-state is-dirty">{!saved?'未保存':'已修改'}</span>}
   </div>
   <div className="lh-re-header-right">
    <div className="rule-mode-tabs" aria-label="编辑方式"><button type="button" aria-pressed={!advanced} disabled={working} onClick={()=>switchMode(false)}>可视化</button><button type="button" aria-pressed={advanced} disabled={working} onClick={()=>switchMode(true)}>高级 JSON</button></div>
    <button type="button" className="lh-re-close" aria-label="关闭编辑" disabled={working} onClick={onClose}><X size={16}/></button>
   </div>
  </div>
  {!advanced&&<div className="lh-re-summary" title={describeRulePlain(draft,roots)}>{describeRulePlain(draft,roots)}</div>}
  <article ref={content} className={`editable-rule-card lh-re-body ${dirty?'has-changes':''}`} aria-label={`规则卡片：${draft.name||'未命名规则'}`}>
   <fieldset className={`rule-card-fields lh-re-flow ${advanced?'is-json':''}`} disabled={working}>
    {advanced?<label className="rule-json-label">规则配置<textarea aria-label="规则JSON" spellCheck={false} value={json} onChange={e=>{const raw=e.target.value;testGeneration.current++;setJson(raw);setTestResult(null);setError('');setNotice('');try{const parsed=parseRule(raw,rule.id);setDraft(parsed);setVariablesText(formatVariables(parsed.variables));setVariableError('');}catch{/* Keep JSON text editable until syntactically valid. */}}}/><small>支持 AND / OR / NOT 组合条件；合法 JSON 会即时同步摘要，切回可视化可继续编辑</small></label>:<>
     <section className="lh-re-section rule-editor-scope-picker">
      <div className="lh-re-sec-head">
       <span className="lh-re-kw is-scope">范围</span>
       <span className="lh-re-sec-label">整理哪些层级</span>
       <div className="lh-scope-seg" role="radiogroup" aria-label="整理范围">
        {([
         ['topLevelOnly','仅当前层',false],
         ['topLevelWithFolders','含文件夹整体',!!draft.actions?.length||['copy','recycle'].includes(draft.action||'move')],
         ['recursiveFiles','深入子目录',false],
        ] as [SubfolderMode,string,boolean][]).map(([mode,label,disabled])=>{
         const active=(draft.subfolderMode||'recursiveFiles')===mode;
         return <button key={mode} type="button" role="radio" aria-checked={active} disabled={working||disabled} title={disabled?'整目录移动仅支持单动作的移动、重命名或忽略':undefined} className={active?'is-active':undefined} onClick={()=>change({...draft,subfolderMode:mode})}>{label}</button>;
        })}
       </div>
      </div>
      <p className="lh-scope-hint">{(draft.subfolderMode||'recursiveFiles')==='topLevelOnly'?'仅整理当前目录的文件，已有子文件夹保持不动，不会拆散软件或项目目录。':draft.subfolderMode==='topLevelWithFolders'?'当前层文件正常整理；一级子文件夹作为整体同盘移动，保留内部结构并支持严格校验撤销。':draft.preserveStructure?'分别整理各级子文件夹中的文件，并在目标位置保留原目录层级。':'深入各级子文件夹逐个整理文件，可能打散原有目录结构；如需保持层级请勾选下方「保留源目录层级」。'}</p>
     </section>
     <section className="lh-re-section rule-editor-match">
      <div className="lh-re-sec-head">
       <span className="lh-re-kw is-if">如果</span>
       <span className="lh-re-sec-label">文件满足以下条件</span>
       <div className="lh-re-sec-tools">
        {samplePath&&<span className="lh-re-sample-chip" title={`正在检查文件：${samplePath}`}><span>检查文件：{samplePath.split(/[\\/]/).pop()||samplePath}</span><button type="button" aria-label="退出单文件命中检查" onClick={()=>{setSamplePath('');setLiveExplain(null);}}>×</button></span>}
        {!['all','any','not','always'].includes(String(draft.condition?.type))&&<button type="button" className="lh-inline-link-btn" title="添加嵌套条件组（如 (A 且 (B 或 C))）" onClick={()=>{const childSeed=['extension','extensions'].includes(String(draft.condition?.type))?{type:'nameContains',value:''}:{type:'extension',value:'pdf'};change({...draft,condition:{type:'all',conditions:[draft.condition,{type:'any',conditions:[childSeed]}]}});}}>+ 条件组</button>}
       </div>
      </div>
      <ConditionEditor value={draft.condition} explanation={liveExplain} onChange={condition=>change({...draft,condition})}/>
     </section>
     <section className="lh-re-section rule-editor-action" data-action={draft.action||'move'}>
      <div className="lh-re-sec-head">
       <span className="lh-re-kw is-then">则</span><span className="lh-re-sec-label">执行以下整理动作</span>
       <div className="lh-re-sec-tools">
        {actionUndo&&!draft.actions?.length&&<button type="button" className="lh-inline-link-btn" onClick={()=>change({...draft,actions:actionUndo})}>恢复原动作链</button>}
        <label className="lh-re-chain-toggle"><input type="checkbox" checked={!!draft.actions?.length} onChange={e=>{if(!e.target.checked){if((draft.actions?.length||0)>1)setSingleConfirm(true);else singleAction();}else change({...draft,conflict:draft.conflict==='backupReplace'?'skip':draft.conflict,subfolderMode:draft.subfolderMode==='topLevelWithFolders'?'topLevelOnly':draft.subfolderMode,actions:actionUndo||[{action:draft.action||'move',targetRootId:draft.targetRootId,targetFolder:draft.targetFolder,renameTemplate:draft.renameTemplate}]});}}/>多个动作（高级）</label>
       </div>
      </div>
      <Modal open={singleConfirm} title="改为单动作" description="保留第一步，其余动作可通过恢复原动作链找回" onClose={()=>setSingleConfirm(false)} actions={<><button onClick={()=>setSingleConfirm(false)}>保留动作链</button><button onClick={singleAction}>保留第一步并切换</button></>}><p>当前共有 {draft.actions?.length} 个动作，切换后暂时仅使用第一步；保存规则不会执行文件操作。</p></Modal>
      {draft.actions?.length?<ActionChainEditor steps={draft.actions} roots={roots} sourceRootId={rootId||testRootId} call={call} onRootsChange={onRootsChange} onChange={actions=>change({...draft,actions})}/>:<>
       <div className="lh-re-action-row">
        <label className="lh-re-field"><span>处理动作</span><Select value={draft.action||'move'} onChange={e=>{const nextAction=e.target.value as Rule['action'];const nextMode=draft.subfolderMode==='topLevelWithFolders'&&['copy','recycle'].includes(nextAction||'move')?'topLevelOnly':draft.subfolderMode;change({...draft,action:nextAction,subfolderMode:nextMode});}}><option value="move">移动（可同时重命名）</option><option value="copy">复制</option><option value="rename">仅重命名，保留原目录</option><option value="ignore">忽略匹配文件</option><option value="recycle">回收暂存（应用内，可撤销）</option></Select></label>
        {!['ignore','recycle'].includes(draft.action||'move')&&<label className="lh-re-field"><span>目标冲突</span><Select value={draft.conflict||'skip'} onChange={e=>change({...draft,conflict:e.target.value as Rule['conflict']})}><option value="skip">重名时跳过，保留原文件</option><option value="autoRename">重名时自动加序号，如 文件 (2).pdf</option><option value="backupReplace">先备份原目标再替换（可撤销）</option></Select></label>}
       </div>
       {!['rename','ignore','recycle'].includes(draft.action||'move')&&<>
        <TargetLocation roots={roots} sourceRootId={rootId||testRootId} targetRootId={draft.targetRootId} folder={draft.targetFolder} call={call} onRootsChange={onRootsChange} onChange={value=>change({...draft,...value})} extraSlot={<button type="button" className={`lh-var-btn${varMenu==='dir'?' is-open':''}`} title="插入目录变量" onClick={()=>setVarMenu(v=>v==='dir'?null:'dir')}>{'{}'}</button>}/>
        {varMenu==='dir'&&<div className="lh-var-popover" role="group" aria-label="插入目录变量"><span>插入目录变量：</span>{QUICK_VARS.map(([token,tip,detail])=><button key={`dir-${token}`} type="button" className="var-chip" title={detail||tip} onClick={()=>{change({...draft,targetFolder:`${draft.targetFolder?`${draft.targetFolder.replace(/[\\/]+$/,'')}/`:''}${token}`});setVarMenu(null);}}>{token}<em>{tip}</em></button>)}</div>}
       </>}
       {!['ignore','recycle'].includes(draft.action||'move')&&<>
        <div className="lh-re-field is-grow">
         <div className="lh-re-field-head">
          <span>命名模板</span>
          {!['rename','ignore','recycle'].includes(draft.action||'move')&&(draft.subfolderMode||'recursiveFiles')==='recursiveFiles'&&<label className="lh-re-inline-check"><input type="checkbox" checked={draft.preserveStructure||false} onChange={e=>change({...draft,preserveStructure:e.target.checked})}/>保留源目录层级</label>}
         </div>
         <span className="lh-input-var-wrap"><input aria-label="命名模板" value={draft.renameTemplate} onChange={e=>change({...draft,renameTemplate:e.target.value})}/><button type="button" className={`lh-var-btn${varMenu==='tpl'?' is-open':''}`} title="插入命名变量" onClick={()=>setVarMenu(v=>v==='tpl'?null:'tpl')}>{'{}'}</button></span>
        </div>
        {varMenu==='tpl'&&<div className="lh-var-popover" role="group" aria-label="插入命名变量"><span>插入命名变量：</span>{QUICK_VARS.map(([token,tip,detail])=><button key={`tpl-${token}`} type="button" className="var-chip" title={detail||tip} onClick={()=>{change({...draft,renameTemplate:`${draft.renameTemplate}${token}`});setVarMenu(null);}}>{token}<em>{tip}</em></button>)}</div>}
       </>}
      </>}
      <TemplatePreview active={expanded} rule={draft} call={call}/>
     </section>
     {(supportsTemplates||!!variableError)&&<details className="rule-editor-advanced lh-re-disclosure"><summary><span>命名变量与高级设置</span><small>{Object.keys(draft.variables||{}).length?`已配置 ${Object.keys(draft.variables||{}).length} 个变量`:'可选'}</small></summary>
      <div className="lh-re-disclosure-body">
       <label>自定义变量（每行 名称=值；用 {'{env:项目}'} 引用）<textarea rows={3} value={variablesText} onChange={e=>{const raw=e.target.value;setVariablesText(raw);e.currentTarget.setCustomValidity('');try{const variables=parseVariables(raw);setVariableError('');change({...draft,variables});}catch(err){setVariableError(String(err).replace(/^Error:\s*/,''));}}} onBlur={e=>{try{const variables=parseVariables(e.target.value);setVariableError('');e.currentTarget.setCustomValidity('');change({...draft,variables});}catch{setVariableError('请修正自定义变量格式：每行一个 名称=值，名称不能重复');e.target.setCustomValidity('每行填写 名称=值，例如 项目=客户甲');e.target.reportValidity();}}}/></label>
       <details className="rule-template-details"><summary>支持的全部内置变量与过滤器</summary><small className="rule-template-help">{'{filename} {extension} {year} {month} {day} {created} {modified} {photo_year} {photo_month} {photo_day} {photo_date} {exif_year} {exif_month} {exif_day} {exif_date} {exif_camera} {counter} {counter:4} {parent} {subdir} {name} {stem} {ext} {seq:3}'}；支持 {'{filename|upper} {filename|lower} {filename|replace:空格:_}'}。拍摄变量支持读取 JPEG / HEIC / TIFF / PNG 的 EXIF 拍摄时间与相机型号；其中 {'{photo_*}'} 缺失拍摄时间时自动回退文件修改时间，{'{exif_*}'} 则明确归入未知分组。</small></details>
      </div>
     </details>}
     <details className="rule-editor-scope lh-re-disclosure"><summary><span>优先级与高级作用域</span><small>{(draft.sourceRootIds||[]).length?`限 ${(draft.sourceRootIds||[]).length} 个目录`:'默认跟随当前文件夹'}</small></summary>
      <div className="lh-re-disclosure-body">
       <div className="lh-re-meta-row">
        {!rootId&&<label className="lh-re-field"><span>所属规则方案（高级）</span><Select value={draft.profileId||'default'} onChange={e=>change({...draft,profileId:e.target.value})}>{profiles.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</Select></label>}
        <label className="lh-re-field is-narrow"><span>优先级</span><input type="number" title="数字越大越先执行；平时在规则列表直接拖拽排序即可" value={draft.priority} onChange={e=>change({...draft,priority:Number(e.target.value)})}/></label>
       </div>
       {!rootId?<div className="lh-re-scope-block"><span className="lh-re-scope-label">适用源目录（不勾选则跟随方案）</span><div className="rule-root-scope">{roots.map(root=><label key={root.id}><input type="checkbox" checked={(draft.sourceRootIds||[]).includes(root.id)} onChange={e=>change({...draft,sourceRootIds:e.target.checked?[...(draft.sourceRootIds||[]),root.id]:(draft.sourceRootIds||[]).filter(id=>id!==root.id)})}/>{root.name||displayPath(root.path)}</label>)}{!roots.length&&<small>先添加目录后，可限制这条规则的适用范围。</small>}</div></div> : <div className="lh-re-scope-block">{(draft.sourceRootIds||[]).length?<><p className="dialog-note">此规则保留了旧方案的显式目录限制：{(draft.sourceRootIds||[]).map(id=>roots.find(r=>r.id===id)?.name||id).join("、")}。</p><button type="button" className="lh-ghost-btn" onClick={()=>change({...draft,sourceRootIds:[]})}>改为跟随当前文件夹范围</button></>:<p className="dialog-note">规则属于当前文件夹，范围由文件夹授权确定。</p>}</div>}
      </div>
     </details>
    </>}
   </fieldset>
   <section className="rule-editor-test lh-re-test">
    <div className="lh-re-sec-head"><span className="lh-re-kw is-test"><Play size={10}/>测试</span><span className="lh-re-sec-label">可选 · 检查当前规则的匹配效果</span></div>
    <div className="lh-re-test-bar">
     <Select className="lh-re-test-select" aria-label="本次试算来源" disabled={working} value={testRootId} onChange={e=>{setTestRootId(e.target.value);testGeneration.current++;setTestResult(null);setSamplePath('');setLiveExplain(null);}}><option value="">选择试算目录（不改规则范围）</option>{testRootId&&!roots.some(r=>r.id===testRootId)&&<option value={testRootId}>原来源授权已失效，请重新选择</option>}{roots.map(r=><option key={r.id} value={r.id} title={displayPath(r.path)}>{formatRootLabel(r,roots,{withAccess:true})}</option>)}</Select>
     {(sampleFiles.length>0||samplePath)&&<Select className="lh-re-sample-select" aria-label="单文件命中检查" disabled={working||advanced} value={samplePath} onChange={e=>setSamplePath(e.target.value)}><option value="">选一个文件检查命中原因…</option>{samplePath&&!sampleFiles.includes(samplePath)&&<option value={samplePath}>{samplePath}</option>}{sampleFiles.map(f=><option key={f} value={f}>{f}</option>)}</Select>}
     <button type="button" className="rule-test-button" disabled={!roots.some(r=>r.id===testRootId)||working} onClick={()=>void testRule()}>{testing?'测试中…':'测试当前草稿'}</button>
     {testing&&<button type="button" onClick={()=>void call('rule_test_cancel',{jobId:testJob.current}).catch(e=>setError(String(e)))}>取消试算</button>}
    </div>
    {rootId&&testRoot&&testRootId!==rootId&&<div className="lh-re-cross-scope" role="note"><span>规则归属「{roots.find(r=>r.id===rootId)?formatRootLabel(roots.find(r=>r.id===rootId)!,roots):''}」· 本次仅用「{formatRootLabel(testRoot,roots)}」试算，不改变规则归属{!draft.targetRootId&&!draft.actions?.length&&!['rename','ignore','recycle'].includes(draft.action||'move')?'；未固定目标目录时，目标按本次试算来源解释':''}</span></div>}
    {testRoot&&<div className={`lh-re-perm-strip${sourcePermBlocked||targetPermBlocked?' is-warn':' is-ok'}`} role="note">
     {(sourcePermBlocked||targetPermBlocked)&&<AlertTriangle size={13} aria-hidden="true"/>}
     <div className="lh-re-perm-items">
      <span title={displayPath(testRoot.path)}>来源「{formatRootLabel(testRoot,roots)}」：{testRoot.access==='readWrite'?'已授权读写':needsSourceWrite?'只读（当前动作需写入）':'只读即可'}</span>
      {needsTargetWrite&&!draft.actions?.length&&<>
       <span className="lh-re-perm-sep" aria-hidden="true">·</span>
       <span title={effTargetRoot?displayPath(effTargetRoot.path):undefined}>目标「{effTargetRoot?formatRootLabel(effTargetRoot,roots):'未指定'}」：{effTargetRoot?(effTargetRoot.access==='readWrite'?'已授权读写':'只读（需写入）'):'请先选择目标目录'}</span>
      </>}
     </div>
     {sourcePermBlocked&&<button type="button" className="lh-inline-link-btn" disabled={working} onClick={()=>setSourceWriteId(testRoot.id)}>授予来源写入…</button>}
     {!sourcePermBlocked&&targetPermBlocked&&effTargetRoot&&<button type="button" className="lh-inline-link-btn" disabled={working} onClick={()=>setSourceWriteId(effTargetRoot.id)}>授予目标写入…</button>}
    </div>}
    {testResult&&<RuleTestResults result={testResult} filter={testFilter} busy={working} activeSample={samplePath} onPickSample={p=>setSamplePath(p)} onPage={(offset,filter)=>void testRule(offset,filter,true)}/>}
   </section>
  </article>
  <RootWriteAccess rootId={expanded?sourceWriteId:null} call={call} onClose={()=>setSourceWriteId(null)} onGranted={change=>{onRootsChange?.(change.roots);setNotice('源目录已授予写入权限');if(testResult)void testRule(0,testFilter,false);}}/>
  <div className="rule-editor-footer lh-re-footer">
   <div className="rule-card-feedback">
    {error||toggleError?<span className="rule-card-error" role="alert">{error||toggleError}</span>:notice?<span className="rule-card-success"><Check size={12}/>{notice}</span>:!saved?<span className="rule-dialog-note">新规则需保存后生效</span>:dirty?<span className="rule-dialog-note">有未保存修改</span>:null}
   </div>
   <div className="rule-card-actions">
    {saved&&<button type="button" disabled={working} onClick={()=>void duplicate()}>复制规则</button>}
    <button type="button" className="lh-re-danger-btn" disabled={working} title={saved?'删除此规则':'丢弃未保存的卡片'} onClick={()=>void remove()}><Trash2 size={13}/>{saved?'删除规则':'移除卡片'}</button>
    <button type="button" className="primary" disabled={working} onClick={()=>void save()}>{pending?<LoaderCircle size={13} className="rule-saving"/>:<Check size={13}/>}验证并保存</button>
   </div>
  </div>
 </dialog></>;
}
export function RulesPanel({onFolderChange,profileManagerRequest,draftSeed,onDraftSeedHandled,defaults,active,rules,onSave,onDelete,onToggle,roots,rootId,activeFolderName='',folderEmptyMode=false,sharedRootNames=[],copySources=[],onCopyRulesFromSource,onImportTemplateIntoFolder,onDuplicateAsDedicated,profiles,profileId,call,onProfileChange,onRefresh,onDuplicate,onRootsChange,openRequest,returnTaskLabel,onReturnTask,onPreviewProfile}:Props){
 const draftRoots=useRef(new Map<string,string>());
 const [newRules,setNewRules]=useState<Rule[]>([]),[openId,setOpenId]=useState<string|null>(null);
 useEffect(()=>{if(openRequest){setSearch(openRequest.id?'':openRequest.name);setOpenId(openRequest.id);}},[openRequest?.revision]);
 useEffect(()=>{if(!draftSeed||!defaults)return;setSearch('');const base=createRule(profileId,defaults);const seeded:Rule={...base,...draftSeed.rule,id:base.id,profileId,sourceRootIds:[],priority:nextPriorityForNew(),name:draftSeed.name,condition:draftSeed.condition,targetFolder:draftSeed.targetFolder};draftRoots.current.set(seeded.id,rootId);setNewRules(current=>[...current,seeded]);setOpenId(seeded.id);onDraftSeedHandled?.();},[draftSeed?.revision]);
 const [dirtyRuleIds,setDirtyRuleIds]=useState<Set<string>>(new Set());
 const reportDraft=useCallback((id:string,dirty:boolean)=>setDirtyRuleIds(current=>{if(current.has(id)===dirty)return current;const next=new Set(current);dirty?next.add(id):next.delete(id);return next;}),[]);
 const [returning,setReturning]=useState(false);
 const [search,setSearch]=useState(''),[manageProfiles,setManageProfiles]=useState(false),[manageTab,setManageTab]=useState<'settings'|'templates'|'backups'>('settings'),[pageError,setPageError]=useState('');
 useEffect(()=>{if(profileManagerRequest){setManageTab(profileManagerRequest.tab);setManageProfiles(true);}},[profileManagerRequest?.revision]);
 const [selectionMode,setSelectionMode]=useState(false),[selectedIds,setSelectedIds]=useState(new Set<string>()),[deleting,setDeleting]=useState<Rule[]>([]),[deleteBusy,setDeleteBusy]=useState(false),[deleteError,setDeleteError]=useState(''),[deleteNotice,setDeleteNotice]=useState('');
 const [sorting,setSorting]=useState(false),[sortNotice,setSortNotice]=useState('');
 const sortLock=useRef(false);
 useEditSession({id:'rule-order',label:'规则顺序',page:'rules',dirty:false,busy:sorting,show:()=>{},discard:()=>{}});
 const [simRootId,setSimRootId]=useState(rootId),[sim,setSim]=useState<ProfileSimulation|null>(null),[simBusy,setSimBusy]=useState(false),[simUnmatchedOpen,setSimUnmatchedOpen]=useState(false);
 const deleteLock=useRef(false);
 const simGeneration=useRef(0);
 useEffect(()=>{simGeneration.current++;setSimBusy(false);},[rootId,profileId]);
 useEffect(()=>{setSelectedIds(new Set());setSim(null);setSimUnmatchedOpen(false);},[profileId,rootId]);
 useEffect(()=>{setSelectedIds(new Set());},[search]);
 useEffect(()=>{if(rootId)setSimRootId(rootId);else if(!roots.some(r=>r.id===simRootId))setSimRootId(roots[0]?.id||'');},[rootId,roots]);
 const cardColors=useRef<Map<string,string>|null>(null);
 if(cardColors.current===null)cardColors.current=loadCardColors();
 const colorMap=cardColors.current;
 const savedIds=new Set(rules.map(r=>r.id));
 // Sort saved rules by priority descending (higher number wins first — matches backend execution order).
 const sortedSaved=[...rules].sort((a,b)=>b.priority-a.priority);
 const profileSaved=folderEmptyMode?[]:sortedSaved.filter(r=>(r.profileId||'default')===profileId);
 const cards=[...sortedSaved,...newRules.filter(r=>!savedIds.has(r.id))].sort((a,b)=>b.priority-a.priority);
 for(const rule of cards)if(!colorMap.has(rule.id))colorMap.set(rule.id,CARD_COLORS[colorMap.size%CARD_COLORS.length]);
 const colorAssignments=JSON.stringify([...colorMap]);
 useEffect(()=>{try{localStorage.setItem(COLOR_STORAGE_KEY,colorAssignments);}catch{/* Keep in-memory colors if local preferences cannot be saved. */}},[colorAssignments]);
 const warningMap=analyzeRuleWarnings(profileSaved);
 const enabledOrderMap=new Map<string,number>();
 profileSaved.filter(r=>r.enabled).forEach((r,idx)=>enabledOrderMap.set(r.id,idx+1));
 const simHitMap=new Map<string,RuleHitSummary>();
 sim?.byRule.forEach(item=>simHitMap.set(item.ruleId,item));

 function nextPriorityForNew(isCatchAll=false){
  const current=[...profileSaved,...newRules.filter(r=>!savedIds.has(r.id)&&draftRoots.current.get(r.id)===rootId&&(r.profileId||'default')===profileId)];
  if(isCatchAll){
   const minAll=current.length?Math.min(...current.map(r=>r.priority)):11;
   return Math.max(-2147483648,Math.min(1,minAll-10));
  }
  const catchAlls=current.filter(r=>r.condition?.type==='always');
  const maxCatchAll=catchAlls.length?Math.max(...catchAlls.map(r=>r.priority)):null;
  const specifics=current.filter(r=>r.condition?.type!=='always');
  if(!specifics.length)return maxCatchAll!==null?Math.max(100,maxCatchAll+10):100;
  const minSpecific=Math.min(...specifics.map(r=>r.priority));
  const candidate=Math.max(-2147483648,minSpecific-10);
  return maxCatchAll!==null&&candidate<=maxCatchAll?maxCatchAll+1:candidate;
 }
 const add=()=>{if(!defaults)return;setSearch('');const rule={...createRule(profileId,defaults),priority:nextPriorityForNew(false)};draftRoots.current.set(rule.id,rootId);setNewRules(current=>[...current,rule]);setOpenId(rule.id);};
 function addFromPreset(preset:RulePreset){
  if(!defaults)return;
  setSearch('');
  const base=createRule(profileId,defaults);
  const isCatchAll=preset.condition?.type==='always';
  const seeded:Rule={...base,name:preset.name,condition:preset.condition,targetFolder:preset.targetFolder,renameTemplate:preset.renameTemplate||base.renameTemplate,subfolderMode:preset.subfolderMode??base.subfolderMode,priority:nextPriorityForNew(isCatchAll)};
  draftRoots.current.set(seeded.id,rootId);setNewRules(current=>[...current,seeded]);
  setOpenId(seeded.id);
 }
 function addFromUnmatchedFile(filePath:string,mode:'ext'|'keyword'|'dir'){
  if(!defaults)return;
  const seed=seedFromFilePath(filePath,mode);
  const base=createRule(profileId,defaults);
  const seeded:Rule={...base,name:seed.name,condition:seed.condition,targetFolder:seed.targetFolder,priority:nextPriorityForNew()};
  draftRoots.current.set(seeded.id,rootId);setNewRules(current=>[...current,seeded]);
  setOpenId(seeded.id);
 }
 async function runSimulation(){
  const target=simRootId||rootId||roots[0]?.id||'';
  if(!target||simBusy)return;
  const gen=++simGeneration.current;
  setSimBusy(true);setPageError('');
  try{
   const res=await call<ProfileSimulation>('profile_simulate',{rootId:target,profileId});
   if(gen!==simGeneration.current)return;
   setSim(res);
   setSimUnmatchedOpen(false);
  }catch(e){if(gen===simGeneration.current)setPageError(String(e));}
  finally{if(gen===simGeneration.current)setSimBusy(false);}
 }
 const isVisible=(rule:Rule)=>{
  if(!savedIds.has(rule.id)&&(draftRoots.current.get(rule.id)!==rootId||(rule.profileId||'default')!==profileId))return false;
  if(folderEmptyMode&&savedIds.has(rule.id))return false;
  if(savedIds.has(rule.id)&&(rule.profileId||'default')!==profileId)return false;
  const q=search.trim().toLowerCase();
  if(!q)return true;
  return `${rule.name} ${rule.targetFolder} ${summarizeCondition(rule.condition)} ${JSON.stringify(rule.condition)}`.toLowerCase().includes(q);
 };
 const visibleCards=cards.filter(isVisible);
 const selectedVisible=visibleCards.filter(r=>selectedIds.has(r.id));
 function requestDelete(items:Rule[]){setDeleteNotice('');setDeleteError('');setDeleting(items);}
 async function confirmDelete(){if(deleteLock.current)return;deleteLock.current=true;setDeleteBusy(true);setDeleteError('');const remaining=[...deleting];let removed=0;try{for(const rule of deleting){if(savedIds.has(rule.id))await onDelete(rule.id);setNewRules(current=>current.filter(r=>r.id!==rule.id));setSelectedIds(current=>{const next=new Set(current);next.delete(rule.id);return next;});setOpenId(current=>current===rule.id?null:current);remaining.shift();removed++;}setDeleting([]);setDeleteNotice(`已删除 ${removed} 条规则，未修改任何文件`);setSim(null);}catch(e){setDeleting(remaining);setDeleteError(`${removed?`已删除 ${removed} 条；`:''}其余规则未删除：${String(e)}`);}finally{deleteLock.current=false;setDeleteBusy(false);}}
 async function transferRules(importing:boolean){setPageError('');try{if(importing){const id=await call<string|null>('rules_import');await onRefresh();if(id)onProfileChange(id);}else await call('rules_export',{profileId});}catch(e){setPageError(String(e));}}
 const allCurrent=cards.filter(r=>savedIds.has(r.id)?!folderEmptyMode&&(r.profileId||'default')===profileId:draftRoots.current.get(r.id)===rootId&&(r.profileId||'default')===profileId);
 const sortDisabled=!!search.trim()||selectionMode;
 const pointerSort=useRuleSort(visibleCards.map(r=>r.id),active&&!sorting&&!sortDisabled&&!openId,`${rootId}|${profileId}`, (source,target,side)=>{
  const full=[...allCurrent],from=full.findIndex(r=>r.id===source);
  if(from<0||source===target)return;
  const [moved]=full.splice(from,1),to=full.findIndex(r=>r.id===target);
  if(to<0)return;full.splice(to+(side==='after'?1:0),0,moved);void persistOrder(full);
 });
 async function persistOrder(reordered:Rule[]){
  if(sortLock.current||sortDisabled)return;
  // Warning fixes may supply saved rules only; keep draft positions in the list.
  if(reordered.length!==allCurrent.length){let i=0;reordered=allCurrent.map(r=>savedIds.has(r.id)?reordered[i++]:r);}
  if(reordered.every((r,i)=>r.id===allCurrent[i]?.id))return;
  sortLock.current=true;setSorting(true);setPageError('');setSortNotice('');
  const ranked=reordered.map((r,i)=>({...r,priority:(reordered.length-i)*10}));
  try{
   const saved=ranked.filter(r=>savedIds.has(r.id));
   if(saved.some(r=>r.priority!==rules.find(old=>old.id===r.id)?.priority))await call('rules_reorder',{profileId,items:saved.map(({id,priority})=>({id,priority})),expected:profileSaved.map(({id,priority})=>({id,priority}))});
   const ranks=new Map(ranked.map(r=>[r.id,r.priority]));
   setNewRules(current=>current.map(r=>ranks.has(r.id)?{...r,priority:ranks.get(r.id)!}:r));
   setSim(null);setSortNotice(ranked.some(r=>!savedIds.has(r.id))?'顺序已更新 · 草稿仍需保存后生效':'执行顺序已保存 · 用于自动整理的监控需重新确认授权');
   if(saved.length)try{await onRefresh();}catch(e){setPageError('顺序已保存，但刷新失败，请重新加载规则：'+String(e));}
  }catch(e){setPageError('排序未保存，原顺序已保留：'+String(e));}
  finally{sortLock.current=false;setSorting(false);}
 }
 async function movePriority(rule:Rule,delta:-1|1){
  if(sortDisabled||sortLock.current)return;
  const full=[...allCurrent],from=full.findIndex(r=>r.id===rule.id),to=from+delta;
  if(from<0||to<0||to>=full.length)return;
  const [moved]=full.splice(from,1);full.splice(to,0,moved);await persistOrder(full);
 }
 async function fixWarning(rule:Rule,warning:RuleWarning){
  const list=[...profileSaved];
  const idx=list.findIndex(r=>r.id===rule.id);
  if(idx<0)return;
  const [moved]=list.splice(idx,1);
  if(warning.fix==='toBottom'){
   list.push(moved);
  }else if(warning.fix==='above'&&warning.targetRuleId){
   const targetIdx=list.findIndex(r=>r.id===warning.targetRuleId);
   list.splice(targetIdx>=0?targetIdx:0,0,moved);
  }
  await persistOrder(list);
 }
 const activeProfileObj=profiles.find(p=>p.id===profileId);
 const activeProfileDisabled=!folderEmptyMode&&activeProfileObj?.enabled===false;
 const coveragePct=sim&&sim.totalFiles>0?Math.round(sim.matchedFiles/sim.totalFiles*100):0;
 const [dedicating,setDedicating]=useState(false);
 return <section className="rules rules-card-page lh-rules-page" hidden={!active}>
  <fieldset className="lh-sort-toolbar" disabled={sorting}><div className="lh-sub-bar" data-tour="rules-toolbar">
   <label className="lh-search-wrap"><Search size={13}/><input className="rules-search lh-flat-search" aria-label="搜索规则" placeholder="搜索规则名、扩展名或目标目录…" value={search} onChange={e=>setSearch(e.target.value)}/></label>
   <span className="lh-page-stat">{sorting?'正在保存顺序…':`${profileSaved.filter(r=>r.enabled).length} / ${profileSaved.length} 启用`}</span>
   {sharedRootNames.length>=2&&<span className="lh-inline-warn" title={`当前与 ${sharedRootNames.join('、')} 共用规则`}>共用（{sharedRootNames.length} 目录）{onDuplicateAsDedicated&&<button type="button" className="lh-inline-link-btn" disabled={dedicating} onClick={()=>{setDedicating(true);void onDuplicateAsDedicated().finally(()=>setDedicating(false));}}>转为独立</button>}</span>}
   {activeProfileDisabled&&<span className="lh-inline-warn">当前方案已停用</span>}
   {warningMap.size>0&&<span className="lh-inline-warn" title="存在兜底错位或条件被上方覆盖的规则"><AlertTriangle size={12}/>{warningMap.size} 处顺序冲突</span>}
   {selectionMode?<div className="lh-sub-bar-right"><button type="button" className="lh-ghost-btn" onClick={()=>setSelectedIds(new Set(visibleCards.map(r=>r.id)))}>全选</button><button type="button" className="lh-ghost-btn" disabled={!selectedVisible.length} onClick={()=>setSelectedIds(new Set())}>清空</button><span className="lh-page-stat">已选 {selectedVisible.length}</span><button type="button" className="rule-danger-button" disabled={!selectedVisible.length} onClick={()=>requestDelete(selectedVisible)}>删除所选规则</button><button type="button" className="lh-ghost-btn" onClick={()=>{setSelectionMode(false);setSelectedIds(new Set());}}>完成</button></div>
   :<div className="lh-sub-bar-right">
    <button type="button" className="lh-ghost-btn" disabled={simBusy||!roots.length||!profileSaved.some(r=>r.enabled)} title="在当前目录只读试跑整套规则，查看每条规则命中数，绝不修改文件" onClick={()=>void runSimulation()}><Play size={12}/>{simBusy?'检查中…':'检查已保存规则'}</button>
    {onPreviewProfile&&<button type="button" className="button-accent lh-run-rules-btn" disabled={simBusy||!roots.length||activeProfileDisabled||!profileSaved.some(r=>r.enabled)} title="先生成只读整理预览，确认后立即执行，无需开启监控" onClick={()=>onPreviewProfile(simRootId||rootId||roots[0]?.id)}><Play size={12}/>生成整理预览</button>}
    <button type="button" className="lh-icon-btn" title="高级：管理规则方案、备份与模板" aria-label="管理规则方案" onClick={()=>{setManageTab('settings');setManageProfiles(true);}}><SlidersHorizontal size={14}/></button>
    <details className="panel-more-menu">
     <summary className="lh-icon-btn" aria-label="更多规则操作"><MoreHorizontal size={15}/></summary>
     <div className="panel-more-popover">
      <button type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setSelectionMode(true);setSelectedIds(new Set());}}>批量管理规则</button>
      <button type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setManageTab('templates');setManageProfiles(true);}}>套用场景模板…</button>
      <button type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setManageTab('settings');setManageProfiles(true);}}>管理规则方案（高级）…</button>
      <button type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');void transferRules(true);}}>导入规则</button>
      <button type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');void transferRules(false);}}>导出规则</button>
     </div>
    </details>
    <div className="lh-split-primary">
     <button type="button" className="primary" onClick={add}><Plus size={13}/>新建规则</button>
     <details className="lh-split-dropdown">
      <summary aria-label="从常用积木或场景模板新建"><ChevronDown size={13}/></summary>
      <div className="lh-split-menu">
       <button type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');add();}}><strong><Plus size={13}/>新建空白规则</strong><small>自定义匹配条件与目标路径</small></button>
       <div className="lh-split-menu-sep"/>
       <div className="lh-split-menu-label">常用规则积木</div>
       {RULE_PRESETS.map(p=><button key={p.id} type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');addFromPreset(p);}}><strong>{p.label}</strong><small>{p.desc}</small></button>)}
       <div className="lh-split-menu-sep"/>
       <button type="button" onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setManageTab('templates');setManageProfiles(true);}}><strong><Sparkles size={13}/>套用场景模板…</strong><small>微信/QQ、照片 EXIF、发票财务等 6 套规则</small></button>
      </div>
     </details>
    </div>
   </div>}
  </div>
  </fieldset>
  {allCurrent.some(r=>dirtyRuleIds.has(r.id))&&<div className="lh-draft-banner" role="note">当前有 {allCurrent.filter(r=>dirtyRuleIds.has(r.id)).length} 条未保存修改 · 整套检查和整理预览使用已保存规则；请进入编辑器测试当前草稿。</div>}
  {deleteNotice&&<div className="rule-delete-notice" role="status">{deleteNotice}</div>}{pageError&&<div className="error" role="alert">{pageError}</div>}
  {returnTaskLabel&&<div className="rule-return-banner"><span>正在处理：{returnTaskLabel} · 仅已保存的规则参与预览</span><button disabled={returning} onClick={()=>{setReturning(true);void onReturnTask?.().catch(e=>setPageError(String(e))).finally(()=>setReturning(false));}}>{returning?'正在生成…':'返回原任务重新预览'}</button></div>}
  {sim&&<div className="lh-sim-strip" role="status">
   <div className="lh-sim-top">
    <strong>已保存规则检查 · {sim.rootName||'所选目录'}</strong>
    <span className="lh-sim-bar"><i style={{width:`${coveragePct}%`}}/></span>
    <span>覆盖率 <b>{coveragePct}%</b> · 命中 <b>{sim.matchedFiles}</b> / {sim.totalFiles} · 未命中 <b>{sim.unmatchedFiles}</b></span>
    <div className="lh-sim-actions">
     {sim.unmatchedSamples.length>0&&<button type="button" className="lh-ghost-btn" onClick={()=>setSimUnmatchedOpen(v=>!v)}>{simUnmatchedOpen?'收起未命中':`未命中样本（${sim.unmatchedFiles}）`}</button>}
     <button type="button" className="lh-ghost-btn" onClick={()=>{setSim(null);setSimUnmatchedOpen(false);}}>清除</button>
    </div>
   </div>
   {simUnmatchedOpen&&sim.unmatchedSamples.length>0&&<div className="rule-sim-unmatched">
    <p>未命中样本（最多 30 项），点击右侧一键补建规则：</p>
    <ul>{sim.unmatchedSamples.map(fp=>{const hasDir=fp.includes('/')||fp.includes('\\');return <li key={fp}><span title={fp}>{fp}</span><span className="rule-sim-unmatched-actions"><button type="button" onClick={()=>addFromUnmatchedFile(fp,'ext')}>按扩展名</button><button type="button" onClick={()=>addFromUnmatchedFile(fp,'keyword')}>按关键词</button>{hasDir&&<button type="button" onClick={()=>addFromUnmatchedFile(fp,'dir')}>按目录</button>}</span></li>;})}</ul>
   </div>}
  </div>}
  <div className="rules-grid-scroll lh-edge-scroll" aria-busy={sorting}>
   <div className="rules-grid lh-rule-list" aria-label="规则卡片网格">
    {(()=>{const visibleIndexMap=new Map(visibleCards.map((r,idx)=>[r.id,idx]));const mountedCards=cards.filter(rule=>isVisible(rule)||dirtyRuleIds.has(rule.id)||openId===rule.id);return mountedCards.map(rule=>{const sIdx=visibleIndexMap.get(rule.id)??-1;const warn=dirtyRuleIds.has(rule.id)?undefined:warningMap.get(rule.id);return <RuleCard key={rule.id} rule={rule} orderRank={enabledOrderMap.get(rule.id)} warning={warn} hitInfo={dirtyRuleIds.has(rule.id)?undefined:simHitMap.get(rule.id)} onDraftState={reportDraft} onFixWarning={warn?()=>void fixWarning(rule,warn):undefined} color={colorMap.get(rule.id)!} visible={isVisible(rule)} saved={savedIds.has(rule.id)} expanded={active&&isVisible(rule)&&openId===rule.id} roots={roots} rootId={simRootId||rootId} profiles={profiles} call={call} onRootsChange={onRootsChange} onDuplicate={onDuplicate} selectionMode={selectionMode} selected={selectionMode&&selectedIds.has(rule.id)} onSelect={()=>setSelectedIds(current=>{const next=new Set(current);next.has(rule.id)?next.delete(rule.id):next.add(rule.id);return next;})} onMovePriority={delta=>void movePriority(rule,delta)} canMoveUp={sIdx>0} canMoveDown={sIdx>=0&&sIdx<visibleCards.length-1} onSortPointer={e=>pointerSort.begin(e,rule.id)} sortDisabled={sortDisabled} sorting={sorting} sortPosition={pointerSort.drag?.target===rule.id?pointerSort.drag.side:undefined} isSortingSource={pointerSort.drag?.source===rule.id} onOpen={()=>setOpenId(rule.id)} onRestoreOpen={()=>{const draftRoot=draftRoots.current.get(rule.id);const owner=profiles.find(p=>p.id===(rule.profileId||'default'));const destination=draftRoot??(owner?.rootIds.length===1?owner.rootIds[0]:rootId);if(destination!==rootId)onFolderChange?.(destination);else onProfileChange(rule.profileId||'default');setSearch('');setOpenId(rule.id);}} onClose={()=>setOpenId(current=>current===rule.id?null:current)} onSave={async r=>{if(!savedIds.has(r.id)&&draftRoots.current.get(r.id)!==rootId)throw Error('草稿属于其他目录，请返回原目录后保存');const savedRule=await onSave(r);draftRoots.current.delete(r.id);setNewRules(current=>current.filter(x=>x.id!==r.id));setSim(null);return savedRule;}} onToggle={async(id,en)=>{const u=await onToggle(id,en);setSim(null);return u;}} onDelete={()=>{if(!savedIds.has(rule.id)){setNewRules(current=>current.filter(r=>r.id!==rule.id));setOpenId(null);}else requestDelete([rule]);}}/>;});})()}
    {visibleCards.length===0&&search.trim()&&<div className="lh-empty-rules"><strong>没有匹配「{search.trim()}」的规则</strong><p>可清空搜索词恢复全部规则列表。</p><div className="rules-starter-actions"><button type="button" className="lh-subtle-btn" onClick={()=>setSearch('')}>清空搜索</button></div></div>}
    {visibleCards.length===0&&!search.trim()&&<div className="lh-empty-rules">
     <strong>{rootId&&activeFolderName?`「${activeFolderName}」还没有整理规则`:'当前还没有整理规则'}</strong>
     <p>每个文件夹的规则相互独立，只对当前目录生效，先预览再执行</p>
     <div className="rules-starter-actions lh-empty-primary-actions">
      <button type="button" className="primary" onClick={add}><Plus size={13}/>新建自定义规则</button>
      <button type="button" className="lh-subtle-btn" onClick={()=>{setManageTab('templates');setManageProfiles(true);}}><Sparkles size={13}/>套用场景模板…</button>
     </div>
     <div className="lh-empty-secondary">
      <span className="lh-empty-secondary-label">常用快捷规则：</span>
      <div className="lh-empty-preset-pills">{RULE_PRESETS.map(p=><button key={p.id} type="button" title={p.desc} onClick={()=>addFromPreset(p)}>{p.label}</button>)}</div>
      {rootId&&copySources.length>0&&onCopyRulesFromSource&&<details className="panel-more-menu"><summary className="lh-ghost-btn" title="复制规则时重置原目录的路径绑定"><Copy size={12}/>从其他目录复制…</summary><div className="panel-more-popover"><span className="lh-copy-menu-note">不保留原目录的路径绑定</span>{copySources.map(src=><button key={src.profileId} type="button" disabled={dedicating} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');setDedicating(true);void onCopyRulesFromSource(src.profileId,src.label).finally(()=>setDedicating(false));}}>{src.label}（{src.count} 条规则）</button>)}</div></details>}
     </div>
    </div>}
   </div>
   {visibleCards.length>0&&<div className="lh-list-footer">
    <span className="lh-sort-feedback" role={sorting||pointerSort.drag||search.trim()||sortNotice?"status":undefined} aria-live="polite">{sorting?'正在保存顺序…':pointerSort.drag?'移动到插入线处松手 · Escape 取消':search.trim()?'搜索中暂不排序，清空搜索后可调整完整顺序':sortNotice||'从上到下首次命中生效 · 拖动左侧手柄排序（含草稿）'}</span>
    <button type="button" className="add-rule-tile" aria-label="添加规则卡片" disabled={sorting} onClick={add}><span><Plus size={13}/></span><b>添加规则</b></button>
   </div>}
  </div>
  <Modal description="仅移除规则配置，确认前请核对名称" tone="danger" open={active&&deleting.length>0} title={deleting.length>1?'批量删除规则':'删除规则'} busy={deleteBusy} onClose={()=>{setDeleting([]);setDeleteError('');}} actions={<><button disabled={deleteBusy} onClick={()=>{setDeleting([]);setDeleteError('');}}>取消</button><button className="rule-danger-button" disabled={deleteBusy} onClick={()=>void confirmDelete()}>{deleteBusy?'正在删除…':'确认删除'}</button></>}><p>确定删除以下 <b>{deleting.length}</b> 条规则？</p><ul className="rule-delete-list">{deleting.map(rule=><li key={rule.id}>{rule.name||'未命名规则'}</li>)}</ul><p>仅删除规则配置，不会删除或修改任何文件。删除后无法恢复，请确认所选规则。</p>{deleteError&&<div className="workflow-dialog-error" role="alert">{deleteError}</div>}</Modal>
  {active&&manageProfiles&&<React.Suspense fallback={null}><ProfilesManager open={true} initialTab={manageTab} onClose={()=>setManageProfiles(false)} profiles={profiles} roots={roots} currentId={profileId} activeRootId={rootId} activeFolderName={rootId?activeFolderName:''} onImportTemplateIntoFolder={rootId?onImportTemplateIntoFolder:undefined} call={call} onRefresh={onRefresh} onSelect={onProfileChange}/></React.Suspense>}
 </section>;
}

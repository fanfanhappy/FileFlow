import {Select} from './Select';
import {useEffect,useLayoutEffect,useMemo,useRef,useState} from 'react';
import {Files} from 'lucide-react';
import {isProtected,type Protection,type ProtectionTarget} from './ManualActions';
import {useRecordLease} from './RecordLease';
import type {Call,Preview} from './domain';
import {StatusTag,SectionHeading} from './Presentation';
type DuplicateFile={path:string;fingerprint?:{modifiedNs?:number}};
type Group={hash:string;size:number;files:DuplicateFile[]};
type NameGroup={name:string;files:{path:string;size:number}[]};
type Result={nameGroups?:NameGroup[];nameGroupCount?:number;id:string;rootId:string;createdAt:number;cancelled:boolean;groups:Group[];total:number;offset:number;reclaimableBytes:number;warnings:string[];filesHashed:number;bytesHashed:number;protection?:Protection};
const formatSize=(bytes:number)=>{if(bytes<1024)return`${bytes.toLocaleString('zh-CN')} 字节`;if(bytes<1048576)return`${(bytes/1024).toFixed(1)} KB`;if(bytes<1073741824)return`${(bytes/1048576).toFixed(2)} MB`;return`${(bytes/1073741824).toFixed(2)} GB`;};
const modifiedSeconds=(f:DuplicateFile)=>f.fingerprint?.modifiedNs?Math.floor(f.fingerprint.modifiedNs/1_000_000_000):0;
const formatMtime=(f:DuplicateFile)=>{const ts=modifiedSeconds(f);return ts?new Date(ts*1000).toLocaleString('zh-CN',{hour12:false,year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit'}):'';};
export function DuplicatesPanel({active,rootId,rootAccess,profileId,call,onBusy,onPreview,onQuickLook,fileRevision=0,onManageProtection,protectionRevision=0}:{fileRevision?:number;protectionRevision?:number;onManageProtection?:(target:ProtectionTarget)=>void;active:boolean;rootId:string;rootAccess?:string;profileId:string;call:Call;onBusy:(value:boolean)=>void;onPreview:(preview:Preview)=>void;onQuickLook?:(rootId:string,relativePath:string)=>void}){
 const [keepPreference,setKeepPreference]=useState('path');
 const [preferDir,setPreferDir]=useState('');
 const [minSize,setMinSize]=useState('0');
 const [category,setCategory]=useState('all');
 const [sortBy,setSortBy]=useState('reclaimable');
 const [nameMode,setNameMode]=useState(false),[expandedGroups,setExpandedGroups]=useState(new Set<string>());
 const [stale,setStale]=useState(false);
 const [result,setResult]=useState<Result|null>(null),[selected,setSelected]=useState(new Set<string>()),[selectedSizes,setSelectedSizes]=useState(new Map<string,number>()),[busy,setBusy]=useState(false),[error,setError]=useState(''),[progress,setProgress]=useState('');
 const availableDirs=useMemo(()=>{
  const set=new Set<string>();if(preferDir)set.add(preferDir);
  for(const g of result?.groups||[]){
   for(const f of g.files){
    const norm=f.path.replace(/\\/g,'/');
    const idx=norm.lastIndexOf('/');
    if(idx<0){set.add('.');continue;}
    const parent=norm.slice(0,idx);
    set.add(parent);
    const firstSlash=parent.indexOf('/');
    if(firstSlash>0)set.add(parent.slice(0,firstSlash));
   }
  }
  return [...set].sort((a,b)=>a==='.'?-1:b==='.'?1:a.localeCompare(b,'zh-CN'));
 },[result,preferDir]);
 const protectedFile=(path:string)=>isProtected(result?.protection,path);
 useEffect(()=>{try{const saved=JSON.parse(localStorage.getItem('fileflow.duplicateKeep.'+rootId)||'{}');setKeepPreference(['path','shortest','newest','oldest','preferDir'].includes(saved.preference)?saved.preference:'path');setPreferDir(typeof saved.dir==='string'?saved.dir:'');}catch{setKeepPreference('path');setPreferDir('');}},[rootId]);
 function savePreference(preference:string,dir:string){setKeepPreference(preference);setPreferDir(dir);try{localStorage.setItem('fileflow.duplicateKeep.'+rootId,JSON.stringify({preference,dir}));}catch{}setSelected(new Set());setSelectedSizes(new Map());}
 function matchesPreferDir(path:string,dir:string){
  if(!dir)return false;
  const norm=path.replace(/\\/g,'/').toLowerCase();
  if(dir==='.')return !norm.includes('/');
  const target=dir.toLowerCase();
  return norm.startsWith(`${target}/`);
 }
 function preferredOrder(group:Group){
  if(keepPreference==='path')return group.files;
  if(keepPreference==='preferDir'&&preferDir)return [...group.files].sort((a,b)=>Number(matchesPreferDir(b.path,preferDir))-Number(matchesPreferDir(a.path,preferDir))||a.path.length-b.path.length||a.path.localeCompare(b.path,'zh-CN'));
  if(keepPreference==='shortest')return [...group.files].sort((a,b)=>a.path.length-b.path.length||a.path.localeCompare(b.path,'zh-CN'));
  if(keepPreference==='newest')return [...group.files].sort((a,b)=>modifiedSeconds(b)-modifiedSeconds(a)||a.path.localeCompare(b.path,'zh-CN'));
  if(keepPreference==='oldest')return [...group.files].sort((a,b)=>(modifiedSeconds(a)||Number.MAX_SAFE_INTEGER)-(modifiedSeconds(b)||Number.MAX_SAFE_INTEGER)||a.path.localeCompare(b.path,'zh-CN'));
  return group.files;
 }
 function ordered(group:Group){return [...preferredOrder(group)].sort((a,b)=>Number(protectedFile(b.path))-Number(protectedFile(a.path)));}
 const lastProtectionRev=useRef(protectionRevision);
 useEffect(()=>{if(protectionRevision!==lastProtectionRev.current&&active){lastProtectionRev.current=protectionRevision;if(result?.rootId===rootId)void load(result.offset,{resetSelection:true});}},[protectionRevision,active]);
 useEffect(()=>{if(fileRevision&&result){setStale(true);setSelected(new Set());setSelectedSizes(new Map());}},[fileRevision]);
 useRecordLease(call,'duplicate_reports',result?.id,active);
 const generation=useRef(0),progressTimer=useRef<ReturnType<typeof setInterval>|null>(null),scanning=useRef(false),scanJob=useRef("");
 useEffect(()=>()=>{scanning.current=false;if(progressTimer.current){clearInterval(progressTimer.current);progressTimer.current=null;}},[]);
 const [pageLoading,setPageLoading]=useState(false);
 // Preserve browse state per root, but drop any destructive selection on root change.
 const views=useRef(new Map<string,{minSize:string;category:string;sortBy:string;nameMode:boolean;offset:number;reportId:string;expanded:Set<string>;fileRevision:number;stale:boolean}>());
 useLayoutEffect(()=>{if(result?.rootId===rootId)views.current.set(rootId,{minSize,category,sortBy,nameMode,offset:result.offset,reportId:result.id,expanded:new Set(expandedGroups),fileRevision,stale});},[rootId,result,minSize,category,sortBy,nameMode,expandedGroups,fileRevision,stale]);
 useEffect(()=>{if(!active||result?.rootId===rootId)return;setPageLoading(true);const saved=views.current.get(rootId);const filters={minSize:saved?.minSize||'0',category:saved?.category||'all',sortBy:saved?.sortBy||'reclaimable'};
  setMinSize(filters.minSize);setCategory(filters.category);setSortBy(filters.sortBy);setNameMode(!!saved?.nameMode);setExpandedGroups(saved?.expanded||new Set());setStale(false);
  const request=++generation.current;setResult(null);setSelected(new Set());setSelectedSizes(new Map());setError('');
  if(!rootId){setPageLoading(false);return;}
  void call<Result|null>('duplicates_latest',{rootId}).then(async r=>{if(request!==generation.current)return;if(!r){setResult(null);return;}const offset=saved?.reportId===r.id?saved.offset:0;
    const page=offset||filters.minSize!=='0'||filters.category!=='all'||filters.sortBy!=='reclaimable'?await call<Result>('duplicates_page',{id:r.id,offset,minSize:Number(filters.minSize)||null,category:filters.category==='all'?null:filters.category,sort:filters.sortBy}):r;
    if(request===generation.current){setResult(page);setStale(!!saved&&(saved.stale||saved.fileRevision!==fileRevision));}
  }).catch(e=>{if(request===generation.current)setError(String(e));}).finally(()=>{if(request===generation.current)setPageLoading(false);});
 },[rootId,active]);
 async function start(){
  if(scanJob.current||busy||!rootId)return;
  const jobId=crypto.randomUUID();scanJob.current=jobId;const request=++generation.current;
  const previous=result,filters={minSize:Number(minSize)||null,category:category==='all'?null:category,sort:sortBy};
  scanning.current=true;setBusy(true);onBusy(true);setError('');setSelected(new Set());setSelectedSizes(new Map());setStale(!!previous);setProgress(previous?'正在重新检测 · 当前仍为上次结果，不可生成隔离预览':'正在读取当前目录并按大小初筛…');
  if(progressTimer.current)clearInterval(progressTimer.current);
  progressTimer.current=setInterval(()=>void call<{filesHashed:number;candidates:number;bytesHashed:number}>('duplicates_progress',{jobId}).then(p=>{if(p&&scanning.current&&request===generation.current)setProgress(`正在检测 · 已校验 ${p.filesHashed} / ${p.candidates} 个候选文件 · ${formatSize(p.bytesHashed)}`);}).catch(()=>{}),300);
  try{const next=await call<Result>('duplicates_start',{rootId,jobId});if(request!==generation.current)return;const page=filters.minSize||filters.category||filters.sort!=='reclaimable'?await call<Result>('duplicates_page',{id:next.id,offset:0,...filters}):next;if(request===generation.current){setResult(page);setStale(false);}}
  catch(e){if(request===generation.current){setError((previous?'重新检测失败，已保留上次结果；需检测成功后再生成隔离预览。':'检测失败：')+String(e));setStale(!!previous);}}
  finally{scanJob.current='';scanning.current=false;if(progressTimer.current){clearInterval(progressTimer.current);progressTimer.current=null;}setBusy(false);onBusy(false);setProgress('');}
 }
 async function load(offset:number,opts?:{minSize?:string;category?:string;sortBy?:string;resetSelection?:boolean}){if(!result)return;const request=++generation.current;const nextMinStr=opts?.minSize??minSize;const nextMin=Number(nextMinStr)||0;const nextCat=opts?.category??category;const nextSort=opts?.sortBy??sortBy;setPageLoading(true);setError('');try{const page=await call<Result>('duplicates_page',{id:result.id,offset,minSize:nextMin>0?nextMin:null,category:nextCat==='all'?null:nextCat,sort:nextSort});if(request!==generation.current)return;if(opts?.minSize!==undefined)setMinSize(nextMinStr);if(opts?.category!==undefined)setCategory(nextCat);if(opts?.sortBy!==undefined)setSortBy(nextSort);setResult(page);if(opts?.resetSelection){setSelected(new Set());setSelectedSizes(new Map());}}catch(e){if(request===generation.current)setError(String(e));}finally{if(request===generation.current)setPageLoading(false);}}
 async function preview(){if(!result||!selected.size||pageLoading||busy)return;setBusy(true);onBusy(true);setError('');try{onPreview(await call<Preview>('duplicates_preview',{id:result.id,selected:[...selected],profileId}));}catch(e){setError(String(e));}finally{setBusy(false);onBusy(false);}}
 function choose(path:string,group:Group){const next=new Set(selected);const nextSizes=new Map(selectedSizes);if(next.has(path)){next.delete(path);nextSizes.delete(path);}else if(!protectedFile(path)&&next.size<10000&&group.files.filter(f=>next.has(f.path)).length<group.files.length-1){next.add(path);nextSizes.set(path,group.size);}else{return;}setSelected(next);setSelectedSizes(nextSizes);}
 const selectedReclaimableBytes=[...selected].reduce((sum,p)=>sum+(selectedSizes.get(p)||0),0);
 return <section className="workflow-page duplicates-page records-page lh-duplicates-page" hidden={!active}>
  {(result||busy)&&<div className="lh-sub-bar lh-dup-bar">
   {result&&<div className="lh-dup-filters">
    <label className="lh-inline-select" title="仅用于排序每组建议保留项，不会自动删除文件"><span>保留</span><Select className="short-options lh-compact-select" aria-label="查重保留偏好" value={keepPreference} disabled={pageLoading||busy} onChange={e=>{savePreference(e.target.value,preferDir);}}><option value="path">按路径顺序</option><option value="shortest">最短路径优先</option><option value="newest">最新修改优先</option><option value="oldest">最早修改优先</option><option value="preferDir">指定目录优先</option></Select></label>
    {keepPreference==='preferDir'&&<Select className="short-options lh-compact-select lh-dup-prefer-dir" aria-label="优先保留的目录" value={preferDir} disabled={pageLoading||busy} onChange={e=>{savePreference(keepPreference,e.target.value);}}><option value="" disabled>选择保留目录…</option>{availableDirs.map(d=><option key={d} value={d}>{d==='.'?'根目录直属文件':d}</option>)}</Select>}
    {!nameMode&&<>
     <Select className="short-options lh-compact-select" aria-label="按文件大小筛选" value={minSize} disabled={pageLoading||busy} onChange={e=>{void load(0,{minSize:e.target.value,resetSelection:true});}}><option value="0">不限大小</option><option value="102400">≥ 100 KB</option><option value="1048576">≥ 1 MB</option><option value="10485760">≥ 10 MB</option><option value="104857600">≥ 100 MB</option></Select>
     <Select className="short-options lh-compact-select" aria-label="按文件类型筛选" value={category} disabled={pageLoading||busy} onChange={e=>{void load(0,{category:e.target.value,resetSelection:true});}}><option value="all">全部类型</option><option value="图片">图片</option><option value="视频">视频</option><option value="文档">文档</option><option value="音乐">音频</option><option value="压缩包">压缩包</option><option value="其他">其他</option></Select>
     <Select className="short-options lh-compact-select" aria-label="重复组排序方式" value={sortBy} disabled={pageLoading||busy} onChange={e=>{void load(0,{sortBy:e.target.value,resetSelection:true});}}><option value="reclaimable">按隔离副本体积</option><option value="size">按单文件大小</option><option value="count">按副本数量</option></Select>
    </>}
    <label className="lh-inline-check"><input type="checkbox" aria-label="查看同名线索（不代表内容相同）" checked={nameMode} disabled={pageLoading||busy} onChange={e=>{setNameMode(e.target.checked);setSelected(new Set());setSelectedSizes(new Map());if(result)void load(0);}}/>同名线索</label>
   </div>}
   <div className="lh-sub-bar-right">
    <button type="button" className="lh-ghost-btn" disabled={!rootId||busy} onClick={()=>void start()}>开始检测</button>
    {busy&&scanning.current&&<button type="button" className="lh-ghost-btn" onClick={()=>void call('duplicates_cancel',{jobId:scanJob.current}).catch(e=>setError(String(e)))}>取消检测</button>}
    {onManageProtection&&<button type="button" className="lh-ghost-btn" title="受保护原件仅在查重隔离中跳过，不影响普通整理规则" disabled={!rootId||busy||pageLoading} onClick={()=>onManageProtection({rootId,dirs:availableDirs.filter(d=>d!=='.')})}>原件保护…</button>}
    {result&&<>
     <button type="button" className="lh-ghost-btn" title="选择本页可隔离的副本，保留所有受保护文件或至少一份原件（每组前100份，最多10000份）" disabled={pageLoading||busy||stale||nameMode||result.cancelled||(keepPreference==='preferDir'&&!preferDir)} onClick={()=>{const next=new Set(selected);const nextSizes=new Map(selectedSizes);result?.groups.forEach(g=>{const list=ordered(g);if(list.length<2)return;for(const f of list){if(protectedFile(f.path)||f===list[0]){next.delete(f.path);nextSizes.delete(f.path);}}list.slice(1,100).forEach(f=>{if(!protectedFile(f.path)&&next.size<10000){next.add(f.path);nextSizes.set(f.path,g.size);}});});setSelected(next);setSelectedSizes(nextSizes);}}>选择本页副本</button>
     <button type="button" className="primary lh-compact-primary" disabled={pageLoading||busy||stale||nameMode||!selected.size||result.cancelled} onClick={()=>void preview()}>生成隔离预览（{selected.size}）</button>
    </>}
   </div>
  </div>}
  {result&&<div className="lh-dup-meta-bar"><span>{new Date(result.createdAt*1000).toLocaleString('zh-CN',{hour12:false})} · 共 <b>{result.total}</b> 组 · 可隔离约 <b>{formatSize(result.reclaimableBytes)}</b></span>{!nameMode&&selected.size>0&&<span className="lh-dup-sel-inline">已选 <b>{selected.size}</b> 份（{formatSize(selectedReclaimableBytes)}）<button type="button" className="lh-ghost-btn" disabled={busy} onClick={()=>setExpandedGroups(new Set(result?.groups.filter(g=>g.files.some(f=>selected.has(f.path))).map(g=>g.hash)||[]))}>展开已选组</button><button type="button" className="lh-ghost-btn" disabled={busy} onClick={()=>{setSelected(new Set());setSelectedSizes(new Map());}}>清空</button></span>}</div>}
  {stale&&!busy&&<div className="lh-inline-banner">当前为上次检测结果，可能已变化；请重新检测后再选择副本。</div>}
  {result&&result.total>0&&rootAccess&&rootAccess!=='readWrite'&&!stale&&<div className="lh-shared-profile-strip" role="status"><span>当前目录为只读保护模式；勾选副本并生成隔离预览后，点「授予写入权限」即可安全移入隔离区。</span></div>}
 {progress&&<div role="status" className="scan-progress">{progress}</div>}{error&&<div role="alert" className="error">{error}</div>}
 <div className={`workflow-body duplicate-groups workspace-content${!result||(!nameMode&&result&&!result.total&&!result.cancelled&&!result.warnings.length)?' is-empty-body':''}`}>{nameMode&&<><p className="notice">同名线索 {result?.nameGroupCount||0} 组，每页展示50组，使用下方翻页。仅建议逐项核对，只有SHA-256相同才归入内容重复；不按名称自动选中或删除。</p>{result?.nameGroups?.map(g=><section className="duplicate-group name-clue-group" key={g.name}><SectionHeading title={g.name} count={g.files.length} description="同名只作线索，请逐项核对内容。"/><div className="name-clue-list">{g.files.map(f=><div className="name-clue-row" key={f.path}><span title={`${f.size.toLocaleString('zh-CN')} 字节`}>{f.path}</span><small>{formatSize(f.size)}</small>{onQuickLook&&<button className="reveal-btn" disabled={busy} title="快速预览此文件" onClick={()=>onQuickLook(rootId,f.path)}>预览</button>}<button className="reveal-btn" disabled={busy} title="在资源管理器中定位此文件" onClick={()=>void call('reveal_in_explorer',{rootId,relativePath:f.path}).catch(e=>setError(String(e)))}>定位</button></div>)}</div></section>)}</>}{result?.cancelled&&<div className="notice">检测已取消，结果不完整，不能生成隔离预览。</div>}{!nameMode&&result?.groups.map(group=><section className="duplicate-group" key={group.hash+group.size}><div className="duplicate-group-head"><b>{group.files.length} 份相同内容</b><span title={`${group.size.toLocaleString('zh-CN')} 字节`}>{formatSize(group.size)} / 份</span><span title={`合计 ${(group.size*group.files.length).toLocaleString('zh-CN')} 字节`}>合计 {formatSize(group.size*group.files.length)}；副本 {formatSize(group.size*(group.files.length-Math.max(1,group.files.filter(f=>protectedFile(f.path)).length)))}</span><details className="duplicate-hash"><summary>内容校验 SHA-256</summary><code>{group.hash}</code></details></div><div className="record-table-wrap"><table className="record-table duplicate-file-table"><tbody>{ordered(group).slice(0,expandedGroups.has(group.hash)?100:3).map((file,index)=><tr key={file.path} data-state={selected.has(file.path)?'ready':'retained'}><td className="duplicate-check"><input aria-label={`隔离 ${file.path}`} type="checkbox" disabled={protectedFile(file.path)||pageLoading||busy||stale||result.cancelled||(!selected.has(file.path)&&group.files.filter(f=>selected.has(f.path)).length>=group.files.length-1)} checked={selected.has(file.path)} onChange={()=>choose(file.path,group)}/></td><td><span className="duplicate-file-path">{file.path}</span>{formatMtime(file)&&<small className="record-secondary">修改时间：{formatMtime(file)}</small>}</td><td><div className="duplicate-row-actions"><span title={protectedFile(file.path)?'受保护原件仅在查重隔离中跳过，不影响普通整理规则':index===0?'按当前保留偏好排序排在首位；软件不自动识别哪份是业务原件，请按需核对':undefined}><StatusTag state={selected.has(file.path)?'ready':'retained'} label={protectedFile(file.path)?'原件保护':selected.has(file.path)?'将加入隔离预览':index===0?({path:'按路径建议保留',shortest:'最短路径建议保留',newest:'最新修改建议保留',oldest:'最早修改建议保留',preferDir:'指定目录建议保留'}[keepPreference]||'排序首位建议保留'):'保留'}/></span>{onQuickLook&&<button className="reveal-btn" disabled={busy} title="快速预览此文件" onClick={()=>onQuickLook(rootId,file.path)}>预览</button>}<button className="reveal-btn" disabled={busy} title="在资源管理器中定位此文件" onClick={()=>void call('reveal_in_explorer',{rootId,relativePath:file.path}).catch(e=>setError(String(e)))}>定位</button></div></td></tr>)}</tbody></table></div>{group.files.length>3&&<button className="duplicate-expand" onClick={()=>setExpandedGroups(current=>{const next=new Set(current);if(next.has(group.hash))next.delete(group.hash);else next.add(group.hash);return next;})}>{expandedGroups.has(group.hash)?'收起组内文件':`展开本组 ${Math.min(group.files.length,100)} 份文件`}</button>}{group.files.length>100&&expandedGroups.has(group.hash)&&<p>本组仅展开前100份；未显示文件保持原位。</p>}</section>)}{!result&&<div className="empty workspace-empty-hero"><span className="lh-empty-icon is-lg" aria-hidden="true"><Files size={22} strokeWidth={1.6}/></span><strong>检测重复文件</strong><p>{rootId?'基于 SHA-256 精确比对，仅隔离副本，不删除原文件。':'请先在左侧选择一个文件夹。'}</p><button type="button" className="primary lh-empty-primary" disabled={!rootId||busy} onClick={()=>void start()}>开始检测</button>{onManageProtection&&<button className="lh-ghost-btn" disabled={!rootId||busy} onClick={()=>onManageProtection({rootId})}>设置原件保护…</button>}</div>}{!nameMode&&result&&!result.total&&<div className="empty">{result.warnings.length?'没有可确认的重复组，请先检查跳过提示。':'本次范围内没有发现内容相同的独立文件。'}</div>}{result&&result.warnings.length>0&&<details className="lh-dup-warnings"><summary>{result.warnings.length} 条跳过或变化提示</summary><div className="lh-dup-warnings-body">{result.warnings.map((w,i)=><p key={i}>{w}</p>)}</div></details>}</div>
 {result&&((nameMode?(result.nameGroupCount||0):result.total)>(nameMode?(result.nameGroups?.length||0):result.groups.length)||result.offset>0)&&<div className="workflow-pager"><span>{(nameMode?result.nameGroupCount:result.total)?result.offset+1:0}–{Math.min(result.offset+(nameMode?(result.nameGroups?.length||0):result.groups.length),nameMode?(result.nameGroupCount||0):result.total)} / {nameMode?(result.nameGroupCount||0):result.total} 组</span><button disabled={pageLoading||busy||result.offset===0} onClick={()=>void load(Math.max(0,result.offset-50))}>上一页</button><button disabled={pageLoading||busy||result.offset+(nameMode?(result.nameGroups?.length||0):result.groups.length)>=(nameMode?(result.nameGroupCount||0):result.total)} onClick={()=>void load(result.offset+50)}>下一页</button></div>}
 </section>;
}

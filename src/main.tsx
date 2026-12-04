import React, {useEffect,useMemo,useRef,useState} from 'react';
import {createRoot} from 'react-dom/client';
import {invoke,isTauri} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {Folder,FolderOpen,ScanLine,ListFilter,Files,History,Settings,Play,RefreshCw,Plus,ChevronRight,ChevronDown,File,Music,Image,Film,FileText,Box,ShieldCheck,Search,ArrowRight} from 'lucide-react';
import './style.css';
import {RulesPanel,type Rule} from './RulesPanel';
import './scan-progress.css';
import './workflow.css';
import './visual-system.css';
import './workspace.css';
import './dialogs.css';
import {OrganizerPanel} from './OrganizerPanel';
import {HistoryPanel} from './HistoryPanel';
import {SettingsPanel} from './SettingsPanel';
import {DuplicatesPanel} from './DuplicatesPanel';
import {TasksPanel} from './TasksPanel';
import {FolderMonitorPanel} from './FolderMonitorPanel';
import {SnapshotStatus} from './SnapshotStatus';
import type {Root,Profile,Preview} from './domain';
type Entry={path:string;parent:string;name:string;extension:string;directory:boolean;size:number;files:number;modified:number|null;readonly:boolean;category:string;categories:Record<string,number>};
type Scan={id:string;rootId:string;entries:Entry[];warnings:string[];skipped:number;cancelled:boolean;timestamp:number};
type ScanProgress={rootId:string;entries:number;files:number;bytes:number;elapsedMs:number;stage:'scanning'|'saving'};
const colors:Record<string,string>={'音乐':'#e5ce5a','图片':'#79c8e9','视频':'#89c75f','文档':'#b28be1','其他':'#ed927c'};
const categoryIcons=[Music,Image,Film,FileText,Box];
function bytes(n:number){if(!n)return '0 B';const i=Math.min(4,Math.floor(Math.log(n)/Math.log(1024)));return `${(n/1024**i).toLocaleString('zh-CN',{maximumFractionDigits:i?2:0})} ${['B','KB','MB','GB','TB'][i]}`;}
function App(){
 const [restoredScan,setRestoredScan]=useState(false);
 const [includeSpecial,setIncludeSpecial]=useState(false);
 const [queueCount,setQueueCount]=useState(0);
 const [profiles,setProfiles]=useState<Profile[]>([{id:'default',name:'默认方案',rootIds:[],monitorEnabled:false,intervalSeconds:60}]),[profileId,setProfileId]=useState('default'),[taskBusy,setTaskBusy]=useState(false),[historyRefresh,setHistoryRefresh]=useState(0),[initialPreview,setInitialPreview]=useState<Preview|null>(null);
 async function refreshRules(){const [rules,profiles]=await Promise.all([call<Rule[]>('rules_list'),call<Profile[]>('profiles_list')]);setRules(rules);setProfiles(profiles);setInitialPreview(null);setPlanRevision(v=>v+1);if(!profiles.some(p=>p.id===profileId))setProfileId('default');}
 function filesChanged(){setScan(null);setPlanRevision(v=>v+1);setHistoryRefresh(v=>v+1);setMessage('任务已记录；再次整理前请重新扫描');setPage('history');}
 async function removeRoot(id:string){await call('root_remove',{id});setRoots(await call<Root[]>('root_list'));if(rootId===id)setRootId('');}
 const [progress,setProgress]=useState<ScanProgress|null>(null),[elapsed,setElapsed]=useState(0);
 const [page,setPage]=useState('scanner'),[roots,setRoots]=useState<Root[]>([]),[rootId,setRootId]=useState(''),[scan,setScan]=useState<Scan|null>(null),[rules,setRules]=useState<Rule[]>([]),[planRevision,setPlanRevision]=useState(0),[busy,setBusy]=useState(false),[message,setMessage]=useState('就绪 · 请选择一个目录'),[error,setError]=useState(''),[query,setQuery]=useState(''),[open,setOpen]=useState(new Set([''])),[selected,setSelected]=useState(''),[limit,setLimit]=useState(500);
 useEffect(()=>{if(!isTauri())return;let disposed=false;let stop:(()=>void)|undefined;void listen('fileflow:files-changed',()=>{setScan(null);setInitialPreview(null);setPlanRevision(v=>v+1);setHistoryRefresh(v=>v+1);setMessage('自动整理已记录，可在监控与历史查看；浏览文件请重新扫描');}).then(fn=>{if(disposed)fn();else stop=fn;}).catch(()=>{});return()=>{disposed=true;stop?.();};},[]);
 const generation=useRef(0);const root=roots.find(r=>r.id===rootId);const total=scan?.entries[0];
 useEffect(()=>{if(!isTauri())return;let disposed=false;let stop:(()=>void)|undefined;let revision=0;
  void listen('fileflow:configuration-changed',()=>{const request=++revision;setInitialPreview(null);setPlanRevision(v=>v+1);setMessage('配置已变化 · 请重新生成整理预览');
   void Promise.all([call<Root[]>('root_list'),call<Rule[]>('rules_list'),call<Profile[]>('profiles_list')]).then(([roots,rules,profiles])=>{if(disposed||request!==revision)return;setRoots(roots);setRules(rules);setProfiles(profiles);setRootId(id=>roots.some(r=>r.id===id)?id:'');setProfileId(id=>profiles.some(p=>p.id===id)?id:'default');}).catch(e=>{if(!disposed)setError(String(e));});
  }).then(fn=>{if(disposed)fn();else stop=fn;}).catch(()=>{});return()=>{disposed=true;stop?.();};
 },[]);
 async function call<T>(cmd:string,args?:Record<string,unknown>):Promise<T>{if(!isTauri())throw new Error('请通过 Windows 桌面版运行，以访问本地目录。网页模式仅展示界面。');return invoke<T>(cmd,args);}
 async function action(fn:()=>Promise<void>){setError('');try{await fn();}catch(e){setError(String(e));}}
 useEffect(()=>{if(isTauri())void action(async()=>{setRoots(await call<Root[]>('root_list'));setRules(await call<Rule[]>('rules_list'));setProfiles(await call<Profile[]>('profiles_list'));});},[]);
 useEffect(()=>{const g=++generation.current;setScan(null);setRestoredScan(false);setPlanRevision(v=>v+1);setOpen(new Set(['']));setLimit(500);if(rootId)void action(async()=>{const s=await call<Scan|null>('scan_latest',{rootId});if(g===generation.current){setScan(s);setRestoredScan(!!s);if(s)setMessage(s.cancelled?'已恢复未完成的扫描结果 · 请重新扫描':'已恢复历史扫描快照 · 文件可能已变化');}});},[rootId]);
 async function pick(){await action(async()=>{const r=await call<Root|null>('select_directory');if(r){setRoots(await call('root_list'));setRootId(r.id);setMessage('目录已授权 · 只读');}});}
 async function start(){
  if(!rootId||busy||taskBusy)return;
  ++generation.current;setInitialPreview(null);setBusy(true);setPlanRevision(v=>v+1);setProgress(null);setElapsed(0);setMessage('正在扫描目录…');
  const started=performance.now();let active=true,polling=false;
  const timer=setInterval(()=>{
   setElapsed((performance.now()-started)/1000);
   if(polling)return;polling=true;
   void call<ScanProgress|null>('scan_progress',{rootId}).then(p=>{if(active&&p)setProgress(p);}).catch(()=>{}).finally(()=>{polling=false;});
  },200);
  try{setError('');const s=await call<Scan>('scan_start',{rootId,includeSpecial});setScan(s);setRestoredScan(false);setLimit(500);setMessage(s.cancelled?'扫描已取消 · 当前结果不完整':`扫描完成 · ${((performance.now()-started)/1000).toFixed(2)} 秒 · ${s.skipped} 项已跳过`);}
  catch(e){setRestoredScan(true);setError(String(e));setMessage('扫描失败 · 如有列表则仍为上次结果，请重试');}
  finally{active=false;clearInterval(timer);setBusy(false);setProgress(null);}
 }
 async function cancelScan(){setMessage('正在取消…');await action(async()=>{await call('scan_cancel');});}
 // Build and sort once per snapshot, rather than again on every expand/filter.
 const children=useMemo(()=>{const map=new Map<string,Entry[]>();if(!scan)return map;for(let i=1;i<scan.entries.length;i++){const e=scan.entries[i];let list=map.get(e.parent);if(!list){list=[];map.set(e.parent,list);}list.push(e);}const collator=new Intl.Collator('zh-CN');for(const list of map.values())list.sort((a,b)=>Number(b.directory)-Number(a.directory)||b.size-a.size||collator.compare(a.name,b.name));return map;},[scan]);
 const directoryCount=useMemo(()=>scan?.entries.reduce((n,e)=>n+Number(e.directory),0)||0,[scan]);
 const rows=useMemo(()=>{if(!scan)return [];const out:{entry:Entry;depth:number}[]=[];function walk(p:string,d:number){for(const e of children.get(p)||[]){out.push({entry:e,depth:d});if(e.directory&&open.has(e.path))walk(e.path,d+1);}}if(query){const needle=query.toLowerCase();for(let i=1;i<scan.entries.length;i++){const e=scan.entries[i];if(e.path.toLowerCase().includes(needle))out.push({entry:e,depth:0});}}else walk('',0);return out;},[scan,children,open,query]);
 async function saveRule(rule:Rule){await call('rule_save',{rule});setRules(await call<Rule[]>('rules_list'));setInitialPreview(null);setMessage('规则已保存');setPlanRevision(v=>v+1);}
 async function deleteRule(id:string){await call('rule_delete',{id});setRules(await call<Rule[]>('rules_list'));setInitialPreview(null);setMessage('规则已删除');setPlanRevision(v=>v+1);}
 async function toggleRule(id:string,enabled:boolean){const updated=await call<Rule>('rule_set_enabled',{id,enabled});setRules(current=>current.map(r=>r.id===id?updated:r));setInitialPreview(null);setPlanRevision(v=>v+1);setMessage(enabled?'规则已启用 · 下次预览生效':'规则已停用 · 下次预览生效');return updated;}
 const nav=[['scanner',ScanLine,'文件扫描','分析目录与存储空间'],['rules',ListFilter,'规则管理','自定义文件整理规则'],['organizer',FolderOpen,'文件整理','检查整理前后的变化'],['monitor',RefreshCw,'文件夹监控','稳定检测与自动整理'],['tasks',Files,'待确认任务','拖入文件与目录监听'],['duplicates',Files,'重复文件','内容校验与安全隔离'],['exceptions',ShieldCheck,'异常中心','冲突、失败与暂停任务'],['history',History,'历史记录','扫描记录与操作日志']] as const;
 return <div className="app"><aside><div className="brand"><FolderOpen size={22}/><b>FileFlow</b><span>1.8</span></div><nav>{nav.map(([key,Icon,label,sub])=><button key={key} className={page===key?'active':''} onClick={()=>setPage(key)}><Icon size={35} strokeWidth={1.4}/><span>{label}{key==='tasks'&&queueCount>0?` (${queueCount})`:null}<small>{sub}</small></span></button>)}</nav><div className="side-bottom"><div><ShieldCheck size={16}/> 本地处理 · 明确授权</div><button onClick={()=>setPage('settings')}><Settings size={19}/> 设置与授权目录</button><small>FILEFLOW · LOCAL FILE MANAGER</small></div></aside>
 <main><header><label>文件夹：</label><select aria-label="扫描目录" value={rootId} disabled={busy||taskBusy} onChange={e=>{setInitialPreview(null);setRootId(e.target.value);}}><option value="">选择已授权目录</option>{roots.map(r=><option key={r.id} value={r.id}>{r.path.replace(/^\\\\\?\\/,'')}</option>)}</select><select aria-label="当前规则方案" className="global-profile-select" value={profileId} disabled={taskBusy} onChange={e=>{setInitialPreview(null);setProfileId(e.target.value);}}>{profiles.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</select><button title="选择文件夹" disabled={busy||taskBusy} onClick={pick}><FolderOpen/></button><button title="设置" onClick={()=>setPage('settings')}><Settings/></button></header>
 {page==='scanner'&&<section className="summary">{Object.keys(colors).map((cat,i)=>{const Icon=categoryIcons[i];return <div key={cat}><Icon color={colors[cat]} size={31} strokeWidth={1.6}/><span>{cat}<small>{bytes(total?.categories[cat]||0)}</small></span></div>})}<div className="total"><Folder size={31}/><span>总计使用<small>{bytes(total?.size||0)}</small></span></div></section>}
 {(page==='scanner'||busy)&&<div className="toolbar"><div className="tools"><button title="刷新扫描" disabled={!rootId||busy||taskBusy} onClick={start}><RefreshCw size={18}/></button><button title="展开全部" onClick={()=>setOpen(new Set(scan?.entries.filter(e=>e.directory).map(e=>e.path)||[]))}><ListFilter size={18}/></button><button title="折叠全部" onClick={()=>setOpen(new Set(['']))}><Files size={18}/></button><span className="divider"/><span className="readonly"><ShieldCheck size={15}/> 只读</span></div><label className="scan-extra"><input type="checkbox" checked={includeSpecial} disabled={busy||taskBusy} onChange={e=>setIncludeSpecial(e.target.checked)}/>包含隐藏/系统项</label><div className="scan-total"><strong>{bytes(total?.size||0)}</strong> <span>（{total?.files.toLocaleString()||0} 个文件，{directoryCount} 个文件夹）</span></div>{busy?<button className="primary" onClick={()=>void cancelScan()}>取消扫描</button>:<button className="primary" disabled={!rootId||taskBusy} onClick={start}><Play size={21}/> 扫描</button>}</div>}
 {busy&&<div className="scan-progress" role="status"><span className="scan-spinner"/><span>{progress?.stage==='saving'?'正在保存扫描结果':'正在扫描'} · 已发现 {(progress?.entries||0).toLocaleString()} 项，{(progress?.files||0).toLocaleString()} 个文件 · {bytes(progress?.bytes||0)}</span><span>{elapsed.toFixed(1)} 秒</span></div>}
 {error&&<div role="alert" className="error">{error}</div>}
 {page==='scanner'&&<><div className="table-options"><div className="scan-heading"><span>{root?.name||'文件扫描'}</span>{scan&&<SnapshotStatus timestamp={scan.timestamp} restored={restoredScan} cancelled={scan.cancelled} scanning={busy}/>}</div><label><Search size={14}/><input placeholder="筛选文件名或路径" value={query} onChange={e=>{setQuery(e.target.value);setLimit(500);}}/></label></div><div className="table-scroll"><table className="file-table"><thead><tr><th>名称</th><th>文件数</th><th>大小</th><th>占比</th><th>修改时间</th></tr></thead><tbody>{rows.slice(0,limit).map(({entry:e,depth})=><tr key={e.path} title={e.path} className={selected===e.path?'selected':''} onClick={()=>setSelected(e.path)}><td colSpan={5} className="row-cell"><div className="capacity" style={{width:`${total?.size?Math.max(.15,e.size/total.size*100):0}%`}}>{Object.keys(colors).map(c=><i key={c} style={{background:colors[c],width:`${e.size?(e.categories[c]||0)/e.size*100:0}%`}}/>)}</div><div className="file-row"><div style={{paddingLeft:12+depth*18}}><button className="expander" disabled={!e.directory} aria-label={open.has(e.path)?'折叠':'展开'} onClick={ev=>{ev.stopPropagation();const next=new Set(open);next.has(e.path)?next.delete(e.path):next.add(e.path);setOpen(next);}}>{e.directory&&(open.has(e.path)?<ChevronDown size={13}/>:<ChevronRight size={13}/>)}</button>{e.directory?<Folder size={17} className="folder-icon"/>:<File size={15} className="file-icon"/>}<span>{e.name}</span></div><span>{e.directory?e.files:'—'}</span><span>{bytes(e.size)}</span><span>{total?.size?(e.size/total.size*100).toFixed(2):'0'} %</span><span>{e.modified?new Date(e.modified*1000).toLocaleString('zh-CN',{hour12:false}):'—'}</span></div></td></tr>)}</tbody></table>{!scan&&<div className="empty"><ScanLine size={48}/><h3>从一个文件夹开始</h3><p>选择目录，分析文件类型、容量和层级结构。</p><button onClick={pick}>选择本地文件夹</button><small>不读取文件正文，不修改源文件</small></div>}{scan&&rows.length===0&&<div className="empty">没有符合条件的文件</div>}{rows.length>limit&&<button className="load-more" onClick={()=>setLimit(limit+500)}>显示更多（已显示 {limit} / {rows.length} 项）</button>}</div></>}
 <RulesPanel active={page==='rules'} rules={rules} roots={roots} rootId={rootId} profiles={profiles} profileId={profileId} call={call} onProfileChange={id=>{setInitialPreview(null);setProfileId(id);}} onRefresh={refreshRules} onSave={saveRule} onDelete={deleteRule} onToggle={toggleRule} onDuplicate={async id=>{await call('rule_duplicate',{id});await refreshRules();}}/>
 <OrganizerPanel active={page==='organizer'} rootId={rootId} profileId={profileId} profileEnabled={profiles.find(p=>p.id===profileId)?.enabled!==false} contextKey={`${rootId}|${profileId}|${scan?.id}|${planRevision}`} call={call} onBusy={setTaskBusy} onFinished={filesChanged} initialPreview={initialPreview}/>
 <TasksPanel active={page==='tasks'} roots={roots} call={call} profiles={profiles} profileId={profileId} onProfile={setProfileId} onCount={setQueueCount} onAccepted={async()=>{setRoots(await call<Root[]>('root_list'));setPage('tasks');}} onPreview={p=>{setRootId(p.batch.rootId);setProfileId(p.batch.profileId);setInitialPreview(p);setMessage('所选内容的预览已生成；其他目录预览可在待确认任务查看');setPage('organizer');}}/>
 <FolderMonitorPanel active={page==='monitor'} call={call} roots={roots} profiles={profiles} onPick={pick} onPreview={p=>{setRootId(p.batch.rootId);setProfileId(p.batch.profileId);setInitialPreview(p);setPage('organizer');}} onHistory={()=>{setHistoryRefresh(v=>v+1);setPage('history');}}/>
 <HistoryPanel active={page==='history'||page==='exceptions'} exceptions={page==='exceptions'} onPreview={p=>{setRootId(p.batch.rootId);setProfileId(p.batch.profileId);setInitialPreview(p);setPage('organizer');}} refreshKey={historyRefresh} call={call} onBusy={setTaskBusy} onChanged={filesChanged}/>
 <DuplicatesPanel active={page==='duplicates'} rootId={rootId} profileId={profileId} call={call} onBusy={setTaskBusy} onPreview={p=>{setRootId(p.batch.rootId);setProfileId(p.batch.profileId);setInitialPreview(p);setPage('organizer');}}/>
 <SettingsPanel active={page==='settings'} roots={roots} busy={busy||taskBusy} call={call} onPick={pick} onRootsChange={value=>{setRoots(value);setPlanRevision(v=>v+1);}} onRemove={removeRoot}/>
 {scan&&scan.warnings.length>0&&page==='scanner'&&<details className="warnings"><summary>{scan.warnings.length} 条扫描异常（最多保留 500 条）</summary>{scan.warnings.map((w,i)=><div key={i}>{w}</div>)}</details>}
 <footer><span className={busy?'status-dot busy':'status-dot'}/><span>{message}</span><span className="footer-right">{selected||'文件操作仅在明确授权后执行'}<span>Windows · FileFlow V1.8.6</span></span></footer></main></div>;
}
createRoot(document.getElementById('root')!).render(<React.StrictMode><App/></React.StrictMode>);

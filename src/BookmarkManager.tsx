import {Select} from './Select';
import {useEffect,useRef,useState} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {Bookmark,Plus,ChevronDown,ChevronUp,ArrowUp,ArrowDown,Trash2} from 'lucide-react';
import {bookmarkColors,bookmarkConfig,bookmarkItems,type BookmarkConfig,type DropzoneStatus} from './DropzoneSurface';
export function BookmarkManager({status,locked,onSave,onDraft}:{onDraft?:(dirty:boolean,discard:()=>void)=>void;status:DropzoneStatus;locked:boolean;onSave:(items:BookmarkConfig[])=>Promise<void>}){
 const items=bookmarkItems(status),[editing,setEditing]=useState<string|null>(null),[draft,setDraft]=useState<BookmarkConfig|null>(null),[newProfile,setNewProfile]=useState(''),[remove,setRemove]=useState<string|null>(null),[draftNotice,setDraftNotice]=useState('');
 useEffect(()=>{if(editing){const b=items.find(b=>b.id===editing);if(!b){setEditing(null);setDraft(null);}}},[status]);
 const available=status.profiles.filter(p=>p.enabled&&!items.some(b=>b.profileId===p.id));
 const dirty=!!editing&&!!draft&&JSON.stringify(draft)!==JSON.stringify(items.find(b=>b.id===draft.id)?bookmarkConfig(items.find(b=>b.id===draft.id)!):null);
 const draftCallback=useRef(onDraft);draftCallback.current=onDraft;
 const previewInFlight=useRef(false);
 const previewPending=useRef<BookmarkConfig[]|null|undefined>(undefined);
 const previewActive=useRef(false);
 function flushPreview(){
  if(previewInFlight.current||previewPending.current===undefined)return;
  const payload=previewPending.current;
  previewPending.current=undefined;
  previewInFlight.current=true;
  previewActive.current=payload!==null;
  void invoke('dropzone_preview',{bookmarks:payload}).catch(()=>{}).finally(()=>{
   previewInFlight.current=false;
   flushPreview();
  });
 }
 function queuePreview(payload:BookmarkConfig[]|null){
  previewPending.current=payload;
  flushPreview();
 }
 function clearPreview(){
  if(previewActive.current||previewPending.current){
   queuePreview(null);
  }
 }
 useEffect(()=>{draftCallback.current?.(dirty,()=>{clearPreview();setEditing(null);setDraft(null);setDraftNotice('');});},[dirty]);
 useEffect(()=>()=>{clearPreview();draftCallback.current?.(false,()=>{});},[]);
 useEffect(()=>{
  if(!editing||!draft||!dirty){clearPreview();return;}
  if(!status.visible||Array.from(draft.shortName.trim()).length>2)return;
  const sanitized:BookmarkConfig={...draft,shortName:Array.from(draft.shortName.trim()).slice(0,2).join('')};
  const next=items.map(b=>b.id===sanitized.id?sanitized:bookmarkConfig(b)).map(b=>b.edge===sanitized.edge&&b.monitor===sanitized.monitor?{...b,position:sanitized.position}:b);
  queuePreview(next);
 },[draft,editing,dirty,status.visible]);
 function edit(b:BookmarkConfig){if(dirty){setDraftNotice('请先保存当前书签，或放弃本次修改后再切换。');return;}setDraftNotice('');if(editing===b.id){setEditing(null);setDraft(null);}else{setEditing(b.id);setDraft(bookmarkConfig(b));}setRemove(null);}
 async function add(){const id=['1','2','3','4'].find(id=>!items.some(b=>b.id===id)),p=available.find(p=>p.id===newProfile)||available[0];if(!id||!p)return;const color=bookmarkColors.find(([c])=>!items.some(b=>b.color===c))?.[0]||'blue';await onSave([...items.map(bookmarkConfig),{id,profileId:p.id,shortName:Array.from(p.name).slice(0,2).join(''),monitor:null,edge:'right',color,position:24,visible:true,size:'standard'}]);}
 async function save(){if(!draft)return;previewActive.current=false;const next=items.map(b=>b.id===draft.id?draft:bookmarkConfig(b)).map(b=>b.edge===draft.edge&&b.monitor===draft.monitor?{...b,position:draft.position}:b);await onSave(next);setEditing(null);setDraft(null);setDraftNotice('');}
 async function reorder(index:number,delta:number){const next=items.map(bookmarkConfig);[next[index],next[index+delta]]=[next[index+delta],next[index]];await onSave(next);}
 return <div className="bookmark-manager">
  <div className="bookmark-manager-heading"><span>投递书签 <b>{items.length} / 4</b></span><small>每个方案对应一个入口 · 修改后单独保存</small></div>
  {draftNotice&&<div className="settings-notice" role="status">{draftNotice}</div>}
  <div className="bookmark-config-list">{items.map((b,index)=>{const p=status.profiles.find(p=>p.id===b.profileId),unavailable=!p?'方案已删除':!p.enabled?'方案已停用':'';return <article key={b.id} className={`bookmark-config tone-${b.color}`}>
   <div className="bookmark-config-head"><span className="bookmark-mini"><Bookmark size={13}/>{b.shortName||Array.from(p?.name||'投递').slice(0,2).join('')}</span><div><strong>{p?.name||'方案已删除'}</strong><small>{unavailable||`${b.edge==='left'?'左侧':b.edge==='top'?'顶部':'右侧'} · ${status.visible&&b.visible?'正在显示':b.visible?'随总开关显示':'已隐藏'}`}</small>{b.layoutNote&&<small className="bookmark-layout-note">{b.layoutNote}</small>}</div><button aria-label={`配置书签 ${index+1}`} aria-expanded={editing===b.id} disabled={locked} onClick={()=>edit(b)}>{editing===b.id?<ChevronUp size={14}/>:<ChevronDown size={14}/>}配置</button></div>
   {editing===b.id&&draft&&<div className="bookmark-config-form">
    <div className="bookmark-fields"><label>绑定方案<Select aria-label={`书签 ${index+1} 绑定方案`} disabled={locked} value={draft.profileId||''} onChange={e=>setDraft({...draft,profileId:e.target.value})}>{unavailable&&<option value={draft.profileId||''}>{unavailable}</option>}{status.profiles.filter(p=>p.enabled&&(p.id===b.profileId||!items.some(other=>other.id!==b.id&&other.profileId===p.id))).map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</Select></label><label>两字简称<input aria-label="书签简称" maxLength={8} value={draft.shortName} placeholder="自动取前两字" disabled={locked} onChange={e=>setDraft({...draft,shortName:e.target.value})} onBlur={e=>setDraft(cur=>cur?{...cur,shortName:Array.from(e.target.value.trim()).slice(0,2).join('')}:cur)}/>{Array.from(draft.shortName).length>2&&<small className="monitor-error">简称最多 2 个字</small>}</label></div>
    <fieldset className="bookmark-color-options" disabled={locked}><legend>书签颜色</legend>{bookmarkColors.map(([color,name])=><label key={color} className={`tone-${color} ${draft.color===color?'is-selected':''}`}><input type="radio" name={`bookmark-color-${b.id}`} checked={draft.color===color} onChange={()=>setDraft({...draft,color})}/><i/>{name}</label>)}</fieldset>
    <div className="bookmark-fields"><label>停靠边<Select aria-label="书签停靠边" disabled={locked} value={draft.edge} onChange={e=>setDraft({...draft,edge:e.target.value as BookmarkConfig['edge']})}><option value="left">屏幕左侧</option><option value="right">屏幕右侧</option><option value="top">屏幕顶部</option></Select></label><label>显示器<Select aria-label="书签显示器" disabled={locked} value={draft.monitor||''} onChange={e=>setDraft({...draft,monitor:e.target.value||null})}><option value="">主显示器</option>{draft.monitor&&!status.monitors?.includes(draft.monitor)&&<option value={draft.monitor}>原显示器未连接 · 暂用主屏</option>}{status.monitors?.map(m=><option key={m} value={m}>{m}</option>)}</Select></label></div>
    <div className="bookmark-fields"><label>书签尺寸<Select aria-label="书签尺寸" disabled={locked} value={draft.size||'standard'} onChange={e=>setDraft({...draft,size:e.target.value as BookmarkConfig['size']})}><option value="compact">紧凑（更省空间）</option><option value="standard">标准（默认）</option><option value="large">宽松（更大更醒目）</option></Select></label><p className="bookmark-sizing-help">切换尺寸与拖动位置会实时预览到桌面，也可直接按住桌面书签手柄上下拖动。</p></div>
    <label className="bookmark-offset">同侧起点 <input aria-label="书签同侧起点" type="range" min={8} max={92} disabled={locked} value={draft.position} onChange={e=>setDraft({...draft,position:Number(e.target.value)})}/><span>{draft.position}%</span></label>
    <label className="bookmark-show"><input type="checkbox" disabled={locked} checked={draft.visible} onChange={e=>setDraft({...draft,visible:e.target.checked})}/>显示这个书签</label>
    <div className="bookmark-config-actions"><button aria-label={`上移书签 ${index+1}`} disabled={locked||index===0} onClick={()=>void reorder(index,-1).catch(()=>{})}><ArrowUp size={13}/>上移</button><button aria-label={`下移书签 ${index+1}`} disabled={locked||index===items.length-1} onClick={()=>void reorder(index,1).catch(()=>{})}><ArrowDown size={13}/>下移</button><button className="button-danger-quiet" disabled={locked||items.length===1} onClick={()=>setRemove(b.id)}><Trash2 size={13}/>移除</button><button disabled={locked} onClick={()=>{clearPreview();setEditing(null);setDraft(null);setDraftNotice('');}}>放弃本次修改</button><button className="button-accent bookmark-save" disabled={locked||Array.from(draft.shortName).length>2} onClick={()=>void save().catch(()=>{})}>保存书签</button></div>
    {remove===b.id&&<div className="bookmark-remove-confirm">只移除此书签，方案和文件都会保留。<button disabled={locked} onClick={()=>void onSave(items.filter(item=>item.id!==b.id).map(bookmarkConfig)).then(()=>setRemove(null)).catch(()=>{})}>确认移除书签</button><button disabled={locked} onClick={()=>setRemove(null)}>取消</button></div>}
   </div>}
  </article>;})}</div>
  <div className="bookmark-add"><Select aria-label="新书签方案" disabled={locked||items.length>=4||!available.length} value={available.some(p=>p.id===newProfile)?newProfile:available[0]?.id||''} onChange={e=>setNewProfile(e.target.value)}>{!available.length&&<option value="">没有可用的未绑定方案</option>}{available.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</Select><button disabled={locked||items.length>=4||!available.length} onClick={()=>void add().catch(()=>{})}><Plus size={13}/>添加书签</button></div>
  {!available.length&&items.length<4&&<small className="settings-muted">全部已启用方案均有书签。如需新入口，请先在规则管理中创建其他方案。</small>}
 </div>;
}

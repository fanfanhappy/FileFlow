import {Select} from './Select';
import {useEffect,useRef,useState} from 'react';
import {invoke} from '@tauri-apps/api/core';
import {Bookmark,Plus,ChevronDown,ChevronUp,ArrowUp,ArrowDown,Trash2} from 'lucide-react';
import {bookmarkColors,bookmarkConfig,bookmarkItems,bookmarkScalePercent,bookmarkSizeToken,type BookmarkConfig,type DropzoneStatus} from './DropzoneSurface';

const sizePresets = [
  [85, '紧凑'],
  [100, '标准'],
  [125, '宽松'],
] as const;

export function BookmarkManager({status,locked,onSave,onDraft}:{onDraft?:(dirty:boolean,discard:()=>void)=>void;status:DropzoneStatus;locked:boolean;onSave:(items:BookmarkConfig[])=>Promise<void>}){
 const items=bookmarkItems(status),[editing,setEditing]=useState<string|null>(null),[draft,setDraft]=useState<BookmarkConfig|null>(null),[newProfile,setNewProfile]=useState(''),[remove,setRemove]=useState<string|null>(null),[draftNotice,setDraftNotice]=useState('');
 const first=items[0];
 const globalSize:string=first?.size||'standard';
 const globalSavedScale=bookmarkScalePercent(globalSize);
 const globalEdge:BookmarkConfig['edge']=first?.edge||'right';
 const globalMonitor=first?.monitor||null;
 const globalSavedPos=first?.position??24;
 const [sliderPos,setSliderPos]=useState(globalSavedPos);
 const [sliderScale,setSliderScale]=useState(globalSavedScale);
 const slidingPosRef=useRef(false);
 const slidingScaleRef=useRef(false);

 useEffect(()=>{if(!slidingPosRef.current)setSliderPos(globalSavedPos);},[globalSavedPos]);
 useEffect(()=>{if(!slidingScaleRef.current)setSliderScale(globalSavedScale);},[globalSavedScale]);
 useEffect(()=>{
  if(editing){
   const b=items.find(item=>item.id===editing);
   if(!b){setEditing(null);setDraft(null);}
   else setDraft(cur=>cur?{...cur,size:globalSize,edge:globalEdge,monitor:globalMonitor,position:globalSavedPos}:cur);
  }
 },[status]);

 const available=status.profiles.filter(p=>p.enabled&&!items.some(b=>b.profileId===p.id));
 const origItem=draft?items.find(b=>b.id===draft.id):null;
 const dirty=!!editing&&!!draft&&!!origItem&&(
  draft.profileId!==origItem.profileId||
  draft.shortName!==origItem.shortName||
  draft.color!==origItem.color||
  draft.visible!==origItem.visible||
  !!draft.autoExecute!==!!origItem.autoExecute
 );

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

 // Live-preview per-bookmark identity changes (color / shortName / visible)
 useEffect(()=>{
  if(!editing||!draft||!dirty){if(!slidingPosRef.current&&!slidingScaleRef.current)clearPreview();return;}
  if(!status.visible||Array.from(draft.shortName.trim()).length>2)return;
  const curSize=bookmarkSizeToken(sliderScale);
  const sanitized:BookmarkConfig={...draft,shortName:Array.from(draft.shortName.trim()).slice(0,2).join(''),size:curSize,edge:globalEdge,monitor:globalMonitor,position:sliderPos};
  const next=items.map(b=>b.id===sanitized.id?sanitized:{...bookmarkConfig(b),size:curSize,edge:globalEdge,monitor:globalMonitor,position:sliderPos});
  queuePreview(next);
 },[draft,editing,dirty,status.visible]);

 function allWithGlobal(patch:Partial<Pick<BookmarkConfig,'size'|'edge'|'monitor'|'position'>>):BookmarkConfig[]{
  const size=patch.size??bookmarkSizeToken(sliderScale);
  const edge=patch.edge??globalEdge;
  const monitor=patch.monitor!==undefined?patch.monitor:globalMonitor;
  const position=patch.position??sliderPos;
  return items.map(b=>({...bookmarkConfig(b),size,edge,monitor,position}));
 }

 async function applyGlobal(patch:Partial<Pick<BookmarkConfig,'size'|'edge'|'monitor'|'position'>>){
  previewActive.current=false;
  previewPending.current=undefined;
  const next=allWithGlobal(patch);
  await onSave(next);
 }

 const scaleInFlight=useRef(false);
 const scalePending=useRef<number|null|undefined>(undefined);
 function flushScalePreview(){
  if(scaleInFlight.current||scalePending.current===undefined)return;
  const val=scalePending.current;
  scalePending.current=undefined;
  scaleInFlight.current=true;
  void invoke('dropzone_scale_preview',{scale:val}).catch(()=>{}).finally(()=>{
   scaleInFlight.current=false;
   flushScalePreview();
  });
 }
 function queueScalePreview(val:number|null){
  scalePending.current=val;
  flushScalePreview();
 }

 function onScaleChange(val:number){
  slidingScaleRef.current=true;
  setSliderScale(val);
  if(status.visible)queueScalePreview(val);
 }

 function commitScale(val:number){
  slidingScaleRef.current=false;
  const token=bookmarkSizeToken(val);
  if(val===globalSavedScale&&token===globalSize){queueScalePreview(null);clearPreview();return;}
  void applyGlobal({size:token}).catch(()=>{queueScalePreview(null);setSliderScale(globalSavedScale);});
 }

 function onPosChange(val:number){
  slidingPosRef.current=true;
  setSliderPos(val);
  if(status.visible)queuePreview(allWithGlobal({position:val}));
 }

 function commitPos(val:number){
  slidingPosRef.current=false;
  if(val===globalSavedPos){clearPreview();return;}
  void applyGlobal({position:val}).catch(()=>setSliderPos(globalSavedPos));
 }

 function edit(b:BookmarkConfig){
  if(dirty){setDraftNotice('请先保存当前入口，或放弃本次修改后再切换。');return;}
  setDraftNotice('');
  if(editing===b.id){setEditing(null);setDraft(null);}
  else{setEditing(b.id);setDraft(bookmarkConfig(b));}
  setRemove(null);
 }

 async function add(){
  const id=['1','2','3','4'].find(id=>!items.some(b=>b.id===id)),p=available.find(p=>p.id===newProfile)||available[0];
  if(!id||!p)return;
  const color=bookmarkColors.find(([c])=>!items.some(b=>b.color===c))?.[0]||'blue';
  await onSave([...allWithGlobal({}),{id,profileId:p.id,shortName:Array.from(p.name).slice(0,2).join(''),monitor:globalMonitor,edge:globalEdge,color,position:globalSavedPos,visible:true,size:globalSize}]);
 }

 async function saveItem(){
  if(!draft)return;
  previewActive.current=false;
  previewPending.current=undefined;
  const sanitized:BookmarkConfig={...draft,shortName:Array.from(draft.shortName.trim()).slice(0,2).join(''),size:globalSize,edge:globalEdge,monitor:globalMonitor,position:globalSavedPos};
  const next=items.map(b=>b.id===sanitized.id?sanitized:{...bookmarkConfig(b),size:globalSize,edge:globalEdge,monitor:globalMonitor,position:globalSavedPos});
  await onSave(next);
  setEditing(null);setDraft(null);setDraftNotice('');
 }

 async function reorder(index:number,delta:number){
  const next=allWithGlobal({});
  [next[index],next[index+delta]]=[next[index+delta],next[index]];
  await onSave(next);
 }

 return <div className="bookmark-manager">
  {/* Tier 1: Global Appearance & Layout (Unified across all bookmarks) */}
  <section className="bookmark-global-card" aria-label="整体外观与停靠位置">
   <div className="bookmark-global-head">
    <strong>整体外观与位置</strong>
    <small>所有书签统一缩放与停靠边，拖动即时预览并自动保存</small>
   </div>
   <div className="bookmark-fields">
    <label>停靠边
     <Select aria-label="书签停靠边" disabled={locked} value={globalEdge} onChange={e=>void applyGlobal({edge:e.target.value as BookmarkConfig['edge']}).catch(()=>{})}>
      <option value="left">屏幕左侧</option>
      <option value="right">屏幕右侧</option>
      <option value="top">屏幕顶部</option>
     </Select>
    </label>
    <label>显示器
     <Select aria-label="书签显示器" disabled={locked} value={globalMonitor||''} onChange={e=>void applyGlobal({monitor:e.target.value||null}).catch(()=>{})}>
      <option value="">主显示器</option>
      {globalMonitor&&!status.monitors?.includes(globalMonitor)&&<option value={globalMonitor}>原显示器未连接 · 暂用主屏</option>}
      {status.monitors?.map(m=><option key={m} value={m}>{m}</option>)}
     </Select>
    </label>
   </div>
   <div className="bookmark-slider-row">
    <span className="bookmark-slider-label">书签大小</span>
    <input className="bookmark-range" aria-label="书签大小缩放" type="range" min={80} max={140} step={1} disabled={locked} value={sliderScale}
     onChange={e=>onScaleChange(Number(e.target.value))}
     onPointerUp={e=>commitScale(Number((e.target as HTMLInputElement).value))}
     onKeyUp={e=>commitScale(Number((e.target as HTMLInputElement).value))}
     onBlur={e=>commitScale(Number(e.target.value))}/>
    <span className="bookmark-slider-val">{sliderScale}%</span>
    <div className="bookmark-size-presets" role="group" aria-label="快捷尺寸">
     {sizePresets.map(([pct,label])=>(
      <button key={pct} type="button" disabled={locked} className={sliderScale===pct?'is-active':''} onClick={()=>{setSliderScale(pct);void applyGlobal({size:bookmarkSizeToken(pct)}).catch(()=>setSliderScale(globalSavedScale));}}>{label}</button>
     ))}
    </div>
   </div>
   <div className="bookmark-slider-row">
    <span className="bookmark-slider-label">停靠起点</span>
    <input className="bookmark-range" aria-label="书签停靠起点" type="range" min={8} max={92} disabled={locked} value={sliderPos}
     onChange={e=>onPosChange(Number(e.target.value))}
     onPointerUp={e=>commitPos(Number((e.target as HTMLInputElement).value))}
     onKeyUp={e=>commitPos(Number((e.target as HTMLInputElement).value))}
     onBlur={e=>commitPos(Number(e.target.value))}/>
    <span className="bookmark-slider-val">{sliderPos}%</span>
   </div>
   <p className="bookmark-sizing-help">大小支持 80%～140% 无极缩放；在桌面直接按住任意书签可自由拖动，松手自动磁吸到最近屏幕边缘（支持跨显示器）。</p>
  </section>

  {/* Tier 2: Per-Bookmark Identity List */}
  <div className="bookmark-manager-heading">
   <span>投递入口 <b>{items.length} / 4</b></span>
   <small>每个方案对应一个入口 · 单独设置简称与颜色</small>
  </div>
  {draftNotice&&<div className="settings-notice" role="status">{draftNotice}</div>}
  <div className="bookmark-config-list">{items.map((b,index)=>{const p=status.profiles.find(p=>p.id===b.profileId),unavailable=!p?'方案已删除':!p.enabled?'方案已停用':'';return <article key={b.id} className={`bookmark-config tone-${b.color}`}>
   <div className="bookmark-config-head"><span className="bookmark-mini"><Bookmark size={13}/>{b.shortName||Array.from(p?.name||'投递').slice(0,2).join('')}</span><div><strong>{p?.name||'方案已删除'}</strong><small>{unavailable||`${status.visible&&b.visible?'正在显示':b.visible?'随总开关显示':'已隐藏'} · ${b.autoExecute?'松手即整理':'抽屉内确认'}`}</small>{b.layoutNote&&<small className="bookmark-layout-note">{b.layoutNote}</small>}</div><button aria-label={`配置书签 ${index+1}`} aria-expanded={editing===b.id} disabled={locked} onClick={()=>edit(b)}>{editing===b.id?<ChevronUp size={14}/>:<ChevronDown size={14}/>}配置</button></div>
   {editing===b.id&&draft&&<div className="bookmark-config-form">
    <div className="bookmark-fields"><label>绑定方案<Select aria-label={`书签 ${index+1} 绑定方案`} disabled={locked} value={draft.profileId||''} onChange={e=>setDraft({...draft,profileId:e.target.value})}>{unavailable&&<option value={draft.profileId||''}>{unavailable}</option>}{status.profiles.filter(p=>p.enabled&&(p.id===b.profileId||!items.some(other=>other.id!==b.id&&other.profileId===p.id))).map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</Select></label><label>两字简称<input aria-label="书签简称" maxLength={8} value={draft.shortName} placeholder="自动取前两字" disabled={locked} onChange={e=>setDraft({...draft,shortName:e.target.value})} onBlur={e=>setDraft(cur=>cur?{...cur,shortName:Array.from(e.target.value.trim()).slice(0,2).join('')}:cur)}/>{Array.from(draft.shortName).length>2&&<small className="monitor-error">简称最多 2 个字</small>}</label></div>
    <fieldset className="bookmark-color-options" disabled={locked}><legend>标签颜色</legend>{bookmarkColors.map(([color,name])=><label key={color} className={`tone-${color} ${draft.color===color?'is-selected':''}`}><input type="radio" name={`bookmark-color-${b.id}`} checked={draft.color===color} onChange={()=>setDraft({...draft,color})}/><i/>{name}</label>)}</fieldset>
    <label className="bookmark-show"><input type="checkbox" disabled={locked} checked={draft.visible} onChange={e=>setDraft({...draft,visible:e.target.checked})}/>显示这个入口</label>
    <div className="bookmark-auto-mode">
     <label className="bookmark-show"><input type="checkbox" disabled={locked} checked={!!draft.autoExecute} onChange={e=>setDraft({...draft,autoExecute:e.target.checked})}/>松手即整理（拖入后直接执行，免点确认）</label>
     <small className="settings-muted">{draft.autoExecute?'安全熔断已启用：仅对已获读写授权、无冲突/无回收暂存且 ≤ 50 项的文件自动执行；规则修改后自动暂停确认，完成后可一键撤销。':'默认模式：拖入后直接在书签抽屉内点击「立即执行」，无需切换主窗口。'}</small>
    </div>
    <div className="bookmark-config-actions"><button aria-label={`上移书签 ${index+1}`} disabled={locked||index===0} onClick={()=>void reorder(index,-1).catch(()=>{})}><ArrowUp size={13}/>上移</button><button aria-label={`下移书签 ${index+1}`} disabled={locked||index===items.length-1} onClick={()=>void reorder(index,1).catch(()=>{})}><ArrowDown size={13}/>下移</button><button className="button-danger-quiet" disabled={locked||items.length===1} onClick={()=>setRemove(b.id)}><Trash2 size={13}/>移除</button><button disabled={locked} onClick={()=>{clearPreview();setEditing(null);setDraft(null);setDraftNotice('');}}>放弃本次修改</button><button className="button-accent bookmark-save" disabled={locked||Array.from(draft.shortName).length>2} onClick={()=>void saveItem().catch(()=>{})}>保存入口</button></div>
    {remove===b.id&&<div className="bookmark-remove-confirm">只移除此书签，方案和文件都会保留。<button disabled={locked} onClick={()=>void onSave(items.filter(item=>item.id!==b.id).map(bookmarkConfig)).then(()=>setRemove(null)).catch(()=>{})}>确认移除书签</button><button disabled={locked} onClick={()=>setRemove(null)}>取消</button></div>}
   </div>}
  </article>;})}</div>
  <div className="bookmark-add"><Select aria-label="新书签方案" disabled={locked||items.length>=4||!available.length} value={available.some(p=>p.id===newProfile)?newProfile:available[0]?.id||''} onChange={e=>setNewProfile(e.target.value)}>{!available.length&&<option value="">没有可用的未绑定方案</option>}{available.map(p=><option key={p.id} value={p.id}>{p.name}</option>)}</Select><button disabled={locked||items.length>=4||!available.length} onClick={()=>void add().catch(()=>{})}><Plus size={13}/>添加书签</button></div>
  {!available.length&&items.length<4&&<small className="settings-muted">全部已启用方案均有书签。如需新入口，请先在规则管理中创建其他方案。</small>}
 </div>;
}

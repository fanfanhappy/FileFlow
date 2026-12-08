import {useEffect,useRef,useState,type ReactNode} from 'react';
import {ArrowDownToLine,Send,PanelTop,RefreshCw,FolderOpen} from 'lucide-react';
import {BookmarkManager} from './BookmarkManager';
import {listen} from '@tauri-apps/api/event';
import type {BookmarkConfig} from './DropzoneSurface';
import {Modal} from './Modal';
import {useDraftGuard} from './useDraftGuard';
import type {Call} from './domain';
import type {DropzoneStatus} from './DropzoneSurface';
type SendToStatus={installed:boolean;needsUpdate:boolean;conflict:boolean;directory:string};
type ModernStatus={supported:boolean;extensionReady:boolean;packageReady:boolean;installed:boolean;needsUpdate:boolean;message:string};
export function EntryPointsPanel({active,call,busy,onWorking,shell,onShellChanged,onDraft,editRequest=0,onEditorOpen,children,onEditRequestHandled,ordinaryDirty=false}:{ordinaryDirty?:boolean;onEditRequestHandled?:()=>void;children?:ReactNode;onEditorOpen?:(open:boolean)=>void;editRequest?:number;onDraft?:(dirty:boolean,discard:()=>void)=>void;active:boolean;call:Call;busy:boolean;onWorking:(v:boolean)=>void;shell?:{installed:boolean;needsUpdate:boolean};onShellChanged?:()=>Promise<void>}){
 const [drop,setDrop]=useState<DropzoneStatus|null>(null),[send,setSend]=useState<SendToStatus|null>(null),[modern,setModern]=useState<ModernStatus|null>(null),[working,setWorking]=useState(false),[error,setError]=useState(''),[notice,setNotice]=useState(''),[confirm,setConfirm]=useState<{type:'sendto'|'modern'|'upgrade';install:boolean}|null>(null),[checked,setChecked]=useState(false);
 const [bookmarksOpen,setBookmarksOpen]=useState(false),[bookmarkDirty,setBookmarkDirty]=useState(false);const discardBookmarks=useRef<()=>void>(()=>{});
 const bookmarkGuard=useDraftGuard(bookmarkDirty,busy||working);
 function closeBookmarks(){bookmarkGuard.request(()=>{discardBookmarks.current();setBookmarkDirty(false);onDraft?.(false,()=>{});setBookmarksOpen(false);});}
 useEffect(()=>{if(editRequest){setBookmarksOpen(true);onEditRequestHandled?.();}},[editRequest]);
 const editorCallback=useRef(onEditorOpen);editorCallback.current=onEditorOpen;
 const draftCallback=useRef(onDraft);draftCallback.current=onDraft;
 const activeRef=useRef(active);activeRef.current=active;
 useEffect(()=>{editorCallback.current?.(bookmarksOpen);},[bookmarksOpen]);
 useEffect(()=>()=>{editorCallback.current?.(false);draftCallback.current?.(false,()=>{});},[]);
 const locked=busy||working;
 async function refresh(){const r=await Promise.allSettled([call<DropzoneStatus>('dropzone_status'),call<SendToStatus>('sendto_status'),call<ModernStatus>('modern_menu_status')]);if(r[0].status==='fulfilled')setDrop(r[0].value);if(r[1].status==='fulfilled')setSend(r[1].value);if(r[2].status==='fulfilled')setModern(r[2].value);const failures=r.filter(r=>r.status==='rejected');if(failures.length)setError(failures.map(r=>r.status==='rejected'?String(r.reason):'').join('；'));else setError('');}
 useEffect(()=>{if(active)void refresh();},[active]);
 useEffect(()=>{let live=true;let stop:(()=>void)|undefined;void listen('fileflow:dropzone-changed',()=>{if(live&&activeRef.current)void refresh();}).then(fn=>{if(live)stop=fn;else fn();}).catch(()=>{});return()=>{live=false;stop?.();};},[]);
 async function action(fn:()=>Promise<void>){setWorking(true);onWorking(true);setError('');setNotice('');try{await fn();}catch(e){setError(String(e));}finally{setWorking(false);onWorking(false);}}
 async function change(){if(!confirm||!checked)return;await action(async()=>{if(confirm.type==='upgrade'){const failures:string[]=[];for(const [name,cmd,args] of [["传统右键菜单","shell_install",{confirmed:true}],["发送到","sendto_change",{install:true,confirmed:true}],["现代菜单","modern_menu_change",{install:true,confirmed:true}]] as const){const needed=name==='传统右键菜单'?shell?.needsUpdate:name==='发送到'?send?.needsUpdate&&!send.conflict:modern?.needsUpdate&&modern.packageReady;if(needed)try{await call(cmd,args);}catch(e){failures.push(`${name}：${String(e)}`);}}await refresh();await onShellChanged?.();if(failures.length)throw Error(failures.join('；'));}else if(confirm.type==='sendto')setSend(await call<SendToStatus>('sendto_change',{install:confirm.install,confirmed:true}));else setModern(await call<ModernStatus>('modern_menu_change',{install:confirm.install,confirmed:true}));setConfirm(null);setNotice(confirm.install?'入口已安装；移动程序目录或升级后请核对入口状态。':'入口已移除，文件和整理方案保留。');});}
 async function saveBookmarks(items:BookmarkConfig[]){let result:DropzoneStatus|null=null;await action(async()=>{result=await call<DropzoneStatus>('dropzone_configure',{bookmarks:items,visible:null,profileId:null});setDrop(result);});if(!result)throw Error('书签未保存');}
 function ask(type:'sendto'|'modern'|'upgrade',install:boolean){setChecked(false);setConfirm({type,install});}
 const upgradeCount=Number(!!shell?.needsUpdate)+Number(!!send?.needsUpdate&&!send.conflict)+Number(!!modern?.needsUpdate&&modern.packageReady);
 return <div className="entry-points-panel">{upgradeCount>0&&<section className="settings-section"><div className="settings-card-title"><h3><RefreshCw size={17}/>升级后的入口检查</h3><span>{upgradeCount?`${upgradeCount} 项需更新`:'无可更新入口'}</span></div><p>传统菜单：{shell?.needsUpdate?'需更新':shell?.installed?'已安装':'未安装'} · 发送到：{send?.needsUpdate?'需更新':send?.installed?'已安装':'未安装'} · 现代菜单：{modern?.packageReady?modern.needsUpdate?'需更新':modern.installed?'已注册':'未安装':'待签名发布'}</p><button disabled={locked||!upgradeCount} onClick={()=>ask('upgrade',true)}>更新已安装入口…</button><small className="settings-muted">仅更新已发现指向旧位置的FileFlow入口，不新增未安装入口。其他程序的同名文件不会覆盖；桌面快捷方式由安装程序维护。</small></section>}
  <section className="settings-section entry-drop compact-entry" id="setting-dropzone" tabIndex={-1}><div className="settings-card-title"><div><h3><ArrowDownToLine size={17}/>侧边投递书签</h3><p className="settings-scope">{drop?.visible?'正在显示':'已收起'} · 拖入文件快速生成预览</p></div><button disabled={locked||!drop} onClick={()=>setBookmarksOpen(true)}>配置投递书签</button></div></section>
  {children}
  <details className="settings-section compact-entry" id="setting-sendto" tabIndex={-1}><summary><Send size={17}/><strong>Windows 发送到</strong><span className={`entry-badge ${send?.installed&&!send.needsUpdate?'is-on':''}`}>{!send?'读取中':send.conflict?'同名入口被占用':send?.needsUpdate?'入口需要更新':send?.installed?'已安装':'未安装'}</span></summary><p className="settings-scope">右键文件 → 发送到 → 使用 FileFlow 整理。</p>
   <div className="settings-inline-actions"><button className="button-accent" disabled={locked||!send||send.conflict} onClick={()=>ask('sendto',true)}>{send?.installed?'更新发送到入口':'安装发送到入口'}</button><button disabled={locked||!send?.installed} onClick={()=>ask('sendto',false)}>移除发送到入口</button><button disabled={locked} onClick={()=>void action(async()=>{await call('sendto_open');})}><FolderOpen size={13}/>打开所在目录</button></div>
  </details>
  <details className="settings-section advanced-entry"><summary>更多入口 <span>Windows 11 现代菜单</span></summary><details className="settings-more compact-entry" id="setting-modernMenu" tabIndex={-1}><summary><PanelTop size={17}/><strong>Windows 11 现代菜单</strong><span className={`entry-badge ${modern?.installed?'is-on':''}`}>{!modern?'读取中':!modern.supported?'当前系统不支持':!modern.extensionReady?'需完整发布包':modern.installed?modern.needsUpdate?'注册位置需更新':'已注册':modern.packageReady?'待安装':'待签名发布'}</span></summary><div className="entry-requirement">{modern?.message||'正在核对现代菜单安装条件…'}</div>
   <div className="settings-inline-actions"><button className="button-accent" disabled={locked||!modern?.supported||!modern.extensionReady||!modern.packageReady} onClick={()=>ask('modern',true)}>安装现代菜单</button><button disabled={locked||!modern?.installed} onClick={()=>ask('modern',false)}>移除现代菜单</button></div>
  </details></details>
  {notice&&<div className="settings-success" role="status">{notice}</div>}{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}
  <Modal open={bookmarksOpen} title="配置投递书签" description="每个方案一个入口，修改后在此保存" layout="workspace" className="bookmark-settings-dialog" busy={working} onClose={closeBookmarks} actions={<button disabled={working} onClick={closeBookmarks}>完成</button>}>
   {ordinaryDirty&&<p className="draft-scope-note">普通偏好另有未保存修改；本面板仅保存书签配置，完成后仍需处理普通偏好。</p>}
   {drop&&bookmarksOpen&&<BookmarkManager status={drop} locked={locked} onSave={saveBookmarks} onDraft={(changed,discard)=>{setBookmarkDirty(changed);discardBookmarks.current=discard;onDraft?.(changed,()=>{discard();setBookmarkDirty(false);setBookmarksOpen(false);});}}/>}
   <div className="settings-inline-actions"><button disabled={locked||!drop} onClick={()=>void action(async()=>{setDrop(await call<DropzoneStatus>('dropzone_configure',{visible:!drop?.visible,profileId:null}));})}>{drop?.visible?'隐藏全部书签':'显示投递书签'}</button><button disabled={locked} onClick={()=>void action(refresh)}><RefreshCw size={13}/>刷新入口状态</button></div>
   <p className="settings-muted">默认一个，最多四个；位置、颜色和方案在此管理，新来源需先确认只读访问。文件执行仍在主窗口确认。</p>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}
  </Modal>{bookmarkGuard.prompt}
  <Modal open={!!confirm} title={`${confirm?.install?'安装或更新':'移除'}${confirm?.type==='upgrade'?'已安装入口':confirm?.type==='sendto'?'发送到入口':'现代菜单'}`} description="仅变更当前用户的Windows入口，文件不执行整理" tone="warning" busy={working} onClose={()=>setConfirm(null)} actions={<><button disabled={working} onClick={()=>setConfirm(null)}>取消</button><button className="primary" disabled={working||!checked} onClick={()=>void change()}>确认变更入口</button></>}><p>{confirm?.type==='upgrade'?`核对后将更新 ${upgradeCount} 项已安装入口，使其指向当前程序。缺少签名的现代菜单不会安装。`:confirm?.type==='sendto'?'将在当前用户的发送到目录管理FileFlow快捷方式。入口指向当前版本，移动程序目录后需要更新。':'将注册或移除当前用户的FileFlow菜单身份包。安装由Windows校验签名；需要完整扩展和身份包。'}</p><label className="workflow-check"><input type="checkbox" disabled={working} checked={checked} onChange={e=>setChecked(e.target.checked)}/>我确认变更当前用户的FileFlow入口。</label>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</Modal>
 </div>;
}

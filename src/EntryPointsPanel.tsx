import {useEffect,useState} from 'react';
import {ArrowDownToLine,Send,PanelTop,RefreshCw,FolderOpen} from 'lucide-react';
import {BookmarkManager} from './BookmarkManager';
import {listen} from '@tauri-apps/api/event';
import type {BookmarkConfig} from './DropzoneSurface';
import {Modal} from './Modal';
import type {Call} from './domain';
import type {DropzoneStatus} from './DropzoneSurface';
type SendToStatus={installed:boolean;needsUpdate:boolean;conflict:boolean;directory:string};
type ModernStatus={supported:boolean;extensionReady:boolean;packageReady:boolean;installed:boolean;needsUpdate:boolean;message:string};
export function EntryPointsPanel({active,call,busy,onWorking}:{active:boolean;call:Call;busy:boolean;onWorking:(v:boolean)=>void}){
 const [drop,setDrop]=useState<DropzoneStatus|null>(null),[send,setSend]=useState<SendToStatus|null>(null),[modern,setModern]=useState<ModernStatus|null>(null),[working,setWorking]=useState(false),[error,setError]=useState(''),[notice,setNotice]=useState(''),[confirm,setConfirm]=useState<{type:'sendto'|'modern';install:boolean}|null>(null),[checked,setChecked]=useState(false);
 const locked=busy||working;
 async function refresh(){const r=await Promise.allSettled([call<DropzoneStatus>('dropzone_status'),call<SendToStatus>('sendto_status'),call<ModernStatus>('modern_menu_status')]);if(r[0].status==='fulfilled')setDrop(r[0].value);if(r[1].status==='fulfilled')setSend(r[1].value);if(r[2].status==='fulfilled')setModern(r[2].value);const failures=r.filter(r=>r.status==='rejected');if(failures.length)setError(failures.map(r=>r.status==='rejected'?String(r.reason):'').join('；'));}
 useEffect(()=>{if(active)void refresh();},[active]);
 useEffect(()=>{let live=true;let stop:(()=>void)|undefined;void listen('fileflow:dropzone-changed',()=>{if(live)void refresh();}).then(fn=>{if(live)stop=fn;else fn();}).catch(()=>{});return()=>{live=false;stop?.();};},[]);
 async function action(fn:()=>Promise<void>){setWorking(true);onWorking(true);setError('');setNotice('');try{await fn();}catch(e){setError(String(e));}finally{setWorking(false);onWorking(false);}}
 async function change(){if(!confirm||!checked)return;await action(async()=>{if(confirm.type==='sendto')setSend(await call<SendToStatus>('sendto_change',{install:confirm.install,confirmed:true}));else setModern(await call<ModernStatus>('modern_menu_change',{install:confirm.install,confirmed:true}));setConfirm(null);setNotice(confirm.install?'入口已安装；移动程序目录或升级后请核对入口状态。':'入口已移除，文件和整理方案保留。');});}
 async function saveBookmarks(items:BookmarkConfig[]){let result:DropzoneStatus|null=null;await action(async()=>{result=await call<DropzoneStatus>('dropzone_configure',{bookmarks:items,visible:null,profileId:null});setDrop(result);});if(!result)throw Error('书签未保存');}
 function ask(type:'sendto'|'modern',install:boolean){setChecked(false);setConfirm({type,install});}
 return <div className="entry-points-panel">
  <section className="settings-section entry-card entry-drop" id="setting-dropzone" tabIndex={-1}><div className="settings-card-title"><h3><ArrowDownToLine size={17}/>侧边投递书签</h3><span className={`entry-badge ${drop?.visible?'is-on':''}`}>{!drop?'读取中':drop.visible?'正在显示':'已收起'}</span></div><p className="settings-scope">将文件或文件夹拖到屏幕边缘的分色书签。已授权来源直接生成预览；新来源先确认只读访问。执行仍在主窗口确认。</p>
   {drop&&<BookmarkManager status={drop} locked={locked} onSave={saveBookmarks}/>}
   <div className="settings-inline-actions"><button className="button-accent" disabled={locked||!drop} onClick={()=>void action(async()=>{setDrop(await call<DropzoneStatus>('dropzone_configure',{visible:!drop?.visible,profileId:null}));})}>{drop?.visible?'隐藏全部书签':'显示投递书签'}</button><button disabled={locked} onClick={()=>void action(refresh)}><RefreshCw size={13}/>刷新入口状态</button></div><small className="settings-muted">默认一个，最多四个；悬停展开，右键管理。位置、分色和绑定方案会保存。收起后只占书签本身的窗口范围。</small>
  </section>
  <section className="settings-section entry-card entry-send" id="setting-sendto" tabIndex={-1}><div className="settings-card-title"><h3><Send size={17}/>Windows 发送到</h3><span className={`entry-badge ${send?.installed&&!send.needsUpdate?'is-on':''}`}>{!send?'读取中':send.conflict?'同名入口被占用':send?.needsUpdate?'入口需要更新':send?.installed?'已安装':'未安装'}</span></div><p className="settings-scope">资源管理器中选择文件，右键 → 发送到 → 使用 FileFlow 整理。支持多个文件和中文路径，随后选择方案并生成预览。</p>
   <div className="settings-inline-actions"><button className="button-accent" disabled={locked||!send||send.conflict} onClick={()=>ask('sendto',true)}>{send?.installed?'更新发送到入口':'安装发送到入口'}</button><button disabled={locked||!send?.installed} onClick={()=>ask('sendto',false)}>移除发送到入口</button><button disabled={locked} onClick={()=>void action(async()=>{await call('sendto_open');})}><FolderOpen size={13}/>打开所在目录</button></div><small className="settings-muted">只管理当前用户的FileFlow快捷方式；同名的其他文件不会被覆盖或移除。Windows 11可能需要先展开“显示更多选项”。</small>
  </section>
  <section className="settings-section entry-card entry-modern" id="setting-modernMenu" tabIndex={-1}><div className="settings-card-title"><h3><PanelTop size={17}/>Windows 11 现代菜单</h3><span className={`entry-badge ${modern?.installed?'is-on':''}`}>{!modern?'读取中':!modern.supported?'当前系统不支持':!modern.extensionReady?'需完整发布包':modern.installed?modern.needsUpdate?'注册位置需更新':'已注册':modern.packageReady?'待安装':'待签名发布'}</span></div><p className="settings-scope">提供资源管理器现代一级菜单扩展，选择文件后打开FileFlow预览。与上方现有传统菜单分别安装和管理。</p><div className="entry-requirement">{modern?.message||'正在核对现代菜单安装条件…'}</div>
   <div className="settings-inline-actions"><button className="button-accent" disabled={locked||!modern?.supported||!modern.extensionReady||!modern.packageReady} onClick={()=>ask('modern',true)}>安装现代菜单</button><button disabled={locked||!modern?.installed} onClick={()=>ask('modern',false)}>移除现代菜单</button></div><small className="settings-muted">正式安装需要受信任的签名身份包；普通便携包中的未签名包仅供发布准备。注册后，菜单的实际显示仍需在资源管理器中核对。</small>
  </section>
  {notice&&<div className="settings-success" role="status">{notice}</div>}{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}
  <Modal open={!!confirm} title={`${confirm?.install?'安装或更新':'移除'}${confirm?.type==='sendto'?'发送到入口':'现代菜单'}`} description="仅变更当前用户的Windows入口，文件不执行整理" tone="warning" busy={working} onClose={()=>setConfirm(null)} actions={<><button disabled={working} onClick={()=>setConfirm(null)}>取消</button><button className="primary" disabled={working||!checked} onClick={()=>void change()}>确认变更入口</button></>}><p>{confirm?.type==='sendto'?'将在当前用户的发送到目录管理FileFlow快捷方式。入口指向当前版本，移动程序目录后需要更新。':'将注册或移除当前用户的FileFlow菜单身份包。安装由Windows校验签名；需要完整扩展和身份包。'}</p><label className="workflow-check"><input type="checkbox" disabled={working} checked={checked} onChange={e=>setChecked(e.target.checked)}/>我确认变更当前用户的FileFlow入口。</label>{error&&<div className="workflow-dialog-error" role="alert">{error}</div>}</Modal>
 </div>;
}

import {useEffect,useState,type ReactNode} from 'react';
import {Send,PanelTop,RefreshCw,FolderOpen,Terminal,Copy,Check} from 'lucide-react';
import {Modal} from './Modal';
import {StatusTag} from './Presentation';
import type {Call} from './domain';

type SendToStatus={installed:boolean;needsUpdate:boolean;conflict:boolean;directory:string};
type ModernStatus={supported:boolean;extensionReady:boolean;packageReady:boolean;installed:boolean;needsUpdate:boolean;message:string};

export function EntryPointsPanel({
 active,
 call,
 busy,
 onWorking,
 shell,
 onShellChanged,
 children,
}:{
 children?:ReactNode;
 active:boolean;
 call:Call;
 busy:boolean;
 onWorking:(v:boolean)=>void;
 shell?:{installed:boolean;needsUpdate:boolean};
 onShellChanged?:()=>Promise<void>;
}){
 const [send,setSend]=useState<SendToStatus|null>(null);
 const [modern,setModern]=useState<ModernStatus|null>(null);
 const [working,setWorking]=useState(false);
 const [error,setError]=useState('');
 const [notice,setNotice]=useState('');
 const [copiedCli,setCopiedCli]=useState(false);
 const [confirm,setConfirm]=useState<{type:'sendto'|'modern'|'upgrade';install:boolean}|null>(null);
 const locked=busy||working;

 async function refresh(){
  const r=await Promise.allSettled([
   call<SendToStatus>('sendto_status'),
   call<ModernStatus>('modern_menu_status'),
  ]);
  if(r[0].status==='fulfilled')setSend(r[0].value);
  if(r[1].status==='fulfilled')setModern(r[1].value);
  const failures=r.filter(item=>item.status==='rejected');
  if(failures.length)setError(failures.map(item=>item.status==='rejected'?String(item.reason):'').join('；'));
  else setError('');
 }

 useEffect(()=>{if(active)void refresh();},[active]);

 async function action(fn:()=>Promise<void>){
  setWorking(true);onWorking(true);setError('');setNotice('');
  try{await fn();}
  catch(e){setError(String(e));}
  finally{setWorking(false);onWorking(false);}
 }

 async function change(){
  if(!confirm)return;
  await action(async()=>{
   if(confirm.type==='upgrade'){
    const failures:string[]=[];
    for(const [name,cmd,args] of [
     ['传统右键菜单','shell_install',{confirmed:true}],
     ['发送到','sendto_change',{install:true,confirmed:true}],
     ['现代菜单','modern_menu_change',{install:true,confirmed:true}],
    ] as const){
     const needed=name==='传统右键菜单'?shell?.needsUpdate:name==='发送到'?send?.needsUpdate&&!send.conflict:modern?.needsUpdate&&modern.packageReady;
     if(needed){
      try{await call(cmd,args);}
      catch(e){failures.push(`${name}：${String(e)}`);}
     }
    }
    await refresh();
    await onShellChanged?.();
    if(failures.length)throw Error(failures.join('；'));
   }else if(confirm.type==='sendto'){
    setSend(await call<SendToStatus>('sendto_change',{install:confirm.install,confirmed:true}));
   }else{
    setModern(await call<ModernStatus>('modern_menu_change',{install:confirm.install,confirmed:true}));
   }
   setConfirm(null);
   setNotice(confirm.install?'入口已安装；移动程序目录或升级后请核对入口状态。':'入口已移除，文件和整理方案保留。');
  });
 }

 async function copyCliHelp(){
  try{
   await navigator.clipboard.writeText('FileFlow-CLI.cmd --help');
   setCopiedCli(true);
   setTimeout(()=>setCopiedCli(false),1800);
  }catch{/* ignore clipboard errors */}
 }

 function ask(type:'sendto'|'modern'|'upgrade',install:boolean){setConfirm({type,install});}
 const upgradeCount=Number(!!shell?.needsUpdate)+Number(!!send?.needsUpdate&&!send.conflict)+Number(!!modern?.needsUpdate&&modern.packageReady);
 const showModern=!!modern&&(modern.installed||modern.packageReady);
 const sendTag=send?.conflict?{state:'blocked',label:'同名入口被占用'}:send?.needsUpdate?{state:'expired',label:'需要更新'}:send?.installed?{state:'enabled',label:'已安装'}:{state:'stopped',label:'未安装'};

 return <div className="entry-points-panel">
  {upgradeCount>0&&<section className="settings-section">
   <div className="settings-card-title"><h3><RefreshCw size={17}/>升级后的入口检查</h3><span>{upgradeCount} 项需更新</span></div>
   <p className="settings-scope">传统菜单：{shell?.needsUpdate?'需更新':shell?.installed?'已安装':'未安装'} · 发送到：{send?.needsUpdate?'需更新':send?.installed?'已安装':'未安装'}</p>
   <div className="settings-inline-actions"><button className="button-accent" disabled={locked||!upgradeCount} onClick={()=>ask('upgrade',true)}>更新已安装入口…</button></div>
  </section>}
  {children}
  <section className="settings-section compact-entry" id="setting-sendto" tabIndex={-1}>
   <div className="settings-card-title">
    <div><h3><Send size={17}/>Windows 发送到（SendTo）</h3><p className="settings-scope">右键文件 → 发送到 → 使用 FileFlow 整理（支持多选文件投递，仅生成预览）。</p></div>
    {send&&<StatusTag state={sendTag.state} label={sendTag.label}/>}
   </div>
   <div className="settings-inline-actions">
    <button className="button-accent" disabled={locked||!send||send.conflict} onClick={()=>ask('sendto',true)}>{send?.installed?'更新发送到入口':'安装发送到入口'}</button>
    <button className="button-danger-quiet" disabled={locked||!send?.installed} onClick={()=>ask('sendto',false)}>移除发送到入口</button>
    <button disabled={locked} onClick={()=>void action(async()=>{await call('sendto_open');})}><FolderOpen size={13}/>打开所在目录</button>
   </div>
  </section>
  {showModern&&<section className="settings-section compact-entry" id="setting-modernMenu" tabIndex={-1}>
   <div className="settings-card-title">
    <div><h3><PanelTop size={17}/>Windows 11 现代菜单</h3><p className="settings-scope">{modern?.message||'注册当前用户的 Windows 11 一级右键菜单。'}</p></div>
    <StatusTag state={modern?.installed?(modern.needsUpdate?'expired':'enabled'):'stopped'} label={modern?.installed?(modern.needsUpdate?'需更新':'已注册'):!modern?.packageReady?'待签名':'待安装'}/>
   </div>
   <div className="settings-inline-actions">
    <button className="button-accent" title={!modern?.supported?'当前系统不支持':!modern?.packageReady?'签名身份包尚未就绪，暂不能安装':undefined} disabled={locked||!modern?.supported||!modern.extensionReady||!modern.packageReady} onClick={()=>ask('modern',true)}>安装现代菜单</button>
    <button className="button-danger-quiet" disabled={locked||!modern?.installed} onClick={()=>ask('modern',false)}>移除现代菜单</button>
   </div>
  </section>}
  <section className="settings-section compact-entry" id="setting-cli" tabIndex={-1}>
   <div className="settings-card-title">
    <div><h3><Terminal size={17}/>窗口拖放与命令行</h3><p className="settings-scope">无需安装即可直接把文件或文件夹拖入 FileFlow 主窗口；也支持通过命令行生成只读预览。</p></div>
    <StatusTag state="enabled" label="开箱可用"/>
   </div>
   <div className="entry-cli-row">
    <code>FileFlow-CLI.cmd --help</code>
    <button type="button" onClick={()=>void copyCliHelp()}>{copiedCli?<Check size={12}/>:<Copy size={12}/>}{copiedCli?'已复制':'复制命令'}</button>
   </div>
  </section>
  {notice&&<div className="settings-success" role="status"><span>{notice}</span><button type="button" className="settings-banner-close" aria-label="关闭提示" onClick={()=>setNotice('')}>×</button></div>}
  {error&&<div className="workflow-dialog-error" role="alert">{error}</div>}
  <Modal open={!!confirm} title={`${confirm?.install?'安装或更新':'移除'}${confirm?.type==='upgrade'?'已安装入口':confirm?.type==='sendto'?'发送到入口':'现代菜单'}`} tone="warning" busy={working} onClose={()=>setConfirm(null)} actions={<><button disabled={working} onClick={()=>setConfirm(null)}>取消</button><button className="primary" disabled={working} onClick={()=>void change()}>确认变更入口</button></>}>
   <p>{confirm?.type==='upgrade'?`将更新 ${upgradeCount} 项已安装入口，指向当前程序。`:confirm?.type==='sendto'?'管理当前用户的「发送到」快捷方式，不影响文件。':'管理当前用户的 FileFlow 现代菜单入口。'}</p>
   {error&&<div className="workflow-dialog-error" role="alert">{error}</div>}
  </Modal>
 </div>;
}

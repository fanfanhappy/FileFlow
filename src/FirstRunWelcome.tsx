import {useState} from 'react';
import {ArrowRight,FolderOpen,ScanLine,ShieldCheck,History} from 'lucide-react';
import {Modal} from './Modal';
import './setup.css';
export function FirstRunWelcome({open,onStart,onLater}:{open:boolean;onStart:()=>void;onLater:()=>Promise<void>}){
 const [busy,setBusy]=useState(false),[error,setError]=useState('');
 async function later(){if(busy)return;setBusy(true);setError('');try{await onLater();}catch(e){setError(String(e));}finally{setBusy(false);}}
 return <Modal open={open} title="FileFlow 已准备就绪" description="欢迎使用，按自己的节奏开始" className="first-run-welcome" busy={busy} onClose={()=>void later()} actions={<><button disabled={busy} onClick={()=>void later()}>稍后再说</button><button className="primary" disabled={busy} onClick={onStart}>开始配置<ArrowRight size={14}/></button></>}>
  <div className="first-run-hero"><span><FolderOpen size={29}/></span><h2>让文件各归其位</h2><p>FileFlow 已启动。可以先用几步配置了解整理流程，<br/>也可以直接进入软件，稍后再设置。</p></div>
  <div className="first-run-features"><div><ScanLine size={18}/><strong>先扫描</strong><small>查看类型与空间</small></div><div><ShieldCheck size={18}/><strong>再确认</strong><small>预览后决定变化</small></div><div><History size={18}/><strong>有记录</strong><small>追溯结果与撤销</small></div></div>
  <p className="first-run-note">现在不会添加目录或执行整理。配置向导可随时从“设置与维护 → 关于与更新”重新打开。</p>{error&&<p className="workflow-dialog-error" role="alert">{error}</p>}
 </Modal>;
}

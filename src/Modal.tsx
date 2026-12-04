import {useEffect,useRef,type ReactNode} from 'react';
import {AlertTriangle,PanelTop,ShieldCheck,X} from 'lucide-react';
export function Modal({open,title,description,layout='content',tone='default',busy=false,onClose,children,actions,className=''}:{open:boolean;title:string;description?:string;layout?:'content'|'workspace';tone?:'default'|'warning'|'danger';busy?:boolean;onClose:()=>void;children:ReactNode;actions?:ReactNode;className?:string}){
 const ref=useRef<HTMLDialogElement>(null);
 useEffect(()=>{const node=ref.current;if(!node)return;if(open&&!node.open)node.showModal();if(!open&&node.open)node.close();},[open]);
 const Icon=tone==='danger'?AlertTriangle:tone==='warning'?ShieldCheck:PanelTop;
 return <dialog ref={ref} className={`workflow-dialog ${className}`} data-dialog-tone={tone} data-layout={layout} aria-label={title} onCancel={e=>{e.preventDefault();if(!busy)onClose();}}><div className="workflow-dialog-title"><div className="dialog-heading"><span className="dialog-heading-icon"><Icon size={19}/></span><div><strong>{title}</strong>{description&&<p>{description}</p>}</div></div><button aria-label="关闭对话框" disabled={busy} onClick={onClose}><X size={17}/></button></div><div className="workflow-dialog-content">{children}</div>{actions&&<div className="workflow-dialog-actions">{actions}</div>}</dialog>;
}

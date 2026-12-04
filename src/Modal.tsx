import {useEffect,useRef,type ReactNode} from 'react';
import {X} from 'lucide-react';
export function Modal({open,title,busy=false,onClose,children,actions,className=''}:{open:boolean;title:string;busy?:boolean;onClose:()=>void;children:ReactNode;actions?:ReactNode;className?:string}){
 const ref=useRef<HTMLDialogElement>(null);
 useEffect(()=>{const node=ref.current;if(!node)return;if(open&&!node.open)node.showModal();if(!open&&node.open)node.close();},[open]);
 return <dialog ref={ref} className={`workflow-dialog ${className}`} aria-label={title} onCancel={e=>{e.preventDefault();if(!busy)onClose();}}><div className="workflow-dialog-title"><span>{title}</span><button aria-label="关闭对话框" disabled={busy} onClick={onClose}><X size={17}/></button></div><div className="workflow-dialog-content">{children}</div>{actions&&<div className="workflow-dialog-actions">{actions}</div>}</dialog>;
}

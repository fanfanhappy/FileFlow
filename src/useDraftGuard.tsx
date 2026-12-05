import {useState} from 'react';
import {Modal} from './Modal';
export function useDraftGuard(dirty:boolean,busy=false){
 const [pending,setPending]=useState<(()=>void)|null>(null);
 function request(action:()=>void){if(busy)return;if(dirty)setPending(()=>action);else action();}
 const prompt=<Modal open={!!pending} title="尚有未保存的修改" description="先处理当前草稿，再离开编辑" tone="warning" onClose={()=>setPending(null)} actions={<><button onClick={()=>setPending(null)}>继续编辑</button><button className="button-danger-quiet" onClick={()=>{const action=pending;setPending(null);action?.();}}>放弃修改并继续</button></>}><p>当前修改尚未保存。选择继续编辑后，可使用原编辑窗口中的保存按钮。</p></Modal>;
 return {request,prompt};
}

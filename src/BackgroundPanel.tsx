import {useEffect,useState} from 'react';
import {Monitor,Pause,Play,Power,ShieldCheck} from 'lucide-react';
import type {Call} from './domain';
export type BackgroundStatus={trayReady:boolean;monitoringPaused:boolean;quitting:boolean;running:number;paused:number;stopped:number;legacy:number;pending:number;error:string};
export function BackgroundPanel({active,call,onExit,busy,onWorking}:{active:boolean;call:Call;onExit:()=>void;busy:boolean;onWorking:(v:boolean)=>void}){
 const [state,setState]=useState<BackgroundStatus|null>(null),[working,setWorking]=useState(false),[error,setError]=useState('');
 useEffect(()=>{if(!active)return;let live=true,polling=false;async function refresh(){if(polling)return;polling=true;try{const value=await call<BackgroundStatus>('desktop_status');if(live)setState(value);}catch(e){if(live)setError(String(e));}finally{polling=false;}}void refresh();const timer=setInterval(()=>void refresh(),3000);return()=>{live=false;clearInterval(timer);};},[active]);
 async function toggle(){if(!state)return;setWorking(true);onWorking(true);setError('');try{await call('desktop_action',{action:state.monitoringPaused?'resume':'pause'});setState(await call('desktop_status'));}catch(e){setError(String(e));}finally{setWorking(false);onWorking(false);}}
 return <section className="settings-section background-card" id="setting-monitorInfo" tabIndex={-1}><div className="settings-card-title"><h3><Monitor size={17}/>后台监控与托盘</h3><span className={`background-state ${state?.monitoringPaused?'is-paused':''}`}>{state?.quitting?'正在安全退出':state?state.monitoringPaused?'全部监控已暂停':'后台调度已开启':'正在读取状态'}</span></div>
 <p className="settings-scope">转入托盘后，已启用的监控继续运行。实际整理仍须具有已确认的目录权限和监控授权；默认仅生成预览。</p>
 {state&&<><div className="background-metrics">{[['运行配置',state.running],['单独暂停',state.paused],['已关闭',state.stopped],['待确认',state.pending]].map(([label,value])=><div key={label}><span>{label}</span><strong>{value}</strong></div>)}</div><p className="background-detail"><ShieldCheck size={14}/>{state.trayReady?'托盘已就绪：单击图标显示窗口，右键打开菜单。':'托盘不可用时不会隐藏窗口，请先处理下方提示。'}{state.legacy>0&&`另有 ${state.legacy} 个旧版方案监听，同样受全局暂停控制。`}</p></>}
 <div className="settings-inline-actions"><button className="button-accent" disabled={busy||working||!state||state.quitting} onClick={()=>void toggle()}>{state?.monitoringPaused?<Play size={13}/>:<Pause size={13}/>} {state?.monitoringPaused?'恢复全部监控':'暂停全部监控'}</button><button className="button-danger-quiet" disabled={busy||working||state?.quitting} onClick={onExit}><Power size={13}/>退出 FileFlow…</button></div>
 <small className="settings-muted">暂停立即保存，独立于全局设置草稿；当前轮次完成后停止新调度，重启仍保持暂停。恢复不会启用已暂停/关闭的目录或重新授予权限。Windows注销、关机或明确退出后监控停止；本版尚无开机自启、系统服务及Windows通知。</small>
 {(error||state?.error)&&<div className="workflow-dialog-error" role="alert">{error||state?.error}</div>}
 </section>;
}

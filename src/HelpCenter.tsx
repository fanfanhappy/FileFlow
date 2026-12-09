import {useState} from 'react';
import {BookOpen,Compass,HelpCircle,History,RotateCcw,ShieldCheck,FolderArchive,ArrowRight,Copy,Download,ExternalLink,Check,MessageSquareWarning} from 'lucide-react';
import type {Call} from './domain';

const faqs:[string,string][]=[
 ['为什么预览里显示“被阻止”或“执行”按钮无法点击？','FileFlow 默认以安全只读模式添加目录，防止误改文件。预览中出现“被阻止”时，点击顶部「授予写入权限以解锁」并确认，即可刷新预览并勾选执行。'],
 ['点击「生成预览」会直接移动或改名文件吗？','不会。预览只做本地只读计算，展示每个文件的去向、命中规则与冲突原因；只有你主动勾选条目并完成弹窗二次确认后才会真正执行。'],
 ['为什么有时提示“预览已过期”？','为避免目录内文件在等待期间发生变化导致误操作，预览默认 15 分钟有效（可在「扫描与整理」中调为 5–60 分钟）。过期后重新点击「生成预览」即可。'],
 ['整理错了怎么撤回？撤回后原文件还在吗？','打开左侧「历史记录」，点开对应批次即可使用「撤销本次操作」。FileFlow 通过 SHA-256 校验和事务日志把文件安全还原回原路径。'],
 ['微信/QQ 文件或浏览器下载的文件可以直接整理吗？','可以。已原生支持浏览器下载文件（含 Windows 安全来源标记），并内置「微信/QQ 按月归档」「发票/合同」「下载目录」等模板，可在规则管理中一键启用。'],
];

export function HelpCenter({
 locked,
 call,
 onReplayGuide,
 onSetup,
 onOpenHistory,
 onOpenMaintenance,
}:{
 locked:boolean;
 call:Call;
 onReplayGuide:()=>void;
 onSetup?:()=>void;
 onOpenHistory:()=>void;
 onOpenMaintenance:()=>void;
}){
 const [feedbackBusy,setFeedbackBusy]=useState(false);
 const [feedbackNotice,setFeedbackNotice]=useState('');
 const [feedbackError,setFeedbackError]=useState('');
 const [copied,setCopied]=useState(false);

 async function copySummary(){
  setFeedbackBusy(true);setFeedbackError('');setFeedbackNotice('');
  try{
   const text=await call<string>('support_summary');
   await navigator.clipboard.writeText(text);
   setCopied(true);
   setFeedbackNotice('已复制脱敏环境摘要（不含用户名与文件路径），可直接粘贴到 GitHub Issue 或私信反馈。');
   setTimeout(()=>setCopied(false),2600);
  }catch(e){
   setFeedbackError(String(e));
  }finally{
   setFeedbackBusy(false);
  }
 }

 async function exportDiagnostics(){
  setFeedbackBusy(true);setFeedbackError('');setFeedbackNotice('');
  try{
   const saved=await call<boolean>('maintenance_export',{diagnostic:true});
   if(saved)setFeedbackNotice('已导出脱敏诊断报告（仅含版本、计数与状态，不含任何文件名或路径）。');
  }catch(e){
   setFeedbackError(String(e));
  }finally{
   setFeedbackBusy(false);
  }
 }

 async function openGithubFeedback(){
  setFeedbackBusy(true);setFeedbackError('');
  try{
   await call('support_open_feedback');
  }catch(e){
   setFeedbackError(String(e));
  }finally{
   setFeedbackBusy(false);
  }
 }

 return <div className="help-center" id="setting-help" tabIndex={-1}>
  <section className="settings-section help-hero-card">
   <div className="settings-card-title"><h3><BookOpen size={17}/>3 分钟快速上手</h3></div>
   <p className="settings-scope">FileFlow 坚持「本地处理 · 明确授权 · 预览确认 · 随时可撤」，掌握以下 5 步即可放心使用：</p>
   <div className="help-flow-strip">
    <span><b>1</b> 扫描目录<i>只读分析</i></span>
    <ArrowRight size={14}/>
    <span><b>2</b> 配置规则<i>可套用模板</i></span>
    <ArrowRight size={14}/>
    <span><b>3</b> 生成预览<i>不改动文件</i></span>
    <ArrowRight size={14}/>
    <span><b>4</b> 确认执行<i>二次勾选</i></span>
    <ArrowRight size={14}/>
    <span><b>5</b> 历史撤销<i>随时可恢复</i></span>
   </div>
   <div className="help-actions">
    <button type="button" className="button-accent" disabled={locked} onClick={onReplayGuide}><Compass size={14}/>开始 8 步界面分步指引</button>
    {onSetup&&<button type="button" disabled={locked} onClick={onSetup}><RotateCcw size={14}/>重新打开首次配置向导</button>}
   </div>
  </section>

  <section className="settings-section">
   <div className="settings-card-title"><h3><ShieldCheck size={17}/>安全机制与恢复指南</h3></div>
   <p className="settings-scope">所有高风险变动均有留痕与暂存保护，不会静默覆盖或永久删除文件。</p>
   <div className="help-recovery-grid">
    <article><strong><History size={14}/>历史一键撤销</strong><p>移动、重命名、复制和回收暂存均记录完整事务，可在历史页直接回退。</p></article>
    <article><strong><FolderArchive size={14}/>.FileFlow_回收暂存</strong><p>「回收暂存」动作会把文件移入目录内隐藏暂存区，而非直接删除。</p></article>
    <article><strong><FolderArchive size={14}/>.FileFlow_覆盖备份</strong><p>选择「备份替换」冲突策略时，原目标文件会先自动备份再写入新文件。</p></article>
    <article><strong><FolderArchive size={14}/>.FileFlow_重复隔离</strong><p>重复文件检测仅将你选中的副本移入安全隔离区，始终保留每组原件。</p></article>
   </div>
   <div className="help-actions">
    <button type="button" disabled={locked} onClick={onOpenHistory}><History size={14}/>前往历史记录查看 / 撤销</button>
    <button type="button" disabled={locked} onClick={onOpenMaintenance}><FolderArchive size={14}/>前往备份与维护检查暂存空间</button>
   </div>
  </section>

  <section className="settings-section">
   <div className="settings-card-title"><h3><MessageSquareWarning size={17}/>问题反馈与脱敏诊断</h3></div>
   <p className="settings-scope">FileFlow 纯本地运行、绝不静默上传数据。遇到闪退或异常时，可一键复制脱敏摘要或导出诊断包主动反馈给我们：</p>
   <div className="help-actions">
    <button type="button" className="button-accent" disabled={locked||feedbackBusy} onClick={()=>void copySummary()}>{copied?<Check size={14}/>:<Copy size={14}/>}{copied?'已复制环境摘要':'一键复制环境摘要'}</button>
    <button type="button" disabled={locked||feedbackBusy} onClick={()=>void exportDiagnostics()}><Download size={14}/>导出脱敏诊断报告</button>
    <button type="button" disabled={locked||feedbackBusy} onClick={()=>void openGithubFeedback()}><ExternalLink size={14}/>前往 GitHub 提交反馈</button>
   </div>
   {feedbackNotice&&<div className="settings-notice" role="status">{feedbackNotice}</div>}
   {feedbackError&&<div className="error" role="alert">{feedbackError}</div>}
  </section>

  <section className="settings-section">
   <div className="settings-card-title"><h3><HelpCircle size={17}/>常见问题（FAQ）</h3></div>
   <div className="help-faq-list">
    {faqs.map(([q,a])=><details key={q} className="help-faq-item"><summary>{q}</summary><p>{a}</p></details>)}
   </div>
  </section>
 </div>;
}

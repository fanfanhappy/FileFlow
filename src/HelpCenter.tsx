import {useState} from 'react';
import {
 BookOpen,Compass,HelpCircle,History,RotateCcw,ShieldCheck,FolderArchive,ArrowRight,Copy,Download,ExternalLink,Check,MessageSquareWarning,
 Sparkles,Bookmark,RefreshCw,Files,Lightbulb,Code2,Layers,Lock,SlidersHorizontal,ShieldAlert,
} from 'lucide-react';
import type {Call} from './domain';

type FaqGroup='all'|'start'|'auto'|'safety';
type FaqItem={group:Exclude<FaqGroup,'all'>;q:string;a:string};

const faqGroups:{id:FaqGroup;label:string}[]=[
 {id:'all',label:'全部'},
 {id:'start',label:'上手与规则'},
 {id:'auto',label:'书签与监控'},
 {id:'safety',label:'安全与撤销'},
];

const faqs:FaqItem[]=[
 {
  group:'start',
  q:'规则建好了，为什么预览里显示“未命中”？',
  a:'通常有 4 个原因：① 顶部选中的「方案」不是你刚编辑的那个方案；② 规则卡片右上角开关未开启；③ 多条件设成了“满足全部（且）”导致条件互相冲突（例如同时要求后缀为 pdf 和 jpg）；④ 排在上面的另一条规则已经先把文件匹配走了。建议在规则编辑器底部直接点「试算所选目录」快速定位。',
 },
 {
  group:'start',
  q:'为什么预览里显示“被阻止”或“执行”按钮无法点击？',
  a:'FileFlow 默认以安全只读模式添加目录，防止误改文件。预览中出现“被阻止”时，点击顶部「授予写入权限」并确认，即可刷新预览并勾选执行。',
 },
 {
  group:'start',
  q:'点击「生成预览」会直接移动或改名文件吗？',
  a:'不会。预览只做本地只读计算，展示每个文件的去向、命中规则与冲突原因；只有你点击执行并在确认窗核对放行后才会真正改动文件。',
 },
 {
  group:'start',
  q:'微信 / QQ 文件或浏览器下载的文件可以直接整理吗？',
  a:'可以。已原生支持浏览器下载文件（含 Windows 安全来源标记），并内置「微信/QQ 按月归档」「发票/合同」「下载目录」等模板，可在规则管理中一键启用。',
 },
 {
  group:'auto',
  q:'侧边书签怎么调整位置、大小，或设为拖入后直接自动整理？',
  a:'直接按住书签标签即可在桌面上自由拖动换边或跨屏磁吸；在「设置与授权 → 桌面与右键入口」中也可统一调整书签尺寸（紧凑/标准/宽松或 80%～140% 无极缩放）和停靠边。默认拖入文件后在抽屉里点一下「立即执行」即可整理；熟悉规则后可在书签配置中开启「松手即整理」。',
 },
 {
  group:'auto',
  q:'文件夹监控已经开启，为什么新放进去的文件没有立刻移动？',
  a:'这是「文件稳定等待时间」在保护你。浏览器下载或微信接收大文件时文件仍在写入，FileFlow 会等文件大小和修改时间连续稳定满设定秒数（默认 15–30 秒）后才处理，避免把没下完的文件移坏。此外下载临时后缀（如 .crdownload / .part）也会自动跳过。',
 },
 {
  group:'auto',
  q:'怎么让 FileFlow 开机自启并安静待在右下角托盘？',
  a:'打开「设置与授权 → 常规与默认」，开启「开机自动启动（静默到托盘）」，并将「关闭主窗口」设为「转入托盘，继续监控」即可。平时后台低占用运行，需要时点右下角托盘图标呼出。',
 },
 {
  group:'safety',
  q:'整理错了怎么撤回？撤回后原文件还在吗？',
  a:'打开左侧「历史与恢复」，点开对应批次即可使用「撤销本批次」（通过侧边书签刚执行完的批次也可以在绿色完成卡上直接点「撤销」）。FileFlow 会基于 SHA-256 校验和事务日志把文件安全还原回原路径。',
 },
 {
  group:'safety',
  q:'为什么有时提示“预览已过期”？',
  a:'为避免目录内文件在等待期间发生变化导致误操作，预览默认 15 分钟有效（可在「常规与默认 → 更多默认参数」中调为 5–60 分钟）。过期后重新点击「生成预览」即可。',
 },
 {
  group:'safety',
  q:'「回收暂存」「覆盖备份」「重复隔离」的文件存在哪里，怎么清理？',
  a:'它们都保存在对应授权根目录的隐藏保护文件夹中（如 .FileFlow_回收暂存），不会直接永久删除。你可以在「设置与授权 → 备份与数据空间」里一眼看到各目录的占用大小，一键打开检查或安全释放空间。',
 },
];

const variableRows:[string,string,string][]=[
 ['{year} / {month} / {day}','文件修改时间的年 / 月 / 日','归档/{year}/{month} → 归档/2026/12'],
 ['{ext} / {extension}','文件扩展名（不含点号）','按格式/{ext} → 按格式/pdf'],
 ['{stem} / {filename}','不含扩展名的原文件名','{year}{month}_{stem}.{ext} → 202612_报价.pdf'],
 ['{name}','含扩展名的完整文件名','已核对_{name} → 已核对_报价.pdf'],
 ['{counter} / {seq:3}','自动补零序号（默认 3 位）','{counter}_{name} → 001_合同.pdf'],
 ['{parent}','文件当前所在文件夹名','{parent}/{name} → 财务部/发票.pdf'],
 ['{filename|replace:旧:新}','文本替换 / 大小写（upper / lower）','把文件名中的空格或固定前缀批量替换'],
];

export function HelpCenter({
 locked,
 call,
 onReplayGuide,
 onSetup,
 onOpenHistory,
 onOpenMaintenance,
 onOpenIntegration,
 onOpenPage,
}:{
 locked:boolean;
 call:Call;
 onReplayGuide:()=>void;
 onSetup?:()=>void;
 onOpenHistory:()=>void;
 onOpenMaintenance:()=>void;
 onOpenIntegration?:()=>void;
 onOpenPage?:(page:string)=>void;
}){
 const [faqGroup,setFaqGroup]=useState<FaqGroup>('all');
 const [feedbackBusy,setFeedbackBusy]=useState(false);
 const [feedbackNotice,setFeedbackNotice]=useState('');
 const [feedbackError,setFeedbackError]=useState('');
 const [copied,setCopied]=useState(false);

 const visibleFaqs=faqGroup==='all'?faqs:faqs.filter(item=>item.group===faqGroup);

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
   <p className="settings-scope">FileFlow 坚持「本地处理 · 明确授权 · 预览可核 · 随时可撤」，先跑通下面 5 步就能放心用起来：</p>
   <div className="help-flow-strip">
    <span><b>1</b> 扫描目录<i>只读分析</i></span>
    <ArrowRight size={14}/>
    <span><b>2</b> 配置规则<i>可套用模板</i></span>
    <ArrowRight size={14}/>
    <span><b>3</b> 生成预览<i>不改动文件</i></span>
    <ArrowRight size={14}/>
    <span><b>4</b> 确认执行<i>核对后落盘</i></span>
    <ArrowRight size={14}/>
    <span><b>5</b> 历史撤销<i>随时可恢复</i></span>
   </div>
   <div className="help-actions">
    <button type="button" className="button-accent" disabled={locked} onClick={onReplayGuide}><Compass size={14}/>开始 8 步界面分步指引</button>
    {onSetup&&<button type="button" disabled={locked} onClick={onSetup}><RotateCcw size={14}/>重新打开首次配置向导</button>}
   </div>
  </section>

  <section className="settings-section">
   <div className="settings-card-title"><h3><Sparkles size={17}/>你想做什么？按场景直接开始</h3></div>
   <p className="settings-scope">刚下载不确定先点哪个模块？直接挑一个最贴近你需求的使用方式：</p>
   <div className="help-scenario-grid">
    <article className="help-scenario-card">
     <div className="help-scenario-head"><span className="help-scenario-icon tone-blue"><SlidersHorizontal size={16}/></span><div><strong>一次性整理杂乱文件夹</strong><small>适合桌面、下载目录大扫除</small></div></div>
     <ol>
      <li>在左侧选择或添加要整理的文件夹</li>
      <li>到「规则流」套用内置模板（下载 / 发票 / 微信等）</li>
      <li>到「预览」生成预览，核对无误后执行</li>
     </ol>
     {onOpenPage&&<button type="button" className="help-scenario-link" disabled={locked} onClick={()=>onOpenPage('rules')}>去规则流套模板<ArrowRight size={13}/></button>}
    </article>
    <article className="help-scenario-card">
     <div className="help-scenario-head"><span className="help-scenario-icon tone-violet"><Bookmark size={16}/></span><div><strong>屏幕边缘「一拖即归档」</strong><small>适合日常随手归档单个或少量文件</small></div></div>
     <ol>
      <li>在「桌面与右键入口」开启侧边投递书签并绑定方案</li>
      <li>把文件拖到屏幕边书签上，点「立即执行」秒整理</li>
      <li>熟悉后可在书签设置里开启「松手即整理」</li>
     </ol>
     {onOpenIntegration&&<button type="button" className="help-scenario-link" disabled={locked} onClick={onOpenIntegration}>去开启侧边书签<ArrowRight size={13}/></button>}
    </article>
    <article className="help-scenario-card">
     <div className="help-scenario-head"><span className="help-scenario-icon tone-green"><RefreshCw size={16}/></span><div><strong>后台全自动监听整理</strong><small>适合浏览器下载、收件目录全天候托管</small></div></div>
     <ol>
      <li>到「文件夹监控」新建监控并绑定目录与规则方案</li>
      <li>先跑几轮「仅预览」，确认命中结果符合预期</li>
      <li>放心后在监控设置中勾选「自动整理」，最小化到托盘</li>
     </ol>
     {onOpenPage&&<button type="button" className="help-scenario-link" disabled={locked} onClick={()=>onOpenPage('monitor')}>去新建文件夹监控<ArrowRight size={13}/></button>}
    </article>
    <article className="help-scenario-card">
     <div className="help-scenario-head"><span className="help-scenario-icon tone-amber"><Files size={16}/></span><div><strong>清理重复大文件</strong><small>按真实内容校验，只清副本不伤原件</small></div></div>
     <ol>
      <li>切到顶部「查重」标签并发起内容校验扫描</li>
      <li>点击「一键选副本」，每组自动保留一份原件</li>
      <li>生成隔离预览并移入隔离区，确认无误后再释放空间</li>
     </ol>
     {onOpenPage&&<button type="button" className="help-scenario-link" disabled={locked} onClick={()=>onOpenPage('duplicates')}>去查重清理<ArrowRight size={13}/></button>}
    </article>
   </div>
  </section>

  <section className="settings-section">
   <div className="settings-card-title"><h3><Lightbulb size={17}/>1 分钟看懂核心概念</h3></div>
   <p className="settings-scope">摸清这 4 个概念，配规则、开监控都不会再迷糊：</p>
   <div className="help-concept-grid">
    <article><strong><Layers size={14}/>方案 vs 规则</strong><p>「方案」是一整套规则包（如“下载整理”）。方案内的规则<strong>从上到下依次匹配</strong>，命中第一条就生效，所以精确规则放上面，兜底规则放下面。</p></article>
    <article><strong><Lock size={14}/>只读 vs 写入权限</strong><p>新添加的目录默认<strong>只读</strong>，只能扫描和预览，绝不会误改文件；真正需要移动或改名时，点一次「授予写入权限」即可解锁。</p></article>
    <article><strong><Compass size={14}/>三种入口怎么选</strong><p>集中清理用「文件整理」；随手拖放用「侧边书签」；下载或工作收件目录长期自动归类用「文件夹监控」。</p></article>
    <article><strong><ShieldAlert size={14}/>自动执行也带安全阀</strong><p>即使开启了自动整理，只要遇到目录只读、目标同名冲突、规则刚变更或单批文件过多，都会自动熔断停下并转为人工确认。</p></article>
   </div>
   <details className="help-cheatsheet">
    <summary><Code2 size={15}/><span>规则与命名变量速查（自写规则进阶）</span><small>点击展开常用占位符与示例</small></summary>
    <div className="help-cheatsheet-body">
     <table className="help-var-table">
      <thead><tr><th>变量写法</th><th>含义</th><th>实际效果示例</th></tr></thead>
      <tbody>
       {variableRows.map(([token,desc,example])=><tr key={token}><td><code>{token}</code></td><td>{desc}</td><td className="help-var-example">{example}</td></tr>)}
      </tbody>
     </table>
     <p className="help-cheatsheet-tip">小技巧：在规则编辑器底部可直接点「试算所选目录」，不改动任何文件就能立刻看到当前目录哪些文件会命中、将移去哪里。</p>
    </div>
   </details>
  </section>

  <section className="settings-section">
   <div className="settings-card-title help-faq-head">
    <h3><HelpCircle size={17}/>常见问题（FAQ）</h3>
    <div className="help-faq-tabs" role="tablist" aria-label="筛选常见问题">
     {faqGroups.map(g=><button key={g.id} type="button" role="tab" aria-selected={faqGroup===g.id} className={faqGroup===g.id?'is-active':''} onClick={()=>setFaqGroup(g.id)}>{g.label}<span>{g.id==='all'?faqs.length:faqs.filter(f=>f.group===g.id).length}</span></button>)}
    </div>
   </div>
   <div className="help-faq-list">
    {visibleFaqs.map(item=><details key={item.q} className="help-faq-item"><summary>{item.q}</summary><p>{item.a}</p></details>)}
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
    <button type="button" disabled={locked} onClick={onOpenMaintenance}><FolderArchive size={14}/>前往备份与数据空间检查暂存</button>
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
 </div>;
}

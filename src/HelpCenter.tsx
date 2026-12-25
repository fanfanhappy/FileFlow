import {useEffect,useState,type ReactNode} from 'react';
import {
 BookOpen,Compass,HelpCircle,History,RotateCcw,ShieldCheck,FolderArchive,ArrowRight,Copy,Download,ExternalLink,Check,MessageSquareWarning,
 Sparkles,RefreshCw,Files,Code2,Lock,SlidersHorizontal,Search,Keyboard,Play,Trash2,Info,
} from 'lucide-react';
import {Modal} from './Modal';
import type {Call} from './domain';

export type HelpTab='start'|'faq'|'cheatsheet'|'about';
type FaqGroup='all'|'start'|'auto'|'safety';
type FaqItem={group:Exclude<FaqGroup,'all'>;q:string;a:string};

const faqGroups:{id:FaqGroup;label:string}[]=[
 {id:'all',label:'全部'},
 {id:'start',label:'上手与规则'},
 {id:'auto',label:'监控与入口'},
 {id:'safety',label:'安全与空间'},
];

const faqs:FaqItem[]=[
 {
  group:'start',
  q:'规则建好了，为什么预览里显示“未命中”？',
  a:'常见 4 个原因：① 左侧选中的文件夹与你刚编辑规则的目录不一致（每个文件夹的规则相互独立）；② 规则行左侧开关未开启；③ 条件设为“全部满足 AND”导致冲突（如同时要求后缀为 pdf 和 jpg）；④ 排在上面的规则已先匹配走。建议在规则编辑器里直接选一个「测试样本」实时查看每条条件是否亮绿灯。',
 },
 {
  group:'start',
  q:'为什么预览里提示“当前为默认安全只读模式”或“受限”？',
  a:'新添加的目录默认以只读模式保护，防止误改真实文件。先在「预览」里核对每个文件的去向无误，再点顶部「授予写入权限」并确认，即可解锁并勾选执行。',
 },
 {
  group:'start',
  q:'点击「生成预览」或「扫描」会改动我的文件吗？',
  a:'绝不会。扫描（含大文件排行）、快速预览和生成整理预览均为纯本地只读操作；只有你点击执行并在二次确认窗明确放行后，才会真正移动、复制或改名文件。',
 },
 {
  group:'start',
  q:'微信 / QQ、照片按拍摄年月或浏览器下载怎么快速配规则？',
  a:'在「整理规则」中可直接套用 6 套内置场景模板一键导入到当前目录（不影响其他文件夹），也可点「从其他目录复制规则」一键复用；规则条件支持「EXIF 拍摄日期 / 相机」「浏览器下载来源」「文本正文关键词」以及「嵌套条件组」。',
 },
 {
  group:'auto',
  q:'怎么在资源管理器右键直接调用 FileFlow 整理单个或多个文件？',
  a:'在「设置与授权 → 系统右键与入口」中安装「资源管理器右键菜单」或「Windows 发送到（SendTo）」，以后在任意文件夹选中文件右键即可直接投递生成预览，无需先打开主窗口。也可以直接把文件拖进主窗口。',
 },
 {
  group:'auto',
  q:'文件夹监控已经开启，为什么新放进去的文件没有立刻移动？',
  a:'这是「文件稳定等待时间」在保护未下载完的大文件。FileFlow 会监听目录变化并等文件大小与修改时间连续稳定满设定秒数（默认 15–30 秒）后才处理，同时自动跳过 .crdownload / .part 等临时下载后缀。',
 },
 {
  group:'auto',
  q:'怎么让 FileFlow 开机自启并安静待在右下角托盘？',
  a:'在「设置与授权 → 常规与默认」开启「开机自动启动（静默到托盘）」，并将「关闭主窗口」设为「转入托盘，继续监控」。需要时点击托盘图标即可呼出，也可开启后台监控的 Windows 系统通知。',
 },
 {
  group:'safety',
  q:'整理错了怎么撤回？撤回后原文件完整吗？',
  a:'打开左侧「历史与恢复」，点开对应批次即可「撤销本批次」。FileFlow 会基于完整 SHA-256 校验和事务日志把文件安全还原回原路径。',
 },
 {
  group:'safety',
  q:'重复文件检测会自动删除文件吗？怎么优先保留指定文件夹？',
  a:'不会自动删除。查重采用“大小初筛 + 抽样 + 完整 SHA-256”确认内容一致，支持「指定目录优先保留」等策略一键勾选副本，并将所选副本移入 .FileFlow_重复隔离 隔离区，每组始终保留至少一份原件。',
 },
 {
  group:'safety',
  q:'在哪里检查空文件夹？',
  a:'在「文件」页面点击扫描按钮旁边的「…」更多文件操作，或右键点击左侧的授权文件夹，选择「检查空文件夹」；也可按 Ctrl + K 搜索该命令。打开窗口不会自动扫描或移除目录，移除前请核对范围并手动选择；只读目录与磁盘根目录只允许检查。',
 },
 {
  group:'safety',
  q:'软件占用的内部空间变大了怎么安全清理？',
  a:'打开「设置与授权 → 备份与数据空间」，可以查看主库、WAL 日志、历史升级备份与目录暂存区占用。点击「清理旧缓存」「清理升级备份」或「优化数据库空间」仅回收内部缓存与压缩快照，绝不触碰用户文件与撤销凭据。',
 },
];

const shortcutRows:[string,string][]=[
 ['Ctrl + K','打开快捷命令面板（秒切文件夹、扫描、检查空文件夹或切换深浅主题）'],
 ['Space（空格）','在「文件」列表选中文件后快速预览图片或纯文本内容'],
 ['← / →','快速预览打开时切换上一个 / 下一个文件'],
 ['Esc','关闭当前预览弹窗、对话框或命令面板'],
 ['拖入主窗口','直接把任意文件或文件夹拖入 FileFlow 主窗口生成整理预览'],
];

const variableRows:[string,string,string][]=[
 ['{year} / {month} / {day}','文件修改时间的年 / 月 / 日','归档/{year}/{month} → 归档/2026/12'],
 ['{photo_year} / {photo_month}','优先按照片 EXIF 拍摄年月归档（支持 JPEG/HEIC/TIFF/PNG），无 EXIF 自动按修改年月','照片/{photo_year}/{photo_month} → 照片/2026/08'],
 ['{exif_year} / {exif_month}','严格读取照片 EXIF 拍摄年份 / 月份（无 EXIF 时归入未知年份/未知月份）','照片/{exif_year}/{exif_month} → 照片/2026/08'],
 ['{exif_camera}','照片 EXIF 相机型号','相机/{exif_camera} → 相机/Sony ILCE-7M4'],
 ['{ext} / {extension}','文件扩展名（不含点号）','按格式/{ext} → 按格式/pdf'],
 ['{stem} / {filename}','不含扩展名的原文件名','{year}{month}_{stem}.{ext} → 202612_报价.pdf'],
 ['{name}','含扩展名的完整文件名','已核对_{name} → 已核对_报价.pdf'],
 ['{parent} / {subdir}','当前所在文件夹名 / 相对子目录路径','{parent}/{name} → 财务部/发票.pdf'],
 ['{counter} / {seq:3}','自动补零序号（默认 3 位）','{counter}_{name} → 001_合同.pdf'],
 ['{filename|replace:旧:新}','文本替换 / 大小写转换（upper / lower）','批量替换文件名空格或固定前缀'],
];

export function HelpCenter({
 locked,
 call,
 activeTab,
 onTabChange,
 aboutSection,
 appVersion,
 hasSandbox=false,
 onLaunchSandbox,
 onCleanupSandbox,
 onReplayGuide,
 onSetup,
 onOpenHistory,
 onOpenMaintenance,
 onOpenIntegration,
 onOpenPage,
}:{
 locked:boolean;
 call:Call;
 activeTab?:HelpTab;
 onTabChange?:(tab:HelpTab)=>void;
 aboutSection?:ReactNode;
 appVersion?:string;
 hasSandbox?:boolean;
 onLaunchSandbox?:()=>Promise<void>;
 onCleanupSandbox?:()=>Promise<void>;
 onReplayGuide:()=>void;
 onSetup?:()=>void;
 onOpenHistory:()=>void;
 onOpenMaintenance:()=>void;
 onOpenIntegration?:()=>void;
 onOpenPage?:(page:string)=>void;
}){
 const [innerTab,setInnerTab]=useState<HelpTab>('start');
 const tab=activeTab??innerTab;
 const setTab=(next:HelpTab)=>{setInnerTab(next);onTabChange?.(next);};
 useEffect(()=>{if(activeTab)setInnerTab(activeTab);},[activeTab]);

 const [faqGroup,setFaqGroup]=useState<FaqGroup>('all');
 const [faqQuery,setFaqQuery]=useState('');
 const [feedbackBusy,setFeedbackBusy]=useState(false);
 const [feedbackNotice,setFeedbackNotice]=useState('');
 const [feedbackError,setFeedbackError]=useState('');
 const [copied,setCopied]=useState(false);
 const [copiedToken,setCopiedToken]=useState('');
 const [sandboxBusy,setSandboxBusy]=useState(false);
 const [cleanupOpen,setCleanupOpen]=useState(false);

 const normalizedQuery=faqQuery.trim().toLowerCase();
 const visibleFaqs=faqs.filter(item=>{
  if(faqGroup!=='all'&&item.group!==faqGroup)return false;
  if(!normalizedQuery)return true;
  return item.q.toLowerCase().includes(normalizedQuery)||item.a.toLowerCase().includes(normalizedQuery);
 });

 async function copySummary(){
  setFeedbackBusy(true);setFeedbackError('');setFeedbackNotice('');
  try{
   const text=await call<string>('support_summary');
   await navigator.clipboard.writeText(text);
   setCopied(true);
   setFeedbackNotice('已复制脱敏环境摘要（不含用户名与文件路径），可直接粘贴反馈。');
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

 async function copyToken(token:string){
  const primary=token.split(' / ')[0];
  try{
   await navigator.clipboard.writeText(primary);
   setCopiedToken(token);
   setTimeout(()=>setCopiedToken(cur=>cur===token?'':cur),1800);
  }catch{/* ignore clipboard errors */}
 }

 async function runSandbox(){
  if(!onLaunchSandbox)return;
  setSandboxBusy(true);setFeedbackError('');
  try{await onLaunchSandbox();}
  catch(e){setFeedbackError(String(e));}
  finally{setSandboxBusy(false);}
 }

 async function confirmCleanupSandbox(){
  if(!onCleanupSandbox)return;
  setSandboxBusy(true);setFeedbackError('');
  try{await onCleanupSandbox();setCleanupOpen(false);}
  catch(e){setFeedbackError(String(e));}
  finally{setSandboxBusy(false);}
 }

 const tabItems:[HelpTab,string,ReactNode][]=[
  ['start','快速上手',<BookOpen size={14} key="s"/>],
  ['faq','常见问题',<HelpCircle size={14} key="f"/>],
  ['cheatsheet','快捷键与变量',<Keyboard size={14} key="c"/>],
  ['about','关于与诊断',<Info size={14} key="a"/>],
 ];

 return <div className="help-center" id="setting-help" tabIndex={-1}>
  <div className="help-subtabs" role="tablist" aria-label="帮助与关于分组">
   {tabItems.map(([id,label,icon])=><button key={id} type="button" role="tab" aria-selected={tab===id} className={tab===id?'is-active':''} onClick={()=>setTab(id)}>{icon}<span>{label}</span></button>)}
  </div>

  {tab==='start'&&<>
   <section className="settings-section help-hero-card">
    <div className="settings-card-title">
     <div>
      <h3><Sparkles size={17}/>1 分钟零风险上手</h3>
      <p className="settings-scope">不确定先整理哪个目录？用安全演练目录（8 个示例文件 + 1 组重复副本）亲手跑通一次「预览 → 执行 → 撤销」。</p>
     </div>
    </div>
    <div className="help-flow-strip">
     <span><b>1</b> 选目录扫空间<i>只读 · 空格预览</i></span>
     <ArrowRight size={14}/>
     <span><b>2</b> 套模板试跑规则<i>单文件命中检查</i></span>
     <ArrowRight size={14}/>
     <span><b>3</b> 预览确认执行<i>随时可一键撤销</i></span>
    </div>
    <div className="help-actions">
     {onLaunchSandbox&&<button type="button" className="button-accent" disabled={locked||sandboxBusy} onClick={()=>void runSandbox()}><Play size={14}/>{sandboxBusy?'正在准备演练目录…':hasSandbox?'打开安全演练目录':'创建安全演练目录（推荐）'}</button>}
     {hasSandbox&&onCleanupSandbox&&<button type="button" className="button-danger-quiet" disabled={locked||sandboxBusy} onClick={()=>setCleanupOpen(true)}><Trash2 size={14}/>移除演练目录…</button>}
     <button type="button" disabled={locked} onClick={onReplayGuide}><Compass size={14}/>查看界面操作指引</button>
     {onSetup&&<button type="button" disabled={locked} onClick={onSetup}><RotateCcw size={14}/>重新打开首次配置向导</button>}
    </div>
   </section>

   <section className="settings-section">
    <div className="settings-card-title"><h3><SlidersHorizontal size={17}/>3 个高频场景 · 看效果直接用</h3></div>
    <div className="help-scenario-grid is-three">
     <article className="help-scenario-card">
      <div className="help-scenario-head"><span className="help-scenario-icon tone-blue"><SlidersHorizontal size={15}/></span><div><strong>整理下载与杂乱文档</strong><small>内置模板开箱即用</small></div></div>
      <div className="help-before-after"><span>发票.pdf · 截图.png · 资料.zip</span><ArrowRight size={12}/><b>自动归入 文档 / 图片 / 压缩包</b></div>
      {onOpenPage&&<button type="button" className="help-scenario-link" disabled={locked} onClick={()=>onOpenPage('rules')}>去整理规则套模板<ArrowRight size={13}/></button>}
     </article>
     <article className="help-scenario-card">
      <div className="help-scenario-head"><span className="help-scenario-icon tone-amber"><Files size={15}/></span><div><strong>揪出大文件与重复副本</strong><small>按真实内容 SHA-256 查重</small></div></div>
      <div className="help-before-after"><span>大文件排行 + 指定目录优先保留</span><ArrowRight size={12}/><b>仅隔离副本，原件零风险</b></div>
      {onOpenPage&&<button type="button" className="help-scenario-link" disabled={locked} onClick={()=>onOpenPage('duplicates')}>去查重清理<ArrowRight size={13}/></button>}
     </article>
     <article className="help-scenario-card">
      <div className="help-scenario-head"><span className="help-scenario-icon tone-violet"><RefreshCw size={15}/></span><div><strong>后台自动监控 &amp; 系统右键</strong><small>长期托管目录或随手右键归档</small></div></div>
      <div className="help-before-after"><span>开启文件夹监控 / 安装右键菜单</span><ArrowRight size={12}/><b>稳定后静默整理 + 系统通知</b></div>
      <div className="help-scenario-links">
       {onOpenPage&&<button type="button" className="help-scenario-link" disabled={locked} onClick={()=>onOpenPage('monitor')}>文件夹监控<ArrowRight size={13}/></button>}
       {onOpenIntegration&&<button type="button" className="help-scenario-link" disabled={locked} onClick={onOpenIntegration}>系统右键入口<ArrowRight size={13}/></button>}
      </div>
     </article>
    </div>
   </section>

   <section className="settings-section">
    <div className="settings-card-title"><h3><ShieldCheck size={17}/>为什么可以放心用？3 条安全底线</h3></div>
    <div className="help-safety-strip">
     <article><strong><Lock size={14}/>默认只读授权</strong><p>新添加目录默认只读，不主动点击「授予写入」绝不会修改文件。</p></article>
     <article><strong><FolderArchive size={14}/>暂存与覆盖备份</strong><p>回收、覆盖替换与查重隔离均移入 <code>.FileFlow_*</code> 保护区，不直删。</p></article>
     <article><strong><History size={14}/>事务级一键撤销</strong><p>每次执行均记录完整校验凭据，可在历史页一键还原回原路径。</p></article>
    </div>
    <div className="help-actions">
     <button type="button" disabled={locked} onClick={onOpenHistory}><History size={14}/>前往历史与恢复</button>
     <button type="button" disabled={locked} onClick={onOpenMaintenance}><FolderArchive size={14}/>检查暂存与空间清理</button>
    </div>
   </section>
  </>}

  {tab==='faq'&&<section className="settings-section">
   <div className="settings-card-title help-faq-head">
    <h3><HelpCircle size={17}/>常见问题（FAQ）</h3>
    <div className="help-faq-tabs" role="tablist" aria-label="筛选常见问题">
     {faqGroups.map(g=><button key={g.id} type="button" role="tab" aria-selected={faqGroup===g.id} className={faqGroup===g.id?'is-active':''} onClick={()=>setFaqGroup(g.id)}>{g.label}<span>{g.id==='all'?faqs.length:faqs.filter(f=>f.group===g.id).length}</span></button>)}
    </div>
   </div>
   <label className="help-faq-search">
    <Search size={14}/>
    <input type="search" value={faqQuery} placeholder="搜索问题关键词：只读、未命中、监控、空间、撤销…" onChange={e=>setFaqQuery(e.target.value)}/>
   </label>
   <div className="help-faq-list">
    {visibleFaqs.map((item,idx)=><details key={item.q} className="help-faq-item" open={!!normalizedQuery||idx===0}><summary>{item.q}</summary><p>{item.a}</p></details>)}
    {!visibleFaqs.length&&<div className="settings-empty-note">未找到匹配的问题，可切换「全部」或尝试搜索“只读”“监控”“撤销”。</div>}
   </div>
  </section>}

  {tab==='cheatsheet'&&<>
   <section className="settings-section">
    <div className="settings-card-title"><h3><Keyboard size={17}/>常用快捷键与手势</h3></div>
    <div className="help-shortcut-list">
     {shortcutRows.map(([keys,desc])=><div key={keys} className="help-shortcut-row"><kbd>{keys}</kbd><span>{desc}</span></div>)}
    </div>
   </section>

   <section className="settings-section">
    <div className="settings-card-title">
     <div>
      <h3><Code2 size={17}/>规则命名与路径变量速查</h3>
      <p className="settings-scope">点击任意变量即可复制，直接粘贴到规则的「目标子目录」或「命名模板」中使用。</p>
     </div>
    </div>
    <table className="help-var-table">
     <thead><tr><th>变量写法（点击复制）</th><th>含义</th><th>实际效果示例</th></tr></thead>
     <tbody>
      {variableRows.map(([token,desc,example])=><tr key={token}><td><button type="button" className="help-token-copy" title="点击复制此变量" onClick={()=>void copyToken(token)}><code>{token}</code>{copiedToken===token?<Check size={12}/>:<Copy size={11}/>}</button></td><td>{desc}</td><td className="help-var-example">{example}</td></tr>)}
     </tbody>
    </table>
    <p className="help-cheatsheet-tip">小技巧：打开规则编辑器后，选中一个真实文件作为「测试样本」，每条条件和条件组会实时亮起绿灯或灰灯，无需反复生成大预览。</p>
   </section>
  </>}

  {tab==='about'&&<>
   {aboutSection}
   <section className="settings-section">
    <div className="settings-card-title"><h3><MessageSquareWarning size={17}/>问题反馈与脱敏诊断</h3></div>
    <p className="settings-scope">FileFlow 纯本地运行、绝不静默上传数据。遇到问题时可主动复制脱敏摘要或导出诊断包反馈给我们：</p>
    <div className="help-actions">
     <button type="button" className="button-accent" disabled={locked||feedbackBusy} onClick={()=>void copySummary()}>{copied?<Check size={14}/>:<Copy size={14}/>}{copied?'已复制环境摘要':'一键复制环境摘要'}</button>
     <button type="button" disabled={locked||feedbackBusy} onClick={()=>void exportDiagnostics()}><Download size={14}/>导出脱敏诊断报告</button>
     <button type="button" disabled={locked||feedbackBusy} onClick={()=>void openGithubFeedback()}><ExternalLink size={14}/>前往 GitHub 提交反馈</button>
    </div>
   </section>
  </>}

  {tab!=='about'&&<div className="help-quiet-footer">
   <span>FileFlow {appVersion?`v${appVersion}`:''} · 纯本地处理</span>
   <div className="help-quiet-footer-actions">
    <button type="button" disabled={locked||feedbackBusy} onClick={()=>void exportDiagnostics()}><Download size={12}/>导出脱敏诊断报告</button>
    <button type="button" onClick={()=>setTab('about')}>版本与检查更新<ArrowRight size={12}/></button>
   </div>
  </div>}

  {feedbackNotice&&<div className="settings-notice" role="status"><span>{feedbackNotice}</span><button type="button" className="settings-notice-close" aria-label="关闭提示" onClick={()=>setFeedbackNotice('')}>×</button></div>}
  {feedbackError&&<div className="error" role="alert">{feedbackError}</div>}

  <Modal open={cleanupOpen} title="移除安全演练目录" description="仅移除内容未改变的原始示例文件，不递归删除其他文件" tone="warning" busy={sandboxBusy} onClose={()=>setCleanupOpen(false)} actions={<><button disabled={sandboxBusy} onClick={()=>setCleanupOpen(false)}>取消</button><button className="primary" disabled={sandboxBusy} onClick={()=>void confirmCleanupSandbox()}>确认移除</button></>}>
   <p>仅当 <code>FileFlow_安全演练</code> 中没有陌生文件、修改过的示例或子目录时才移除。若已整理示例，请先撤销并移出自带文件。</p>
  </Modal>
 </div>;
}

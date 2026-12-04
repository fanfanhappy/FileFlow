import {useEffect,useState} from 'react';
import {Modal} from './Modal';
import {StatusTag} from './Presentation';
import {DirectoryCenter} from './DirectoryCenter';
import {Folder,ShieldCheck,PanelTop,Info} from 'lucide-react';
import type {AppInfo,Call,Root} from './domain';
type ShellStatus={installed:boolean;needsUpdate:boolean;command:string|null};
export function SettingsPanel({active,roots,busy,call,onPick,onRootsChange}:{active:boolean;roots:Root[];busy:boolean;call:Call;onPick:()=>void;onRootsChange:(roots:Root[])=>void}){
 const [group,setGroup]=useState('directories');
 const [shell,setShell]=useState<ShellStatus|null>(null),[shellAction,setShellAction]=useState<'install'|'remove'|null>(null),[shellChecked,setShellChecked]=useState(false);
 const [info,setInfo]=useState<AppInfo|null>(null),[error,setError]=useState(''),[saving,setSaving]=useState(false);
 useEffect(()=>{if(active)void call<AppInfo>('app_info').then(setInfo).catch(e=>setError(String(e)));},[active]);
 useEffect(()=>{if(active)void call<ShellStatus>('shell_status').then(setShell).catch(()=>{});},[active]);
 async function changeShell(){if(!shellAction||!shellChecked)return;setSaving(true);setError('');try{setShell(await call<ShellStatus>(shellAction==='install'?'shell_install':'shell_remove',{confirmed:true}));setShellAction(null);}catch(e){setError(String(e));}finally{setSaving(false);}}

 return <section className="workflow-page settings-page" hidden={!active}>
  <div className="panel-head"><b>设置与维护</b><button disabled={busy} onClick={onPick}>＋ 添加目录</button></div>
  {error&&<div className="error" role="alert">{error}</div>}
  <div className="workflow-body settings-controller"><nav className="settings-navigation" aria-label="设置分组">{[['directories','目录与权限'],['safety','扫描与执行'],['integration','集成与高级'],['about','关于与更新']].map(([id,name])=><button key={id} className={group===id?'is-active':''} aria-label={`设置分组：${name}`} aria-current={group===id?'page':undefined} disabled={saving} onClick={()=>setGroup(id)}>{name}</button>)}</nav><div className="settings-group-content">
   <DirectoryCenter active={active&&group==='directories'} roots={roots} busy={busy} call={call} onPick={onPick} onRootsChange={onRootsChange}/>
   <section className="settings-section" hidden={group!=='safety'}><h3><ShieldCheck size={17}/>扫描与执行</h3><dl className="settings-facts"><div><dt>扫描范围</dt><dd>默认跳过隐藏项、系统项、符号链接和重解析点。</dd></div><div><dt>安全上限</dt><dd>100,000项 · 128层</dd></div><div><dt>操作校验</dt><dd>执行时重新锁定并验证目录与文件；默认不覆盖目标，备份替换须先备份原文件。</dd></div><div><dt>完整性</dt><dd>复制和跨卷移动会读取文件，用于完整性校验。</dd></div></dl></section>
   <section className="settings-section" hidden={group!=='integration'}><h3><PanelTop size={17}/>资源管理器右键菜单</h3><p>文件、文件夹或目录空白处右键 → 使用 FileFlow 整理。选择方案后生成预览，不自动执行。仅安装到当前用户，无需管理员权限。</p>
    {shell&&<><div className="settings-shell-state"><StatusTag state={shell.needsUpdate?'expired':shell.installed?'enabled':'stopped'} label={shell.needsUpdate?'菜单需要更新':shell.installed?'右键菜单已安装':'右键菜单未安装'}/></div><div className="record-actions"><button className="button-accent" disabled={busy||saving} onClick={()=>{setShellChecked(false);setShellAction('install');}}>{shell.installed||shell.needsUpdate?'更新右键菜单':'安装右键菜单'}</button><button className="button-danger-quiet" disabled={busy||saving||(!shell.installed&&!shell.needsUpdate)} onClick={()=>{setShellChecked(false);setShellAction('remove');}}>移除右键菜单</button></div></>}
    <details className="settings-more"><summary>Windows 11 与命令行说明</summary><p>Windows 11 通常位于“显示更多选项”。多选菜单受系统限制；批量文件建议拖放或命令行。</p><p>命令行：FileFlow-CLI.cmd --help；可按方案生成只读JSON预览，无执行开关。</p></details>
   </section>
   {info&&<section className="settings-section settings-app-info" hidden={group!=='about'}><h3><Info size={17}/>FileFlow <span className="app-version">{info.version}</span></h3><dl className="settings-facts"><div><dt>构建时间</dt><dd>{new Date(Number(info.buildTimestamp)*1000).toLocaleString('zh-CN',{hour12:false})}</dd></div><div><dt>当前程序</dt><dd><code>{info.executable}</code></dd></div><div><dt>本地数据</dt><dd><code>{info.dataDirectory}</code></dd></div><div><dt>升级方式</dt><dd>{info.upgradeMode}</dd></div></dl></section>}
  </div></div>
 <Modal open={!!shellAction} title={shellAction==='remove'?'移除右键菜单':'安装或更新右键菜单'} description="仅修改当前用户的 FileFlow 菜单入口" tone="warning" busy={saving} onClose={()=>setShellAction(null)} actions={<><button disabled={saving} onClick={()=>setShellAction(null)}>取消</button><button className="primary" disabled={saving||!shellChecked} onClick={()=>void changeShell()}>确认变更</button></>}><p>{shellAction==='remove'?'只移除FileFlow自己的当前用户右键菜单，不修改文件。':'将为当前用户的文件、文件夹和目录空白处添加中文菜单，命令指向当前FileFlow程序。移动程序位置或升级后可在这里更新菜单。'}</p><label className="workflow-check"><input type="checkbox" checked={shellChecked} disabled={saving} onChange={e=>setShellChecked(e.target.checked)}/>我确认变更当前用户的FileFlow右键菜单。</label>{error&&<div className="workflow-dialog-error">{error}</div>}</Modal>

 </section>;
}

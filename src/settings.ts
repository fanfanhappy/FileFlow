export type SettingsValues={startupPage:string;closeBehavior:"tray"|"exit";defaultProfileId:string;includeSpecial:boolean;scanPageSize:number;previewPageSize:number;previewTtlMinutes:number;restoreSnapshot:boolean;defaultConflict:'skip'|'autoRename'|'backupReplace';monitorIntervalSeconds:number;monitorStableSeconds:number;monitorRecursive:boolean;monitorExcluded:string[]};
export type SettingsSnapshot={schemaVersion:number;revision:number;values:SettingsValues;defaults:SettingsValues};
export type SettingsActions={save:()=>Promise<boolean>;discard:()=>void};
export const settingsGroups=[['general','基础与启动'],['behavior','扫描与整理'],['directories','目录与权限'],['integration','投递与系统入口'],['maintenance','备份与维护'],['help','帮助与恢复'],['about','关于']] as const;
export const settingsCatalog=[
 {key:'startupPage',group:'general',title:'启动页面',aliases:'启动 首页 打开软件'},
 {key:'closeBehavior',group:'general',title:'关闭主窗口',aliases:'托盘 后台 常驻 退出 关闭窗口'},
 {key:'defaultProfileId',group:'general',title:'默认方案',aliases:'默认 配置方案 profile'},
 {key:'includeSpecial',group:'behavior',title:'默认包含隐藏和系统项',aliases:'隐藏文件 系统文件 扫描 hidden'},
 {key:'scanPageSize',group:'behavior',title:'扫描列表显示批量',aliases:'分页 条数 显示更多'},
 {key:'previewPageSize',group:'behavior',title:'整理预览每页条数',aliases:'分页 200 500'},
 {key:'previewTtlMinutes',group:'behavior',title:'新预览有效期',aliases:'过期 时效 分钟 15'},
 {key:'restoreSnapshot',group:'behavior',title:'恢复上次扫描快照',aliases:'启动恢复 历史扫描'},
 {key:'defaultConflict',group:'behavior',title:'新规则默认冲突策略',aliases:'重名 覆盖 跳过 自动改名 备份替换'},
 {key:'safety',group:'behavior',title:'执行确认与安全边界',aliases:'确认 ADS 数据流 跨盘 文件上限'},
 {key:'directories',group:'directories',title:'授权目录与权限管理',aliases:'文件夹 目录 读写 只读 磁盘 空间'},
 {key:'monitorIntervalSeconds',group:'behavior',title:'新监控默认扫描间隔',aliases:'间隔 定时 秒'},
 {key:'monitorStableSeconds',group:'behavior',title:'新监控默认稳定时间',aliases:'下载 等待 稳定'},
 {key:'monitorRecursive',group:'behavior',title:'新监控默认扫描子文件夹',aliases:'递归 子目录'},
 {key:'monitorExcluded',group:'behavior',title:'新监控默认排除目录',aliases:'排除 模板 临时目录'},
 {key:'recordRetention',group:'maintenance',title:'记录与缓存维护',aliases:'清理 保留 策略 归档 自动维护 心跳 收缩 回收 空间 快照'},
 {key:'retentionPolicy',group:'maintenance',title:'保留策略与自动维护',aliases:'保留天数 快照份数 每日 策略 自动维护'},
 {key:'maintenanceOverview',group:'maintenance',title:'应用数据概览',aliases:'数据库 历史 快照 大小 空间 schema'},
 {key:'configurationBackups',group:'maintenance',title:'配置备份与恢复',aliases:'备份 恢复 导入 导出 backup'},
 {key:'storageAreas',group:'maintenance',title:'文件备份与暂存空间',aliases:'覆盖备份 回收 暂存 重复隔离 容量'},
 {key:'diagnostics',group:'maintenance',title:'导出脱敏诊断',aliases:'诊断 错误 日志 隐私'},
 {key:'dropzone',group:'integration',title:'侧边投递书签',aliases:'桌面 悬浮 球 拖放 投递 方案 书签 颜色 左侧 右侧 顶部'},
 {key:'sendto',group:'integration',title:'Windows 发送到',aliases:'SendTo 多选 发送到 快捷方式'},
 {key:'modernMenu',group:'integration',title:'Windows 11 现代菜单',aliases:'一级菜单 现代 右键 签名 身份包'},
 {key:'integration',group:'integration',title:'资源管理器右键菜单与命令行',aliases:'右键 shell SendTo CLI 菜单'},
 {key:'help',group:'help',title:'帮助与恢复指南',aliases:'帮助 指南 教程 撤销 恢复 常见 问题 FAQ 快速开始 暂存 备份'},
 {key:'runtimeInfo',group:'about',title:'版本与运行信息',aliases:'构建 程序 exe 数据目录 升级方式'},
 {key:'about',group:'about',title:'版本与软件信息',aliases:'关于 版本 隐私 许可 首次 使用 引导 入门 配置 向导 教程'}
];
export function normalizedSettings(values:SettingsValues):SettingsValues{return {...values,monitorExcluded:values.monitorExcluded.map(s=>s.trim()).filter(Boolean)};}

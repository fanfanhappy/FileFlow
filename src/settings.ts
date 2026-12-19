export type SettingsValues={startupPage:string;closeBehavior:"tray"|"exit";defaultProfileId:string;includeSpecial:boolean;scanPageSize:number;previewPageSize:number;previewTtlMinutes:number;restoreSnapshot:boolean;defaultConflict:'skip'|'autoRename'|'backupReplace';monitorIntervalSeconds:number;monitorStableSeconds:number;monitorRecursive:boolean;monitorExcluded:string[];desktopNotifications?:boolean};
export type SettingsSnapshot={schemaVersion:number;revision:number;values:SettingsValues;defaults:SettingsValues};
export type SettingsActions={save:()=>Promise<boolean>;discard:()=>void};
export const settingsGroups=[['general','常规与默认'],['directories','目录与权限'],['integration','系统右键与入口'],['maintenance','备份与数据空间'],['help','帮助与关于']] as const;
export const settingsCatalog=[
 {key:'themeMode',group:'general',title:'界面外观（浅色 / 深色模式）',aliases:'深色 浅色 暗黑 夜间 主题 外观 dark light theme'},
 {key:'startupPage',group:'general',title:'启动页面',aliases:'启动 首页 打开软件'},
 {key:'closeBehavior',group:'general',title:'关闭主窗口',aliases:'托盘 后台 常驻 退出 关闭窗口'},
 {key:'defaultProfileId',group:'general',title:'默认方案',aliases:'默认 配置方案 profile'},
 {key:'autostart-toggle',group:'general',title:'开机自动启动（静默到托盘）',aliases:'开机 自启 启动项 托盘 后台'},
 {key:'desktopNotifications',group:'general',title:'后台监控系统通知',aliases:'通知 弹窗 提醒 Toast 系统消息 监控 后台'},
 {key:'defaultConflict',group:'general',title:'新规则默认冲突策略',aliases:'重名 覆盖 跳过 自动改名 备份替换'},
 {key:'includeSpecial',group:'general',title:'默认包含隐藏和系统项',aliases:'隐藏文件 系统文件 扫描 hidden'},
 {key:'restoreSnapshot',group:'general',title:'恢复上次扫描快照',aliases:'启动恢复 历史扫描'},
 {key:'monitorIntervalSeconds',group:'general',title:'新监控默认扫描间隔',aliases:'间隔 定时 秒 监控'},
 {key:'monitorStableSeconds',group:'general',title:'新监控默认稳定时间',aliases:'下载 等待 稳定 监控'},
 {key:'monitorRecursive',group:'general',title:'新监控默认扫描子文件夹',aliases:'递归 子目录 监控'},
 {key:'monitorExcluded',group:'general',title:'新监控默认排除目录',aliases:'排除 模板 临时目录 监控'},
 {key:'scanPageSize',group:'general',title:'扫描列表显示批量',aliases:'分页 条数 显示更多'},
 {key:'previewPageSize',group:'general',title:'整理预览每页条数',aliases:'分页 200 500'},
 {key:'previewTtlMinutes',group:'general',title:'新预览有效期',aliases:'过期 时效 分钟 15'},
 {key:'startup-update-toggle',group:'general',title:'启动时检查新版本',aliases:'更新 检查 新版本 离线'},
 {key:'directories',group:'directories',title:'授权目录与权限管理',aliases:'文件夹 目录 读写 只读 磁盘 空间'},
 {key:'integration',group:'integration',title:'资源管理器右键菜单与命令行',aliases:'右键 shell SendTo CLI 菜单'},
 {key:'sendto',group:'integration',title:'Windows 发送到',aliases:'SendTo 多选 发送到 快捷方式'},
 {key:'configurationBackups',group:'maintenance',title:'配置备份与恢复',aliases:'备份 恢复 导入 导出 backup'},
 {key:'storageAreas',group:'maintenance',title:'文件暂存与隔离空间',aliases:'覆盖备份 回收 暂存 重复隔离 容量 硬盘 空间'},
 {key:'recordRetention',group:'maintenance',title:'应用数据库与缓存清理',aliases:'清理 保留 策略 归档 自动维护 收缩 回收 空间 快照 数据库'},
 {key:'retentionPolicy',group:'maintenance',title:'自定义保留规则',aliases:'保留天数 快照份数 每日 策略 自动维护'},
 {key:'help',group:'help',title:'快速上手与常见问题',aliases:'帮助 指南 教程 撤销 恢复 常见 问题 FAQ 快速开始 诊断 反馈'},
 {key:'runtimeInfo',group:'help',title:'版本与运行信息',aliases:'构建 程序 exe 数据目录 升级方式'},
 {key:'about',group:'help',title:'版本信息与检查更新',aliases:'关于 版本 更新 隐私 许可 首次 向导'}
];
export function normalizedSettings(values:SettingsValues):SettingsValues{return {...values,monitorExcluded:values.monitorExcluded.map(s=>s.trim()).filter(Boolean)};}

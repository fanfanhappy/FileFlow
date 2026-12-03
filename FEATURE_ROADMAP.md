# FileFlow 功能扩展路线（对标 DropIt）

> 本文保留扩展前的差距分析。2026-12-03 已实现的五项扩展及实际限制请查看 `RELEASE_NOTES.md`，本文的“现状/未实现”矩阵不代表1.1.0交付状态。

- 日期：2026-12-03
- 对照对象：DropIt v8.5.1（2018-02-10 最后更新，GPL，AutoIt 编写）
- 资料依据：DropIt 官网功能页、官方 Wiki（过滤规则、目标缩写、目录监控）
- 结论口径：**这是功能/产品层面的差距分析，不涉及代码质量**（代码审查见 `CODE_REVIEW.md`）

---

## 0. 两者是不同形态的产品

| | DropIt | FileFlow（现状） |
|---|---|---|
| 触发方式 | 拖拽到悬浮图标 / 监控目录 / SendTo / 命令行 | 选目录 → 点扫描 |
| 核心交互 | **拖进来就处理** | **先看清楚，再决定** |
| 规则模型 | 路径通配符字符串（`*.jpg;*.png/sea*`） | 条件树（all / any / not） |
| 动作 | 21 种 | **0 种**（只有预览） |
| 目标定制 | ~200 个 `%变量%` | 2 个（`{stem}` `{ext}`） |
| 执行安全 | 确认框 + 活动日志，**无撤销** | 预览 + 冲突标记，无执行 |
| 分析能力 | 无（不看目录结构、不统计容量） | 扫描树 / 分类容量 / 筛选 |
| 维护状态 | 2018 年后停更 | 活跃 |

**一句话**：DropIt 是"执行器 + 规则引擎"，FileFlow 是"分析器 + 规则预览器"。FileFlow 的差异化机会恰恰是 DropIt 没有的**预览、撤销、可解释**；但前提是先把"执行器"补上，否则它永远只是个看图工具。

---

## 1. 能力对照矩阵

### 1.1 触发方式（FileFlow 缺 3/4）

| 能力 | DropIt | FileFlow | 差距 |
|---|---|---|---|
| 拖拽文件/文件夹直接处理 | ✅ 悬浮目标图标 | ❌ 只能先选授权目录再扫描 | **大** |
| 监控目录（定时扫描 + 自动处理） | ✅ 间隔、最小体积、按目录绑 profile | ❌ | **大** |
| SendTo 右键发送 | ✅ | ❌ | 中 |
| 命令行 / 无 GUI | ✅ | ❌ | 中 |
| 托盘常驻 | ✅ | ❌ | 中 |
| 选择目录后扫描分析 | ❌ | ✅ | FileFlow 独有 |

### 1.2 过滤条件（FileFlow 缺一半，但组合逻辑更强）

| 能力 | DropIt | FileFlow | 差距 |
|---|---|---|---|
| 扩展名 | ✅ | ✅ | — |
| 文件名包含 | ✅ | ✅ | — |
| 文件名通配符 `*` `?` | ✅ | ❌ | 中 |
| 正则表达式 | ✅（可开关） | ❌ | 中 |
| 按目录/路径过滤 | ✅ | ❌ | 中 |
| 排除规则（`*.jpg/sea*`） | ✅ | ✅（NOT 子树） | — |
| 文件夹本身作为处理对象 | ✅（`**`） | ❌ 只处理文件 | 中 |
| 兜底规则（没被其他规则命中才执行） | ✅（`#` `##`） | ❌ | 中 |
| 大小 | ✅（大于/小于/等于） | ✅（仅大于） | 小 |
| 修改日期 | ✅（早于/晚于/等于） | ❌ | **大** |
| 创建日期 | ✅ | ❌ | **大** |
| 访问日期 | ✅ | ❌ | 中 |
| 属性（归档/隐藏/只读/系统/临时） | ✅ | ❌（字段有，不能过滤） | 中 |
| 文件内容 | ✅（按词/整串/区分大小写） | ❌（明确不读正文） | 大（且有承诺冲突） |
| "文件夹内包含指定文件" | ✅ | ❌ | 小 |
| AND / OR / NOT 嵌套 | 隐式 | ✅ 显式条件树 | **FileFlow 更强** |

### 1.3 动作（FileFlow 缺全部）

| 动作 | DropIt | FileFlow | 建议 |
|---|---|---|---|
| 移动 | ✅ | ❌ | **M1 必做** |
| 复制 | ✅ | ❌ | **M1 必做** |
| 重命名 | ✅ | ❌（只有模板字段） | **M1 必做** |
| 删除（回收站/直接/安全擦除） | ✅ | ❌ | M1 只做"回收站"，另两种永不默认开放 |
| 目标目录自动创建 | ✅ | ❌ | M1 |
| 冲突策略（询问/覆盖/跳过/自动改名） | ✅ | ❌ | **M1 必做** |
| 保留原目录结构 | ✅ `%SubDir%` | ❌ | M1 |
| 压缩 / 解压 | ✅ ZIP/7Z/SFX 等 | ❌ | M2（ZIP 优先） |
| 创建快捷方式 | ✅ | ❌ | M2 |
| 修改属性/时间 | ✅ | ❌ | M2 |
| 打开方式 / 打印 | ✅ | ❌ | 低优先 |
| 分割 / 合并 / 加解密 | ✅ | ❌ | **不建议抄** |
| FTP/SFTP 上传、SMTP 发信 | ✅ | ❌ | **不建议抄** |
| 生成画廊 / 列表 / 播放列表 | ✅ | ❌ | **不建议抄** |
| 复制到剪贴板 | ✅ | ❌ | 不建议 |
| Ignore（明确跳过） | ✅ | 隐式 | 无需 |

### 1.4 目标路径与变量（差距最大的一处）

DropIt 的目标路径支持绝对路径、相对路径、UNC 路径，以及约 200 个 `%变量%`，包括：

- **路径类**：`%FileName%` `%FileExt%` `%ParentDir%` `%ParentDirName%` `%SubDir%` `%DroppedDir%`
- **文件信息**：`%FileSize%` `%FileBytes%` `%Attributes%` `%Owner%` `%FileVersion%` `%Pages%`
- **图片 EXIF**：`%CameraModel%` `%DateTaken%` `%ISO%` `%FNumber%` `%Dimensions%` `%ExposureTime%` 等
- **音乐 ID3**：`%SongArtist%` `%SongAlbum%` `%SongTitle%` `%SongYear%` `%BitRate%` `%Duration%`
- **日期**：创建/修改/访问/拍摄 × 年/月/日/时/分/秒/星期 × 长名/短名
- **系统**：`%Desktop%` `%Documents%` `%AppData%` `%ComputerName%` `%UserName%`
- **受控输入**：`%Counter%`（自动编号）、`%UserInput%`（处理时弹窗输入）、`%ProfileName%`
- **哈希**：`%CRC%` `%MD4%` `%MD5%` `%SHA1%`
- **自定义变量**：用户可定义 `%MyArchive% = D:\Archive\2026`

FileFlow 目前只有 `{stem}` 和 `{ext}`，且目标只能是"授权目录内的相对文件夹"。

**差距不是"少几个变量"，而是"规则能表达的场景数量"**：没有 `%DateModified%` 就做不了"按年月归档照片/发票"；没有 `%SubDir%` 就做不了"移动但保留目录结构"；没有 `%Counter%` 就做不了批量重命名。

### 1.5 配置与可移植性

| 能力 | DropIt | FileFlow |
|---|---|---|
| 多套配置（Profiles） | ✅ 可绑定图标、可加密 | ❌ 全局唯一规则集 |
| 配置导入导出 | ✅ `.ini` | ❌ |
| 优先级调整 | ✅ 专用界面 | ⚠️ 手填数字，且编辑后顺序漂移（代码审查 A5） |
| 多语言 | ✅ 20+ 语言 | ❌ 中文硬编码 |
| 便携版 | ✅ | ❌ |
| 安装包 / 自动更新 / 签名 | ✅ | ❌（`bundle.active=false`） |

### 1.6 FileFlow 已有、DropIt 没有

- 递归扫描 + 目录树 + 分类容量统计 + 比例条
- 路径筛选、展开/折叠、分页
- 扫描快照持久化（SQLite）、异常列表、跳过统计
- 执行前的"计划表"：目标、命中规则、状态（仅预览/已存在/计划内冲突/含重解析点）
- 取消语义明确，取消的扫描禁止生成预览

这些是**安全叙事的证据**，应继续强化而不是为了对标而丢掉。

---

## 2. 先补完的四个半成品（"完善"）

当前导航里有 4 处是空的或假的，它们决定了产品是否可信：

| 位置 | 现状 | 应补成 |
|---|---|---|
| 文件整理页"执行整理（未开放）" | 按钮禁用，无后端命令 | 完整闭环：确认 → 执行 → 结果 → 撤销（M1） |
| 重复文件页 | 占位页，明确写"尚未实现" | 三阶段哈希检测 + 保留策略 + 批量处理（M4） |
| 历史记录页 | 只显示"当前目录最近一次扫描" | 扫描历史 + **操作历史**（批次/结果/可撤销）（M1） |
| 设置页 | 只有授权目录管理 | 规则集（Profile）、目标根、冲突策略、撤销保留期、语言（M2） |

> 建议：M1 完成前，把这 4 个入口统一标注"预览版"，避免用户误以为可用。

---

## 3. 路线图

### M1 闭环：让 FileFlow 真的能整理文件（2–3 周）

没有这一层，后面所有功能都无处落地。

1. **动作模型重构**（先做，后面全依赖它）
   - `Rule` 增加 `action: Action` 枚举，不再是隐含"移动+改名"。
   - `Action = Move { dest } | Copy { dest } | Rename { template } | Delete { mode }`
   - `PlanItem` 增加 `action`、`fingerprint`（size + mtime）。
2. **执行器**
   - 批次（batch）+ 逐项状态（pending / running / ok / failed / skipped）
   - 进度推送、可取消、单项失败不中断
   - 执行前重校验：源仍在、大小/mtime 未变、目标根未被替换为重解析点
3. **冲突策略**：询问 / 覆盖（覆盖前进回收站备份）/ 跳过 / 自动改名 `name (2).ext`
4. **目标目录自动创建** + **保留原目录结构**选项（等价 `%SubDir%`）
5. **操作日志**：SQLite 新表 `operations(batch_id, seq, action, source, target, status, error, undo_json, ts)`
6. **撤销**：按批次反向执行（Move↔Move、Rename↔Rename、Copy→删副本、Delete→回收站还原）
7. **危险动作默认关闭**：Delete 只走回收站；没有撤销实现前不开放"直接删除"

**验收标准**
- 1,000 个文件的移动/改名能在可接受时间内完成，失败项可单独重试
- 执行中被拔盘/权限拒绝时，其余项继续，日志有明确错误
- 撤销一批 100 个操作后，源目录结构与预览前完全一致（可用现有 `verify_test_data.py` 的 SHA-256 基线验证）
- 预览后手动修改一个源文件 → 该项被阻断并说明原因

### M2 规则表达力：让规则覆盖真实场景（2 周）

按"投入产出比"排序，不是按 DropIt 的全量抄：

1. **目标变量系统**（收益最大）
   `{name} {stem} {ext} {parent} {subdir} {date} {time} {year} {month} {counter:3} {rule} {profile} {userInput}`
   支持 `{date:yyyy-MM-dd}` 格式化；自定义变量表（等价 DropIt 自定义缩写）
2. **文件名通配符** `*` `?`（覆盖 80% 的"按模式匹配"场景），正则作为高级开关
3. **日期条件**：修改/创建/访问，支持绝对日期与相对时间（"早于 30 天"）
4. **大小区间**（现在只有 `>`）
5. **属性条件**：只读 / 隐藏 / 系统 / 归档
6. **路径条件**：位于某子目录 / 目录名匹配
7. **规则集（Profiles）**：一套规则一个场景（"下载目录清理""照片归档""发票整理"），可启用/停用、导入导出 JSON
8. **规则排序 UI**：拖拽调整优先级，替代手填数字
9. **规则测试器**：选中一个样本文件，实时显示"命中哪条规则、目标是什么"

**验收标准**
- 不加任何代码，仅用规则就能表达："把下载目录里 30 天前的安装包移到 `归档\安装包\2026-11` 并按 `{date}-{counter}` 重命名"
- 同一批文件切换 Profile 后，预览结果符合预期

### M3 触发方式：从"点扫描"到"自动接管"（1–2 周）

1. **拖拽进窗口** → 立即生成预览（不需要先扫描授权目录）。这是 DropIt 最核心的交互，成本低、感知强。
2. **监控目录**：定时扫描 + **只入队不自动执行**（"待确认队列"）。
   这一点建议**故意和 DropIt 不同**：DropIt 是静默自动处理，FileFlow 做成"自动准备、人工确认"，安全叙事更站得住。
3. **SendTo / 右键菜单**（"用 FileFlow 整理"）
4. **命令行**：`fileflow.exe --profile 下载清理 --paths "C:\Downloads"`（配合计划任务）
5. **托盘常驻** + 最小化到托盘

### M4 差异化：把"看得见"变成护城河（2 周）

1. **重复文件**：大小分组 → 头部+尾部采样哈希 → 全文件哈希；保留策略（最新/最旧/最短路径/指定目录）；预览后批量删除重复项（走回收站）
2. **空间分析**：treemap / 目录热点下钻，点大目录直接"用规则整理"
3. **清理建议**：空目录、大文件、旧文件、重复文件四类建议，一键生成整理方案
4. **撤销中心**：最近 N 批操作的统一入口（DropIt 没有）

---

## 4. 不建议照抄的部分（及理由）

| DropIt 功能 | 不建议理由 |
|---|---|
| FTP/SFTP 上传、SMTP 发信 | 引入网络凭据与失败重试，完全跑出"本地文件整理"定位，安全面扩大数倍 |
| 分割/合并、加密/解密 | 自研格式会制造"只有 FileFlow 能打开"的数据孤岛 |
| 图片画廊、播放列表、文件列表导出 | 属于内容生产，不是整理；维护成本高 |
| 直接删除 / DoD 三遍擦除 | 与"可撤销"承诺冲突；普通用户用回收站即可 |
| 文件内容过滤 | 与现有"不读取文件正文"的承诺冲突。若要做，只在**执行阶段按需读取**并在 UI 明示，扫描阶段保持纯元数据 |
| 32/64 位双版本、AutoIt 生态 | 技术栈不同，无借鉴意义 |

---

## 5. 数据模型建议（M1 前置）

当前 `plan()` 的隐含假设是"每个命中文件都移动到 `target_folder` 并按模板改名"。改成多动作是破坏性变更，越早越好：

```rust
pub enum Action {
    Move { dest: String, keep_structure: bool },
    Copy { dest: String, keep_structure: bool },
    Rename { template: String },
    Delete { mode: DeleteMode },   // 仅 Trash 可默认开放
}

pub struct Rule {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub profile_id: Option<String>,
    pub condition: Condition,
    pub action: Action,
}

pub struct PlanItem {
    pub source: String,
    pub action: Action,
    pub target: String,
    pub rule: String,
    pub status: PlanStatus,
    pub fingerprint: Fingerprint,   // size + mtime，用于执行前校验
}

pub struct Operation {             // 执行日志 + 撤销依据
    pub batch_id: String,
    pub seq: u32,
    pub action: String,
    pub source: String,
    pub target: String,
    pub status: String,
    pub error: Option<String>,
    pub undo: Option<UndoOp>,
    pub finished_at: u64,
}
```

配套条件扩展：

```rust
pub enum Condition {
    All { conditions: Vec<Condition> },
    Any { conditions: Vec<Condition> },
    Not { condition: Box<Condition> },
    Extension { value: String },
    NameGlob { pattern: String },        // M2
    NameRegex { pattern: String },       // M2
    PathGlob { pattern: String },        // M2
    SizeBetween { min: u64, max: Option<u64> },   // M2
    Modified { op: TimeOp, value: String },       // M2
    Attribute { name: String, present: bool },    // M2
}
```

---

## 6. 与 DropIt 的差异化叙事

DropIt 的卖点是"拖进来就没了"，代价是**不可见、不可逆、不可解释**：处理完你只知道日志里发生了什么，文件已经不在原处。

FileFlow 应该讲的故事是：

> **先看清，再动手，事后能反悔。**
> 扫描告诉你空间去哪了；规则告诉你文件会去哪；执行前逐项校验；执行后整批可撤销。

因此产品优先级不是"补齐 21 个动作"，而是：
**执行闭环（M1）→ 规则表达力（M2）→ 触发方式（M3）→ 分析与撤销的差异化（M4）**。
动作数量控制在 6–8 个以内（移动/复制/改名/删除到回收站/压缩/解压/建快捷方式），把资源放在"可解释 + 可撤销"上。

---

## 7. 一页速览

| 优先级 | 做什么 | 为什么 |
|---|---|---|
| **P0** | 执行器 + 冲突策略 + 操作日志 + 撤销 | 没有它，产品只是查看器 |
| **P1** | 目标变量系统（日期/计数/子目录/用户输入） | 决定规则能表达多少真实场景 |
| **P1** | 多 Profile + 导入导出 + 拖拽排序 | 场景切换是刚需 |
| **P2** | 日期/大小区间/属性/通配符条件 | 补齐过滤维度 |
| **P2** | 拖拽进窗口、监控目录（只入队） | 从"手动"到"自动" |
| **P3** | 重复文件、空间分析、清理建议 | 差异化护城河 |
| **不做** | FTP/邮件/加密/分割合并/画廊/安全擦除 | 偏离定位、抬高安全成本 |

## 参考

- DropIt 官网功能与 21 个动作：<https://www.dropitproject.com/>
- 目标路径与 `%变量%` 清单：<https://www.dropitproject.com/dokuwiki/doku.php?id=howto:customize_destinations>
- 规则语法与附加过滤条件：<https://www.dropitproject.com/dokuwiki/doku.php?id=howto:filter_files_and_folders>
- 目录监控：<https://www.dropitproject.com/dokuwiki/doku.php?id=howto:automatically_scan_folders>

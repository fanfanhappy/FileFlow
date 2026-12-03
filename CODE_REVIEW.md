# FileFlow 全模块代码审查报告

- 审查日期：2026-12-03（Asia/Hong_Kong）
- 审查范围：仓库内全部手写模块（Rust 2 个、TSX 2 个、CSS 3 个、测试、工具脚本、构建配置、文档）
- 审查方法：通读源码 + 实跑质量门 + 一次性探针复现可疑逻辑 + 检查真实 SQLite 库与界面截图
- 结论口径：当前产品是**只读预览**，所有"执行整理"都是禁用的，因此下列缺陷今天不会造成文件事故；但 `plan()` 是未来执行器的唯一入口，其中 3 处路径语义错误会在执行器启用时直接放大成数据风险。

---

## 0. 总体结论

| 维度 | 评价 |
|---|---|
| 安全模型 | **强**。授权根只由原生对话框写入、IPC 只收 rootId、每次扫描/预览重新校验、拒绝符号链接与重解析点、`canonicalize` + `starts_with` 双重边界。这部分是全项目最有价值的资产。 |
| 文档诚实度 | **高**。README 的「尚未实现 / 限制」段落比多数商业项目更准确，本次核查与其自述基本一致。 |
| 功能正确性 | **中**。`plan()` 有 3 处可复现的语义错误（路径分隔符、冲突漏检、状态覆盖），1 处条件匹配错误。 |
| 规模化能力 | **弱**。快照 JSON 全量走 IPC、`scans` 表无索引无保留策略、真实数据库 51.9 MB 里只有 36 KB 有效数据。 |
| 工程化基线 | **弱**。git 零提交、无 CI、无 lint/format、源码被手工压成单行（`main.tsx` 最长行 2,013 字符）。回归保护几乎为零。 |
| 可维护性 | **低**。单文件巨型组件、无 lib target、分类表在 Rust/Python/TS 三处重复、CSS 有 7 组死规则。 |

**一句话**：安全骨架和"只读承诺"值得保留，但**在写执行器之前**必须先修计划器语义、补工程基线、把持久化从"整包 JSON"改成"摘要 + 分页"。

---

## 1. 已核实的现状

### 1.1 质量门（本次实跑）

| 检查 | 命令 | 结果 |
|---|---|---|
| 前端构建 | `npm run build` | ✅ 通过，`dist` 268 KB |
| Rust 测试 | `cargo test` | ✅ 9 通过 / 1 手动性能测试默认忽略 |
| Clippy | `clippy --all-targets -- -D warnings` | ✅ 0 警告 |
| rustfmt | `cargo fmt -- --check` | ✅ 通过 |
| Playwright | `npx playwright test` | ✅ 4 通过（3.7 s） |

### 1.2 实测数据（用于下面的量化结论）

- 扫描 20,101 条目：`json_bytes=4,313,731`，序列化 ~95–129 ms，SQLite 写入 ~8–11 ms。
- 线性外推 100,000 条目：单次快照约 **21 MB** JSON。
- 真实库 `%APPDATA%\app.fileflow.desktop\fileflow.db`：**51,929,088 B**，`freelist_count=12,660` 页（≈51.8 MB 空闲），而 5 条扫描 payload 合计仅 **36,085 B**。
- 数据库索引：只有主键自增索引，**`scans.root_id` / `scans.timestamp` 无索引**。
- 源码密度：`src/main.tsx` 60 行 / 12,851 字符，最长行 2,013 字符，18 行超过 200 字符；3 个 CSS 文件各 1 行。
- `git log`：`your current branch 'master' does not have any commits yet` —— 仓库零提交。

---

## 2. P0：必须在写执行器之前修掉

> 这些问题在只读阶段只影响"预览显示是否正确"；一旦执行器复用 `plan()`，即变成静默覆盖 / 误判安全状态。

### A1 计划目标路径分隔符混用

- 位置：`src-tauri/src/core.rs:438` `let target = format!("{}\\{}", r.target_folder, name);`
- 实测：规则 `targetFolder = "资料/研究"` → 预览显示 `资料/研究\a.pdf`，真实落点 `资料\研究\a.pdf`。
- 影响：预览路径与实际不一致；未来执行器若用该字符串做冲突/去重/日志，全部对不上。
- 建议：全程用 `PathBuf` 组合，只在序列化时转展示字符串；或在 `validate_rule` 阶段把 `target_folder` 规范化为单一分隔符。

### A2 同一真实目标的跨分隔符冲突漏检

- 位置：`src-tauri/src/core.rs:464-472`，冲突键是 `p.target.to_lowercase()`（原始字符串）。
- 实测：规则 A `docs/sub` + `same.pdf`、规则 B `docs\sub` + `same.pdf`，两个源文件 → 两条计划都是「仅预览」，但实际都落到 `docs\sub\same.pdf`。
- 影响：预览承诺"冲突可见"，但漏掉了最危险的一类冲突；执行器会一个覆盖一个。
- 建议：在规范化后的路径（`Path::components` 数组）上比较，而不是原始字符串。

### A3 重解析点安全告警被「目标已存在」覆盖

- 位置：`core.rs:442-446` 置「路径含重解析点」后 `break`；`core.rs:453-455` 又无条件改成「目标已存在」。
- 实测：目标祖先为目录联接且目标文件存在 → 最终 status = `目标已存在`。
- 影响：唯一的安全告警被普通提示吃掉；用户看到"目标已存在"更可能确认执行。
- 建议：status 改为 `enum` + 明确优先级：`计划内目标冲突` > `路径含重解析点` > `目标已存在` > `仅预览`；或返回多原因数组。

### A4 扩展名条件的空白不 trim，规则静默失效

- 位置：`core.rs:403-405` 用 `trim_start_matches('.')`，只去点不去空白；而 `validate_condition`（`core.rs:355-359`）用 `trim()` 判空，所以 `" pdf "` 能通过校验。
- 实测：`validate_rule = Ok(())`，`plan` 命中 0 条。
- 影响：用户以为规则生效，实际永远不匹配，且无任何提示。
- 建议：`value.trim().trim_start_matches('.').trim()`，或在校验时把值规范化后写回。

### A5 规则编辑导致顺序漂移，并静默改变同优先级匹配结果

- 位置：`main.rs:186-191` 用 `INSERT OR REPLACE`；`main.rs:172` 用 `ORDER BY rowid`；`core.rs:422-423` 按优先级**稳定排序**。
- 实测 SQLite：`["a","b","c"]` → 编辑 `a` → `["b","c","a"]`。
- 影响：① 卡片保存后跳到末尾（界面抖动）；② 同优先级时"首次匹配"归属由 DB 顺序决定，编辑任意一条都会改变文件被整理到哪个目录。
- 建议：加显式 `position` 列，或 `ORDER BY json_extract(payload,'$.priority') DESC, rowid`；保存改用 `ON CONFLICT(id) DO UPDATE`（保留 rowid）。

---

## 3. P1：应尽快改进

### A6 超过上限直接丢弃整次扫描

- `core.rs:182-184`：`depth > 128 || len >= 100_000` 直接 `Err`。
- 影响：100,001 项时整次扫描失败，不保存任何结果，用户白等。
- 建议：返回 `Scan { truncated: true }` + warning，UI 明确标注"结果被截断"；或增量落库。

### A7 单条坏数据拖垮整个列表

- `main.rs:176`（rules）与 `main.rs:160`（scans）：一条 payload 反序列化失败 → 整个命令失败。
- 影响：一次 schema 演进或手工改库就让规则页/历史页完全不可用。
- 建议：逐条 `filter_map` + 计数跳过 + 日志；加 `PRAGMA user_version` 与迁移函数。

### A8 数据库 51.9 MB 里只有 36 KB 有效数据

- 实测：`freelist_count = 12,660 × 4 KB ≈ 51.8 MB` 空闲页。
- 成因（可复现的机制）：大目录扫描或删除授权（`ON DELETE CASCADE`）后，SQLite 只把页放回 freelist，不归还文件；项目既无 `VACUUM`、无 `auto_vacuum`，也无保留策略。
- 建议：`PRAGMA auto_vacuum=INCREMENTAL`（注意：只对新建库或 `VACUUM` 后生效）+ 启动时 `incremental_vacuum`；每个 root 只保留最近 N 次扫描。

### A9 快照全量走 IPC，且被反序列化两次

- `main.rs:110-134` 扫描结果整体返回；`main.rs:149-166` 切根时再整体返回；`main.rs:203-210` 预览时再整体从 DB 反序列化。
- 量化：20k 条目 4.3 MB；100k 约 21 MB。`JSON.parse` 发生在 webview 主线程。
- 建议：IPC 只回摘要（totals + warnings + skipped），条目走 `scan_entries(scanId, offset, limit, filter)` 分页；或事件流式推送。

### A10 整理预览表没有分页

- `src/main.tsx:53` 直接 `{plan.map(...)}`，而扫描表有 `limit` 分批（`main.tsx:51`）。
- 影响：一条「扩展名=pdf」规则命中 10 万文件 → 一次性渲染 10 万行 DOM，界面卡死。
- 建议：复用 `limit` + 虚拟列表。

### A11 前端把 `entries[0]` 当总计，是隐式契约

- `src/main.tsx:19` `const total = scan?.entries[0]`。
- 实测：扫描开始即取消 → `entries.len() == 0`（探针 [6]），`total` 为 `undefined`。
- 影响：目前靠 `?.` 兜底不崩，但任何后端调整都会静默显示 0。
- 建议：`Scan` 增加独立 `totals { files, bytes, categories, directories }` 字段。

### A12 扫描失败后底部状态卡在「正在扫描目录…」

- `main.tsx:25-36`：`action()` 内部吞掉异常只 `setError`，成功分支才写 message。
- 建议：`catch` 中 `setMessage('扫描失败')`。

### A13 `busy` 标志可能永久为真

- `main.rs:110-131`：`busy.store(false)` 在闭包末尾，panic 时被跳过 → 之后所有扫描与移除授权都被拒绝，只能重启。
- 建议：RAII guard（`Drop` 复位）或 `catch_unwind`。

### A14 移除授权与扫描启动存在竞态

- `main.rs:91` 读 `busy` 与 `main.rs:96` 删行之间无锁；扫描启动后被删根，结束时 `INSERT INTO scans` 触发外键失败，整次扫描白做。
- 建议：单一状态机 + 一把锁；扫描写入前复查 root 仍存在。

### A15 计划阶段每个文件都走一次祖先链系统调用

- `core.rs:441-452`：`while ancestor.starts_with(root) { symlink_metadata; pop }`。
- 影响：10 万文件 × 目录深度 → 百万级 syscall，纯预览也会慢。
- 建议：按 `(rule, target_folder)` 缓存一次祖先校验结果。

### A16 路径硬编码 `\`，非 Windows 不可用

- `core.rs:438`。README 已声明 macOS/Linux 未验证；一旦跨平台，这是第一处崩点。
- 建议：全面 `PathBuf` 化。

### A17 没有 lib target，核心逻辑无法写集成测试

- `core.rs:105` 的 `scan()` 是 `#[cfg(test)]`；`examples/verify_fixtures.rs:2-4` 用 `#[path = "../src/core.rs"] mod core;` 把源文件**再编译一遍**。
- 影响：`tests/` 下无法调用核心逻辑；任何 `pub` 变更都要同步改 example。
- 建议：拆 `src/lib.rs`（`pub mod engine; pub mod db; pub mod commands;`）+ 瘦 `main.rs`；顺带把 `mod core` 改名（与内置 crate `core` 同名，`core::` 阅读有歧义）。

### A18 规则是全局的，跨授权目录共享

- 所有 root 共用一套规则，`target_folder` 相对各自根。用户切换目录后，同一条规则会把文件整理到各自根下的同名目录。
- 建议：显式"作用域"（全局 / 指定根），或在 UI 明示这一行为。

### A19 错误信息中英混杂

- 校验错误是中文；IO/SQLite 错误直接 `e.to_string()`（如 `Access is denied. (os error 5)`）显示在红色提示条里。
- 建议：错误枚举 + 中文文案，原始 detail 折叠显示。

### A20 源码被手工压成单行（可维护性最大的问题）

- `main.tsx` 60 行 / 12.8 KB，最长行 2,013 字符；`RulesPanel.tsx` 最长 796；3 个 CSS 各 1 行；`package.json`、`tsconfig.json` 也是单行。
- 影响：code review、diff、冲突合并、AI 辅助全部受损——本次审查不得不先把 CSS 拆开才能读。
- 建议：加 Prettier（TS/CSS/JSON）+ `npm run format`，一次性格式化后提交；Rust 侧保持 `cargo fmt`。

### A21 工程基线缺失

- `git log` 零提交，全部文件 untracked → 无历史、无 blame、无回滚。
- 无 CI、无 ESLint、无 Prettier、无 `.editorconfig`、无 `rust-toolchain.toml`、无 LICENSE。
- `tsconfig.json` 的 `include: ["src"]` → `tests/`、`vite.config.ts`、`playwright.config.ts` 都不做类型检查；未开 `noUnusedLocals/noUnusedParameters`。
- `package.json` 无 `lint / format / typecheck / test:ui`；`test` 只跑 cargo；无 `engines`（README 要求 Node 22+）。
- 建议（一次做完）：初始提交 → 加 prettier/eslint → 加 GitHub Actions（build / test / clippy / fmt / playwright）→ 加 LICENSE。

---

## 4. P2：可以改进

### A22 测试口径不实，且不可移植

- 实际 4 个 Playwright 用例；`STATUS.md` 第 18 行写"3 项"、第 29 行写"2 项"；Rust 一处写 8、一处写 9（实际 9 + 1 ignored）。
- `playwright.config.ts:2` 硬编码 `C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe` → 换机器或 CI 直接失败。建议 `channel: 'msedge'` 或用内置 Chromium。
- 测试把截图写进 `work/`（gitignore 的临时目录），测试有副作用。
- 单个用例承担 30 行断言（`ui.spec.ts:2-35`），失败定位差。
- 缺口：搜索过滤、显示更多、展开/折叠全部、移除授权、历史页、warnings、空计划、取消后禁止预览。
- 无前端单测（`bytes()`、rows 构建、`parseRule` 都可测）；无覆盖率。
- mock IPC 让 UI 测试与 Rust 行为脱节，建议补 Rust 集成测试 + 少量真实 Tauri e2e。

### A23 CSS 死代码、重复与无 token

- 已确认 0 引用的旧布局残留：`.rule-layout` `.rule-list` `.chosen` `.rule-editor` `.editor-tabs` `.form-row` `.editor-actions`（`.hint` `.checkbox` 类名同样未使用）。
- `@keyframes scan-spin` 与 `@keyframes rule-spin` 内容完全相同。
- 表头列宽（`.file-table th:nth-child`）与行内网格（`.file-row{grid-template-columns}`）两处重复，需要人工同步。
- 无设计变量：分类色同时写在 TS `colors` 映射、CSS、以及 Rust `category()` / Python `CATEGORIES` 三处，容易漂移。
- 建议：删死规则、合并 keyframe、抽 CSS 变量、把分类表收敛到单一来源（后端下发）。

### A24 表格语义被破坏

- `main.tsx:51` 每行只有一个 `<td colSpan={5}>`，内部用 flex 画 5 列。
- 影响：屏幕阅读器读到一个单元格、表头无对应；复制、列宽、排序全部失去表格语义。
- 建议：恢复 5 个 `<td>`，容量条用 `position:absolute` 铺在行容器上。

### A25 可访问性

- 图标按钮依赖 `title` 作为可访问名（`main.tsx:46,48`），建议显式 `aria-label`。
- 树没有 `aria-expanded` / `role="tree"`，不能键盘上下移动光标。
- 字号与对比度：规则卡片大量 9–10px 文案；`#9aa5b2` on `#fff` ≈ **2.5:1**，`#5583a7` on `#f5f7fa` ≈ **3.8:1**，均低于 WCAG AA 4.5:1。截图核对：`rules-cards.png` 的"已保存 / {stem}.{ext} / 目标相对于授权目录"几乎不可读。
- `prefers-reduced-motion` 只覆盖了两个 spinner。

### A26 视觉：容量条与选中态混淆

- `scanner.png`：单分类占满时整行被紫色彩条铺满（`.capacity` opacity .84 全高），与 `.selected` 高亮几乎无法区分，两行都像被选中。
- 建议：容量条改为行底部细条或右侧色块；选中态改用左侧色条 + 背景微变。

### A27 视觉：规则页留白与拉伸

- `rules-cards.png`：1 条规则时网格 3 列只占 2 列，右侧约 350px 空白；"添加规则"虚线块被 `align-self:stretch` 拉到 400px 高。
- 建议：`auto-fill` → `auto-fit` + `max-width`；给空网格加引导。

### A28 计数口径与用户直觉不符

- 截图显示"1 个文件，2 个文件夹"，但只有 1 个文件夹行——根目录被计入（`main.tsx:40`）。
- 建议：展示时排除根，或改成"含根目录共 N 层"。

### A29 构建与发布

- `tauri.conf.json` 的 `bundle.active: false` → 无安装包、无签名；两个 11 MB 的 exe 直接躺在仓库根目录。
- `Cargo.toml` 无 `[profile.release]`（lto / codegen-units / strip / panic=abort），release 体积与时延可再降。
- 无 `rust-toolchain.toml` 固定工具链；代码用到 `std::io::Error::other` 等较新 API，建议声明 MSRV。

### A30 数据库 schema 无版本管理

- `main.rs:28` 建三张表，无 `user_version`、无迁移；`Scan` 新增字段会让旧快照读不出来（目前只有 `duration_ms` 有 `#[serde(default)]`）。

### A31 无日志、无 panic hook

- 全项目无 `log`/`tracing`；扫描失败只有一句错误字符串，`warnings` 只存在内存与快照里。
- 建议：`tracing` + 滚动文件；`std::panic::set_hook` 记录崩溃上下文。

### A32 显示层安全：双向覆盖字符

- `safe_relative`（`core.rs:364-380`）拒绝控制字符与 `<>:"|?*`，但不拒绝 U+202E 等 bidi override，预览可把 `exe` 显示成 `txt`；扫描侧对真实文件名也无消毒。
- 建议：规则生成名拒绝 Unicode `Cf` 类字符；UI 把扩展名单独成列或做方向隔离。

### A33 文档漂移

- `README.md:92` 的"核心代码"列表缺 `RulesPanel.tsx`、`rules.css`、`scan-progress.css`。
- `STATUS.md` 测试数量与实际不符（见 A22）。
- `STATUS.md:11` 的"旧版正在运行…另存为 FileFlow-卡片版.exe"属于一次性状态，不适合长期留在仓库。
- 建议：README 只留长期有效内容；STATUS 按日期归档。

---

## 5. 模块逐项清单

| 模块 | 规模 | 现状 | 主要问题 | 优先动作 |
|---|---|---|---|---|
| `src-tauri/src/core.rs` | 621 行 | 扫描器 / 规则引擎 / 计划三合一 | A1 A2 A3 A4 A6 A15 A16 A17 A32；`PlanItem` 缺 `Debug`、`ScanProgress.stage` 用 `&'static str` | 拆模块 + `PlanStatus` 枚举 + 路径规范化 |
| `src-tauri/src/main.rs` | 313 行 | IPC / 状态 / SQLite | A5 A7 A8 A9 A13 A14 A19 A30；`State` 与 `tauri::State` 重名 | 拆 `commands/db/state` + 索引 + 迁移 |
| `src/main.tsx` | 60 行 / 12.8 KB | 主界面（扫描/预览/历史/设置 全在一个组件） | A10 A11 A12 A24 A25 A26；15 个 `useState`、无 hooks / 无组件拆分 | 拆组件与 hooks + 分页 + totals |
| `src/RulesPanel.tsx` | 50 行 / 6.9 KB | 规则卡片 | `dirty` 用 `JSON.stringify` 比较（键序敏感：高级 JSON 模式下若粘贴的键序与后端结构体顺序不同，保存成功后仍会显示"有未保存的修改"）；优先级输入框清空时 `Number('')` 静默变成 0，规则被悄悄降到最低优先级；`crypto.randomUUID()` 无降级路径 | 深比较 + 数字校验 + 错误文案 |
| `src/style.css` | 1 行 / 8.7 KB | 全局样式 | A23 A25 A26 A27 A28；无变量、无暗色 | 格式化 + token 化 |
| `src/rules.css` | 1 行 / 4.6 KB | 规则页样式 | 7 组死类、字号 9–10px、对比度不足 | 删死代码 + 调字号 |
| `src/scan-progress.css` | 1 行 / 0.5 KB | 进度条 | 与 `rule-spin` 重复的 keyframes | 合并 |
| `tests/ui.spec.ts` | 112 行 / 4 用例 | Playwright + mock IPC | A22；用例粒度过粗、截图副作用、路径不可移植 | 拆分用例 + `channel` + 覆盖缺口 |
| `examples/verify_fixtures.rs` | 159 行 | 真实引擎跑 47 项 fixture | A17；用 `#[path]` 重复编译 `core.rs` | 改依赖 lib crate |
| `tools/generate_test_data.py` | 333 行 | 测试数据生成器 | 质量好；但分类表与 Rust/TS 三处重复；Windows-only | 分类表收敛 |
| `tools/verify_test_data.py` | 69 行 | 只读校验（SHA-256/属性/新增文件） | 质量好，无需大改 | — |
| 构建配置 | Cargo / tauri / tsconfig / vite / playwright / package | 能构建能跑 | A21 A29；`include` 不全、无 release profile、无 script 分层 | 补齐脚本与 CI |
| 文档 | README / STATUS | 诚实且详细 | A33 少量漂移 | 定期同步 |

---

## 6. 建议的落地顺序

**第 1 步（1–2 天，先止血）**
1. A5 规则顺序（`position` 列 + `ON CONFLICT DO UPDATE`）
2. A1 / A2 / A3 计划器：`PathBuf` + `PlanStatus` 枚举 + 规范化比较
3. A4 条件值 `trim`
4. A21 工程基线：初始提交 → Prettier/ESLint → CI → LICENSE
5. A20 全量格式化（一次性大 diff，放在功能提交之后单独做）

**第 2 步（执行器之前，约 1 周）**
- A8 / A9 / A10 持久化重构：摘要 + 明细表 + 分页 IPC + 保留策略 + 索引 + vacuum
- A6 超限返回部分结果；A11 `totals` 字段
- A13 busy guard、A14 竞态
- A15 计划祖先校验缓存
- A17 lib 拆分 + 集成测试
- A19 / A12 错误与状态一致性
- A18 规则作用域决策（产品决策）

**第 3 步（体验与发布）**
- A22–A28 测试、视觉、a11y、死代码
- A29 发布配置（bundle + 签名 + release profile）
- A30–A32 版本化、日志、显示安全
- A33 文档整理

---

## 附录 A：可复现的探针输出

用一次性 example（`#[path = "../src/core.rs"]`）跑出的结果：

```
[1] display_target="资料/研究\\a.pdf"       real_path_exists=false   ← A1
[2] target="docs/sub\\same.pdf"   status=仅预览                      ← A2
[2] target="docs\\sub\\same.pdf"  status=仅预览                      ← A2 漏检
[3] validate=Ok(()) plan_len=0                                        ← A4
[4] status=目标已存在 (reparse point AND existing target)             ← A3
[5] plan onto existing FILE as folder: Ok([("a.pdf\\b.pdf", "仅预览")])
[6] cancelled scan entries=0                                          ← A11
```

规则顺序（SQLite `INSERT OR REPLACE`）：

```
before edit: ["a", "b", "c"]
after  edit: ["b", "c", "a"]        ← A5
```

数据库健康度：

```
file bytes = 51,929,088   freelist = 12,660 pages (≈51.8 MB)
scans = 5 条, payload 合计 36,085 B
indexes = 仅主键自增           ← A8 / A9
```

## 附录 B：建议的补丁片段

```rust
// A1/A2/A3：统一用 PathBuf 组合 + 状态枚举（不再后写覆盖先写）
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlanStatus { Preview, TargetExists, ReparsePoint, PlanConflict }

let dest = root.join(&r.target_folder).join(&name);
let target = dest.strip_prefix(root)?.to_string_lossy().replace('/', "\\");
```

```sql
-- A5：保留 rowid，按显式 position 排序
ALTER TABLE rules ADD COLUMN position INTEGER NOT NULL DEFAULT 0;
SELECT payload FROM rules ORDER BY position, rowid;
INSERT INTO rules(id, position, payload)
VALUES(?1, COALESCE((SELECT position FROM rules WHERE id=?1), ?2), ?3)
ON CONFLICT(id) DO UPDATE SET payload=excluded.payload;
```

```rust
// A4
Condition::Extension { value } =>
    e.extension.eq_ignore_ascii_case(value.trim().trim_start_matches('.')),
```

```rust
// A8 + A9：WAL + 增量回收 + 索引（auto_vacuum 需在新建库时设置）
c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA auto_vacuum=INCREMENTAL;")?;
c.execute("CREATE INDEX IF NOT EXISTS scans_root_ts ON scans(root_id, timestamp DESC)", [])?;
```

```rust
// A13：panic 也能复位的 busy 守卫
struct BusyGuard<'a>(&'a std::sync::atomic::AtomicBool);
impl Drop for BusyGuard<'_> {
    fn drop(&mut self) { self.0.store(false, std::sync::atomic::Ordering::SeqCst) }
}
```

## 附录 C：本次审查对工作区的影响

1. 会话开始时 DSH 无法在当前工作区执行命令（Windows 文件权限缺 `WRITE_OWNER`）。已按官方诊断脚本对 `D:\AI_Work\FileFlow` 增加当前用户完全控制项，验证通过后命令恢复正常。回滚命令：
   `pwsh -NoProfile -File 'D:\AI_Work\FileFlow\.dsh-acl-report\acl-backup-4e6996f4c8b946b8b3cf156dfe90d2fe.json.ps1' -Path 'D:\AI_Work\FileFlow' -AllowRoot 'D:\AI_Work\FileFlow' -Restore 'D:\AI_Work\FileFlow\.dsh-acl-report\acl-backup-4e6996f4c8b946b8b3cf156dfe90d2fe.json'`
2. 新增 `.dsh-acl-report/`（权限备份与报告）。确认不再需要回滚后可删除，或加入 `.gitignore`。
3. 审查用的两个一次性 example 已删除，未改动任何产品源码。
4. `dist/`、`work/` 下的截图与数据库为既有产物，未改动。

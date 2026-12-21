# 规则拖动排序：实现与验收

本次为 4.3.1 的源码改进，不单独升版或生成安装包。

## 交互

- 鼠标移到规则左侧序号／“草稿”处，会显示拖动手柄；按住拖动，在插入线处松开完成排序。
- 已保存规则和未保存草稿均可排序。草稿仍需单独验证并保存后才参与执行；排序不会提交不完整草稿。
- 草稿首次保存后保留显示位置。已保存规则尚未保存的名称、条件等编辑内容不会被优先级刷新覆盖。
- Escape、取消指针、窗口失焦、切换目录／方案／页面、在列表外松手，均取消当前拖动。
- 长列表接近上下边缘时自动滚动；键盘聚焦手柄后可按 Alt + ↑／↓，也保留行末上移／下移按钮。
- 搜索或批量管理期间禁止排序，避免把隐藏项目混入排序；清空搜索并退出批量管理后恢复。
- 排序保存期间锁定相关操作，防止重复提交。失败显示原因并保留原顺序；刷新失败与保存失败分别提示。
- 共用方案仍然共用执行顺序；需要目录独立排序时，先使用现有“转为独立”。

## 实现边界

内部排序使用 Pointer Events，不关闭 Tauri 的原生文件拖放。仅手柄启动内部排序，点击规则名称仍打开编辑器。

Rust 的 `rules_reorder` 一次接收当前方案的完整已保存规则顺序，SQLite 事务内验证成员、重复项、优先级及预期旧顺序，只修改优先级。其他方案、规则内容和用户文件不变。事务失败全部回滚；陈旧列表拒绝保存，避免覆盖另一次排序。规则哈希仍参与旧预览的失效检查。

草稿优先级随列表顺序保留在内存，沿用既有未保存编辑提示，不新增后台自动保存规则的行为。

## 已完成验证

- `npx playwright test tests/rule-sorting.spec.ts tests/rule-management.spec.ts --workers=2`：14 项通过。覆盖双向拖动、插入线、取消、移出列表、保存失败、提交锁定、搜索保护、键盘排序、纯草稿／混合列表、草稿保存位置、已保存规则的编辑内容保护，以及原编辑／删除交互。
- `cargo test --manifest-path src-tauri/Cargo.toml`：168 项通过，4 项既有环境／性能用例忽略。新增 3 项排序测试覆盖方案隔离、只更新优先级、无效／陈旧列表拒绝和写入失败时完整回滚。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --lib --bins -- -D warnings`：通过。
- `rustfmt --edition 2021 --check src-tauri/src/profiles.rs src-tauri/src/commands.rs`：通过。
- `npm run build`：通过；保留既有前端产物体积提醒。
- `cargo build --manifest-path src-tauri/Cargo.toml`：通过。
- `tools/build_local.ps1`：本地 GUI 程序已构建，并在用户退出旧程序后更新项目根目录的 `FileFlow.exe`，复制哈希一致；`Start-FileFlow.cmd` 继续指向该入口。
- `node tools/native_rule_sort_smoke.mjs`：真实 Windows WebView 窗口中使用独立数据库和 24 条规则，验证目录内拖动、插入线、SQLite 顺序、长列表自动滚动、Escape 取消、键盘排序。测试样本未被整理或修改，未使用现有用户数据。

全工作区 `clippy --all-targets -D warnings` 被原有未提交的 `src-tauri/src/duplicates.rs` 测试代码中的 `cloned_ref_to_slice_refs` 提醒阻断；该无关修改未混入本次提交。

## 未验证范围与复核建议

- 本轮未重新做资源管理器真实 OLE 文件投递；未改变原生拖放配置。
- 触摸、手写笔、多显示器及不同 DPI 的专项验收未覆盖。
- 可手工复核：已有规则与草稿互换位置 → 保存草稿 → 重启确认已保存顺序；搜索时不能调序；共用方案提示与实际顺序一致；排序后重新生成预览确认新的首次命中规则。
- Windows 桌面自动验证需要已构建的 debug 程序、Node、Python、WebView2，以及可用的本地调试端口。运行资料仅写入忽略的 `work/`。

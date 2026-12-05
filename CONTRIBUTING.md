# 参与贡献

FileFlow以GPL-3.0-only提供第一方代码。提交代码前阅读LICENSE、PRIVACY.md、SECURITY.md和AGENTS.md。

## 工作方式

先通过Issue说明问题、复现步骤与预期行为；不要上传真实文件、数据库、授权清单或凭据。功能改进应说明影响范围；涉及文件操作时用自建样本，保留Rust文件访问、授权根、默认跳过链接、明确确认与可追溯恢复约束。

Windows开发：`npm ci`，安装Rust/MSVC与WebView2，`npm run build`，`cargo test --manifest-path src-tauri/Cargo.toml --features custom-protocol`，`npx playwright test`。按改动补验证，不把界面模拟接口测试表述为真实文件操作验收。第三方许可更新执行 `node tools/generate_third_party.mjs`，提交锁文件和生成清单。

## DCO 1.1

未来贡献采用[Developer Certificate of Origin 1.1](DCO.txt)，不要求版权转让或CLA。每个贡献提交须由有权作出声明的人自行添加 `Signed-off-by: 姓名 <邮箱>`，例如使用 `git commit -s`。不得代替别人签署，也不为已有历史提交补签或重写历史。

签署表示你有权按项目许可贡献，且理解提交及签署信息会公开保存；DCO不是给维护者额外的闭源再许可或版权转让。若作品包含第三方代码／AI辅助内容，仍由提交者审查来源、许可、保密和正确性，保留必要声明。

本仓库只提供格式检查脚本；格式匹配不证明身份或版权。维护者仍须核查贡献来源。不能签署DCO时先讨论其他有权贡献的方式，不添加虚假签名。

## PR内容

说明具体问题、变化、验证结果与未验证范围；截图请使用样本数据。保持中文界面友好，功能与版本发布分开提交；不提交构建包、数据库、凭据或机器报告。重要的权限／路径／许可问题须在合并前解决。

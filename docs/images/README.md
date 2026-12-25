# README 界面图片

这些图片由 FileFlow 4.4 前端直接渲染，配合内存中的演示目录、文件、规则和状态捕获，用于介绍界面。图片未修改产品布局或额外绘制功能控件，不是原生文件操作验收证据；版本来自构建元数据，角标为专门的演示状态。

| 文件 | 内容 |
| --- | --- |
| `icon.png` | 由仓库自绘 `assets/branding/fileflow.svg` 生成，见 `ASSETS.md` |
| `overview.png` | 文件扫描、类型容量与层级表 |
| `rules.png` | 分色规则卡片与目录专属规则流 |
| `preview.png` | 就绪、目标冲突及未命中状态的整理预览 |
| `monitor.png` | 目录监控、绑定方案、状态与运行记录入口 |
| `first-use.png` | 首次配置向导 |

生成命令：

```powershell
npm ci
node tools/capture_readme.mjs --write-docs
```

需要本机 Edge；也可通过 `PLAYWRIGHT_CHROMIUM_EXECUTABLE` 指定可用的 Chromium 浏览器路径。脚本启动自有本地开发服务和无界面浏览器，结束后关闭它们，不操作用户现有窗口。

脚本不启动原生 FileFlow，不访问演示路径，不执行文件整理、撤销或权限变更。它检查页面错误、未覆盖的接口与实际调用清单，再将检查通过的图片写入文档目录。中间输出位于忽略的 `work/readme`。

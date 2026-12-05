# 图形与截图来源

- `assets/branding/fileflow.svg`：本次在仓库内用几何路径自绘的文件夹／流转图形，没有导入外部图片、字体或商业图标。按GPL-3.0-only随项目提供。
- `src-tauri/icons/icon.png`、`icon.ico`、`docs/images/icon.png`：由上述SVG通过项目锁定的Tauri CLI生成，执行 `tools/generate_brand_icons.ps1` 可复现。替换缺少可复现来源记录的旧位图；不据此对旧位图的权属作推断。
- 安装器 `src-tauri/installer-assets/*.bmp`：由 `tools/generate_installer_art.ps1` 绘制，使用本机字体渲染，不分发字体文件。
- README扫描／规则／预览／监控截图：由 `tools/capture_readme.mjs` 在隔离演示接口中捕获，数据为样本；来源与限制见 `docs/images/README.md`。首次配置截图由首次使用界面用例生成，不是第三方产品截图。
- 界面SVG小图标：来自锁定的lucide-react，适用ISC及Feather衍生图标的MIT声明，保留在第三方清单中。
- 用户提供的参考截图、商用产品界面和标识不作为本项目可再分发素材；不能因为用于设计参考就宣称拥有其版权。

没有声称完成图形相似性、外观装潢或商标的法律清查；名称风险见TRADEMARKS.md。

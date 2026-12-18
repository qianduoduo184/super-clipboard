# Everything 文件搜索

默认全局快捷键为 `Ctrl+Shift+F`，可在「设置 → 快捷键」中修改。剪贴板仍使用独立的 `Ctrl+Shift+V`；两项不能相同。快捷键触发时显示并恢复主窗口，直接切到对应工作区。注册冲突或保存失败会保留原快捷键。

「设置 → 常规 → Everything 程序」始终提供执行程序路径配置，即使 Everything 已连接也能修改。可输入本机 `Everything.exe` 的完整路径，或使用文件选择器；路径中的空格和复制路径附带的双引号均可处理。保存前验证文件存在、名称正确且路径绝对；取消选择或保存失败保留旧配置。恢复自动检测会清除自定义路径。路径配置持久化到 `settings.json` 的 `file_search.everything_path`，检测与启动均优先使用它。

本地搜索使用 Everything 1.4.1+ 的 Unicode IPC QUERY2 协议。Rust 专用消息线程执行查询，前端采用 120ms 防抖、请求编号校验、50 条分页、五页缓存和虚拟列表。预览使用独立的有界后台任务，不占用剪贴板数据库锁。

IPC 核对窗口对应的实际进程执行路径与后端配置/自动检测路径，并持有进程句柄；回复核对 HWND/PID、进程存活、随机 32 位请求编号和大小，拒绝重复回复。便携引擎不在自动检测目录时需手动选择；显式配置失效不会自动信任另一路径。此为 Windows IPC 加固，不能抵御同用户恶意进程注入或编号泄漏，不是密码学认证。见 [安全加固记录](security-hardening-2026-12-18.md)。

初次进入只查询一次，防抖仅用于用户编辑。切回剪贴板后再次打开文件搜索会保留条件并复用一分钟内的有效结果；取消操作按请求 ID 生效，不影响随后打开的工作区。配置快照独立于剪贴板任务读取。重复启动转交已有应用，快捷键注册失败会在设置中显示；双击 Ctrl 支持完整的注入短按，组合操作不会触发。

## 使用与格式边界

- 主窗口「文件搜索」进入；目录条件包含子目录，并始终约束用户搜索表达式。
- 单击预览，双击/Enter 打开，右键定位目录或复制路径。
- 默认采用 60px 紧凑结果行，可切换为普通行高；排序入口位于结果列表顶部，虚拟列表与方向键定位使用相同的行高。
- 结果列表与详情标题使用一致的文件类型图标，结合形状、颜色和扩展名短标签区分 Office、PDF、文本、日志（LOG/XLOG）、Markdown、图片、音视频、压缩包、代码、数据（JSON 等）、配置、脚本、程序、磁盘映像、数据库、字体及快捷方式。未知扩展名显示通用文件图标和最多四字符标签，无扩展名显示通用文件图标；文件夹优先识别。图标分类独立于搜索过滤及内容预览支持范围。
- 文件信息默认折叠，预览与工具栏分别布局；关闭文件预览会收起面板，分栏支持拖动和左右方向键调整。
- 默认修改时间降序；引擎未建立该快速排序索引时初始采用名称升序。
- DOCX/DOCM/DOTX/DOTM 展示正文及表格文字；PPTX/PPTM/PPSX/PPSM/POTX/POTM 按演示顺序展示幻灯片文字。
- XLS/XLSX/XLSM/XLSB 与 CSV/TSV 提供单元格预览，支持切换工作表，不运行宏或重新计算公式。
- 旧版 DOC/PPT、未知格式仅展示文件信息，提供默认程序打开入口。
- 压缩包显示目录列表，不解压、不检索包内正文，也不尝试恢复密码。
- 图片与 PDF 统一提供适合宽度、实际尺寸和放大查看。PDF 根据设备像素比例渲染，画布限制在 8192px 边长及约 1,600 万像素以内。

## 限制与错误

文件令牌有效期十分钟，失效后刷新搜索。预览只允许后端签发的媒体令牌；本地协议不接受任意路径，支持 PDF Range 请求，SVG 移除脚本和外部资源。

文本首屏 256 KiB；表格首屏 200 行、50 列；表格文件最大 16 MiB，XML 表格范围和旧版 XLS 读取设置上限 500,000 个单元格；Office 包最大 50 MiB、解压预算 32 MiB；图片/PDF 最大 100 MiB；压缩包列表限 1,000 项、输出 1 MiB、读取超时五秒。超过范围显示说明，不影响搜索输入。

## 本地验证

常规检查使用 `npm run ci:frontend`、`npm run build` 和 `cargo test --manifest-path src-tauri/Cargo.toml`。需要 MSVC C++ 构建工具、Windows SDK 和 WebView2。

Everything 实机集成测试显式运行：

```powershell
cargo test --manifest-path src-tauri/Cargo.toml live_everything_scope_and_paging -- --ignored --nocapture
```

该测试要求 Everything 运行并加载索引，核对指定目录查询和分页结果。内容预览样本测试需准备 `.tmp/file-search-fixtures`，使用 `preview_real_files_and_media_ranges` 测试名显式运行。

## 第三方组件

- Everything IPC 接口：[voidtools SDK](https://www.voidtools.com/support/everything/sdk/)。引擎使用用户已安装的版本，不随本应用分发。
- PDF.js 4.10.38：Apache-2.0，完整许可证及字体资源随 `public/pdfjs/` 分发。
- 7-Zip 24.08：读取组件随应用资源分发，许可证位于 `src-tauri/resources/file-search/7-Zip-License.txt`；包含 LGPL、BSD 和 unRAR 相关条款。
- calamine：MIT，通过 Cargo 依赖读取 Excel；quick-xml 用于 Office XML 与 SVG 的受限解析。

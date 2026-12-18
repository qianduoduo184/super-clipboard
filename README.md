# super-clipboard

super-clipboard 是一个 Windows 优先、高性能、独立运行的剪贴板管理应用。通过「点击即粘贴」的交互模式，实现快速访问剪贴板历史并自动粘贴到当前应用。

**当前仓库版本：v1.1.22**。`package.json`、`src-tauri/Cargo.toml` 和 `src-tauri/tauri.conf.json` 的版本号保持一致。以下功能说明以当前源码为准；已发布的安装包版本请查看 GitHub Releases。

[![Release](https://img.shields.io/github/v/release/qianduoduo184/super-clipboard)](https://github.com/qianduoduo184/super-clipboard/releases)
[![CI](https://github.com/qianduoduo184/super-clipboard/actions/workflows/ci.yml/badge.svg)](https://github.com/qianduoduo184/super-clipboard/actions)
![License](https://img.shields.io/badge/license-未声明-lightgrey)

## 核心特性

### 🚀 一键粘贴
- 按 `Ctrl+Shift+V` 打开历史面板
- 支持双击 Ctrl；重复启动会唤起已有窗口，注册失败可在「设置 → 快捷键」查看
- 点击任意记录自动粘贴到当前应用（微信、浏览器、Office 等）
- Enter 键快速粘贴选中项
- 历史面板失焦自动隐藏并清空搜索；设置页打开原生对话框时保持窗口
- ESC 依次关闭菜单或导航配置、取消多选、清空搜索，最后隐藏窗口

### 📋 剪贴板类型
- **文本**：捕获纯文本，保留多行正文，支持复制和粘贴
- **图片**：捕获 Windows DIB 图片，保存为 BMP 并生成缩略图，支持图片回写
- **文件列表**：记录复制的文件路径，并通过 Windows `CF_HDROP` 格式回写；不备份文件本身
- **HTML**：捕获新复制的富文本，保留格式回写并附带纯文本回退；支持 `Shift+Enter` 和右键「以纯文本粘贴」

### 🔍 强大搜索
- 搜索记录正文和预览：短关键词使用 LIKE，较长关键词使用 SQLite FTS5 trigram，支持 CJK 子字符串匹配
- 按类型过滤：文本、图片、文件、收藏夹
- 可拖拽排序历史记录和导航过滤器
- 历史记录按游标分页加载，每页 50 条；虚拟列表只渲染可见范围
- 显示可识别的来源应用、更新时间和大小；支持来源、标签、备注和日期结构化检索

### 🗂️ 批量操作与备份
- 支持多选、批量收藏/取消收藏和批量删除
- 文本可使用预设或自定义分隔符拼接粘贴；全选文件记录时合并文件路径并去重
- 将历史记录和图片流式导出为 ZIP，支持导入 ZIP 和旧版 JSON 备份
- 导入时可选择合并去重或覆盖恢复
- 支持暂停记录、历史条数与保留天数设置；图片存储具有 5 GiB 容量管理和空间不足提示

### 🎨 系统集成
- 托盘常驻，最小化到后台
- 剪贴板 `Ctrl+Shift+V`、文件搜索 `Ctrl+Shift+F` 全局快捷键唤醒，均可在「设置 → 快捷键」中自定义
- 支持 `Alt+Space` 和 Ctrl 双击；录入 `Alt+Space` 时拦截 Windows 系统菜单，Ctrl 双击需在 400 毫秒内完成两次短按（每次不超过 250 毫秒）。长按、自动重复及 Ctrl+C 等组合不触发双击；两个面板不能使用相同快捷键。若 `Alt+Space` 已被其他程序占用，保存会提示冲突并保留原快捷键。
- 开机自启动配置
- 主题切换（亮色/暗色/跟随系统）；选择「跟随系统」时随 Windows 当前主题及后续切换自动更新
- 在「设置 → 诊断与关于」统一查看版本、手动检查更新及启用自动检查；启用后每日首次启动检查 GitHub Release（配置备用镜像地址）
- 自动安装更新需要 Release 提供签名更新产物

### 🔒 安全与隐私
- 默认本地保存；用户主动启用的局域网 / WebDAV / MQTT 同步传输加密文本快照，更新检查访问 GitHub 或备用镜像
- 尊重 Windows 剪贴板的历史排除标记，跳过被来源应用标记为不应记录的内容
- 已修复 4 个关键安全漏洞（v1.0.7）：
  - 图片路径遍历攻击防护
  - 目录迁移 TOCTOU 竞态修复
  - FTS5 查询注入防护
  - 剪贴板内存耗尽保护

### 效率与隐私（P0–P3）

右上角新增「效率与隐私」：支持多色标签与备注、顺序粘贴队列、结构化/拼音/模糊/正则检索、离线 OCR、独立贴屏、内容动作及内外部编辑；提供应用排除、预览脱敏、敏感标签字段加密和独立保险箱。新增主题、缩放、唤起定位、按需加密同步、只读文本迁移和便携导出。

`Ctrl+1～9` 粘贴当前显示顺序的前九条，`Shift+Enter` 以纯文本粘贴。粘贴前校验目标窗口与修饰键状态，按应用配置兼容按键和延迟。具体使用方法、数据范围和验证限制见 [P0–P3 实现说明](docs/productivity-p0-p3.md)。

图片暂不支持字段加密；同步当前仅限文本与 HTML，保险箱不参与网络同步。OCR 使用本机 Windows 语言包，便携副本仍需配置 Everything。

## 快速开始

### 文件搜索（Everything）

点击主窗口右上角的「文件搜索」，进入与剪贴板并列的本地文件搜索页。需要在 Windows 上安装并运行 [Everything 1.4.1 或更高版本](https://www.voidtools.com/downloads/)；应用复用它的索引，不另建文件数据库。未运行时可点击「启动 Everything」，也可选择已安装的 `Everything.exe`。

在「设置 → 常规 → Everything 程序」可输入完整路径后保存，或点击「选择」指定 `Everything.exe`。支持其他磁盘、不同安装目录及便携版位置；配置保存到本机，重启后继续使用。点击「自动检测」可清除自定义路径，恢复检测本机安装位置。

- **搜索**：支持 Everything 多关键词、通配符和搜索表达式；目录筛选包含子目录，最近十个目录可快速切换。
- **类型**：全部、文件夹、Word、PPT、Excel、PDF、TXT、图片和压缩文件。
- **结果**：每页 50 条、虚拟列表、真实总数及页码跳转；默认紧凑列表，可切换普通行高。排序入口位于结果列表顶部，支持名称、路径、修改时间和大小排序。未建立快速索引的排序会显示提示。
- **图标**：结果列表与详情标题按文件类型显示不同形状、颜色和扩展名标签，区分日志、JSON、Office、图片、音视频及其他常见类型。
- **操作**：单击选中并预览，双击或 Enter 打开，右键打开/定位/复制完整路径。
- **信息**：默认精简展示名称、大小和修改时间；展开「文件信息与完整路径」可查看类型、创建时间和完整路径，不可获取的数据显示「未知」。预览独立滚动，关闭预览时结果列表扩展，可拖动分栏或使用方向键调整宽度。
- **预览**：文本、图片、PDF、DOCX/DOCM 正文及表格文字、PPTX/PPTM 幻灯片文字、Excel/CSV/TSV 表格、ZIP/RAR/7Z 等压缩包目录列表。Office 复杂版式、动画和图表不作完整还原；旧版 DOC/PPT 仅展示信息和默认程序打开入口。
- **读取限制**：文本预览前 256 KiB，表格每个工作表首屏最多 200 行、50 列，Office 解压预算 32 MiB，压缩包首屏最多 1,000 项。过大、损坏、加密或无权限文件会显示说明。
- **查看**：图片与 PDF 提供适合宽度、实际尺寸、缩放和放大查看；PDF 支持高清屏渲染，翻页与缩放工具栏固定在滚动区域之外。
- **资源预算**：普通图片预览按面板宽度和屏幕 DPI 缩小，实际尺寸或放大时加载原图；PDF 画布最多 400 万像素。长文本分段显示，复制仍保留全文。
- **本地处理**：PDF.js 和压缩包读取组件随应用分发；预览内容不上传，也不写入剪贴板历史数据库。

文件搜索页失焦时保持打开。现有剪贴板快捷键会切回剪贴板页，继续保持原有的点击粘贴行为。

按 `Ctrl+Shift+F` 可从任意应用直接打开文件搜索；可在「设置 → 快捷键」修改，快捷键不能与剪贴板相同。两页共用工作区切换按钮、图标、记录开关、设置按钮和搜索框布局，切换时保持位置一致。

### 安装

1. 从 [GitHub Releases](https://github.com/qianduoduo184/super-clipboard/releases) 下载 Windows `.exe` 安装包（当前使用 NSIS 打包）
2. 运行安装程序，按提示完成安装
3. 启动后会在系统托盘显示图标

### 使用

1. **打开历史面板**：按 `Ctrl+Shift+V`（可在设置中自定义）
2. **快速粘贴**：
   - 点击任意历史记录，内容自动粘贴到当前应用
   - 或使用方向键选择 + `Enter` 粘贴
3. **搜索**：输入关键词筛选历史记录，支持中文子字符串
4. **收藏**：点击心形图标收藏常用内容
5. **管理**：右键菜单或详情面板可删除、仅复制、置顶
   - 列表的眼睛图标仅预览记录；悬停与选中采用不同样式，详情显示对应记录名称
6. **排序**：拖拽历史记录调整顺序
7. **批量操作**：使用记录选择框、Ctrl 点击或 Shift 范围选择，再通过批量工具栏收藏、删除或拼接粘贴；全选针对当前已加载的记录
8. **备份**：在设置页导出 ZIP，或选择 ZIP/旧版 JSON 备份后合并或覆盖导入
9. **智能关闭**：
   - 按 ESC 优先关闭菜单/导航配置、取消多选、清空搜索；无这些状态时隐藏窗口
   - 历史面板点击其他应用时自动隐藏，重新唤起保留搜索、选中项和列表位置；设置页与文件搜索页失焦保持打开

### 适配应用

应用通过写回 Windows 剪贴板并模拟 `Ctrl+V` 完成粘贴，可用于微信、浏览器、Office、VS Code、记事本和终端等接受该操作的应用。不同应用对图片、文件和 HTML 的接收能力不同，具体兼容性仍需 Windows 实机验证。

## 技术栈

- **前端**: React 18 + TypeScript + Vite
- **后端**: Tauri 2 + Rust
- **存储**: SQLite (WAL 模式) + FTS5 全文搜索
- **系统**: Windows Clipboard API + 全局快捷键 + 托盘

## 项目结构

```text
.
├─ src/                  # React/TypeScript 前端
│  ├─ lib/              # 纯逻辑层（带测试）
│  ├─ features/         # 功能模块
│  └─ App.tsx           # 主应用
├─ src-tauri/            # Tauri/Rust 后端
│  ├─ src/
│  │  ├─ clipboard/     # 剪贴板监听
│  │  ├─ storage/       # SQLite + FTS5
│  │  ├─ blobs/         # 图片、缩略图和暂存文件
│  │  ├─ system/        # 托盘/快捷键/自启
│  │  ├─ backup.rs      # ZIP/旧版 JSON 备份
│  │  ├─ diagnostics.rs # 运行日志和日志轮转
│  │  └─ commands.rs    # Tauri IPC 层
│  └─ Cargo.toml
├─ docs/                 # 文档
├─ .github/workflows/    # CI/CD
└─ package.json
```

## 开发

### 环境要求

- Node.js 22（与当前 CI 一致）
- npm
- Rust 工具链（当前 CI 使用 1.96.0）
- Windows MSVC C++ 构建工具（Visual Studio 或 Build Tools，提供 `link.exe` 和 Windows SDK）
- Windows WebView2 Runtime

### 安装依赖

```powershell
npm install
```

### 开发命令

```powershell
# 前端开发服务器
npm run dev

# 完整应用开发（Rust + WebView）
npm run tauri dev

# 前端测试
npm test

# 类型检查
npm run typecheck

# 前端 CI（测试 + 类型检查）
npm run ci:frontend

# 页面回归测试（需要 Chrome；执行正式前端构建并生成截图）
npm run test:ui

# 后端测试
cargo test --manifest-path src-tauri/Cargo.toml

# 前端生产构建
npm run build

# 完整 Windows 应用和 NSIS 安装包构建
npm run tauri build
```

## 当前状态

### ✅ 已实现（当前源码）

**核心功能**
- Everything 本地文件搜索、目录/类型筛选、分页排序、文件信息和内容预览
- 剪贴板监听和历史记录（文本、图片、文件列表），内容去重和来源应用识别
- 文本、图片、文件列表及新 HTML 捕获与回写，支持纯文本粘贴
- SQLite LIKE/FTS5 混合搜索、类型/收藏过滤和游标分页
- 收藏、置顶、软删除、批量管理和拼接粘贴
- ZIP 流式备份、旧版 JSON 导入、合并和覆盖恢复
- 历史条数/保留时间清理、图片容量管理和空间不足状态提示
- 点击即粘贴，验证目标与修饰键后发送配置的组合键
- 托盘图标、全局快捷键、开机启动
- 手动/每日自动检查更新，提供签名产物时可安装更新
- 亮色、暗色和跟随 Windows 系统主题；主题选择保存到本地，重启后继续生效

**用户体验**
- 拖拽排序历史记录和导航过滤器
- 可调整预览面板大小
- 虚拟滚动采用不同的文本/图片行高度，详情按需加载
- 智能 ESC 键处理（先关闭菜单/导航配置、取消多选或清空搜索，再隐藏窗口）
- 历史面板失焦自动隐藏并清空搜索，设置页保持打开
- 图片预览与时间戳垂直布局，避免重叠
- 显示来源应用、时间和大小；设置页提供运行日志路径
- 设置页提供常规、记录规则、快捷键、备份与存储、诊断与关于分组；版本与更新入口集中在「诊断与关于」，保存失败时恢复已保存的设置并支持重试
- 设置说明使用标题旁的提示图标，悬停或键盘聚焦显示完整备注，Esc 关闭；配置值、版本号和文件路径仍直接展示

**质量保障**
- 前端使用 Node 原生测试，覆盖模型映射、分页、虚拟列表、设置和备份等逻辑
- 后端测试覆盖存储、图片、容量管理、备份和安全边界，包含大数据量用例
- 性能路径包含图片解码复用、可见性控制、轻量容量查询、排序与 FTS 优化、有界后台命令队列和缓冲日志；实现与本机基准见 [性能优化记录](docs/performance-optimization-2026-12-15.md)
- `npm run ci:frontend` 执行前端测试和 TypeScript 类型检查；`cargo test` 执行后端测试
- GitHub Actions 在 PR/手动触发时执行检查，在符合条件的 main 提交/手动触发时构建发布
- 自动化测试不代替 Windows 实机的剪贴板、焦点、托盘和快捷键验证

### 🔧 待完善

以下为当前源码的限制和待验证项；[docs/TODO.md](docs/TODO.md) 保留阶段性任务记录，部分旧条目尚未同步。

**短期计划**
- [x] 新复制内容的 HTML 捕获与纯文本回退
- [x] 来源、日期、标签、备注与受限高级检索
- [x] 自定义数据目录与便携目录的启动接入
- [ ] 自定义日志目录的完整启动接入
- [ ] 实机大数据量测试（10,000+ 条历史记录）
- [ ] 图片、文件和已有 HTML 记录在不同目标应用中的实机粘贴验证
- [ ] 托盘和快捷键生命周期稳定性测试

**长期计划**
- [ ] macOS 和 Linux 支持（当前仅 Windows）
- [x] 按需局域网 / WebDAV / MQTT 加密文本同步
- [ ] 更多剪贴板格式支持（RTF、图表等）
- [x] 敏感文本/HTML/文件路径字段加密与独立保险箱

## 故障排查

### 应用无法启动
1. 检查应用数据目录下的 `logs/super-clipboard.log`，日志按大小轮转
2. 应用能打开时，可在「设置」页查看「运行日志」的实际路径
3. 查看日志末尾的 `ERROR` 或 `panic` 记录

### 粘贴功能不工作
1. 确保目标应用的输入框已获得焦点（点击输入框）
2. 检查目标应用是否禁用了剪贴板（部分企业安全软件）
3. 尝试使用「仅复制」按钮，然后手动 `Ctrl+V`

### 托盘图标不显示
- 托盘初始化失败会记录到日志，但不会阻止主窗口启动
- 可通过全局快捷键 `Ctrl+Shift+V` 唤醒窗口

### 自动更新检查失败
- 首次安装时，GitHub Release 可能尚未创建，属于正常现象
- 符合发布工作流条件的 main 提交会触发构建发布；仅修改 Markdown 或 docs 等被忽略的路径不会触发，也可手动运行工作流
- 设置中启用「自动检查更新」后，每日首次启动检查；默认关闭
- 未配置签名密钥的 Release 只提供安装包，不生成自动更新产物
- **中国大陆用户**：应用配置了备用镜像地址，如仍然超时请查看 [更新镜像说明](docs/UPDATE_MIRRORS.md)

### 拖拽功能不工作
- 确保鼠标按住拖拽手柄图标（左侧六点图标）
- 拖拽时会显示半透明效果和虚线边框
- 释放鼠标时项目会移动到目标位置之后

## 文档

### 用户文档
- [隐私说明](docs/privacy.md) - 数据存储和安全策略
- [剪贴板行为](docs/clipboard-behavior.md) - 自动粘贴工作原理和适配场景
- [更新镜像说明](docs/UPDATE_MIRRORS.md) - 中国大陆用户更新加速方案

### 开发文档
- [架构说明](docs/architecture.md) - 系统设计和模块边界
- [配置审计](docs/configuration-audit.md) - 自动更新、粘贴、托盘配置检查
- [Windows 打包说明](docs/windows-packaging.md) - 本地构建指南
- [Release 说明](docs/release.md) - CI/CD 和自动发版流程
- [Everything 文件搜索](docs/file-search.md) - 搜索集成、预览格式和读取限制
- [界面设计分析](docs/ui-redesign-proposal-2026-12-17.md) - 当前界面体系、复杂性与新设计提案
- [两个工作区统一方案](docs/workspace-ui-unification-2026-12-17.md) - 剪贴板与文件搜索的公共布局、控件和实施顺序（尚未实装）
- [图片粘贴卡死修复](docs/image-paste-freeze-2026-12-18.md) - 原生窗口恢复死锁的原因、修复与回归
- [文件搜索切换与双击 Ctrl 修复](docs/workspace-shortcuts-fix-2026-12-18.md) - 重复请求、取消归属、输入兼容与多进程冲突
- [UI 优化验收](docs/ui-optimization.md) - P1/P2 修复范围和页面验证记录
- [测试报告](docs/TEST_REPORT.md) - 自动化测试详细报告
- [TODO](docs/TODO.md) - 开发进度和待办事项
- [CLAUDE.md](CLAUDE.md) - AI 助手开发指南

### 安全文档
- [安全修复摘要](docs/SECURITY_FIXES_SUMMARY.md) - v1.0.7 安全漏洞修复详情
- [安全修复详情](docs/SECURITY_FIXES.md) - 技术细节和测试用例

## 贡献

欢迎贡献！请查看 [CONTRIBUTING.md](CONTRIBUTING.md) 了解：
- 如何报告 Bug 和建议新功能
- 开发环境搭建
- 代码规范和提交流程
- Pull Request 指南

### 快速开始贡献

1. **Fork 仓库**并克隆到本地
2. **创建分支**: `git checkout -b feat/your-feature`
3. **开发并测试**: `npm run ci:frontend && cargo test --manifest-path src-tauri/Cargo.toml`
4. **提交**: 遵循 [Conventional Commits](https://www.conventionalcommits.org/) 规范
5. **推送并创建 PR**

### 提交规范

```bash
feat: 新增功能
fix: Bug 修复
docs: 文档更新
style: 代码格式调整
refactor: 重构
test: 测试相关
chore: 构建/工具链相关
```

### 文档资源

- **[QUICK_REFERENCE.md](.github/QUICK_REFERENCE.md)** - 高效指令速查表（推荐先看）
- **[DEV_CHECKLIST.md](.github/DEV_CHECKLIST.md)** - 开发指令最佳实践
- **[COMMIT_TEMPLATE.md](.github/COMMIT_TEMPLATE.md)** - Git 提交规范
- **[CHANGELOG.md](CHANGELOG.md)** - 版本变更历史

## 版本历史

### v1.1.22（当前仓库版本）

- 文件搜索首次加载不再重复查询，切换工作区保留有效结果，旧请求取消不会影响新查询。
- 配置读取独立于剪贴板任务；双击 Ctrl 兼容注入输入，保持组合键不误触发。
- 重复启动转交已有窗口，设置显示实际快捷键注册状态，并补充诊断日志。

### v1.1.21

- 修复图片粘贴目标校验失败后恢复窗口时的主线程死锁，窗口可恢复并显示错误。
- 加入真实 Tauri 窗口连续恢复和可见性事件回归，CI 与发布流程自动检查。

### v1.1.20

- 新增当前界面设计体系分析与简化方案。
- 新增剪贴板和文件搜索的统一设计提案，明确公共布局、筛选、列表、详情与操作控件。
- 本次界面改版尚未实装；安装包继续使用现有界面。详细范围见上述两份设计文档。

### v1.1.19

- 优化预览、剪贴板捕获和闲置资源回收；详细实现与验证范围见 [性能优化记录](docs/performance-optimization-2026-12-17.md)。

### v1.1.18

- 文件搜索结果和详情标题按文件类型显示图标，结合颜色、形状和扩展名标签区分 LOG/XLOG、JSON、Office、图片、音视频等格式。
- 修复图片记录的文字列、标题和来源信息未与文本记录对齐的问题。
- 修复普通复制文本被识别为 HTML 的问题，保留真正的富文本格式。

### v1.1.17

新增 P0–P3 效率与隐私功能，详见 [实现说明](docs/productivity-p0-p3.md)。本次源码仍需原生目标应用与跨设备场景验收。

### v1.1.15

以下是当前版本的能力概览，包含已有能力和本次新增功能：

- 文本、图片、文件列表捕获和回写；已有 HTML 记录保留格式回写或以纯文本粘贴
- 游标分页、虚拟列表、来源信息展示、批量管理和拼接粘贴
- 图片容量管理、ZIP 流式备份及旧版 JSON 备份恢复
- 托盘、快捷键、自启动、主题、更新检查和运行日志
- Everything 文件搜索页、目录及文件分类筛选、分页排序和本地内容预览
- 页面优化：折叠文件信息、独立预览、可调分栏、紧凑列表、图片/PDF 放大查看、设置分组和失败恢复
- 新增跟随 Windows 系统主题，并支持系统主题变化后自动更新
- 版本信息、自动检查更新和手动检查更新统一放在「设置 → 诊断与关于」
- 文件搜索增加独立全局快捷键，两个工作区统一页头、搜索框和内容起点；设置备注改为悬停与键盘提示
- 常规设置提供 Everything 程序路径配置，支持手动输入、选择程序和恢复自动检测
- 快捷键支持 Alt+Space 和 Ctrl 双击；修复 Alt+Space 录入时的 Windows 系统菜单拦截，以及文件搜索快捷键按 Enter 保存时目标错误

### v1.0.7 (2026-06-25)
- 🔒 修复 4 个关键安全漏洞
- ✨ 智能 ESC 键处理和窗口失焦自动隐藏
- 🎨 修复图片/时间戳重叠和拖拽排序问题
- 📝 详见 [docs/RELEASE_v1.0.7.md](docs/RELEASE_v1.0.7.md)

### v1.0.6
- ✨ 拖拽排序和导航过滤器配置
- 🐛 修复时间戳显示和数据丢失问题

早期版本记录见 [CHANGELOG.md](CHANGELOG.md)；该文件尚未完整覆盖当前版本，实际发布记录请查看 [GitHub Releases](https://github.com/qianduoduo184/super-clipboard/releases)。

## 隐私说明摘要

应用默认开启记录，捕获当前支持的文本、图片和文件列表，并跳过带有 Windows 历史排除标记的内容。历史数据保存在本机应用数据目录，实际路径可在设置页查看。

**重要说明**：
- ✅ 默认本地存储；仅主动触发同步时传输允许的加密文本
- ✅ 不收集个人信息和使用统计
- ✅ 可暂停记录，设置最大历史条数和保留天数；当前默认最多 10,000 条、保留 30 天
- 📦 文件列表仅保存路径；导出备份不包含路径指向的实际文件
- ⚠️ 剪贴板可能包含密码、密钥、文档片段等敏感数据
- 📖 正式使用前应阅读 [隐私说明](docs/privacy.md) 并按需要调整记录策略

## 许可证

当前仓库尚未声明开源许可证，也未提供 LICENSE 文件。

## 致谢

- [Tauri](https://tauri.app/) - 跨平台应用框架
- [React](https://react.dev/) - UI 框架
- [rusqlite](https://github.com/rusqlite/rusqlite) - SQLite Rust 绑定
- [lucide-react](https://lucide.dev/) - 图标库

## 联系方式

- **Issues**: [GitHub Issues](https://github.com/qianduoduo184/super-clipboard/issues)
- **Discussions**: [GitHub Discussions](https://github.com/qianduoduo184/super-clipboard/discussions)

---

**⚡ 高效剪贴板管理，从 super-clipboard 开始**

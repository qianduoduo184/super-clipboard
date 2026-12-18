# Windows 打包说明

super-clipboard 使用 Tauri 2 打包 Windows 桌面应用。

## 前置要求

- Node.js 22 或兼容版本。
- Rust stable 工具链，包含 `cargo` 和 `rustc`。
- Microsoft Visual Studio Build Tools，安装 C++ 桌面开发组件。
- WebView2 Runtime。

## 本地构建

```powershell
npm install
npm run build
npm run tauri build
```

## 验证清单

- 应用可以启动主窗口。
- 托盘图标可以显示窗口和退出。
- `Ctrl+Shift+V` 可以呼出窗口。
- 复制文本、HTML、图片、文件列表后能进入历史记录。
- 设置页可以暂停/恢复记录。
- 清空历史后 SQLite 记录和未引用 blob 文件被清理。

## 输出物

Tauri 默认输出目录位于：

```text
src-tauri/target/release/bundle/
```

具体安装包格式由 `src-tauri/tauri.conf.json` 的 `bundle.targets` 决定。

## 中文安装器与选项记忆

NSIS 配置仅启用 `SimpChinese`，使用与当前 Tauri CLI 2.0.0 匹配的官方模板，并独立补充完成页选项记忆。模板来源、许可和升级要求见 [NSIS 说明](../src-tauri/nsis/README.md)。

首次安装默认勾选「创建桌面快捷方式」和「安装后运行」。点击完成后，偏好保存在 `HKCU\Software\app.superclipboard.desktop\InstallerPreferences`，下次安装回填。静默/被动安装遵循已有桌面快捷方式偏好，不自动运行；`/NS`、`/UPDATE` 不覆盖交互偏好。

验证时应使用隔离 Windows 环境，依次检查首次安装、取消两项后覆盖安装、重新勾选、取消安装、`/S`、`/P`、`/NS`、`/UPDATE` 与卸载。此验证不应覆盖开发机当前安装或删除用户历史数据。

2026-12-18 已通过完整 release 应用及 NSIS 安装包构建；本地验证包关闭更新产物生成，未签名、未发布。安装器交互的完整实机验收仍列入 TODO。

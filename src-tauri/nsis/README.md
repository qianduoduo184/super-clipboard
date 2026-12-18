# NSIS 安装模板

`installer.nsi` 基于当前锁定的 Tauri CLI **2.0.0** 官方默认模板，采用其 MIT / Apache-2.0 许可，MIT 声明保存在 `TAURI-LICENSE-MIT`；它是通用第三方依赖，不是竞品实现。项目仅增加完成页选项记忆，保留 WebView2、更新、静默安装、进程检测、安装上下文与卸载行为。

配置仅提供 `SimpChinese`，无需语言选择页。完成页的「创建桌面快捷方式」和「安装后运行」在首次安装时默认勾选，点击完成后写入 `HKCU\Software\app.superclipboard.desktop\InstallerPreferences`，后续安装回填。偏好不随升级中的旧版卸载清除。

静默/被动安装遵循已有的桌面快捷方式偏好，不启动应用；`/NS` 与 `/UPDATE` 保留原模板的优先级，不覆盖交互选择。取消安装不会写入新偏好。

升级 `@tauri-apps/cli` 时，应对照新版本官方模板更新本文件，并重新验证普通安装、覆盖安装、卸载、`/S`、`/P`、`/NS`、`/UPDATE` 和 WebView2。

安装包将模板的 MIT 声明分发到应用目录下的 `licenses/TAURI-NSIS-MIT.txt`。

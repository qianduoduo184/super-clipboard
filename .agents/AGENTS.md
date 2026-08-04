# Super-Clipboard Project Execution & Auto-Approval Policy

本规则文件定义了当前项目（super-clipboard）的高危黑名单、安全自动审批策略以及开发规范。

---

## 1. 🔴 高危命令黑名单 (High-Risk Command Blacklist - 必须人工审批)

**以下命令被列入高危黑名单，绝不自动放行，必须向用户明确提示风险并等待人工手动审批：**

### ❌ 破坏性文件与目录删除
- Bash / Shell: `rm -rf`, `rm -r`, `rm -f`, `rmdir /s`
- PowerShell / Cmd: `Remove-Item -Recurse -Force`, `Remove-Item -r -f`, `del /f /s /q`
- Git 强清工作区：`git clean -fdx`, `git clean -ffdx`

### ❌ 破坏性 Git 版本库重置与强推
- 强制重置：`git reset --hard`
- 强制覆盖远端：`git push --force`, `git push -f`, `git push --force-with-lease`
- 全局丢弃改动：`git checkout -- .`, `git restore .`

### ❌ 敏感发布与系统全局修改
- 公开包发布：`npm publish`, `cargo publish`
- 环境变量 / 注册表 / 磁盘修改命令

---

## 2. 🟢 安全命令白名单 (Safe Command Whitelist - 自动放行)

对于以下符合安全条件、非破坏性的开发与验证命令，Agent 自动放行执行：

- **前端构建与测试**：`npm run ci:frontend`, `npm test`, `npm run build`, `npx tsc`
- **Rust 后端构建与测试**：`cargo test`, `cargo check`, `cargo build`
- **Git 常规操作**：
  - 查询类：`git status`, `git log`, `git diff`, `git branch`, `git tag`
  - 正常提交与同步：`git add`, `git commit`, `git stash`, `git stash pop`, `git pull`, `git pull --rebase`, `git push origin main`

---

## 3. 🧩 架构协同与代码修改规范 (Architectural & Coding Guidelines)

- **三步式后端能力集成（3-Step Integration Pattern）**：
  在扩展包含后端/原生能力的新功能时，严格遵循：
  1. 在 `src-tauri/src/commands.rs` 定义强类型函数。
  2. 在 `src-tauri/src/main.rs` 的 `generate_handler![...]` 完成注册。
  3. 在 `src/features/history/api.ts` 暴露封装好的 Promise 接口。

- **纯逻辑与类型分离**：
  - `src/lib/*.js`（Vanilla JS）处理纯计算逻辑，配对同名 `.d.ts`（类型声明）与 `.test.js`（Node 原生单测）。

- **隐式契约与降级保护（Graceful Degradation）**：
  - 保持 UI 优雅降级，当后端连接不可用时自动切换为 `seedItems` 演示模式。
  - 全局快捷键更新必须调用专有的 `set_global_shortcut` 命令，不得混入常规 `update_settings` 中。

- **版本同步原子性（Atomic Version Synchronization）**：
  - 发版时确保 `package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 三个文件版本号一致。

---

## 4. 🧪 验证驱动开发 Protocol (Verification-First Protocol)

- **无验证无结论**：任何改动完成后必须运行 `npm run ci:frontend` 和 `cargo test`。未取得控制台全绿通过结果前，严禁宣称任务完成。
- **排错诊断原则**：遇报错首先查阅未截断日志全文，严禁通过注释测试用例、掩盖异常或返回假 fallback 数据来掩盖问题。

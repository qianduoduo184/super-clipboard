//! A remembered external window is a capability, not a suggestion to paste anywhere.
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use std::sync::{Mutex, OnceLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PasteRule {
    pub app: String,
    pub chord: String,
    pub settle_ms: u64,
    pub release_ms: u64,
    pub read_ms: u64,
}
impl Default for PasteRule {
    fn default() -> Self {
        Self {
            app: String::new(),
            chord: "Ctrl+V".into(),
            settle_ms: 40,
            release_ms: 800,
            read_ms: 0,
        }
    }
}
impl PasteRule {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            matches!(
                self.chord.as_str(),
                "Ctrl+V" | "Ctrl+Shift+V" | "Shift+Insert"
            ),
            "不支持的粘贴组合键"
        );
        ensure!(
            self.settle_ms <= 2000 && self.release_ms <= 5000 && self.read_ms <= 2000,
            "粘贴延迟超出范围"
        );
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target {
    window: usize,
    pid: u32,
}
#[derive(Default)]
struct Targets {
    latest: Option<Target>,
    remembered: Option<Target>,
}
static TARGETS: OnceLock<Mutex<Targets>> = OnceLock::new();
fn targets() -> &'static Mutex<Targets> {
    TARGETS.get_or_init(|| Mutex::new(Targets::default()))
}

fn validate(
    target: Target,
    live_pid: Option<u32>,
    foreground: Option<Target>,
    own_pid: u32,
) -> Result<()> {
    ensure!(
        target.pid != own_pid && live_pid == Some(target.pid),
        "粘贴目标已关闭或被替换，请重新唤起面板"
    );
    if let Some(current) = foreground {
        ensure!(
            current == target || current.pid == own_pid,
            "前台应用已变化，已取消粘贴"
        );
    }
    Ok(())
}

#[cfg(windows)]
mod native {
    use super::*;
    use windows_sys::Win32::{
        Foundation::*,
        System::Threading::*,
        UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    };
    fn identity(hwnd: HWND) -> Option<Target> {
        if hwnd.is_null() || unsafe { IsWindow(hwnd) } == 0 {
            return None;
        }
        let mut class = [0u16; 128];
        let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), 128) };
        let class = String::from_utf16_lossy(&class[..len.max(0) as usize]);
        if matches!(
            class.as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Progman" | "WorkerW" | "#32768"
        ) {
            return None;
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
        }
        (pid != 0).then_some(Target {
            window: hwnd as usize,
            pid,
        })
    }
    fn foreground() -> Option<Target> {
        identity(unsafe { GetForegroundWindow() })
    }
    unsafe extern "system" fn changed(
        _: HWINEVENTHOOK,
        _: u32,
        hwnd: HWND,
        _: i32,
        _: i32,
        _: u32,
        _: u32,
    ) {
        if let Some(t) = identity(hwnd).filter(|t| t.pid != GetCurrentProcessId()) {
            if let Ok(mut state) = targets().lock() {
                state.latest = Some(t);
            }
        }
    }
    pub struct ForegroundTracker {
        thread_id: u32,
    }
    impl Drop for ForegroundTracker {
        fn drop(&mut self) {
            unsafe {
                PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
            }
        }
    }
    pub fn start() -> Result<ForegroundTracker> {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("paste-foreground".into())
            .spawn(move || unsafe {
                let mut initial: MSG = std::mem::zeroed();
                PeekMessageW(&mut initial, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let hook = SetWinEventHook(
                    EVENT_SYSTEM_FOREGROUND,
                    EVENT_SYSTEM_FOREGROUND,
                    std::ptr::null_mut(),
                    Some(changed),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if hook.is_null() {
                    let _ = tx.send(0);
                    return;
                }
                remember();
                let _ = tx.send(GetCurrentThreadId());
                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    DispatchMessageW(&msg);
                }
                UnhookWinEvent(hook);
            })?;
        let thread_id = rx.recv()?;
        ensure!(thread_id != 0, "无法监听粘贴目标");
        Ok(ForegroundTracker { thread_id })
    }
    pub fn remember() {
        if let Ok(mut state) = targets().lock() {
            if let Some(t) = foreground().filter(|t| t.pid != unsafe { GetCurrentProcessId() }) {
                state.latest = Some(t);
            }
            state.remembered = state.latest;
        }
    }
    pub struct Prepared {
        target: Target,
        rule: PasteRule,
    }
    impl Prepared {
        pub fn send(self) -> Result<()> {
            std::thread::sleep(std::time::Duration::from_millis(self.rule.read_ms));
            self.check()?;
            let keys: Vec<u16> = match self.rule.chord.as_str() {
                "Ctrl+Shift+V" => vec![VK_CONTROL, VK_SHIFT, VK_V],
                "Shift+Insert" => vec![VK_SHIFT, VK_INSERT],
                _ => vec![VK_CONTROL, VK_V],
            };
            let mut input = Vec::new();
            for (&vk, up) in keys
                .iter()
                .map(|k| (k, false))
                .chain(keys.iter().rev().map(|k| (k, true)))
            {
                input.push(INPUT {
                    r#type: INPUT_KEYBOARD,
                    Anonymous: INPUT_0 {
                        ki: KEYBDINPUT {
                            wVk: vk,
                            wScan: 0,
                            dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                });
            }
            let sent = unsafe {
                SendInput(
                    input.len() as u32,
                    input.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                )
            };
            if sent != input.len() as u32 {
                // Always release our synthetic modifiers after partial injection.
                let releases: Vec<_> = input.into_iter().rev().take(keys.len()).collect();
                unsafe {
                    SendInput(
                        releases.len() as u32,
                        releases.as_ptr(),
                        std::mem::size_of::<INPUT>() as i32,
                    );
                }
                bail!("系统拒绝发送粘贴按键（目标可能以管理员权限运行）");
            }
            Ok(())
        }
        fn check(&self) -> Result<()> {
            validate(
                self.target,
                identity(self.target.window as HWND).map(|t| t.pid),
                foreground(),
                unsafe { GetCurrentProcessId() },
            )?;
            ensure!(
                foreground() == Some(self.target),
                "目标未获得焦点，已取消粘贴"
            );
            Ok(())
        }
    }
    pub fn prepare(rules: &[PasteRule]) -> Result<Prepared> {
        let target = targets()
            .lock()
            .map_err(|_| anyhow::anyhow!("目标锁不可用"))?
            .remembered
            .ok_or_else(|| anyhow::anyhow!("未记录粘贴目标，请从目标应用重新唤起面板"))?;
        validate(
            target,
            identity(target.window as HWND).map(|t| t.pid),
            foreground(),
            unsafe { GetCurrentProcessId() },
        )?;
        let app = process_name(target.pid);
        let rule = rules
            .iter()
            .find(|r| r.app.eq_ignore_ascii_case(&app))
            .cloned()
            .unwrap_or_default();
        rule.validate()?;
        if foreground() != Some(target) {
            ensure!(
                unsafe { SetForegroundWindow(target.window as HWND) } != 0,
                "无法恢复目标焦点"
            );
        }
        let start = std::time::Instant::now();
        while [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            .any(|&key| unsafe { GetAsyncKeyState(key as i32) } < 0)
        {
            ensure!(
                start.elapsed().as_millis() < rule.release_ms as u128,
                "请释放修饰键后重试粘贴"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        std::thread::sleep(std::time::Duration::from_millis(rule.settle_ms));
        let prepared = Prepared { target, rule };
        prepared.check()?;
        Ok(prepared)
    }
    fn process_name(pid: u32) -> String {
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return String::new();
            }
            let mut buf = vec![0u16; 32768];
            let mut size = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut size);
            CloseHandle(handle);
            if ok == 0 {
                return String::new();
            }
            std::path::Path::new(&String::from_utf16_lossy(&buf[..size as usize]))
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into()
        }
    }
}
#[cfg(windows)]
pub use native::*;
#[cfg(not(windows))]
pub fn remember() {}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_dead_recycled_and_changed_targets() {
        let target = Target { window: 1, pid: 2 };
        assert!(validate(target, None, Some(target), 9).is_err());
        assert!(validate(target, Some(3), Some(target), 9).is_err());
        assert!(validate(target, Some(2), Some(Target { window: 5, pid: 3 }), 9).is_err());
        assert!(validate(target, Some(2), Some(Target { window: 6, pid: 9 }), 9).is_ok());
    }
    #[test]
    fn rejects_unbounded_rules() {
        assert!(PasteRule {
            settle_ms: 9000,
            ..PasteRule::default()
        }
        .validate()
        .is_err());
    }
}

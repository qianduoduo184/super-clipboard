use std::cell::RefCell;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_SHIFT, VK_LSHIFT,
    VK_RSHIFT, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, PeekMessageW,
    PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
    LLKHF_ALTDOWN, LLKHF_INJECTED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL,
    WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, SetTimer, KillTimer,
};

use super::gesture::CtrlDoubleTap;
use super::{activate, ShortcutTarget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NativeShortcut { AltSpace, DoubleCtrl }

#[derive(Clone, Copy, Default)]
struct Registry {
    alt_space: Option<ShortcutTarget>,
    double_ctrl: Option<ShortcutTarget>,
    capture: Option<(ShortcutTarget, usize)>,
    generation: u64,
}

impl Registry {
    fn slot(&mut self, kind: NativeShortcut) -> &mut Option<ShortcutTarget> {
        match kind {
            NativeShortcut::AltSpace => &mut self.alt_space,
            NativeShortcut::DoubleCtrl => &mut self.double_ctrl,
        }
    }

    fn foreground_capture(&self) -> Option<ShortcutTarget> {
        self.capture.filter(|(_, hwnd)| unsafe { GetForegroundWindow() as usize == *hwnd })
            .map(|(target, _)| target)
    }
}

enum Action {
    Activate(ShortcutTarget, NativeShortcut),
    Capture(ShortcutTarget, &'static str),
    #[cfg(test)]
    HookLost,
}

#[derive(Clone, serde::Serialize)]
struct CaptureEvent<'a> { target: ShortcutTarget, shortcut: &'a str }

struct HookContext {
    registry: Arc<Mutex<Registry>>,
    snapshot: Registry,
    events: mpsc::Sender<Action>,
    tracker: CtrlDoubleTap,
    swallowed_space: bool,
    last_event: Instant,
    generation: u64,
    last_capture: Option<ShortcutTarget>,
}

thread_local! {
    static CONTEXT: RefCell<Option<HookContext>> = const { RefCell::new(None) };
}

/// The hook only tracks input and queues actions. Window/IPC work happens outside it.
pub struct NativeShortcuts {
    registry: Arc<Mutex<Registry>>,
    thread_id: u32,
}

impl NativeShortcuts {
    pub fn start(app: AppHandle) -> anyhow::Result<Self> {
        let registry = Arc::new(Mutex::new(Registry::default()));
        let (events, receiver) = mpsc::channel();
        let worker_registry = registry.clone();
        std::thread::Builder::new().name("shortcut-actions".into()).spawn(move || {
            for action in receiver {
                // Discard queued actions if recording/registration changed meanwhile.
                let allowed = worker_registry.lock().map(|mut state| match &action {
                    Action::Activate(target, kind) => state.foreground_capture().is_none()
                        && *state.slot(*kind) == Some(*target),
                    Action::Capture(target, _) => state.foreground_capture() == Some(*target),
                    #[cfg(test)]
                    Action::HookLost => false,
                }).unwrap_or(false);
                if !allowed { continue; }
                match action {
                    Action::Activate(target, _) => activate(&app, target),
                    Action::Capture(target, shortcut) => {
                        let _ = app.emit("shortcut-captured", CaptureEvent { target, shortcut });
                    }
                    #[cfg(test)]
                    Action::HookLost => {},
                }
            }
        })?;
        let thread_id = start_keyboard_listener(registry.clone(), events)?;
        crate::diagnostics::info(format!("shortcuts: native keyboard hook ready thread_id={thread_id}"));
        Ok(Self { registry, thread_id })
    }

    pub(super) fn register(&self, kind: NativeShortcut, target: ShortcutTarget) -> anyhow::Result<()> {
        let mut state = self.registry.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let slot = state.slot(kind);
        if slot.is_some() { anyhow::bail!("快捷键已注册"); }
        *slot = Some(target);
        state.generation += 1;
        Ok(())
    }

    pub(super) fn unregister(&self, kind: NativeShortcut, target: ShortcutTarget) -> anyhow::Result<()> {
        let mut state = self.registry.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        let slot = state.slot(kind);
        if *slot != Some(target) { anyhow::bail!("快捷键未注册"); }
        *slot = None;
        state.generation += 1;
        Ok(())
    }

    pub fn set_capture(&self, target: Option<ShortcutTarget>, app: &AppHandle) -> anyhow::Result<()> {
        let capture = target.map(|target| -> anyhow::Result<_> {
            let window = app.get_webview_window("main").ok_or_else(|| anyhow::anyhow!("主窗口不可用"))?;
            Ok((target, window.hwnd()?.0 as usize))
        }).transpose()?;
        let mut state = self.registry.lock().map_err(|e| anyhow::anyhow!("{e}"))?;
        state.capture = capture;
        state.generation += 1;
        Ok(())
    }

    pub(super) fn capture_registered(&self, app: &AppHandle, shortcut: &str) -> bool {
        let target = self.registry.lock().ok().and_then(|state| state.foreground_capture());
        if let Some(target) = target {
            let _ = app.emit("shortcut-captured", CaptureEvent { target, shortcut });
            return true;
        }
        false
    }
}

impl Drop for NativeShortcuts {
    fn drop(&mut self) {
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0); }
    }
}

fn start_keyboard_listener(registry: Arc<Mutex<Registry>>, events: mpsc::Sender<Action>) -> anyhow::Result<u32> {
    let (ready, result) = mpsc::sync_channel(1);
    std::thread::Builder::new().name("shortcut-keyboard".into()).spawn(move || unsafe {
        let mut message: MSG = std::mem::zeroed();
        PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
        let mut tracker = CtrlDoubleTap::default();
        for key in [VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN] {
            if GetAsyncKeyState(key as i32) < 0 {
                tracker.seed_pressed(key);
            }
        }
        let snapshot = registry.lock().map(|state| *state).unwrap_or_default();
        CONTEXT.with(|context| *context.borrow_mut() = Some(HookContext {
            registry, snapshot, events, tracker, swallowed_space: false, last_event: Instant::now(),
            generation: 0, last_capture: None,
        }));
        let mut hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), GetModuleHandleW(std::ptr::null()), 0);
        let timer = SetTimer(std::ptr::null_mut(), 0, 1000, None);
        // Negative control for the native regression; absent from production.
        #[cfg(test)]
        let refresh_enabled = std::env::var_os("SC_TEST_DISABLE_HOOK_REPAIR").is_none();
        #[cfg(not(test))]
        let refresh_enabled = true;
        if hook.is_null() || timer == 0 {
            let _ = ready.send(Err(std::io::Error::last_os_error()));
        } else {
            if ready.send(Ok(GetCurrentThreadId())).is_ok() {
                while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                    #[cfg(test)]
                    if message.message == TEST_DROP_HOOK {
                        // Deterministically lose this listener's actual Windows hook.
                        // Suspension alone does not reliably make Windows drop it.
                        if !hook.is_null() {
                            assert_ne!(UnhookWindowsHookEx(hook), 0);
                            hook = std::ptr::null_mut();
                        }
                        CONTEXT.with(|context| {
                            if let Some(context) = context.borrow_mut().as_mut() {
                                context.tracker.reset_taps();
                                let _ = context.events.send(Action::HookLost);
                            }
                        });
                        continue;
                    }
                    if message.message == WM_TIMER && message.wParam == timer {
                        CONTEXT.with(|context| {
                            if let Some(context) = context.borrow_mut().as_mut() {
                                // Poll outside LowLevelKeyboardProc, with a grace period
                                // for complete gestures that are still being delivered.
                                context.tracker.reconcile_pressed(message.time as u64, |key| GetAsyncKeyState(key as i32) < 0);
                                if context.last_event.elapsed() > Duration::from_millis(400) {context.tracker.reset_taps();}
                            }
                        });
                        if !refresh_enabled {continue;}
                        // Windows offers no liveness query after silently dropping a
                        // low-level hook. Replace it on this same message-loop thread,
                        // preserving the gesture state and without an input gap.
                        let replacement = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), GetModuleHandleW(std::ptr::null()), 0);
                        if replacement.is_null() {
                            crate::diagnostics::warn("shortcuts: native keyboard hook refresh failed; will retry");
                        } else {
                            if !hook.is_null() && UnhookWindowsHookEx(hook) == 0 {
                                crate::diagnostics::warn("shortcuts: previous keyboard hook could not be unregistered during refresh");
                            }
                            hook = replacement;
                        }
                    } else {DispatchMessageW(&message);}
                }
            }
        }
        if timer != 0 {KillTimer(std::ptr::null_mut(), timer);}
        if !hook.is_null() {UnhookWindowsHookEx(hook);}
        CONTEXT.with(|context| *context.borrow_mut() = None);
    })?;
    Ok(result.recv_timeout(Duration::from_secs(3))??)
}

#[cfg(test)]
const TEST_KEY_MARKER: usize = 0x5343_5445;

#[cfg(test)]
const TEST_DROP_HOOK: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 0x53;

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP) {
        let event = &*(lparam as *const KBDLLHOOKSTRUCT);
        let blocked = CONTEXT.with(|context| {
            let mut context = context.borrow_mut();
            context.as_mut().is_some_and(|context| context.process(event, wparam as u32))
        });
        #[cfg(test)]
        if event.dwExtraInfo == TEST_KEY_MARKER {return 1;}
        if blocked { return 1; }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

impl HookContext {
    fn process(&mut self, event: &KBDLLHOOKSTRUCT, message: u32) -> bool {
        let key = event.vkCode as u16;
        let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
        self.last_event = Instant::now();
        if let Ok(state) = self.registry.try_lock() {
            self.snapshot = *state;
        }
        let state = self.snapshot;
        let capture = state.foreground_capture();
        if self.generation != state.generation || self.last_capture != capture {
            self.tracker.reset_taps();
            self.generation = state.generation;
            self.last_capture = capture;
        }
        let repeated = self.tracker.is_pressed(key);
        let double_ctrl = self.tracker.update(key, down, event.time as u64);
        // Remote-control and accessibility keyboards can mark their Ctrl input as
        // injected. Track complete taps as usual; Ctrl+C/V still cancels the
        // gesture through the non-Ctrl key, so our paste injection cannot open it.
        let exact_alt_space = key == VK_SPACE && event.flags & LLKHF_INJECTED == 0 && event.flags & LLKHF_ALTDOWN != 0
            && ![VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN]
                .iter().any(|key| self.tracker.is_pressed(*key));
        if down && exact_alt_space && (capture.is_some() || state.alt_space.is_some()) {
            if !repeated {
                let action = capture.map(|target| Action::Capture(target, "Alt+Space"))
                    .or_else(|| state.alt_space.map(|target| Action::Activate(target, NativeShortcut::AltSpace)));
                if let Some(action) = action { let _ = self.events.send(action); }
            }
            self.swallowed_space = true;
            return true;
        }
        if key == VK_SPACE && !down && self.swallowed_space {
            self.swallowed_space = false;
            return true;
        }
        if double_ctrl {
            let action = capture.map(|target| Action::Capture(target, "Ctrl+Ctrl"))
                .or_else(|| state.double_ctrl.map(|target| Action::Activate(target, NativeShortcut::DoubleCtrl)));
            if let Some(action) = action { let _ = self.events.send(action); }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "real Windows input and deliberate removal of this test's own hook; run separately"]
    fn native_double_ctrl_recovers_after_hook_loss() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput};
        struct Listener(u32);
        impl Drop for Listener {
            fn drop(&mut self) {unsafe {PostThreadMessageW(self.0, WM_QUIT, 0, 0);}}
        }
        fn press(taps: usize) {
            let inputs: Vec<_> = (0..taps).flat_map(|_| [0, KEYEVENTF_KEYUP]).map(|flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {ki: KEYBDINPUT {wVk: VK_LCONTROL, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: TEST_KEY_MARKER}},
            }).collect();
            assert_eq!(unsafe {SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32)}, inputs.len() as u32);
        }
        assert!(![VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN, VK_RWIN].into_iter().any(|key| unsafe {GetAsyncKeyState(key as i32) < 0}), "release modifiers before native input regression");
        let registry = Arc::new(Mutex::new(Registry {double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()}));
        let (events, receiver) = mpsc::channel();
        let listener = Listener(start_keyboard_listener(registry, events).unwrap());
        press(2);
        assert!(matches!(receiver.recv_timeout(Duration::from_secs(3)), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))), "baseline native Ctrl double tap must arrive");
        std::thread::sleep(Duration::from_millis(950));
        press(1);
        std::thread::sleep(Duration::from_millis(80));
        press(1);
        assert!(matches!(receiver.recv_timeout(Duration::from_secs(3)), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))), "hook replacement must preserve a Ctrl gesture in progress");
        for _ in 0..3 {
            assert_ne!(unsafe {PostThreadMessageW(listener.0, TEST_DROP_HOOK, 0, 0)}, 0);
            assert!(matches!(receiver.recv_timeout(Duration::from_secs(3)), Ok(Action::HookLost)), "the test must acknowledge removal of its live hook");
            std::thread::sleep(Duration::from_millis(1200));
            press(2);
            assert!(matches!(receiver.recv_timeout(Duration::from_secs(4)), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))), "after actual hook loss, subsequent native double Ctrl must recover");
        }
    }

    fn context(registry: Registry) -> (HookContext, mpsc::Receiver<Action>) {
        let (events, receiver) = mpsc::channel();
        (HookContext {
            registry: Arc::new(Mutex::new(registry)), snapshot: registry, events,
            tracker: CtrlDoubleTap::default(), swallowed_space: false,
            last_event: Instant::now(), generation: 0, last_capture: None,
        }, receiver)
    }

    fn event(key: u16, flags: u32) -> KBDLLHOOKSTRUCT {
        KBDLLHOOKSTRUCT { vkCode: key as u32, scanCode: 0, flags, time: 0, dwExtraInfo: 0 }
    }

    #[test]
    fn stale_system_key_must_not_permanently_disable_native_double_ctrl() {
        let (mut context, receiver) = context(Registry {double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()});
        context.tracker.seed_pressed(0x85); // A logical F22 state without ongoing input.
        for (time, message) in [(1000, WM_KEYDOWN), (1050, WM_KEYUP), (1150, WM_KEYDOWN), (1200, WM_KEYUP)] {
            let mut input = event(VK_LCONTROL, 0);
            input.time = time;
            context.process(&input, message);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))), "a stale global F22 state must not disable native Ctrl double tap");
    }

    #[test]
    fn native_ctrl_uses_event_time_when_callback_delivery_is_delayed() {
        let (mut context, receiver) = context(Registry {double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()});
        for (time, message) in [(1000, WM_KEYDOWN), (1050, WM_KEYUP), (1150, WM_KEYDOWN), (1200, WM_KEYUP)] {
            if message == WM_KEYUP {std::thread::sleep(Duration::from_millis(300));}
            let mut input = event(VK_LCONTROL, 0);
            input.time = time;
            context.process(&input, message);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))), "short physical taps remain short when their callbacks are delayed");
    }

    #[test]
    fn native_callback_does_not_wait_for_a_busy_registry() {
        let (mut context, receiver) = context(Registry {double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()});
        let registry = context.registry.clone();
        let guard = registry.lock().unwrap();
        let (done, completed) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            for _ in 0..2 {
                context.process(&event(VK_LCONTROL, 0), WM_KEYDOWN);
                context.process(&event(VK_LCONTROL, 0), WM_KEYUP);
            }
            done.send(()).unwrap();
        });
        let responsive = completed.recv_timeout(Duration::from_millis(100)).is_ok();
        drop(guard);
        worker.join().unwrap();
        assert!(responsive, "a shortcut registry lock must not stall Windows' keyboard hook");
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))));
    }

    #[test]
    fn windows_hook_consumes_alt_space_before_the_system_menu_and_dispatches_once() {
        let (hook_context, receiver) = context(Registry {
            alt_space: Some(ShortcutTarget::Files), ..Registry::default()
        });
        CONTEXT.with(|context| *context.borrow_mut() = Some(hook_context));
        let down = event(VK_SPACE, LLKHF_ALTDOWN);
        let up = event(VK_SPACE, 0);
        unsafe {
            assert_eq!(keyboard_hook(0, WM_SYSKEYDOWN as usize, &down as *const _ as isize), 1);
            assert_eq!(keyboard_hook(0, WM_SYSKEYDOWN as usize, &down as *const _ as isize), 1);
            assert_eq!(keyboard_hook(0, WM_KEYUP as usize, &up as *const _ as isize), 1);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(ShortcutTarget::Files, NativeShortcut::AltSpace))));
        assert!(receiver.try_recv().is_err());
        CONTEXT.with(|context| *context.borrow_mut() = None);
    }

    #[test]
    fn recording_captures_alt_space_without_activating_the_registered_workspace() {
        let (mut context, receiver) = context(Registry {
            alt_space: Some(ShortcutTarget::Files),
            capture: Some((ShortcutTarget::Clipboard, unsafe { GetForegroundWindow() as usize })),
            ..Registry::default()
        });
        assert!(context.process(&event(VK_SPACE, LLKHF_ALTDOWN), WM_SYSKEYDOWN));
        assert!(matches!(receiver.try_recv(), Ok(Action::Capture(ShortcutTarget::Clipboard, "Alt+Space"))));
    }

    #[test]
    fn unregistered_modified_or_injected_alt_space_is_forwarded() {
        let (mut context, receiver) = context(Registry::default());
        assert!(!context.process(&event(VK_SPACE, LLKHF_ALTDOWN), WM_SYSKEYDOWN));
        assert!(receiver.try_recv().is_err());
        let (mut context, receiver) = self::context(Registry {
            alt_space: Some(ShortcutTarget::Files), ..Registry::default()
        });
        assert!(!context.process(&event(VK_SPACE, LLKHF_ALTDOWN | LLKHF_INJECTED), WM_SYSKEYDOWN));
        assert!(!context.process(&event(VK_LSHIFT, 0), WM_KEYDOWN));
        assert!(!context.process(&event(VK_SPACE, LLKHF_ALTDOWN), WM_SYSKEYDOWN));
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn double_ctrl_dispatches_to_the_registered_workspace_and_capture_takes_priority() {
        for capture_target in [None, Some(ShortcutTarget::Clipboard)] {
            let (mut context, receiver) = context(Registry {
                double_ctrl: Some(ShortcutTarget::Files),
                capture: capture_target.map(|target| (target, unsafe { GetForegroundWindow() as usize })),
                ..Registry::default()
            });
            for _ in 0..2 {
                assert!(!context.process(&event(VK_LCONTROL, 0), WM_KEYDOWN));
                assert!(!context.process(&event(VK_LCONTROL, 0), WM_KEYUP));
            }
            match (capture_target, receiver.try_recv().unwrap()) {
                (None, Action::Activate(ShortcutTarget::Files, NativeShortcut::DoubleCtrl))
                | (Some(ShortcutTarget::Clipboard), Action::Capture(ShortcutTarget::Clipboard, "Ctrl+Ctrl")) => {},
                _ => panic!("shortcut dispatched to the wrong workspace"),
            }
            assert!(receiver.try_recv().is_err());
        }
    }

    #[test]
    fn changing_registration_resets_a_pending_ctrl_gesture() {
        let (mut context, receiver) = context(Registry::default());
        context.process(&event(VK_LCONTROL, 0), WM_KEYDOWN);
        context.process(&event(VK_LCONTROL, 0), WM_KEYUP);
        {
            let mut state = context.registry.lock().unwrap();
            state.double_ctrl = Some(ShortcutTarget::Files);
            state.generation += 1;
        }
        context.process(&event(VK_LCONTROL, 0), WM_KEYDOWN);
        context.process(&event(VK_LCONTROL, 0), WM_KEYUP);
        assert!(receiver.try_recv().is_err());
    }

    #[test]
    fn remote_input_ctrl_double_tap_activates_but_injected_copy_does_not() {
        let (mut context, receiver) = context(Registry {
            double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()
        });
        for _ in 0..2 {
            context.process(&event(VK_LCONTROL, LLKHF_INJECTED), WM_KEYDOWN);
            context.process(&event(VK_LCONTROL, LLKHF_INJECTED), WM_KEYUP);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(ShortcutTarget::Clipboard, NativeShortcut::DoubleCtrl))), "two complete injected Ctrl taps must work with remote keyboard input");
        context.process(&event(VK_LCONTROL, LLKHF_INJECTED), WM_KEYDOWN);
        context.process(&event(0x43, LLKHF_INJECTED), WM_KEYDOWN);
        context.process(&event(0x43, LLKHF_INJECTED), WM_KEYUP);
        context.process(&event(VK_LCONTROL, LLKHF_INJECTED), WM_KEYUP);
        context.process(&event(VK_LCONTROL, LLKHF_INJECTED), WM_KEYDOWN);
        context.process(&event(VK_LCONTROL, LLKHF_INJECTED), WM_KEYUP);
        assert!(receiver.try_recv().is_err(), "Ctrl+C followed by one Ctrl tap is not a double tap");
    }

    #[test]
    fn released_key_with_missing_keyup_must_not_disable_double_ctrl_forever() {
        let (mut context, receiver) = context(Registry {
            double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()
        });
        // A keyup can be missed across desktop switches or another hook consuming it.
        // V is physically up, but the tracker still contains the old keydown.
        context.tracker.seed_pressed(0x56);
        for (time, message) in [(1000, WM_KEYDOWN), (1050, WM_KEYUP), (1150, WM_KEYDOWN), (1200, WM_KEYUP)] {
            let mut input = event(VK_LCONTROL, 0);
            input.time = time;
            context.process(&input, message);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(ShortcutTarget::Clipboard, NativeShortcut::DoubleCtrl))),
            "a released stale V must not prevent subsequent double Ctrl activation");
    }

    #[test]
    fn missing_ctrl_keyup_recovers_but_physically_held_keys_and_repeat_still_block() {
        let (mut context, receiver) = context(Registry {
            double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()
        });
        context.process(&event(VK_LCONTROL, 0), WM_KEYDOWN);
        context.tracker.reconcile_pressed(1000, |_| false); // The maintenance timer observes Ctrl up.
        for (time, message) in [(1000, WM_KEYDOWN), (1050, WM_KEYUP), (1150, WM_KEYDOWN), (1200, WM_KEYUP)] {
            let mut input = event(VK_LCONTROL, 0);
            input.time = time;
            context.process(&input, message);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))));
        let mut v = event(0x56, 0);
        v.time = 1500;
        context.process(&v, WM_KEYDOWN);
        for (time, message) in [(1510, WM_KEYDOWN), (1550, WM_KEYUP), (1610, WM_KEYDOWN), (1650, WM_KEYUP)] {
            let mut input = event(VK_LCONTROL, 0);
            input.time = time;
            context.process(&input, message);
        }
        assert!(receiver.try_recv().is_err(), "a physically held V still blocks double Ctrl");
        v.time = 1700;
        context.process(&v, WM_KEYUP);
        let mut ctrl = event(VK_LCONTROL, 0);
        ctrl.time = 1800;
        context.process(&ctrl, WM_KEYDOWN);
        for time in 1801..1806 {
            ctrl.time = time;
            context.process(&ctrl, WM_KEYDOWN);
        }
        ctrl.time = 1850;
        context.process(&ctrl, WM_KEYUP);
        assert!(receiver.try_recv().is_err(), "auto-repeat cannot manufacture a second tap");
    }
}

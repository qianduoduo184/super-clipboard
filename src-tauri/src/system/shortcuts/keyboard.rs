use std::cell::RefCell;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_SHIFT, VK_LSHIFT,
    VK_RSHIFT, VK_MENU, VK_LWIN, VK_RWIN, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, PeekMessageW,
    PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, KBDLLHOOKSTRUCT,
    LLKHF_ALTDOWN, LLKHF_INJECTED, MSG, PM_NOREMOVE, WH_KEYBOARD_LL,
    WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use super::gesture::CtrlDoubleTap;
use super::{activate, ShortcutTarget};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NativeShortcut { AltSpace, DoubleCtrl }

#[derive(Default)]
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
}

#[derive(Clone, serde::Serialize)]
struct CaptureEvent<'a> { target: ShortcutTarget, shortcut: &'a str }

struct HookContext {
    registry: Arc<Mutex<Registry>>,
    events: mpsc::Sender<Action>,
    tracker: CtrlDoubleTap,
    swallowed_space: bool,
    started: Instant,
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
                }).unwrap_or(false);
                if !allowed { continue; }
                match action {
                    Action::Activate(target, _) => activate(&app, target),
                    Action::Capture(target, shortcut) => {
                        let _ = app.emit("shortcut-captured", CaptureEvent { target, shortcut });
                    }
                }
            }
        })?;
        let (ready, result) = mpsc::sync_channel(1);
        let hook_registry = registry.clone();
        std::thread::Builder::new().name("shortcut-keyboard".into()).spawn(move || unsafe {
            let mut message: MSG = std::mem::zeroed();
            // Create a message queue before publishing the thread ID for shutdown.
            PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
            let mut tracker = CtrlDoubleTap::default();
            for key in 8..=254u16 {
                if key != VK_CONTROL && key != VK_SHIFT && key != VK_MENU
                    && GetAsyncKeyState(key as i32) < 0 {
                    tracker.seed_pressed(key);
                }
            }
            CONTEXT.with(|context| *context.borrow_mut() = Some(HookContext {
                registry: hook_registry, events, tracker, swallowed_space: false, started: Instant::now(),
                generation: 0, last_capture: None,
            }));
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook), GetModuleHandleW(std::ptr::null()), 0);
            if hook.is_null() {
                let _ = ready.send(Err(std::io::Error::last_os_error()));
            } else {
                if ready.send(Ok(GetCurrentThreadId())).is_ok() {
                    while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                        DispatchMessageW(&message);
                    }
                }
                UnhookWindowsHookEx(hook);
            }
            CONTEXT.with(|context| *context.borrow_mut() = None);
        })?;
        let thread_id = result.recv_timeout(Duration::from_secs(3))??;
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

unsafe extern "system" fn keyboard_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP) {
        let event = &*(lparam as *const KBDLLHOOKSTRUCT);
        let blocked = CONTEXT.with(|context| {
            let mut context = context.borrow_mut();
            context.as_mut().is_some_and(|context| context.process(event, wparam as u32))
        });
        if blocked { return 1; }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}

impl HookContext {
    fn process(&mut self, event: &KBDLLHOOKSTRUCT, message: u32) -> bool {
        self.process_with_key_state(event, message, |key| unsafe { GetAsyncKeyState(key as i32) < 0 })
    }

    fn process_with_key_state(&mut self, event: &KBDLLHOOKSTRUCT, message: u32, is_down: impl FnMut(u16) -> bool) -> bool {
        let key = event.vkCode as u16;
        let down = matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN);
        if down && matches!(key, VK_LCONTROL | VK_RCONTROL) {
            // The asynchronous state still describes the state BEFORE this hook
            // event. A fresh Ctrl down can therefore also clear its missed keyup.
            // Only query keys we already track; keep this callback short.
            self.tracker.reconcile_pressed(is_down);
        }
        let Ok(state) = self.registry.lock() else { return false; };
        let capture = state.foreground_capture();
        if self.generation != state.generation || self.last_capture != capture {
            self.tracker.reset_taps();
            self.generation = state.generation;
            self.last_capture = capture;
        }
        let repeated = self.tracker.is_pressed(key);
        let double_ctrl = self.tracker.update(key, down, self.started.elapsed().as_millis() as u64);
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

    fn context(registry: Registry) -> (HookContext, mpsc::Receiver<Action>) {
        let (events, receiver) = mpsc::channel();
        (HookContext {
            registry: Arc::new(Mutex::new(registry)), events,
            tracker: CtrlDoubleTap::default(), swallowed_space: false,
            started: Instant::now(), generation: 0, last_capture: None,
        }, receiver)
    }

    fn event(key: u16, flags: u32) -> KBDLLHOOKSTRUCT {
        KBDLLHOOKSTRUCT { vkCode: key as u32, scanCode: 0, flags, time: 0, dwExtraInfo: 0 }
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
        for _ in 0..2 {
            context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYDOWN, |_| false);
            context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYUP, |_| false);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(ShortcutTarget::Clipboard, NativeShortcut::DoubleCtrl))),
            "a released stale V must not prevent subsequent double Ctrl activation");
    }

    #[test]
    fn missing_ctrl_keyup_recovers_but_physically_held_keys_and_repeat_still_block() {
        let (mut context, receiver) = context(Registry {
            double_ctrl: Some(ShortcutTarget::Clipboard), ..Registry::default()
        });
        context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYDOWN, |_| false);
        for _ in 0..2 {
            context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYDOWN, |_| false);
            context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYUP, |_| false);
        }
        assert!(matches!(receiver.try_recv(), Ok(Action::Activate(_, NativeShortcut::DoubleCtrl))));
        context.tracker.seed_pressed(0x56);
        for _ in 0..2 {
            context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYDOWN, |key| key == 0x56);
            context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYUP, |key| key == 0x56);
        }
        assert!(receiver.try_recv().is_err(), "a physically held V still blocks double Ctrl");
        context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYDOWN, |_| false);
        for _ in 0..5 {
            context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYDOWN, |key| key == VK_LCONTROL);
        }
        context.process_with_key_state(&event(VK_LCONTROL, 0), WM_KEYUP, |_| false);
        assert!(receiver.try_recv().is_err(), "auto-repeat cannot manufacture a second tap");
    }
}

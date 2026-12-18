use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

mod gesture;
#[cfg(target_os = "windows")]
mod keyboard;
#[cfg(target_os = "windows")]
pub use keyboard::NativeShortcuts;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShortcutTarget { Clipboard, Files }
impl ShortcutTarget {
    pub fn event_name(self) -> &'static str {
        match self { Self::Clipboard => "open-clipboard", Self::Files => "open-file-search" }
    }
}

pub fn ensure_distinct_shortcuts(shortcut: &str, other: &str) -> anyhow::Result<()> {
    if parse_shortcut(shortcut)? == parse_shortcut(other)? {
        anyhow::bail!("剪贴板与文件搜索快捷键不能相同");
    }
    Ok(())
}

fn register_handler(app: &AppHandle, shortcut_text: &str, target: ShortcutTarget) -> anyhow::Result<()> {
    let binding = parse_shortcut(shortcut_text)?;
    if binding == ShortcutBinding::DoubleCtrl {
        #[cfg(target_os = "windows")]
        return native(app)?.register(keyboard::NativeShortcut::DoubleCtrl, target);
        #[cfg(not(target_os = "windows"))]
        anyhow::bail!("Ctrl 双击目前仅支持 Windows");
    }
    let ShortcutBinding::Accelerator(shortcut) = binding else { unreachable!() };
    let alt_space = is_alt_space(&shortcut);
    let handle = app.clone();
    let recorded_shortcut = shortcut_text.to_string();
    app.global_shortcut().on_shortcut(shortcut, move |_app, _shortcut, event| {
        if event.state != ShortcutState::Pressed { return; }
        #[cfg(target_os = "windows")]
        if alt_space || native(&handle).is_ok_and(|state| state.capture_registered(&handle, &recorded_shortcut)) { return; }
        activate(&handle, target);
    })?;
    #[cfg(target_os = "windows")]
    if alt_space {
        // Reserve with RegisterHotKey so another application's ownership is respected.
        // The hook consumes input before Windows opens the system menu and dispatches it.
        if let Err(error) = native(app).and_then(|state| state.register(keyboard::NativeShortcut::AltSpace, target)) {
            let _ = app.global_shortcut().unregister(shortcut);
            return Err(error);
        }
    }
    Ok(())
}

pub(crate) fn activate(app: &AppHandle, target: ShortcutTarget) {
    crate::diagnostics::info(format!("shortcuts: activating {target:?}"));
    if let Some(window) = app.get_webview_window("main") {
        crate::system::paste_target::remember();
        crate::productivity::native::position_main(app, &window);
        if let Err(error) = crate::system::window_lifecycle::show(&window) {
            crate::diagnostics::error(format!("shortcuts: window restore failed target={target:?} error={error}"));
        }
        if let Err(error) = app.emit(target.event_name(), ()) {
            crate::diagnostics::error(format!("shortcuts: workspace event failed target={target:?} error={error}"));
        }
    }
}

#[cfg(target_os = "windows")]
fn native(app: &AppHandle) -> anyhow::Result<tauri::State<'_, NativeShortcuts>> {
    app.try_state::<NativeShortcuts>().ok_or_else(|| anyhow::anyhow!("原生快捷键监听不可用"))
}

fn unregister_handler(app: &AppHandle, text: &str, target: ShortcutTarget) -> anyhow::Result<()> {
    match parse_shortcut(text)? {
        ShortcutBinding::DoubleCtrl => {
            #[cfg(target_os = "windows")]
            native(app)?.unregister(keyboard::NativeShortcut::DoubleCtrl, target)?;
        }
        ShortcutBinding::Accelerator(shortcut) => {
            app.global_shortcut().unregister(shortcut)?;
            #[cfg(target_os = "windows")]
            if is_alt_space(&shortcut) {
                native(app)?.unregister(keyboard::NativeShortcut::AltSpace, target)?;
            }
        }
    }
    Ok(())
}

pub fn register_shortcut(
    app: &AppHandle,
    shortcut_text: &str,
    current_shortcut: Arc<Mutex<Option<String>>>,
    target: ShortcutTarget,
) -> anyhow::Result<()> {
    crate::diagnostics::info(format!("shortcuts: registering {shortcut_text}"));
    register_handler(app, shortcut_text, target)?;
    if let Ok(mut guard) = current_shortcut.lock() {
        *guard = Some(shortcut_text.to_string());
    }
    crate::diagnostics::info(format!("shortcuts: registered target={target:?} binding={shortcut_text}"));
    Ok(())
}

pub fn replace_shortcut(
    app: &AppHandle,
    next_shortcut: &str,
    current_shortcut: Arc<Mutex<Option<String>>>,
    target: ShortcutTarget,
) -> anyhow::Result<()> {
    let mut current = current_shortcut
        .lock()
        .map_err(|error| anyhow::anyhow!("shortcut lock poisoned: {error}"))?;
    replace_shortcut_with(current.as_deref(), next_shortcut,
        |text| register_handler(app, text, target),
        |text| unregister_handler(app, text, target))?;
    *current = Some(next_shortcut.to_string());
    crate::diagnostics::info(format!("shortcuts: replaced target={target:?} binding={next_shortcut}"));
    Ok(())
}

fn replace_shortcut_with(previous: Option<&str>, next: &str, mut register: impl FnMut(&str) -> anyhow::Result<()>, mut unregister: impl FnMut(&str) -> anyhow::Result<()>) -> anyhow::Result<()> {
    validate_shortcut(next)?;
    if previous.map(parse_shortcut).transpose()? == Some(parse_shortcut(next)?) { return Ok(()); }
    // Register first so a conflict cannot discard the working shortcut.
    register(next)?;
    if let Some(previous) = previous {
        if let Err(error) = unregister(previous) {
            let _ = unregister(next);
            return Err(error);
        }
    }
    Ok(())
}

pub fn validate_shortcut(shortcut_text: &str) -> anyhow::Result<()> {
    parse_shortcut(shortcut_text).map(|_| ())
}

#[derive(Debug, PartialEq, Eq)]
enum ShortcutBinding { Accelerator(Shortcut), DoubleCtrl }

fn is_alt_space(shortcut: &Shortcut) -> bool {
    *shortcut == "Alt+Space".parse::<Shortcut>().expect("valid Alt+Space")
}

fn parse_shortcut(shortcut_text: &str) -> anyhow::Result<ShortcutBinding> {
    let parts = shortcut_text
        .split('+')
        .map(str::trim)
        .collect::<Vec<_>>();

    if parts.len() == 2 && parts.iter().all(|part| part.eq_ignore_ascii_case("ctrl") || part.eq_ignore_ascii_case("control")) {
        return Ok(ShortcutBinding::DoubleCtrl);
    }

    let has_modifier = parts.iter().any(|part| matches_modifier(part));
    let keys = parts.iter().filter(|part| !matches_modifier(part)).count();
    let modifiers = parts.iter().filter(|part| matches_modifier(part)).map(|part| {
        match part.to_ascii_lowercase().as_str() {
            "control" | "ctrl" => "ctrl",
            "alt" => "alt",
            "shift" => "shift",
            _ => "meta",
        }
    }).collect::<Vec<_>>();

    if !has_modifier || keys != 1 || parts.iter().any(|part| part.is_empty())
        || modifiers.iter().collect::<std::collections::HashSet<_>>().len() != modifiers.len() {
        return Err(anyhow::anyhow!(
            "快捷键需包含修饰键和一个主键，或使用 Ctrl 双击"
        ));
    }

    Ok(ShortcutBinding::Accelerator(shortcut_text.parse()?))
}

fn matches_modifier(value: &str) -> bool {
    value.eq_ignore_ascii_case("ctrl")
        || value.eq_ignore_ascii_case("control")
        || value.eq_ignore_ascii_case("alt")
        || value.eq_ignore_ascii_case("shift")
        || value.eq_ignore_ascii_case("meta")
        || value.eq_ignore_ascii_case("super")
        || value.eq_ignore_ascii_case("cmd")
        || value.eq_ignore_ascii_case("command")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn workspaces_have_distinct_events_and_shortcuts() {
        assert_eq!(ShortcutTarget::Clipboard.event_name(), "open-clipboard");
        assert_eq!(ShortcutTarget::Files.event_name(), "open-file-search");
        assert!(ensure_distinct_shortcuts("Ctrl+Shift+F", "Ctrl+Shift+V").is_ok());
        assert!(ensure_distinct_shortcuts("Shift+Ctrl+V", "Ctrl+Shift+V").is_err());
    }
    #[test]
    fn alt_space_and_ctrl_double_tap_are_valid_and_conflicts_are_normalized() {
        assert!(validate_shortcut("Alt+Space").is_ok());
        assert!(validate_shortcut("Ctrl+Ctrl").is_ok());
        assert!(validate_shortcut("Ctrl+Ctrl+V").is_err());
        assert!(validate_shortcut("Ctrl++V").is_err());
        assert!(ensure_distinct_shortcuts("Ctrl+Ctrl", "Control+Control").is_err());
        assert!(ensure_distinct_shortcuts("Ctrl+Ctrl", "Alt+Space").is_ok());
        replace_shortcut_with(Some("Ctrl+Ctrl"), "Control+Control", |_| panic!("duplicate registration"), |_| panic!("unexpected removal")).unwrap();
    }
    #[test]
    fn gestures_can_replace_accelerators_and_registration_failure_keeps_old_binding() {
        let actions = RefCell::new(Vec::new());
        replace_shortcut_with(Some("Alt+Space"), "Ctrl+Ctrl", |text| {actions.borrow_mut().push(format!("add:{text}")); Ok(())}, |text| {actions.borrow_mut().push(format!("remove:{text}")); Ok(())}).unwrap();
        assert_eq!(*actions.borrow(), vec!["add:Ctrl+Ctrl", "remove:Alt+Space"]);
        assert!(replace_shortcut_with(Some("Ctrl+Ctrl"), "Alt+Space", |_| anyhow::bail!("occupied"), |_| panic!("must retain Ctrl double tap")).is_err());
    }
    #[test]
    fn registration_conflicts_preserve_the_previous_shortcut() {
        let removed = RefCell::new(Vec::new());
        assert!(replace_shortcut_with(Some("Ctrl+Shift+F"), "Ctrl+Alt+F", |_| anyhow::bail!("occupied"), |text| {removed.borrow_mut().push(text.to_string()); Ok(())}).is_err());
        assert!(removed.borrow().is_empty());
    }
    #[test]
    fn replacement_registers_first_and_cleans_up_on_unregistration_failure() {
        let actions = RefCell::new(Vec::new());
        assert!(replace_shortcut_with(Some("Ctrl+Shift+F"), "Ctrl+Alt+F", |text| {actions.borrow_mut().push(format!("add:{text}")); Ok(())}, |text| {actions.borrow_mut().push(format!("remove:{text}")); if text == "Ctrl+Shift+F" {anyhow::bail!("cannot remove")}; Ok(())}).is_err());
        assert_eq!(*actions.borrow(), vec!["add:Ctrl+Alt+F", "remove:Ctrl+Shift+F", "remove:Ctrl+Alt+F"]);
    }
    #[test]
    fn unchanged_shortcut_does_not_register_twice() {
        replace_shortcut_with(Some("Ctrl+Shift+F"), "Shift+Ctrl+F", |_| panic!("duplicate registration"), |_| panic!("unexpected removal")).unwrap();
    }
}

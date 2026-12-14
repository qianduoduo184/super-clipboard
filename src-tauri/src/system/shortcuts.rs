use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutTarget { Clipboard, Files }
impl ShortcutTarget {
    pub fn event_name(self) -> &'static str {
        match self { Self::Clipboard => "open-clipboard", Self::Files => "open-file-search" }
    }
}

pub fn ensure_distinct_shortcuts(shortcut: &str, other: &str) -> anyhow::Result<()> {
    validate_shortcut(shortcut)?;
    if shortcut.parse::<Shortcut>()? == other.parse::<Shortcut>()? {
        anyhow::bail!("剪贴板与文件搜索快捷键不能相同");
    }
    Ok(())
}

fn register_handler(app: &AppHandle, shortcut_text: &str, target: ShortcutTarget) -> anyhow::Result<()> {
    validate_shortcut(shortcut_text)?;
    let shortcut: Shortcut = shortcut_text.parse()?;
    let handle = app.clone();
    app.global_shortcut().on_shortcut(shortcut, move |_app, _shortcut, event| {
        if event.state != ShortcutState::Pressed { return; }
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.show();
            let _ = window.unminimize();
            let _ = window.set_focus();
            let _ = handle.emit(target.event_name(), ());
        }
    })?;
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
        |text| {app.global_shortcut().unregister(text.parse::<Shortcut>()?)?; Ok(())})?;
    *current = Some(next_shortcut.to_string());
    Ok(())
}

fn replace_shortcut_with(previous: Option<&str>, next: &str, mut register: impl FnMut(&str) -> anyhow::Result<()>, mut unregister: impl FnMut(&str) -> anyhow::Result<()>) -> anyhow::Result<()> {
    validate_shortcut(next)?;
    if previous.map(|text| text.parse::<Shortcut>()).transpose()? == Some(next.parse::<Shortcut>()?) { return Ok(()); }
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
    let parts = shortcut_text
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();

    let has_modifier = parts.iter().any(|part| matches_modifier(part));
    let has_key = parts.iter().any(|part| !matches_modifier(part));

    if !has_modifier || !has_key {
        return Err(anyhow::anyhow!(
            "shortcut must include at least one modifier and one key"
        ));
    }

    let _: Shortcut = shortcut_text.parse()?;
    Ok(())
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

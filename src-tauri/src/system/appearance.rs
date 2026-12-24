use tauri::{AppHandle, Manager};
use super::settings::AppearanceSettings;

/// Desktop blur uses the Windows compositor; CSS controls the in-window material.
/// An unavailable system effect must not prevent settings from being saved.
pub fn apply(app: &AppHandle, appearance: &AppearanceSettings) {
    #[cfg(windows)]
    if let Some(window) = app.get_webview_window("main") {
        // CLI 2.0 does not accept a backgroundColor field in WindowConfig.
        if let Err(error) = window.set_background_color(Some(tauri::window::Color(0, 0, 0, 0))) {
            crate::diagnostics::warn(format!("appearance: transparent background unavailable: {error}"));
        }
        let effects = if appearance.blur > 0 && appearance.transparency > 0 {
            Some(tauri::window::EffectsBuilder::new()
                .effect(tauri::window::Effect::Blur)
                .color(tauri::window::Color(0, 0, 0, 0))
                .build())
        } else { None };
        if let Err(error) = window.set_effects(effects) {
            crate::diagnostics::warn(format!("appearance: system blur unavailable: {error}"));
        }
    }
    #[cfg(not(windows))]
    let _ = (app, appearance);
}

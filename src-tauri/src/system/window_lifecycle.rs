use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{Emitter, WebviewWindow};

static VISIBILITY_REVISION: AtomicU64 = AtomicU64::new(0);

pub fn hide(window: &WebviewWindow) -> tauri::Result<u64> {
    window.hide()?;
    let revision = VISIBILITY_REVISION.fetch_add(1, Ordering::SeqCst) + 1;
    let _ = window.emit("main-window-visibility", false);
    let window = window.clone();
    tauri::async_runtime::spawn(async move {
        // Allow frontend cache cleanup and queued IPC to finish before suspension.
        tokio::time::sleep(Duration::from_secs(31)).await;
        if VISIBILITY_REVISION.load(Ordering::SeqCst) == revision {
            lower_memory(&window, revision);
        }
    });
    Ok(revision)
}

pub fn show(window: &WebviewWindow) -> tauri::Result<()> {
    show_with_revision(window, None)
}

pub fn restore(window: &WebviewWindow, expected_revision: u64) -> tauri::Result<()> {
    show_with_revision(window, Some(expected_revision))
}

fn reserve_show_revision(counter: &AtomicU64, expected: Option<u64>) -> Option<u64> {
    match expected {
        Some(revision) => counter.compare_exchange(revision, revision + 1, Ordering::SeqCst, Ordering::SeqCst).ok().map(|_| revision + 1),
        None => Some(counter.fetch_add(1, Ordering::SeqCst) + 1),
    }
}

fn show_with_revision(window: &WebviewWindow, expected: Option<u64>) -> tauri::Result<()> {
    let Some(revision) = reserve_show_revision(&VISIBILITY_REVISION, expected) else {return Ok(());};
    let target = window.clone();
    window.run_on_main_thread(move || {
        if VISIBILITY_REVISION.load(Ordering::SeqCst) != revision {
            return;
        }
        // with_webview holds Wry's window-id mutex during a synchronous main-thread
        // callback. Only touch native COM interfaces there: emit/eval would acquire
        // the same mutex again and permanently block the UI and later IPC.
        let _ = target.with_webview(move |webview| {
            #[cfg(windows)]
            unsafe {
                use webview2_com::Microsoft::Web::WebView2::Win32::*;
                use windows::core::Interface;
                if let Ok(core) = webview.controller().CoreWebView2() {
                    if let Ok(memory) = core.cast::<ICoreWebView2_19>() {
                        let _ = memory.SetMemoryUsageTargetLevel(
                            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
                        );
                    }
                    if let Ok(suspend) = core.cast::<ICoreWebView2_3>() {
                        let _ = suspend.Resume();
                    }
                }
            }
            #[cfg(not(windows))]
            let _ = webview;
        });
        if VISIBILITY_REVISION.load(Ordering::SeqCst) != revision {
            return;
        }
        let _ = target.show();
        let _ = target.unminimize();
        let _ = target.set_focus();
        let _ = target.emit("main-window-visibility", true);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_paste_cannot_override_a_later_close_or_activation() {
        let counter = AtomicU64::new(1); // Paste hid the window at revision 1.
        assert_eq!(reserve_show_revision(&counter, Some(1)), Some(2));
        assert_eq!(reserve_show_revision(&counter, Some(1)), None);
        counter.store(3, Ordering::SeqCst); // The user closed or reopened it.
        assert_eq!(reserve_show_revision(&counter, Some(1)), None);
        assert_eq!(counter.load(Ordering::SeqCst), 3);
        assert_eq!(reserve_show_revision(&counter, None), Some(4));
    }
}

fn lower_memory(window: &WebviewWindow, revision: u64) {
    #[cfg(windows)]
    {
        let target = window.clone();
        let _ = window.run_on_main_thread(move || {
            if VISIBILITY_REVISION.load(Ordering::SeqCst) != revision
                || target.is_visible().unwrap_or(true)
            {
                return;
            }
            let _ = target.with_webview(move |webview| {
                unsafe {
                    use webview2_com::{
                        Microsoft::Web::WebView2::Win32::*, TrySuspendCompletedHandler,
                    };
                    use windows::core::Interface;
                    let Ok(core) = webview.controller().CoreWebView2() else {
                        return;
                    };
                    if let Ok(memory) = core.cast::<ICoreWebView2_19>() {
                        let _ = memory
                            .SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
                    }
                    if let Ok(suspend) = core.cast::<ICoreWebView2_3>() {
                        let resumed = suspend.clone();
                        let callback = TrySuspendCompletedHandler::create(Box::new(
                            move |status, suspended| {
                                // A show request can arrive while TrySuspend is completing.
                                if VISIBILITY_REVISION.load(Ordering::SeqCst) != revision {
                                    let _ = resumed.Resume();
                                } else if status.is_ok() && suspended {
                                    crate::diagnostics::info(
                                        "window: hidden main WebView suspended",
                                    );
                                }
                                Ok(())
                            },
                        ));
                        let _ = suspend.TrySuspend(&callback);
                    }
                }
            });
        });
    }
    #[cfg(not(windows))]
    let _ = (window, revision);
}

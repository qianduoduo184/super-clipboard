use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{Emitter, WebviewWindow};

static VISIBILITY_REVISION: AtomicU64 = AtomicU64::new(0);

pub fn hide(window: &WebviewWindow) -> tauri::Result<()> {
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
    Ok(())
}

pub fn show(window: &WebviewWindow) -> tauri::Result<()> {
    let revision = VISIBILITY_REVISION.fetch_add(1, Ordering::SeqCst) + 1;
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

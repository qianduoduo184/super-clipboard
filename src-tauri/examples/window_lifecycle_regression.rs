//! Native regression check; operates only its own window and never the clipboard.
#[path = "../src/system/window_lifecycle.rs"]
mod window_lifecycle;

mod diagnostics {
    pub fn info(message: impl AsRef<str>) {
        eprintln!("{}", message.as_ref());
    }
}

use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{AppHandle, Manager};

static VISIBILITY: OnceLock<mpsc::Sender<bool>> = OnceLock::new();

#[tauri::command]
fn visibility_observed(visible: bool) {
    if let Some(sender) = VISIBILITY.get() {
        let _ = sender.send(visible);
    }
}

#[tauri::command]
fn regression_ready(app: AppHandle) {
    let window = app.get_webview_window("main").expect("regression window");
    let dispatcher = window.clone();
    let (visibility, observed) = mpsc::channel();
    VISIBILITY.set(visibility).expect("one regression run");
    std::thread::spawn(move || {
        for iteration in 0..10 {
            let target = window.clone();
            let (done, completed) = mpsc::channel();
            dispatcher
                .run_on_main_thread(move || {
                    let result = window_lifecycle::hide(&target)
                        .and_then(|_| window_lifecycle::show(&target))
                        .and_then(|_| target.is_visible())
                        .and_then(|visible| {
                            if visible {
                                Ok(())
                            } else {
                                Err(tauri::Error::WindowNotFound)
                            }
                        });
                    let _ = done.send(result.map_err(|error| error.to_string()));
                })
                .expect("schedule native window lifecycle");
            match completed.recv_timeout(Duration::from_secs(3)) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    eprintln!("FAIL: {error}");
                    std::process::exit(1);
                }
                Err(_) => {
                    eprintln!("FAIL: native hide/show blocked the main thread for 3 seconds");
                    std::process::exit(1);
                }
            }
            let mut saw_hidden = false;
            loop {
                match observed.recv_timeout(Duration::from_secs(3)) {
                    Ok(false) => saw_hidden = true,
                    Ok(true) if saw_hidden => break,
                    _ => {
                        eprintln!(
                            "FAIL: visibility events were not delivered in cycle {iteration}"
                        );
                        std::process::exit(1);
                    }
                }
            }
        }
        println!(
            "PASS: 10 native hide/show cycles stayed responsive and delivered visibility events"
        );
        std::process::exit(0);
    });
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            regression_ready,
            visibility_observed
        ])
        .setup(|_| {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                if VISIBILITY.get().is_none() {
                    eprintln!("FAIL: native regression page did not initialize");
                    std::process::exit(1);
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!(
            "examples/window-lifecycle/tauri.conf.json"
        ))
        .expect("run native regression window");
}

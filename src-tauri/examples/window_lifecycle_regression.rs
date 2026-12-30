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
use tauri::{AppHandle, Manager, Listener};

static VISIBILITY: OnceLock<mpsc::Sender<bool>> = OnceLock::new();
static SECOND_INSTANCE: OnceLock<mpsc::Sender<()>> = OnceLock::new();

fn visibility_observed(visible: bool) {
    if let Some(sender) = VISIBILITY.get() {
        let _ = sender.send(visible);
    }
}

fn regression_ready(app: AppHandle) {
    if std::env::args().any(|arg| arg == "--secondary-instance-regression") {
        eprintln!("FAIL: a second instance reached setup instead of activating the existing window");
        std::process::exit(1);
    }
    let window = app.get_webview_window("main").expect("regression window");
    let dispatcher = window.clone();
    let (visibility, observed) = mpsc::channel();
    VISIBILITY.set(visibility).expect("one regression run");
    let (second_instance, activated) = mpsc::channel();
    SECOND_INSTANCE.set(second_instance).expect("one instance regression");
    std::thread::spawn(move || {
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.arg("--secondary-instance-regression");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().expect("start isolated second instance");
        if activated.recv_timeout(Duration::from_secs(5)).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            eprintln!("FAIL: second launch did not activate the existing regression window");
            std::process::exit(1);
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        let status = loop {
            if let Some(status) = child.try_wait().expect("second instance exit") {break status;}
            if std::time::Instant::now() >= deadline {
                let _ = child.kill(); let _ = child.wait();
                eprintln!("FAIL: second instance did not exit in three seconds"); std::process::exit(1);
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if !status.success() {
            eprintln!("FAIL: second instance did not exit successfully");
            std::process::exit(1);
        }
        println!("PASS: a second launch activated the existing window and exited before setup");
        match observed.recv_timeout(Duration::from_secs(5)) {
            Ok(true) => {},
            value => {eprintln!("FAIL: second launch visibility did not reach the page: {value:?}"); std::process::exit(1);}
        }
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
        let (done, completed) = mpsc::channel();
        dispatcher.run_on_main_thread(move || {
            let result = (|| -> tauri::Result<()> {
                let paste_revision = window_lifecycle::hide(&window)?;
                // A native close arrives while the paste request is still pending.
                window_lifecycle::hide(&window)?;
                window_lifecycle::restore(&window, paste_revision)?;
                if window.is_visible()? {return Err(tauri::Error::WindowNotFound);}
                window_lifecycle::show(&window)?;
                let current_revision = window_lifecycle::hide(&window)?;
                window_lifecycle::restore(&window, current_revision)?;
                if !window.is_visible()? {return Err(tauri::Error::WindowNotFound);}
                Ok(())
            })();
            let _ = done.send(result.map_err(|error| error.to_string()));
        }).expect("schedule failed paste restoration regression");
        match completed.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => println!("PASS: current failed paste restores; a later native close blocks stale restoration"),
            other => {eprintln!("FAIL: failed paste restoration: {other:?}"); std::process::exit(1);}
        }
        std::process::exit(0);
    });
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(sender) = SECOND_INSTANCE.get() { let _ = sender.send(()); }
            if let Some(window) = app.get_webview_window("main") { let _ = window_lifecycle::show(&window); }
        }))
        .setup(|app| {
            let handle = app.handle().clone();
            app.listen("regression-ready", move |_| regression_ready(handle.clone()));
            app.listen("regression-visibility", move |event| {
                if let Ok(visible) = serde_json::from_str(event.payload()) {visibility_observed(visible);}
            });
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

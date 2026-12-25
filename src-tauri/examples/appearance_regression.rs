//! Verifies the real appearance helper does not paint an opaque native backing.
//! The isolated hidden window never reads or writes the user's clipboard/settings.
mod diagnostics {
    pub fn warn(message: impl AsRef<str>) { eprintln!("{}", message.as_ref()); }
}
mod system {
    pub mod settings {
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum AppearanceTheme { Standard, Glass }
        pub struct AppearanceSettings { pub theme: AppearanceTheme, pub transparency: u8, pub blur: u8 }
    }
    pub mod appearance { include!("../src/system/appearance.rs"); }
}

#[cfg(windows)]
fn main() {
    use std::sync::mpsc;
    use std::time::Duration;
    use tauri::Manager;
    tauri::Builder::default().setup(|app| {
        tauri::WebviewWindowBuilder::new(app, "main", tauri::WebviewUrl::App("index.html".into()))
            .title("Appearance regression").transparent(true).visible(false)
            .inner_size(320.0, 240.0)
            .data_directory(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.tmp/native-appearance-profile"))
            .build()?;
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_secs(20));
            eprintln!("FAIL: native appearance regression timed out");
            std::process::exit(1);
        });
        let handle = app.handle().clone();
        std::thread::spawn(move || {
            use system::settings::AppearanceTheme::{Glass, Standard};
            for (theme, blur) in [(Glass, 0), (Glass, 24), (Standard, 24), (Glass, 24), (Glass, 0)] {
                let target = handle.clone();
                let (tx, rx) = mpsc::channel();
                handle.run_on_main_thread(move || {
                    system::appearance::apply(&target, &system::settings::AppearanceSettings { theme, transparency: 90, blur });
                    tx.send(()).unwrap();
                }).unwrap();
                rx.recv_timeout(Duration::from_secs(3)).unwrap();
                // Allow the helper's native messages to be processed before probing.
                std::thread::sleep(Duration::from_millis(100));
                let window = handle.get_webview_window("main").unwrap();
                let (tx, rx) = mpsc::channel();
                handle.run_on_main_thread(move || unsafe {
                    use windows_sys::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*, Foundation::RECT};
                    let screen = GetDC(std::ptr::null_mut());
                    let dc = CreateCompatibleDC(screen);
                    let bitmap = CreateCompatibleBitmap(screen, 320, 240);
                    let previous = SelectObject(dc, bitmap);
                    let marker = 0x00ff00ff;
                    let brush = CreateSolidBrush(marker);
                    FillRect(dc, &RECT { left: 0, top: 0, right: 320, bottom: 240 }, brush);
                    SendMessageW(window.hwnd().unwrap().0 as _, WM_ERASEBKGND, dc as usize, 0);
                    let pixel = GetPixel(dc, 0, 0);
                    SelectObject(dc, previous);
                    DeleteObject(brush); DeleteObject(bitmap); DeleteDC(dc); ReleaseDC(std::ptr::null_mut(), screen);
                    tx.send(pixel == marker).unwrap();
                }).unwrap();
                if !rx.recv_timeout(Duration::from_secs(3)).unwrap() {
                    eprintln!("FAIL: {theme:?} theme with blur {blur} painted an opaque native backing");
                    std::process::exit(1);
                }
                println!("PASS: {theme:?} theme, transparency 90%, blur {blur}: native backing remains unpainted");
            }
            std::process::exit(0);
        });
        Ok(())
    }).run(tauri::generate_context!("examples/appearance/tauri.conf.json")).unwrap();
}

#[cfg(not(windows))]
fn main() { println!("SKIP: native appearance regression requires Windows"); }

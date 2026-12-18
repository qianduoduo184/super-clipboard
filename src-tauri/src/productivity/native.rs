use anyhow::{ensure, Result};
use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
static EXCLUSIONS: OnceLock<RwLock<Vec<String>>> = OnceLock::new();
pub fn set_exclusions(apps: Vec<String>) -> Result<()> {
    let mut current = EXCLUSIONS.get_or_init(|| RwLock::new(vec![])).write()
        .map_err(|_| anyhow::anyhow!("应用排除策略不可用，已停止捕获"))?;
    *current = apps;
    Ok(())
}
pub fn source_excluded(source: Option<&str>) -> bool {
    source_excluded_with(EXCLUSIONS.get(), source)
}
fn source_excluded_with(policy: Option<&RwLock<Vec<String>>>, source: Option<&str>) -> bool {
    // Unknown/unreadable policy is fail-closed. Unknown sources are only allowed
    // when an explicitly loaded policy contains no exclusions.
    let Some(policy) = policy else { return true; };
    let Ok(apps) = policy.read() else { return true; };
    if apps.is_empty() { return false; }
    let Some(source) = source.filter(|s| !s.trim().is_empty()) else { return true; };
    let name = std::path::Path::new(source)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    apps.iter().any(|app| app.trim().eq_ignore_ascii_case(source) || app.trim().eq_ignore_ascii_case(&name))
}

#[cfg(test)]
mod exclusion_security_tests {
    use super::*;
    #[test]
    fn security_exclusions_fail_closed_without_poisoning_global_state() {
        assert!(source_excluded_with(None, Some("safe.exe")));
        let empty = RwLock::new(vec![]);
        assert!(!source_excluded_with(Some(&empty), None));
        let policy = RwLock::new(vec!["KeePass.exe".into()]);
        assert!(source_excluded_with(Some(&policy), None));
        assert!(source_excluded_with(Some(&policy), Some("C:\\Apps\\keepass.exe")));
        assert!(!source_excluded_with(Some(&policy), Some("safe.exe")));
        let _ = std::panic::catch_unwind(|| { let _guard = policy.write().unwrap(); panic!("poison fixture"); });
        assert!(source_excluded_with(Some(&policy), Some("safe.exe")));
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Sticker {
    pub id: String,
    pub text: Option<String>,
    pub image: Option<String>,
}
pub fn position_main(app: &tauri::AppHandle, window: &tauri::WebviewWindow) {
    let Some(state) = app.try_state::<crate::AppState>() else {
        return;
    };
    let Ok(settings) = state.settings.lock() else {
        return;
    };
    let mode = &settings.productivity.launch_position;
    let mut desired = window.outer_position().unwrap_or_default();
    if mode == "remember" {
        if let Ok(bytes) = std::fs::read(state.app_data_dir.join("window-position.json")) {
            if let Ok(pos) = serde_json::from_slice::<(i32, i32)>(&bytes) {
                desired = tauri::PhysicalPosition::new(pos.0, pos.1);
            }
        }
    }
    #[cfg(windows)]
    if mode == "mouse" {
        let mut point = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut point) } != 0 {
            desired = tauri::PhysicalPosition::new(point.x, point.y);
        }
    }
    let monitors = window.available_monitors().unwrap_or_default();
    if let Some(monitor) = monitors
        .iter()
        .find(|m| {
            desired.x >= m.position().x
                && desired.y >= m.position().y
                && desired.x < m.position().x + m.size().width as i32
                && desired.y < m.position().y + m.size().height as i32
        })
        .or(monitors.first())
    {
        let size = window
            .outer_size()
            .unwrap_or(tauri::PhysicalSize::new(900, 680));
        let p = monitor.position();
        desired.x = desired.x.clamp(
            p.x,
            (p.x + monitor.size().width as i32 - size.width as i32).max(p.x),
        );
        desired.y = desired.y.clamp(
            p.y,
            (p.y + monitor.size().height as i32 - size.height as i32).max(p.y),
        );
        if mode == "edge" {
            desired.x = (p.x + monitor.size().width as i32 - size.width as i32).max(p.x);
        }
        let _ = window.set_position(desired);
    }
    if let Some(dock) = app.get_webview_window("edge-dock") {
        let _ = dock.hide();
    }
}
pub fn create_sticker(app: &tauri::AppHandle, sticker: Sticker) -> Result<()> {
    let label = format!("sticker-{}", sticker.id);
    app.state::<super::FeaturesState>()
        .stickers
        .lock()
        .map_err(|_| anyhow::anyhow!("贴屏窗口锁不可用"))?
        .insert(label.clone(), sticker);
    let result = WebviewWindowBuilder::new(
        app,
        &label,
        WebviewUrl::App(format!("index.html#{}", label).into()),
    )
    .title("贴屏参考 · Esc 关闭")
    .inner_size(420., 320.)
    .min_inner_size(180., 120.)
    .always_on_top(true)
    .focused(false)
    .build();
    if result.is_err() {
        app.state::<super::FeaturesState>()
            .stickers
            .lock()
            .unwrap()
            .remove(&label);
    }
    let window = result?;
    let handle = app.clone();
    let cleanup = label.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed) {
            if let Ok(mut map) = handle.state::<super::FeaturesState>().stickers.lock() {
                map.remove(&cleanup);
            }
        }
    });
    Ok(())
}
pub fn sticker_options(
    window: tauri::WebviewWindow,
    opacity: f64,
    passthrough: bool,
) -> Result<()> {
    ensure!(window.label().starts_with("sticker-"), "仅支持贴屏窗口");
    ensure!((0.2..=1.).contains(&opacity), "透明度超出范围");
    window.set_ignore_cursor_events(passthrough)?;
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let hwnd = window.hwnd()?.0 as windows_sys::Win32::Foundation::HWND;
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
        SetWindowLongW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED as i32);
        ensure!(
            SetLayeredWindowAttributes(hwnd, 0, (opacity * 255.) as u8, LWA_ALPHA) != 0,
            "设置透明度失败"
        );
    }
    Ok(())
}
pub fn show_dock(app: &tauri::AppHandle) -> Result<()> {
    if let Some(window) = app.get_webview_window("edge-dock") {
        window.show()?;
        return Ok(());
    }
    let main = app
        .get_webview_window("main")
        .ok_or_else(|| anyhow::anyhow!("主窗口不可用"))?;
    let window =
        WebviewWindowBuilder::new(app, "edge-dock", WebviewUrl::App("index.html#dock".into()))
            .title("剪贴板收纳")
            .inner_size(80., 90.)
            .resizable(false)
            .decorations(false)
            .always_on_top(true)
            .focused(false)
            .build()?;
    if let Some(m) = main.current_monitor()? {
        let scale = m.scale_factor();
        window.set_position(tauri::PhysicalPosition::new(
            m.position().x + m.size().width as i32 - (80. * scale) as i32,
            m.position().y + (m.size().height as i32 / 2),
        ))?;
    }
    Ok(())
}
#[cfg(windows)]
pub fn ocr(path: &std::path::Path, language: &str) -> Result<String> {
    use windows::{
        core::HSTRING,
        Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat},
        Media::Ocr::OcrEngine,
        Storage::{FileAccessMode, StorageFile},
        Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
    };
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe {
                RoUninitialize();
            }
        }
    }
    let _apartment = Apartment;
    ensure!(
        std::fs::metadata(path)?.len() <= 64 * 1024 * 1024,
        "OCR 图片最大 64 MiB"
    );
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.to_string_lossy().as_ref()))?
        .get()?;
    let stream = file.OpenAsync(FileAccessMode::Read)?.get()?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let max = OcrEngine::MaxImageDimension()?;
    ensure!(
        decoder.PixelWidth()? <= max && decoder.PixelHeight()? <= max,
        "图片超过系统 OCR 尺寸限制，请裁剪后再试"
    );
    let bitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?
        .get()?;
    let engine = if language == "auto" {
        OcrEngine::TryCreateFromUserProfileLanguages()
    } else {
        OcrEngine::TryCreateFromLanguage(&windows::Globalization::Language::CreateLanguage(
            &HSTRING::from(language),
        )?)
    }
    .map_err(|_| anyhow::anyhow!("Windows 未安装可用的 OCR 语言包"))?;
    Ok(engine.RecognizeAsync(&bitmap)?.get()?.Text()?.to_string())
}
#[cfg(not(windows))]
pub fn ocr(_path: &std::path::Path, _language: &str) -> Result<String> {
    anyhow::bail!("离线 OCR 当前支持 Windows");
}

pub fn read_editor_file(path: &std::path::Path) -> Result<String> {
    ensure!(std::fs::metadata(path)?.len() <= 10_000_000, "编辑文件过大");
    let bytes = std::fs::read(path)?;
    if bytes.starts_with(&[0xff, 0xfe]) {
        ensure!(bytes.len() % 2 == 0, "UTF-16 文件不完整");
        let utf16: Vec<_> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return Ok(String::from_utf16(&utf16)?);
    }
    Ok(String::from_utf8(
        bytes
            .strip_prefix(&[0xef, 0xbb, 0xbf])
            .unwrap_or(&bytes)
            .to_vec(),
    )?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editor_reads_utf8_bom_and_utf16_and_rejects_invalid_encoding() {
        let path = std::env::temp_dir().join(format!("editor-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"\xef\xbb\xbfhello").unwrap();
        assert_eq!(read_editor_file(&path).unwrap(), "hello");
        std::fs::write(&path, [0xff, 0xfe, 0x2d, 0x4e]).unwrap();
        assert_eq!(read_editor_file(&path).unwrap(), "中");
        std::fs::write(&path, [0xff, 0xfe, 0x2d]).unwrap();
        assert!(read_editor_file(&path).is_err());
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires an installed English Windows OCR language pack"]
    fn native_windows_ocr_recognizes_a_generated_test_image() {
        let letters = [
            [31, 4, 4, 4, 4, 4, 4],
            [31, 16, 16, 30, 16, 16, 31],
            [15, 16, 16, 14, 1, 1, 30],
            [31, 4, 4, 4, 4, 4, 4],
        ];
        let mut image = image::RgbImage::from_pixel(240, 100, image::Rgb([255, 255, 255]));
        for (letter, rows) in letters.iter().enumerate() {
            for (y, bits) in rows.iter().enumerate() {
                for x in 0..5 {
                    if bits & (1 << (4 - x)) != 0 {
                        for dy in 0..6 {
                            for dx in 0..6 {
                                image.put_pixel(
                                    24 + (letter as u32) * 42 + x * 6 + dx,
                                    25 + y as u32 * 6 + dy,
                                    image::Rgb([0, 0, 0]),
                                );
                            }
                        }
                    }
                }
            }
        }
        let path = std::env::temp_dir().join(format!("ocr-{}.bmp", uuid::Uuid::new_v4()));
        image.save(&path).unwrap();
        let result = ocr(&path, "en-US");
        let _ = std::fs::remove_file(path);
        let text = result.unwrap();
        assert!(
            text.split_whitespace()
                .collect::<String>()
                .to_uppercase()
                .contains("TEST"),
            "OCR returned: {text}"
        );
    }
}

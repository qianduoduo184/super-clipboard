use std::ffi::c_void;
use std::fs::File;
use std::io::Read;
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use anyhow::{anyhow, Result};
use windows_sys::Win32::Foundation::{CloseHandle, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::DataExchange::{
    AddClipboardFormatListener, CloseClipboard, EmptyClipboard, GetClipboardData,
    GetClipboardOwner, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows_sys::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowThreadProcessId,
    PostQuitMessage, RegisterClassW, HWND_MESSAGE, MSG, WM_CLIPBOARDUPDATE, WM_DESTROY, WNDCLASSW,
};

use crate::blobs::image::DecodedDib;
use crate::clipboard::sequence::{is_stale_worker_event, ClipboardSequenceState, SequenceDecision};
use crate::clipboard::types::{ClipboardCapture, ClipboardItemDraft, ClipboardItemType};

// DROPFILES structure for CF_HDROP
#[repr(C)]
#[allow(non_snake_case)]
struct DROPFILES {
    pFiles: u32,
    pt: POINT,
    fNC: i32,
    fWide: i32,
}

static CLIPBOARD_EVENT_TX: OnceLock<Mutex<Option<Sender<u32>>>> = OnceLock::new();
static CLIPBOARD_SEQUENCE_STATE: OnceLock<Mutex<ClipboardSequenceState>> = OnceLock::new();

pub fn start_listener<F>(on_change: F) -> Result<()>
where
    F: Fn(u32) + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<u32>();
    CLIPBOARD_EVENT_TX
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|error| anyhow!("clipboard event lock poisoned: {error}"))?
        .replace(tx);

    thread::spawn(move || {
        for sequence in rx {
            on_change(sequence);
        }
    });

    thread::spawn(|| {
        if let Err(error) = run_message_window() {
            crate::diagnostics::error(format!("clipboard listener failed: {error}"));
        }
    });

    Ok(())
}

pub fn read_current_clipboard(event_sequence: u32) -> Result<Option<Vec<ClipboardCapture>>> {
    if is_stale_worker_event(event_sequence, unsafe { GetClipboardSequenceNumber() }) { return Ok(None); }
    let _guard = ClipboardGuard::open()?;
    let current_sequence = unsafe { GetClipboardSequenceNumber() };
    if is_stale_worker_event(event_sequence, current_sequence) {
        return Ok(None);
    }

    // Privacy: honor the Windows clipboard-exclusion formats that password managers
    // and other sensitive sources set to opt out of clipboard history/monitoring.
    // If present, skip recording entirely so secrets never touch the SQLite store.
    if is_history_excluded() {
        crate::diagnostics::info(
            "clipboard: content marked excluded from history, skipping capture",
        );
        return Ok(Some(Vec::new()));
    }
    let source_app = current_clipboard_source_app();
    if crate::productivity::native::source_excluded(source_app.as_deref()) {return Ok(Some(Vec::new()));}

    // Try reading file list - log error but continue to next format if it fails
    let files = read_file_list();
    drop(_guard);
    match files {
        Ok(Some(files)) => {
            let preview = files
                .iter()
                .take(3)
                .map(|path| {
                    Path::new(path)
                        .file_name()
                        .and_then(|value| value.to_str())
                        .unwrap_or(path)
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(", ");
            return Ok(Some(vec![ClipboardCapture::Draft(ClipboardItemDraft {
                item_type: ClipboardItemType::Files,
                size_bytes: files.len() as i64,
                preview,
                content: Some(serde_json::to_string(&files)?),
                content_path: None,
                content_hash: None,
                source_app: source_app.clone(),
            })]));
        }
        Ok(None) => {}
        Err(error) => {
            crate::diagnostics::warn(format!("clipboard: file list read failed: {error}"));
        }
    }

    // Try reading image - log error but continue to text if it fails
    match process_preferred_dib(
        |format| unsafe {
            let _guard = ClipboardGuard::open()?;
            if GetClipboardSequenceNumber() != event_sequence { return Ok(None); }
            if IsClipboardFormatAvailable(format) == 0 {
                Ok(None)
            } else {
                read_global_bytes(format)
            }
        },
        |_format, dib_bytes| DecodedDib::from_bytes(dib_bytes),
    ) {
        Ok(Some(image)) => {
            return Ok(Some(vec![ClipboardCapture::ImageDecoded {
                image,
                source_app: source_app.clone(),
            }]));
        }
        Ok(None) => {}
        Err(error) => {
            crate::diagnostics::warn(format!("clipboard: image capture failed: {error}"));
        }
    }

    // Read text formats from the same clipboard snapshot, after files and images.
    let (html, text) = {
        let _guard = ClipboardGuard::open()?;
        if unsafe { GetClipboardSequenceNumber() } != event_sequence { return Ok(None); }
        let format = unsafe { RegisterClipboardFormatW(wide_null("HTML Format").as_ptr()) };
        let html = unsafe { read_global_bytes(format) }.ok().flatten()
            .and_then(|bytes| parse_cf_html(&bytes).ok());
        let text = match read_unicode_text() {
            Ok(text) => text,
            Err(error) => {
                crate::diagnostics::warn(format!("clipboard: text read failed: {error}"));
                None
            }
        };
        (html, text)
    };
    Ok(Some(capture_text_formats(html, text, source_app)
        .map(|draft| vec![ClipboardCapture::Draft(draft)]).unwrap_or_default()))
}

fn capture_text_formats(
    html: Option<String>,
    text: Option<String>,
    source_app: Option<String>,
) -> Option<ClipboardItemDraft> {
    let text = text.filter(|text| !text.trim().is_empty());
    if let Some(html) = html.filter(|html| text.is_none() || has_rich_html(html)) {
        return Some(ClipboardItemDraft {
            item_type: ClipboardItemType::Html,
            size_bytes: html.len() as i64,
            preview: crate::clipboard::types::text_summary(&crate::commands::html_to_plain_text(&html)),
            content: Some(html), content_path: None, content_hash: None, source_app,
        });
    }
    let text = text?;
    Some(ClipboardItemDraft {
        item_type: ClipboardItemType::Text,
        size_bytes: text.len() as i64,
        preview: crate::clipboard::types::text_summary(&text),
        content: Some(text), content_path: None, content_hash: None, source_app,
    })
}

// Web views and code editors attach HTML even for an ordinary text selection.
// Keep semantic rich content; generic wrappers and syntax colors use the exact
// Unicode alternative, including its original spaces and line endings.
fn has_rich_html(html: &str) -> bool {
    static TAGS: OnceLock<regex::Regex> = OnceLock::new();
    static RICH_STYLE: OnceLock<regex::Regex> = OnceLock::new();
    let tags = TAGS.get_or_init(|| regex::Regex::new(
        r#"(?is)<\s*(/?)\s*([a-z][a-z0-9:-]*)\b(?:[^>"']|"[^"]*"|'[^']*')*>"#,
    ).expect("valid HTML tag pattern"));
    let rich_style = RICH_STYLE.get_or_init(|| regex::Regex::new(
        r#"(?i)\b(?:font-weight\s*:\s*(?:bold(?:er)?|[6-9]00)\b|font-style\s*:\s*(?:italic|oblique)\b|text-decoration(?:-line)?\s*:[^;"']*(?:underline|line-through))"#,
    ).expect("valid rich style pattern"));
    let mut code_depth = 0usize;
    for tag in tags.captures_iter(html) {
        let name = tag[2].to_ascii_lowercase();
        let closing = &tag[1] == "/";
        if matches!(name.as_str(), "pre" | "code") {
            code_depth = if closing { code_depth.saturating_sub(1) } else { code_depth + 1 };
        }
        if closing { continue; }
        if matches!(name.as_str(),
            "a" | "b" | "strong" | "i" | "em" | "u" | "s" | "strike" | "del" | "ins"
            | "sub" | "sup" | "mark" | "img" | "picture" | "svg" | "video" | "audio"
            | "canvas" | "table" | "thead" | "tbody" | "tfoot" | "tr" | "td" | "th"
            | "caption" | "ul" | "ol" | "li" | "dl" | "dt" | "dd" | "blockquote"
            | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "hr")
            || (code_depth == 0 && rich_style.is_match(&tag[0]))
        {
            return true;
        }
    }
    false
}

pub fn write_text_to_clipboard(text: &str) -> Result<()> {
    let _guard = ClipboardGuard::open()?;
    unsafe {
        if EmptyClipboard() == 0 {
            return Err(anyhow!("empty clipboard"));
        }

        let mut wide: Vec<u16> = text.encode_utf16().collect();
        wide.push(0);
        let byte_len = wide.len() * std::mem::size_of::<u16>();
        let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), byte_len);
        set_clipboard_global(CF_UNICODETEXT as u32, bytes)?;
    }
    register_current_internal_sequence();

    Ok(())
}

pub fn write_dib_to_clipboard(dib_bytes: &[u8]) -> Result<()> {
    let _guard = ClipboardGuard::open()?;
    unsafe {
        if EmptyClipboard() == 0 {
            return Err(anyhow!("empty clipboard"));
        }

        set_clipboard_global(CF_DIB as u32, dib_bytes)?;
    }
    register_current_internal_sequence();

    Ok(())
}

pub fn write_files_to_clipboard(file_paths: &[String]) -> Result<()> {
    let _guard = ClipboardGuard::open()?;
    unsafe {
        if EmptyClipboard() == 0 {
            return Err(anyhow!("empty clipboard"));
        }

        // Calculate total size needed for DROPFILES structure + file paths
        let mut total_size = size_of::<DROPFILES>();
        let mut wide_paths: Vec<Vec<u16>> = Vec::new();

        for path in file_paths {
            let mut wide: Vec<u16> = path.encode_utf16().collect();
            wide.push(0); // null terminator for each path
            total_size += wide.len() * size_of::<u16>();
            wide_paths.push(wide);
        }
        total_size += size_of::<u16>(); // final null terminator

        let mut allocation = GlobalClipboardAllocation::new(total_size)?;
        allocation.with_buffer(|buffer| {
            let locked = buffer.as_mut_ptr();
            // Write DROPFILES structure
            let dropfiles = locked as *mut DROPFILES;
            (*dropfiles).pFiles = size_of::<DROPFILES>() as u32;
            (*dropfiles).pt.x = 0;
            (*dropfiles).pt.y = 0;
            (*dropfiles).fNC = 0;
            (*dropfiles).fWide = 1; // Unicode paths

            let mut offset = size_of::<DROPFILES>();
            for wide_path in &wide_paths {
                let dest = locked.add(offset) as *mut u16;
                std::ptr::copy_nonoverlapping(wide_path.as_ptr(), dest, wide_path.len());
                offset += wide_path.len() * size_of::<u16>();
            }
            // Write final null terminator
            *(locked.add(offset) as *mut u16) = 0;
            Ok(())
        })?;
        allocation.hand_off(CF_HDROP as u32)?;
    }
    register_current_internal_sequence();

    Ok(())
}

/// Write HTML to the clipboard in `CF_HTML` format (preserving formatting) plus a
/// `CF_UNICODETEXT` plain-text fallback, so both HTML-aware apps (Word, browsers,
/// mail) and plain-text targets paste correctly.
pub fn write_html_to_clipboard(html: &str, plain_text: &str) -> Result<()> {
    let cf_html_format = unsafe { RegisterClipboardFormatW(wide_null("HTML Format").as_ptr()) };
    if cf_html_format == 0 {
        return Err(anyhow!("register HTML clipboard format"));
    }
    let cf_html_bytes = build_cf_html(html);

    let _guard = ClipboardGuard::open()?;
    unsafe {
        if EmptyClipboard() == 0 {
            return Err(anyhow!("empty clipboard"));
        }
        set_clipboard_global(cf_html_format, &cf_html_bytes)?;

        // Plain-text fallback (UTF-16LE + null terminator) as raw bytes.
        let mut wide: Vec<u16> = plain_text.encode_utf16().collect();
        wide.push(0);
        let byte_len = wide.len() * size_of::<u16>();
        let text_bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, byte_len);
        set_clipboard_global(CF_UNICODETEXT as u32, text_bytes)?;
    }
    register_current_internal_sequence();

    Ok(())
}

fn sequence_state() -> &'static Mutex<ClipboardSequenceState> {
    CLIPBOARD_SEQUENCE_STATE.get_or_init(|| Mutex::new(ClipboardSequenceState::default()))
}

fn register_current_internal_sequence() {
    let sequence = unsafe { GetClipboardSequenceNumber() };
    let mut state = sequence_state()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    state.register_internal(sequence);
}

/// Allocate a moveable global buffer, copy `bytes` into it, and hand it to the
/// clipboard for `format`. Must be called between `EmptyClipboard` and closing the
/// clipboard (caller holds the `ClipboardGuard`).
unsafe fn set_clipboard_global(format: u32, bytes: &[u8]) -> Result<()> {
    let mut allocation = GlobalClipboardAllocation::new(bytes.len())?;
    allocation.with_buffer(|buffer| {buffer.copy_from_slice(bytes); Ok(())})?;
    allocation.hand_off(format)
}

/// Owns the moveable allocation until SetClipboardData succeeds. Lock, read and
/// transfer errors (and unwinding) all release memory that still belongs to us.
pub(crate) struct GlobalClipboardAllocation {
    handle: HGLOBAL,
    length: usize,
    locked: bool,
}

impl GlobalClipboardAllocation {
    fn new(length: usize) -> Result<Self> {
        anyhow::ensure!(length > 0, "empty clipboard allocation");
        let handle = unsafe {GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, length)};
        anyhow::ensure!(!handle.is_null(), "allocate clipboard memory");
        Ok(Self {handle, length, locked: false})
    }

    fn with_buffer<T>(&mut self, fill: impl FnOnce(&mut [u8]) -> Result<T>) -> Result<T> {
        let pointer = unsafe {GlobalLock(self.handle)}.cast::<u8>();
        anyhow::ensure!(!pointer.is_null(), "lock clipboard allocation");
        self.locked = true;
        let result = fill(unsafe {std::slice::from_raw_parts_mut(pointer, self.length)});
        unsafe {GlobalUnlock(self.handle);}
        self.locked = false;
        result
    }

    fn hand_off(mut self, format: u32) -> Result<()> {
        let result = unsafe {SetClipboardData(format, self.handle)};
        anyhow::ensure!(!result.is_null(), "set clipboard data");
        self.handle = null_mut(); // The system owns it now.
        Ok(())
    }
}

impl Drop for GlobalClipboardAllocation {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                if self.locked {GlobalUnlock(self.handle);}
                GlobalFree(self.handle);
            }
        }
    }
}

pub(crate) fn read_bmp_clipboard_allocation(path: &Path) -> Result<GlobalClipboardAllocation> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    crate::blobs::validate_bmp_file_header(&mut file, length)?;
    let payload_len = usize::try_from(length - 14)?;
    let mut allocation = GlobalClipboardAllocation::new(payload_len)?;
    allocation.with_buffer(|buffer| {file.read_exact(buffer)?; Ok(())})?;
    Ok(allocation)
}

pub(crate) fn write_image_allocation(allocation: GlobalClipboardAllocation) -> Result<()> {
    let _guard = ClipboardGuard::open()?;
    unsafe {anyhow::ensure!(EmptyClipboard() != 0, "empty clipboard");}
    allocation.hand_off(CF_DIB as u32)?;
    register_current_internal_sequence();
    Ok(())
}

#[cfg(test)]
mod allocation_tests {
    use super::*;

    #[test]
    fn failed_fill_unlocks_and_drop_releases_owned_memory() {
        let mut allocation = GlobalClipboardAllocation::new(64).unwrap();
        let handle = allocation.handle;
        assert!(allocation.with_buffer::<()>(|_| Err(anyhow!("injected read failure"))).is_err());
        assert!(!allocation.locked);
        assert!(unsafe {GlobalSize(handle)} >= 64);
        drop(allocation);
        assert_eq!(unsafe {GlobalSize(handle)}, 0);
    }

    #[test]
    fn failed_clipboard_transfer_releases_owned_memory() {
        let allocation = GlobalClipboardAllocation::new(64).unwrap();
        let handle = allocation.handle;
        // This test never opens/empties the clipboard; the invalid transfer fails.
        assert!(allocation.hand_off(0).is_err());
        assert_eq!(unsafe {GlobalSize(handle)}, 0);
    }

    #[test]
    fn streamed_bmp_payload_matches_the_existing_reader() {
        let path = std::env::temp_dir().join(format!("clipboard-copy-{}.bmp", uuid::Uuid::new_v4()));
        let mut bytes = vec![0_u8; 58];
        bytes[..2].copy_from_slice(b"BM");
        bytes[2..6].copy_from_slice(&58_u32.to_le_bytes());
        bytes[10..14].copy_from_slice(&54_u32.to_le_bytes());
        bytes[14..18].copy_from_slice(&40_u32.to_le_bytes());
        bytes[54..].copy_from_slice(&[10,20,30,0]);
        std::fs::write(&path, &bytes).unwrap();
        let expected = crate::blobs::read_dib_from_bmp_file(&path).unwrap();
        let mut allocation = read_bmp_clipboard_allocation(&path).unwrap();
        allocation.with_buffer(|payload| {assert_eq!(payload, expected); Ok(())}).unwrap();
        drop(allocation);
        bytes[2..6].copy_from_slice(&57_u32.to_le_bytes());
        std::fs::write(&path, bytes).unwrap();
        assert!(read_bmp_clipboard_allocation(&path).is_err());
        std::fs::remove_file(path).unwrap();
    }
}

/// Wrap an HTML fragment in the `CF_HTML` envelope with the required byte offsets.
/// Offsets are byte counts from the start of the data; each is written as a fixed
/// 10-digit field so the header length is constant regardless of the values.
pub(crate) fn parse_cf_html(bytes:&[u8])->Result<String> {
    if bytes.len()>16*1024*1024 {return Err(anyhow!("HTML 超过 16 MiB"));}
    let header=String::from_utf8_lossy(&bytes[..bytes.len().min(2048)]);
    let offset=|name:&str|->Option<usize> {header.lines().find_map(|line|line.strip_prefix(name)).and_then(|s|s.trim().parse().ok())};
    let start=offset("StartFragment:").ok_or_else(||anyhow!("HTML 缺少片段偏移"))?;
    let end=offset("EndFragment:").ok_or_else(||anyhow!("HTML 缺少片段结束"))?;
    if start>=end || end>bytes.len() {return Err(anyhow!("HTML 片段偏移越界"));}
    Ok(std::str::from_utf8(&bytes[start..end])?.to_string())
}
#[cfg(test)] mod html_capture_tests {
    use super::*;
    #[test]
    fn generated_code_styles_do_not_turn_a_copied_word_into_html() {
        let html = r#"<pre class="shiki KCode" style="box-sizing:border-box;font-family:monospace;overflow:auto;background-color:transparent"><code><span style="color:var(--text-base);font-weight:bold">totals</span></code></pre>"#;
        let fragment = parse_cf_html(&build_cf_html(html)).unwrap();
        let draft = capture_text_formats(Some(fragment), Some("totals".into()), Some("Kingdee Lingee.exe".into())).unwrap();
        assert_eq!(draft.item_type, ClipboardItemType::Text);
        assert_eq!(draft.content.as_deref(), Some("totals"));
        assert_eq!(draft.preview, "totals");
        assert_eq!(draft.size_bytes, 6);
        assert_eq!(draft.source_app.as_deref(), Some("Kingdee Lingee.exe"));
    }

    #[test]
    fn plain_web_wrappers_preserve_the_exact_unicode_text() {
        let text = "  剪贴板 & totals\r\n\t第二行 <literal>  ";
        let html = "<div><p>剪贴板 &amp; totals</p><p>第二行 &lt;literal&gt;</p></div>";
        let draft = capture_text_formats(Some(html.into()), Some(text.into()), None).unwrap();
        assert_eq!(draft.item_type, ClipboardItemType::Text);
        assert_eq!(draft.content.as_deref(), Some(text));
        assert_eq!(draft.preview, "剪贴板 & totals 第二行 <literal>");
        assert_eq!(draft.size_bytes, text.len() as i64);
    }

    #[test]
    fn meaningful_rich_content_keeps_html_with_a_unicode_alternative() {
        for html in ["<pre><code>plain code</code></pre><span style=\"font-weight:700\">bold outside code</span>", "<span style=\"font-weight:700\">bold</span>", "<b>bold</b>", "<a href=\"https://example.test\">link</a>", "<table><tr><td>cell</td></tr></table>", "<img src=\"image.png\" alt=\"picture\">"] {
            let draft = capture_text_formats(Some(html.into()), Some("plain alternative".into()), None).unwrap();
            assert_eq!(draft.item_type, ClipboardItemType::Html, "{html}");
            assert_eq!(draft.content.as_deref(), Some(html));
        }
    }

    #[test]
    fn html_only_content_is_retained_and_unicode_without_html_is_literal_text() {
        let html = "<span>HTML-only content</span>";
        let draft = capture_text_formats(Some(html.into()), None, None).unwrap();
        assert_eq!(draft.item_type, ClipboardItemType::Html);
        assert_eq!(draft.content.as_deref(), Some(html));
        let text = "<b>this is typed text</b>";
        let draft = capture_text_formats(None, Some(text.into()), None).unwrap();
        assert_eq!(draft.item_type, ClipboardItemType::Text);
        assert_eq!(draft.content.as_deref(), Some(text));
        assert!(capture_text_formats(None, Some(" \r\n\t".into()), None).is_none());
        assert!(capture_text_formats(None, None, None).is_none());
    }

    #[test] fn unicode_fragment_offsets_are_bytes_and_bounds_are_checked() {
        let html="<b>剪贴板 &amp; test</b>";assert_eq!(parse_cf_html(&build_cf_html(html)).unwrap(),html);
        assert!(parse_cf_html(b"StartFragment:999\r\nEndFragment:1000\r\n").is_err());
        assert!(parse_cf_html(b"<html>not CF_HTML</html>").is_err());
    }
}

fn build_cf_html(fragment: &str) -> Vec<u8> {
    let header = |start_html: usize, end_html: usize, start_frag: usize, end_frag: usize| {
        format!(
            "Version:0.9\r\nStartHTML:{:010}\r\nEndHTML:{:010}\r\nStartFragment:{:010}\r\nEndFragment:{:010}\r\n",
            start_html, end_html, start_frag, end_frag
        )
    };
    let header_len = header(0, 0, 0, 0).len();
    let prefix = "<html><body>\r\n<!--StartFragment-->";
    let suffix = "<!--EndFragment-->\r\n</body></html>";

    let start_html = header_len;
    let start_fragment = header_len + prefix.len();
    let end_fragment = start_fragment + fragment.len();
    let end_html = end_fragment + suffix.len();

    let mut out = String::with_capacity(end_html);
    out.push_str(&header(start_html, end_html, start_fragment, end_fragment));
    out.push_str(prefix);
    out.push_str(fragment);
    out.push_str(suffix);
    out.into_bytes()
}

/// Return true when the current clipboard carries a Windows exclusion marker that
/// asks clipboard managers not to record it. Password managers (KeePass, 1Password,
/// Bitwarden, …) set these. Must be called while the clipboard is open.
fn is_history_excluded() -> bool {
    unsafe {
        let exclude_monitor = RegisterClipboardFormatW(
            wide_null("ExcludeClipboardContentFromMonitorProcessing").as_ptr(),
        );
        if exclude_monitor != 0 && IsClipboardFormatAvailable(exclude_monitor) != 0 {
            return true;
        }

        let can_include =
            RegisterClipboardFormatW(wide_null("CanIncludeInClipboardHistory").as_ptr());
        if can_include != 0 && IsClipboardFormatAvailable(can_include) != 0 {
            // Value is a DWORD; 0 means "do not include in history".
            if let Some(0) = read_clipboard_dword(can_include) {
                return true;
            }
        }
    }
    false
}

/// Read a 4-byte DWORD payload for a clipboard `format`, if present. Caller holds
/// the clipboard open.
unsafe fn read_clipboard_dword(format: u32) -> Option<u32> {
    let handle = GetClipboardData(format);
    if handle == Default::default() {
        return None;
    }
    if GlobalSize(handle) < 4 {
        return None;
    }
    let locked = GlobalLock(handle) as *const u8;
    if locked.is_null() {
        return None;
    }
    let bytes = std::slice::from_raw_parts(locked, 4);
    let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    GlobalUnlock(handle);
    Some(value)
}

fn run_message_window() -> Result<()> {
    unsafe {
        let class_name = wide_null("SuperClipboardListenerWindow");
        let mut window_class: WNDCLASSW = zeroed();
        window_class.lpfnWndProc = Some(window_proc);
        window_class.lpszClassName = class_name.as_ptr();

        if RegisterClassW(&window_class) == 0 {
            return Err(anyhow!("register clipboard listener window class"));
        }
        crate::diagnostics::info("clipboard: listener window class registered");

        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            wide_null("").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        );
        if hwnd == null_mut() {
            return Err(anyhow!("create clipboard listener window"));
        }
        crate::diagnostics::info("clipboard: listener message window created");

        if AddClipboardFormatListener(hwnd) == 0 {
            return Err(anyhow!("register clipboard listener"));
        }
        crate::diagnostics::info("clipboard: format listener registered");

        let mut message: MSG = zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&message);
        }
    }

    Ok(())
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLIPBOARDUPDATE => {
            let sequence = unsafe { GetClipboardSequenceNumber() };
            let decision = sequence_state()
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .classify_notification(sequence);
            if decision == SequenceDecision::Capture {
                if let Some(lock) = CLIPBOARD_EVENT_TX.get() {
                    if let Ok(guard) = lock.lock() {
                        if let Some(tx) = guard.as_ref() {
                            let _ = tx.send(sequence);
                        }
                    }
                }
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

struct ClipboardGuard;

impl ClipboardGuard {
    fn open() -> Result<Self> {
        let retry_delays = [
            Duration::from_millis(20),
            Duration::from_millis(40),
            Duration::from_millis(80),
            Duration::from_millis(120),
        ];

        for delay in retry_delays {
            unsafe {
                if OpenClipboard(null_mut()) != 0 {
                    return Ok(Self);
                }
            }
            thread::sleep(delay);
        }

        unsafe {
            if OpenClipboard(null_mut()) == 0 {
                return Err(anyhow!("open clipboard"));
            }
        }
        Ok(Self)
    }
}

impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

fn read_unicode_text() -> Result<Option<String>> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT as u32) == 0 {
            return Ok(None);
        }
        let handle = GetClipboardData(CF_UNICODETEXT as u32);
        if handle == Default::default() {
            return Err(anyhow!("get unicode text"));
        }
        read_unicode_handle(handle).map(Some)
    }
}

const MAX_CLIPBOARD_TEXT_BYTES: usize = 8 * 1024 * 1024;

fn read_unicode_handle(handle: HGLOBAL) -> Result<String> {
    unsafe {
        let bytes = GlobalSize(handle);
        anyhow::ensure!(bytes >= size_of::<u16>() && bytes % size_of::<u16>() == 0, "invalid clipboard UTF-16 allocation");
        anyhow::ensure!(bytes <= MAX_CLIPBOARD_TEXT_BYTES, "clipboard text exceeds 8 MiB size limit");
        let locked = GlobalLock(handle) as *const u16;
        anyhow::ensure!(!locked.is_null(), "lock clipboard Unicode text");
        struct Unlock(HGLOBAL);
        impl Drop for Unlock { fn drop(&mut self) { unsafe { GlobalUnlock(self.0); } } }
        let _unlock = Unlock(handle);
        // Only construct a slice over the allocation actually returned by Windows.
        let units = std::slice::from_raw_parts(locked, bytes / size_of::<u16>());
        let len = units.iter().position(|&unit| unit == 0).ok_or_else(|| anyhow!("clipboard Unicode text is not NUL terminated"))?;
        Ok(String::from_utf16_lossy(&units[..len]))
    }
}

#[cfg(test)]
mod text_boundary_security_tests {
    use super::*;
    #[test]
    fn security_unicode_read_is_bounded_by_the_actual_global_allocation() {
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, 4);
            assert!(!handle.is_null());
            let bytes = GlobalSize(handle);
            let pointer = GlobalLock(handle) as *mut u16;
            std::slice::from_raw_parts_mut(pointer, bytes / 2).fill(65);
            GlobalUnlock(handle);
            assert!(read_unicode_handle(handle).unwrap_err().to_string().contains("NUL"));
            let pointer = GlobalLock(handle) as *mut u16;
            *pointer.add(bytes / 2 - 1) = 0;
            GlobalUnlock(handle);
            assert_eq!(read_unicode_handle(handle).unwrap(), "A".repeat(bytes / 2 - 1));
            GlobalFree(handle);
        }
    }
    #[test]
    fn security_unicode_allocation_limit_is_checked_before_locking() {
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, MAX_CLIPBOARD_TEXT_BYTES + 2);
            assert!(!handle.is_null());
            assert!(read_unicode_handle(handle).unwrap_err().to_string().contains("size limit"));
            GlobalFree(handle);
        }
    }
}

fn process_preferred_dib<T, R, P>(mut read_format: R, mut process_dib: P) -> Result<Option<T>>
where
    R: FnMut(u32) -> Result<Option<Vec<u8>>>,
    P: FnMut(u32, Vec<u8>) -> Result<T>,
{
    let mut first_error = None;
    for format in [CF_DIBV5 as u32, CF_DIB as u32] {
        match read_format(format).and_then(|bytes| match bytes {
            Some(bytes) => process_dib(format, bytes).map(Some),
            None => Ok(None),
        }) {
            Ok(Some(value)) => return Ok(Some(value)),
            Ok(None) => {}
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(error);
                }
            }
        }
    }

    first_error.map_or(Ok(None), Err)
}

fn read_file_list() -> Result<Option<Vec<String>>> {
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP as u32) == 0 {
            return Ok(None);
        }

        let handle = GetClipboardData(CF_HDROP as u32);
        if handle == Default::default() {
            return Err(anyhow!("get file list"));
        }
        let hdrop = handle as HDROP;
        let count = DragQueryFileW(hdrop, u32::MAX, null_mut(), 0);
        if count == 0 {
            return Ok(None);
        }

        let mut files = Vec::with_capacity(count as usize);
        for index in 0..count {
            let len = DragQueryFileW(hdrop, index, null_mut(), 0);
            if len == 0 {
                continue;
            }

            let mut buffer = vec![0u16; len as usize + 1];
            let written = DragQueryFileW(hdrop, index, buffer.as_mut_ptr(), buffer.len() as u32);
            if written == 0 {
                continue;
            }
            files.push(String::from_utf16_lossy(&buffer[..written as usize]));
        }

        Ok(Some(files))
    }
}

unsafe fn read_global_bytes(format: u32) -> Result<Option<Vec<u8>>> {
    // Security: Limit maximum clipboard blob size to prevent memory exhaustion attacks
    const MAX_CLIPBOARD_BLOB_SIZE: usize = 500_000_000; // 500MB

    let handle = GetClipboardData(format);
    if handle == Default::default() {
        return Err(anyhow!("get clipboard data"));
    }
    let size = GlobalSize(handle);
    if size == 0 {
        return Ok(None);
    }

    if size > MAX_CLIPBOARD_BLOB_SIZE {
        crate::diagnostics::warn(format!(
            "clipboard: blob exceeds size limit ({} bytes)",
            size
        ));
        return Err(anyhow!(
            "clipboard data exceeds maximum size limit: {} bytes",
            size
        ));
    }

    let locked = GlobalLock(handle) as *const c_void;
    if locked.is_null() {
        return Ok(None);
    }

    let bytes = std::slice::from_raw_parts(locked as *const u8, size);
    let value = bytes.to_vec();
    GlobalUnlock(handle);
    Ok(Some(value))
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

struct ProcessHandle(HANDLE);

impl Drop for ProcessHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn executable_name_from_path(value: &str) -> Option<String> {
    Path::new(value)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn current_clipboard_source_app() -> Option<String> {
    unsafe {
        let owner = GetClipboardOwner();
        if owner.is_null() {
            return None;
        }

        let mut process_id = 0;
        GetWindowThreadProcessId(owner, &mut process_id);
        if process_id == 0 {
            return None;
        }

        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
        if process.is_null() {
            return None;
        }
        let process = ProcessHandle(process);
        let mut path = vec![0_u16; 32_768];
        let mut path_length = u32::try_from(path.len()).ok()?;
        if QueryFullProcessImageNameW(process.0, 0, path.as_mut_ptr(), &mut path_length) == 0 {
            return None;
        }

        let path = String::from_utf16(&path[..usize::try_from(path_length).ok()?]).ok()?;
        executable_name_from_path(&path)
    }
}

#[cfg(test)]
mod source_app_tests {
    use super::executable_name_from_path;

    #[test]
    fn source_app_keeps_only_the_executable_file_name() {
        assert_eq!(
            executable_name_from_path(r"C:\Program Files\Microsoft VS Code\Code.exe").as_deref(),
            Some("Code.exe")
        );
        assert_eq!(executable_name_from_path(""), None);
    }
}

#[cfg(test)]
mod dib_candidate_tests {
    use super::{process_preferred_dib, CF_DIB, CF_DIBV5};
    use anyhow::{anyhow, Result};

    #[test]
    fn malformed_v5_falls_back_to_valid_legacy_dib() {
        let mut reads = Vec::new();
        let mut processed = Vec::new();

        let result = process_preferred_dib(
            |format: u32| -> Result<Option<Vec<u8>>> {
                reads.push(format);
                Ok(Some(vec![format as u8]))
            },
            |format: u32, _bytes: Vec<u8>| -> Result<&'static str> {
                processed.push(format);
                if format == CF_DIBV5 as u32 {
                    Err(anyhow!("malformed V5 DIB"))
                } else {
                    Ok("legacy DIB")
                }
            },
        )
        .expect("legacy candidate succeeds");

        assert_eq!(result, Some("legacy DIB"));
        assert_eq!(reads, vec![CF_DIBV5 as u32, CF_DIB as u32]);
        assert_eq!(processed, vec![CF_DIBV5 as u32, CF_DIB as u32]);
    }

    #[test]
    fn valid_v5_short_circuits_legacy_dib() {
        let mut reads = Vec::new();
        let mut processed = Vec::new();

        let result = process_preferred_dib(
            |format: u32| -> Result<Option<Vec<u8>>> {
                reads.push(format);
                Ok(Some(vec![5]))
            },
            |format: u32, _bytes: Vec<u8>| -> Result<&'static str> {
                processed.push(format);
                Ok("V5 DIB")
            },
        )
        .expect("V5 candidate succeeds");

        assert_eq!(result, Some("V5 DIB"));
        assert_eq!(reads, vec![CF_DIBV5 as u32]);
        assert_eq!(processed, vec![CF_DIBV5 as u32]);
    }

    #[test]
    fn both_processing_failures_return_the_first_error() {
        let mut reads = Vec::new();
        let mut processed = Vec::new();

        let error = process_preferred_dib(
            |format: u32| -> Result<Option<Vec<u8>>> {
                reads.push(format);
                Ok(Some(vec![format as u8]))
            },
            |format: u32, _bytes: Vec<u8>| -> Result<()> {
                processed.push(format);
                if format == CF_DIBV5 as u32 {
                    Err(anyhow!("malformed V5 DIB"))
                } else {
                    Err(anyhow!("malformed legacy DIB"))
                }
            },
        )
        .expect_err("both candidates should fail");

        assert_eq!(error.to_string(), "malformed V5 DIB");
        assert_eq!(reads, vec![CF_DIBV5 as u32, CF_DIB as u32]);
        assert_eq!(processed, vec![CF_DIBV5 as u32, CF_DIB as u32]);
    }
}

#[cfg(test)]
mod dib_fallback_tests {
    use super::{process_preferred_dib, CF_DIB, CF_DIBV5};
    use anyhow::anyhow;

    #[test]
    fn v5_success_does_not_read_legacy_dib() {
        let mut reads = Vec::new();

        let result = process_preferred_dib(
            |format| {
                reads.push(format);
                if format == CF_DIBV5 as u32 {
                    Ok(Some(vec![5]))
                } else {
                    panic!("legacy DIB should not be read")
                }
            },
            |_format, bytes| Ok(bytes),
        )
        .expect("read succeeds");

        assert_eq!(result, Some(vec![5]));
        assert_eq!(reads, vec![CF_DIBV5 as u32]);
    }

    #[test]
    fn v5_none_falls_back_to_legacy_dib() {
        let mut reads = Vec::new();

        let result = process_preferred_dib(
            |format| {
                reads.push(format);
                if format == CF_DIBV5 as u32 {
                    Ok(None)
                } else {
                    Ok(Some(vec![4]))
                }
            },
            |_format, bytes| Ok(bytes),
        )
        .expect("legacy read succeeds");

        assert_eq!(result, Some(vec![4]));
        assert_eq!(reads, vec![CF_DIBV5 as u32, CF_DIB as u32]);
    }

    #[test]
    fn v5_error_falls_back_to_legacy_dib() {
        let mut reads = Vec::new();

        let result = process_preferred_dib(
            |format| {
                reads.push(format);
                if format == CF_DIBV5 as u32 {
                    Err(anyhow!("V5 read failed"))
                } else {
                    Ok(Some(vec![4]))
                }
            },
            |_format, bytes| Ok(bytes),
        )
        .expect("legacy read succeeds");

        assert_eq!(result, Some(vec![4]));
        assert_eq!(reads, vec![CF_DIBV5 as u32, CF_DIB as u32]);
    }

    #[test]
    fn both_unavailable_returns_none() {
        let mut reads = Vec::new();

        let result = process_preferred_dib(
            |format| {
                reads.push(format);
                Ok(None)
            },
            |_format, bytes: Vec<u8>| Ok(bytes),
        )
        .expect("unavailable formats are not an error");

        assert_eq!(result, None);
        assert_eq!(reads, vec![CF_DIBV5 as u32, CF_DIB as u32]);
    }

    #[test]
    fn both_fail_returns_first_error() {
        let mut reads = Vec::new();

        let error = process_preferred_dib(
            |format| {
                reads.push(format);
                if format == CF_DIBV5 as u32 {
                    Err(anyhow!("V5 read failed"))
                } else {
                    Err(anyhow!("legacy DIB read failed"))
                }
            },
            |_format, bytes: Vec<u8>| Ok(bytes),
        )
        .expect_err("both reads should fail");

        assert_eq!(error.to_string(), "V5 read failed");
        assert_eq!(reads, vec![CF_DIBV5 as u32, CF_DIB as u32]);
    }
}

// Runtime verification of the write-back paths against the REAL system clipboard.
// These are #[ignore] because they clobber the user's clipboard and are racy under
// parallel CI; run explicitly with:
//   cargo test --manifest-path src-tauri/Cargo.toml -- --ignored --test-threads=1 clipboard_roundtrip
#[cfg(test)]
mod clipboard_roundtrip_tests {
    use super::*;

    fn minimal_dib() -> Vec<u8> {
        // BITMAPINFOHEADER (40 bytes, 1x1 32bpp BI_RGB) + one BGRA pixel.
        let mut dib = vec![0u8; 40];
        dib[0] = 40; // biSize = 40
        dib[4] = 1; // biWidth = 1
        dib[8] = 1; // biHeight = 1
        dib[12] = 1; // biPlanes = 1
        dib[14] = 32; // biBitCount = 32
        dib.extend_from_slice(&[0x11, 0x22, 0x33, 0xFF]); // one pixel
        dib
    }

    #[test]
    #[ignore]
    fn clipboard_roundtrip_image_dib() {
        let dib = minimal_dib();
        write_dib_to_clipboard(&dib).expect("write dib");

        let read = {
            let _guard = ClipboardGuard::open().expect("open clipboard");
            unsafe { read_global_bytes(CF_DIB as u32) }
                .expect("read dib")
                .expect("dib present")
        };
        // GlobalSize may pad the allocation, so compare the payload prefix.
        assert!(read.len() >= dib.len());
        assert_eq!(&read[..dib.len()], &dib[..]);
    }

    #[test]
    #[ignore]
    fn clipboard_roundtrip_files() {
        let paths = vec!["C:\\Windows\\notepad.exe".to_string()];
        write_files_to_clipboard(&paths).expect("write files");

        let read = {
            let _guard = ClipboardGuard::open().expect("open clipboard");
            read_file_list()
                .expect("read files")
                .expect("files present")
        };
        assert_eq!(read, paths);
    }

    #[test]
    #[ignore]
    fn clipboard_roundtrip_html_with_plain_fallback() {
        let html = "<b>hello</b>";
        let plain = "hello";
        write_html_to_clipboard(html, plain).expect("write html");

        let text = {
            let _guard = ClipboardGuard::open().expect("open clipboard");
            read_unicode_text()
                .expect("read text")
                .expect("text present")
        };
        assert_eq!(text, plain);

        let cf_html = unsafe { RegisterClipboardFormatW(wide_null("HTML Format").as_ptr()) };
        let html_bytes = {
            let _guard = ClipboardGuard::open().expect("open clipboard");
            unsafe { read_global_bytes(cf_html) }
                .expect("read cf_html")
                .expect("cf_html present")
        };
        let rendered = String::from_utf8_lossy(&html_bytes);
        assert!(rendered.contains("StartFragment"), "missing CF_HTML header");
        assert!(rendered.contains(html), "fragment not preserved");
    }
}

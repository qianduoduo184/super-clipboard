use super::{
    engine::{parse_results, RawPage},
    EngineStatus, SearchRequest, Sort,
};
use std::cell::RefCell;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    OnceLock,
};
use std::time::{Duration, Instant};
use std::path::{Path, PathBuf};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WPARAM},
    System::{DataExchange::COPYDATASTRUCT, LibraryLoader::GetModuleHandleW,
        Threading::{OpenProcess, QueryFullProcessImageNameW, GetExitCodeProcess, PROCESS_QUERY_LIMITED_INFORMATION}},
    UI::WindowsAndMessaging::*,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn everything() -> HWND {
    unsafe {
        FindWindowW(
            wide("EVERYTHING_TASKBAR_NOTIFICATION").as_ptr(),
            std::ptr::null(),
        )
    }
}

#[cfg(test)]
mod security_tests {
    use super::*;

    #[test]
    fn security_ipc_checks_process_sender_challenge_and_replay_before_copying() {
        let window = ReplyWindow::new().unwrap();
        let expected = std::env::current_exe().unwrap();
        assert!(peer(window.0, Some(Path::new(env!("CARGO_MANIFEST_DIR")))).is_err());
        let authenticated = peer(window.0, Some(&expected)).unwrap();
        assert!(authenticated.matches_sender(window.0 as usize));
        let id = 0x79da172busize;
        PENDING.with(|pending| *pending.borrow_mut() = Some(Pending {id, bytes: None, peer: authenticated}));
        let mut bytes = vec![1u8, 2, 3, 4];
        let mut data = COPYDATASTRUCT {dwData: id + 1, cbData: bytes.len() as u32, lpData: bytes.as_mut_ptr().cast()};
        let send = |data: &COPYDATASTRUCT, sender: usize| unsafe {window_proc(window.0, WM_COPYDATA, sender, data as *const _ as isize)};
        assert_eq!(send(&data, window.0 as usize), 0);
        data.dwData = id;
        assert_eq!(send(&data, 0), 0);
        PENDING.with(|pending| pending.borrow_mut().as_mut().unwrap().peer.pid += 1);
        assert_eq!(send(&data, window.0 as usize), 0);
        PENDING.with(|pending| pending.borrow_mut().as_mut().unwrap().peer.pid -= 1);
        data.cbData = 4 * 1024 * 1024 + 1;
        assert_eq!(send(&data, window.0 as usize), 0);
        data.cbData = bytes.len() as u32;
        assert_eq!(send(&data, window.0 as usize), 1);
        assert_eq!(send(&data, window.0 as usize), 0);
        assert_eq!(PENDING.with(|pending| pending.borrow().as_ref().unwrap().bytes.clone()).unwrap(), bytes);
    }
}
fn probe(hwnd: HWND, id: usize, param: isize) -> Option<usize> {
    let mut result = 0usize;
    let ok = unsafe {
        SendMessageTimeoutW(hwnd, WM_USER, id, param, SMTO_ABORTIFHUNG, 500, &mut result)
    };
    (ok != 0).then_some(result)
}
struct Peer { hwnd: usize, pid: u32, process: HANDLE }
impl Drop for Peer { fn drop(&mut self) {unsafe {CloseHandle(self.process);}} }
fn peer(hwnd: HWND, expected: Option<&Path>) -> Result<Peer, String> {
    let expected = expected.ok_or("请选择可信的 Everything.exe 完整路径")?.canonicalize().map_err(|_|"Everything 路径不可用")?;
    let mut pid = 0;
    unsafe {GetWindowThreadProcessId(hwnd, &mut pid);}
    if pid == 0 { return Err("Everything 窗口没有有效的进程身份".into()); }
    let process = unsafe {OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)};
    if process.is_null() { return Err("无法验证 Everything 进程，请检查权限".into()); }
    let peer = Peer {hwnd: hwnd as usize, pid, process};
    let mut buffer = vec![0u16; 32_768]; let mut size = buffer.len() as u32;
    if unsafe {QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut size)} == 0 { return Err("无法读取 Everything 进程路径".into()); }
    let actual = PathBuf::from(String::from_utf16_lossy(&buffer[..size as usize])).canonicalize().map_err(|_|"Everything 进程路径不可用")?;
    if !actual.to_string_lossy().eq_ignore_ascii_case(&expected.to_string_lossy()) { return Err("Everything 窗口进程与配置的程序不匹配".into()); }
    Ok(peer)
}
impl Peer {
    fn matches_sender(&self, sender: usize) -> bool {
        if sender != self.hwnd { return false; }
        let mut pid = 0; let mut exit = 0;
        unsafe {GetWindowThreadProcessId(sender as HWND, &mut pid);}
        pid == self.pid && unsafe {GetExitCodeProcess(self.process, &mut exit)} != 0 && exit == 259
    }
}
pub fn status(path: Option<String>) -> EngineStatus {
    let hwnd = everything();
    let mut s = EngineStatus {
        state: if path.is_some() {
            "not_running"
        } else {
            "not_installed"
        }
        .into(),
        exe_path: path,
        version: None,
        index_ready: false,
        fast_sorts: vec![],
        message: "请启动已安装的 Everything，或选择 Everything.exe".into(),
    };
    if hwnd.is_null() {
        return s;
    }
    if let Err(error) = peer(hwnd, s.exe_path.as_deref().map(Path::new)) {
        s.state = "error".into(); s.message = error; return s;
    }
    let Some(major) = probe(hwnd, 0, 0) else {
        s.state = "error".into();
        s.message = "Everything 没有响应，请重试".into();
        return s;
    };
    let minor = probe(hwnd, 1, 0).unwrap_or(0);
    let revision = probe(hwnd, 2, 0).unwrap_or(0);
    let build = probe(hwnd, 3, 0).unwrap_or(0);
    s.version = Some(format!("{major}.{minor}.{revision}.{build}"));
    if (major, minor, revision) < (1, 4, 1) {
        s.state = "unsupported".into();
        s.message = "需要 Everything 1.4.1 或更高版本".into();
        return s;
    }
    s.index_ready = probe(hwnd, 401, 0) == Some(1);
    s.fast_sorts = [
        Sort::NameAsc,
        Sort::NameDesc,
        Sort::PathAsc,
        Sort::ModifiedAsc,
        Sort::ModifiedDesc,
        Sort::SizeDesc,
    ]
    .into_iter()
    .filter(|sort| probe(hwnd, 410, sort.code() as isize) == Some(1))
    .collect();
    if !s.fast_sorts.contains(&Sort::NameAsc) {
        s.fast_sorts.push(Sort::NameAsc);
    }
    s.state = if s.index_ready { "ready" } else { "loading" }.into();
    s.message = if s.index_ready {
        "Everything 索引已就绪"
    } else {
        "Everything 正在加载索引，请稍后重试"
    }
    .into();
    s
}
struct Pending {
    id: usize,
    bytes: Option<Vec<u8>>,
    peer: Peer,
}
thread_local! {static PENDING:RefCell<Option<Pending>>=const{RefCell::new(None)};}
unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && l != 0 {
        let data = &*(l as *const COPYDATASTRUCT);
        if data.cbData <= 4 * 1024 * 1024 && !data.lpData.is_null() {
            let accepted = PENDING.with(|pending| {
                let mut pending = pending.borrow_mut();
                if let Some(slot) = pending.as_mut() {
                    if slot.id == data.dwData && slot.bytes.is_none() && slot.peer.matches_sender(w) {
                        slot.bytes = Some(
                            std::slice::from_raw_parts(
                                data.lpData as *const u8,
                                data.cbData as usize,
                            )
                            .to_vec(),
                        );
                        return true;
                    }
                }
                false
            });
            return isize::from(accepted);
        }
        return 0;
    }
    DefWindowProcW(hwnd, msg, w, l)
}
struct ReplyWindow(HWND);
impl ReplyWindow {
    fn new() -> Result<Self, String> {
        static CLASS: OnceLock<Vec<u16>> = OnceLock::new();
        let name = CLASS.get_or_init(|| {
            wide(&format!(
                "super-clipboard-everything-{}",
                std::process::id()
            ))
        });
        let instance = unsafe { GetModuleHandleW(std::ptr::null()) };
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: name.as_ptr(),
            ..unsafe { std::mem::zeroed() }
        };
        unsafe {
            RegisterClassW(&class);
        }
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                name.as_ptr(),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err("无法创建 Everything 查询窗口".into());
        }
        Ok(Self(hwnd))
    }
}
impl Drop for ReplyWindow {
    fn drop(&mut self) {
        PENDING.with(|s| *s.borrow_mut() = None);
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

pub fn query(
    request: &SearchRequest,
    expression: &str,
    limit: u32,
    sequence: u64,
    latest: &AtomicU64,
    executable: Option<&Path>,
) -> Result<RawPage, String> {
    let engine = everything();
    if engine.is_null() {
        return Err("Everything 未运行，请启动后重试".into());
    }
    let peer = peer(engine, executable)?;
    if probe(engine, 401, 0) != Some(1) {
        return Err("Everything 索引尚未就绪".into());
    }
    let receiver = ReplyWindow::new()?;
    use ring::rand::{SecureRandom, SystemRandom};
    let mut challenge = [0u8; 4];
    SystemRandom::new().fill(&mut challenge).map_err(|_|"无法创建 IPC 随机请求编号")?;
    let id = u32::from_le_bytes(challenge).max(1) as usize;
    PENDING.with(|p| *p.borrow_mut() = Some(Pending { id, bytes: None, peer }));
    let mut flags = 4u32;
    if probe(engine, 411, 1) == Some(1) {
        flags |= 0x10;
    }
    if probe(engine, 411, 4) == Some(1) {
        flags |= 0x40;
    }
    let sort = request.sort;
    let mut packet = Vec::new();
    for field in [
        receiver.0 as usize as u32,
        id as u32,
        0,
        request.offset,
        limit,
        flags,
        sort.code(),
    ] {
        packet.extend_from_slice(&field.to_le_bytes());
    }
    for c in wide(expression) {
        packet.extend_from_slice(&c.to_le_bytes());
    }
    let data = COPYDATASTRUCT {
        dwData: 18,
        cbData: packet.len() as u32,
        lpData: packet.as_ptr() as *mut std::ffi::c_void,
    };
    let mut accepted = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            engine,
            WM_COPYDATA,
            receiver.0 as usize,
            &data as *const _ as isize,
            SMTO_ABORTIFHUNG,
            1000,
            &mut accepted,
        )
    };
    if sent == 0 || accepted == 0 {
        return Err("Everything 查询发送失败，请检查版本、权限或重启 Everything".into());
    }
    let start = Instant::now();
    loop {
        if latest.load(Ordering::SeqCst) != sequence {
            return Err("SEARCH_SUPERSEDED".into());
        }
        if let Some(bytes) = PENDING.with(|p| p.borrow_mut().as_mut().and_then(|s| s.bytes.take()))
        {
            return parse_results(&bytes, limit);
        }
        if start.elapsed() > Duration::from_secs(5) {
            return Err("Everything 搜索超时，请缩小范围或重试".into());
        }
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        while unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) } != 0 {
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

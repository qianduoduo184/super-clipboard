use super::{EngineStatus, FileResult, SearchRequest, Sort};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc, Arc, Mutex,
};

pub struct RawPage {
    pub items: Vec<FileResult>,
    pub total: u32,
    pub sort: Sort,
}
struct Job {
    sequence: u64,
    request: SearchRequest,
    expression: String,
    limit: u32,
    reply: mpsc::Sender<Result<RawPage, String>>,
    executable: Option<PathBuf>,
}
pub struct Engine {
    sender: mpsc::Sender<Job>,
    latest: Arc<AtomicU64>,
    active_request: Mutex<Option<u64>>,
}
impl Engine {
    pub fn new() -> Self {
        let (sender, receiver) = mpsc::channel::<Job>();
        let latest = Arc::new(AtomicU64::new(0));
        let sequence = latest.clone();
        std::thread::Builder::new()
            .name("everything-ipc".into())
            .spawn(move || {
                while let Ok(job) = receiver.recv() {
                    if job.sequence != sequence.load(Ordering::SeqCst) {
                        let _ = job.reply.send(Err("SEARCH_SUPERSEDED".into()));
                        continue;
                    }
                    #[cfg(windows)]
                    let result = super::win::query(
                        &job.request,
                        &job.expression,
                        job.limit,
                        job.sequence,
                        &sequence,
                        job.executable.as_deref(),
                    );
                    #[cfg(not(windows))]
                    let result = {
                        let _ = (&job.request, &job.expression, job.limit);
                        Err("Everything 文件搜索仅支持 Windows".into())
                    };
                    let _ = job.reply.send(result);
                }
            })
            .expect("unable to start Everything IPC worker");
        Self { sender, latest, active_request: Mutex::new(None) }
    }
    pub fn cancel(&self) {
        let mut active = self.active_request.lock().unwrap_or_else(|e| e.into_inner());
        *active = None;
        self.latest.fetch_add(1, Ordering::SeqCst);
    }
    pub fn begin(&self) -> u64 {
        self.begin_request(0)
    }
    pub fn begin_request(&self, request_id: u64) -> u64 {
        let mut active = self.active_request.lock().unwrap_or_else(|e| e.into_inner());
        *active = Some(request_id);
        self.latest.fetch_add(1, Ordering::SeqCst) + 1
    }
    pub fn cancel_request(&self, request_id: u64) -> bool {
        let mut active = self.active_request.lock().unwrap_or_else(|e| e.into_inner());
        if *active != Some(request_id) { return false; }
        *active = None;
        self.latest.fetch_add(1, Ordering::SeqCst);
        true
    }
    pub fn query(
        &self,
        request: &SearchRequest,
        expression: String,
        limit: u32,
        sequence: u64,
        executable: Option<PathBuf>,
    ) -> Result<RawPage, String> {
        if self.latest.load(Ordering::SeqCst) != sequence {
            return Err("SEARCH_SUPERSEDED".into());
        }
        let (reply, rx) = mpsc::channel();
        self.sender
            .send(Job {
                sequence,
                request: request.clone(),
                expression,
                limit,
                reply,
                executable,
            })
            .map_err(|_| "文件搜索线程不可用")?;
        rx.recv_timeout(std::time::Duration::from_secs(7))
            .map_err(|_| "搜索超时，请缩小范围或重试")?
    }
}
pub fn executable(configured: Option<&str>) -> Option<PathBuf> {
    if let Some(path) = configured {
        let path = PathBuf::from(path);
        return crate::system::settings::validate_everything_path(&path, true).is_ok().then_some(path);
    }
    let mut paths = Vec::new();
    for key in ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = std::env::var_os(key) {
            paths.push(
                PathBuf::from(root)
                    .join("Everything")
                    .join("Everything.exe"),
            );
        }
    }
    paths.into_iter().find(|p| crate::system::settings::validate_everything_path(p, true).is_ok())
}
pub fn status(configured: Option<&str>) -> EngineStatus {
    let path = executable(configured).map(|p| p.to_string_lossy().into_owned());
    #[cfg(windows)]
    {
        super::win::status(path)
    }
    #[cfg(not(windows))]
    {
        EngineStatus {
            state: "unsupported".into(),
            exe_path: path,
            version: None,
            index_ready: false,
            fast_sorts: vec![],
            message: "Everything 文件搜索仅支持 Windows".into(),
        }
    }
}
pub fn start(configured: Option<&str>) -> Result<(), String> {
    let path = executable(configured).ok_or("未找到 Everything，请选择已安装的 Everything.exe")?;
    if status(configured).state == "ready" {
        return Ok(());
    }
    let mut command = std::process::Command::new(path);
    command.arg("-startup");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command
        .spawn()
        .map_err(|e| format!("启动 Everything 失败：{e}"))?;
    Ok(())
}

pub(super) fn parse_results(bytes: &[u8], limit: u32) -> Result<RawPage, String> {
    fn u32_at(b: &[u8], p: usize) -> Result<u32, String> {
        b.get(p..p + 4)
            .and_then(|s| s.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or("Everything 返回了不完整的数据".into())
    }
    fn u64_at(b: &[u8], p: usize) -> Result<u64, String> {
        b.get(p..p + 8)
            .and_then(|s| s.try_into().ok())
            .map(u64::from_le_bytes)
            .ok_or("Everything 返回了不完整的数据".into())
    }
    let total = u32_at(bytes, 0)?;
    let count = u32_at(bytes, 4)?;
    let flags = u32_at(bytes, 12)?;
    let sort = Sort::from_code(u32_at(bytes, 16)?);
    if count > limit
        || flags & !0x54 != 0
        || flags & 4 == 0
        || 20 + count as usize * 8 > bytes.len()
    {
        return Err("Everything 返回了无效的结果结构".into());
    }
    let mut items = Vec::with_capacity(count as usize);
    for i in 0..count as usize {
        let is_directory = u32_at(bytes, 20 + i * 8)? & 7 != 0;
        let mut p = u32_at(bytes, 24 + i * 8)? as usize;
        if p < 20 + count as usize * 8 {
            return Err("Everything 返回了无效的文件偏移".into());
        }
        let length = u32_at(bytes, p)? as usize;
        p += 4;
        if length > 32767 {
            return Err("Everything 返回的路径过长".into());
        }
        let text = bytes
            .get(p..p + (length + 1) * 2)
            .ok_or("Everything 返回了不完整的路径")?;
        if text[text.len() - 2..] != [0, 0] {
            return Err("Everything 返回的路径缺少终止符".into());
        }
        let words: Vec<u16> = text[..length * 2]
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect();
        let path =
            String::from_utf16(&words).map_err(|_| "Everything 返回了无效的 Unicode 路径")?;
        p += (length + 1) * 2;
        if !std::path::Path::new(&path).is_absolute()
            || path.contains('\0')
            || path.starts_with("\\\\.\\")
        {
            return Err("Everything 返回了非文件系统路径".into());
        }
        let size = if flags & 0x10 != 0 {
            let v = u64_at(bytes, p)?;
            p += 8;
            (!is_directory && v != u64::MAX).then_some(v)
        } else {
            None
        };
        let modified_at = if flags & 0x40 != 0 {
            let v = u64_at(bytes, p)?;
            if v == 0 {
                None
            } else {
                Some((v / 10_000) as i64 - 11_644_473_600_000)
            }
        } else {
            None
        };
        let file = std::path::Path::new(&path);
        items.push(FileResult {
            token: String::new(),
            name: file
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.clone()),
            extension: if is_directory {
                String::new()
            } else {
                file.extension()
                    .map(|s| s.to_string_lossy().to_lowercase())
                    .unwrap_or_default()
            },
            full_path: path,
            is_directory,
            size,
            modified_at,
            created_at: None,
        });
    }
    Ok(RawPage { items, total, sort })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_page_cancellation_cannot_supersede_a_new_search() {
        let engine = Engine::new();
        engine.begin_request(41);
        let current = engine.begin_request(42);
        assert!(!engine.cancel_request(41));
        assert_eq!(engine.latest.load(Ordering::SeqCst), current);
        assert!(engine.cancel_request(42));
        assert_ne!(engine.latest.load(Ordering::SeqCst), current);
        let next = engine.begin_request(43);
        assert!(!engine.cancel_request(42));
        assert_eq!(engine.latest.load(Ordering::SeqCst), next);
    }
    #[test]
    fn custom_executable_path_survives_restart_and_overrides_automatic_detection() {
        let root = std::env::temp_dir().join(format!("super-clipboard-custom-engine-{}", uuid::Uuid::new_v4()));
        let folder = root.join("自定义安装 with spaces");
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("Everything.exe");
        std::fs::write(&program, b"path resolution fixture").unwrap();
        let mut settings = crate::system::settings::AppSettings::default();
        settings.file_search.everything_path = Some(program.to_string_lossy().into_owned());
        settings.save(&root.join("settings.json")).unwrap();
        let restored = crate::system::settings::AppSettings::load(&root.join("settings.json")).unwrap();
        assert_eq!(executable(restored.file_search.everything_path.as_deref()), Some(program.clone()));
        std::fs::remove_file(program).unwrap();
        assert_eq!(executable(restored.file_search.everything_path.as_deref()), None);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn malformed_ipc_is_rejected() {
        assert!(parse_results(&[], 50).is_err());
        let mut b = vec![0; 28];
        b[4..8].copy_from_slice(&201u32.to_le_bytes());
        assert!(parse_results(&b, 50).is_err());
    }
    #[test]
    fn empty_page_retains_real_total() {
        let mut b = vec![0; 20];
        b[..4].copy_from_slice(&3_000_000u32.to_le_bytes());
        b[12..16].copy_from_slice(&4u32.to_le_bytes());
        b[16..20].copy_from_slice(&14u32.to_le_bytes());
        let page = parse_results(&b, 50).unwrap();
        assert_eq!(page.total, 3_000_000);
        assert!(page.items.is_empty());
        assert_eq!(page.sort, Sort::ModifiedDesc);
    }
}

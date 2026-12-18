//! Local file search uses the existing Everything index; previews never enter the
//! clipboard database. IPC definitions: https://www.voidtools.com/support/everything/sdk/
mod engine;
mod preview;
mod protocol;
#[cfg(windows)]
mod win;

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

pub use engine::{start, status};
pub use preview::{FilePreview, PreviewRequest};
pub use protocol::media_response;

#[derive(Debug, Clone, Deserialize, Serialize, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    #[default]
    All,
    Folders,
    Word,
    Ppt,
    Excel,
    Pdf,
    Txt,
    Images,
    Archives,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    ModifiedDesc,
    ModifiedAsc,
    NameAsc,
    NameDesc,
    SizeDesc,
    PathAsc,
}
impl Sort {
    pub fn code(self) -> u32 {
        match self {
            Self::NameAsc => 1,
            Self::NameDesc => 2,
            Self::PathAsc => 3,
            Self::SizeDesc => 6,
            Self::ModifiedAsc => 13,
            Self::ModifiedDesc => 14,
        }
    }
    pub fn from_code(code: u32) -> Self {
        match code {
            2 => Self::NameDesc,
            3 => Self::PathAsc,
            6 => Self::SizeDesc,
            13 => Self::ModifiedAsc,
            14 => Self::ModifiedDesc,
            _ => Self::NameAsc,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub state: String,
    pub exe_path: Option<String>,
    pub version: Option<String>,
    pub index_ready: bool,
    pub fast_sorts: Vec<Sort>,
    pub message: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchRequest {
    pub request_id: u64,
    pub query: String,
    pub root_path: Option<String>,
    pub category: Category,
    pub sort: Sort,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileResult {
    pub token: String,
    pub name: String,
    pub full_path: String,
    pub extension: String,
    pub is_directory: bool,
    pub size: Option<u64>,
    pub modified_at: Option<i64>,
    pub created_at: Option<i64>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub request_id: u64,
    pub items: Vec<FileResult>,
    pub total: u32,
    pub next_offset: Option<u32>,
    pub effective_sort: Sort,
    pub elapsed_ms: u64,
}

#[derive(Clone)]
pub(super) struct RegisteredFile {
    pub path: PathBuf,
    pub result: FileResult,
    pub expires: Instant,
}
#[derive(Clone)]
pub(super) struct Media {
    pub path: PathBuf,
    pub mime: &'static str,
    pub expires: Instant,
}
#[derive(Default)]
struct Registry {
    files: HashMap<String, RegisteredFile>,
    order: VecDeque<String>,
    media: HashMap<String, Media>,
}

pub struct FileSearchState {
    engine: engine::Engine,
    registry: Mutex<Registry>,
    pub preview_sequence: AtomicU64,
    pub preview_slots: Arc<tokio::sync::Semaphore>,
    pub media_slots: Arc<tokio::sync::Semaphore>,
    pub resource_dir: PathBuf,
}
impl FileSearchState {
    pub fn new(resource_dir: PathBuf) -> Self {
        Self {
            engine: engine::Engine::new(),
            registry: Mutex::new(Registry::default()),
            preview_sequence: AtomicU64::new(0),
            preview_slots: Arc::new(tokio::sync::Semaphore::new(2)),
            media_slots: Arc::new(tokio::sync::Semaphore::new(4)),
            resource_dir,
        }
    }
    pub fn cancel(&self) {
        self.engine.cancel();
        self.preview_sequence.fetch_add(1, Ordering::SeqCst);
    }
    pub fn begin_search(&self) -> u64 {
        self.engine.begin()
    }
    pub fn begin_search_request(&self, request_id: u64) -> u64 {
        self.engine.begin_request(request_id)
    }
    pub fn cancel_request(&self, request_id: u64) {
        if self.engine.cancel_request(request_id) {
            self.preview_sequence.fetch_add(1, Ordering::SeqCst);
        }
    }
    pub fn search(&self, request: SearchRequest, sequence: u64) -> Result<SearchPage, String> {
        self.search_with_executable(request, sequence, None)
    }
    pub fn search_with_executable(&self, request: SearchRequest, sequence: u64, configured: Option<&str>) -> Result<SearchPage, String> {
        let expression = build_expression(&request)?;
        let limit = request.limit.clamp(1, 200);
        let started = Instant::now();
        let raw = self.engine.query(&request, expression, limit, sequence, engine::executable(configured))?;
        let mut registry = self.registry.lock().map_err(|_| "文件搜索状态不可用")?;
        let mut items = raw.items;
        for item in &mut items {
            item.token = uuid::Uuid::new_v4().to_string();
            registry.files.insert(
                item.token.clone(),
                RegisteredFile {
                    path: PathBuf::from(&item.full_path),
                    result: item.clone(),
                    expires: Instant::now() + Duration::from_secs(600),
                },
            );
            registry.order.push_back(item.token.clone());
        }
        while registry.order.len() > 1000 {
            if let Some(old) = registry.order.pop_front() {
                registry.files.remove(&old);
            }
        }
        let end = request.offset.saturating_add(items.len() as u32);
        Ok(SearchPage {
            request_id: request.request_id,
            items,
            total: raw.total,
            next_offset: (end < raw.total).then_some(end),
            effective_sort: raw.sort,
            elapsed_ms: started.elapsed().as_millis() as u64,
        })
    }
    pub(super) fn registered(&self, token: &str) -> Result<RegisteredFile, String> {
        let registry = self.registry.lock().map_err(|_| "文件搜索状态不可用")?;
        registry
            .files
            .get(token)
            .filter(|f| f.expires > Instant::now())
            .cloned()
            .ok_or_else(|| "结果已过期，请刷新搜索".into())
    }
    pub fn detail(&self, token: &str) -> Result<FileResult, String> {
        let file = self.registered(token)?;
        let metadata = std::fs::metadata(&file.path)
            .map_err(|e| format!("文件无法访问（可能已删除或无权限）：{e}"))?;
        let mut result = file.result;
        result.size = (!metadata.is_dir()).then_some(metadata.len());
        result.is_directory = metadata.is_dir();
        result.modified_at = metadata.modified().ok().and_then(system_time_ms);
        result.created_at = metadata.created().ok().and_then(system_time_ms);
        Ok(result)
    }
    pub fn path(&self, token: &str) -> Result<PathBuf, String> {
        let file = self.registered(token)?;
        std::fs::canonicalize(file.path).map_err(|e| format!("文件无法访问：{e}"))
    }
    pub(super) fn media(&self, path: PathBuf, mime: &'static str) -> Result<String, String> {
        let mut registry = self.registry.lock().map_err(|_| "预览状态不可用")?;
        registry.media.retain(|_, m| m.expires > Instant::now());
        if registry.media.len() >= 32 {
            registry.media.clear();
        }
        let token = uuid::Uuid::new_v4().to_string();
        registry.media.insert(
            token.clone(),
            Media {
                path,
                mime,
                expires: Instant::now() + Duration::from_secs(600),
            },
        );
        Ok(token)
    }
    pub(super) fn resolve_media(&self, token: &str) -> Result<Media, String> {
        self.registry
            .lock()
            .map_err(|_| "预览状态不可用")?
            .media
            .get(token)
            .filter(|m| m.expires > Instant::now())
            .cloned()
            .ok_or_else(|| "预览已过期".into())
    }
}
fn system_time_ms(time: std::time::SystemTime) -> Option<i64> {
    time.duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
}

pub fn build_expression(request: &SearchRequest) -> Result<String, String> {
    if request.query.contains('\0') || request.query.encode_utf16().count() > 2048 {
        return Err("搜索条件过长或包含无效字符".into());
    }
    let mut quoted = false;
    let mut depth = 0usize;
    for ch in request.query.chars() {
        match ch {
            '"' => quoted = !quoted,
            '<' if !quoted => depth += 1,
            '>' if !quoted => {
                if depth == 0 {
                    return Err("搜索表达式的分组不匹配".into());
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    if quoted || depth != 0 {
        return Err("搜索表达式的引号或分组不完整".into());
    }
    let mut parts = Vec::new();
    if !request.query.trim().is_empty() {
        parts.push(format!("<{}>", request.query.trim()));
    }
    // Group the user expression to keep OR terms within the selected scope.
    if let Some(root) = request
        .root_path
        .as_deref()
        .filter(|r| !r.trim().is_empty())
    {
        if root.contains(['"', '\0', '<', '>'])
            || !Path::new(root).is_absolute()
            || root.starts_with("\\\\.\\")
        {
            return Err("请选择有效的绝对目录路径".into());
        }
        let root = root.trim_end_matches(['\\', '/']);
        parts.push(format!("path:\"{root}\\\""));
    }
    let filter = match request.category {
        Category::All => "",
        Category::Folders => "folder:",
        Category::Word => "file: ext:doc;docx;docm;dot;dotx;dotm",
        Category::Ppt => "file: ext:ppt;pptx;pptm;pps;ppsx;ppsm;pot;potx;potm",
        Category::Excel => "file: ext:xls;xlsx;xlsm;xlsb;xlt;xltx;xltm;csv;tsv",
        Category::Pdf => "file: ext:pdf",
        Category::Txt => "file: ext:txt",
        Category::Images => "file: ext:png;jpg;jpeg;bmp;gif;webp;ico;svg",
        Category::Archives => "file: ext:zip;rar;7z;gz;tar;tgz;bz2;xz",
    };
    if !filter.is_empty() {
        parts.push(filter.into());
    }
    Ok(parts.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(query: &str, category: Category) -> SearchRequest {
        SearchRequest {
            request_id: 1,
            query: query.into(),
            root_path: None,
            category,
            sort: Sort::NameAsc,
            offset: 0,
            limit: 50,
        }
    }
    #[test]
    fn expression_keeps_or_within_type_scope() {
        assert_eq!(
            build_expression(&request("报告 | 合同", Category::Word)).unwrap(),
            "<报告 | 合同> file: ext:doc;docx;docm;dot;dotx;dotm"
        );
    }
    #[test]
    fn empty_search_and_invalid_text() {
        assert_eq!(build_expression(&request("", Category::All)).unwrap(), "");
        assert!(build_expression(&request("a\0b", Category::All)).is_err());
    }
    #[test]
    fn tokens_do_not_allow_arbitrary_paths() {
        let state = FileSearchState::new(PathBuf::new());
        assert!(state.path("C:\\secret.txt").is_err());
        assert!(state.resolve_media("../secret").is_err());
    }
    #[test]
    fn folder_scope_rejects_relative_and_quotes() {
        let mut r = request("", Category::All);
        r.root_path = Some("../private".into());
        assert!(build_expression(&r).is_err());
        r.root_path = Some("C:\\bad\"directory".into());
        assert!(build_expression(&r).is_err());
    }

    #[test]
    fn grouping_cannot_escape_selected_scope() {
        assert!(build_expression(&request("report> | <other", Category::Pdf)).is_err());
        assert!(build_expression(&request("<report | other>", Category::Pdf)).is_ok());
        assert!(build_expression(&request("\"unfinished", Category::All)).is_err());
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires a running Everything with a loaded index"]
    fn live_everything_scope_and_paging() {
        let state = FileSearchState::new(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
        assert!(
            status(None).index_ready,
            "Start Everything before this integration test"
        );
        let mut r = request("Everything.exe", Category::All);
        r.root_path = Some("C:\\Program Files\\Everything".into());
        let sequence = state.begin_search();
        let page = state.search(r, sequence).unwrap();
        assert!(page
            .items
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case("Everything.exe")));
        for file in &page.items {
            assert!(file
                .full_path
                .to_lowercase()
                .starts_with("c:\\program files\\everything\\"));
        }
        let mut all = request("", Category::All);
        let sequence = state.begin_search();
        let first = state.search(all.clone(), sequence).unwrap();
        assert_eq!(first.items.len(), 50);
        assert!(first.total > 50);
        all.offset = 50;
        let sequence = state.begin_search();
        let second = state.search(all, sequence).unwrap();
        assert_eq!(first.total, second.total);
        for item in second.items {
            assert!(!first.items.iter().any(|f| f.full_path == item.full_path));
        }
        let fast_sorts = status(None).fast_sorts;
        for id in 2..=4 {
            let mut initial = request("", Category::All);
            initial.request_id = id;
            initial.sort = if fast_sorts.contains(&Sort::ModifiedDesc) { Sort::ModifiedDesc } else { Sort::NameAsc };
            let sequence = state.begin_search_request(id);
            state.cancel_request(id - 1); // Late cleanup from the previous page.
            let page = state.search(initial, sequence).unwrap();
            assert_eq!(page.items.len(), 50);
            assert!(page.elapsed_ms < 1500, "initial indexed page took {} ms", page.elapsed_ms);
            eprintln!("Everything initial page: request {id}, {} ms, {} indexed files", page.elapsed_ms, page.total);
        }
        eprintln!(
            "Everything: {} results; first page {} ms",
            first.total, first.elapsed_ms
        );
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "requires local file-search fixtures and the bundled 7-Zip reader"]
    fn preview_real_files_and_media_ranges() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(".tmp/file-search-fixtures");
        let state = FileSearchState::new(PathBuf::new());
        for (name, kind, expected) in [
            ("搜索预览-文本.txt", "text", "Everything"),
            ("搜索预览-文档.docx", "text", "Everything 文档预览"),
            ("搜索预览-演示.pptx", "slides", "第一张"),
            ("搜索预览-表格.csv", "table", ""),
            ("搜索预览-工作簿.xlsx", "table", ""),
            ("搜索预览-压缩包.zip", "archive", ""),
            ("搜索预览-图片.svg", "image", ""),
            ("搜索预览-文档.pdf", "pdf", ""),
        ] {
            let path = root.join(name);
            assert!(path.exists(), "Generate fixtures before running this test");
            let token = uuid::Uuid::new_v4().to_string();
            let result = FileResult {
                token: token.clone(),
                name: name.into(),
                full_path: path.to_string_lossy().into_owned(),
                extension: path.extension().unwrap().to_string_lossy().into_owned(),
                is_directory: false,
                size: None,
                modified_at: None,
                created_at: None,
            };
            state.registry.lock().unwrap().files.insert(
                token.clone(),
                RegisteredFile {
                    path,
                    result,
                    expires: Instant::now() + Duration::from_secs(60),
                },
            );
            let request = PreviewRequest {
                token,
                request_id: 1,
                sheet: None,
                slide: None,
            };
            let preview = state.preview(&request, 0).unwrap();
            assert_eq!(preview.kind, kind, "{name}");
            assert!(preview.text.contains(expected), "{name}");
            if kind == "table" {
                assert_eq!(preview.rows[1][0], "Everything");
            }
            if kind == "archive" {
                assert!(preview.entries.iter().any(|e| e.name.ends_with("说明.txt")));
            }
            if let Some(token) = preview.media_token {
                let uri = format!("file-preview://localhost/{token}");
                let request = tauri::http::Request::builder()
                    .uri(uri)
                    .header("Range", "bytes=0-15")
                    .body(vec![])
                    .unwrap();
                let response = media_response(&state, request);
                assert!(response.status().is_success());
                if kind == "pdf" {
                    assert_eq!(response.status(), 206);
                    assert_eq!(response.body().len(), 16);
                    assert!(response.body().starts_with(b"%PDF"));
                }
            }
        }
    }
}

use super::FileSearchState;
use calamine::{open_workbook_auto, Reader, Sheets, Xls, XlsOptions};
use quick_xml::{events::Event, Reader as XmlReader};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const TEXT_LIMIT: usize = 256 * 1024;
const OFFICE_BUDGET: u64 = 32 * 1024 * 1024;
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRequest {
    pub token: String,
    pub request_id: u64,
    pub sheet: Option<String>,
    pub slide: Option<usize>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntry {
    pub name: String,
    pub size: Option<u64>,
    pub is_directory: bool,
}
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FilePreview {
    pub request_id: u64,
    pub kind: String,
    pub text: String,
    pub sheets: Vec<String>,
    pub sheet: Option<String>,
    pub rows: Vec<Vec<String>>,
    pub slide: usize,
    pub slide_count: usize,
    pub entries: Vec<ArchiveEntry>,
    pub media_token: Option<String>,
    pub truncated: bool,
    pub message: Option<String>,
}
impl FileSearchState {
    pub fn preview(&self, request: &PreviewRequest, sequence: u64) -> Result<FilePreview, String> {
        let path = self.path(&request.token)?;
        let metadata = std::fs::metadata(&path).map_err(|e| format!("文件无法访问：{e}"))?;
        let mut p = FilePreview {
            request_id: request.request_id,
            kind: "info".into(),
            ..Default::default()
        };
        if self.preview_sequence.load(Ordering::SeqCst) != sequence {
            return Err("PREVIEW_SUPERSEDED".into());
        }
        if metadata.is_dir() {
            p.message = Some("文件夹可直接打开，或作为搜索目录".into());
            return Ok(p);
        }
        let ext = path
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "pdf" | "png" | "jpg" | "jpeg" | "bmp" | "gif" | "webp" | "ico" | "svg" => {
                if metadata.len() > 100 * 1024 * 1024 {
                    return Err("文件超过 100 MiB 预览限制，请用默认程序打开".into());
                }
                p.kind = if ext == "pdf" { "pdf" } else { "image" }.into();
                let mime = match ext.as_str() {
                    "pdf" => "application/pdf",
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "bmp" => "image/bmp",
                    "gif" => "image/gif",
                    "webp" => "image/webp",
                    "ico" => "image/x-icon",
                    _ => "image/svg+xml",
                };
                p.media_token = Some(self.media(path.clone(), mime)?);
            }
            "txt" | "md" | "log" | "ini" | "json" | "xml" | "yaml" | "yml" | "rs" | "js" | "ts"
            | "css" | "html" | "sql" | "toml" => {
                let mut bytes = Vec::new();
                File::open(&path)
                    .map_err(|e| e.to_string())?
                    .take((TEXT_LIMIT + 1) as u64)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                p.truncated = bytes.len() > TEXT_LIMIT;
                if p.truncated {
                    bytes.truncate(TEXT_LIMIT);
                }
                p.kind = "text".into();
                p.text = decode_text(&bytes)?;
            }
            "csv" | "tsv" => {
                let mut bytes = Vec::new();
                File::open(&path)
                    .map_err(|e| e.to_string())?
                    .take(2 * 1024 * 1024 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                p.truncated = bytes.len() > 2 * 1024 * 1024;
                bytes.truncate(2 * 1024 * 1024);
                let text = decode_text(&bytes)?;
                let mut reader = csv::ReaderBuilder::new()
                    .has_headers(false)
                    .flexible(true)
                    .delimiter(if ext == "tsv" { b'\t' } else { b',' })
                    .from_reader(text.as_bytes());
                for row in reader.records().take(201) {
                    let row = row.map_err(|e| format!("表格无法解析：{e}"))?;
                    if p.rows.len() == 200 {
                        p.truncated = true;
                        break;
                    }
                    p.truncated |= row.len() > 50;
                    p.rows
                        .push(row.iter().take(50).map(str::to_string).collect());
                }
                p.kind = "table".into();
            }
            "docx" | "docm" | "dotx" | "dotm" => {
                let mut zip = open_office(&path)?;
                p.text = xml_text(&xml_entry(&mut zip, "word/document.xml")?)?;
                p.kind = "text".into();
                p.truncated = truncate_text(&mut p.text);
                p.message = Some("内容预览：段落和表格文字；复杂版式请用默认程序查看".into());
            }
            "pptx" | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" => {
                let mut zip = open_office(&path)?;
                let paths = slide_paths(&mut zip)?;
                p.slide_count = paths.len();
                p.slide = request
                    .slide
                    .unwrap_or(0)
                    .min(paths.len().saturating_sub(1));
                if let Some(entry) = paths.get(p.slide) {
                    p.text = xml_text(&xml_entry(&mut zip, entry)?)?;
                }
                p.kind = "slides".into();
                p.truncated = truncate_text(&mut p.text);
                p.message = Some("幻灯片文字预览；布局、动画和图表请用默认程序查看".into());
            }
            "xls" | "xlsx" | "xlsm" | "xlsb" | "xlt" | "xltx" | "xltm" => {
                if metadata.len() > 16 * 1024 * 1024 {
                    return Err("表格超过 16 MiB 读取限制，请用默认程序打开".into());
                }
                if matches!(ext.as_str(), "xlsx" | "xlsm" | "xltx" | "xltm" | "xlsb") {
                    let mut zip = open_office(&path)?;
                    check_spreadsheet_dimensions(&mut zip)?;
                }
                let mut workbook = if matches!(ext.as_str(), "xls" | "xlt") {
                    let reader =
                        std::io::BufReader::new(File::open(&path).map_err(|e| e.to_string())?);
                    let mut xls_options = XlsOptions::default();
                    xls_options.max_cells = 500_000;
                    Sheets::Xls(
                        Xls::new_with_options(reader, xls_options)
                            .map_err(|e| format!("表格无法读取：{e}"))?,
                    )
                } else {
                    open_workbook_auto(&path)
                        .map_err(|e| format!("表格无法读取（可能损坏或已加密）：{e}"))?
                };
                p.sheets = workbook.sheet_names().to_vec();
                let name = request
                    .sheet
                    .as_ref()
                    .filter(|s| p.sheets.contains(s))
                    .cloned()
                    .or_else(|| p.sheets.first().cloned());
                if let Some(name) = name {
                    if let Sheets::Xlsb(book) = &mut workbook {
                        let mut cells = book
                            .worksheet_cells_reader(&name)
                            .map_err(|e| format!("工作表无法读取：{e}"))?;
                        while let Some(cell) = cells
                            .next_cell()
                            .map_err(|e| format!("单元格无法读取：{e}"))?
                        {
                            let (row, col) = cell.get_position();
                            if row >= 200 {
                                p.truncated = true;
                                break;
                            }
                            if col >= 50 {
                                p.truncated = true;
                                continue;
                            }
                            while p.rows.len() <= row as usize {
                                p.rows.push(Vec::new());
                            }
                            p.rows[row as usize].resize_with(col as usize + 1, String::new);
                            p.rows[row as usize][col as usize] =
                                calamine::Data::from(cell.get_value().clone()).to_string();
                        }
                        p.sheet = Some(name);
                    } else {
                        let range = workbook
                            .worksheet_range(&name)
                            .map_err(|e| format!("工作表无法读取：{e}"))?;
                        let (height, width) = range.get_size();
                        p.truncated = height > 200 || width > 50;
                        p.rows = range
                            .rows()
                            .take(200)
                            .map(|row| row.iter().take(50).map(ToString::to_string).collect())
                            .collect();
                        p.sheet = Some(name);
                    }
                }
                p.kind = "table".into();
                p.message = Some("显示保存的单元格值，不运行宏或重新计算公式".into());
            }
            "zip" | "rar" | "7z" | "gz" | "tar" | "tgz" | "bz2" | "xz" => {
                let (entries, truncated) = archive_entries(&self.resource_dir, &path)?;
                p.kind = "archive".into();
                p.entries = entries;
                p.truncated = truncated;
            }
            "doc" | "ppt" | "pps" | "pot" => {
                p.message = Some("此旧版格式暂仅展示文件信息，请用默认程序打开".into());
            }
            _ => {
                p.message = Some("此格式暂不支持内容预览，可用默认程序打开".into());
            }
        }
        if self.preview_sequence.load(Ordering::SeqCst) != sequence {
            return Err("PREVIEW_SUPERSEDED".into());
        }
        Ok(p)
    }
}
fn decode_text(bytes: &[u8]) -> Result<String, String> {
    if let Some((encoding, offset)) = encoding_rs::Encoding::for_bom(bytes) {
        return Ok(encoding.decode(&bytes[offset..]).0.into_owned());
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => Ok(text.into()),
        Err(e) if e.error_len().is_none() => {
            Ok(String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned())
        }
        Err(_) => {
            if bytes.contains(&0) {
                return Err("文件包含二进制数据，无法作为文本预览".into());
            }
            Ok(encoding_rs::GB18030.decode(bytes).0.into_owned())
        }
    }
}
fn truncate_text(text: &mut String) -> bool {
    if text.len() <= TEXT_LIMIT {
        return false;
    }
    let mut end = TEXT_LIMIT;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    true
}
fn open_office(path: &Path) -> Result<zip::ZipArchive<File>, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    if file.metadata().map_err(|e| e.to_string())?.len() > 50 * 1024 * 1024 {
        return Err("Office 文件超过 50 MiB，请用默认程序打开".into());
    }
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("Office 文件无法读取：{e}"))?;
    if zip.len() > 4096 {
        return Err("Office 文件包含过多资源，无法安全预览".into());
    }
    let mut size = 0u64;
    for i in 0..zip.len() {
        size = size.saturating_add(zip.by_index(i).map_err(|e| e.to_string())?.size());
        if size > OFFICE_BUDGET {
            return Err("Office 解压内容超过 32 MiB，请用默认程序打开".into());
        }
    }
    Ok(zip)
}
fn xml_entry(zip: &mut zip::ZipArchive<File>, name: &str) -> Result<String, String> {
    let entry = zip
        .by_name(name)
        .map_err(|e| format!("Office 缺少内容 {name}：{e}"))?;
    if entry.size() > OFFICE_BUDGET {
        return Err("Office 内容超过读取限制".into());
    }
    let mut bytes = Vec::new();
    entry
        .take(OFFICE_BUDGET + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > OFFICE_BUDGET {
        return Err("Office 内容超过读取限制".into());
    }
    String::from_utf8(bytes).map_err(|_| "Office XML 编码无效".into())
}
fn xml_text(xml: &str) -> Result<String, String> {
    let mut reader = XmlReader::from_str(xml);
    let mut in_text = false;
    let mut text = String::new();
    loop {
        match reader
            .read_event()
            .map_err(|e| format!("Office XML 无法解析：{e}"))?
        {
            Event::Start(e) if e.local_name().as_ref() == b"t" => in_text = true,
            Event::Text(e) if in_text => {
                let decoded = e.decode().map_err(|e| e.to_string())?;
                text.push_str(&quick_xml::escape::unescape(&decoded).map_err(|e| e.to_string())?);
            }
            Event::GeneralRef(e) if in_text => {
                let name = e.decode().map_err(|e| e.to_string())?;
                text.push_str(
                    &quick_xml::escape::unescape(&format!("&{name};"))
                        .map_err(|e| e.to_string())?,
                );
            }
            Event::Empty(e) if matches!(e.local_name().as_ref(), b"tab" | b"br") => {
                text.push(if e.local_name().as_ref() == b"tab" {
                    '\t'
                } else {
                    '\n'
                })
            }
            Event::End(e) => match e.local_name().as_ref() {
                b"t" => in_text = false,
                b"p" | b"tr" => text.push('\n'),
                b"tc" => text.push('\t'),
                _ => {}
            },
            Event::DocType(_) => return Err("Office XML 不允许 DTD".into()),
            Event::Eof => break,
            _ => {}
        }
        if text.len() > TEXT_LIMIT * 2 {
            break;
        }
    }
    Ok(text.trim().into())
}
fn slide_paths(zip: &mut zip::ZipArchive<File>) -> Result<Vec<String>, String> {
    let rels = xml_entry(zip, "ppt/_rels/presentation.xml.rels")?;
    let mut reader = XmlReader::from_str(&rels);
    let mut targets = HashMap::new();
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"Relationship" => {
                let mut id = None;
                let mut target = None;
                let mut external = false;
                for a in e.attributes() {
                    let a = a.map_err(|e| e.to_string())?;
                    let value = a.unescape_value().map_err(|e| e.to_string())?.into_owned();
                    match a.key.as_ref() {
                        b"Id" => id = Some(value),
                        b"Target" => target = Some(value),
                        b"TargetMode" => external = value == "External",
                        _ => {}
                    }
                }
                if let (Some(id), Some(target)) = (id, target) {
                    if !external && target.starts_with("slides/") && !target.contains("..") {
                        targets.insert(id, format!("ppt/{target}"));
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    let xml = xml_entry(zip, "ppt/presentation.xml")?;
    let mut reader = XmlReader::from_str(&xml);
    let mut paths = Vec::new();
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"sldId" => {
                for a in e.attributes() {
                    let a = a.map_err(|e| e.to_string())?;
                    if a.key.as_ref() == b"r:id" {
                        let id = a.unescape_value().map_err(|e| e.to_string())?;
                        if let Some(path) = targets.get(id.as_ref()) {
                            paths.push(path.clone());
                        }
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if paths.is_empty() {
        return Err("演示文稿没有可读取的幻灯片".into());
    }
    Ok(paths)
}
fn check_spreadsheet_dimensions(zip: &mut zip::ZipArchive<File>) -> Result<(), String> {
    let names: Vec<String> = zip
        .file_names()
        .filter(|n| n.starts_with("xl/worksheets/") && n.ends_with(".xml"))
        .map(str::to_string)
        .collect();
    for name in names {
        let xml = xml_entry(zip, &name)?;
        let mut reader = XmlReader::from_str(&xml);
        let (mut max_row, mut max_col) = (0u64, 0u64);
        loop {
            match reader.read_event().map_err(|e| e.to_string())? {
                Event::Empty(e) | Event::Start(e)
                    if matches!(e.local_name().as_ref(), b"dimension" | b"c") =>
                {
                    for a in e.attributes() {
                        let a = a.map_err(|e| e.to_string())?;
                        if matches!(a.key.as_ref(), b"ref" | b"r") {
                            let v = a.unescape_value().map_err(|e| e.to_string())?;
                            let last = v.rsplit(':').next().unwrap_or("");
                            let mut col = 0u64;
                            let mut row = 0u64;
                            for ch in last.bytes() {
                                if ch.is_ascii_alphabetic() {
                                    col = col.saturating_mul(26).saturating_add(
                                        (ch.to_ascii_uppercase() - b'A' + 1) as u64,
                                    );
                                } else if ch.is_ascii_digit() {
                                    row = row.saturating_mul(10).saturating_add((ch - b'0') as u64);
                                }
                            }
                            max_row = max_row.max(row);
                            max_col = max_col.max(col);
                            if max_row.saturating_mul(max_col) > 500_000 {
                                return Err(
                                    "工作表范围过大，内容预览已停止，请用默认程序打开".into()
                                );
                            }
                        }
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }
    }
    Ok(())
}
fn archive_entries(resource_dir: &Path, path: &Path) -> Result<(Vec<ArchiveEntry>, bool), String> {
    let candidates = [
        resource_dir.join("file-search/7z.exe"),
        Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/file-search/7z.exe"),
    ];
    let executable = candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or("未找到压缩包读取组件，请重新安装应用")?;
    let mut command = std::process::Command::new(executable);
    command
        .args(["l", "-slt", "-ba", "-sccUTF-8", "--"])
        .arg(path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut child = command
        .spawn()
        .map_err(|e| format!("压缩包读取组件无法启动：{e}"))?;
    let stdout = child.stdout.take().ok_or("无法读取压缩包列表")?;
    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let result = stdout.take(1024 * 1024 + 1).read_to_end(&mut bytes);
        let _ = tx.send(result.map(|_| bytes));
    });
    let start = Instant::now();
    let mut bytes = None;
    let mut truncated = false;
    let exit = loop {
        if let Ok(result) = rx.try_recv() {
            let mut output = result.map_err(|e| e.to_string())?;
            if output.len() > 1024 * 1024 {
                truncated = true;
                output.truncate(1024 * 1024);
                let _ = child.kill();
            }
            bytes = Some(output);
        }
        if let Some(exit) = child.try_wait().map_err(|e| e.to_string())? {
            break exit;
        }
        if start.elapsed() > Duration::from_secs(5) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            return Err("压缩包读取超时，请用默认程序打开".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if bytes.is_none() {
        bytes = Some(
            rx.recv_timeout(Duration::from_secs(1))
                .map_err(|_| "压缩包列表读取失败")?
                .map_err(|e| e.to_string())?,
        );
    }
    let _ = reader.join();
    if !exit.success() && !truncated {
        return Err("压缩包无法读取，可能损坏或目录已加密".into());
    }
    let (entries, cut) = parse_archive_list(&String::from_utf8_lossy(&bytes.unwrap_or_default()));
    Ok((entries, truncated || cut))
}
fn parse_archive_list(text: &str) -> (Vec<ArchiveEntry>, bool) {
    let mut entries = Vec::new();
    let normalized = text.replace("\r\n", "\n");
    let mut truncated = false;
    for block in normalized.split("\n\n") {
        let mut name = None;
        let mut size = None;
        let mut dir = false;
        for line in block.lines() {
            if let Some(value) = line.strip_prefix("Path = ") {
                name = Some(value.to_string());
            } else if let Some(value) = line.strip_prefix("Size = ") {
                size = value.parse().ok();
            } else if line == "Folder = +" || line.starts_with("Attributes = D") {
                dir = true;
            }
        }
        if let Some(name) = name {
            if entries.len() == 1000 {
                truncated = true;
                break;
            }
            entries.push(ArchiveEntry {
                name,
                size,
                is_directory: dir,
            });
        }
    }
    (entries, truncated)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn office_text_preserves_paragraphs_and_entities() {
        assert_eq!(xml_text("<w:document xmlns:w='w'><w:p><w:r><w:t>甲 &amp; 乙</w:t></w:r></w:p><w:p><w:r><w:t>第二行</w:t></w:r></w:p></w:document>").unwrap(),"甲 & 乙\n第二行");
        assert!(xml_text("<!DOCTYPE a><a/>").is_err());
    }
    #[test]
    fn text_encodings_and_binary() {
        assert_eq!(decode_text(b"hello").unwrap(), "hello");
        assert_eq!(decode_text(&[0xff, 0xfe, 0x2d, 0x4e]).unwrap(), "中");
        assert_eq!(decode_text(&[0xd6, 0xd0]).unwrap(), "中");
        assert!(decode_text(&[0xff, 0, 0x80]).is_err());
    }
    #[test]
    fn archive_names_are_not_commands() {
        let (items, cut) =
            parse_archive_list("Path = --option.txt\nSize = 42\n\nPath = 文档\nFolder = +\n\n");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].size, Some(42));
        assert!(items[1].is_directory);
        assert!(!cut);
    }
    #[test]
    fn truncation_does_not_split_unicode() {
        let mut text = "中".repeat(TEXT_LIMIT);
        assert!(truncate_text(&mut text));
        assert!(text.len() <= TEXT_LIMIT);
    }
}

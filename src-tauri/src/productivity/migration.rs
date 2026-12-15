//! Read-only, explicitly selected interchange input. No third-party schemas are guessed.
use crate::clipboard::types::{ClipboardItemDraft, ClipboardItemType};
use anyhow::{ensure, Result};
use std::path::Path;
pub fn read_text_records(path: &Path) -> Result<Vec<ClipboardItemDraft>> {
    ensure!(
        std::fs::metadata(path)?.len() <= 64 * 1024 * 1024,
        "迁移文件最大 64 MiB"
    );
    let ext = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let texts: Vec<String> = if matches!(ext.as_str(), "db" | "sqlite" | "sqlite3") {
        let conn = rusqlite::Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let mut stmt=conn.prepare("SELECT content FROM clipboard_items WHERE item_type='text' AND deleted_at IS NULL LIMIT 10001").map_err(|_|anyhow::anyhow!("仅支持只读导出中 clipboard_items(content,item_type,deleted_at) 通用结构，请先从来源工具导出 JSON 或 CSV"))?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.collect::<std::result::Result<_, _>>()?
    } else if ext == "csv" {
        let mut reader = csv::Reader::from_path(path)?;
        let headers = reader.headers()?.clone();
        let content = headers
            .iter()
            .position(|h| h.eq_ignore_ascii_case("content") || h.eq_ignore_ascii_case("text"))
            .ok_or_else(|| anyhow::anyhow!("CSV 需要 content 或 text 列"))?;
        reader
            .records()
            .take(10001)
            .map(|r| Ok(r?.get(content).unwrap_or_default().to_string()))
            .collect::<Result<_>>()?
    } else {
        let value: serde_json::Value = serde_json::from_slice(&std::fs::read(path)?)?;
        let rows = value
            .as_array()
            .or_else(|| value.get("items").and_then(|v| v.as_array()))
            .ok_or_else(|| anyhow::anyhow!("JSON 需为文本数组或含 items 数组的对象"))?;
        rows.iter()
            .map(|row| {
                row.as_str()
                    .or_else(|| row.get("content").and_then(|v| v.as_str()))
                    .or_else(|| row.get("text").and_then(|v| v.as_str()))
                    .map(str::to_string)
                    .ok_or_else(|| anyhow::anyhow!("迁移记录必须有文本 content/text 字段"))
            })
            .collect::<Result<_>>()?
    };
    ensure!(texts.len() <= 10000, "单次最多迁移 10000 条");
    let mut drafts = vec![];
    for text in texts {
        ensure!(text.len() <= 10_000_000, "迁移文本过长");
        if !text.trim().is_empty() {
            drafts.push(ClipboardItemDraft {
                item_type: ClipboardItemType::Text,
                preview: text.split_whitespace().collect::<Vec<_>>().join(" "),
                size_bytes: text.len() as i64,
                content: Some(text),
                content_path: None,
                content_hash: None,
                source_app: Some("只读迁移".into()),
            });
        }
    }
    Ok(drafts)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_without_modifying_source_and_rejects_malformed_records() {
        let path = std::env::temp_dir().join(format!("migration-{}.json", uuid::Uuid::new_v4()));
        let bytes = b"[\"hello\",{\"text\":\"world\"}]";
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(read_text_records(&path).unwrap().len(), 2);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        std::fs::write(&path, b"[123]").unwrap();
        assert!(read_text_records(&path).is_err());
    }
}

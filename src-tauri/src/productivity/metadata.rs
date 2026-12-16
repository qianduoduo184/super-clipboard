use crate::storage::repository::ClipboardRepository;
use anyhow::{ensure, Result};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

pub const SCHEMA: &str = r#"
PRAGMA secure_delete=ON;
CREATE TABLE IF NOT EXISTS tags(id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, color TEXT NOT NULL, sensitive INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS item_tags(item_id TEXT NOT NULL, tag_id TEXT NOT NULL, PRIMARY KEY(item_id,tag_id));
CREATE INDEX IF NOT EXISTS idx_item_tags_tag ON item_tags(tag_id,item_id);
CREATE TABLE IF NOT EXISTS item_metadata(item_id TEXT PRIMARY KEY, note TEXT NOT NULL DEFAULT '', ocr TEXT NOT NULL DEFAULT '', sealed TEXT, modified_at INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS sync_tombstones(id TEXT PRIMARY KEY, modified_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS sync_versions(id TEXT PRIMARY KEY, modified_at INTEGER NOT NULL);
CREATE TRIGGER IF NOT EXISTS feature_delete AFTER UPDATE OF deleted_at ON clipboard_items WHEN NEW.deleted_at IS NOT NULL BEGIN
 INSERT INTO sync_tombstones VALUES(NEW.id,NEW.deleted_at) ON CONFLICT(id) DO UPDATE SET modified_at=max(modified_at,excluded.modified_at);
 DELETE FROM item_tags WHERE item_id=NEW.id;
 DELETE FROM item_metadata WHERE item_id=NEW.id;
END;
CREATE TRIGGER IF NOT EXISTS feature_hard_delete BEFORE DELETE ON clipboard_items BEGIN
 INSERT INTO sync_tombstones VALUES(OLD.id,CAST(strftime('%s','now') AS INTEGER)*1000000) ON CONFLICT(id) DO UPDATE SET modified_at=max(modified_at,excluded.modified_at);
 DELETE FROM item_tags WHERE item_id=OLD.id;
 DELETE FROM item_metadata WHERE item_id=OLD.id;
END;
"#;
pub fn initialize(conn: &rusqlite::Connection) -> Result<()> {
    conn.execute_batch(SCHEMA)?;
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('item_metadata') WHERE name='ocr_language')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        conn.execute(
            "ALTER TABLE item_metadata ADD COLUMN ocr_language TEXT NOT NULL DEFAULT 'auto'",
            [],
        )?;
    }
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
    pub sensitive: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ItemMetadata {
    pub item_id: String,
    pub note: String,
    pub ocr: String,
    pub tags: Vec<Tag>,
    pub encrypted: bool,
    pub modified_at: i64,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FeatureBackup {
    pub tags: Vec<Tag>,
    pub entries: Vec<(ItemMetadata, Option<String>)>,
    pub key_config: Option<serde_json::Value>,
}
impl ClipboardRepository {
    pub fn feature_backup(
        &self,
        items: &[crate::storage::repository::ClipboardItem],
    ) -> Result<FeatureBackup> {
        let mut entries = vec![];
        for item in items {
            let meta = self.metadata(&item.id)?;
            let sealed: Option<String> = self
                .conn
                .query_row(
                    "SELECT sealed FROM item_metadata WHERE item_id=?1",
                    [&item.id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            entries.push((meta, sealed));
        }
        let path = self.database_path().parent().unwrap().join("security.json");
        let key_config = if path.exists() {
            Some(serde_json::from_slice(&std::fs::read(path)?)?)
        } else {
            None
        };
        Ok(FeatureBackup {
            tags: self.tags()?,
            entries,
            key_config,
        })
    }
    pub fn restore_feature_rows(
        &self,
        backup: &FeatureBackup,
        ids: &std::collections::HashSet<String>,
    ) -> Result<()> {
        ensure!(
            backup.tags.len() <= 10000 && backup.entries.len() <= 100000,
            "备份元数据过多"
        );
        for tag in &backup.tags {
            let existing: Option<String> = self
                .conn
                .query_row("SELECT id FROM tags WHERE name=?1", [&tag.name], |r| {
                    r.get(0)
                })
                .optional()?;
            if existing.is_none() {
                let collision:bool=self.conn.query_row("SELECT EXISTS(SELECT 1 FROM tags WHERE id=?1)",[&tag.id],|r|r.get(0))?;
                self.save_tag(Tag{id:if collision {uuid::Uuid::new_v4().to_string()} else {tag.id.clone()},..tag.clone()})?;
            }
        }
        for (meta, sealed) in &backup.entries {
            if !ids.contains(&meta.item_id) {
                continue;
            }
            ensure!(
                meta.note.len() <= 65536
                    && meta.ocr.len() <= 1_000_000
                    && meta.tags.len() <= 100
                    && meta.encrypted == sealed.is_some(),
                "无效备份元数据"
            );
            if sealed.is_some() {
                ensure!(
                    meta.note.is_empty() && meta.ocr.is_empty(),
                    "加密条目含明文元数据"
                );
            }
            self.conn.execute("INSERT INTO item_metadata(item_id,note,ocr,sealed,modified_at) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(item_id) DO UPDATE SET note=excluded.note,ocr=excluded.ocr,sealed=excluded.sealed,modified_at=excluded.modified_at",params![meta.item_id,meta.note,meta.ocr,sealed,meta.modified_at])?;
            self.conn
                .execute("DELETE FROM item_tags WHERE item_id=?1", [&meta.item_id])?;
            for tag in &meta.tags {
                let id: String =
                    self.conn
                        .query_row("SELECT id FROM tags WHERE name=?1", [&tag.name], |r| {
                            r.get(0)
                        })?;
                self.conn.execute(
                    "INSERT OR IGNORE INTO item_tags VALUES(?1,?2)",
                    params![meta.item_id, id],
                )?;
            }
            if sealed.is_some() {
                self.conn.execute("DELETE FROM clipboard_items_fts WHERE rowid=(SELECT rowid FROM clipboard_items WHERE id=?1)",[&meta.item_id])?;
            }
        }
        Ok(())
    }
}
impl ClipboardRepository {
    pub fn tags(&self) -> Result<Vec<Tag>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id,name,color,sensitive FROM tags ORDER BY name")?;
        let rows = stmt.query_map([], |r| {
            Ok(Tag {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                sensitive: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }
    pub fn save_tag(&self, tag: Tag) -> Result<()> {
        ensure!(
            !tag.name.trim().is_empty() && tag.name.chars().count() <= 40,
            "标签名应为 1～40 字符"
        );
        if tag.sensitive {let used:bool=self.conn.query_row("SELECT EXISTS(SELECT 1 FROM item_tags WHERE tag_id=?1)",[&tag.id],|r|r.get(0))?;ensure!(!used,"已关联普通记录的标签不能直接改为敏感，请创建新敏感标签并解锁后应用");}
        ensure!(
            tag.color.len() == 7
                && tag.color.starts_with('#')
                && tag.color[1..].bytes().all(|b| b.is_ascii_hexdigit()),
            "无效标签颜色"
        );
        self.conn.execute("INSERT INTO tags VALUES(?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=excluded.name,color=excluded.color,sensitive=excluded.sensitive",params![tag.id,tag.name.trim(),tag.color,tag.sensitive])?;
        Ok(())
    }
    pub fn delete_tag(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        let affected = {
            let mut stmt = tx.prepare(
                "SELECT c.id,max(c.updated_at,COALESCE(m.modified_at,0)) FROM clipboard_items c \
                 JOIN item_tags t ON t.item_id=c.id LEFT JOIN item_metadata m ON m.item_id=c.id \
                 WHERE t.tag_id=?1 AND c.deleted_at IS NULL",
            )?;
            let rows = stmt.query_map([id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
            rows.collect::<std::result::Result<Vec<_>, _>>()?
        };
        let now = chrono::Utc::now().timestamp_micros();
        // Removing associations is a metadata edit. Advance past imported/future versions
        // while preserving notes, OCR, encryption and the original history timestamps.
        for (item_id, version) in affected {
            let modified_at = now.max(version).checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("条目同步版本已超出范围"))?;
            tx.execute(
                "INSERT INTO item_metadata(item_id,modified_at) VALUES(?1,?2) \
                 ON CONFLICT(item_id) DO UPDATE SET modified_at=excluded.modified_at",
                params![item_id, modified_at],
            )?;
        }
        tx.execute("DELETE FROM item_tags WHERE tag_id=?1", [id])?;
        tx.execute("DELETE FROM tags WHERE id=?1", [id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn metadata(&self, id: &str) -> Result<ItemMetadata> {
        let mut meta = self.conn.query_row("SELECT note,ocr,sealed IS NOT NULL,modified_at FROM item_metadata WHERE item_id=?1",[id],|r|Ok(ItemMetadata {item_id:id.into(),note:r.get(0)?,ocr:r.get(1)?,encrypted:r.get(2)?,modified_at:r.get(3)?,tags:vec![]})).optional()?.unwrap_or(ItemMetadata{item_id:id.into(),..Default::default()});
        let mut stmt = self.conn.prepare("SELECT id,name,color,sensitive FROM tags WHERE id IN (SELECT tag_id FROM item_tags WHERE item_id=?1) ORDER BY name")?;
        meta.tags = stmt
            .query_map([id], |r| {
                Ok(Tag {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    color: r.get(2)?,
                    sensitive: r.get(3)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(meta)
    }
    pub fn update_metadata(
        &self,
        ids: &[String],
        note: Option<&str>,
        tags: Option<&[String]>,
    ) -> Result<()> {
        self.update_metadata_with_key(ids, note, tags, None)
    }
    pub fn update_metadata_with_key(
        &self,
        ids: &[String],
        note: Option<&str>,
        tags: Option<&[String]>,
        key: Option<&[u8; 32]>,
    ) -> Result<()> {
        ensure!(ids.len() <= 1000, "单次最多修改 1000 条");
        ensure!(note.unwrap_or("").len() <= 65536, "备注过长");
        let tx = self.conn.unchecked_transaction()?;
        for id in ids {
            let mut encrypt = false;
            ensure!(self.get_item(id)?.is_some(), "条目不存在");
            ensure!(!self.metadata(id)?.encrypted, "请先解密后修改备注或标签");
            tx.execute("INSERT INTO item_metadata(item_id,modified_at) VALUES(?1,?2) ON CONFLICT(item_id) DO UPDATE SET modified_at=excluded.modified_at",params![id,chrono::Utc::now().timestamp_micros()])?;
            if let Some(note) = note {
                tx.execute(
                    "UPDATE item_metadata SET note=?2 WHERE item_id=?1",
                    params![id, note],
                )?;
            }
            if let Some(tags) = tags {
                tx.execute("DELETE FROM item_tags WHERE item_id=?1", [id])?;
                for tag in tags {
                    let sensitive: bool =
                        tx.query_row("SELECT sensitive FROM tags WHERE id=?1", [tag], |r| {
                            r.get(0)
                        })?;
                    ensure!(
                        !sensitive || key.is_some(),
                        "应用敏感标签前请先解锁加密功能"
                    );
                    encrypt |= sensitive;
                    tx.execute(
                        "INSERT OR IGNORE INTO item_tags VALUES(?1,?2)",
                        params![id, tag],
                    )?;
                }
            }
            if encrypt {
                self.encrypt_item_fields(id, key.unwrap())?;
            }
        }
        tx.commit()?;
        Ok(())
    }
    pub fn cache_ocr(&self, id: &str, original_hash: &str, text: &str) -> Result<()> {
        self.cache_ocr_with_language(id, original_hash, text, "auto")
    }
    pub fn ocr_language(&self, id: &str) -> Result<String> {
        Ok(self
            .conn
            .query_row(
                "SELECT ocr_language FROM item_metadata WHERE item_id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or("auto".into()))
    }
    pub fn cache_ocr_with_language(
        &self,
        id: &str,
        original_hash: &str,
        text: &str,
        language: &str,
    ) -> Result<()> {
        ensure!(text.len() <= 1_000_000, "识别文本过长");
        let tx = self.conn.unchecked_transaction()?;
        let item = self
            .get_item(id)?
            .ok_or_else(|| anyhow::anyhow!("条目已删除"))?;
        ensure!(
            item.hash == original_hash && !self.metadata(id)?.encrypted,
            "图片已变化"
        );
        tx.execute("INSERT INTO item_metadata(item_id,ocr,modified_at) VALUES(?1,?2,?3) ON CONFLICT(item_id) DO UPDATE SET ocr=excluded.ocr,modified_at=excluded.modified_at",params![id,text,chrono::Utc::now().timestamp_micros()])?;
        tx.execute(
            "UPDATE item_metadata SET ocr_language=?2 WHERE item_id=?1",
            params![id, language],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn edit_text(&self, id: &str, expected: &str, text: &str) -> Result<()> {
        ensure!(text.len() <= 10_000_000, "编辑文本过长");
        let tx = self.conn.unchecked_transaction()?;
        let item = self
            .get_item(id)?
            .ok_or_else(|| anyhow::anyhow!("条目不存在"))?;
        ensure!(
            item.hash == expected,
            "条目已被修改，请重新加载，编辑内容仍保留"
        );
        ensure!(
            matches!(item.item_type.as_str(), "text" | "html") && !self.metadata(id)?.encrypted,
            "仅支持未加密文本/HTML 编辑"
        );
        let draft = crate::clipboard::types::ClipboardItemDraft {
            item_type: if item.item_type == "html" {
                crate::clipboard::types::ClipboardItemType::Html
            } else {
                crate::clipboard::types::ClipboardItemType::Text
            },
            content: Some(text.into()),
            content_path: None,
            content_hash: None,
            preview: text.split_whitespace().collect::<Vec<_>>().join(" "),
            source_app: item.source_app,
            size_bytes: text.len() as i64,
        };
        tx.execute("UPDATE clipboard_items SET content=?2,preview=?3,hash=?4,size_bytes=?5,updated_at=?6 WHERE id=?1",params![id,draft.content,draft.preview,draft.stable_hash(),draft.size_bytes,chrono::Utc::now().timestamp_micros()])?;
        tx.execute("DELETE FROM clipboard_items_fts WHERE rowid=(SELECT rowid FROM clipboard_items WHERE id=?1)",[id])?;
        tx.execute("INSERT INTO clipboard_items_fts(rowid,id,preview,content) SELECT rowid,id,preview,content FROM clipboard_items WHERE id=?1",[id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn reclaim(&self) -> Result<()> {
        self.conn.execute_batch("PRAGMA shrink_memory;")?;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn draft(text: &str) -> crate::clipboard::types::ClipboardItemDraft {
        crate::clipboard::types::ClipboardItemDraft {
            item_type: crate::clipboard::types::ClipboardItemType::Text,
            content: Some(text.into()),
            content_path: None,
            content_hash: None,
            preview: text.into(),
            source_app: Some("Office.exe".into()),
            size_bytes: text.len() as i64,
        }
    }
    #[test]
    fn structured_search_and_ocr_preserve_pagination() {
        let repo = ClipboardRepository::open(
            std::env::temp_dir().join(format!("search-meta-{}.db", uuid::Uuid::new_v4())),
        )
        .unwrap();
        repo.save_tag(Tag {
            id: "work".into(),
            name: "工作".into(),
            color: "#123456".into(),
            sensitive: false,
        })
        .unwrap();
        for text in ["first", "second", "third"] {
            let i = repo.insert_or_touch(draft(text)).unwrap();
            repo.update_metadata(&[i.id.clone()], Some("需要审查"), Some(&["work".into()]))
                .unwrap();
            repo.cache_ocr(&i.id, &i.hash, "识别文字").unwrap();
        }
        let filters = crate::storage::repository::SearchFilters {
            item_type: None,
            favorites_only: false,
        };
        let query = "app:Office tag:工作 note:审查";
        let first = repo.search(query.into(), filters.clone(), 2, None).unwrap();
        assert_eq!(first.len(), 2);
        assert!(first.next_cursor.is_some());
        assert_eq!(first[0].tags[0].name, "工作");
        let second = repo
            .search(query.into(), filters.clone(), 2, first.next_cursor.clone())
            .unwrap();
        assert_eq!(second.len(), 1);
        assert!(first.iter().all(|item| item.id != second[0].id));
        assert_eq!(
            repo.search("识别文字".into(), filters.clone(), 50, None)
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            repo.search("app:Other".into(), filters, 50, None)
                .unwrap()
                .len(),
            0
        );
    }
    #[test]
    fn sensitive_tags_encrypt_atomically_and_can_be_recovered() {
        let repo = ClipboardRepository::open(
            std::env::temp_dir().join(format!("sensitive-meta-{}.db", uuid::Uuid::new_v4())),
        )
        .unwrap();
        let item = repo.insert_or_touch(draft("private secret")).unwrap();
        repo.save_tag(Tag {
            id: "s".into(),
            name: "敏感".into(),
            color: "#123456".into(),
            sensitive: true,
        })
        .unwrap();
        assert!(repo
            .update_metadata(&[item.id.clone()], Some("secret note"), Some(&["s".into()]))
            .is_err());
        repo.update_metadata_with_key(
            &[item.id.clone()],
            Some("secret note"),
            Some(&["s".into()]),
            Some(&[42; 32]),
        )
        .unwrap();
        assert!(repo.get_item(&item.id).unwrap().unwrap().content.is_none());
        assert!(repo.metadata(&item.id).unwrap().note.is_empty());
        assert!(repo.metadata(&item.id).unwrap().tags.is_empty());
        let count: i64 = repo
            .conn
            .query_row(
                "SELECT count(*) FROM clipboard_items_fts WHERE id=?1",
                [&item.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        assert!(repo.decrypted_item(&item.id, &[41; 32]).is_err());
        assert_eq!(
            repo.decrypted_item(&item.id, &[42; 32])
                .unwrap()
                .metadata
                .note,
            "secret note"
        );
        repo.decrypt_item(&item.id, &[42; 32]).unwrap();
        assert_eq!(
            repo.get_item(&item.id).unwrap().unwrap().content,
            item.content
        );
    }
    #[test]
    fn tag_deletion_advances_future_versions_and_preserves_other_fields() {
        let repo = ClipboardRepository::open(
            std::env::temp_dir().join(format!("tag-delete-{}.db", uuid::Uuid::new_v4())),
        ).unwrap();
        let tagged = repo.insert_or_touch(draft("tagged")).unwrap();
        let missing_meta = repo.insert_or_touch(draft("no metadata row")).unwrap();
        let unrelated = repo.insert_or_touch(draft("unrelated")).unwrap();
        repo.save_tag(Tag {
            id: "work".into(), name: "Work".into(), color: "#123456".into(), sensitive: false,
        }).unwrap();
        repo.update_metadata(&[tagged.id.clone()], Some("keep note"), Some(&["work".into()])).unwrap();
        repo.cache_ocr_with_language(&tagged.id, &tagged.hash, "keep OCR", "zh-Hans").unwrap();
        let future = chrono::Utc::now().timestamp_micros() + 60_000_000;
        repo.conn.execute("UPDATE clipboard_items SET updated_at=?2 WHERE id=?1", params![tagged.id, future]).unwrap();
        repo.conn.execute("UPDATE item_metadata SET modified_at=?2 WHERE item_id=?1", params![tagged.id, future + 10]).unwrap();
        repo.conn.execute("INSERT INTO item_tags VALUES(?1,'work')", [&missing_meta.id]).unwrap();
        let unrelated_meta = repo.metadata(&unrelated.id).unwrap();
        repo.delete_tag("work").unwrap();

        let meta = repo.metadata(&tagged.id).unwrap();
        assert_eq!(meta.modified_at, future + 11);
        assert_eq!((meta.note.as_str(), meta.ocr.as_str()), ("keep note", "keep OCR"));
        assert_eq!(repo.ocr_language(&tagged.id).unwrap(), "zh-Hans");
        assert!(meta.tags.is_empty());
        assert_eq!(repo.get_item(&tagged.id).unwrap().unwrap().updated_at, future);
        assert!(repo.metadata(&missing_meta.id).unwrap().modified_at > missing_meta.updated_at);
        assert_eq!(repo.metadata(&unrelated.id).unwrap().modified_at, unrelated_meta.modified_at);
        assert!(repo.tags().unwrap().is_empty());
    }

    #[test]
    fn tag_deletion_rolls_back_versions_and_associations_on_failure() {
        let repo = ClipboardRepository::open(
            std::env::temp_dir().join(format!("tag-delete-rollback-{}.db", uuid::Uuid::new_v4())),
        ).unwrap();
        let item = repo.insert_or_touch(draft("rollback")).unwrap();
        repo.save_tag(Tag {
            id: "work".into(), name: "Work".into(), color: "#123456".into(), sensitive: false,
        }).unwrap();
        repo.update_metadata(&[item.id.clone()], Some("keep note"), Some(&["work".into()])).unwrap();
        let before = repo.metadata(&item.id).unwrap();
        repo.conn.execute_batch("CREATE TRIGGER reject_tag_delete BEFORE DELETE ON tags BEGIN SELECT RAISE(ABORT,'tag delete failed'); END;").unwrap();
        assert!(repo.delete_tag("work").is_err());
        let after = repo.metadata(&item.id).unwrap();
        assert_eq!(after.modified_at, before.modified_at);
        assert_eq!(after.note, before.note);
        assert_eq!(after.tags.len(), 1);
        assert_eq!(repo.tags().unwrap().len(), 1);
    }

    #[test]
    fn tag_deletion_rejects_version_overflow_without_deleting_the_tag() {
        let repo = ClipboardRepository::open(
            std::env::temp_dir().join(format!("tag-delete-overflow-{}.db", uuid::Uuid::new_v4())),
        ).unwrap();
        let item = repo.insert_or_touch(draft("overflow")).unwrap();
        repo.save_tag(Tag {
            id: "work".into(), name: "Work".into(), color: "#123456".into(), sensitive: false,
        }).unwrap();
        repo.update_metadata(&[item.id.clone()], None, Some(&["work".into()])).unwrap();
        repo.conn.execute("UPDATE item_metadata SET modified_at=?2 WHERE item_id=?1", params![item.id, i64::MAX]).unwrap();
        assert!(repo.delete_tag("work").is_err());
        assert_eq!(repo.metadata(&item.id).unwrap().modified_at, i64::MAX);
        assert_eq!(repo.metadata(&item.id).unwrap().tags.len(), 1);
        assert_eq!(repo.tags().unwrap().len(), 1);
    }

    #[test]
    fn metadata_edits_are_atomic_and_do_not_change_content() {
        let repo = ClipboardRepository::open(
            std::env::temp_dir().join(format!("meta-{}.db", uuid::Uuid::new_v4())),
        )
        .unwrap();
        let item = repo
            .insert_or_touch(crate::clipboard::types::ClipboardItemDraft {
                item_type: crate::clipboard::types::ClipboardItemType::Text,
                content: Some("original".into()),
                content_path: None,
                content_hash: None,
                preview: "original".into(),
                source_app: None,
                size_bytes: 8,
            })
            .unwrap();
        repo.save_tag(Tag {
            id: "t".into(),
            name: "Work".into(),
            color: "#123456".into(),
            sensitive: false,
        })
        .unwrap();
        repo.update_metadata(&[item.id.clone()], Some("notes"), Some(&["t".into()]))
            .unwrap();
        assert_eq!(repo.get_item(&item.id).unwrap().unwrap().hash, item.hash);
        assert!(repo
            .update_metadata(
                &[item.id.clone()],
                Some("changed"),
                Some(&["missing".into()])
            )
            .is_err());
        assert_eq!(repo.metadata(&item.id).unwrap().note, "notes");
        repo.delete_tag("t").unwrap();
        assert!(repo.metadata(&item.id).unwrap().tags.is_empty());
        assert!(repo.edit_text(&item.id, "old", "new").is_err());
        repo.edit_text(&item.id, &item.hash, "new").unwrap();
        assert_eq!(
            repo.get_item(&item.id).unwrap().unwrap().content.as_deref(),
            Some("new")
        );
    }
}

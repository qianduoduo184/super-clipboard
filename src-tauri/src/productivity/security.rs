//! Field encryption and a separate vault. No claim of full-database encryption.
use anyhow::{ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use ring::{
    aead, pbkdf2,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::{num::NonZeroU32, path::Path, time::Instant};
use zeroize::Zeroizing;

const CONTEXT: &[u8] = b"super-clipboard/field/v1";
#[derive(Serialize, Deserialize)]
struct KeyConfig {
    version: u8,
    salt: String,
    wrapped_key: String,
}
pub struct BackupKeyGuard {
    path: std::path::PathBuf,
    created: bool,
    committed: bool,
}
impl BackupKeyGuard {
    pub fn prepare(root: &Path, features: Option<&super::metadata::FeatureBackup>) -> Result<Self> {
        let path = root.join("security.json");
        let mut guard = Self {
            path,
            created: false,
            committed: false,
        };
        if let Some(features) = features.filter(|f| f.entries.iter().any(|(_, c)| c.is_some())) {
            let value = features
                .key_config
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("加密备份缺少口令封装信息"))?;
            let config: KeyConfig = serde_json::from_value(value.clone())?;
            ensure!(
                config.version == 1
                    && STANDARD.decode(&config.salt)?.len() == 32
                    && config.wrapped_key.len() < 1024,
                "备份密钥信息无效"
            );
            if guard.path.exists() {
                let current: serde_json::Value =
                    serde_json::from_slice(&std::fs::read(&guard.path)?)?;
                ensure!(
                    &current == value,
                    "加密备份与当前密钥不同，请在新的便携目录中恢复"
                );
            } else {
                let file = std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&guard.path)?;
                guard.created = true;
                serde_json::to_writer_pretty(&file, value)?;
                file.sync_all()?;
            }
        }
        Ok(guard)
    }
    pub fn commit(&mut self) {
        self.committed = true;
    }
}
impl Drop for BackupKeyGuard {
    fn drop(&mut self) {
        if self.created && !self.committed {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}
#[derive(Default)]
pub struct SecuritySession {
    key: Option<Zeroizing<[u8; 32]>>,
    last_used: Option<Instant>,
}
#[derive(Serialize)]
pub struct SecurityStatus {
    pub configured: bool,
    pub unlocked: bool,
}
fn random<const N: usize>() -> Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("安全随机源不可用"))?;
    Ok(bytes)
}
pub fn derive(pass: &str, salt: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0; 32]);
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(210_000).unwrap(),
        salt,
        pass.as_bytes(),
        &mut *key,
    );
    key
}
pub fn seal(key: &[u8; 32], bytes: &[u8], context: &[u8]) -> Result<String> {
    let cipher = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, key)
            .map_err(|_| anyhow::anyhow!("加密密钥无效"))?,
    );
    let nonce = random::<12>()?;
    let mut data = Zeroizing::new(bytes.to_vec());
    cipher
        .seal_in_place_append_tag(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(context),
            &mut *data,
        )
        .map_err(|_| anyhow::anyhow!("加密失败"))?;
    let mut output = nonce.to_vec();
    output.extend_from_slice(&data);
    Ok(STANDARD.encode(output))
}
pub fn open(key: &[u8; 32], payload: &str, context: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(payload.len() <= 100_000_000, "加密数据过大");
    let mut bytes = Zeroizing::new(STANDARD.decode(payload)?);
    ensure!(bytes.len() >= 28, "加密数据不完整");
    let nonce: [u8; 12] = bytes[..12].try_into()?;
    let cipher = aead::LessSafeKey::new(
        aead::UnboundKey::new(&aead::AES_256_GCM, key)
            .map_err(|_| anyhow::anyhow!("解密密钥无效"))?,
    );
    let data = cipher
        .open_in_place(
            aead::Nonce::assume_unique_for_key(nonce),
            aead::Aad::from(context),
            &mut bytes[12..],
        )
        .map_err(|_| anyhow::anyhow!("口令错误或密文已损坏"))?;
    Ok(Zeroizing::new(data.to_vec()))
}
impl SecuritySession {
    pub fn configure(&mut self, root: &Path, pass: &str) -> Result<()> {
        ensure!(
            !root.join("security.json").exists(),
            "已设置口令，请使用解锁"
        );
        ensure!(
            pass.chars().count() >= 10 && pass.len() <= 1024,
            "口令需至少 10 字符"
        );
        let salt = random::<32>()?;
        let data_key = Zeroizing::new(random::<32>()?);
        let wrapper = derive(pass, &salt);
        let config = KeyConfig {
            version: 1,
            salt: STANDARD.encode(salt),
            wrapped_key: seal(&wrapper, &*data_key, b"super-clipboard/key/v1")?,
        };
        let path = root.join("security.json");
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)?;
        serde_json::to_writer_pretty(&file, &config)?;
        file.sync_all()?;
        self.key = Some(data_key);
        self.last_used = Some(Instant::now());
        Ok(())
    }
    pub fn unlock(&mut self, root: &Path, pass: &str) -> Result<()> {
        ensure!(pass.len() <= 1024, "口令过长");
        let config: KeyConfig =
            serde_json::from_slice(&std::fs::read(root.join("security.json"))?)?;
        ensure!(config.version == 1, "未知加密版本");
        let key = derive(pass, &STANDARD.decode(config.salt)?);
        let decoded = open(&key, &config.wrapped_key, b"super-clipboard/key/v1")?;
        self.key = Some(Zeroizing::new(decoded.as_slice().try_into()?));
        self.last_used = Some(Instant::now());
        Ok(())
    }
    pub fn lock(&mut self) {
        self.key = None;
        self.last_used = None;
    }
    pub fn expire(&mut self, minutes: u64) {
        if self
            .last_used
            .is_some_and(|t| t.elapsed().as_secs() >= minutes * 60)
        {
            self.lock();
        }
    }
    pub fn key(&mut self, minutes: u64) -> Result<&[u8; 32]> {
        self.expire(minutes);
        ensure!(self.key.is_some(), "请先解锁加密功能");
        self.last_used = Some(Instant::now());
        Ok(self.key.as_deref().unwrap())
    }
    pub fn status(&mut self, root: &Path, minutes: u64) -> SecurityStatus {
        self.expire(minutes);
        SecurityStatus {
            configured: root.join("security.json").exists(),
            unlocked: self.key.is_some(),
        }
    }
    pub fn copy_vault_entry(
        &mut self,
        root: &Path,
        minutes: u64,
        id: &str,
        write: impl FnOnce(&str) -> Result<()>,
    ) -> Result<()> {
        let key = self.key(minutes)?;
        let cipher: String = vault(root)?.query_row(
            "SELECT cipher FROM entries WHERE id=?1",
            [id],
            |row| row.get(0),
        )?;
        let plaintext = open(key, &cipher, format!("vault/{id}").as_bytes())?;
        let entry: VaultEntry = serde_json::from_slice(&plaintext)?;
        let content = Zeroizing::new(entry.content);
        write(&content)
    }
}

#[derive(Serialize, Deserialize)]
pub struct SealedItem {
    pub item: crate::storage::repository::ClipboardItem,
    pub metadata: super::metadata::ItemMetadata,
}
impl crate::storage::repository::ClipboardRepository {
    pub fn encrypt_item(&self, id: &str, key: &[u8; 32]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.encrypt_item_fields(id, key)?;
        tx.commit()?;
        Ok(())
    }
    pub fn encrypt_item_fields(&self, id: &str, key: &[u8; 32]) -> Result<()> {
        let item = self
            .get_item(id)?
            .ok_or_else(|| anyhow::anyhow!("条目不存在"))?;
        let metadata = self.metadata(id)?;
        ensure!(!metadata.encrypted, "条目已加密");
        // Image blobs remain managed by the existing retention/backup layer; until it can
        // atomically encrypt them, reject rather than leave a misleading encryption badge.
        ensure!(
            matches!(item.item_type.as_str(), "text" | "html" | "files"),
            "当前字段加密支持文本、HTML 和文件路径，图片请使用应用排除"
        );
        let plaintext = Zeroizing::new(serde_json::to_vec(&SealedItem { item, metadata })?);
        let cipher = seal(
            key,
            &plaintext,
            format!("{}/{}", String::from_utf8_lossy(CONTEXT), id).as_bytes(),
        )?;
        let tx = &self.conn;
        let now = chrono::Utc::now().timestamp_micros();
        tx.execute("INSERT INTO item_metadata(item_id,sealed,modified_at) VALUES(?1,?2,?3) ON CONFLICT(item_id) DO UPDATE SET note='',ocr='',sealed=excluded.sealed,modified_at=excluded.modified_at",rusqlite::params![id,cipher,now])?;
        tx.execute("DELETE FROM item_tags WHERE item_id=?1", [id])?;
        tx.execute("UPDATE clipboard_items SET content=NULL,content_path=NULL,preview='[已加密]',source_app=NULL,hash=?2,size_bytes=0,updated_at=?3 WHERE id=?1",rusqlite::params![id,uuid::Uuid::new_v4().to_string(),now])?;
        tx.execute("DELETE FROM clipboard_items_fts WHERE rowid=(SELECT rowid FROM clipboard_items WHERE id=?1)",[id])?;
        tx.execute("INSERT INTO sync_tombstones VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET modified_at=excluded.modified_at",rusqlite::params![id,now])?;
        Ok(())
    }
    pub fn decrypted_item(&self, id: &str, key: &[u8; 32]) -> Result<SealedItem> {
        let cipher: String = self.conn.query_row(
            "SELECT sealed FROM item_metadata WHERE item_id=?1",
            [id],
            |r| r.get(0),
        )?;
        let data = open(
            key,
            &cipher,
            format!("{}/{}", String::from_utf8_lossy(CONTEXT), id).as_bytes(),
        )?;
        Ok(serde_json::from_slice(&data)?)
    }
    pub fn decrypt_item(&self, id: &str, key: &[u8; 32]) -> Result<()> {
        let decoded = self.decrypted_item(id, key)?;
        let i = decoded.item;
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("UPDATE clipboard_items SET hash=?2,content=?3,content_path=?4,preview=?5,source_app=?6,size_bytes=?7,updated_at=?8 WHERE id=?1",rusqlite::params![id,i.hash,i.content,i.content_path,i.preview,i.source_app,i.size_bytes,chrono::Utc::now().timestamp_micros()])?;
        tx.execute(
            "UPDATE item_metadata SET sealed=NULL,note=?2,ocr=?3,modified_at=?4 WHERE item_id=?1",
            rusqlite::params![
                id,
                decoded.metadata.note,
                decoded.metadata.ocr,
                chrono::Utc::now().timestamp_micros()
            ],
        )?;
        for tag in decoded.metadata.tags {
            if let Some(existing)=self.tags()?.iter().find(|t|t.name==tag.name) {
                tx.execute(
                    "INSERT OR IGNORE INTO item_tags VALUES(?1,?2)",
                    rusqlite::params![id, existing.id],
                )?;
            }
        }
        tx.execute("DELETE FROM clipboard_items_fts WHERE rowid=(SELECT rowid FROM clipboard_items WHERE id=?1)",[id])?;
        tx.execute("INSERT INTO clipboard_items_fts(rowid,id,preview,content) SELECT rowid,id,preview,content FROM clipboard_items WHERE id=?1",[id])?;
        tx.commit()?;
        Ok(())
    }
}
#[derive(Serialize, Deserialize)]
pub struct VaultEntry {
    pub id: String,
    pub title: String,
    pub content: String,
}
fn vault(root: &Path) -> Result<rusqlite::Connection> {
    let conn = rusqlite::Connection::open(root.join("vault.sqlite3"))?;
    conn.execute_batch("PRAGMA secure_delete=ON; CREATE TABLE IF NOT EXISTS entries(id TEXT PRIMARY KEY,cipher TEXT NOT NULL);")?;
    Ok(conn)
}
pub fn vault_list(root: &Path, key: &[u8; 32]) -> Result<Vec<VaultEntry>> {
    let conn = vault(root)?;
    let mut stmt = conn.prepare("SELECT id,cipher FROM entries")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut entries = vec![];
    for row in rows {
        let (id, cipher) = row?;
        entries.push(serde_json::from_slice(&open(
            key,
            &cipher,
            format!("vault/{id}").as_bytes(),
        )?)?);
    }
    Ok(entries)
}
pub fn vault_save(root: &Path, key: &[u8; 32], entry: VaultEntry) -> Result<()> {
    ensure!(
        entry.content.len() <= 1_000_000 && entry.title.len() <= 200,
        "保险箱条目过长"
    );
    let cipher = seal(
        key,
        &serde_json::to_vec(&entry)?,
        format!("vault/{}", entry.id).as_bytes(),
    )?;
    vault(root)?.execute(
        "INSERT INTO entries VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET cipher=excluded.cipher",
        rusqlite::params![entry.id, cipher],
    )?;
    Ok(())
}
pub fn vault_delete(root: &Path, id: &str) -> Result<()> {
    vault(root)?.execute("DELETE FROM entries WHERE id=?1", [id])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vault_copy_rechecks_lock_and_expiry_before_writing() {
        let root = std::env::temp_dir().join(format!("vault-copy-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let mut session = SecuritySession::default();
        session.configure(&root, "vault copy test password").unwrap();
        vault_save(&root, session.key(5).unwrap(), VaultEntry {
            id: "entry".into(), title: "private title".into(), content: "stored secret".into(),
        }).unwrap();
        session.lock();
        assert!(session.copy_vault_entry(&root, 5, "entry", |_| panic!("locked vault must not write")).is_err());
        session.unlock(&root, "vault copy test password").unwrap();
        let mut copied = String::new();
        session.copy_vault_entry(&root, 5, "entry", |text| {copied = text.into(); Ok(())}).unwrap();
        assert_eq!(copied, "stored secret");
        session.last_used = Some(Instant::now() - std::time::Duration::from_secs(61));
        assert!(session.copy_vault_entry(&root, 1, "entry", |_| panic!("expired vault must not write")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn vault_copy_rejects_missing_and_unauthenticated_entries() {
        let root = std::env::temp_dir().join(format!("vault-copy-invalid-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let mut session = SecuritySession::default();
        session.configure(&root, "vault copy test password").unwrap();
        assert!(session.copy_vault_entry(&root, 5, "missing", |_| panic!("missing entry must not write")).is_err());
        let cipher = seal(session.key(5).unwrap(), br#"{"id":"other","title":"","content":"secret"}"#, b"vault/other").unwrap();
        vault(&root).unwrap().execute("INSERT INTO entries VALUES('entry',?1)", [cipher]).unwrap();
        assert!(session.copy_vault_entry(&root, 5, "entry", |_| panic!("invalid authentication must not write")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn encrypted_history_backup_restores_metadata_and_wrapped_key() {
        use crate::blobs::store::ImageBlobStore;
        use crate::storage::repository::ClipboardRepository;
        use std::sync::Mutex;
        let root = std::env::temp_dir().join(format!("encrypted-backup-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let mut session = SecuritySession::default();
        session.configure(&root, "backup test password").unwrap();
        let key = *session.key(5).unwrap();
        let repo = Mutex::new(ClipboardRepository::open(root.join("history.db")).unwrap());
        let store = ImageBlobStore::new(root.join("blobs"), root.join("stage")).unwrap();
        let item = repo
            .lock()
            .unwrap()
            .insert_or_touch(crate::clipboard::types::ClipboardItemDraft {
                item_type: crate::clipboard::types::ClipboardItemType::Text,
                content: Some("secret backup content".into()),
                content_path: None,
                content_hash: None,
                preview: "secret backup content".into(),
                source_app: None,
                size_bytes: 21,
            })
            .unwrap();
        repo.lock()
            .unwrap()
            .update_metadata(&[item.id.clone()], Some("private note"), None)
            .unwrap();
        repo.lock().unwrap().encrypt_item(&item.id, &key).unwrap();
        let backup = root.join("backup.zip");
        crate::backup::export_zip_to(&backup, &repo, &store).unwrap();
        let bytes = std::fs::read(&backup).unwrap();
        assert!(!bytes.windows(21).any(|w| w == b"secret backup content"));
        let target = root.join("restored");
        std::fs::create_dir(&target).unwrap();
        let restored = Mutex::new(ClipboardRepository::open(target.join("history.db")).unwrap());
        let restored_store =
            ImageBlobStore::new(target.join("blobs"), target.join("stage")).unwrap();
        crate::backup::import_backup_from_path(
            &backup,
            crate::backup::ImportMode::Merge,
            &restored,
            &restored_store,
            &target.join("safety"),
        )
        .unwrap();
        let mut restored_session = SecuritySession::default();
        restored_session
            .unlock(&target, "backup test password")
            .unwrap();
        let recovered = restored
            .lock()
            .unwrap()
            .decrypted_item(&item.id, restored_session.key(5).unwrap())
            .unwrap();
        assert_eq!(recovered.item.content, item.content);
        assert_eq!(recovered.metadata.note, "private note");
    }
    #[test]
    fn encryption_authenticates_context_and_tampering() {
        let key = [42; 32];
        let c = seal(&key, b"secret", b"a").unwrap();
        assert_eq!(&*open(&key, &c, b"a").unwrap(), b"secret");
        assert!(open(&key, &c, b"b").is_err());
        assert!(open(&[41; 32], &c, b"a").is_err());
    }
    #[test]
    fn portable_key_unlock_and_expiry() {
        let root = std::env::temp_dir().join(format!("security-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let mut s = SecuritySession::default();
        s.configure(&root, "a long test password").unwrap();
        let key = *s.key(5).unwrap();
        s.lock();
        assert!(s.unlock(&root, "incorrect").is_err());
        s.unlock(&root, "a long test password").unwrap();
        assert_eq!(*s.key(5).unwrap(), key);
        s.last_used = Some(Instant::now() - std::time::Duration::from_secs(61));
        assert!(s.key(1).is_err());
    }
}

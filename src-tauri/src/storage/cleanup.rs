//! Invalid paths are quarantined without touching them; transient failures retry three times.
use super::repository::ClipboardRepository;
use anyhow::{ensure, Result};
use std::{collections::HashSet, fs, path::Path, sync::Mutex};

fn lock(
    repository: &Mutex<ClipboardRepository>,
) -> Result<std::sync::MutexGuard<'_, ClipboardRepository>> {
    repository
        .lock()
        .map_err(|e| anyhow::anyhow!("cleanup repository lock poisoned: {e}"))
}
fn identity(root: &Path, path: &Path) -> Result<String> {
    #[cfg(windows)]
    let managed_parent = path.parent().is_some_and(|parent| {
        parent
            .to_string_lossy()
            .eq_ignore_ascii_case(&root.to_string_lossy())
    });
    #[cfg(not(windows))]
    let managed_parent = path.parent() == Some(root);
    ensure!(
        path.is_absolute() && managed_parent,
        "cleanup path outside managed directory"
    );
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| anyhow::anyhow!("invalid cleanup filename"))?;
    ensure!(
        !name.is_empty()
            && name.is_ascii()
            && !name.ends_with(['.', ' '])
            && !name.contains([':', '\\', '/']),
        "unsafe cleanup filename"
    );
    #[cfg(windows)]
    {
        Ok(name.to_ascii_lowercase())
    }
    #[cfg(not(windows))]
    {
        Ok(name.into())
    }
}
pub fn run(repository: &Mutex<ClipboardRepository>, root: &Path) -> Result<()> {
    run_with_active_policy(repository, root, false)
}
pub(crate) fn run_with_active_policy(
    repository: &Mutex<ClipboardRepository>,
    root: &Path,
    complete_active: bool,
) -> Result<()> {
    let (pending, active) = {
        let r = lock(repository)?;
        (r.pending_cleanup_paths()?, r.active_blob_paths()?)
    };
    let mut identities = HashSet::new();
    for path in active {
        for path in [path.clone(), crate::blobs::thumbnail_path_for(&path)] {
            match identity(root, &path) {
                Ok(id) => {identities.insert(id);},
                Err(_) => crate::diagnostics::warn("cleanup: invalid active image reference ignored; external files are never removed"),
            }
        }
    }
    for path in pending {
        let id = match identity(root, &path) {
            Ok(id) => id,
            Err(error) => {
                lock(repository)?.record_cleanup_failure(&path, &error.to_string(), true)?;
                continue;
            }
        };
        if identities.contains(&id) {
            if complete_active {
                lock(repository)?.complete_cleanup_path(&path)?;
            }
            continue;
        }
        match fs::symlink_metadata(&path) {
            Ok(metadata) if !metadata.is_file() && !metadata.file_type().is_symlink() => {
                lock(repository)?.record_cleanup_failure(
                    &path,
                    "cleanup target is not a file",
                    true,
                )?;
                continue;
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                lock(repository)?.complete_cleanup_path(&path)?;
                continue;
            }
            Err(error) => {
                lock(repository)?.record_cleanup_failure(&path, &error.to_string(), false)?;
                continue;
            }
        }
        match fs::remove_file(&path) {
            Ok(()) => lock(repository)?.complete_cleanup_path(&path)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                lock(repository)?.complete_cleanup_path(&path)?
            }
            Err(error) => {
                lock(repository)?.record_cleanup_failure(&path, &error.to_string(), false)?;
                crate::diagnostics::warn(
                    "cleanup: failed entry deferred without blocking other records",
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    fn security_cleanup_keeps_active_images_when_windows_parent_case_differs() {
        let root = std::env::temp_dir().join(format!("Case-Cleanup-{}", uuid::Uuid::new_v4()));
        let blobs = root.join("Blobs");
        fs::create_dir_all(&blobs).unwrap();
        let repository = Mutex::new(ClipboardRepository::open(root.join("db.sqlite3")).unwrap());
        let path = blobs.join("image.bmp");
        fs::write(&path, "fixture").unwrap();
        repository
            .lock()
            .unwrap()
            .insert_or_touch(crate::clipboard::types::ClipboardItemDraft {
                item_type: crate::clipboard::types::ClipboardItemType::Image,
                content: None,
                content_path: Some(path.to_string_lossy().to_ascii_uppercase()),
                content_hash: Some("a".repeat(64)),
                preview: "active".into(),
                source_app: None,
                size_bytes: 7,
            })
            .unwrap();
        repository
            .lock()
            .unwrap()
            .conn
            .execute(
                "INSERT INTO blob_cleanup_queue VALUES(?1,0)",
                [path.to_string_lossy().as_ref()],
            )
            .unwrap();
        run(&repository, &blobs).unwrap();
        assert!(path.is_file());
        assert_eq!(
            repository.lock().unwrap().pending_cleanup_paths().unwrap(),
            vec![path]
        );
        drop(repository);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[cfg(windows)]
    fn security_cleanup_retries_locked_files_then_quarantines_and_recovers() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("locked-cleanup-{}", uuid::Uuid::new_v4()));
        let blobs = root.join("blobs");
        fs::create_dir_all(&blobs).unwrap();
        let repository = Mutex::new(ClipboardRepository::open(root.join("db.sqlite3")).unwrap());
        let path = blobs.join("locked.bmp");
        fs::write(&path, "fixture").unwrap();
        repository
            .lock()
            .unwrap()
            .conn
            .execute(
                "INSERT INTO blob_cleanup_queue VALUES(?1,0)",
                [path.to_string_lossy().as_ref()],
            )
            .unwrap();
        let guard = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&path)
            .unwrap();
        for attempt in 1..=3 {
            run(&repository, &blobs).unwrap();
            let r = repository.lock().unwrap();
            assert_eq!(
                r.quarantined_cleanup_count().unwrap(),
                u64::from(attempt == 3)
            );
            assert_eq!(
                r.pending_cleanup_paths().unwrap().len(),
                usize::from(attempt < 3)
            );
        }
        assert!(path.is_file());
        drop(guard);
        repository
            .lock()
            .unwrap()
            .retry_quarantined_cleanup()
            .unwrap();
        run(&repository, &blobs).unwrap();
        assert!(!path.exists());
        assert_eq!(
            repository
                .lock()
                .unwrap()
                .quarantined_cleanup_count()
                .unwrap(),
            0
        );
        drop(repository);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn security_cleanup_database_failure_rolls_back_queue_and_quarantine() {
        let root =
            std::env::temp_dir().join(format!("cleanup-transaction-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let repository = ClipboardRepository::open(root.join("db.sqlite3")).unwrap();
        let path = root.join("keep.bmp");
        repository
            .conn
            .execute(
                "INSERT INTO blob_cleanup_queue VALUES(?1,0)",
                [path.to_string_lossy().as_ref()],
            )
            .unwrap();
        repository.conn.execute_batch("CREATE TRIGGER reject_cleanup_delete BEFORE DELETE ON blob_cleanup_queue BEGIN SELECT RAISE(ABORT,'fixture database failure'); END;").unwrap();
        assert!(repository
            .record_cleanup_failure(&path, "unsafe", true)
            .is_err());
        assert_eq!(repository.pending_cleanup_paths().unwrap(), vec![path]);
        assert_eq!(repository.quarantined_cleanup_count().unwrap(), 0);
        drop(repository);
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn security_cleanup_quarantines_bad_paths_and_still_cleans_good_entries() {
        let root = std::env::temp_dir().join(format!("safe-cleanup-{}", uuid::Uuid::new_v4()));
        let blobs = root.join("blobs");
        fs::create_dir_all(&blobs).unwrap();
        let repository = Mutex::new(ClipboardRepository::open(root.join("db.sqlite3")).unwrap());
        let outside = root.join("keep.txt");
        let inside = blobs.join("unused.bmp");
        fs::write(&outside, "keep").unwrap();
        fs::write(&inside, "remove").unwrap();
        for path in [&outside, &inside] {
            repository
                .lock()
                .unwrap()
                .conn
                .execute(
                    "INSERT INTO blob_cleanup_queue VALUES(?1,0)",
                    [path.to_string_lossy().as_ref()],
                )
                .unwrap();
        }
        run(&repository, &blobs).unwrap();
        assert!(outside.is_file() && !inside.exists());
        assert_eq!(
            repository
                .lock()
                .unwrap()
                .quarantined_cleanup_count()
                .unwrap(),
            1
        );
        repository
            .lock()
            .unwrap()
            .retry_quarantined_cleanup()
            .unwrap();
        run(&repository, &blobs).unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "keep");
        drop(repository);
        fs::remove_dir_all(root).unwrap();
    }
}

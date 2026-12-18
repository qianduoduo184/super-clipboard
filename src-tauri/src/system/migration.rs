//! Copy only an authoritative application root, without following links or overwriting files.
use anyhow::{ensure, Context, Result};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};

const MAX_FILES: usize = 200_000;
const MAX_BYTES: u64 = 10 * 1024 * 1024 * 1024;

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.is_symlink()
}

fn open_guard(path: &Path, directory: bool) -> Result<File> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // No FILE_SHARE_DELETE: directories cannot be renamed/replaced while copying.
        options
            .share_mode(1 | 2)
            .custom_flags(0x0020_0000 | if directory { 0x0200_0000 } else { 0 });
        if directory {
            options.access_mode(0x80);
        } // FILE_READ_ATTRIBUTES, not directory listing access
    }
    let file = options
        .open(path)
        .with_context(|| format!("inspect migration path {}", path.display()))?;
    let metadata = file.metadata()?;
    ensure!(
        !is_link(&metadata)
            && if directory {
                metadata.is_dir()
            } else {
                metadata.is_file()
            },
        "migration path must be a regular {}: {}",
        if directory { "directory" } else { "file" },
        path.display()
    );
    Ok(file)
}

fn guard_ancestors(path: &Path) -> Result<Vec<File>> {
    let mut guards = Vec::new();
    for parent in path.ancestors() {
        if parent.as_os_str().is_empty() {
            continue;
        }
        match fs::symlink_metadata(parent) {
            Ok(metadata) => {
                ensure!(
                    !is_link(&metadata),
                    "migration path cannot contain symbolic links or reparse points"
                );
                guards.push(open_guard(parent, true)?);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(guards)
}

pub fn validate_paths(source: &Path, target: &Path) -> Result<()> {
    crate::system::settings::validate_directory_path(&source.to_string_lossy())?;
    crate::system::settings::validate_directory_path(&target.to_string_lossy())?;
    let _source_guards = guard_ancestors(source)?;
    let _target_guards = guard_ancestors(target)?;
    let source = source.canonicalize()?;
    let parent = target
        .parent()
        .ok_or_else(|| anyhow::anyhow!("destination has no parent"))?;
    ensure!(parent.is_dir(), "destination parent must exist");
    let target = parent.canonicalize()?.join(
        target
            .file_name()
            .ok_or_else(|| anyhow::anyhow!("destination cannot be a volume root"))?,
    );
    ensure!(
        source != target && !target.starts_with(&source) && !source.starts_with(&target),
        "migration directories cannot be equal or nested"
    );
    if target.exists() {
        ensure!(
            fs::read_dir(&target)?.next().is_none(),
            "migration destination must be empty; existing files will not be overwritten"
        );
    }
    Ok(())
}

pub fn authorized_source(requested: &Path, roots: &[&Path]) -> Result<PathBuf> {
    crate::system::settings::validate_directory_path(&requested.to_string_lossy())?;
    let _guards = guard_ancestors(requested)?;
    let requested = requested.canonicalize()?;
    ensure!(
        roots
            .iter()
            .any(|root| root.canonicalize().is_ok_and(|p| p == requested)),
        "migration source must be the running application's data or log directory"
    );
    Ok(requested)
}

struct Inventory {
    files: Vec<(PathBuf, PathBuf, u64)>,
    dirs: Vec<PathBuf>,
    guards: Vec<File>,
    bytes: u64,
}
fn inventory(
    root: &Path,
    path: &Path,
    depth: usize,
    logs_only: bool,
    result: &mut Inventory,
) -> Result<()> {
    ensure!(depth <= 32, "migration directory depth limit exceeded");
    result.guards.push(open_guard(path, true)?);
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry.file_name();
        if logs_only && !name.to_string_lossy().starts_with("super-clipboard.log") {
            continue;
        }
        let metadata = fs::symlink_metadata(entry.path())?;
        ensure!(
            !is_link(&metadata),
            "migration refuses nested links: {}",
            entry.path().display()
        );
        if metadata.is_dir() {
            ensure!(
                result.dirs.len() < MAX_FILES,
                "migration directory count limit exceeded"
            );
            result.dirs.push(entry.path().strip_prefix(root)?.into());
            inventory(root, &entry.path(), depth + 1, logs_only, result)?;
        } else {
            ensure!(metadata.is_file(), "migration refuses special files");
            result.bytes = result
                .bytes
                .checked_add(metadata.len())
                .context("migration byte count overflow")?;
            ensure!(
                result.bytes <= MAX_BYTES && result.files.len() < MAX_FILES,
                "migration resource limit exceeded"
            );
            result.files.push((
                entry.path(),
                entry.path().strip_prefix(root)?.into(),
                metadata.len(),
            ));
        }
    }
    Ok(())
}

pub fn copy_to_empty_directory(source: &Path, target: &Path, logs_only: bool) -> Result<()> {
    copy_with_hook(source, target, logs_only, || {})
}

fn copy_with_hook(
    source: &Path,
    target: &Path,
    logs_only: bool,
    after_inventory: impl FnOnce(),
) -> Result<()> {
    validate_paths(source, target)?;
    let mut guards = guard_ancestors(source)?;
    // Hold destination parent (but not destination itself) through the final rename.
    let parent = target.parent().unwrap().canonicalize()?;
    guards.extend(guard_ancestors(&parent)?);
    let source = source.canonicalize()?;
    let target = parent.join(target.file_name().unwrap());
    let mut items = Inventory {
        files: vec![],
        dirs: vec![],
        guards: vec![],
        bytes: 0,
    };
    inventory(&source, &source, 0, logs_only, &mut items)?;
    ensure!(
        crate::blobs::store::available_space(&parent)? >= items.bytes,
        "insufficient migration disk space"
    );
    let stage = parent.join(format!(".super-clipboard-migrate-{}", uuid::Uuid::new_v4()));
    fs::create_dir(&stage)?;
    let result = (|| {
        after_inventory();
        let mut stage_guards = vec![open_guard(&stage, true)?];
        for relative in &items.dirs {
            let directory = stage.join(relative);
            fs::create_dir(&directory)?;
            stage_guards.push(open_guard(&directory, true)?);
        }
        for (source, relative, size) in &items.files {
            let destination = stage.join(relative);
            let source = open_guard(source, false)?;
            let mut destination = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(destination)?;
            let copied = std::io::copy(&mut source.take(size + 1), &mut destination)?;
            ensure!(copied == *size, "migration source changed while copying");
            destination.flush()?;
            destination.sync_all()?;
        }
        drop(stage_guards);
        if target.exists() {
            let _guard = open_guard(&target, true)?;
            ensure!(
                fs::read_dir(&target)?.next().is_none(),
                "destination is no longer empty"
            );
            drop(_guard);
            // Non-recursive removal can only remove an empty directory.
            fs::remove_dir(&target)?;
        }
        publish_directory(&stage, &target)
            .context("publish migration without overwriting existing files")?;
        Ok(())
    })();
    if result.is_err() {
        // stage is a fixed UUID sibling we created; never recursively remove a caller path.
        if stage.parent() == Some(parent.as_path())
            && stage
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(".super-clipboard-migrate-"))
        {
            let _ = fs::remove_dir_all(&stage);
        }
    }
    result
}

fn publish_directory(stage: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
        let stage: Vec<_> = stage.as_os_str().encode_wide().chain(Some(0)).collect();
        let target: Vec<_> = target.as_os_str().encode_wide().chain(Some(0)).collect();
        // Deliberately omit MOVEFILE_REPLACE_EXISTING, including after a target race.
        if unsafe { MoveFileExW(stage.as_ptr(), target.as_ptr(), MOVEFILE_WRITE_THROUGH) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::rename(stage, target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_migration_rechecks_target_and_source_size_after_inventory() {
        let root = std::env::temp_dir().join(format!("migration-race-{}", uuid::Uuid::new_v4()));
        let source = root.join("data");
        let target = root.join("target");
        fs::create_dir_all(source.join("empty")).unwrap();
        let file = source.join("data.bin");
        fs::write(&file, b"complete fixture").unwrap();
        let error = copy_with_hook(&source, &target, false, || {
            fs::create_dir(&target).unwrap();
            fs::write(target.join("keep.txt"), "keep").unwrap();
        })
        .unwrap_err();
        assert!(error.to_string().contains("no longer empty"), "{error:#}");
        assert_eq!(fs::read_to_string(target.join("keep.txt")).unwrap(), "keep");
        fs::remove_file(target.join("keep.txt")).unwrap();
        fs::remove_dir(&target).unwrap();
        let error = copy_with_hook(&source, &target, false, || {
            fs::write(&file, b"short").unwrap();
        })
        .unwrap_err();
        assert!(error.to_string().contains("source changed"), "{error:#}");
        assert!(!target.exists());
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        copy_to_empty_directory(&source, &target, false).unwrap();
        assert!(target.join("empty").is_dir());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn security_migration_rejects_nested_junction_without_touching_external_files() {
        let root =
            std::env::temp_dir().join(format!("migration-junction-{}", uuid::Uuid::new_v4()));
        let source = root.join("data");
        let external = root.join("external");
        let target = root.join("target");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&external).unwrap();
        fs::write(external.join("keep.txt"), "keep").unwrap();
        let junction = source.join("linked");
        let status = std::process::Command::new("cmd")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&junction)
            .arg(&external)
            .status()
            .unwrap();
        assert!(status.success());
        let result = copy_to_empty_directory(&source, &target, false);
        fs::remove_dir(&junction).unwrap();
        assert!(result.unwrap_err().to_string().contains("nested links"));
        assert!(!target.exists());
        assert_eq!(
            fs::read_to_string(external.join("keep.txt")).unwrap(),
            "keep"
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn security_migration_binds_source_and_preserves_existing_files() {
        let root = std::env::temp_dir().join(format!("safe-migration-{}", uuid::Uuid::new_v4()));
        let source = root.join("data");
        let other = root.join("other");
        let target = root.join("target");
        fs::create_dir_all(source.join("blobs")).unwrap();
        fs::create_dir_all(&other).unwrap();
        fs::write(source.join("blobs/a.bmp"), b"fixture").unwrap();
        assert!(authorized_source(&other, &[&source]).is_err());
        let authorized = authorized_source(&source, &[&source]).unwrap();
        copy_to_empty_directory(&authorized, &target, false).unwrap();
        assert_eq!(fs::read(target.join("blobs/a.bmp")).unwrap(), b"fixture");
        assert!(copy_to_empty_directory(&authorized, &target, false).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

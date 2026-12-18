use super::*;

#[derive(serde::Serialize)]
pub struct FeatureDashboard {
    pub tags: Vec<crate::productivity::metadata::Tag>,
    pub metadata: Option<crate::productivity::metadata::ItemMetadata>,
    pub queue: crate::productivity::PasteQueue,
    pub security: crate::productivity::security::SecurityStatus,
    pub options: crate::productivity::ProductivitySettings,
}
#[tauri::command]
pub async fn get_feature_dashboard(
    app: AppHandle,
    id: Option<String>,
) -> Result<FeatureDashboard, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let f = app.state::<crate::productivity::FeaturesState>();
        let options = s
            .settings
            .lock()
            .map_err(|e| e.to_string())?
            .productivity
            .clone();
        let queue = f.queue.lock().map_err(|e| e.to_string())?.clone();
        let security = f
            .security
            .lock()
            .map_err(|e| e.to_string())?
            .status(&s.app_data_dir, options.auto_lock_minutes);
        let r = s.repository.lock().map_err(|e| e.to_string())?;
        Ok(FeatureDashboard {
            tags: r.tags().map_err(|e| e.to_string())?,
            metadata: id
                .map(|id| r.metadata(&id))
                .transpose()
                .map_err(|e| e.to_string())?,
            queue,
            security,
            options,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn save_tag(
    app: AppHandle,
    tag: crate::productivity::metadata::Tag,
) -> Result<(), String> {
    let handle = app.clone();
    app.state::<crate::clipboard::executor::ClipboardExecutor>()
        .execute(move || {
            handle
                .state::<AppState>()
                .repository
                .lock()
                .map_err(|e| e.to_string())?
                .save_tag(tag)
                .map_err(|e| e.to_string())
        })
        .await
}
#[tauri::command]
pub async fn delete_tag(app: AppHandle, id: String) -> Result<(), String> {
    let handle = app.clone();
    app.state::<crate::clipboard::executor::ClipboardExecutor>()
        .execute(move || {
            handle
                .state::<AppState>()
                .repository
                .lock()
                .map_err(|e| e.to_string())?
                .delete_tag(&id)
                .map_err(|e| e.to_string())
        })
        .await
}
#[tauri::command]
pub async fn update_item_metadata(
    app: AppHandle,
    ids: Vec<String>,
    note: Option<String>,
    tags: Option<Vec<String>>,
) -> Result<(), String> {
    let handle = app.clone();
    app.state::<crate::clipboard::executor::ClipboardExecutor>()
        .execute(move || {
            let s = handle.state::<AppState>();
            let f = handle.state::<crate::productivity::FeaturesState>();
            let minutes = s
                .settings
                .lock()
                .map_err(|e| e.to_string())?
                .productivity
                .auto_lock_minutes;
            let mut session = f.security.lock().map_err(|e| e.to_string())?;
            let r = s.repository.lock().map_err(|e| e.to_string())?;
            let sensitive = tags.as_ref().is_some_and(|ids| {
                r.tags()
                    .is_ok_and(|all| all.iter().any(|t| t.sensitive && ids.contains(&t.id)))
            });
            let key = if sensitive {
                Some(session.key(minutes).map_err(|e| e.to_string())?)
            } else {
                None
            };
            r.update_metadata_with_key(&ids, note.as_deref(), tags.as_deref(), key)
                .map_err(|e| e.to_string())?;
            let _ = handle.emit("clipboard-changed", ());
            Ok(())
        })
        .await
}
#[tauri::command]
pub fn start_paste_queue(
    app: AppHandle,
    ids: Vec<String>,
) -> Result<crate::productivity::PasteQueue, String> {
    if ids.is_empty() || ids.len() > 1000 {
        return Err("请选择 1～1000 条记录".into());
    }
    let state = app.state::<crate::productivity::FeaturesState>();
    let mut queue = state.queue.lock().map_err(|e| e.to_string())?;
    if queue.busy {
        return Err("正在粘贴，请稍后重试".into());
    }
    *queue = crate::productivity::PasteQueue {
        ids,
        ..Default::default()
    };
    Ok(queue.clone())
}
#[tauri::command]
pub fn cancel_paste_queue(app: AppHandle) -> Result<(), String> {
    app.state::<crate::productivity::FeaturesState>()
        .queue
        .lock()
        .map_err(|e| e.to_string())?
        .cancelled = true;
    Ok(())
}
#[tauri::command]
pub async fn paste_queue_next(app: AppHandle) -> Result<crate::productivity::PasteQueue, String> {
    let id = {
        let f = app.state::<crate::productivity::FeaturesState>();
        let mut q = f.queue.lock().map_err(|e| e.to_string())?;
        if q.cancelled || q.busy || q.completed >= q.ids.len() {
            return Err("队列已取消、完成或正在处理".into());
        }
        q.busy = true;
        q.ids[q.completed].clone()
    };
    let handle = app.clone();
    let result = app
        .state::<crate::clipboard::executor::ClipboardExecutor>()
        .execute(move || paste_item_inner(handle.state::<AppState>(), id, None))
        .await;
    let f = app.state::<crate::productivity::FeaturesState>();
    let mut q = f.queue.lock().map_err(|e| e.to_string())?;
    q.finish(&result);
    let _ = app.emit("paste-queue-changed", q.clone());
    Ok(q.clone())
}
#[tauri::command]
pub async fn recognize_image(app: AppHandle, id: String, force: bool) -> Result<String, String> {
    let f = app.state::<crate::productivity::FeaturesState>();
    let permit = f
        .ocr_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| "已有 OCR 任务，请稍后再试".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _permit = permit;
        let s = app.state::<AppState>();
        let (item, meta) = {
            let r = s.repository.lock().map_err(|e| e.to_string())?;
            (
                r.get_item(&id)
                    .map_err(|e| e.to_string())?
                    .ok_or("条目不存在")?,
                r.metadata(&id).map_err(|e| e.to_string())?,
            )
        };
        let language = s
            .settings
            .lock()
            .map_err(|e| e.to_string())?
            .productivity
            .ocr_language
            .clone();
        if item.item_type != "image" || meta.encrypted {
            return Err("仅支持未加密图片识别".into());
        }
        let cached_language = s
            .repository
            .lock()
            .map_err(|e| e.to_string())?
            .ocr_language(&id)
            .map_err(|e| e.to_string())?;
        if !force && !meta.ocr.is_empty() && cached_language == language {
            return Ok(meta.ocr);
        }
        let path = PathBuf::from(item.content_path.ok_or("图片路径不存在")?);
        let text = s
            .image_store
            .with_read(|root| {
                let path = path.canonicalize()?;
                anyhow::ensure!(path.starts_with(root), "图片路径越界");
                crate::productivity::native::ocr(&path, &language)
            })
            .map_err(|e| e.to_string())?;
        s.repository
            .lock()
            .map_err(|e| e.to_string())?
            .cache_ocr_with_language(&id, &item.hash, &text, &language)
            .map_err(|e| e.to_string())?;
        let _ = app.emit("clipboard-changed", ());
        Ok(text)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn edit_item_text(
    app: AppHandle,
    id: String,
    expected_hash: String,
    text: String,
) -> Result<(), String> {
    let handle = app.clone();
    app.state::<crate::clipboard::executor::ClipboardExecutor>()
        .execute(move || {
            handle
                .state::<AppState>()
                .repository
                .lock()
                .map_err(|e| e.to_string())?
                .edit_text(&id, &expected_hash, &text)
                .map_err(|e| e.to_string())?;
            let _ = handle.emit("clipboard-changed", ());
            Ok(())
        })
        .await
}
#[tauri::command]
pub async fn start_external_edit(app: AppHandle, id: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let r = s.repository.lock().map_err(|e| e.to_string())?;
        if r.metadata(&id).map_err(|e| e.to_string())?.encrypted {
            return Err("加密条目不允许导出到外部编辑器".into());
        }
        let item = r
            .get_item(&id)
            .map_err(|e| e.to_string())?
            .ok_or("条目不存在")?;
        drop(r);
        if !matches!(item.item_type.as_str(), "text" | "html") {
            return Err("仅支持文本/HTML".into());
        }
        let token = uuid::Uuid::new_v4().to_string();
        let directory = s.app_data_dir.join("edit-sessions");
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        let path = directory.join(format!("{token}.txt"));
        std::fs::write(&path, item.content.unwrap_or_default()).map_err(|e| e.to_string())?;
        let editor = s
            .settings
            .lock()
            .map_err(|e| e.to_string())?
            .productivity
            .external_editor
            .clone()
            .unwrap_or("notepad.exe".into());
        let mut cmd = std::process::Command::new(editor);
        cmd.arg(&path);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        if let Err(e) = cmd.spawn() {
            let _ = std::fs::remove_file(&path);
            return Err(e.to_string());
        }
        app.state::<crate::productivity::FeaturesState>()
            .edits
            .lock()
            .map_err(|e| e.to_string())?
            .insert(
                token.clone(),
                crate::productivity::EditSession {
                    id,
                    original: item.hash,
                    path,
                },
            );
        Ok(token)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn finish_external_edit(
    app: AppHandle,
    token: String,
    apply: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let f = app.state::<crate::productivity::FeaturesState>();
        let mut edits = f.edits.lock().map_err(|e| e.to_string())?;
        let session = edits.get(&token).ok_or("编辑会话不存在")?;
        if apply {
            let text = crate::productivity::native::read_editor_file(&session.path)
                .map_err(|e| e.to_string())?;
            app.state::<AppState>()
                .repository
                .lock()
                .map_err(|e| e.to_string())?
                .edit_text(&session.id, &session.original, &text)
                .map_err(|e| e.to_string())?;
            let _ = app.emit("clipboard-changed", ());
        }
        std::fs::remove_file(&session.path).map_err(|e| e.to_string())?;
        edits.remove(&token);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn create_sticker(app: AppHandle, id: String) -> Result<(), String> {
    let s = app.state::<AppState>();
    let r = s.repository.lock().map_err(|e| e.to_string())?;
    if r.metadata(&id).map_err(|e| e.to_string())?.encrypted {
        return Err("加密条目不支持贴屏".into());
    }
    let item = r
        .get_item(&id)
        .map_err(|e| e.to_string())?
        .ok_or("条目不存在")?;
    drop(r);
    let image = if item.item_type == "image" {
        let path = PathBuf::from(item.content_path.ok_or("图片不存在")?);
        let path = path.canonicalize().map_err(|e| e.to_string())?;
        if !path.starts_with(s.image_store.blob_dir()) {
            return Err("图片路径越界".into());
        }
        Some(path.to_string_lossy().into())
    } else {
        None
    };
    let text = if item.item_type == "html" {
        item.content.map(|v| html_to_plain_text(&v))
    } else {
        item.content
    };
    crate::productivity::native::create_sticker(
        &app,
        crate::productivity::native::Sticker {
            id: uuid::Uuid::new_v4().to_string(),
            text,
            image,
        },
    )
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn get_sticker(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<crate::productivity::native::Sticker, String> {
    app.state::<crate::productivity::FeaturesState>()
        .stickers
        .lock()
        .map_err(|e| e.to_string())?
        .get(window.label())
        .cloned()
        .ok_or("贴屏窗口不存在".into())
}
#[tauri::command]
pub fn set_sticker_options(
    window: tauri::WebviewWindow,
    opacity: f64,
    passthrough: bool,
) -> Result<(), String> {
    crate::productivity::native::sticker_options(window, opacity, passthrough)
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub fn close_auxiliary_window(window: tauri::WebviewWindow) -> Result<(), String> {
    if !window.label().starts_with("sticker-") && window.label() != "edge-dock" {
        return Err("仅支持辅助窗口".into());
    }
    window.close().map_err(|e| e.to_string())
}
#[tauri::command]
pub fn open_from_dock(app: AppHandle) {
    crate::system::shortcuts::activate(&app, crate::system::shortcuts::ShortcutTarget::Clipboard);
}
#[tauri::command]
pub async fn security_action(
    app: AppHandle,
    action: String,
    passphrase: Option<String>,
    id: Option<String>,
) -> Result<crate::productivity::security::SecurityStatus, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let f = app.state::<crate::productivity::FeaturesState>();
        let minutes = s
            .settings
            .lock()
            .map_err(|e| e.to_string())?
            .productivity
            .auto_lock_minutes;
        let mut session = f.security.lock().map_err(|e| e.to_string())?;
        let pass = zeroize::Zeroizing::new(passphrase.unwrap_or_default());
        match action.as_str() {
            "configure" => session
                .configure(&s.app_data_dir, &pass)
                .map_err(|e| e.to_string())?,
            "unlock" => session
                .unlock(&s.app_data_dir, &pass)
                .map_err(|e| e.to_string())?,
            "lock" => {
                session.lock();
                let _ = app.emit("security-locked", ());
            }
            "encrypt" | "decrypt" => {
                let key = session.key(minutes).map_err(|e| e.to_string())?;
                let r = s.repository.lock().map_err(|e| e.to_string())?;
                let id = id.ok_or("缺少条目")?;
                if action == "encrypt" {
                    r.encrypt_item(&id, key)
                } else {
                    r.decrypt_item(&id, key)
                }
                .map_err(|e| e.to_string())?;
                let _ = app.emit("clipboard-changed", ());
            }
            "copy" => {
                let key = session.key(minutes).map_err(|e| e.to_string())?;
                let decoded = s
                    .repository
                    .lock()
                    .map_err(|e| e.to_string())?
                    .decrypted_item(&id.ok_or("缺少条目")?, key)
                    .map_err(|e| e.to_string())?;
                crate::clipboard::win::write_text_to_clipboard(
                    &if decoded.item.item_type == "html" {
                        html_to_plain_text(decoded.item.content.as_deref().unwrap_or_default())
                    } else {
                        decoded.item.content.unwrap_or_default()
                    },
                )
                .map_err(|e| e.to_string())?;
            }
            _ => return Err("未知安全操作".into()),
        }
        Ok(session.status(&s.app_data_dir, minutes))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn vault_action(
    app: AppHandle,
    action: String,
    entry: Option<crate::productivity::security::VaultEntry>,
    id: Option<String>,
) -> Result<Vec<crate::productivity::security::VaultEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let f = app.state::<crate::productivity::FeaturesState>();
        let minutes = s
            .settings
            .lock()
            .map_err(|e| e.to_string())?
            .productivity
            .auto_lock_minutes;
        let mut session = f.security.lock().map_err(|e| e.to_string())?;
        if action == "copy" {
            session.copy_vault_entry(
                &s.app_data_dir,
                minutes,
                &id.ok_or("缺少条目")?,
                crate::clipboard::win::write_text_to_clipboard,
            ).map_err(|e| e.to_string())?;
            return Ok(Vec::new());
        }
        let key = session.key(minutes).map_err(|e| e.to_string())?;
        match action.as_str() {
            "save" => crate::productivity::security::vault_save(
                &s.app_data_dir,
                key,
                entry.ok_or("缺少条目")?,
            ),
            "delete" => {
                crate::productivity::security::vault_delete(&s.app_data_dir, &id.ok_or("缺少条目")?)
            }
            "list" => Ok(()),
            _ => return Err("未知保险箱操作".into()),
        }
        .map_err(|e| e.to_string())?;
        crate::productivity::security::vault_list(&s.app_data_dir, key).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn sync_now(
    app: AppHandle,
    request: crate::productivity::sync::SyncRequest,
) -> Result<crate::productivity::sync::SyncReport, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let packet = s
            .repository
            .lock()
            .map_err(|e| e.to_string())?
            .sync_packet(
                crate::productivity::sync::device_id(&s.app_data_dir).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        let packets = match request.transport.as_str() {
            "webdav" => crate::productivity::sync::webdav(&request, &packet),
            "mqtt" => crate::productivity::sync::mqtt(&request, &packet),
            "lan" => crate::productivity::sync::lan_receive(&request.endpoint).map(|p| crate::productivity::sync::SyncBatch {packets: vec![p], rejected: 0}),
            _ => return Err("未知同步方式".into()),
        }
        .map_err(|e| e.to_string())?;
        let mut report = crate::productivity::sync::SyncReport::default();
        report.failed = packets.rejected;
        let r = s.repository.lock().map_err(|e| e.to_string())?;
        for packet in packets.packets {
            let result = match r.merge_packet(packet) {Ok(result) => result, Err(_) => {report.failed += 1; continue;}};
            report.imported += result.imported;
            report.deleted += result.deleted;
            report.skipped += result.skipped;
        }
        let _ = app.emit("clipboard-changed", ());
        Ok(report)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn create_lan_offer(
    app: AppHandle,
) -> Result<crate::productivity::sync::LanOffer, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        let packet = s
            .repository
            .lock()
            .map_err(|e| e.to_string())?
            .sync_packet(
                crate::productivity::sync::device_id(&s.app_data_dir).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        crate::productivity::sync::lan_offer(packet).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn reclaim_resources(app: AppHandle) -> Result<(), String> {
    let handle = app.clone();
    app.state::<crate::clipboard::executor::ClipboardExecutor>()
        .execute(move || {
            handle
                .state::<AppState>()
                .repository
                .lock()
                .map_err(|e| e.to_string())?
                .reclaim()
                .map_err(|e| e.to_string())
        })
        .await
}

#[tauri::command]
pub fn open_content_url(app: AppHandle, url: String) -> Result<(), String> {
    let parsed = reqwest::Url::parse(&url).map_err(|e| e.to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err("仅支持 HTTP/HTTPS 链接".into());
    }
    app.opener()
        .open_url(parsed.as_str(), None::<&str>)
        .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn show_edge_dock(app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = app.state::<AppState>();
        if s.settings
            .lock()
            .map_err(|e| e.to_string())?
            .productivity
            .launch_position
            == "edge"
        {
            crate::productivity::native::show_dock(&app).map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn export_portable(app: AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let destination = rfd::FileDialog::new()
            .set_title("选择便携副本的父目录")
            .pick_folder()
            .ok_or("用户取消导出")?;
        let root = destination.join(format!(
            "super-clipboard-portable-{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        ));
        std::fs::create_dir(&root).map_err(|e| e.to_string())?;
        let data = root.join("data");
        std::fs::create_dir(&data).map_err(|e| e.to_string())?;
        let s = app.state::<AppState>();
        let f = app.state::<crate::productivity::FeaturesState>();
        let _security = f.security.lock().map_err(|e| e.to_string())?;
        s.image_store
            .with_read(|blob_root| {
                let r = s
                    .repository
                    .lock()
                    .map_err(|e| anyhow::anyhow!(e.to_string()))?;
                r.conn.execute(
                    "VACUUM INTO ?1",
                    [data
                        .join("super-clipboard.sqlite3")
                        .to_string_lossy()
                        .as_ref()],
                )?;
                let blob_target = data.join("blobs");
                std::fs::create_dir(&blob_target)?;
                for path in r.active_blob_paths()? {
                    let path = path.canonicalize()?;
                    anyhow::ensure!(path.starts_with(blob_root), "图片路径越界");
                    std::fs::copy(&path, blob_target.join(path.file_name().unwrap()))?;
                    let thumb = crate::blobs::thumbnail_path_for(&path);
                    if thumb.is_file() {
                        std::fs::copy(&thumb, blob_target.join(thumb.file_name().unwrap()))?;
                    }
                }
                Ok(())
            })
            .map_err(|e| e.to_string())?;
        let mut settings = s.settings.lock().map_err(|e| e.to_string())?.clone();
        settings.custom_data_dir = None;
        settings.custom_log_dir = None;
        settings.autostart_enabled = false;
        settings
            .save(&data.join("settings.json"))
            .map_err(|e| e.to_string())?;
        for name in ["security.json", "vault.sqlite3"] {
            let from = s.app_data_dir.join(name);
            if from.is_file() {
                std::fs::copy(from, data.join(name)).map_err(|e| e.to_string())?;
            }
        }
        std::fs::copy(
            std::env::current_exe().map_err(|e| e.to_string())?,
            root.join("super-clipboard.exe"),
        )
        .map_err(|e| e.to_string())?;
        let resource = app
            .path()
            .resource_dir()
            .map_err(|e| e.to_string())?
            .join("file-search");
        if resource.is_dir() {
            crate::system::migration::copy_to_empty_directory(&resource, &root.join("file-search"), false).map_err(|e| e.to_string())?;
        }
        std::fs::write(root.join("portable.flag"), b"portable-v1").map_err(|e| e.to_string())?;
        Ok(root.to_string_lossy().into())
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn import_text_migration(app: AppHandle) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path=rfd::FileDialog::new().set_title("只读迁移文本（JSON、CSV 或通用 SQLite 导出）").add_filter("文本导出",&["json","csv","db","sqlite","sqlite3"]).pick_file().ok_or("用户取消迁移")?;
        let drafts=crate::productivity::migration::read_text_records(&path).map_err(|e|e.to_string())?;
        let s=app.state::<AppState>();let r=s.repository.lock().map_err(|e|e.to_string())?;
        let tx=r.conn.unchecked_transaction().map_err(|e|e.to_string())?;let mut count=0;
        for draft in drafts {if r.find_by_hash(&draft.stable_hash()).map_err(|e|e.to_string())?.is_some() {continue;}
            let now=chrono::Utc::now().timestamp_micros();let id=uuid::Uuid::new_v4().to_string();
            tx.execute("INSERT INTO clipboard_items(id,hash,item_type,content,preview,source_app,size_bytes,created_at,updated_at) VALUES(?1,?2,'text',?3,?4,?5,?6,?7,?7)",rusqlite::params![id,draft.stable_hash(),draft.content,draft.preview,draft.source_app,draft.size_bytes,now]).map_err(|e|e.to_string())?;
            tx.execute("INSERT INTO clipboard_items_fts(rowid,id,preview,content) SELECT rowid,id,preview,content FROM clipboard_items WHERE id=?1",[&id]).map_err(|e|e.to_string())?;count+=1;
        }
        tx.commit().map_err(|e|e.to_string())?;let _=app.emit("clipboard-changed",());Ok(count)
    }).await.map_err(|e|e.to_string())?
}

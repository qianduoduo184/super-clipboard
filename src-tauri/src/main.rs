#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod blobs;
mod clipboard;
mod commands;
mod diagnostics;
mod file_search;
mod storage;
mod system;
mod productivity;

#[cfg(test)]
mod security_tests;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use blobs::store::ImageBlobStore;
use storage::repository::ClipboardRepository;
use system::settings::AppSettings;
use tauri::{Emitter, Manager, WindowEvent};

pub struct AppState {
    pub repository: Arc<Mutex<ClipboardRepository>>,
    pub settings: Arc<Mutex<AppSettings>>,
    pub current_shortcut: Arc<Mutex<Option<String>>>,
    pub current_file_search_shortcut: Arc<Mutex<Option<String>>>,
    pub app_data_dir: PathBuf,
    pub settings_path: PathBuf,
    pub blob_dir: PathBuf,
    pub image_store: Arc<ImageBlobStore>,
    pub capacity_status: Arc<Mutex<storage::capacity::ClipboardCapacityStatus>>,
    pub log_path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct StartupCapacityState {
    usage: u64,
    blocked: bool,
}

fn initialize_startup_capacity_status(
    state: &Mutex<storage::capacity::ClipboardCapacityStatus>,
    capacity: StartupCapacityState,
) -> anyhow::Result<storage::capacity::ClipboardCapacityStatus> {
    storage::capacity::update_capacity_status_with(state, capacity.blocked, 0, |_| Ok(()))
}

fn run_startup_capacity_then<T>(
    repository: &Mutex<ClipboardRepository>,
    image_store: &ImageBlobStore,
    max_history_items: i64,
    retention_days: i64,
    mut on_step: impl FnMut(&'static str),
    start_listener: impl FnOnce(StartupCapacityState) -> anyhow::Result<T>,
) -> anyhow::Result<T> {
    let startup_prune = storage::capacity::prune_for_capacity(
        repository,
        image_store,
        max_history_items,
        retention_days,
        0,
    );
    match startup_prune {
        Ok(_) => {}
        Err(error)
            if error
                .downcast_ref::<storage::capacity::CapacityError>()
                .is_some() =>
        {
            diagnostics::warn(format!(
                "setup: startup capacity prune could not reach quota: {error}"
            ));
        }
        Err(error) => return Err(error),
    }
    on_step("prune");
    let usage = image_store.managed_usage()?;
    on_step("usage");
    start_listener(StartupCapacityState {
        usage,
        blocked: usage > storage::capacity::MANAGED_BLOB_QUOTA,
    })
}

fn main() {
    diagnostics::install_panic_hook();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            diagnostics::info("instance: second launch, activating existing clipboard window");
            system::shortcuts::activate(app, system::shortcuts::ShortcutTarget::Clipboard);
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .register_asynchronous_uri_scheme_protocol("file-preview", |context, request, responder| {
            let app = context.app_handle().clone();
            let slots = app.state::<file_search::FileSearchState>().media_slots.clone();
            tauri::async_runtime::spawn(async move {
                let _permit = slots.acquire_owned().await;
                let result = tauri::async_runtime::spawn_blocking(move || {
                    file_search::media_response(&app.state::<file_search::FileSearchState>(), request)
                }).await;
                match result {
                    Ok(response) => responder.respond(response),
                    Err(_) => responder.respond(tauri::http::Response::builder().status(500).body(Vec::<u8>::new()).unwrap()),
                }
            });
        })
        .setup(|app| {
            app.manage(productivity::FeaturesState::new());
            #[cfg(windows)]
            app.manage(system::paste_target::start()?);
            app.manage(clipboard::executor::ClipboardExecutor::new()?);
            app.manage(file_search::FileSearchState::new(app.path().resource_dir()?));
            let default_data = app.path().app_data_dir()?;
            let executable_dir = std::env::current_exe()?.parent().unwrap().to_path_buf();
            let portable = executable_dir.join("portable.flag").is_file();
            let bootstrap_dir = if portable {executable_dir.join("data")} else {default_data.clone()};
            let bootstrap_settings = AppSettings::load(&bootstrap_dir.join("settings.json")).unwrap_or_else(|error|{diagnostics::warn(format!("setup: bootstrap settings load failed: {error}"));AppSettings::default()});
            let app_data = if portable {bootstrap_dir.clone()} else {bootstrap_settings.custom_data_dir.as_ref().map(PathBuf::from).unwrap_or(default_data)};
            std::fs::create_dir_all(&app_data)?;
            app.asset_protocol_scope().allow_directory(&app_data, true)?;
            let fallback_log_path = app_data.join("logs").join("super-clipboard.log");
            let log_path = match diagnostics::init(&app_data) {
                Ok(path) => path,
                Err(error) => {
                    eprintln!("failed to initialize diagnostics log: {error}");
                    fallback_log_path
                }
            };
            diagnostics::info("setup: app data directory resolved");
            #[cfg(target_os = "windows")]
            match system::shortcuts::NativeShortcuts::start(app.handle().clone()) {
                Ok(shortcuts) => { app.manage(shortcuts); }
                Err(error) => diagnostics::error(format!("setup: native shortcut listener failed: {error}")),
            }

            let settings_path = bootstrap_dir.join("settings.json");
            diagnostics::info(format!("setup: settings_path={}", settings_path.display()));

            let blob_dir = blobs::ensure_blob_dir(&app_data)?;
            diagnostics::info(format!("setup: blob_dir={}", blob_dir.display()));
            let image_store = Arc::new(ImageBlobStore::new(
                blob_dir.clone(),
                app_data.join("blob-stage"),
            )?);

            let database_path = app_data.join("super-clipboard.sqlite3");
            diagnostics::info(format!("setup: database_path={}", database_path.display()));
            let repository = match ClipboardRepository::open(database_path) {
                Ok(repository) => repository,
                Err(error) => {
                    diagnostics::error(format!("setup: sqlite repository failed: {error}"));
                    return Err(error.into());
                }
            };
            diagnostics::info("setup: sqlite repository opened");
            let repository = Arc::new(Mutex::new(repository));
            if portable {
                let r=repository.lock().map_err(|e|anyhow::anyhow!(e.to_string()))?;
                let mut statement=r.conn.prepare("SELECT id,content_hash FROM clipboard_items WHERE item_type='image' AND deleted_at IS NULL AND content_hash IS NOT NULL")?;
                let rows=statement.query_map([],|row|Ok((row.get::<_,String>(0)?,row.get::<_,String>(1)?)))?.collect::<Result<Vec<_>,_>>()?;
                for (id,hash) in rows {let path=blobs::image::canonical_bmp_path(image_store.blob_dir(),&hash)?;r.conn.execute("UPDATE clipboard_items SET content_path=?2 WHERE id=?1",rusqlite::params![id,path.to_string_lossy()])?;}
            }

            let migration_outcome = match storage::image_migration::run_image_migration(
                repository.as_ref(),
                image_store.as_ref(),
            ) {
                Ok(outcome) => outcome,
                Err(error) => {
                    diagnostics::error(format!("setup: image migration failed: {error:#}"));
                    return Err(error.into());
                }
            };
            diagnostics::info(format!(
                "setup: image migration completed, managed_usage={}, quota_blocked={}",
                migration_outcome.usage, migration_outcome.quota_blocked
            ));

            let loaded_settings = match AppSettings::load(&settings_path) {
                Ok(settings) => settings,
                Err(error) => {
                    diagnostics::error(format!(
                        "setup: settings load failed, using defaults: {error}"
                    ));
                    AppSettings::default()
                }
            };
            let settings = Arc::new(Mutex::new(loaded_settings));
            productivity::native::set_exclusions(settings.lock().map_err(|e|anyhow::anyhow!(e.to_string()))?.productivity.excluded_apps.clone());
            let current_shortcut = Arc::new(Mutex::new(None));
            let current_file_search_shortcut = Arc::new(Mutex::new(None));
            let capacity_status = Arc::new(Mutex::new(
                storage::capacity::ClipboardCapacityStatus::default(),
            ));
            diagnostics::info("setup: settings loaded");
            if let Some(window) = app.get_webview_window("main") {
                let window_for_close = window.clone();
                let handle=app.handle().clone();let position_path=app_data.join("window-position.json");
                let pending=Arc::new(Mutex::new(None));
                window.on_window_event(move |event| {
                    if let WindowEvent::Moved(position)=event {
                        let mut slot=pending.lock().unwrap();let first=slot.is_none();*slot=Some(*position);drop(slot);
                        if first {let pending=pending.clone();let path=position_path.clone();std::thread::spawn(move || {std::thread::sleep(std::time::Duration::from_millis(200));if let Some(pos)=pending.lock().unwrap().take() {if let Ok(bytes)=serde_json::to_vec(&(pos.x,pos.y)) {let _=std::fs::write(path,bytes);}}});}
                    }
                    if let WindowEvent::CloseRequested { api, .. } = event {
                        diagnostics::info("window: close requested, hiding to tray");
                        api.prevent_close();
                        let _ = system::window_lifecycle::hide(&window_for_close);
                        if handle.try_state::<AppState>().is_some_and(|s|s.settings.lock().is_ok_and(|s|s.productivity.launch_position=="edge")) {let handle=handle.clone();std::thread::spawn(move || {let _=productivity::native::show_dock(&handle);});}
                    }
                });
            }
            let startup_settings = settings
                .lock()
                .map(|settings| settings.clone())
                .unwrap_or_default();
            run_startup_capacity_then(
                repository.as_ref(),
                image_store.as_ref(),
                startup_settings.max_history_items,
                startup_settings.retention_days,
                |_| {},
                |capacity| {
                    let initial_status =
                        initialize_startup_capacity_status(&capacity_status, capacity)?;
                    diagnostics::info(format!(
                        "setup: startup capacity prune completed, managed_usage={}, migration_quota_blocked={}, image_capture_blocked={}",
                        capacity.usage, migration_outcome.quota_blocked, capacity.blocked
                    ));
                    app.manage(AppState {
                        repository: repository.clone(),
                        settings: settings.clone(),
                        current_shortcut: current_shortcut.clone(),
                        current_file_search_shortcut: current_file_search_shortcut.clone(),
                        app_data_dir: app_data.clone(),
                        settings_path: settings_path.clone(),
                        blob_dir: blob_dir.clone(),
                        image_store: image_store.clone(),
                        capacity_status: capacity_status.clone(),
                        log_path: log_path.clone(),
                    });
                    if initial_status.blocked {
                        if let Err(error) = app.handle().emit("clipboard-status", &initial_status) {
                            diagnostics::warn(format!(
                                "setup: failed to emit initial capacity status: {error}"
                            ));
                        }
                    }
                    if let Err(error) = clipboard::start_background_listener(
                        app.handle().clone(),
                        repository.clone(),
                        settings.clone(),
                        image_store.clone(),
                        capacity_status.clone(),
                    ) {
                        diagnostics::error(format!("setup: clipboard listener failed: {error}"));
                    } else {
                        diagnostics::info("setup: clipboard listener started");
                    }
                    Ok(())
                },
            )?;

            if let Err(error) = system::tray::setup(app) {
                diagnostics::error(format!("setup: tray setup failed: {error}"));
            } else {
                diagnostics::info("setup: tray initialized");
            }

            let startup_shortcut = settings
                .lock()
                .map(|settings| settings.global_shortcut.clone())
                .unwrap_or_else(|_| AppSettings::default().global_shortcut);
            if let Err(error) = system::shortcuts::register_shortcut(
                app.handle(),
                &startup_shortcut,
                current_shortcut,
                system::shortcuts::ShortcutTarget::Clipboard,
            ) {
                diagnostics::error(format!(
                    "setup: global shortcut registration failed: {error}"
                ));
            } else {
                diagnostics::info("setup: global shortcut registered");
            }

            let file_shortcut = startup_settings.file_search_shortcut;
            let file_registration = system::shortcuts::ensure_distinct_shortcuts(&file_shortcut, &startup_shortcut)
                .and_then(|()| system::shortcuts::register_shortcut(app.handle(), &file_shortcut, current_file_search_shortcut, system::shortcuts::ShortcutTarget::Files));
            if let Err(error) = file_registration {
                diagnostics::error(format!("setup: file search shortcut registration failed: {error}"));
            }

            diagnostics::info("setup: completed");
            let timer_app=app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(5));
                let s=timer_app.state::<AppState>();let f=timer_app.state::<productivity::FeaturesState>();
                let minutes=s.settings.lock().map(|s|s.productivity.auto_lock_minutes).unwrap_or(5);
                if let Ok(mut security)=f.security.lock() {let was=security.status(&s.app_data_dir,120).unlocked;security.expire(minutes);if was&&!security.status(&s.app_data_dir,minutes).unlocked {let _=timer_app.emit("security-locked",());}};
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::search_items,
            commands::get_item_detail,
            commands::copy_item,
            commands::paste_item,
            commands::toggle_favorite,
            commands::batch_toggle_favorite,
            commands::toggle_pin,
            commands::delete_item,
            commands::batch_delete_items,
            commands::batch_paste_items,
            commands::reorder_items,
            commands::set_recording_enabled,
            commands::get_settings,
            commands::get_clipboard_status,
            commands::update_settings,
            commands::set_global_shortcut,
            commands::set_shortcut_capture,
            commands::set_file_search_shortcut,
            commands::clear_history,
            commands::get_diagnostics,
            commands::check_update,
            commands::install_update,
            commands::select_directory,
            commands::migrate_directory,
            commands::update_storage_settings,
            commands::export_backup,
            commands::select_backup_file,
            commands::parse_backup_info,
            commands::import_backup,
            commands::get_file_search_status,
            commands::start_file_search_engine,
            commands::search_files,
            commands::cancel_file_search,
            commands::get_file_search_detail,
            commands::get_file_preview,
            commands::open_file_search_result,
            commands::copy_file_search_path,
            commands::select_everything_executable,
            commands::open_everything_download,
            commands::update_file_search_settings,
            commands::get_feature_dashboard,
            commands::save_tag,
            commands::delete_tag,
            commands::update_item_metadata,
            commands::start_paste_queue,
            commands::cancel_paste_queue,
            commands::paste_queue_next,
            commands::recognize_image,
            commands::edit_item_text,
            commands::start_external_edit,
            commands::finish_external_edit,
            commands::create_sticker,
            commands::get_sticker,
            commands::set_sticker_options,
            commands::close_auxiliary_window,
            commands::open_from_dock,
            commands::security_action,
            commands::vault_action,
            commands::sync_now,
            commands::create_lan_offer,
            commands::reclaim_resources,
            commands::hide_main_window,
            commands::show_main_window,
            commands::open_content_url,
            commands::show_edge_dock,
            commands::export_portable,
            commands::import_text_migration,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build super-clipboard")
        .run(|_, event| {
            if matches!(event, tauri::RunEvent::Exit) && !diagnostics::flush() {
                eprintln!("diagnostics: timed out flushing logs on exit");
            }
        });
}

#[cfg(test)]
mod startup_capacity_tests {
    use std::cell::RefCell;
    use std::fs;
    use std::sync::Mutex;

    use uuid::Uuid;

    use super::{initialize_startup_capacity_status, run_startup_capacity_then};
    use crate::blobs::store::ImageBlobStore;
    use crate::storage::repository::ClipboardRepository;

    #[test]
    fn startup_prune_and_usage_complete_before_listener_starts() {
        let root = std::env::temp_dir().join(format!(
            "super-clipboard-startup-capacity-{}",
            Uuid::new_v4()
        ));
        let store = ImageBlobStore::new(root.join("blobs"), root.join("stage")).expect("store");
        let repository = Mutex::new(
            ClipboardRepository::open(root.join("history.sqlite3")).expect("repository"),
        );
        let pending = store.blob_dir().join("startup-pending.tmp");
        fs::write(&pending, b"pending").expect("pending blob");
        repository
            .lock()
            .expect("repository lock")
            .update_image_references_and_enqueue_cleanup(&[], &[pending.clone()])
            .expect("enqueue pending cleanup");
        let events = RefCell::new(Vec::new());

        run_startup_capacity_then(
            &repository,
            &store,
            10_000,
            30,
            |event| events.borrow_mut().push(event),
            |state| {
                events.borrow_mut().push("listener");
                assert!(!pending.exists());
                assert_eq!(state.usage, 0);
                Ok(())
            },
        )
        .expect("startup chain");

        assert_eq!(&*events.borrow(), &["prune", "usage", "listener"]);
        drop(repository);
        drop(store);
        fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn startup_blocked_status_is_queryable_before_listener_starts() {
        let root = std::env::temp_dir().join(format!(
            "super-clipboard-startup-blocked-status-{}",
            Uuid::new_v4()
        ));
        let store = ImageBlobStore::new(root.join("blobs"), root.join("stage")).expect("store");
        let repository = Mutex::new(
            ClipboardRepository::open(root.join("history.sqlite3")).expect("repository"),
        );
        fs::File::create(store.blob_dir().join("startup-orphan.tmp"))
            .expect("startup orphan")
            .set_len(crate::storage::capacity::MANAGED_BLOB_QUOTA + 1)
            .expect("sparse startup orphan");
        let status_state = Mutex::new(crate::storage::capacity::ClipboardCapacityStatus::default());

        run_startup_capacity_then(
            &repository,
            &store,
            10_000,
            30,
            |_| {},
            |capacity| {
                let initialized = initialize_startup_capacity_status(&status_state, capacity)?;
                assert!(initialized.blocked);
                assert_eq!(initialized.revision, 1);
                assert_eq!(
                    crate::storage::capacity::current_capacity_status(&status_state)?,
                    initialized
                );
                Ok(())
            },
        )
        .expect("blocked startup chain");

        drop(repository);
        drop(store);
        fs::remove_dir_all(root).expect("cleanup");
    }
}

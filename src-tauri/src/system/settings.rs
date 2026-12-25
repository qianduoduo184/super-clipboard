use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Mutex;
use std::io::Read;

static SETTINGS_WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn validate_directory_path(value: &str) -> anyhow::Result<()> {
    let path = Path::new(value);
    anyhow::ensure!(path.is_absolute() && value.len() <= 32_768 && !value.contains('\0')
        && !path.components().any(|c| matches!(c, std::path::Component::ParentDir)), "目录必须为不含上级跳转的绝对路径");
    Ok(())
}

pub fn validate_everything_path(path: &Path, require_exists: bool) -> anyhow::Result<()> {
    let value = path.to_string_lossy();
    validate_directory_path(&value)?;
    anyhow::ensure!(path.file_name().is_some_and(|name| name.to_string_lossy().eq_ignore_ascii_case("Everything.exe")), "请选择 Everything.exe 的完整路径");
    if require_exists { anyhow::ensure!(path.is_file(), "Everything.exe 不存在或不是文件"); }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FileSearchSettings {
    pub everything_path: Option<String>,
    pub recent_dirs: Vec<String>,
    pub sort: crate::file_search::Sort,
    pub preview_enabled: bool,
    pub compact_results: bool,
}
impl Default for FileSearchSettings {
    fn default() -> Self { Self { everything_path: None, recent_dirs: vec![], sort: crate::file_search::Sort::ModifiedDesc, preview_enabled: true, compact_results: true } }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NavFiltersConfig {
    pub visible: Vec<String>,
}

impl Default for NavFiltersConfig {
    fn default() -> Self {
        Self {
            visible: vec![
                "all".to_string(),
                "favorites".to_string(),
                "text".to_string(),
                "image".to_string(),
                "files".to_string(),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppearanceTheme {
    #[default]
    Standard,
    Glass,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: AppearanceTheme,
    pub transparency: u8,
    pub blur: u8,
    pub motion: bool,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self { theme: AppearanceTheme::Standard, transparency: 50, blur: 24, motion: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub recording_enabled: bool,
    pub max_history_items: i64,
    pub retention_days: i64,
    pub global_shortcut: String,
    #[serde(default = "default_file_search_shortcut")]
    pub file_search_shortcut: String,
    pub autostart_enabled: bool,
    #[serde(default = "default_preview_enabled")]
    pub preview_enabled: bool,
    #[serde(default)]
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub appearance: AppearanceSettings,
    #[serde(default)]
    pub auto_update_enabled: bool,
    #[serde(default)]
    pub last_update_check_date: Option<String>,
    #[serde(default)]
    pub nav_filters_config: NavFiltersConfig,
    #[serde(default)]
    pub custom_data_dir: Option<String>,
    #[serde(default)]
    pub custom_log_dir: Option<String>,
    #[serde(default)]
    pub file_search: FileSearchSettings,
    #[serde(default)]
    pub productivity: crate::productivity::ProductivitySettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    System,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::Light
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            recording_enabled: true,
            max_history_items: 10_000,
            retention_days: 30,
            global_shortcut: "Ctrl+Shift+V".to_string(),
            file_search_shortcut: default_file_search_shortcut(),
            autostart_enabled: false,
            preview_enabled: true,
            theme_mode: ThemeMode::Light,
            appearance: AppearanceSettings::default(),
            auto_update_enabled: false,
            last_update_check_date: None,
            nav_filters_config: NavFiltersConfig::default(),
            custom_data_dir: None,
            custom_log_dir: None,
            file_search: FileSearchSettings::default(),
            productivity: crate::productivity::ProductivitySettings::default(),
        }
    }
}

fn default_preview_enabled() -> bool {
    true
}

fn default_file_search_shortcut() -> String {
    "Ctrl+Shift+F".to_string()
}

impl AppSettings {
    pub fn validate(&self) -> anyhow::Result<()> {
        self.productivity.validate()?;
        anyhow::ensure!(self.appearance.transparency <= 90 && self.appearance.blur <= 40, "透明度或模糊超出限制");
        crate::system::shortcuts::validate_shortcut(&self.global_shortcut)?;
        crate::system::shortcuts::validate_shortcut(&self.file_search_shortcut)?;
        crate::system::shortcuts::ensure_distinct_shortcuts(&self.global_shortcut, &self.file_search_shortcut)?;
        anyhow::ensure!((0..=1_000_000).contains(&self.max_history_items) && (0..=36_500).contains(&self.retention_days), "历史容量或保留天数超出限制");
        for path in [&self.custom_data_dir, &self.custom_log_dir].into_iter().flatten() { validate_directory_path(path)?; }
        if let Some(path) = &self.file_search.everything_path { validate_everything_path(Path::new(path), false)?; }
        anyhow::ensure!(self.file_search.recent_dirs.len() <= 10, "最近目录过多");
        for path in &self.file_search.recent_dirs { validate_directory_path(path)?; }
        anyhow::ensure!(self.nav_filters_config.visible.len() <= 16 && self.nav_filters_config.visible.iter().all(|key| matches!(key.as_str(), "all" | "favorites" | "text" | "image" | "files" | "html" | "links" | "code" | "colors")), "无效导航筛选配置");
        Ok(())
    }

    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error.into()),
        };
        anyhow::ensure!(file.metadata()?.len() <= 1024 * 1024, "设置文件超过 1 MiB");
        let mut content = String::new();
        file.take(1024 * 1024 + 1).read_to_string(&mut content)?;
        anyhow::ensure!(content.len() <= 1024 * 1024, "设置文件超过 1 MiB");
        let settings: Self = serde_json::from_str(&content)?;
        settings.validate()?;
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        self.validate()?;
        let content = serde_json::to_string_pretty(self)?;
        anyhow::ensure!(content.len() <= 1024 * 1024, "设置文件超过 1 MiB");
        let _guard = SETTINGS_WRITE_LOCK.lock().map_err(|e| anyhow::anyhow!("settings write lock poisoned: {e}"))?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        use std::io::Write;
        crate::backup::write_backup_atomically(path, |file| { file.write_all(content.as_bytes())?; Ok(()) })?;
        Ok(())
    }

    /// General settings cannot overwrite fields owned by dedicated IPC commands.
    pub(crate) fn merge_general(&self, mut next: Self) -> anyhow::Result<Self> {
        next.validate()?;
        next.global_shortcut = self.global_shortcut.clone();
        next.file_search_shortcut = self.file_search_shortcut.clone();
        next.last_update_check_date = self.last_update_check_date.clone();
        next.custom_data_dir = self.custom_data_dir.clone();
        next.custom_log_dir = self.custom_log_dir.clone();
        next.file_search = self.file_search.clone();
        next.validate()?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_and_partial_appearance_settings_use_standard_theme_and_retain_glass_values() {
        let mut value = serde_json::to_value(AppSettings::default()).unwrap();
        value.as_object_mut().unwrap().remove("appearance");
        let loaded: AppSettings = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(loaded.appearance.theme, AppearanceTheme::Standard);
        assert_eq!(loaded.appearance.transparency, 50);
        assert_eq!(loaded.appearance.blur, 24);
        assert!(loaded.appearance.motion);
        value["appearance"] = serde_json::json!({"blur": 0, "motion": false});
        let loaded: AppSettings = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.appearance.theme, AppearanceTheme::Standard);
        assert_eq!(loaded.appearance.transparency, 50);
        assert_eq!(loaded.appearance.blur, 0);
        assert!(!loaded.appearance.motion);
    }

    #[test]
    fn appearance_settings_persist_and_reject_out_of_range_values() {
        let path = std::env::temp_dir().join(format!("glass-settings-{}.json", uuid::Uuid::new_v4()));
        let mut settings = AppSettings::default();
        settings.appearance = AppearanceSettings { theme: AppearanceTheme::Glass, transparency: 90, blur: 0, motion: false };
        settings.save(&path).unwrap();
        let loaded = AppSettings::load(&path).unwrap();
        assert_eq!(loaded.appearance.theme, AppearanceTheme::Glass);
        assert_eq!(loaded.appearance.transparency, 90);
        assert_eq!(loaded.appearance.blur, 0);
        assert!(!loaded.appearance.motion);
        settings.appearance.theme = AppearanceTheme::Standard;
        settings.save(&path).unwrap();
        let loaded = AppSettings::load(&path).unwrap();
        assert_eq!(loaded.appearance.theme, AppearanceTheme::Standard);
        assert_eq!(loaded.appearance.transparency, 90);
        assert_eq!(loaded.appearance.blur, 0);
        assert!(!loaded.appearance.motion);
        settings.appearance.transparency = 91;
        assert!(settings.save(&path).is_err());
        settings.appearance.transparency = 50;
        settings.appearance.blur = 41;
        assert!(settings.save(&path).is_err());
        assert_eq!(AppSettings::load(&path).unwrap().appearance.transparency, 90);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    #[cfg(windows)]
    fn security_settings_atomic_failure_preserves_original_and_removes_temps() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = std::env::temp_dir().join(format!("atomic-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("settings.json");
        let mut settings = AppSettings::default();
        settings.save(&path).unwrap();
        let original = std::fs::read(&path).unwrap();
        let guard = std::fs::OpenOptions::new().read(true).share_mode(1).open(&path).unwrap();
        settings.retention_days = 20;
        assert!(settings.save(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        drop(guard);
        settings.save(&path).unwrap();
        assert_eq!(AppSettings::load(&path).unwrap().retention_days, 20);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn security_settings_parallel_saves_remain_complete_and_load_errors_do_not_default() {
        let root = std::env::temp_dir().join(format!("parallel-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("settings.json");
        let writers: Vec<_> = (1..=8).map(|days| {
            let path = path.clone();
            std::thread::spawn(move || {
                let mut settings = AppSettings::default();
                settings.retention_days = days;
                settings.save(&path).unwrap();
            })
        }).collect();
        for writer in writers { writer.join().unwrap(); }
        assert!((1..=8).contains(&AppSettings::load(&path).unwrap().retention_days));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::write(&path, "broken private policy").unwrap();
        assert!(AppSettings::load(&path).is_err());
        assert!(AppSettings::load(&root).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn security_general_settings_preserve_dedicated_fields_from_stale_snapshots() {
        let mut current = AppSettings::default();
        current.custom_log_dir = Some("C:\\Logs".into());
        current.file_search.preview_enabled = false;
        current.file_search.everything_path = Some("C:\\Tools\\Everything.exe".into());
        let mut stale = AppSettings::default();
        stale.theme_mode = ThemeMode::Dark;
        let merged = current.merge_general(stale).unwrap();
        assert_eq!(merged.custom_log_dir, current.custom_log_dir);
        assert_eq!(merged.file_search.everything_path, current.file_search.everything_path);
        assert!(!merged.file_search.preview_enabled);
        assert!(matches!(merged.theme_mode, ThemeMode::Dark));
    }

    #[test]
    fn security_settings_reject_invalid_paths_before_writing() {
        let path = std::env::temp_dir().join(format!("settings-security-{}.json", uuid::Uuid::new_v4()));
        let mut settings = AppSettings::default();
        settings.custom_data_dir = Some("../outside".into());
        assert!(settings.save(&path).is_err());
        assert!(!path.exists());
        settings.custom_data_dir = None;
        settings.file_search.everything_path = Some("Everything.exe".into());
        assert!(settings.save(&path).is_err());
        assert!(!path.exists());
    }

    #[test]
    fn legacy_settings_gain_an_independent_file_search_shortcut() {
        let mut value = serde_json::to_value(AppSettings::default()).unwrap();
        value.as_object_mut().unwrap().remove("file_search_shortcut");
        value["global_shortcut"] = serde_json::json!("Ctrl+Alt+V");
        let settings: AppSettings = serde_json::from_value(value).unwrap();
        assert_eq!(settings.global_shortcut, "Ctrl+Alt+V");
        assert_eq!(settings.file_search_shortcut, "Ctrl+Shift+F");
    }

    #[test]
    fn legacy_file_search_settings_gain_compact_results_without_losing_preferences() {
        let settings: FileSearchSettings = serde_json::from_value(serde_json::json!({
            "everything_path": null,
            "recent_dirs": ["C:\\Docs"],
            "sort": "name_asc",
            "preview_enabled": false
        })).unwrap();
        assert!(settings.compact_results);
        assert!(!settings.preview_enabled);
        assert_eq!(settings.recent_dirs, vec!["C:\\Docs"]);
        let mut settings = settings;
        settings.compact_results = false;
        let restored: FileSearchSettings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert!(!restored.compact_results);
    }

    #[test]
    fn theme_preferences_persist_and_legacy_modes_remain_readable() {
        for mode in ["light", "dark", "system"] {
            let mut value = serde_json::to_value(AppSettings::default()).unwrap();
            value["theme_mode"] = serde_json::json!(mode);
            let settings: AppSettings = serde_json::from_value(value).unwrap();
            let path = std::env::temp_dir().join(format!(
                "super-clipboard-theme-{}.json",
                uuid::Uuid::new_v4()
            ));
            settings.save(&path).unwrap();
            let loaded = AppSettings::load(&path);
            std::fs::remove_file(&path).unwrap();
            let loaded = loaded.unwrap();
            assert_eq!(serde_json::to_value(&loaded).unwrap()["theme_mode"], mode);
            assert_eq!(loaded.global_shortcut, settings.global_shortcut);
        }
    }

    #[test]
    fn legacy_settings_without_theme_keep_the_default() {
        let mut value = serde_json::to_value(AppSettings::default()).unwrap();
        value.as_object_mut().unwrap().remove("theme_mode");
        let loaded: AppSettings = serde_json::from_value(value).unwrap();
        assert_eq!(serde_json::to_value(loaded).unwrap()["theme_mode"], "light");
    }
}

use serde::{Deserialize, Serialize};
use std::path::Path;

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
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }

        let content = std::fs::read_to_string(path)?;
        let settings = serde_json::from_str(&content)?;
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

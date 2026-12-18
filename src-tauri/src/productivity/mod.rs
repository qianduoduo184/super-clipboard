pub mod metadata;
pub mod migration;
pub mod native;
pub mod search;
pub mod security;
pub mod sync;

use serde::{Deserialize, Serialize};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ProductivitySettings {
    pub paste_rules: Vec<crate::system::paste_target::PasteRule>,
    pub excluded_apps: Vec<String>,
    pub mask_previews: bool,
    pub auto_lock_minutes: u64,
    pub skin: String,
    pub scale: f64,
    pub launch_position: String,
    pub compact: bool,
    pub external_editor: Option<String>,
    pub ocr_language: String,
}
impl Default for ProductivitySettings {
    fn default() -> Self {
        Self {
            paste_rules: vec![],
            excluded_apps: vec![],
            mask_previews: false,
            auto_lock_minutes: 5,
            skin: "default".into(),
            scale: 1.,
            launch_position: "remember".into(),
            compact: false,
            external_editor: None,
            ocr_language: "auto".into(),
        }
    }
}
impl ProductivitySettings {
    pub fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.paste_rules.len() <= 100 && self.excluded_apps.len() <= 200,
            "配置项过多"
        );
        for rule in &self.paste_rules {
            rule.validate()?;
        }
        for app in &self.excluded_apps {
            anyhow::ensure!(!app.trim().is_empty() && app.len() <= 1024 && !app.chars().any(char::is_control), "无效应用排除项");
        }
        anyhow::ensure!(
            (0.8..=1.4).contains(&self.scale),
            "界面缩放应在 80%～140% 之间"
        );
        anyhow::ensure!(
            matches!(self.skin.as_str(), "default" | "ocean" | "forest"),
            "未知主题"
        );
        anyhow::ensure!(
            matches!(self.launch_position.as_str(), "remember" | "mouse" | "edge"),
            "未知唤起位置"
        );
        anyhow::ensure!(
            (1..=120).contains(&self.auto_lock_minutes),
            "自动锁定应在 1～120 分钟之间"
        );
        anyhow::ensure!(
            matches!(self.ocr_language.as_str(), "auto" | "zh-Hans" | "en-US"),
            "未知 OCR 语言"
        );
        Ok(())
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct PasteQueue {
    pub ids: Vec<String>,
    pub completed: usize,
    pub cancelled: bool,
    pub busy: bool,
    pub error: Option<String>,
}
impl PasteQueue {
    pub fn finish(&mut self, result: &Result<(), String>) {
        self.busy = false;
        match result {
            Ok(()) => {
                self.completed += 1;
                self.error = None
            }
            Err(e) => self.error = Some(e.clone()),
        }
    }
}
pub struct EditSession {
    pub id: String,
    pub original: String,
    pub path: PathBuf,
}
pub struct FeaturesState {
    pub queue: Mutex<PasteQueue>,
    pub edits: Mutex<HashMap<String, EditSession>>,
    pub security: Mutex<security::SecuritySession>,
    pub ocr_slots: std::sync::Arc<tokio::sync::Semaphore>,
    pub stickers: Mutex<HashMap<String, native::Sticker>>,
}
impl FeaturesState {
    pub fn new() -> Self {
        Self {
            ocr_slots: std::sync::Arc::new(tokio::sync::Semaphore::new(1)),
            queue: Mutex::new(PasteQueue::default()),
            edits: Mutex::new(HashMap::new()),
            security: Mutex::new(security::SecuritySession::default()),
            stickers: Mutex::new(HashMap::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_paste_never_advances_queue() {
        let mut q = PasteQueue {
            ids: vec!["a".into(), "b".into()],
            busy: true,
            ..Default::default()
        };
        q.finish(&Err("focus changed".into()));
        assert_eq!(q.completed, 0);
        assert!(q.error.is_some());
        q.busy = true;
        q.finish(&Ok(()));
        assert_eq!(q.completed, 1);
        assert!(q.error.is_none());
    }
}

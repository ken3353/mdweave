use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;
use crate::theme::Theme;

const STORAGE_KEY: &str = "mdweave-settings";

const MIN_ZOOM: f32 = 0.5;

const MAX_ZOOM: f32 = 2.5;

pub(super) const ZOOM_STEP: f32 = 0.1;

pub(super) const MAX_WRAP_COLUMN: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum ViewMode {
    Edit,
    Preview,
    Split,
    Hybrid,
}

impl ViewMode {
    #[must_use]
    pub(super) const fn next(self) -> Self {
        match self {
            Self::Edit => Self::Preview,
            Self::Preview => Self::Split,
            Self::Split => Self::Hybrid,
            Self::Hybrid => Self::Edit,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
#[expect(clippy::struct_excessive_bools)]
pub(super) struct Settings {
    pub lang: Option<Lang>,
    #[serde(skip, default = "Lang::detect_system")]
    pub system_lang: Lang,
    pub theme: Theme,
    pub mode: ViewMode,
    pub sync_scroll: bool,
    pub word_wrap: bool,
    pub line_numbers: bool,
    pub ruler: bool,
    pub wrap_column: Option<usize>,
    pub font: Option<String>,
    pub font_size: f32,
    pub zoom: f32,
    pub open_files: Vec<PathBuf>,
    pub active_tab: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            lang: None,
            system_lang: Lang::detect_system(),
            theme: Theme::Dark,
            mode: ViewMode::Split,
            sync_scroll: true,
            word_wrap: true,
            line_numbers: true,
            ruler: true,
            wrap_column: None,
            font: None,
            font_size: 14.0,
            zoom: 1.0,
            open_files: Vec::new(),
            active_tab: 0,
        }
    }
}

impl Settings {
    #[must_use]
    pub(super) fn load(storage: Option<&dyn eframe::Storage>) -> Self {
        storage
            .and_then(|s| s.get_string(STORAGE_KEY))
            .and_then(|json| Self::from_json(&json))
            .unwrap_or_default()
    }

    fn from_json(json: &str) -> Option<Self> {
        let mut value: serde_json::Value = serde_json::from_str(json).ok()?;
        if value.get("open_files").is_none() {
            if let Some(path) = value.get("last_file").filter(|v| v.is_string()).cloned() {
                value["open_files"] = serde_json::Value::Array(vec![path]);
            }
        }
        let mut settings: Self = serde_json::from_value(value).ok()?;
        settings.wrap_column = settings
            .wrap_column
            .map(|column| column.clamp(1, MAX_WRAP_COLUMN));
        settings.font_size = settings.font_size.clamp(8.0, 72.0);
        settings.zoom = settings.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
        Some(settings)
    }

    pub(super) fn save(&self, storage: &mut dyn eframe::Storage) {
        if let Ok(json) = serde_json::to_string(self) {
            storage.set_string(STORAGE_KEY, json);
        }
    }

    pub(super) fn zoom_by(&mut self, delta: f32) {
        self.zoom = (self.zoom + delta).clamp(MIN_ZOOM, MAX_ZOOM);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::float_cmp)]

    use super::*;

    #[test]
    fn view_mode_cycles_through_all_modes() {
        assert_eq!(ViewMode::Edit.next(), ViewMode::Preview);
        assert_eq!(ViewMode::Preview.next(), ViewMode::Split);
        assert_eq!(ViewMode::Split.next(), ViewMode::Hybrid);
        assert_eq!(ViewMode::Hybrid.next(), ViewMode::Edit);
    }

    #[test]
    fn zoom_is_clamped() {
        let mut s = Settings::default();
        s.zoom_by(100.0);
        assert_eq!(s.zoom, MAX_ZOOM);
        s.zoom_by(-100.0);
        assert_eq!(s.zoom, MIN_ZOOM);
        for (zoom, expected) in [(0.0, MIN_ZOOM), (100.0, MAX_ZOOM)] {
            let loaded = Settings::from_json(&format!(r#"{{"zoom":{zoom}}}"#)).unwrap();
            assert_eq!(loaded.zoom, expected);
        }
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let s: Settings = serde_json::from_str(r#"{"zoom": 1.5}"#).expect("valid json");
        assert_eq!(s.zoom, 1.5);
        assert_eq!(s.mode, ViewMode::Split);
        assert!(s.sync_scroll);
    }

    #[test]
    fn old_settings_use_editor_defaults() {
        for json in ["{}", r#"{"word_wrap":false,"zoom":1.5}"#] {
            let settings = Settings::from_json(json).expect("legacy settings");
            let saved = serde_json::to_value(settings).expect("serialize settings");
            assert_eq!(saved["line_numbers"], true);
            assert_eq!(saved["ruler"], true);
            assert_eq!(saved["wrap_column"], serde_json::Value::Null);
        }
    }

    #[test]
    fn editor_settings_round_trip() {
        let json = r#"{"line_numbers":false,"ruler":false,"word_wrap":false,"wrap_column":72}"#;
        let settings = Settings::from_json(json).expect("editor settings");
        let saved = serde_json::to_value(settings).expect("serialize settings");
        assert_eq!(saved["line_numbers"], false);
        assert_eq!(saved["ruler"], false);
        assert_eq!(saved["word_wrap"], false);
        assert_eq!(saved["wrap_column"], 72);
    }

    #[test]
    fn open_session_round_trip() {
        let s = Settings {
            open_files: vec![PathBuf::from("one.md"), PathBuf::from("two.md")],
            active_tab: 1,
            ..Settings::default()
        };
        let json = serde_json::to_string(&s).expect("serialize");
        let restored: Settings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored.open_files, s.open_files);
        assert_eq!(restored.active_tab, 1);
    }

    #[test]
    fn font_preferences_round_trip() {
        let s = Settings::from_json(r#"{"font":"Consolas","font_size":20}"#).unwrap();
        let json = serde_json::to_value(s).unwrap();
        assert_eq!(json["font"], "Consolas");
        assert_eq!(json["font_size"], 20.0);
        let defaults = serde_json::to_value(Settings::from_json("{}").unwrap()).unwrap();
        assert_eq!(defaults["font"], serde_json::Value::Null);
        assert_eq!(defaults["font_size"], 14.0);
    }

    #[test]
    fn previous_single_file_preference_migrates_to_tab_session() {
        let restored = Settings::from_json(r#"{"last_file":"previous.md","zoom":1.5}"#)
            .expect("legacy preferences");
        assert_eq!(restored.open_files, vec![PathBuf::from("previous.md")]);
        assert_eq!(restored.zoom, 1.5);
        let modern = Settings::from_json(r#"{"last_file":"old.md","open_files":[]}"#)
            .expect("new preferences");
        assert!(modern.open_files.is_empty());
    }
}

//! The listener's choices, kept in `settings.json` in the app's data folder,
//! as `settings.go` keeps them.

use gpui_kit::component::ThemeMode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What the windows look like: light, dark, or whatever the system says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    /// Follow the system, changing as it changes.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// Every appearance, in the order settings show them.
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    /// What it is called.
    pub fn name(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }

    /// The theme this asks for, given whether the system is dark now.
    pub fn mode(self, system_is_dark: bool) -> ThemeMode {
        match self {
            Appearance::Light => ThemeMode::Light,
            Appearance::Dark => ThemeMode::Dark,
            Appearance::System if system_is_dark => ThemeMode::Dark,
            Appearance::System => ThemeMode::Light,
        }
    }
}

/// What the app speaks: English, Chinese, or whatever the system says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    /// Follow the system.
    #[default]
    System,
    English,
    Chinese,
}

impl Language {
    /// Every language, in the order settings show them.
    pub const ALL: [Language; 3] = [Language::System, Language::English, Language::Chinese];

    /// What it is called, in the language the app speaks now.
    pub fn name(self, now: Language) -> &'static str {
        match (self, now) {
            (Language::System, Language::Chinese) => "跟随系统",
            (Language::System, _) => "System",
            (Language::English, _) => "English",
            (Language::Chinese, _) => "中文",
        }
    }

    /// The language this asks for, given the system's tag.
    pub fn resolved(self, system: &str) -> Language {
        match self {
            Language::System => {
                if system.to_ascii_lowercase().starts_with("zh") {
                    Language::Chinese
                } else {
                    Language::English
                }
            }
            chosen => chosen,
        }
    }
}

/// The listener's choices, and where they were loaded from.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub appearance: Appearance,
    pub language: Language,
    /// Where they are kept; not a choice of the listener's.
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Settings {
    /// Reads the settings in `data_dir`, or answers the defaults.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("settings.json");
        let mut settings: Settings = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        settings.path = Some(path);
        settings
    }

    /// Keeps the settings where they were loaded from, whole or not at all.
    pub fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let Ok(json) = serde_json::to_string_pretty(self) else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let part = path.with_extension("json.part");
        if std::fs::write(&part, json).is_ok() {
            let _ = std::fs::rename(&part, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_reads_as_mygo_writes_it() {
        // The file MyGo leaves behind is still read.
        let settings: Settings =
            serde_json::from_str(r#"{"appearance":"dark"}"#).expect("settings");
        assert_eq!(settings.appearance, Appearance::Dark);
        // Missing, or a word from a newer app, means the system's.
        let settings: Settings = serde_json::from_str("{}").expect("settings");
        assert_eq!(settings.appearance, Appearance::System);
        let settings: Settings =
            serde_json::from_str(r#"{"appearance":"sepia"}"#).unwrap_or_default();
        assert_eq!(settings.appearance, Appearance::System);
    }

    #[test]
    fn the_system_decides_only_when_asked_to() {
        assert_eq!(Appearance::System.mode(true), ThemeMode::Dark);
        assert_eq!(Appearance::System.mode(false), ThemeMode::Light);
        // A choice of the listener's stands, whatever the system says.
        assert_eq!(Appearance::Light.mode(true), ThemeMode::Light);
        assert_eq!(Appearance::Dark.mode(false), ThemeMode::Dark);
    }

    #[test]
    fn the_language_is_kept_as_it_is_written() {
        let settings: Settings =
            serde_json::from_str(r#"{"appearance":"dark","language":"chinese"}"#)
                .expect("settings");
        assert_eq!(settings.language, Language::Chinese);
        // Left to the system, it asks the system.
        assert_eq!(
            Language::System.resolved("zh-Hans-CN"),
            Language::Chinese
        );
        assert_eq!(Language::System.resolved("en-GB"), Language::English);
        // A choice stands whatever the system speaks.
        assert_eq!(Language::English.resolved("zh"), Language::English);
    }
}

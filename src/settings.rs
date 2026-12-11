//! User settings (stored as `settings.json` in the data directory).
//!
//! Every value is validated, both when loaded from disk and when changed
//! from FrdLite's settings page.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::browser::search::{SearchEngine, ENGINE_IDS};
use crate::localization::{BUNDLED, FALLBACK_LANGUAGE};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const MAX_VALUE_CHARS: usize = 2048;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Follow the device (Windows) theme.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn parse(s: &str) -> Option<Theme> {
        match s {
            "system" => Some(Theme::System),
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Language tag of a bundled language. Default: English (not the system language).
    pub language: String,
    pub theme: Theme,
    /// Search engine id (see [`ENGINE_IDS`]). Default: Startpage.
    pub search_engine: String,
    /// Template for the custom engine (contains exactly one `%s`).
    pub custom_search: String,
    /// Show the save dialog for every download.
    pub ask_download_location: bool,
    /// Download folder; empty means the user's Downloads folder.
    pub download_dir: String,
    /// Allow developer tools (F12, context menu "Inspect").
    pub developer_tools: bool,
    /// "newtab" (default) or "restore" (reopen the tabs of the last session).
    pub startup: String,
    /// "off", "basic", "balanced" (default) or "strict".
    pub tracking_prevention: String,
}

pub const STARTUP_MODES: [&str; 2] = ["newtab", "restore"];
pub const TRACKING_LEVELS: [&str; 4] = ["off", "basic", "balanced", "strict"];

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: FALLBACK_LANGUAGE.to_string(),
            theme: Theme::System,
            search_engine: SearchEngine::default().id().to_string(),
            custom_search: String::new(),
            ask_download_location: false,
            download_dir: String::new(),
            developer_tools: true,
            startup: "newtab".to_string(),
            tracking_prevention: "balanced".to_string(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum SettingsError {
    UnknownKey,
    InvalidValue,
}

fn valid_dir(s: &str) -> bool {
    s.is_empty() || (Path::new(s).is_absolute() && !s.contains('\0') && Path::new(s).is_dir())
}

impl Settings {
    /// Load settings; missing or corrupt files give defaults. Invalid
    /// individual values are replaced by defaults.
    pub fn load(path: &Path) -> Settings {
        let parsed = std::fs::metadata(path)
            .ok()
            .filter(|m| m.len() <= MAX_FILE_BYTES)
            .and_then(|_| std::fs::read_to_string(path).ok())
            .and_then(|text| serde_json::from_str::<Settings>(&text).ok());
        let mut s = parsed.unwrap_or_default();
        s.sanitize();
        s
    }

    /// Save atomically (write a temporary file, then rename).
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }

    /// Replace any invalid value with its default.
    pub fn sanitize(&mut self) {
        let defaults = Settings::default();
        if !BUNDLED.iter().any(|(tag, _)| *tag == self.language) {
            self.language = defaults.language;
        }
        if !SearchEngine::is_valid_template(&self.custom_search) {
            self.custom_search.clear();
        }
        if !ENGINE_IDS.contains(&self.search_engine.as_str())
            || (self.search_engine == "custom" && self.custom_search.is_empty())
        {
            self.search_engine = defaults.search_engine;
        }
        if !valid_dir(&self.download_dir) {
            self.download_dir.clear();
        }
        if !STARTUP_MODES.contains(&self.startup.as_str()) {
            self.startup = defaults.startup;
        }
        if !TRACKING_LEVELS.contains(&self.tracking_prevention.as_str()) {
            self.tracking_prevention = defaults.tracking_prevention;
        }
    }

    /// Change one setting by its (camelCase) key. On error nothing changes.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), SettingsError> {
        if value.chars().count() > MAX_VALUE_CHARS {
            return Err(SettingsError::InvalidValue);
        }
        let parse_bool = |v: &str| match v {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(SettingsError::InvalidValue),
        };
        match key {
            "language" => {
                if !BUNDLED.iter().any(|(tag, _)| *tag == value) {
                    return Err(SettingsError::InvalidValue);
                }
                self.language = value.to_string();
            }
            "theme" => self.theme = Theme::parse(value).ok_or(SettingsError::InvalidValue)?,
            "searchEngine" => {
                if !ENGINE_IDS.contains(&value)
                    || (value == "custom" && self.custom_search.is_empty())
                {
                    return Err(SettingsError::InvalidValue);
                }
                self.search_engine = value.to_string();
            }
            "customSearch" => {
                let v = value.trim();
                if !v.is_empty() && !SearchEngine::is_valid_template(v) {
                    return Err(SettingsError::InvalidValue);
                }
                self.custom_search = v.to_string();
                if v.is_empty() && self.search_engine == "custom" {
                    self.search_engine = Settings::default().search_engine;
                }
            }
            "askDownloadLocation" => self.ask_download_location = parse_bool(value)?,
            "developerTools" => self.developer_tools = parse_bool(value)?,
            "startup" => {
                if !STARTUP_MODES.contains(&value) {
                    return Err(SettingsError::InvalidValue);
                }
                self.startup = value.to_string();
            }
            "trackingPrevention" => {
                if !TRACKING_LEVELS.contains(&value) {
                    return Err(SettingsError::InvalidValue);
                }
                self.tracking_prevention = value.to_string();
            }
            "downloadDir" => {
                let v = value.trim();
                if !valid_dir(v) {
                    return Err(SettingsError::InvalidValue);
                }
                self.download_dir = v.to_string();
            }
            _ => return Err(SettingsError::UnknownKey),
        }
        Ok(())
    }

    /// The configured search engine.
    pub fn engine(&self) -> SearchEngine {
        SearchEngine::from_id(&self.search_engine, Some(&self.custom_search))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d =
            std::env::temp_dir().join(format!("frdlite-settings-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn defaults_are_english_system_theme_startpage() {
        let s = Settings::default();
        assert_eq!(s.language, "en-US");
        assert_eq!(s.theme, Theme::System);
        assert_eq!(s.engine(), SearchEngine::Startpage);
        assert!(s.developer_tools);
    }

    #[test]
    fn set_validates() {
        let mut s = Settings::default();
        assert!(s.set("language", "ms-MY").is_ok());
        assert_eq!(s.language, "ms-MY");
        assert_eq!(s.set("language", "xx-XX"), Err(SettingsError::InvalidValue));
        assert_eq!(s.language, "ms-MY");
        assert!(s.set("theme", "dark").is_ok());
        assert_eq!(s.set("theme", "purple"), Err(SettingsError::InvalidValue));
        assert!(s.set("searchEngine", "ecosia").is_ok());
        assert_eq!(
            s.set("searchEngine", "evil"),
            Err(SettingsError::InvalidValue)
        );
        assert_eq!(s.set("nope", "x"), Err(SettingsError::UnknownKey));
        assert_eq!(
            s.set("developerTools", "maybe"),
            Err(SettingsError::InvalidValue)
        );
        assert!(s.set("developerTools", "false").is_ok());
        assert_eq!(
            s.set("language", &"a".repeat(5000)),
            Err(SettingsError::InvalidValue)
        );
    }

    #[test]
    fn startup_and_tracking_settings() {
        let mut s = Settings::default();
        assert_eq!(
            (s.startup.as_str(), s.tracking_prevention.as_str()),
            ("newtab", "balanced")
        );
        assert!(s.set("startup", "restore").is_ok());
        assert!(s.set("trackingPrevention", "strict").is_ok());
        assert_eq!(s.set("startup", "x"), Err(SettingsError::InvalidValue));
        assert_eq!(
            s.set("trackingPrevention", "max"),
            Err(SettingsError::InvalidValue)
        );
        s.startup = "bogus".into();
        s.tracking_prevention = "bogus".into();
        s.sanitize();
        assert_eq!(
            (s.startup.as_str(), s.tracking_prevention.as_str()),
            ("newtab", "balanced")
        );
    }

    #[test]
    fn custom_engine_needs_valid_template() {
        let mut s = Settings::default();
        assert_eq!(
            s.set("searchEngine", "custom"),
            Err(SettingsError::InvalidValue)
        );
        assert_eq!(
            s.set("customSearch", "javascript:%s"),
            Err(SettingsError::InvalidValue)
        );
        s.set("customSearch", "https://example.org/?q=%s").unwrap();
        s.set("searchEngine", "custom").unwrap();
        assert_eq!(s.engine().search_url("a b"), "https://example.org/?q=a+b");
        s.set("customSearch", "").unwrap();
        assert_eq!(
            s.search_engine, "startpage",
            "falls back when template removed"
        );
    }

    #[test]
    fn download_dir_must_be_an_existing_absolute_dir() {
        let mut s = Settings::default();
        let d = tmp("dir");
        assert!(s.set("downloadDir", d.to_str().unwrap()).is_ok());
        assert_eq!(
            s.set("downloadDir", "relative/path"),
            Err(SettingsError::InvalidValue)
        );
        assert_eq!(
            s.set("downloadDir", d.join("missing").to_str().unwrap()),
            Err(SettingsError::InvalidValue)
        );
        assert!(s.set("downloadDir", "").is_ok());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn save_load_roundtrip_and_corruption() {
        let d = tmp("rt");
        let p = d.join("settings.json");
        let mut s = Settings::default();
        s.set("theme", "light").unwrap();
        s.set("language", "zh-CN").unwrap();
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(Settings::load(&p), Settings::default());
        std::fs::write(
            &p,
            r#"{"language":"fr-FR","searchEngine":"nope","theme":"dark","unknown":1}"#,
        )
        .unwrap();
        let l = Settings::load(&p);
        assert_eq!(
            (l.language.as_str(), l.search_engine.as_str(), l.theme),
            ("en-US", "startpage", Theme::Dark)
        );
        assert_eq!(Settings::load(&d.join("absent.json")), Settings::default());
        let _ = std::fs::remove_dir_all(d);
    }
}

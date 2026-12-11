//! Session restore: the addresses of the open tabs, saved as `session.json`.
//! Platform independent. Only http(s) addresses are stored.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bookmarks::normalize_url;

const MAX_TABS: usize = 50;
const MAX_URL_LEN: usize = 2048;
const MAX_FILE_BYTES: u64 = 512 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<String>,
    /// Index into `tabs` of the active tab.
    pub active: usize,
}

impl Session {
    /// Build from `(url, is_web, is_active)` triples; non-web tabs are skipped.
    pub fn from_tabs<'a>(tabs: impl IntoIterator<Item = (&'a str, bool, bool)>) -> Session {
        let mut s = Session::default();
        for (url, is_web, active) in tabs {
            if !is_web || url.len() > MAX_URL_LEN || s.tabs.len() >= MAX_TABS {
                continue;
            }
            if let Ok(u) = normalize_url(url) {
                if active {
                    s.active = s.tabs.len();
                }
                s.tabs.push(u);
            }
        }
        s
    }

    /// Drop invalid entries and fix the active index.
    pub fn sanitize(&mut self) {
        let active_url = self.tabs.get(self.active).cloned();
        self.tabs
            .retain(|u| u.len() <= MAX_URL_LEN && normalize_url(u).is_ok());
        self.tabs.truncate(MAX_TABS);
        self.active = active_url
            .and_then(|a| self.tabs.iter().position(|u| *u == a))
            .unwrap_or(0);
    }

    pub fn load(path: &Path) -> Session {
        let parsed = std::fs::metadata(path)
            .ok()
            .filter(|m| m.len() <= MAX_FILE_BYTES)
            .and_then(|_| std::fs::read_to_string(path).ok())
            .and_then(|t| serde_json::from_str::<Session>(&t).ok());
        let mut s = parsed.unwrap_or_default();
        s.sanitize();
        s
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Write atomically.
    pub fn save_json(path: &Path, json: &str) -> std::io::Result<()> {
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_from_tabs() {
        let s = Session::from_tabs([
            ("https://a.com/", true, false),
            ("", false, false),
            ("https://b.com/", true, true),
            ("javascript:alert(1)", true, false),
        ]);
        assert_eq!(s.tabs, vec!["https://a.com/", "https://b.com/"]);
        assert_eq!(s.active, 1);
    }

    #[test]
    fn limits_tab_count() {
        let urls: Vec<String> = (0..80).map(|i| format!("https://a.com/{i}")).collect();
        let s = Session::from_tabs(urls.iter().map(|u| (u.as_str(), true, false)));
        assert_eq!(s.tabs.len(), MAX_TABS);
    }

    #[test]
    fn load_sanitizes() {
        let dir = std::env::temp_dir().join(format!("frdlite-session-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("session.json");
        std::fs::write(
            &p,
            r#"{"tabs":["file:///c:/x","https://ok.com/","javascript:1","https://two.com/"],"active":3}"#,
        )
        .unwrap();
        let s = Session::load(&p);
        assert_eq!(s.tabs, vec!["https://ok.com/", "https://two.com/"]);
        assert_eq!(s.active, 1, "active follows its address");
        std::fs::write(&p, "{broken").unwrap();
        assert_eq!(Session::load(&p), Session::default());
        assert_eq!(Session::load(&dir.join("none.json")), Session::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn roundtrip_json() {
        let s = Session::from_tabs([("https://a.com/", true, true)]);
        let back: Session = serde_json::from_str(&s.to_json()).unwrap();
        assert_eq!(back, s);
    }
}

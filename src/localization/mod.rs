//! Localization from JSON files in `assets/languages/`.
//!
//! The four bundled languages are embedded at build time. To add a language,
//! add `assets/languages/<tag>.json` and one line to [`BUNDLED`].

use std::collections::{BTreeMap, HashMap};

pub const FALLBACK_LANGUAGE: &str = "en-US";

/// (language tag, JSON contents)
pub const BUNDLED: [(&str, &str); 4] = [
    ("en-US", include_str!("../../assets/languages/en-US.json")),
    ("ms-MY", include_str!("../../assets/languages/ms-MY.json")),
    ("hi-IN", include_str!("../../assets/languages/hi-IN.json")),
    ("zh-CN", include_str!("../../assets/languages/zh-CN.json")),
];

pub struct Localizer {
    language: String,
    strings: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

fn load(tag: &str) -> Option<HashMap<String, String>> {
    let (_, json) = BUNDLED.iter().find(|(t, _)| t.eq_ignore_ascii_case(tag))?;
    serde_json::from_str(json).ok()
}

/// Map a Windows/BCP-47 locale name (e.g. `ms`, `ms-MY`, `zh-Hans-CN`) to a
/// bundled language tag.
pub fn match_locale(locale: &str) -> &'static str {
    let lower = locale.to_ascii_lowercase();
    let primary = lower.split(['-', '_']).next().unwrap_or("");
    match primary {
        "ms" => "ms-MY",
        "hi" => "hi-IN",
        "zh" => "zh-CN",
        _ => FALLBACK_LANGUAGE,
    }
}

impl Localizer {
    pub fn new(tag: &str) -> Self {
        let fallback = load(FALLBACK_LANGUAGE).unwrap_or_default();
        let (language, strings) = match load(tag) {
            Some(s) => (tag.to_string(), s),
            None => (FALLBACK_LANGUAGE.to_string(), fallback.clone()),
        };
        Self {
            language,
            strings,
            fallback,
        }
    }

    pub fn from_locale(locale: &str) -> Self {
        Self::new(match_locale(locale))
    }

    pub fn language(&self) -> &str {
        &self.language
    }

    /// Translated string; falls back to English, then to the key itself.
    pub fn get(&self, key: &str) -> String {
        self.strings
            .get(key)
            .or_else(|| self.fallback.get(key))
            .cloned()
            .unwrap_or_else(|| key.to_string())
    }

    /// All strings (with fallback applied), sorted, for sending to UI pages.
    pub fn all(&self) -> BTreeMap<String, String> {
        let mut out: BTreeMap<String, String> = self
            .fallback
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for (k, v) in &self.strings {
            out.insert(k.clone(), v.clone());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_bundled_files_parse_and_have_english_keys() {
        let en = load("en-US").expect("en-US parses");
        for (tag, _) in BUNDLED {
            let map = load(tag).unwrap_or_else(|| panic!("{tag} must parse"));
            for key in en.keys() {
                let v = map
                    .get(key)
                    .unwrap_or_else(|| panic!("{tag} missing key {key}"));
                assert!(!v.trim().is_empty(), "{tag}:{key} empty");
            }
            assert_eq!(map.len(), en.len(), "{tag} has extra keys");
        }
    }

    #[test]
    fn fallback_and_unknown_key() {
        let l = Localizer::new("xx-XX");
        assert_eq!(l.language(), "en-US");
        assert_eq!(l.get("no.such.key"), "no.such.key");
    }

    #[test]
    fn locale_matching() {
        assert_eq!(match_locale("ms-MY"), "ms-MY");
        assert_eq!(match_locale("zh-Hans-CN"), "zh-CN");
        assert_eq!(match_locale("hi"), "hi-IN");
        assert_eq!(match_locale("fr-FR"), "en-US");
        assert_eq!(Localizer::from_locale("ms").language(), "ms-MY");
    }
}

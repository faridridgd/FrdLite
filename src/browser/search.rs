//! Search engine definitions.

use url::form_urlencoded;

/// A supported search engine.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SearchEngine {
    Google,
    Bing,
    DuckDuckGo,
    Brave,
    #[default]
    Startpage,
    Yahoo,
    Ecosia,
    /// Custom engine: an http(s) URL template containing `%s`.
    Custom(String),
}

impl SearchEngine {
    /// URL template; `%s` is replaced by the encoded query.
    pub fn template(&self) -> &str {
        match self {
            SearchEngine::Google => "https://www.google.com/search?q=%s",
            SearchEngine::Bing => "https://www.bing.com/search?q=%s",
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=%s",
            SearchEngine::Brave => "https://search.brave.com/search?q=%s",
            SearchEngine::Startpage => "https://www.startpage.com/sp/search?query=%s",
            SearchEngine::Ecosia => "https://www.ecosia.org/search?q=%s",
            SearchEngine::Yahoo => "https://search.yahoo.com/search?p=%s",
            SearchEngine::Custom(t) => t,
        }
    }

    /// Stable identifier used in settings files.
    pub fn id(&self) -> &'static str {
        match self {
            SearchEngine::Google => "google",
            SearchEngine::Bing => "bing",
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::Brave => "brave",
            SearchEngine::Startpage => "startpage",
            SearchEngine::Ecosia => "ecosia",
            SearchEngine::Yahoo => "yahoo",
            SearchEngine::Custom(_) => "custom",
        }
    }

    /// Parse an identifier. A custom template is only accepted when it is an
    /// http(s) URL containing `%s`; otherwise the default engine is returned.
    pub fn from_id(id: &str, custom_template: Option<&str>) -> Self {
        match id.to_ascii_lowercase().as_str() {
            "google" => SearchEngine::Google,
            "bing" => SearchEngine::Bing,
            "duckduckgo" => SearchEngine::DuckDuckGo,
            "brave" => SearchEngine::Brave,
            "startpage" => SearchEngine::Startpage,
            "ecosia" => SearchEngine::Ecosia,
            "yahoo" => SearchEngine::Yahoo,
            "custom" => match custom_template {
                Some(t) if Self::is_valid_template(t) => SearchEngine::Custom(t.to_string()),
                _ => SearchEngine::default(),
            },
            _ => SearchEngine::default(),
        }
    }

    /// Whether `template` is a usable custom search template.
    pub fn is_valid_template(template: &str) -> bool {
        (template.starts_with("https://") || template.starts_with("http://"))
            && template.matches("%s").count() == 1
    }

    /// Display name (brand names are not translated).
    pub fn name(&self) -> &'static str {
        match self {
            SearchEngine::Google => "Google",
            SearchEngine::Bing => "Bing",
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Brave => "Brave Search",
            SearchEngine::Startpage => "Startpage",
            SearchEngine::Yahoo => "Yahoo",
            SearchEngine::Ecosia => "Ecosia",
            SearchEngine::Custom(_) => "Custom",
        }
    }

    /// Build the search URL for `query`.
    pub fn search_url(&self, query: &str) -> String {
        let encoded: String = form_urlencoded::byte_serialize(query.as_bytes()).collect();
        self.template().replace("%s", &encoded)
    }
}

/// Identifiers of all selectable engines, in display order.
pub const ENGINE_IDS: [&str; 8] = [
    "startpage",
    "google",
    "duckduckgo",
    "brave",
    "bing",
    "yahoo",
    "ecosia",
    "custom",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_startpage() {
        assert_eq!(SearchEngine::default(), SearchEngine::Startpage);
        assert!(SearchEngine::default()
            .search_url("a b")
            .contains("startpage.com"));
    }

    #[test]
    fn every_listed_id_parses() {
        for id in ENGINE_IDS {
            if id != "custom" {
                assert_eq!(SearchEngine::from_id(id, None).id(), id);
            }
        }
    }

    #[test]
    fn encodes_query() {
        assert_eq!(
            SearchEngine::Google.search_url("rust & wasm"),
            "https://www.google.com/search?q=rust+%26+wasm"
        );
    }

    #[test]
    fn custom_template_validation() {
        assert!(SearchEngine::is_valid_template("https://example.org/?q=%s"));
        assert!(!SearchEngine::is_valid_template("https://example.org/"));
        assert!(!SearchEngine::is_valid_template("javascript:%s"));
        assert!(!SearchEngine::is_valid_template("https://a/%s/%s"));
        assert_eq!(
            SearchEngine::from_id("custom", Some("ftp://x/%s")),
            SearchEngine::Startpage
        );
    }

    #[test]
    fn ids_roundtrip() {
        for e in [
            SearchEngine::Google,
            SearchEngine::Bing,
            SearchEngine::DuckDuckGo,
            SearchEngine::Brave,
            SearchEngine::Startpage,
            SearchEngine::Yahoo,
            SearchEngine::Ecosia,
        ] {
            assert_eq!(SearchEngine::from_id(e.id(), None), e);
        }
    }
}

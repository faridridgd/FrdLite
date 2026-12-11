//! Trusted internal pages (browser chrome and new tab page).
//!
//! These are embedded in the executable, load no external resources, and are
//! rendered locally.

use crate::localization::Localizer;

/// The browser chrome (tab strip + toolbar) HTML.
pub const CHROME_HTML: &str = include_str!("chrome.html");
const NEWTAB_TEMPLATE: &str = include_str!("newtab.html");
const BOOKMARKS_TEMPLATE: &str = include_str!("bookmarks.html");
const SETTINGS_TEMPLATE: &str = include_str!("settings.html");
const DOWNLOADS_TEMPLATE: &str = include_str!("downloads.html");
const EXTENSIONS_TEMPLATE: &str = include_str!("extensions.html");
const HISTORY_TEMPLATE: &str = include_str!("history.html");
const PRIVACY_TEMPLATE: &str = include_str!("privacy.html");
const BASE_CSS: &str = include_str!("base.css");

/// Height of the chrome area in CSS pixels (tab strip + toolbar).
pub const CHROME_HEIGHT_CSS: i32 = 120;

/// Escape text for safe inclusion in HTML text or attribute values.
pub fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Render the new tab page for the given localizer.
pub fn render_new_tab(loc: &Localizer) -> String {
    NEWTAB_TEMPLATE
        .replace("{{LANG}}", &escape_html(loc.language()))
        .replace("{{TITLE}}", &escape_html(&loc.get("tab.newtab_title")))
        .replace("{{TAGLINE}}", &escape_html(&loc.get("app.tagline")))
        .replace(
            "{{SEARCH_PLACEHOLDER}}",
            &escape_html(&loc.get("newtab.search_placeholder")),
        )
        .replace("{{GITHUB_LABEL}}", &escape_html(&loc.get("newtab.github")))
        .replace("{{GITHUB_URL}}", crate::REPOSITORY)
        .replace("{{VERSION}}", crate::VERSION)
}

/// Render the bookmark manager page. UI strings are embedded as JSON; `<`
/// is escaped so the JSON cannot close the script element.
pub fn render_bookmarks(loc: &Localizer) -> String {
    let strings = serde_json::to_string(&loc.all())
        .unwrap_or_else(|_| "{}".into())
        .replace('<', "\\u003c");
    BOOKMARKS_TEMPLATE
        .replace("{{LANG}}", &escape_html(loc.language()))
        .replace("{{TITLE}}", &escape_html(&loc.get("bookmarks.title")))
        .replace("{{STRINGS_JSON}}", &strings)
}

fn render_with_strings(template: &str, loc: &Localizer, title_key: &str) -> String {
    let strings = serde_json::to_string(&loc.all())
        .unwrap_or_else(|_| "{}".into())
        .replace('<', "\\u003c");
    // Substitute the small placeholders first; the strings JSON last, so text
    // inside translations can never be mistaken for a placeholder.
    template
        .replace("{{BASE_CSS}}", BASE_CSS)
        .replace("{{LANG}}", &escape_html(loc.language()))
        .replace("{{TITLE}}", &escape_html(&loc.get(title_key)))
        .replace("{{STRINGS_JSON}}", &strings)
}

/// Render the settings page.
pub fn render_settings(loc: &Localizer) -> String {
    render_with_strings(SETTINGS_TEMPLATE, loc, "settings.title")
}

/// Render the downloads page.
pub fn render_downloads(loc: &Localizer) -> String {
    render_with_strings(DOWNLOADS_TEMPLATE, loc, "downloads.title")
}

/// Render the history page.
pub fn render_history(loc: &Localizer) -> String {
    render_with_strings(HISTORY_TEMPLATE, loc, "history.title")
}

/// Render the privacy page.
pub fn render_privacy(loc: &Localizer) -> String {
    render_with_strings(PRIVACY_TEMPLATE, loc, "privacy.title")
}

/// Render the extensions page.
pub fn render_extensions(loc: &Localizer) -> String {
    render_with_strings(EXTENSIONS_TEMPLATE, loc, "extensions.title")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes() {
        assert_eq!(
            escape_html(r#"<a href="x">&'"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
    }

    #[test]
    fn new_tab_has_no_leftover_placeholders_or_external_resources() {
        for tag in ["en-US", "ms-MY", "hi-IN", "zh-CN"] {
            let html = render_new_tab(&Localizer::new(tag));
            assert!(!html.contains("{{"), "{tag}: unreplaced placeholder");
            assert!(!html.contains("src=\"http"), "external script/img");
            assert!(!html.contains("href=\"http://"), "insecure link");
            assert!(!html.contains("cdn."), "cdn reference");
        }
    }

    #[test]
    fn bookmarks_page_renders_for_all_languages() {
        for tag in ["en-US", "ms-MY", "hi-IN", "zh-CN"] {
            let html = render_bookmarks(&Localizer::new(tag));
            assert!(!html.contains("{{"), "{tag}: unreplaced placeholder");
            assert!(html.contains("bookmarks.import"));
        }
    }

    #[test]
    fn new_pages_render_for_all_languages() {
        for tag in ["en-US", "ms-MY", "hi-IN", "zh-CN"] {
            let loc = Localizer::new(tag);
            for html in [
                render_settings(&loc),
                render_downloads(&loc),
                render_extensions(&loc),
                render_history(&loc),
                render_privacy(&loc),
            ] {
                assert!(!html.contains("{{"), "{tag}: unreplaced placeholder");
                assert!(html.contains("--primary:#10B981"), "base css inlined");
                assert!(html.contains("default-src 'none'"), "CSP present");
            }
        }
    }

    #[test]
    fn every_string_used_by_pages_exists() {
        // Every t("...") key referenced in the page scripts must exist in English.
        let en = Localizer::new("en-US").all();
        let re_keys = |src: &str| -> Vec<String> {
            let mut out = Vec::new();
            let mut rest = src;
            while let Some(i) = rest.find("t(\"") {
                rest = &rest[i + 3..];
                if let Some(j) = rest.find('"') {
                    let k = &rest[..j];
                    if k.contains('.') && !k.ends_with('.') && !k.contains(' ') {
                        out.push(k.to_string());
                    }
                }
            }
            out
        };
        for (name, src) in [
            ("settings", SETTINGS_TEMPLATE),
            ("downloads", DOWNLOADS_TEMPLATE),
            ("extensions", EXTENSIONS_TEMPLATE),
            ("history", HISTORY_TEMPLATE),
            ("privacy", PRIVACY_TEMPLATE),
            ("chrome", CHROME_HTML),
        ] {
            for k in re_keys(src) {
                assert!(en.contains_key(&k), "{name}: missing string {k}");
            }
        }
    }

    #[test]
    fn internal_pages_load_nothing_external() {
        for html in [
            CHROME_HTML,
            NEWTAB_TEMPLATE,
            BOOKMARKS_TEMPLATE,
            SETTINGS_TEMPLATE,
            DOWNLOADS_TEMPLATE,
            EXTENSIONS_TEMPLATE,
            HISTORY_TEMPLATE,
            PRIVACY_TEMPLATE,
            BASE_CSS,
        ] {
            assert!(!html.contains("@import"));
            assert!(!html.contains("fonts.googleapis"));
            assert!(!html.contains("<script src"));
            assert!(!html.contains("<link "));
            assert!(
                !html.contains("innerHTML"),
                "use textContent for untrusted data"
            );
        }
    }
}

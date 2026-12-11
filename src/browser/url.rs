//! Address-bar input resolution and navigation policy.

use super::search::SearchEngine;
use url::{Host, Url};

/// Why an input was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockReason {
    Empty,
    UnsupportedScheme,
}

/// Result of resolving address-bar input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolved {
    /// Navigate to this absolute URL.
    Navigate(String),
    Blocked(BlockReason),
}

const MAX_INPUT_LEN: usize = 2048;
const BLOCKED_PREFIXES: [&str; 8] = [
    "javascript:",
    "file:",
    "data:",
    "vbscript:",
    "blob:",
    "about:",
    "view-source:",
    "chrome:",
];

/// Turn what the user typed into a URL or a search URL.
///
/// Only `http` and `https` destinations are produced. Dangerous schemes such
/// as `javascript:` and `file:` are blocked rather than searched.
pub fn resolve_input(input: &str, engine: &SearchEngine) -> Resolved {
    let input = input.trim();
    if input.is_empty() {
        return Resolved::Blocked(BlockReason::Empty);
    }
    if input.len() > MAX_INPUT_LEN {
        return Resolved::Blocked(BlockReason::UnsupportedScheme);
    }
    let lower = input.to_ascii_lowercase();

    if let Some(idx) = lower.find("://") {
        let scheme = &lower[..idx];
        if (scheme == "http" || scheme == "https") && !input.contains(char::is_whitespace) {
            if let Ok(u) = Url::parse(input) {
                if u.host().is_some() {
                    return Resolved::Navigate(u.to_string());
                }
            }
            return Resolved::Navigate(engine.search_url(input));
        }
        if scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        {
            return Resolved::Blocked(BlockReason::UnsupportedScheme);
        }
    }
    if BLOCKED_PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return Resolved::Blocked(BlockReason::UnsupportedScheme);
    }

    if !input.contains(char::is_whitespace) {
        if let Some(url) = host_like_to_url(input) {
            return Resolved::Navigate(url);
        }
    }
    Resolved::Navigate(engine.search_url(input))
}

/// Interpret `input` (no scheme) as a host[:port][/path] and return a URL.
fn host_like_to_url(input: &str) -> Option<String> {
    if input.contains('@') {
        return None;
    }
    let host_port = input.split(['/', '?', '#']).next()?;
    let host = strip_port(host_port);
    let use_http = if host.eq_ignore_ascii_case("localhost")
        || is_ipv4_quad(host)
        || (host.starts_with('[') && host.ends_with(']'))
    {
        true
    } else if is_domain_like(host) {
        false
    } else {
        return None;
    };
    let candidate = format!("{}://{}", if use_http { "http" } else { "https" }, input);
    let u = Url::parse(&candidate).ok()?;
    match u.host()? {
        Host::Domain(_) | Host::Ipv4(_) | Host::Ipv6(_) => Some(u.to_string()),
    }
}

fn strip_port(host_port: &str) -> &str {
    if host_port.starts_with('[') {
        return match host_port.find("]") {
            Some(end) => &host_port[..=end],
            None => host_port,
        };
    }
    match host_port.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => h,
        _ => host_port,
    }
}

fn is_ipv4_quad(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.len() <= 3
                && p.chars().all(|c| c.is_ascii_digit())
                && p.parse::<u16>().map(|n| n <= 255).unwrap_or(false)
        })
}

fn is_domain_like(s: &str) -> bool {
    if !s.contains('.') {
        return false;
    }
    let labels: Vec<&str> = s.split('.').collect();
    if labels
        .iter()
        .any(|l| l.is_empty() || l.starts_with('-') || l.ends_with('-'))
    {
        return false;
    }
    if !labels
        .iter()
        .all(|l| l.chars().all(|c| c.is_alphanumeric() || c == '-'))
    {
        return false;
    }
    let tld = labels[labels.len() - 1];
    tld.chars().count() >= 2 && tld.chars().any(|c| c.is_alphabetic())
}

/// Navigation policy for external (untrusted) content: only http(s) and
/// `about:blank` are allowed. Everything else (file:, javascript:, ...) is
/// cancelled by the host.
pub fn is_allowed_external_navigation(uri: &str) -> bool {
    let lower = uri.trim().to_ascii_lowercase();
    lower == "about:blank" || lower.starts_with("https://") || lower.starts_with("http://")
}

/// Whether the address bar should display `uri` (internal pages show nothing).
pub fn display_url(uri: &str) -> &str {
    if uri.starts_with("data:") || uri == "about:blank" {
        ""
    } else {
        uri
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(s: &str) -> Resolved {
        resolve_input(s, &SearchEngine::DuckDuckGo)
    }
    fn nav(s: &str) -> String {
        match r(s) {
            Resolved::Navigate(u) => u,
            other => panic!("expected navigate for {s:?}, got {other:?}"),
        }
    }

    #[test]
    fn full_urls() {
        assert_eq!(nav("https://example.com"), "https://example.com/");
        assert_eq!(
            nav("  http://example.com/a?b=1 "),
            "http://example.com/a?b=1"
        );
    }

    #[test]
    fn bare_domains_default_to_https() {
        assert_eq!(nav("example.com"), "https://example.com/");
        assert_eq!(nav("example.com/path?q=1"), "https://example.com/path?q=1");
        assert_eq!(
            nav("sub.example.co.uk:8443"),
            "https://sub.example.co.uk:8443/"
        );
    }

    #[test]
    fn local_addresses_use_http() {
        assert_eq!(nav("localhost:3000"), "http://localhost:3000/");
        assert_eq!(nav("192.168.1.1"), "http://192.168.1.1/");
    }

    #[test]
    fn numbers_and_words_are_searches() {
        assert!(nav("3.14").starts_with("https://duckduckgo.com/?q="));
        assert!(nav("hello").starts_with("https://duckduckgo.com/?q="));
        assert!(nav("rust lang tutorial").contains("rust+lang+tutorial"));
        assert!(nav("user@example.com").starts_with("https://duckduckgo.com/"));
    }

    #[test]
    fn dangerous_schemes_blocked() {
        for s in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "file:///C:/Windows/win.ini",
            "file://C:/x",
            "data:text/html,<b>x",
            "ftp://example.com",
            "about:config",
            "view-source:https://a.com",
        ] {
            assert_eq!(
                r(s),
                Resolved::Blocked(BlockReason::UnsupportedScheme),
                "{s}"
            );
        }
    }

    #[test]
    fn empty_blocked() {
        assert_eq!(r("   "), Resolved::Blocked(BlockReason::Empty));
    }

    #[test]
    fn external_policy() {
        assert!(is_allowed_external_navigation("https://a.com"));
        assert!(is_allowed_external_navigation("HTTP://a.com"));
        assert!(is_allowed_external_navigation("about:blank"));
        assert!(!is_allowed_external_navigation("file:///etc/passwd"));
        assert!(!is_allowed_external_navigation("javascript:1"));
        assert!(!is_allowed_external_navigation("data:text/html,x"));
    }

    #[test]
    fn display() {
        assert_eq!(display_url("data:text/html;charset=utf-8,abc"), "");
        assert_eq!(display_url("https://a.com/"), "https://a.com/");
    }
}

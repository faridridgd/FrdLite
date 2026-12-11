//! Command-line handling.

/// How this process should start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Launch {
    Normal,
    /// Private window: tabs use WebView2 InPrivate mode.
    Private,
}

pub const ARG_PRIVATE: &str = "--private";
pub const ARG_NEW_WINDOW: &str = "--new-window";

/// Parse arguments (without the program name). Unknown arguments are ignored.
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Launch {
    if args.into_iter().any(|a| a == ARG_PRIVATE) {
        Launch::Private
    } else {
        Launch::Normal
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Launch {
        parse(a.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parses() {
        assert_eq!(p(&[]), Launch::Normal);
        assert_eq!(p(&["--new-window"]), Launch::Normal);
        assert_eq!(p(&["--private"]), Launch::Private);
        assert_eq!(p(&["--x", "--private"]), Launch::Private);
        assert_eq!(p(&["--PRIVATE"]), Launch::Normal);
    }
}

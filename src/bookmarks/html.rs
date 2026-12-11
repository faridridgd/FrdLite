//! Import and export of Netscape-format bookmark HTML files (the format
//! used by Chrome, Edge, Firefox and others).

use super::{normalize_url, BookmarkError, Store};

/// Largest import file accepted (bytes).
pub const MAX_IMPORT_BYTES: usize = 20 * 1024 * 1024;
const MAX_IMPORT_ITEMS: usize = 50_000;
const MAX_DEPTH: usize = 32;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct ImportStats {
    pub bookmarks: usize,
    pub folders: usize,
    /// Entries ignored (unsupported scheme, invalid, duplicate).
    pub skipped: usize,
}

#[derive(Debug)]
pub enum ImportError {
    TooLarge,
    TooManyItems,
    Db(BookmarkError),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::TooLarge => write!(f, "file is too large"),
            ImportError::TooManyItems => write!(f, "file has too many entries"),
            ImportError::Db(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<BookmarkError> for ImportError {
    fn from(e: BookmarkError) -> Self {
        ImportError::Db(e)
    }
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

/// Export every bookmark and folder as a Netscape bookmark HTML document.
pub fn export(store: &Store) -> Result<String, BookmarkError> {
    let folders = store.folders()?;
    let bookmarks = store.bookmarks()?;
    let mut out = String::from(
        "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n\
         <!-- This is an automatically generated file. It will be read and overwritten. DO NOT EDIT! -->\n\
         <META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n\
         <TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n",
    );
    write_level(&mut out, None, &folders, &bookmarks, 1, 0);
    out.push_str("</DL><p>\n");
    Ok(out)
}

fn write_level(
    out: &mut String,
    parent: Option<i64>,
    folders: &[super::Folder],
    bookmarks: &[super::Bookmark],
    indent: usize,
    depth: usize,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let pad = "    ".repeat(indent);
    for f in folders.iter().filter(|f| f.parent_id == parent) {
        out.push_str(&format!(
            "{pad}<DT><H3>{}</H3>\n{pad}<DL><p>\n",
            esc(&f.name)
        ));
        write_level(out, Some(f.id), folders, bookmarks, indent + 1, depth + 1);
        out.push_str(&format!("{pad}</DL><p>\n"));
    }
    for b in bookmarks.iter().filter(|b| b.folder_id == parent) {
        out.push_str(&format!(
            "{pad}<DT><A HREF=\"{}\">{}</A>\n",
            esc(&b.url),
            esc(&b.title)
        ));
    }
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let decoded = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => ent.strip_prefix('#').and_then(|n| {
                let code = match n.strip_prefix(['x', 'X']) {
                    Some(h) => u32::from_str_radix(h, 16).ok(),
                    None => n.parse().ok(),
                };
                code.and_then(char::from_u32)
            }),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Value of attribute `name` in a raw tag attribute string.
fn attr(raw: &str, name: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find(name) {
        let start = from + i;
        let before_ok = start == 0 || lower.as_bytes()[start - 1].is_ascii_whitespace();
        let after = raw[start + name.len()..].trim_start();
        if before_ok && after.starts_with('=') {
            let v = after[1..].trim_start();
            return Some(match v.chars().next() {
                Some(q @ ('"' | '\'')) => {
                    let inner = &v[1..];
                    inner[..inner.find(q).unwrap_or(inner.len())].to_string()
                }
                _ => v
                    .split(|c: char| c.is_whitespace() || c == '>')
                    .next()
                    .unwrap_or("")
                    .to_string(),
            });
        }
        from = start + name.len();
    }
    None
}

/// Import a Netscape bookmark HTML document. Only http(s) links are kept;
/// duplicates (same URL in the same folder) are skipped. All-or-nothing.
pub fn import(store: &Store, html: &str) -> Result<ImportStats, ImportError> {
    if html.len() > MAX_IMPORT_BYTES {
        return Err(ImportError::TooLarge);
    }
    store.begin()?;
    match import_inner(store, html) {
        Ok(stats) => {
            store.commit()?;
            Ok(stats)
        }
        Err(e) => {
            store.rollback();
            Err(e)
        }
    }
}

fn import_inner(store: &Store, html: &str) -> Result<ImportStats, ImportError> {
    let lower = html.to_ascii_lowercase();
    let mut stats = ImportStats::default();
    let mut stack: Vec<Option<i64>> = vec![None];
    let mut pending: Option<i64> = None;
    let mut pos = 0;

    while let Some(rel) = html[pos..].find('<') {
        let lt = pos + rel;
        if html[lt..].starts_with("<!--") {
            pos = html[lt..]
                .find("-->")
                .map(|e| lt + e + 3)
                .unwrap_or(html.len());
            continue;
        }
        let Some(gt_rel) = html[lt..].find('>') else {
            break;
        };
        let gt = lt + gt_rel;
        let inside = &html[lt + 1..gt];
        let closing = inside.starts_with('/');
        let body = inside.trim_start_matches('/');
        let name_end = body
            .find(|c: char| c.is_whitespace() || c == '/')
            .unwrap_or(body.len());
        let tag = body[..name_end].to_ascii_lowercase();
        let attrs = &body[name_end..];
        pos = gt + 1;

        if stats.bookmarks + stats.folders > MAX_IMPORT_ITEMS {
            return Err(ImportError::TooManyItems);
        }

        match (tag.as_str(), closing) {
            ("h3", false) => {
                let close = lower[pos..]
                    .find("</h3")
                    .map(|e| pos + e)
                    .unwrap_or(html.len());
                let name = decode_entities(html[pos..close].trim());
                pos = close;
                let parent = *stack.last().unwrap_or(&None);
                if name.trim().is_empty() {
                    pending = None;
                } else {
                    let before = store.folders()?.len();
                    let id = store.get_or_create_folder(&name, parent)?;
                    if store.folders()?.len() > before {
                        stats.folders += 1;
                    }
                    pending = Some(id);
                }
            }
            ("dl", false) => {
                if stack.len() < MAX_DEPTH {
                    let top = *stack.last().unwrap_or(&None);
                    stack.push(pending.take().or(top));
                }
            }
            ("dl", true) => {
                if stack.len() > 1 {
                    stack.pop();
                }
            }
            ("a", false) => {
                let close = lower[pos..]
                    .find("</a")
                    .map(|e| pos + e)
                    .unwrap_or(html.len());
                let title = decode_entities(html[pos..close].trim());
                pos = close;
                let folder = *stack.last().unwrap_or(&None);
                let href = attr(attrs, "href").map(|h| decode_entities(&h));
                let url = href.as_deref().and_then(|h| normalize_url(h).ok());
                match url {
                    Some(u) => {
                        let dup = store
                            .bookmarks()?
                            .iter()
                            .any(|b| b.url == u && b.folder_id == folder);
                        if dup {
                            stats.skipped += 1;
                        } else {
                            store.add_bookmark(&title, &u, folder)?;
                            stats.bookmarks += 1;
                        }
                    }
                    None => stats.skipped += 1,
                }
            }
            _ => {}
        }
    }
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_import_roundtrip() {
        let a = Store::open_in_memory().unwrap();
        let f = a.add_folder("News & <Views>", None).unwrap();
        let sub = a.add_folder("Sub", Some(f)).unwrap();
        a.add_bookmark("Top \"quoted\"", "https://top.example/?a=1&b=2", None)
            .unwrap();
        a.add_bookmark("In folder", "https://f.example/", Some(f))
            .unwrap();
        a.add_bookmark("Deep", "http://deep.example/", Some(sub))
            .unwrap();
        let html = export(&a).unwrap();
        assert!(html.starts_with("<!DOCTYPE NETSCAPE-Bookmark-file-1>"));
        assert!(html.contains("News &amp; &lt;Views&gt;"));

        let b = Store::open_in_memory().unwrap();
        let stats = import(&b, &html).unwrap();
        assert_eq!(
            stats,
            ImportStats {
                bookmarks: 3,
                folders: 2,
                skipped: 0
            }
        );
        let folders = b.folders().unwrap();
        let news = folders.iter().find(|f| f.name == "News & <Views>").unwrap();
        let subf = folders.iter().find(|f| f.name == "Sub").unwrap();
        assert_eq!(subf.parent_id, Some(news.id));
        let bms = b.bookmarks().unwrap();
        let top = bms.iter().find(|x| x.title == "Top \"quoted\"").unwrap();
        assert_eq!(top.url, "https://top.example/?a=1&b=2");
        assert_eq!(top.folder_id, None);
        let deep = bms.iter().find(|x| x.title == "Deep").unwrap();
        assert_eq!(deep.folder_id, Some(subf.id));
    }

    #[test]
    fn imports_browser_style_file_and_skips_bad_links() {
        let html = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<META HTTP-EQUIV="Content-Type" CONTENT="text/html; charset=UTF-8">
<TITLE>Bookmarks</TITLE><H1>Bookmarks</H1>
<DL><p>
<DT><H3 ADD_DATE="1" PERSONAL_TOOLBAR_FOLDER="true">Bookmarks bar</H3>
<DL><p>
<DT><A HREF="https://rust-lang.org" ADD_DATE="1" ICON="data:image/png;base64,AAA">Rust</A>
<dt><a href='https://example.com/?x=1&amp;y=2'>Single &#38; quoted</a>
<DT><A HREF="javascript:alert(1)">Evil</A>
<DT><A HREF="file:///C:/secret.txt">Local</A>
<DT><A>No href</A>
<DT><A HREF="https://rust-lang.org">Rust again</A>
</DL><p>
<DT><A HREF=https://unquoted.example/>Unquoted</A>
</DL><p>"#;
        let s = Store::open_in_memory().unwrap();
        let stats = import(&s, html).unwrap();
        assert_eq!(stats.bookmarks, 3);
        assert_eq!(stats.folders, 1);
        assert_eq!(stats.skipped, 4);
        let bms = s.bookmarks().unwrap();
        assert!(bms
            .iter()
            .any(|b| b.title == "Single & quoted" && b.url == "https://example.com/?x=1&y=2"));
        let un = bms.iter().find(|b| b.title == "Unquoted").unwrap();
        assert_eq!(un.folder_id, None, "closing </DL> must return to root");
        assert!(!bms
            .iter()
            .any(|b| b.url.starts_with("javascript") || b.url.starts_with("file")));
    }

    #[test]
    fn reimport_does_not_duplicate() {
        let s = Store::open_in_memory().unwrap();
        s.add_bookmark("A", "https://a.com", None).unwrap();
        let html = export(&s).unwrap();
        let stats = import(&s, &html).unwrap();
        assert_eq!(stats.bookmarks, 0);
        assert_eq!(stats.skipped, 1);
        assert_eq!(s.bookmarks().unwrap().len(), 1);
    }

    #[test]
    fn garbage_and_limits() {
        let s = Store::open_in_memory().unwrap();
        assert_eq!(
            import(&s, "not html at all <<< & > <a").unwrap(),
            ImportStats::default()
        );
        assert!(matches!(
            import(&s, &"x".repeat(MAX_IMPORT_BYTES + 1)),
            Err(ImportError::TooLarge)
        ));
    }

    #[test]
    fn entity_decoding() {
        assert_eq!(
            decode_entities("a &amp; b &lt;c&gt; &#65;&#x42; &bogus; &"),
            "a & b <c> AB &bogus; &"
        );
    }
}

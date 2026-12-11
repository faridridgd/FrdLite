//! Browsing history (SQLite). Platform independent. Only http(s) pages are
//! recorded; private windows use an in-memory store that is never written to disk.

use std::path::Path;

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::bookmarks::normalize_url;

const MAX_TITLE_CHARS: usize = 300;
const MAX_LIST: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    pub id: i64,
    pub title: String,
    pub url: String,
    /// Unix seconds of the most recent visit.
    pub visited_at: i64,
    pub visit_count: i64,
}

pub struct History {
    conn: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS history (
    id INTEGER PRIMARY KEY,
    url TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL DEFAULT '',
    visited_at INTEGER NOT NULL,
    visit_count INTEGER NOT NULL DEFAULT 1
);
CREATE INDEX IF NOT EXISTS history_time ON history(visited_at DESC);
";

/// Escape `%`, `_` and `\` for use in `LIKE ... ESCAPE '\'`.
fn like_pattern(q: &str) -> String {
    let mut out = String::from("%");
    for c in q.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

impl History {
    pub fn open(path: &Path) -> rusqlite::Result<History> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(History { conn })
    }

    pub fn open_in_memory() -> rusqlite::Result<History> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(History { conn })
    }

    /// Record a visit. Non-http(s) addresses are ignored (returns false).
    pub fn add_visit(&self, url: &str, title: &str, now: i64) -> rusqlite::Result<bool> {
        let Ok(url) = normalize_url(url) else {
            return Ok(false);
        };
        let title: String = title
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_TITLE_CHARS)
            .collect();
        self.conn.execute(
            "INSERT INTO history(url, title, visited_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(url) DO UPDATE SET
                 visited_at = excluded.visited_at,
                 visit_count = visit_count + 1,
                 title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE title END",
            params![url, title, now],
        )?;
        Ok(true)
    }

    /// Newest first. `query` matches title or address (case-insensitive).
    pub fn list(&self, query: &str, limit: usize) -> rusqlite::Result<Vec<Visit>> {
        let limit = limit.clamp(1, MAX_LIST) as i64;
        let pattern = like_pattern(query.trim());
        let mut stmt = self.conn.prepare(
            "SELECT id, title, url, visited_at, visit_count FROM history
             WHERE title LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\'
             ORDER BY visited_at DESC, id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![pattern, limit], |r| {
            Ok(Visit {
                id: r.get(0)?,
                title: r.get(1)?,
                url: r.get(2)?,
                visited_at: r.get(3)?,
                visit_count: r.get(4)?,
            })
        })?;
        rows.collect()
    }

    pub fn url_of(&self, id: i64) -> Option<String> {
        self.conn
            .query_row("SELECT url FROM history WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .ok()
    }

    pub fn remove(&self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM history WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Delete entries last visited at or after `since` (0 = everything).
    pub fn clear_since(&self, since: i64) -> rusqlite::Result<usize> {
        self.conn
            .execute("DELETE FROM history WHERE visited_at >= ?1", params![since])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_dedups() {
        let h = History::open_in_memory().unwrap();
        assert!(h.add_visit("https://a.com/x", "A", 100).unwrap());
        assert!(h.add_visit("https://a.com/x", "", 200).unwrap());
        assert!(h.add_visit("https://b.com/", "B", 150).unwrap());
        let l = h.list("", 10).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].url, "https://a.com/x");
        assert_eq!(
            (l[0].visit_count, l[0].visited_at, l[0].title.as_str()),
            (2, 200, "A")
        );
    }

    #[test]
    fn ignores_non_http() {
        let h = History::open_in_memory().unwrap();
        for u in [
            "javascript:alert(1)",
            "file:///c:/x",
            "data:text/html,x",
            "about:blank",
            "nonsense",
        ] {
            assert!(!h.add_visit(u, "t", 1).unwrap(), "{u}");
        }
        assert!(h.list("", 10).unwrap().is_empty());
    }

    #[test]
    fn search_is_literal_and_case_insensitive() {
        let h = History::open_in_memory().unwrap();
        h.add_visit("https://example.com/100%25", "Sale 100%", 1)
            .unwrap();
        h.add_visit("https://example.org/", "Other", 2).unwrap();
        assert_eq!(h.list("SALE", 10).unwrap().len(), 1);
        assert_eq!(h.list("100%", 10).unwrap().len(), 1);
        assert_eq!(h.list("%", 10).unwrap().len(), 1, "% is not a wildcard");
        assert_eq!(h.list("_", 10).unwrap().len(), 0, "_ is not a wildcard");
        assert_eq!(h.list("example", 10).unwrap().len(), 2);
    }

    #[test]
    fn remove_and_clear() {
        let h = History::open_in_memory().unwrap();
        h.add_visit("https://a.com/", "a", 10).unwrap();
        h.add_visit("https://b.com/", "b", 20).unwrap();
        h.add_visit("https://c.com/", "c", 30).unwrap();
        let id = h.list("b.com", 1).unwrap()[0].id;
        assert_eq!(h.url_of(id).as_deref(), Some("https://b.com/"));
        h.remove(id).unwrap();
        assert_eq!(h.url_of(id), None);
        assert_eq!(h.clear_since(25).unwrap(), 1);
        assert_eq!(h.list("", 10).unwrap().len(), 1);
        assert_eq!(h.clear_since(0).unwrap(), 1);
        assert!(h.list("", 10).unwrap().is_empty());
    }

    #[test]
    fn title_is_cleaned_and_limited() {
        let h = History::open_in_memory().unwrap();
        h.add_visit("https://a.com/", &format!("x\n{}", "y".repeat(1000)), 1)
            .unwrap();
        let t = &h.list("", 1).unwrap()[0].title;
        assert!(t.chars().count() <= MAX_TITLE_CHARS && !t.contains('\n'));
    }
}

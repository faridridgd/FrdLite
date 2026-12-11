//! Remembered site permission decisions (SQLite). Platform independent.
//! Private windows use an in-memory store.

use std::path::Path;

use rusqlite::{params, Connection};
use serde::Serialize;
use url::Url;

/// Permission kinds FrdLite will ever remember or ask about. Anything else
/// requested by a website is denied without asking.
pub const KINDS: [&str; 6] = [
    "microphone",
    "camera",
    "geolocation",
    "notifications",
    "clipboard_read",
    "other_sensors",
];

pub fn is_known_kind(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// Origin (`scheme://host[:port]`) of an http(s) address, else `None`.
pub fn origin_of(uri: &str) -> Option<String> {
    let u = Url::parse(uri).ok()?;
    if u.scheme() != "http" && u.scheme() != "https" {
        return None;
    }
    u.host()?;
    Some(u.origin().ascii_serialization())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub id: i64,
    pub origin: String,
    pub kind: String,
    pub allow: bool,
}

pub struct Permissions {
    conn: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS permissions (
    id INTEGER PRIMARY KEY,
    origin TEXT NOT NULL,
    kind TEXT NOT NULL,
    allow INTEGER NOT NULL,
    UNIQUE(origin, kind)
);
";

impl Permissions {
    pub fn open(path: &Path) -> rusqlite::Result<Permissions> {
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        Ok(Permissions { conn })
    }

    pub fn open_in_memory() -> rusqlite::Result<Permissions> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        Ok(Permissions { conn })
    }

    /// Stored decision for this origin and kind, if any.
    pub fn get(&self, origin: &str, kind: &str) -> Option<bool> {
        self.conn
            .query_row(
                "SELECT allow FROM permissions WHERE origin = ?1 AND kind = ?2",
                params![origin, kind],
                |r| r.get::<_, i64>(0),
            )
            .ok()
            .map(|v| v != 0)
    }

    /// Remember a decision. Unknown kinds and non-http(s) origins are refused.
    pub fn set(&self, origin: &str, kind: &str, allow: bool) -> bool {
        if !is_known_kind(kind) || origin_of(origin).as_deref() != Some(origin) {
            return false;
        }
        self.conn
            .execute(
                "INSERT INTO permissions(origin, kind, allow) VALUES (?1, ?2, ?3)
                 ON CONFLICT(origin, kind) DO UPDATE SET allow = excluded.allow",
                params![origin, kind, allow as i64],
            )
            .is_ok()
    }

    pub fn list(&self) -> rusqlite::Result<Vec<Decision>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, origin, kind, allow FROM permissions ORDER BY origin, kind LIMIT 1000",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Decision {
                id: r.get(0)?,
                origin: r.get(1)?,
                kind: r.get(2)?,
                allow: r.get::<_, i64>(3)? != 0,
            })
        })?;
        rows.collect()
    }

    pub fn remove(&self, id: i64) -> rusqlite::Result<()> {
        self.conn
            .execute("DELETE FROM permissions WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn clear(&self) -> rusqlite::Result<()> {
        self.conn.execute("DELETE FROM permissions", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(
            origin_of("https://a.com/x?y#z").as_deref(),
            Some("https://a.com")
        );
        assert_eq!(
            origin_of("http://a.com:8080/").as_deref(),
            Some("http://a.com:8080")
        );
        assert_eq!(
            origin_of("https://a.com:443/").as_deref(),
            Some("https://a.com")
        );
        assert_eq!(origin_of("data:text/html,x"), None);
        assert_eq!(origin_of("file:///c:/x"), None);
        assert_eq!(origin_of("garbage"), None);
    }

    #[test]
    fn remember_and_forget() {
        let p = Permissions::open_in_memory().unwrap();
        assert_eq!(p.get("https://a.com", "camera"), None);
        assert!(p.set("https://a.com", "camera", true));
        assert_eq!(p.get("https://a.com", "camera"), Some(true));
        assert!(p.set("https://a.com", "camera", false));
        assert_eq!(p.get("https://a.com", "camera"), Some(false));
        assert_eq!(p.get("https://a.com", "microphone"), None);
        assert_eq!(p.get("https://b.com", "camera"), None);
        let l = p.list().unwrap();
        assert_eq!(l.len(), 1);
        p.remove(l[0].id).unwrap();
        assert_eq!(p.get("https://a.com", "camera"), None);
    }

    #[test]
    fn refuses_bad_input() {
        let p = Permissions::open_in_memory().unwrap();
        assert!(!p.set("https://a.com", "root_access", true));
        assert!(!p.set("data:text/html,x", "camera", true));
        assert!(
            !p.set("https://a.com/path", "camera", true),
            "must be a bare origin"
        );
        assert!(p.list().unwrap().is_empty());
    }

    #[test]
    fn clear_all() {
        let p = Permissions::open_in_memory().unwrap();
        p.set("https://a.com", "camera", true);
        p.set("https://b.com", "geolocation", false);
        p.clear().unwrap();
        assert!(p.list().unwrap().is_empty());
    }
}

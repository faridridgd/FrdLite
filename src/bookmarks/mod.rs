//! Bookmark storage (SQLite via rusqlite). Platform independent.

pub mod html;

use std::fmt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use url::Url;

const MAX_TITLE_CHARS: usize = 500;
const MAX_NAME_CHARS: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    pub id: i64,
    pub folder_id: Option<i64>,
    pub title: String,
    pub url: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub parent_id: Option<i64>,
    pub name: String,
}

#[derive(Debug)]
pub enum BookmarkError {
    InvalidUrl,
    InvalidName,
    NotFound,
    Db(rusqlite::Error),
}

impl fmt::Display for BookmarkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BookmarkError::InvalidUrl => {
                write!(f, "only http and https addresses can be bookmarked")
            }
            BookmarkError::InvalidName => write!(f, "invalid name"),
            BookmarkError::NotFound => write!(f, "not found"),
            BookmarkError::Db(e) => write!(f, "database error: {e}"),
        }
    }
}

impl std::error::Error for BookmarkError {}

impl From<rusqlite::Error> for BookmarkError {
    fn from(e: rusqlite::Error) -> Self {
        BookmarkError::Db(e)
    }
}

type Result<T> = std::result::Result<T, BookmarkError>;

/// Validate and normalise a bookmark URL (http/https with a host only).
pub fn normalize_url(raw: &str) -> Result<String> {
    let u = Url::parse(raw.trim()).map_err(|_| BookmarkError::InvalidUrl)?;
    if (u.scheme() == "http" || u.scheme() == "https") && u.host().is_some() {
        Ok(u.to_string())
    } else {
        Err(BookmarkError::InvalidUrl)
    }
}

fn clean(s: &str, max: usize) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TABLE IF NOT EXISTS folders (
                 id INTEGER PRIMARY KEY,
                 parent_id INTEGER REFERENCES folders(id) ON DELETE CASCADE,
                 name TEXT NOT NULL
             );
             CREATE TABLE IF NOT EXISTS bookmarks (
                 id INTEGER PRIMARY KEY,
                 folder_id INTEGER REFERENCES folders(id) ON DELETE CASCADE,
                 title TEXT NOT NULL,
                 url TEXT NOT NULL,
                 created INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_bookmarks_url ON bookmarks(url);
             PRAGMA user_version = 1;",
        )?;
        Ok(Self { conn })
    }

    fn folder_exists(&self, id: i64) -> Result<bool> {
        Ok(self
            .conn
            .query_row("SELECT 1 FROM folders WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    fn check_folder(&self, folder: Option<i64>) -> Result<()> {
        match folder {
            Some(f) if !self.folder_exists(f)? => Err(BookmarkError::NotFound),
            _ => Ok(()),
        }
    }

    pub fn add_bookmark(&self, title: &str, url: &str, folder: Option<i64>) -> Result<i64> {
        let url = normalize_url(url)?;
        self.check_folder(folder)?;
        let mut title = clean(title, MAX_TITLE_CHARS);
        if title.is_empty() {
            title = url.clone();
        }
        self.conn.execute(
            "INSERT INTO bookmarks (folder_id, title, url, created) VALUES (?1, ?2, ?3, ?4)",
            params![folder, title, url, now()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn get(&self, id: i64) -> Result<Option<Bookmark>> {
        Ok(self
            .conn
            .query_row(
                "SELECT id, folder_id, title, url FROM bookmarks WHERE id = ?1",
                [id],
                row_to_bookmark,
            )
            .optional()?)
    }

    pub fn find_by_url(&self, url: &str) -> Result<Option<Bookmark>> {
        let Ok(url) = normalize_url(url) else {
            return Ok(None);
        };
        Ok(self
            .conn
            .query_row(
                "SELECT id, folder_id, title, url FROM bookmarks WHERE url = ?1 ORDER BY id LIMIT 1",
                [url],
                row_to_bookmark,
            )
            .optional()?)
    }

    /// Bookmark the page if it is not bookmarked, otherwise remove every
    /// bookmark with that URL. Returns true if it is bookmarked afterwards.
    pub fn toggle(&self, title: &str, url: &str) -> Result<bool> {
        let normalized = normalize_url(url)?;
        let removed = self
            .conn
            .execute("DELETE FROM bookmarks WHERE url = ?1", [&normalized])?;
        if removed > 0 {
            return Ok(false);
        }
        self.add_bookmark(title, &normalized, None)?;
        Ok(true)
    }

    pub fn update(&self, id: i64, title: &str, folder: Option<i64>) -> Result<()> {
        self.check_folder(folder)?;
        let existing = self.get(id)?.ok_or(BookmarkError::NotFound)?;
        let mut title = clean(title, MAX_TITLE_CHARS);
        if title.is_empty() {
            title = existing.url;
        }
        self.conn.execute(
            "UPDATE bookmarks SET title = ?1, folder_id = ?2 WHERE id = ?3",
            params![title, folder, id],
        )?;
        Ok(())
    }

    pub fn remove(&self, id: i64) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", [id])?
            == 0
        {
            return Err(BookmarkError::NotFound);
        }
        Ok(())
    }

    pub fn add_folder(&self, name: &str, parent: Option<i64>) -> Result<i64> {
        let name = clean(name, MAX_NAME_CHARS);
        if name.is_empty() {
            return Err(BookmarkError::InvalidName);
        }
        self.check_folder(parent)?;
        self.conn.execute(
            "INSERT INTO folders (parent_id, name) VALUES (?1, ?2)",
            params![parent, name],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Existing folder with this name under `parent`, or a new one.
    pub fn get_or_create_folder(&self, name: &str, parent: Option<i64>) -> Result<i64> {
        let name_clean = clean(name, MAX_NAME_CHARS);
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM folders WHERE name = ?1 AND parent_id IS ?2 ORDER BY id LIMIT 1",
                params![name_clean, parent],
                |r| r.get(0),
            )
            .optional()?;
        match existing {
            Some(id) => Ok(id),
            None => self.add_folder(&name_clean, parent),
        }
    }

    pub fn rename_folder(&self, id: i64, name: &str) -> Result<()> {
        let name = clean(name, MAX_NAME_CHARS);
        if name.is_empty() {
            return Err(BookmarkError::InvalidName);
        }
        if self.conn.execute(
            "UPDATE folders SET name = ?1 WHERE id = ?2",
            params![name, id],
        )? == 0
        {
            return Err(BookmarkError::NotFound);
        }
        Ok(())
    }

    /// Delete a folder with its sub-folders and bookmarks.
    pub fn remove_folder(&self, id: i64) -> Result<()> {
        if self
            .conn
            .execute("DELETE FROM folders WHERE id = ?1", [id])?
            == 0
        {
            return Err(BookmarkError::NotFound);
        }
        Ok(())
    }

    pub fn folders(&self) -> Result<Vec<Folder>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, parent_id, name FROM folders ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok(Folder {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                name: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, folder_id, title, url FROM bookmarks ORDER BY id")?;
        let rows = stmt.query_map([], row_to_bookmark)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Bookmarks not in any folder (shown on the bookmarks bar).
    pub fn root_bookmarks(&self) -> Result<Vec<Bookmark>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, folder_id, title, url FROM bookmarks WHERE folder_id IS NULL ORDER BY id",
        )?;
        let rows = stmt.query_map([], row_to_bookmark)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    /// Case-insensitive substring search over title and URL.
    pub fn search(&self, query: &str) -> Result<Vec<Bookmark>> {
        let q = query
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let pattern = format!("%{q}%");
        let mut stmt = self.conn.prepare(
            "SELECT id, folder_id, title, url FROM bookmarks
             WHERE title LIKE ?1 ESCAPE '\\' OR url LIKE ?1 ESCAPE '\\' ORDER BY id",
        )?;
        let rows = stmt.query_map([pattern], row_to_bookmark)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub(crate) fn begin(&self) -> Result<()> {
        Ok(self.conn.execute_batch("BEGIN")?)
    }
    pub(crate) fn commit(&self) -> Result<()> {
        Ok(self.conn.execute_batch("COMMIT")?)
    }
    pub(crate) fn rollback(&self) {
        let _ = self.conn.execute_batch("ROLLBACK");
    }
}

fn row_to_bookmark(r: &rusqlite::Row<'_>) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: r.get(0)?,
        folder_id: r.get(1)?,
        title: r.get(2)?,
        url: r.get(3)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    #[test]
    fn add_get_update_remove() {
        let s = store();
        let id = s
            .add_bookmark("  Example ", "https://example.com", None)
            .unwrap();
        let b = s.get(id).unwrap().unwrap();
        assert_eq!(
            (b.title.as_str(), b.url.as_str()),
            ("Example", "https://example.com/")
        );
        let f = s.add_folder("News", None).unwrap();
        s.update(id, "Ex", Some(f)).unwrap();
        assert_eq!(s.get(id).unwrap().unwrap().folder_id, Some(f));
        s.remove(id).unwrap();
        assert!(s.get(id).unwrap().is_none());
        assert!(matches!(s.remove(id), Err(BookmarkError::NotFound)));
    }

    #[test]
    fn rejects_non_http_urls_and_bad_folders() {
        let s = store();
        for u in [
            "javascript:alert(1)",
            "file:///C:/x",
            "data:text/html,x",
            "not a url",
            "ftp://a.com",
        ] {
            assert!(
                matches!(s.add_bookmark("x", u, None), Err(BookmarkError::InvalidUrl)),
                "{u}"
            );
        }
        assert!(matches!(
            s.add_bookmark("x", "https://a.com", Some(99)),
            Err(BookmarkError::NotFound)
        ));
        assert!(matches!(
            s.add_folder("  ", None),
            Err(BookmarkError::InvalidName)
        ));
    }

    #[test]
    fn empty_title_falls_back_to_url() {
        let s = store();
        let id = s.add_bookmark("", "https://a.com/x", None).unwrap();
        assert_eq!(s.get(id).unwrap().unwrap().title, "https://a.com/x");
    }

    #[test]
    fn toggle_adds_then_removes() {
        let s = store();
        assert!(s.toggle("A", "https://a.com").unwrap());
        assert!(s.find_by_url("https://a.com/").unwrap().is_some());
        assert!(!s.toggle("A", "https://a.com/").unwrap());
        assert!(s.find_by_url("https://a.com").unwrap().is_none());
        assert!(s.find_by_url("about:blank").unwrap().is_none());
    }

    #[test]
    fn deleting_folder_cascades() {
        let s = store();
        let f = s.add_folder("A", None).unwrap();
        let sub = s.add_folder("B", Some(f)).unwrap();
        let b1 = s.add_bookmark("1", "https://1.com", Some(f)).unwrap();
        let b2 = s.add_bookmark("2", "https://2.com", Some(sub)).unwrap();
        let keep = s.add_bookmark("3", "https://3.com", None).unwrap();
        s.remove_folder(f).unwrap();
        assert!(s.get(b1).unwrap().is_none() && s.get(b2).unwrap().is_none());
        assert!(s.get(keep).unwrap().is_some());
        assert!(s.folders().unwrap().is_empty());
    }

    #[test]
    fn search_is_literal_and_case_insensitive() {
        let s = store();
        s.add_bookmark("Rust Book", "https://doc.rust-lang.org/book/", None)
            .unwrap();
        s.add_bookmark("100% fun", "https://fun.example/", None)
            .unwrap();
        assert_eq!(s.search("rust").unwrap().len(), 1);
        assert_eq!(s.search("100%").unwrap().len(), 1);
        assert_eq!(s.search("%").unwrap().len(), 1);
        assert_eq!(s.search("_").unwrap().len(), 0);
    }

    #[test]
    fn root_bookmarks_exclude_folders() {
        let s = store();
        let f = s.add_folder("F", None).unwrap();
        s.add_bookmark("in", "https://in.com", Some(f)).unwrap();
        s.add_bookmark("out", "https://out.com", None).unwrap();
        let root = s.root_bookmarks().unwrap();
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].title, "out");
    }

    #[test]
    fn persists_on_disk() {
        let dir = std::env::temp_dir().join(format!("frdlite-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bookmarks.sqlite");
        {
            let s = Store::open(&path).unwrap();
            s.add_bookmark("A", "https://a.com", None).unwrap();
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.bookmarks().unwrap().len(), 1);
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

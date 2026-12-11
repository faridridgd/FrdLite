//! Download manager model: file-name safety and progress tracking.
//! Platform independent; the WebView2 wiring is in `app.rs`.

use std::path::{Path, PathBuf};

use serde::Serialize;

const MAX_NAME_CHARS: usize = 150;
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
const DANGEROUS_EXTENSIONS: [&str; 34] = [
    "exe",
    "msi",
    "msp",
    "bat",
    "cmd",
    "com",
    "scr",
    "pif",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "jar",
    "lnk",
    "reg",
    "dll",
    "cpl",
    "msc",
    "appx",
    "msix",
    "appinstaller",
    "application",
    "gadget",
    "inf",
    "scf",
    "url",
    "iso",
    "vhd",
    "docm",
];

/// Reduce a suggested file name to a safe single path component: no
/// directories, no characters Windows forbids, no reserved device names.
pub fn sanitize_file_name(raw: &str) -> String {
    let base = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let mut name: String = cleaned
        .trim_matches(|c: char| c == ' ' || c == '.')
        .chars()
        .take(MAX_NAME_CHARS)
        .collect();
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if name.is_empty() {
        name = "download".to_string();
    } else if RESERVED.contains(&stem.as_str()) {
        name.insert(0, '_');
    }
    name
}

/// `dir/name`, or `dir/name (1).ext`, `(2)`, ... — the first that `exists` rejects.
pub fn unique_path(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 1..10_000 {
        let candidate = dir.join(format!("{stem} ({n}){ext}"));
        if !exists(&candidate) {
            return candidate;
        }
    }
    dir.join(format!("{stem} (copy){ext}"))
}

/// Whether opening a file with this name could run code and should be
/// confirmed by the user first.
pub fn is_dangerous(file_name: &str) -> bool {
    match file_name.rsplit_once('.') {
        Some((_, ext)) => DANGEROUS_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()),
        None => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DlState {
    InProgress,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: u32,
    pub file_name: String,
    pub uri: String,
    pub path: String,
    pub state: DlState,
    pub received: i64,
    /// -1 when unknown.
    pub total: i64,
    /// Bytes per second (smoothed); 0 when not downloading.
    pub speed: f64,
    pub can_resume: bool,
    #[serde(skip)]
    last_ms: u64,
    #[serde(skip)]
    last_bytes: i64,
}

#[derive(Debug, Default)]
pub struct List {
    items: Vec<Item>,
    next_id: u32,
}

impl List {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            next_id: 1,
        }
    }

    pub fn add(&mut self, file_name: &str, uri: &str, path: &str, now_ms: u64) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(Item {
            id,
            file_name: file_name.to_string(),
            uri: uri.to_string(),
            path: path.to_string(),
            state: DlState::InProgress,
            received: 0,
            total: -1,
            speed: 0.0,
            can_resume: false,
            last_ms: now_ms,
            last_bytes: 0,
        });
        id
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn get(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn get_mut(&mut self, id: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|i| i.id == id)
    }

    /// Record progress and update the smoothed speed (at most once per 200 ms).
    pub fn progress(&mut self, id: u32, received: i64, total: i64, now_ms: u64) {
        let Some(it) = self.get_mut(id) else { return };
        it.received = received;
        it.total = total;
        let dt = now_ms.saturating_sub(it.last_ms);
        if dt >= 200 {
            let inst = (received - it.last_bytes).max(0) as f64 / (dt as f64 / 1000.0);
            it.speed = if it.speed == 0.0 {
                inst
            } else {
                it.speed * 0.5 + inst * 0.5
            };
            it.last_ms = now_ms;
            it.last_bytes = received;
        }
    }

    pub fn set_state(&mut self, id: u32, state: DlState) {
        if let Some(it) = self.get_mut(id) {
            it.state = state;
            if state != DlState::InProgress {
                it.speed = 0.0;
            }
        }
    }

    /// Remove finished entries (completed, failed, cancelled). Returns their ids.
    pub fn clear_finished(&mut self) -> Vec<u32> {
        let mut removed = Vec::new();
        self.items.retain(|i| {
            let done = matches!(
                i.state,
                DlState::Completed | DlState::Failed | DlState::Cancelled
            );
            if done {
                removed.push(i.id);
            }
            !done
        });
        removed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize_file_name("report.pdf"), "report.pdf");
        assert_eq!(sanitize_file_name("..\\..\\Windows\\evil.dll"), "evil.dll");
        assert_eq!(sanitize_file_name("C:/Users/x/a.txt"), "a.txt");
        assert_eq!(
            sanitize_file_name("a<b>:c\"d|e?f*.txt"),
            "a_b__c_d_e_f_.txt"
        );
        assert_eq!(sanitize_file_name("CON"), "_CON");
        assert_eq!(sanitize_file_name("nul.txt"), "_nul.txt");
        assert_eq!(sanitize_file_name("  ..  "), "download");
        assert_eq!(sanitize_file_name(""), "download");
        assert_eq!(sanitize_file_name("trailing. "), "trailing");
        assert_eq!(
            sanitize_file_name(&"a".repeat(400)).chars().count(),
            MAX_NAME_CHARS
        );
        assert_eq!(sanitize_file_name("tab\tname\n.txt"), "tab_name_.txt");
    }

    #[test]
    fn unique_names() {
        let taken = ["d/a.txt".to_string(), "d/a (1).txt".to_string()];
        let exists = |p: &Path| taken.iter().any(|t| Path::new(t) == p);
        assert_eq!(
            unique_path(Path::new("d"), "b.txt", exists),
            Path::new("d").join("b.txt")
        );
        assert_eq!(
            unique_path(Path::new("d"), "a.txt", exists),
            Path::new("d").join("a (2).txt")
        );
        let all = |_: &Path| true;
        assert!(unique_path(Path::new("d"), "a.txt", all)
            .to_string_lossy()
            .contains("(copy)"));
    }

    #[test]
    fn dangerous_types() {
        for n in [
            "setup.exe",
            "SETUP.EXE",
            "a.msi",
            "x.ps1",
            "run.BAT",
            "s.js",
            "p.lnk",
        ] {
            assert!(is_dangerous(n), "{n}");
        }
        for n in ["a.pdf", "photo.png", "noext", "archive.zip", ".gitignore"] {
            assert!(!is_dangerous(n), "{n}");
        }
    }

    #[test]
    fn progress_and_speed() {
        let mut l = List::new();
        let id = l.add("a.bin", "https://x/a.bin", "C:/d/a.bin", 0);
        l.progress(id, 1000, 10_000, 100); // too soon for a speed sample
        assert_eq!(l.get(id).unwrap().speed, 0.0);
        l.progress(id, 2000, 10_000, 1000);
        assert_eq!(l.get(id).unwrap().speed, 2000.0);
        l.progress(id, 4000, 10_000, 2000);
        assert_eq!(l.get(id).unwrap().speed, 2000.0); // 0.5*2000 + 0.5*2000
        l.set_state(id, DlState::Completed);
        assert_eq!(l.get(id).unwrap().speed, 0.0);
    }

    #[test]
    fn clear_finished_keeps_active() {
        let mut l = List::new();
        let a = l.add("a", "u", "p", 0);
        let b = l.add("b", "u", "p", 0);
        let c = l.add("c", "u", "p", 0);
        l.set_state(a, DlState::Completed);
        l.set_state(b, DlState::Paused);
        l.set_state(c, DlState::Cancelled);
        assert_eq!(l.clear_finished(), vec![a, c]);
        assert_eq!(l.items().len(), 1);
        assert_eq!(l.items()[0].id, b);
    }

    #[test]
    fn serializes_without_internal_fields() {
        let mut l = List::new();
        l.add("a", "u", "p", 5);
        let v = serde_json::to_value(&l.items()[0]).unwrap();
        assert_eq!(v["fileName"], "a");
        assert_eq!(v["state"], "in_progress");
        assert!(v.get("lastMs").is_none() && v.get("last_ms").is_none());
    }
}

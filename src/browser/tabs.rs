//! Pure tab model (no Windows types), so it can be unit-tested anywhere.

use serde::Serialize;

pub type TabId = u32;

const MAX_CLOSED: usize = 20;

/// What a tab currently shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PageKind {
    /// FrdLite's local new tab page.
    NewTab,
    /// FrdLite's bookmark manager page.
    Bookmarks,
    /// FrdLite's settings page.
    Settings,
    /// FrdLite's download manager page.
    Downloads,
    /// FrdLite's extensions page.
    Extensions,
    /// FrdLite's history page.
    History,
    /// FrdLite's privacy page (clear data, site permissions).
    Privacy,
    /// External web content.
    Web,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub title: String,
    pub url: String,
    pub kind: PageKind,
    pub loading: bool,
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// Information kept about a closed tab so it can be restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClosedTab {
    pub url: String,
    pub kind: PageKind,
}

/// Result of closing a tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CloseOutcome {
    /// Tab that should become active, if any remain.
    pub new_active: Option<TabId>,
    /// True if the closed tab was the last one.
    pub was_last: bool,
}

#[derive(Debug, Default)]
pub struct TabManager {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    next_id: TabId,
    closed: Vec<ClosedTab>,
}

impl TabManager {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            ..Default::default()
        }
    }

    /// Add a tab at the end. `url == None` makes a new-tab-page tab.
    /// Does not change the active tab.
    pub fn open(&mut self, url: Option<String>) -> TabId {
        let id = self.next_id;
        self.next_id += 1;
        let (kind, url) = match url {
            Some(u) => (PageKind::Web, u),
            None => (PageKind::NewTab, String::new()),
        };
        self.tabs.push(Tab {
            id,
            title: String::new(),
            url,
            kind,
            loading: false,
            can_go_back: false,
            can_go_forward: false,
        });
        id
    }

    /// Add a tab showing one of FrdLite's internal pages. Does not change
    /// the active tab. `PageKind::Web` is not an internal page.
    pub fn open_page(&mut self, kind: PageKind) -> TabId {
        debug_assert_ne!(kind, PageKind::Web);
        let id = self.open(None);
        if let Some(t) = self.get_mut(id) {
            t.kind = kind;
        }
        id
    }

    /// First tab showing the given internal page.
    pub fn find_page(&self, kind: PageKind) -> Option<TabId> {
        self.tabs.iter().find(|t| t.kind == kind).map(|t| t.id)
    }

    pub fn get(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.id == id)
    }

    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn active(&self) -> Option<TabId> {
        self.active
    }

    pub fn active_tab(&self) -> Option<&Tab> {
        self.active.and_then(|id| self.get(id))
    }

    /// Make `id` active. Returns false if it does not exist.
    pub fn activate(&mut self, id: TabId) -> bool {
        if self.get(id).is_some() {
            self.active = Some(id);
            true
        } else {
            false
        }
    }

    fn index_of(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// Close a tab. The neighbour to the right (or left, if last) becomes
    /// active when the closed tab was active.
    pub fn close(&mut self, id: TabId) -> Option<CloseOutcome> {
        let idx = self.index_of(id)?;
        let tab = self.tabs.remove(idx);
        if tab.kind == PageKind::Web && !tab.url.is_empty() {
            self.closed.push(ClosedTab {
                url: tab.url,
                kind: tab.kind,
            });
            if self.closed.len() > MAX_CLOSED {
                self.closed.remove(0);
            }
        }
        if self.active == Some(id) {
            self.active = if self.tabs.is_empty() {
                None
            } else {
                Some(self.tabs[idx.min(self.tabs.len() - 1)].id)
            };
        }
        Some(CloseOutcome {
            new_active: self.active,
            was_last: self.tabs.is_empty(),
        })
    }

    /// Pop the most recently closed tab's info.
    pub fn take_closed(&mut self) -> Option<ClosedTab> {
        self.closed.pop()
    }

    /// Duplicate a tab (new tab with the same URL), placed right after it.
    pub fn duplicate(&mut self, id: TabId) -> Option<TabId> {
        let idx = self.index_of(id)?;
        let src = self.tabs[idx].clone();
        let new_id = self.next_id;
        self.next_id += 1;
        self.tabs.insert(
            idx + 1,
            Tab {
                id: new_id,
                loading: false,
                can_go_back: false,
                can_go_forward: false,
                ..src
            },
        );
        Some(new_id)
    }

    /// Move a tab to `new_index` (clamped).
    pub fn move_tab(&mut self, id: TabId, new_index: usize) -> bool {
        match self.index_of(id) {
            Some(idx) => {
                let tab = self.tabs.remove(idx);
                let at = new_index.min(self.tabs.len());
                self.tabs.insert(at, tab);
                true
            }
            None => false,
        }
    }

    /// Next tab id, wrapping around.
    pub fn next_id_after_active(&self) -> Option<TabId> {
        self.step(1)
    }

    /// Previous tab id, wrapping around.
    pub fn prev_id_before_active(&self) -> Option<TabId> {
        self.step(-1)
    }

    fn step(&self, delta: isize) -> Option<TabId> {
        let idx = self.index_of(self.active?)? as isize;
        let n = self.tabs.len() as isize;
        Some(self.tabs[(idx + delta).rem_euclid(n) as usize].id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mgr3() -> (TabManager, TabId, TabId, TabId) {
        let mut m = TabManager::new();
        let a = m.open(None);
        let b = m.open(Some("https://b.example/".into()));
        let c = m.open(Some("https://c.example/".into()));
        m.activate(b);
        (m, a, b, c)
    }

    #[test]
    fn ids_are_unique_and_increasing() {
        let (_, a, b, c) = mgr3();
        assert!(a < b && b < c);
    }

    #[test]
    fn close_active_selects_right_neighbour_then_left() {
        let (mut m, a, b, c) = mgr3();
        assert_eq!(m.close(b).unwrap().new_active, Some(c));
        assert_eq!(m.close(c).unwrap().new_active, Some(a));
        let out = m.close(a).unwrap();
        assert!(out.was_last && out.new_active.is_none());
        assert!(m.close(a).is_none());
    }

    #[test]
    fn close_inactive_keeps_active() {
        let (mut m, a, b, _) = mgr3();
        m.close(a);
        assert_eq!(m.active(), Some(b));
    }

    #[test]
    fn restore_closed_tabs_lifo_and_skips_new_tab_page() {
        let (mut m, a, b, c) = mgr3();
        m.close(a); // new tab page: not restorable
        m.close(b);
        m.close(c);
        assert_eq!(m.take_closed().unwrap().url, "https://c.example/");
        assert_eq!(m.take_closed().unwrap().url, "https://b.example/");
        assert!(m.take_closed().is_none());
    }

    #[test]
    fn closed_history_is_capped() {
        let mut m = TabManager::new();
        for i in 0..30 {
            let id = m.open(Some(format!("https://{i}.example/")));
            m.close(id);
        }
        let mut n = 0;
        while m.take_closed().is_some() {
            n += 1;
        }
        assert_eq!(n, MAX_CLOSED);
    }

    #[test]
    fn duplicate_inserts_after_source_with_reset_state() {
        let (mut m, _, b, c) = mgr3();
        m.get_mut(b).unwrap().loading = true;
        let d = m.duplicate(b).unwrap();
        let ids: Vec<_> = m.tabs().iter().map(|t| t.id).collect();
        assert_eq!(ids[2], d);
        assert_eq!(ids[3], c);
        assert!(!m.get(d).unwrap().loading);
        assert_eq!(m.get(d).unwrap().url, "https://b.example/");
    }

    #[test]
    fn next_prev_wrap() {
        let (mut m, a, b, c) = mgr3();
        assert_eq!(m.next_id_after_active(), Some(c));
        m.activate(c);
        assert_eq!(m.next_id_after_active(), Some(a));
        m.activate(a);
        assert_eq!(m.prev_id_before_active(), Some(c));
        let _ = b;
    }

    #[test]
    fn reorder() {
        let (mut m, a, b, c) = mgr3();
        assert!(m.move_tab(c, 0));
        let ids: Vec<_> = m.tabs().iter().map(|t| t.id).collect();
        assert_eq!(ids, vec![c, a, b]);
        assert!(m.move_tab(c, 99));
        assert_eq!(m.tabs().last().unwrap().id, c);
        assert!(!m.move_tab(999, 0));
    }

    #[test]
    fn internal_pages_are_found_and_not_restorable() {
        let mut m = TabManager::new();
        let b = m.open_page(PageKind::Bookmarks);
        assert_eq!(m.find_page(PageKind::Bookmarks), Some(b));
        assert_eq!(m.find_page(PageKind::NewTab), None);
        m.close(b);
        assert!(m.take_closed().is_none());
    }

    #[test]
    fn activate_unknown_fails() {
        let (mut m, ..) = mgr3();
        assert!(!m.activate(999));
    }
}

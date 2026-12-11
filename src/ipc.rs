//! Message formats between the Rust host and FrdLite's own UI pages.
//!
//! Every message coming from a web page is untrusted input and is validated
//! here before the host acts on it.

use crate::bookmarks::{Bookmark, Folder};
use crate::browser::tabs::{PageKind, Tab, TabId};
use crate::downloads::Item as DownloadItem;
use crate::settings::Settings;
use serde::{Deserialize, Serialize};

const MAX_MESSAGE_LEN: usize = 8 * 1024;
const MAX_INPUT_LEN: usize = 2048;
pub const MAX_FIND_CHARS: usize = 200;

/// Commands the browser chrome (toolbar/tab strip page) may send.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ChromeCommand {
    Ready,
    Navigate {
        input: String,
    },
    NewTab,
    CloseTab {
        id: TabId,
    },
    SwitchTab {
        id: TabId,
    },
    DuplicateTab {
        id: TabId,
    },
    Back,
    Forward,
    Reload,
    Stop,
    ToggleBookmark,
    OpenBookmark {
        id: i64,
    },
    OpenBookmarks,
    NewWindow,
    PrivateWindow,
    DevTools,
    OpenSettings,
    OpenDownloads,
    OpenExtensions,
    OpenHistory,
    OpenPrivacy,
    /// Find in page (the find bar lives in the chrome).
    Find {
        text: String,
        backwards: bool,
    },
    FindClose,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    ToggleFullscreen,
}

/// How far back "clear data" reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClearRange {
    Hour,
    Day,
    Week,
    All,
}

impl ClearRange {
    /// Seconds back from now; `None` means everything.
    pub fn seconds(self) -> Option<i64> {
        match self {
            ClearRange::Hour => Some(3600),
            ClearRange::Day => Some(86_400),
            ClearRange::Week => Some(7 * 86_400),
            ClearRange::All => None,
        }
    }
}

/// Commands FrdLite's internal pages may send. Each page may only use the
/// commands [`PageCommand::allowed_on`] permits for its kind.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum PageCommand {
    /// New tab page: search or go to an address.
    Navigate {
        input: String,
    },
    /// Bookmark manager commands (`bm_*`).
    BmList,
    BmAddFolder {
        name: String,
        parent: Option<i64>,
    },
    BmRenameFolder {
        id: i64,
        name: String,
    },
    BmDeleteFolder {
        id: i64,
    },
    BmUpdate {
        id: i64,
        title: String,
        folder: Option<i64>,
    },
    BmDelete {
        id: i64,
    },
    BmOpen {
        id: i64,
    },
    BmImport,
    BmExport,
    /// Settings page (`set_*`).
    SettingsGet,
    SettingsSet {
        key: String,
        value: String,
    },
    SettingsChooseDownloadDir,
    SettingsNewWindow,
    SettingsPrivateWindow,
    /// Downloads page (`dl_*`).
    DlList,
    DlPause {
        id: u32,
    },
    DlResume {
        id: u32,
    },
    DlCancel {
        id: u32,
    },
    DlOpen {
        id: u32,
    },
    DlShow {
        id: u32,
    },
    DlClear,
    /// Extensions page (`ext_*`).
    ExtList,
    ExtAdd,
    ExtEnable {
        id: String,
        enabled: bool,
    },
    ExtRemove {
        id: String,
    },
    SettingsOpenHistory,
    SettingsOpenPrivacy,
    /// History page (`hist_*`).
    HistList {
        query: String,
    },
    HistDelete {
        id: i64,
    },
    HistOpen {
        id: i64,
    },
    HistClear,
    /// Privacy page (`perm_*`, `clear_data`).
    PermList,
    PermRemove {
        id: i64,
    },
    PermClearAll,
    ClearData {
        range: ClearRange,
        history: bool,
        cookies: bool,
        cache: bool,
        permissions: bool,
    },
}

impl PageCommand {
    /// Whether a page of `kind` may send this command.
    pub fn allowed_on(&self, kind: PageKind) -> bool {
        match self {
            PageCommand::Navigate { .. } => kind == PageKind::NewTab,
            PageCommand::BmList
            | PageCommand::BmAddFolder { .. }
            | PageCommand::BmRenameFolder { .. }
            | PageCommand::BmDeleteFolder { .. }
            | PageCommand::BmUpdate { .. }
            | PageCommand::BmDelete { .. }
            | PageCommand::BmOpen { .. }
            | PageCommand::BmImport
            | PageCommand::BmExport => kind == PageKind::Bookmarks,
            PageCommand::SettingsGet
            | PageCommand::SettingsSet { .. }
            | PageCommand::SettingsChooseDownloadDir
            | PageCommand::SettingsNewWindow
            | PageCommand::SettingsPrivateWindow
            | PageCommand::SettingsOpenHistory
            | PageCommand::SettingsOpenPrivacy => kind == PageKind::Settings,
            PageCommand::HistList { .. }
            | PageCommand::HistDelete { .. }
            | PageCommand::HistOpen { .. }
            | PageCommand::HistClear => kind == PageKind::History,
            PageCommand::PermList
            | PageCommand::PermRemove { .. }
            | PageCommand::PermClearAll
            | PageCommand::ClearData { .. } => kind == PageKind::Privacy,
            PageCommand::DlList
            | PageCommand::DlPause { .. }
            | PageCommand::DlResume { .. }
            | PageCommand::DlCancel { .. }
            | PageCommand::DlOpen { .. }
            | PageCommand::DlShow { .. }
            | PageCommand::DlClear => kind == PageKind::Downloads,
            PageCommand::ExtList
            | PageCommand::ExtAdd
            | PageCommand::ExtEnable { .. }
            | PageCommand::ExtRemove { .. } => kind == PageKind::Extensions,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum IpcError {
    TooLarge,
    Malformed,
    InputTooLong,
}

fn check_len(json: &str) -> Result<(), IpcError> {
    if json.len() > MAX_MESSAGE_LEN {
        Err(IpcError::TooLarge)
    } else {
        Ok(())
    }
}

/// Extension ids come from WebView2 (Chromium: 32 letters a-p). We only
/// accept a conservative character set and length from pages.
pub fn valid_extension_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

pub fn parse_chrome_message(json: &str) -> Result<ChromeCommand, IpcError> {
    check_len(json)?;
    let cmd: ChromeCommand = serde_json::from_str(json).map_err(|_| IpcError::Malformed)?;
    match &cmd {
        ChromeCommand::Navigate { input } if input.len() > MAX_INPUT_LEN => {
            return Err(IpcError::InputTooLong);
        }
        ChromeCommand::Find { text, .. } if text.chars().count() > MAX_FIND_CHARS => {
            return Err(IpcError::InputTooLong);
        }
        _ => {}
    }
    Ok(cmd)
}

pub fn parse_page_message(json: &str) -> Result<PageCommand, IpcError> {
    check_len(json)?;
    let cmd: PageCommand = serde_json::from_str(json).map_err(|_| IpcError::Malformed)?;
    let too_long = match &cmd {
        PageCommand::Navigate { input } => input.len() > MAX_INPUT_LEN,
        PageCommand::BmAddFolder { name, .. } | PageCommand::BmRenameFolder { name, .. } => {
            name.len() > MAX_INPUT_LEN
        }
        PageCommand::BmUpdate { title, .. } => title.len() > MAX_INPUT_LEN,
        PageCommand::HistList { query } => query.len() > MAX_INPUT_LEN,
        PageCommand::SettingsSet { key, value } => key.len() > 64 || value.len() > MAX_INPUT_LEN,
        PageCommand::ExtEnable { id, .. } | PageCommand::ExtRemove { id } => {
            !valid_extension_id(id)
        }
        _ => false,
    };
    if too_long {
        return Err(IpcError::InputTooLong);
    }
    Ok(cmd)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TabDto<'a> {
    id: TabId,
    title: &'a str,
    url: &'a str,
    kind: PageKind,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
}

/// Messages from host to chrome.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ToChrome<'a> {
    Init {
        version: &'a str,
        strings: &'a std::collections::BTreeMap<String, String>,
    },
    State {
        tabs: Vec<TabDto<'a>>,
        active: Option<TabId>,
        bookmarked: bool,
    },
    Focus,
    /// Private window indicator.
    Private,
    /// Show the find bar.
    FindOpen,
    /// Zoom level of the active tab in percent.
    Zoom {
        percent: u32,
    },
    /// Tab icon as a PNG data URL, or `None` to clear it.
    Favicon {
        id: TabId,
        icon: Option<&'a str>,
    },
    /// Root-level bookmarks for the bookmarks bar.
    Bookmarks {
        items: Vec<BarItem<'a>>,
    },
}

#[derive(Serialize)]
struct BarItem<'a> {
    id: i64,
    title: &'a str,
}

/// Data for the bookmark manager page.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ToManager<'a> {
    Data {
        folders: &'a [Folder],
        bookmarks: &'a [Bookmark],
    },
}

pub fn init_message(version: &str, strings: &std::collections::BTreeMap<String, String>) -> String {
    serde_json::to_string(&ToChrome::Init { version, strings }).unwrap_or_default()
}

pub fn state_message(tabs: &[Tab], active: Option<TabId>, bookmarked: bool) -> String {
    let dtos = tabs
        .iter()
        .map(|t| TabDto {
            id: t.id,
            title: &t.title,
            url: crate::browser::url::display_url(&t.url),
            kind: t.kind,
            loading: t.loading,
            can_go_back: t.can_go_back,
            can_go_forward: t.can_go_forward,
        })
        .collect();
    serde_json::to_string(&ToChrome::State {
        tabs: dtos,
        active,
        bookmarked,
    })
    .unwrap_or_default()
}

pub fn bar_message(items: &[Bookmark]) -> String {
    let items = items
        .iter()
        .map(|b| BarItem {
            id: b.id,
            title: &b.title,
        })
        .collect();
    serde_json::to_string(&ToChrome::Bookmarks { items }).unwrap_or_default()
}

pub fn manager_data_message(folders: &[Folder], bookmarks: &[Bookmark]) -> String {
    serde_json::to_string(&ToManager::Data { folders, bookmarks }).unwrap_or_default()
}

pub fn cleared_message(ok: bool) -> String {
    serde_json::json!({"type": "cleared", "ok": ok}).to_string()
}

pub fn find_open_message() -> String {
    serde_json::to_string(&ToChrome::FindOpen).unwrap_or_default()
}

pub fn zoom_message(percent: u32) -> String {
    serde_json::to_string(&ToChrome::Zoom { percent }).unwrap_or_default()
}

pub fn favicon_message(id: TabId, icon: Option<&str>) -> String {
    serde_json::to_string(&ToChrome::Favicon { id, icon }).unwrap_or_default()
}

pub fn history_message(items: &[crate::history::Visit]) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum M<'a> {
        History { items: &'a [crate::history::Visit] },
    }
    serde_json::to_string(&M::History { items }).unwrap_or_default()
}

pub fn permissions_message(items: &[crate::permissions::Decision]) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum M<'a> {
        Permissions {
            items: &'a [crate::permissions::Decision],
        },
    }
    serde_json::to_string(&M::Permissions { items }).unwrap_or_default()
}

pub fn private_message() -> String {
    serde_json::to_string(&ToChrome::Private).unwrap_or_default()
}

/// Extension as shown on the extensions page.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionInfo {
    pub id: String,
    pub name: String,
    pub enabled: bool,
}

pub fn settings_message(s: &Settings) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum M<'a> {
        Settings { settings: &'a Settings },
    }
    serde_json::to_string(&M::Settings { settings: s }).unwrap_or_default()
}

pub fn downloads_message(items: &[DownloadItem]) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum M<'a> {
        Downloads { items: &'a [DownloadItem] },
    }
    serde_json::to_string(&M::Downloads { items }).unwrap_or_default()
}

pub fn extensions_message(items: &[ExtensionInfo], available: bool, error: Option<&str>) -> String {
    #[derive(Serialize)]
    #[serde(tag = "type", rename_all = "snake_case")]
    enum M<'a> {
        Extensions {
            items: &'a [ExtensionInfo],
            available: bool,
            error: Option<&'a str>,
        },
    }
    serde_json::to_string(&M::Extensions {
        items,
        available,
        error,
    })
    .unwrap_or_default()
}

pub fn focus_address_message() -> String {
    serde_json::to_string(&ToChrome::Focus).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::tabs::TabManager;

    #[test]
    fn parses_valid_commands() {
        assert_eq!(
            parse_chrome_message(r#"{"cmd":"open_bookmark","id":7}"#),
            Ok(ChromeCommand::OpenBookmark { id: 7 })
        );
        assert_eq!(
            parse_chrome_message(r#"{"cmd":"ready"}"#),
            Ok(ChromeCommand::Ready)
        );
        assert_eq!(
            parse_chrome_message(r#"{"cmd":"navigate","input":"a.com"}"#),
            Ok(ChromeCommand::Navigate {
                input: "a.com".into()
            })
        );
        assert_eq!(
            parse_chrome_message(r#"{"cmd":"close_tab","id":3}"#),
            Ok(ChromeCommand::CloseTab { id: 3 })
        );
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(parse_chrome_message("not json"), Err(IpcError::Malformed));
        assert_eq!(
            parse_chrome_message(r#"{"cmd":"rm_rf"}"#),
            Err(IpcError::Malformed)
        );
        assert_eq!(
            parse_chrome_message(r#"{"cmd":"close_tab","id":-1}"#),
            Err(IpcError::Malformed)
        );
        assert_eq!(
            parse_chrome_message(r#""string""#),
            Err(IpcError::Malformed)
        );
        let big = format!(r#"{{"cmd":"navigate","input":"{}"}}"#, "a".repeat(3000));
        assert_eq!(parse_chrome_message(&big), Err(IpcError::InputTooLong));
        let huge = "x".repeat(MAX_MESSAGE_LEN + 1);
        assert_eq!(parse_chrome_message(&huge), Err(IpcError::TooLarge));
    }

    #[test]
    fn page_commands_are_gated_by_page_kind() {
        let nav = parse_page_message(r#"{"cmd":"navigate","input":"x"}"#).unwrap();
        assert!(nav.allowed_on(PageKind::NewTab));
        assert!(!nav.allowed_on(PageKind::Bookmarks));
        assert!(!nav.allowed_on(PageKind::Web));
        let del = parse_page_message(r#"{"cmd":"bm_delete","id":5}"#).unwrap();
        assert_eq!(del, PageCommand::BmDelete { id: 5 });
        assert!(del.allowed_on(PageKind::Bookmarks));
        assert!(!del.allowed_on(PageKind::NewTab));
        assert!(!del.allowed_on(PageKind::Web));
        let upd =
            parse_page_message(r#"{"cmd":"bm_update","id":1,"title":"t","folder":null}"#).unwrap();
        assert_eq!(
            upd,
            PageCommand::BmUpdate {
                id: 1,
                title: "t".into(),
                folder: None
            }
        );
        let add = parse_page_message(r#"{"cmd":"bm_add_folder","name":"n"}"#).unwrap();
        assert_eq!(
            add,
            PageCommand::BmAddFolder {
                name: "n".into(),
                parent: None
            }
        );
    }

    #[test]
    fn manager_and_bar_messages() {
        let b = Bookmark {
            id: 1,
            folder_id: None,
            title: "T".into(),
            url: "https://a/".into(),
        };
        let v: serde_json::Value =
            serde_json::from_str(&bar_message(std::slice::from_ref(&b))).unwrap();
        assert_eq!(v["type"], "bookmarks");
        assert_eq!(v["items"][0]["id"], 1);
        assert!(
            v["items"][0].get("url").is_none(),
            "bar must not carry URLs"
        );
        let f = Folder {
            id: 2,
            parent_id: None,
            name: "F".into(),
        };
        let v: serde_json::Value = serde_json::from_str(&manager_data_message(&[f], &[b])).unwrap();
        assert_eq!(v["type"], "data");
        assert_eq!(v["folders"][0]["parentId"], serde_json::Value::Null);
        assert_eq!(v["bookmarks"][0]["folderId"], serde_json::Value::Null);
    }

    #[test]
    fn new_pages_are_gated_by_kind() {
        let kinds = [
            PageKind::NewTab,
            PageKind::Bookmarks,
            PageKind::Settings,
            PageKind::Downloads,
            PageKind::Extensions,
            PageKind::Web,
        ];
        let cases = [
            (
                r#"{"cmd":"settings_set","key":"theme","value":"dark"}"#,
                PageKind::Settings,
            ),
            (r#"{"cmd":"settings_get"}"#, PageKind::Settings),
            (r#"{"cmd":"settings_new_window"}"#, PageKind::Settings),
            (r#"{"cmd":"dl_pause","id":2}"#, PageKind::Downloads),
            (r#"{"cmd":"dl_open","id":2}"#, PageKind::Downloads),
            (r#"{"cmd":"dl_clear"}"#, PageKind::Downloads),
            (r#"{"cmd":"ext_add"}"#, PageKind::Extensions),
            (
                r#"{"cmd":"ext_enable","id":"abcdefabcdefabcdefabcdefabcdefab","enabled":false}"#,
                PageKind::Extensions,
            ),
        ];
        for (json, allowed) in cases {
            let cmd = parse_page_message(json).unwrap();
            for k in kinds {
                assert_eq!(cmd.allowed_on(k), k == allowed, "{json} on {k:?}");
            }
        }
    }

    #[test]
    fn extension_ids_are_validated() {
        assert!(parse_page_message(r#"{"cmd":"ext_remove","id":"../x"}"#).is_err());
        assert!(parse_page_message(r#"{"cmd":"ext_remove","id":""}"#).is_err());
        assert!(parse_page_message(&format!(
            r#"{{"cmd":"ext_remove","id":"{}"}}"#,
            "a".repeat(65)
        ))
        .is_err());
        assert!(parse_page_message(r#"{"cmd":"ext_remove","id":"abc_DEF-1"}"#).is_ok());
    }

    #[test]
    fn chrome_new_commands_parse() {
        for (j, c) in [
            ("new_window", ChromeCommand::NewWindow),
            ("private_window", ChromeCommand::PrivateWindow),
            ("dev_tools", ChromeCommand::DevTools),
            ("open_settings", ChromeCommand::OpenSettings),
            ("open_downloads", ChromeCommand::OpenDownloads),
            ("open_extensions", ChromeCommand::OpenExtensions),
        ] {
            assert_eq!(parse_chrome_message(&format!(r#"{{"cmd":"{j}"}}"#)), Ok(c));
        }
    }

    #[test]
    fn host_messages_shape() {
        let v: serde_json::Value =
            serde_json::from_str(&settings_message(&Settings::default())).unwrap();
        assert_eq!(v["type"], "settings");
        assert_eq!(v["settings"]["language"], "en-US");
        assert_eq!(v["settings"]["searchEngine"], "startpage");
        let v: serde_json::Value =
            serde_json::from_str(&extensions_message(&[], false, Some("e"))).unwrap();
        assert_eq!(v["type"], "extensions");
        assert_eq!(v["error"], "e");
        let v: serde_json::Value = serde_json::from_str(&downloads_message(&[])).unwrap();
        assert_eq!(v["type"], "downloads");
    }

    #[test]
    fn privacy_history_commands_are_gated() {
        let cases = [
            (r#"{"cmd":"hist_list","query":"x"}"#, PageKind::History),
            (r#"{"cmd":"hist_delete","id":1}"#, PageKind::History),
            (r#"{"cmd":"hist_open","id":1}"#, PageKind::History),
            (r#"{"cmd":"hist_clear"}"#, PageKind::History),
            (r#"{"cmd":"perm_list"}"#, PageKind::Privacy),
            (r#"{"cmd":"perm_remove","id":1}"#, PageKind::Privacy),
            (r#"{"cmd":"perm_clear_all"}"#, PageKind::Privacy),
            (
                r#"{"cmd":"clear_data","range":"day","history":true,"cookies":false,"cache":true,"permissions":false}"#,
                PageKind::Privacy,
            ),
            (r#"{"cmd":"settings_open_history"}"#, PageKind::Settings),
            (r#"{"cmd":"settings_open_privacy"}"#, PageKind::Settings),
        ];
        let kinds = [
            PageKind::NewTab,
            PageKind::Bookmarks,
            PageKind::Settings,
            PageKind::Downloads,
            PageKind::Extensions,
            PageKind::History,
            PageKind::Privacy,
            PageKind::Web,
        ];
        for (json, allowed) in cases {
            let cmd = parse_page_message(json).unwrap();
            for k in kinds {
                assert_eq!(cmd.allowed_on(k), k == allowed, "{json} on {k:?}");
            }
        }
        assert!(parse_page_message(r#"{"cmd":"clear_data","range":"year","history":true,"cookies":true,"cache":true,"permissions":true}"#).is_err());
        assert_eq!(ClearRange::All.seconds(), None);
        assert_eq!(ClearRange::Day.seconds(), Some(86_400));
    }

    #[test]
    fn find_and_zoom_commands() {
        assert_eq!(
            parse_chrome_message(r#"{"cmd":"find","text":"abc","backwards":true}"#),
            Ok(ChromeCommand::Find {
                text: "abc".into(),
                backwards: true
            })
        );
        let long = format!(
            r#"{{"cmd":"find","text":"{}","backwards":false}}"#,
            "a".repeat(201)
        );
        assert_eq!(parse_chrome_message(&long), Err(IpcError::InputTooLong));
        for (j, c) in [
            ("find_close", ChromeCommand::FindClose),
            ("zoom_in", ChromeCommand::ZoomIn),
            ("zoom_out", ChromeCommand::ZoomOut),
            ("zoom_reset", ChromeCommand::ZoomReset),
            ("toggle_fullscreen", ChromeCommand::ToggleFullscreen),
            ("open_history", ChromeCommand::OpenHistory),
            ("open_privacy", ChromeCommand::OpenPrivacy),
        ] {
            assert_eq!(parse_chrome_message(&format!(r#"{{"cmd":"{j}"}}"#)), Ok(c));
        }
        let v: serde_json::Value =
            serde_json::from_str(&favicon_message(3, Some("data:image/png;base64,AA"))).unwrap();
        assert_eq!(
            (v["type"].as_str(), v["id"].as_u64()),
            (Some("favicon"), Some(3))
        );
        let v: serde_json::Value = serde_json::from_str(&favicon_message(3, None)).unwrap();
        assert!(v["icon"].is_null());
    }

    #[test]
    fn page_cannot_send_chrome_commands() {
        assert_eq!(
            parse_page_message(r#"{"cmd":"close_tab","id":1}"#),
            Err(IpcError::Malformed)
        );
        assert!(parse_page_message(r#"{"cmd":"navigate","input":"x"}"#).is_ok());
    }

    #[test]
    fn state_json_shape_and_escaping() {
        let mut m = TabManager::new();
        let id = m.open(Some("https://a.com/".into()));
        m.get_mut(id).unwrap().title = "<img src=x onerror=alert(1)>\"".into();
        m.activate(id);
        let json = state_message(m.tabs(), m.active(), true);
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["type"], "state");
        assert_eq!(v["active"], 1);
        assert_eq!(v["tabs"][0]["title"], "<img src=x onerror=alert(1)>\"");
        assert_eq!(v["tabs"][0]["canGoBack"], false);
    }
}

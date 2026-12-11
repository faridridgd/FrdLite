//! Browser application: WebView2 environment, browser chrome and tabs.
//! Windows only.
//!
//! Architecture
//! * One shared WebView2 environment (one profile) for the whole window.
//! * One "chrome" WebView hosting FrdLite's own tab strip and toolbar
//!   (embedded, trusted HTML). It may send [`ChromeCommand`]s, which are
//!   validated before use.
//! * One content WebView per tab, created lazily when the tab is first
//!   shown. External content has no privileged channel: messages from a
//!   content WebView are only honoured while it displays FrdLite's own
//!   new-tab page, and only for a validated `navigate` request.
//!
//! All code runs on the UI thread, so shared state uses `Rc`/`RefCell`.
//! COM pointers are cloned out of the state before calling into WebView2 so
//! that re-entrant callbacks never see an active `RefCell` borrow.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::rc::{Rc, Weak};
use std::sync::mpsc;

use std::path::{Path, PathBuf};
use std::time::Instant;

use webview2_com::{
    take_pwstr, AcceleratorKeyPressedEventHandler, BrowserExtensionEnableCompletedHandler,
    BrowserExtensionRemoveCompletedHandler, BytesReceivedChangedEventHandler,
    ClearBrowsingDataCompletedHandler, ContainsFullScreenElementChangedEventHandler,
    CoreWebView2EnvironmentOptions, CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, DocumentTitleChangedEventHandler,
    DownloadStartingEventHandler, ExecuteScriptCompletedHandler, FaviconChangedEventHandler,
    GetFaviconCompletedHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler,
    NewWindowRequestedEventHandler, PermissionRequestedEventHandler,
    ProfileAddBrowserExtensionCompletedHandler, ProfileGetBrowserExtensionsCompletedHandler,
    SourceChangedEventHandler, StateChangedEventHandler, WebMessageReceivedEventHandler,
};
use windows::{
    core::{Interface, BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{E_POINTER, HWND, RECT},
        Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        },
        System::Com::IStream,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{
                GetKeyState, VK_CONTROL, VK_F5, VK_LEFT, VK_MENU, VK_RIGHT, VK_SHIFT, VK_TAB,
            },
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                GetClientRect, GetWindowLongPtrW, GetWindowPlacement, MessageBoxW, PostMessageW,
                SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, SetWindowTextW, GWL_STYLE,
                HWND_TOP, IDYES, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO,
                SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
                SW_SHOWNORMAL, WINDOWPLACEMENT, WM_CLOSE, WS_OVERLAPPEDWINDOW,
            },
        },
    },
};

use crate::bookmarks::{html as bm_html, Store};
use crate::browser::tabs::{PageKind, TabId, TabManager};
use crate::browser::url::{self, BlockReason, Resolved};
use crate::browser::zoom;
use crate::cli::{self, Launch};
use crate::dialogs;
use crate::downloads::{self, DlState};
use crate::favicon;
use crate::history::History;
use crate::ipc::{self, ChromeCommand, ClearRange, ExtensionInfo, PageCommand};
use crate::localization::Localizer;
use crate::permissions::{self, Permissions};
use crate::session::Session;
use crate::settings::{Settings, Theme};
use crate::ui;

type DynError = Box<dyn Error>;

/// Per-tab WebView objects and security flags.
struct TabView {
    controller: ICoreWebView2Controller,
    webview: ICoreWebView2,
    /// Set right before we call `NavigateToString` ourselves.
    expect_page: Rc<Cell<Option<PageKind>>>,
}

struct State {
    tabs: TabManager,
    views: HashMap<TabId, TabView>,
    /// Tabs whose WebView is being created.
    creating: HashSet<TabId>,
    /// URL to load once a tab's WebView exists.
    start_url: HashMap<TabId, String>,
    /// Internal page to show once a tab's WebView exists.
    start_page: HashMap<TabId, PageKind>,
    chrome_ready: bool,
}

pub struct App {
    hwnd: HWND,
    env: ICoreWebView2Environment,
    chrome: ICoreWebView2Controller,
    chrome_wv: ICoreWebView2,
    loc: Localizer,
    launch: Launch,
    data: PathBuf,
    settings: RefCell<Settings>,
    store: RefCell<Store>,
    state: RefCell<State>,
    history: RefCell<History>,
    permissions: RefCell<Permissions>,
    asking_permission: Cell<bool>,
    last_session: RefCell<String>,
    fullscreen: Cell<bool>,
    saved_window: RefCell<Option<(isize, WINDOWPLACEMENT)>>,
    downloads: RefCell<downloads::List>,
    dl_ops: RefCell<HashMap<u32, ICoreWebView2DownloadOperation>>,
    dl_last_push: Cell<u64>,
    started: Instant,
    me: Weak<App>,
}

fn s(h: &str) -> HSTRING {
    HSTRING::from(h)
}

fn key_down(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) -> bool {
    // SAFETY: GetKeyState has no preconditions. The high bit signals "down".
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}

impl App {
    /// Create the environment and the chrome WebView. Blocks (while pumping
    /// messages) until both exist.
    pub fn create(
        hwnd: HWND,
        settings: Settings,
        data: PathBuf,
        launch: Launch,
    ) -> Result<Rc<App>, DynError> {
        let loc = Localizer::new(&settings.language);
        let private = launch == Launch::Private;
        let profile = crate::storage::profile_dir(&data);
        std::fs::create_dir_all(&profile)?;
        let profile_h = HSTRING::from(profile.as_os_str());

        // Browser extensions must be enabled on the environment. Every FrdLite
        // process that shares a user-data folder must use identical options.
        let options = CoreWebView2EnvironmentOptions::default();
        // SAFETY: plain setter on an object we own.
        unsafe { options.set_are_browser_extensions_enabled(true) };
        let options: ICoreWebView2EnvironmentOptions = options.into();

        let environment = {
            let (tx, rx) = mpsc::channel();
            CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| unsafe {
                    CreateCoreWebView2EnvironmentWithOptions(
                        PCWSTR::null(),
                        &profile_h,
                        &options,
                        &handler,
                    )
                    .map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(move |error_code, environment| {
                    error_code?;
                    tx.send(environment.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                        .expect("send over mpsc channel");
                    Ok(())
                }),
            )?;
            rx.recv().map_err(|_| webview2_com::Error::SendError)??
        };

        let chrome = create_controller_blocking(&environment, hwnd, private)?;
        let chrome_wv = unsafe { chrome.CoreWebView2()? };
        unsafe {
            let settings = chrome_wv.Settings()?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetIsZoomControlEnabled(false)?;
            chrome.SetIsVisible(true)?;
        }
        apply_color_scheme(&chrome_wv, settings.theme);
        apply_tracking_prevention(&chrome_wv, &settings.tracking_prevention);

        // Private windows keep history and permission choices in memory only.
        let history = if private {
            History::open_in_memory()
        } else {
            History::open(&data.join("history.sqlite")).or_else(|_| History::open_in_memory())
        }
        .map_err(|e| format!("cannot create history store: {e}"))?;
        let permissions = if private {
            Permissions::open_in_memory()
        } else {
            Permissions::open(&data.join("permissions.sqlite"))
                .or_else(|_| Permissions::open_in_memory())
        }
        .map_err(|e| format!("cannot create permission store: {e}"))?;

        let (store, db_error) = match Store::open(&data.join("bookmarks.sqlite")) {
            Ok(s) => (s, false),
            Err(_) => (
                Store::open_in_memory()
                    .map_err(|e| format!("cannot create bookmark store: {e}"))?,
                true,
            ),
        };
        if db_error {
            // SAFETY: plain modal message box owned by our window.
            unsafe {
                let _ = MessageBoxW(
                    Some(hwnd),
                    &s(&loc.get("bookmarks.error_db")),
                    &s(crate::APP_NAME),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
        }

        let app = Rc::new_cyclic(|me| App {
            hwnd,
            env: environment,
            chrome,
            chrome_wv,
            loc,
            launch,
            data,
            settings: RefCell::new(settings),
            store: RefCell::new(store),
            state: RefCell::new(State {
                tabs: TabManager::new(),
                views: HashMap::new(),
                creating: HashSet::new(),
                start_url: HashMap::new(),
                start_page: HashMap::new(),
                chrome_ready: false,
            }),
            history: RefCell::new(history),
            permissions: RefCell::new(permissions),
            asking_permission: Cell::new(false),
            last_session: RefCell::new(String::new()),
            fullscreen: Cell::new(false),
            saved_window: RefCell::new(None),
            downloads: RefCell::new(downloads::List::new()),
            dl_ops: RefCell::new(HashMap::new()),
            dl_last_push: Cell::new(0),
            started: Instant::now(),
            me: me.clone(),
        });
        app.wire_chrome()?;
        Ok(app)
    }

    fn weak(&self) -> Weak<App> {
        self.me.clone()
    }

    // ---------------------------------------------------------------- chrome

    fn wire_chrome(&self) -> Result<(), DynError> {
        let wv = &self.chrome_wv;
        let mut token = 0i64;

        // The chrome page may only ever show our own embedded HTML.
        let nav = NavigationStartingEventHandler::create(Box::new(|_wv, args| {
            if let Some(args) = args {
                let mut p = PWSTR::null();
                unsafe { args.Uri(&mut p)? };
                let uri = take_pwstr(p);
                if !uri.starts_with("data:text/html") {
                    unsafe { args.SetCancel(true)? };
                }
            }
            Ok(())
        }));
        unsafe { wv.add_NavigationStarting(&nav, &mut token)? };

        let nw = NewWindowRequestedEventHandler::create(Box::new(|_wv, args| {
            if let Some(args) = args {
                unsafe { args.SetHandled(true)? };
            }
            Ok(())
        }));
        unsafe { wv.add_NewWindowRequested(&nw, &mut token)? };

        let weak = self.weak();
        let msg = WebMessageReceivedEventHandler::create(Box::new(move |_wv, args| {
            if let (Some(app), Some(args)) = (weak.upgrade(), args) {
                let mut p = PWSTR::null();
                unsafe { args.WebMessageAsJson(&mut p)? };
                let json = take_pwstr(p);
                // Invalid messages are ignored.
                if let Ok(cmd) = ipc::parse_chrome_message(&json) {
                    app.handle_chrome_command(cmd);
                }
            }
            Ok(())
        }));
        unsafe { wv.add_WebMessageReceived(&msg, &mut token)? };

        self.add_accelerators(&self.chrome)?;
        unsafe { wv.NavigateToString(&s(ui::CHROME_HTML))? };
        Ok(())
    }

    fn post_to_chrome(&self, json: &str) {
        let _ = unsafe { self.chrome_wv.PostWebMessageAsJson(&s(json)) };
    }

    fn push_state(&self) {
        let (json, title) = {
            let st = self.state.borrow();
            if !st.chrome_ready {
                return;
            }
            let title = st
                .tabs
                .active_tab()
                .map(|t| t.title.clone())
                .unwrap_or_default();
            let bookmarked = match st.tabs.active_tab() {
                Some(t) if t.kind == PageKind::Web => self
                    .store
                    .try_borrow()
                    .ok()
                    .and_then(|s| s.find_by_url(&t.url).ok().flatten())
                    .is_some(),
                _ => false,
            };
            (
                ipc::state_message(st.tabs.tabs(), st.tabs.active(), bookmarked),
                title,
            )
        };
        self.post_to_chrome(&json);
        self.save_session();
        let mut caption = if title.is_empty() {
            crate::APP_NAME.to_string()
        } else {
            format!("{title} - {}", crate::APP_NAME)
        };
        if self.launch == Launch::Private {
            caption = format!("{caption} ({})", self.loc.get("private.title"));
        }
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &s(&caption));
        }
    }

    fn push_bookmarks_bar(&self) {
        let json = {
            let Ok(store) = self.store.try_borrow() else {
                return;
            };
            ipc::bar_message(&store.root_bookmarks().unwrap_or_default())
        };
        self.post_to_chrome(&json);
    }

    fn handle_chrome_command(&self, cmd: ChromeCommand) {
        match cmd {
            ChromeCommand::Ready => {
                let init = ipc::init_message(crate::VERSION, &self.loc.all());
                self.state.borrow_mut().chrome_ready = true;
                self.post_to_chrome(&init);
                if self.launch == Launch::Private {
                    self.post_to_chrome(&ipc::private_message());
                }
                self.push_bookmarks_bar();
                let empty = self.state.borrow().tabs.is_empty();
                if empty {
                    let restore = self.launch != Launch::Private
                        && self.settings.borrow().startup == "restore";
                    let session = if restore {
                        Session::load(&self.data.join("session.json"))
                    } else {
                        Session::default()
                    };
                    if session.tabs.is_empty() {
                        self.open_tab(None);
                    } else {
                        self.restore_session(&session);
                    }
                } else {
                    self.push_state();
                }
            }
            ChromeCommand::Navigate { input } => {
                // Bind first: a borrow held across navigate_input would panic.
                let active = self.state.borrow().tabs.active();
                if let Some(id) = active {
                    self.navigate_input(id, &input);
                }
            }
            ChromeCommand::NewTab => {
                self.open_tab(None);
            }
            ChromeCommand::CloseTab { id } => self.close_tab(id),
            ChromeCommand::SwitchTab { id } => self.activate_tab(id),
            ChromeCommand::DuplicateTab { id } => self.duplicate_tab(id),
            ChromeCommand::Back => {
                if let Some(v) = self.active_webview() {
                    let _ = unsafe { v.GoBack() };
                }
            }
            ChromeCommand::Forward => {
                if let Some(v) = self.active_webview() {
                    let _ = unsafe { v.GoForward() };
                }
            }
            ChromeCommand::Reload => self.reload_active(),
            ChromeCommand::Stop => {
                if let Some(v) = self.active_webview() {
                    let _ = unsafe { v.Stop() };
                }
            }
            ChromeCommand::ToggleBookmark => self.toggle_bookmark(),
            ChromeCommand::OpenBookmark { id } => {
                let url = self.store.borrow().get(id).ok().flatten().map(|b| b.url);
                let active = self.state.borrow().tabs.active();
                if let (Some(url), Some(tab)) = (url, active) {
                    self.navigate_tab(tab, &url);
                }
            }
            ChromeCommand::OpenBookmarks => self.open_page(PageKind::Bookmarks),
            ChromeCommand::NewWindow => self.spawn_window(false),
            ChromeCommand::PrivateWindow => self.spawn_window(true),
            ChromeCommand::DevTools => self.open_dev_tools(),
            ChromeCommand::OpenSettings => self.open_page(PageKind::Settings),
            ChromeCommand::OpenDownloads => self.open_page(PageKind::Downloads),
            ChromeCommand::OpenExtensions => self.open_page(PageKind::Extensions),
            ChromeCommand::OpenHistory => self.open_page(PageKind::History),
            ChromeCommand::OpenPrivacy => self.open_page(PageKind::Privacy),
            ChromeCommand::Find { text, backwards } => self.find(&text, backwards),
            ChromeCommand::FindClose => self.find_close(),
            ChromeCommand::ZoomIn => self.zoom_active(zoom::zoom_in),
            ChromeCommand::ZoomOut => self.zoom_active(zoom::zoom_out),
            ChromeCommand::ZoomReset => self.zoom_active(|_| 1.0),
            ChromeCommand::ToggleFullscreen => self.toggle_fullscreen(),
        }
    }

    // ---------------------------------------------------------------- layout

    /// Position the chrome and the visible tab inside the client area.
    pub fn layout(&self) {
        let mut rc = RECT::default();
        // SAFETY: valid HWND owned by this process; rc is a valid out pointer.
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let width = (rc.right - rc.left).max(0);
        let height = (rc.bottom - rc.top).max(0);
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32;
        let chrome_h = if self.fullscreen.get() {
            0
        } else {
            ((ui::CHROME_HEIGHT_CSS * dpi + 48) / 96).min(height)
        };

        unsafe {
            let _ = self.chrome.SetBounds(RECT {
                left: 0,
                top: 0,
                right: width,
                bottom: chrome_h,
            });
        }
        let controllers: Vec<ICoreWebView2Controller> = self
            .state
            .borrow()
            .views
            .values()
            .map(|v| v.controller.clone())
            .collect();
        for c in controllers {
            unsafe {
                let _ = c.SetBounds(RECT {
                    left: 0,
                    top: chrome_h,
                    right: width,
                    bottom: height,
                });
            }
        }
    }

    fn apply_visibility(&self) {
        let (active, list): (Option<TabId>, Vec<(TabId, ICoreWebView2Controller)>) = {
            let st = self.state.borrow();
            (
                st.tabs.active(),
                st.views
                    .iter()
                    .map(|(id, v)| (*id, v.controller.clone()))
                    .collect(),
            )
        };
        for (id, c) in list {
            unsafe {
                let _ = c.SetIsVisible(Some(id) == active);
            }
        }
    }

    /// Give keyboard focus to the active page (if it exists).
    pub fn focus_content(&self) {
        let ctrl = {
            let st = self.state.borrow();
            st.tabs
                .active()
                .and_then(|id| st.views.get(&id).map(|v| v.controller.clone()))
        };
        if let Some(c) = ctrl {
            unsafe {
                let _ = c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
        }
    }

    fn focus_address(&self) {
        unsafe {
            let _ = self
                .chrome
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
        self.post_to_chrome(&ipc::focus_address_message());
    }

    fn active_webview(&self) -> Option<ICoreWebView2> {
        let st = self.state.borrow();
        st.tabs
            .active()
            .and_then(|id| st.views.get(&id).map(|v| v.webview.clone()))
    }

    // ------------------------------------------------------------------ tabs

    /// Open a tab and make it active. `None` opens the new tab page.
    pub fn open_tab(&self, url: Option<String>) -> TabId {
        let id = {
            let mut st = self.state.borrow_mut();
            let id = st.tabs.open(url.clone());
            if let Some(u) = url {
                st.start_url.insert(id, u);
            }
            id
        };
        self.activate_tab(id);
        if self.state.borrow().tabs.get(id).map(|t| t.kind) == Some(PageKind::NewTab) {
            self.focus_address();
        }
        id
    }

    /// Show an internal page, reusing an existing tab that already shows it.
    pub fn open_page(&self, kind: PageKind) {
        let existing = self.state.borrow().tabs.find_page(kind);
        if let Some(id) = existing {
            self.activate_tab(id);
            return;
        }
        let id = {
            let mut st = self.state.borrow_mut();
            let id = st.tabs.open_page(kind);
            st.start_page.insert(id, kind);
            id
        };
        self.activate_tab(id);
    }

    pub fn activate_tab(&self, id: TabId) {
        if !self.state.borrow_mut().tabs.activate(id) {
            return;
        }
        self.ensure_view(id);
        self.apply_visibility();
        self.layout();
        self.focus_content();
        self.push_state();
        self.push_zoom();
    }

    fn close_tab(&self, id: TabId) {
        let (outcome, view) = {
            let mut st = self.state.borrow_mut();
            st.start_url.remove(&id);
            st.start_page.remove(&id);
            st.creating.remove(&id);
            let outcome = st.tabs.close(id);
            (outcome, st.views.remove(&id))
        };
        let Some(outcome) = outcome else { return };
        self.post_to_chrome(&ipc::favicon_message(id, None));
        if let Some(v) = view {
            // Closing releases the renderer process for this tab.
            let _ = unsafe { v.controller.Close() };
        }
        if outcome.was_last {
            // Closing the last tab closes the window.
            let _ = unsafe {
                PostMessageW(
                    Some(self.hwnd),
                    WM_CLOSE,
                    Default::default(),
                    Default::default(),
                )
            };
            return;
        }
        if let Some(next) = outcome.new_active {
            self.activate_tab(next);
        } else {
            self.push_state();
        }
    }

    fn close_active_tab(&self) {
        let id = self.state.borrow().tabs.active();
        if let Some(id) = id {
            self.close_tab(id);
        }
    }

    fn restore_closed_tab(&self) {
        let closed = self.state.borrow_mut().tabs.take_closed();
        if let Some(c) = closed {
            self.open_tab(Some(c.url));
        }
    }

    fn duplicate_tab(&self, id: TabId) {
        let new_id = {
            let mut st = self.state.borrow_mut();
            let Some(new_id) = st.tabs.duplicate(id) else {
                return;
            };
            let copy = st.tabs.get(new_id).map(|t| (t.kind, t.url.clone()));
            match copy {
                Some((PageKind::Web, u)) => {
                    st.start_url.insert(new_id, u);
                }
                Some((kind, _)) => {
                    st.start_page.insert(new_id, kind);
                }
                None => {}
            }
            new_id
        };
        self.activate_tab(new_id);
    }

    fn switch_relative(&self, forward: bool) {
        let target = {
            let st = self.state.borrow();
            if forward {
                st.tabs.next_id_after_active()
            } else {
                st.tabs.prev_id_before_active()
            }
        };
        if let Some(id) = target {
            self.activate_tab(id);
        }
    }

    // ------------------------------------------------------------ navigation

    fn navigate_input(&self, id: TabId, input: &str) {
        let engine = self.settings.borrow().engine();
        match url::resolve_input(input, &engine) {
            Resolved::Navigate(u) => self.navigate_tab(id, &u),
            Resolved::Blocked(BlockReason::Empty) => {}
            Resolved::Blocked(BlockReason::UnsupportedScheme) => unsafe {
                let _ = MessageBoxW(
                    Some(self.hwnd),
                    &s(&self.loc.get("error.blocked_message")),
                    &s(&self.loc.get("error.blocked_title")),
                    MB_OK | MB_ICONINFORMATION,
                );
            },
        }
    }

    fn navigate_tab(&self, id: TabId, target: &str) {
        let webview = {
            let mut st = self.state.borrow_mut();
            let Some(tab) = st.tabs.get_mut(id) else {
                return;
            };
            tab.kind = PageKind::Web;
            tab.url = target.to_string();
            st.start_page.remove(&id);
            match st.views.get(&id) {
                Some(v) => Some(v.webview.clone()),
                None => {
                    st.start_url.insert(id, target.to_string());
                    None
                }
            }
        };
        match webview {
            Some(wv) => {
                let _ = unsafe { wv.Navigate(&s(target)) };
            }
            None => self.ensure_view(id),
        }
        self.push_state();
    }

    fn reload_active(&self) {
        let (kind, id) = {
            let st = self.state.borrow();
            match st.tabs.active_tab() {
                Some(t) => (t.kind, t.id),
                None => return,
            }
        };
        if kind != PageKind::Web {
            self.show_internal_page(id, kind);
        } else if let Some(v) = self.active_webview() {
            let _ = unsafe { v.Reload() };
        }
    }

    fn render_page(&self, kind: PageKind) -> String {
        match kind {
            PageKind::Bookmarks => ui::render_bookmarks(&self.loc),
            PageKind::Settings => ui::render_settings(&self.loc),
            PageKind::Downloads => ui::render_downloads(&self.loc),
            PageKind::Extensions => ui::render_extensions(&self.loc),
            PageKind::History => ui::render_history(&self.loc),
            PageKind::Privacy => ui::render_privacy(&self.loc),
            _ => ui::render_new_tab(&self.loc),
        }
    }

    /// Render one of FrdLite's own pages into the tab (trusted content).
    fn show_internal_page(&self, id: TabId, kind: PageKind) {
        let parts = {
            let st = self.state.borrow();
            st.views
                .get(&id)
                .map(|v| (v.webview.clone(), v.expect_page.clone()))
        };
        if let Some((wv, expect)) = parts {
            expect.set(Some(kind));
            let html = self.render_page(kind);
            let _ = unsafe { wv.NavigateToString(&s(&html)) };
        }
    }

    // ------------------------------------------------------------- bookmarks

    fn toggle_bookmark(&self) {
        let (url, title) = {
            let st = self.state.borrow();
            match st.tabs.active_tab() {
                Some(t) if t.kind == PageKind::Web => (t.url.clone(), t.title.clone()),
                _ => return,
            }
        };
        let _ = self.store.borrow().toggle(&title, &url);
        self.bookmarks_changed();
    }

    /// Refresh everything that displays bookmarks.
    fn bookmarks_changed(&self) {
        self.push_bookmarks_bar();
        let manager = self.state.borrow().tabs.find_page(PageKind::Bookmarks);
        if let Some(id) = manager {
            self.send_manager_data(id);
        }
        self.push_state();
    }

    fn send_manager_data(&self, id: TabId) {
        let json = {
            let Ok(store) = self.store.try_borrow() else {
                return;
            };
            ipc::manager_data_message(
                &store.folders().unwrap_or_default(),
                &store.bookmarks().unwrap_or_default(),
            )
        };
        let wv = self
            .state
            .borrow()
            .views
            .get(&id)
            .map(|v| v.webview.clone());
        if let Some(wv) = wv {
            let _ = unsafe { wv.PostWebMessageAsJson(&s(&json)) };
        }
    }

    fn handle_page_command(&self, tab: TabId, cmd: PageCommand) {
        match cmd {
            PageCommand::Navigate { input } => self.navigate_input(tab, &input),
            PageCommand::BmList => self.send_manager_data(tab),
            PageCommand::BmAddFolder { name, parent } => {
                let _ = self.store.borrow().add_folder(&name, parent);
                self.bookmarks_changed();
            }
            PageCommand::BmRenameFolder { id, name } => {
                let _ = self.store.borrow().rename_folder(id, &name);
                self.bookmarks_changed();
            }
            PageCommand::BmDeleteFolder { id } => {
                let _ = self.store.borrow().remove_folder(id);
                self.bookmarks_changed();
            }
            PageCommand::BmUpdate { id, title, folder } => {
                let _ = self.store.borrow().update(id, &title, folder);
                self.bookmarks_changed();
            }
            PageCommand::BmDelete { id } => {
                let _ = self.store.borrow().remove(id);
                self.bookmarks_changed();
            }
            PageCommand::BmOpen { id } => {
                let url = self.store.borrow().get(id).ok().flatten().map(|b| b.url);
                if let Some(url) = url {
                    self.navigate_tab(tab, &url);
                }
            }
            PageCommand::BmImport => self.import_bookmarks(),
            PageCommand::BmExport => self.export_bookmarks(),
            PageCommand::SettingsGet => self.send_settings(tab),
            PageCommand::SettingsSet { key, value } => {
                self.change_setting(&key, &value);
                self.send_settings(tab);
            }
            PageCommand::SettingsChooseDownloadDir => {
                if let Some(dir) =
                    dialogs::pick_folder(self.hwnd, &self.loc.get("settings.download_dir"))
                {
                    self.change_setting("downloadDir", &dir.to_string_lossy());
                }
                self.send_settings(tab);
            }
            PageCommand::SettingsNewWindow => self.spawn_window(false),
            PageCommand::SettingsPrivateWindow => self.spawn_window(true),
            PageCommand::DlList => self.push_downloads(true),
            PageCommand::DlPause { id } => self.download_op(id, |op| unsafe { op.Pause() }),
            PageCommand::DlResume { id } => self.download_op(id, |op| unsafe { op.Resume() }),
            PageCommand::DlCancel { id } => self.download_op(id, |op| unsafe { op.Cancel() }),
            PageCommand::DlOpen { id } => self.open_download(id),
            PageCommand::DlShow { id } => self.show_download(id),
            PageCommand::DlClear => {
                let removed = self.downloads.borrow_mut().clear_finished();
                for id in removed {
                    self.dl_ops.borrow_mut().remove(&id);
                }
                self.push_downloads(true);
            }
            PageCommand::ExtList => self.refresh_extensions(None),
            PageCommand::ExtAdd => self.add_extension(),
            PageCommand::ExtEnable { id, enabled } => {
                self.extension_action(id, ExtAction::Enable(enabled))
            }
            PageCommand::ExtRemove { id } => self.extension_action(id, ExtAction::Remove),
            PageCommand::SettingsOpenHistory => self.open_page(PageKind::History),
            PageCommand::SettingsOpenPrivacy => self.open_page(PageKind::Privacy),
            PageCommand::HistList { query } => self.send_history(tab, &query),
            PageCommand::HistDelete { id } => {
                let _ = self.history.borrow().remove(id);
            }
            PageCommand::HistOpen { id } => {
                let url = self.history.borrow().url_of(id);
                if let Some(url) = url {
                    self.navigate_tab(tab, &url);
                }
            }
            PageCommand::HistClear => {
                let _ = self.history.borrow().clear_since(0);
                self.send_history(tab, "");
            }
            PageCommand::PermList => self.send_permissions(tab),
            PageCommand::PermRemove { id } => {
                let _ = self.permissions.borrow().remove(id);
                self.send_permissions(tab);
            }
            PageCommand::PermClearAll => {
                let _ = self.permissions.borrow().clear();
                self.send_permissions(tab);
            }
            PageCommand::ClearData {
                range,
                history,
                cookies,
                cache,
                permissions,
            } => self.clear_data(tab, range, history, cookies, cache, permissions),
        }
    }

    fn post_to_tab(&self, id: TabId, json: &str) {
        let wv = self
            .state
            .borrow()
            .views
            .get(&id)
            .map(|v| v.webview.clone());
        if let Some(wv) = wv {
            let _ = unsafe { wv.PostWebMessageAsJson(&s(json)) };
        }
    }

    /// Post to the tab showing the internal page `kind`, if open.
    fn post_to_page(&self, kind: PageKind, json: &str) {
        let tab = self.state.borrow().tabs.find_page(kind);
        if let Some(id) = tab {
            self.post_to_tab(id, json);
        }
    }

    // -------------------------------------------------------------- settings

    fn send_settings(&self, tab: TabId) {
        let json = ipc::settings_message(&self.settings.borrow());
        self.post_to_tab(tab, &json);
    }

    /// Validate and apply one setting, then persist all settings.
    fn change_setting(&self, key: &str, value: &str) {
        let result = self.settings.borrow_mut().set(key, value);
        if result.is_err() {
            return;
        }
        let _ = self
            .settings
            .borrow()
            .save(&self.data.join("settings.json"));
        match key {
            "theme" => self.apply_theme(),
            "developerTools" => self.apply_dev_tools(),
            "trackingPrevention" => {
                let level = self.settings.borrow().tracking_prevention.clone();
                apply_tracking_prevention(&self.chrome_wv, &level);
            }
            // Language takes effect at the next start; the search engine and
            // download options are read from the settings when used.
            _ => {}
        }
    }

    fn all_webviews(&self) -> Vec<ICoreWebView2> {
        let mut list = vec![self.chrome_wv.clone()];
        list.extend(
            self.state
                .borrow()
                .views
                .values()
                .map(|v| v.webview.clone()),
        );
        list
    }

    /// The theme is applied through the WebView2 profile, so it covers
    /// FrdLite's pages and websites that honour `prefers-color-scheme`.
    fn apply_theme(&self) {
        let theme = self.settings.borrow().theme;
        for wv in self.all_webviews() {
            apply_color_scheme(&wv, theme);
        }
    }

    fn apply_dev_tools(&self) {
        let on = self.settings.borrow().developer_tools;
        let views: Vec<ICoreWebView2> = self
            .state
            .borrow()
            .views
            .values()
            .map(|v| v.webview.clone())
            .collect();
        for wv in views {
            if let Ok(settings) = unsafe { wv.Settings() } {
                let _ = unsafe { settings.SetAreDevToolsEnabled(on) };
            }
        }
    }

    fn open_dev_tools(&self) {
        if !self.settings.borrow().developer_tools {
            self.info_box(&self.loc.get("error.devtools_disabled"));
            return;
        }
        if let Some(wv) = self.active_webview() {
            let _ = unsafe { wv.OpenDevToolsWindow() };
        }
    }

    /// Start another FrdLite process: a normal window or a private window.
    fn spawn_window(&self, private: bool) {
        let arg = if private {
            cli::ARG_PRIVATE
        } else {
            cli::ARG_NEW_WINDOW
        };
        let started = std::env::current_exe()
            .and_then(|exe| std::process::Command::new(exe).arg(arg).spawn())
            .is_ok();
        if !started {
            self.info_box(&self.loc.get("error.new_window"));
        }
    }

    fn info_box(&self, text: &str) {
        // SAFETY: modal message box owned by our window.
        unsafe {
            let _ = MessageBoxW(
                Some(self.hwnd),
                &s(text),
                &s(crate::APP_NAME),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    fn import_bookmarks(&self) {
        let Some(path) = dialogs::pick_open_file(
            self.hwnd,
            &self.loc.get("bookmarks.dialog_import"),
            &self.loc.get("bookmarks.filter_html"),
        ) else {
            return;
        };
        let result = read_text_limited(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| {
                let store = self.store.borrow();
                bm_html::import(&store, &text).map_err(|e| e.to_string())
            });
        let message = match result {
            Ok(stats) => self
                .loc
                .get("bookmarks.imported")
                .replace("{n}", &stats.bookmarks.to_string())
                .replace("{f}", &stats.folders.to_string())
                .replace("{s}", &stats.skipped.to_string()),
            Err(_) => self.loc.get("bookmarks.error_import"),
        };
        self.bookmarks_changed();
        self.info_box(&message);
    }

    fn export_bookmarks(&self) {
        let Some(path) = dialogs::pick_save_file(
            self.hwnd,
            &self.loc.get("bookmarks.dialog_export"),
            &self.loc.get("bookmarks.filter_html"),
            "FrdLite-bookmarks.html",
        ) else {
            return;
        };
        let result = {
            let store = self.store.borrow();
            bm_html::export(&store).map_err(|e| e.to_string())
        }
        .and_then(|html| std::fs::write(&path, html).map_err(|e| e.to_string()));
        let key = if result.is_ok() {
            "bookmarks.exported"
        } else {
            "bookmarks.error_export"
        };
        self.info_box(&self.loc.get(key));
    }

    // --------------------------------------------------------- tab WebViews

    /// Lazy initialisation: create the tab's WebView the first time it is needed.
    fn ensure_view(&self, id: TabId) {
        {
            let mut st = self.state.borrow_mut();
            if st.views.contains_key(&id) || st.creating.contains(&id) || st.tabs.get(id).is_none()
            {
                return;
            }
            st.creating.insert(id);
        }
        let weak = self.weak();
        let handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
            move |result, controller| {
                result?;
                let controller = controller.ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                match weak.upgrade() {
                    Some(app) => {
                        if let Err(e) = app.on_view_created(id, controller.clone()) {
                            let _ = e; // View is unusable; release it.
                            let _ = unsafe { controller.Close() };
                        }
                    }
                    None => {
                        let _ = unsafe { controller.Close() };
                    }
                }
                Ok(())
            },
        ));
        let private = self.launch == Launch::Private;
        if create_controller(&self.env, self.hwnd, private, &handler).is_err() {
            self.state.borrow_mut().creating.remove(&id);
        }
    }

    fn on_view_created(
        &self,
        id: TabId,
        controller: ICoreWebView2Controller,
    ) -> Result<(), DynError> {
        let still_wanted = {
            let mut st = self.state.borrow_mut();
            st.creating.remove(&id);
            st.tabs.get(id).is_some()
        };
        if !still_wanted {
            unsafe { controller.Close()? };
            return Ok(());
        }
        let webview = unsafe { controller.CoreWebView2()? };
        let page = Rc::new(Cell::new(None));
        let expect_page = Rc::new(Cell::new(None));
        let known_pages = Rc::new(RefCell::new(HashMap::new()));

        self.wire_tab(id, &controller, &webview, &page, &expect_page, &known_pages)?;
        self.wire_downloads(&webview);
        apply_color_scheme(&webview, self.settings.borrow().theme);
        if let Ok(settings) = unsafe { webview.Settings() } {
            let dev = self.settings.borrow().developer_tools;
            let _ = unsafe { settings.SetAreDevToolsEnabled(dev) };
        }

        let start = {
            let mut st = self.state.borrow_mut();
            st.views.insert(
                id,
                TabView {
                    controller: controller.clone(),
                    webview: webview.clone(),
                    expect_page: expect_page.clone(),
                },
            );
            (st.start_url.remove(&id), st.start_page.remove(&id))
        };

        self.layout();
        self.apply_visibility();
        match start {
            (Some(u), _) => unsafe { webview.Navigate(&s(&u))? },
            (None, kind) => {
                let kind = kind.unwrap_or(PageKind::NewTab);
                expect_page.set(Some(kind));
                unsafe { webview.NavigateToString(&s(&self.render_page(kind)))? };
            }
        }
        if self.state.borrow().tabs.active() == Some(id) {
            self.focus_content();
        }
        Ok(())
    }

    fn wire_tab(
        &self,
        id: TabId,
        controller: &ICoreWebView2Controller,
        webview: &ICoreWebView2,
        page: &Rc<Cell<Option<PageKind>>>,
        expect_page: &Rc<Cell<Option<PageKind>>>,
        known_pages: &Rc<RefCell<HashMap<String, PageKind>>>,
    ) -> Result<(), DynError> {
        let mut token = 0i64;

        // Navigation policy: external content may only use http(s).
        {
            let weak = self.weak();
            let page = page.clone();
            let expect = expect_page.clone();
            let known = known_pages.clone();
            let h = NavigationStartingEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else { return Ok(()) };
                let mut p = PWSTR::null();
                unsafe { args.Uri(&mut p)? };
                let uri = take_pwstr(p);
                if uri.starts_with("data:text/html") {
                    // Only pages FrdLite rendered itself may load from data: URIs.
                    let known_kind = known.borrow().get(&uri).copied();
                    if let Some(kind) = expect.take() {
                        known.borrow_mut().insert(uri, kind);
                        page.set(Some(kind));
                    } else if let Some(kind) = known_kind {
                        page.set(Some(kind));
                    } else {
                        unsafe { args.SetCancel(true)? };
                        return Ok(());
                    }
                } else if url::is_allowed_external_navigation(&uri) {
                    page.set(None);
                } else {
                    unsafe { args.SetCancel(true)? };
                    return Ok(());
                }
                if let Some(app) = weak.upgrade() {
                    app.update_tab(id, |t| t.loading = true);
                }
                Ok(())
            }));
            unsafe { webview.add_NavigationStarting(&h, &mut token)? };
        }

        // Address / history state.
        {
            let weak = self.weak();
            let known = known_pages.clone();
            let h = SourceChangedEventHandler::create(Box::new(move |wv, _args| {
                if let (Some(app), Some(wv)) = (weak.upgrade(), wv) {
                    let mut p = PWSTR::null();
                    unsafe { wv.Source(&mut p)? };
                    let source = take_pwstr(p);
                    let (back, fwd) = history_flags(&wv);
                    app.update_tab(id, |t| {
                        if source.starts_with("data:") {
                            t.kind = known
                                .borrow()
                                .get(&source)
                                .copied()
                                .unwrap_or(PageKind::NewTab);
                            t.url = String::new();
                        } else {
                            t.kind = PageKind::Web;
                            t.url = source.clone();
                        }
                        t.can_go_back = back;
                        t.can_go_forward = fwd;
                    });
                }
                Ok(())
            }));
            unsafe { webview.add_SourceChanged(&h, &mut token)? };
        }

        {
            let weak = self.weak();
            let h = DocumentTitleChangedEventHandler::create(Box::new(move |wv, _args| {
                if let (Some(app), Some(wv)) = (weak.upgrade(), wv) {
                    let mut p = PWSTR::null();
                    unsafe { wv.DocumentTitle(&mut p)? };
                    let title = take_pwstr(p);
                    app.update_tab(id, |t| t.title = title.clone());
                }
                Ok(())
            }));
            unsafe { webview.add_DocumentTitleChanged(&h, &mut token)? };
        }

        {
            let weak = self.weak();
            let h = NavigationCompletedEventHandler::create(Box::new(move |wv, args| {
                if let (Some(app), Some(wv)) = (weak.upgrade(), wv) {
                    let (back, fwd) = history_flags(&wv);
                    app.update_tab(id, |t| {
                        t.loading = false;
                        t.can_go_back = back;
                        t.can_go_forward = fwd;
                    });
                    let mut ok = BOOL(0);
                    if let Some(args) = args {
                        let _ = unsafe { args.IsSuccess(&mut ok) };
                    }
                    if ok.as_bool() {
                        app.record_visit(id);
                    }
                }
                Ok(())
            }));
            unsafe { webview.add_NavigationCompleted(&h, &mut token)? };
        }

        // Links that want a new window: open as a new tab only when the user
        // initiated it; everything else (pop-ups) is blocked.
        {
            let weak = self.weak();
            let h = NewWindowRequestedEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else { return Ok(()) };
                unsafe { args.SetHandled(true)? };
                let mut user = BOOL(0);
                unsafe { args.IsUserInitiated(&mut user)? };
                let mut p = PWSTR::null();
                unsafe { args.Uri(&mut p)? };
                let uri = take_pwstr(p);
                if user.as_bool()
                    && url::is_allowed_external_navigation(&uri)
                    && uri != "about:blank"
                {
                    if let Some(app) = weak.upgrade() {
                        app.open_tab(Some(uri));
                    }
                }
                Ok(())
            }));
            unsafe { webview.add_NewWindowRequested(&h, &mut token)? };
        }

        // Messages: honoured only from our own new tab page.
        {
            let weak = self.weak();
            let page = page.clone();
            let h = WebMessageReceivedEventHandler::create(Box::new(move |_wv, args| {
                let Some(args) = args else { return Ok(()) };
                // External sites have no channel: only our own pages count.
                let Some(kind) = page.get() else {
                    return Ok(());
                };
                let mut p = PWSTR::null();
                unsafe { args.WebMessageAsJson(&mut p)? };
                let json = take_pwstr(p);
                if let Ok(cmd) = ipc::parse_page_message(&json) {
                    if cmd.allowed_on(kind) {
                        if let Some(app) = weak.upgrade() {
                            app.handle_page_command(id, cmd);
                        }
                    }
                }
                Ok(())
            }));
            unsafe { webview.add_WebMessageReceived(&h, &mut token)? };
        }

        // Favicons.
        if let Ok(wv15) = webview.cast::<ICoreWebView2_15>() {
            let weak = self.weak();
            let h = FaviconChangedEventHandler::create(Box::new(move |wv, _| {
                if let (Some(app), Some(wv)) = (weak.upgrade(), wv) {
                    app.on_favicon_changed(id, &wv);
                }
                Ok(())
            }));
            let _ = unsafe { wv15.add_FaviconChanged(&h, &mut token) };
        }

        // Site permissions: ask the user, remember the answer.
        {
            let weak = self.weak();
            let h = PermissionRequestedEventHandler::create(Box::new(move |_wv, args| {
                if let (Some(app), Some(args)) = (weak.upgrade(), args) {
                    app.on_permission_requested(&args)?;
                }
                Ok(())
            }));
            unsafe { webview.add_PermissionRequested(&h, &mut token)? };
        }

        // Full screen requested by a page (for example a video).
        {
            let weak = self.weak();
            let h = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |wv, _| {
                if let (Some(app), Some(wv)) = (weak.upgrade(), wv) {
                    let mut on = BOOL(0);
                    let _ = unsafe { wv.ContainsFullScreenElement(&mut on) };
                    app.set_fullscreen(on.as_bool());
                }
                Ok(())
            }));
            unsafe { webview.add_ContainsFullScreenElementChanged(&h, &mut token)? };
        }

        self.add_accelerators(controller)?;
        Ok(())
    }

    fn update_tab(&self, id: TabId, f: impl FnOnce(&mut crate::browser::tabs::Tab)) {
        if let Ok(mut st) = self.state.try_borrow_mut() {
            if let Some(t) = st.tabs.get_mut(id) {
                f(t);
            }
        }
        self.push_state();
    }

    // ------------------------------------------------------------- shortcuts

    fn add_accelerators(&self, controller: &ICoreWebView2Controller) -> Result<(), DynError> {
        let weak = self.weak();
        let h = AcceleratorKeyPressedEventHandler::create(Box::new(move |_c, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN;
            unsafe { args.KeyEventKind(&mut kind)? };
            if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
            {
                return Ok(());
            }
            let mut vk = 0u32;
            unsafe { args.VirtualKey(&mut vk)? };
            if let Some(app) = weak.upgrade() {
                if app.handle_shortcut(vk) {
                    unsafe { args.SetHandled(true)? };
                }
            }
            Ok(())
        }));
        let mut token = 0i64;
        unsafe { controller.add_AcceleratorKeyPressed(&h, &mut token)? };
        Ok(())
    }

    /// Returns true if the key combination was a FrdLite shortcut.
    fn handle_shortcut(&self, vk: u32) -> bool {
        let ctrl = key_down(VK_CONTROL);
        let shift = key_down(VK_SHIFT);
        let alt = key_down(VK_MENU);
        const KEY_0: u32 = 0x30;
        const KEY_NUMPAD0: u32 = 0x60;
        const KEY_NUMPAD_ADD: u32 = 0x6B;
        const KEY_NUMPAD_SUB: u32 = 0x6D;
        const KEY_OEM_PLUS: u32 = 0xBB;
        const KEY_OEM_MINUS: u32 = 0xBD;
        const KEY_F: u32 = 0x46;
        const KEY_H: u32 = 0x48;
        const KEY_DELETE: u32 = 0x2E;
        const KEY_F11: u32 = 0x7A;
        const KEY_D: u32 = 0x44;
        const KEY_I: u32 = 0x49;
        const KEY_J: u32 = 0x4A;
        const KEY_L: u32 = 0x4C;
        const KEY_N: u32 = 0x4E;
        const KEY_O: u32 = 0x4F;
        const KEY_F12: u32 = 0x7B;
        const KEY_R: u32 = 0x52;
        const KEY_T: u32 = 0x54;
        const KEY_W: u32 = 0x57;

        match vk {
            KEY_T if ctrl && !alt && shift => self.restore_closed_tab(),
            KEY_T if ctrl && !alt => {
                self.open_tab(None);
            }
            KEY_F if ctrl && !alt && !shift => self.find_open(),
            KEY_H if ctrl && !alt && !shift => self.open_page(PageKind::History),
            KEY_DELETE if ctrl && !alt && shift => self.open_page(PageKind::Privacy),
            KEY_F11 if !alt => self.toggle_fullscreen(),
            KEY_OEM_PLUS | KEY_NUMPAD_ADD if ctrl && !alt => self.zoom_active(zoom::zoom_in),
            KEY_OEM_MINUS | KEY_NUMPAD_SUB if ctrl && !alt => self.zoom_active(zoom::zoom_out),
            KEY_0 | KEY_NUMPAD0 if ctrl && !alt && !shift => self.zoom_active(|_| 1.0),
            KEY_N if ctrl && !alt && shift => self.spawn_window(true),
            KEY_N if ctrl && !alt => self.spawn_window(false),
            KEY_I if ctrl && !alt && shift => self.open_dev_tools(),
            KEY_F12 if !alt => self.open_dev_tools(),
            KEY_J if ctrl && !alt && !shift => self.open_page(PageKind::Downloads),
            KEY_W if ctrl && !alt && !shift => self.close_active_tab(),
            KEY_D if ctrl && !alt && !shift => self.toggle_bookmark(),
            KEY_O if ctrl && !alt && shift => self.open_page(PageKind::Bookmarks),
            KEY_L if ctrl && !alt && !shift => self.focus_address(),
            KEY_R if ctrl && !alt && !shift => self.reload_active(),
            v if v == VK_F5.0 as u32 && !alt => self.reload_active(),
            v if v == VK_TAB.0 as u32 && ctrl && !alt => self.switch_relative(!shift),
            v if v == VK_LEFT.0 as u32 && alt && !ctrl => {
                if let Some(w) = self.active_webview() {
                    let _ = unsafe { w.GoBack() };
                }
            }
            v if v == VK_RIGHT.0 as u32 && alt && !ctrl => {
                if let Some(w) = self.active_webview() {
                    let _ = unsafe { w.GoForward() };
                }
            }
            _ => return false,
        }
        true
    }

    // --------------------------------------------------- history & privacy

    fn record_visit(&self, id: TabId) {
        if self.launch == Launch::Private {
            return;
        }
        let page = {
            let st = self.state.borrow();
            st.tabs
                .get(id)
                .filter(|t| t.kind == PageKind::Web)
                .map(|t| (t.url.clone(), t.title.clone()))
        };
        if let Some((url, title)) = page {
            let _ = self.history.borrow().add_visit(&url, &title, unix_now());
        }
    }

    fn send_history(&self, tab: TabId, query: &str) {
        let json = {
            let h = self.history.borrow();
            ipc::history_message(&h.list(query, 200).unwrap_or_default())
        };
        self.post_to_tab(tab, &json);
    }

    fn send_permissions(&self, tab: TabId) {
        let json = ipc::permissions_message(&self.permissions.borrow().list().unwrap_or_default());
        self.post_to_tab(tab, &json);
    }

    fn clear_data(
        &self,
        tab: TabId,
        range: ClearRange,
        history: bool,
        cookies: bool,
        cache: bool,
        permissions: bool,
    ) {
        let now = unix_now();
        let since = range.seconds().map(|s| now - s).unwrap_or(0);
        let mut ok = true;
        if history {
            ok &= self.history.borrow().clear_since(since).is_ok();
        }
        if permissions {
            ok &= self.permissions.borrow().clear().is_ok();
            self.send_permissions(tab);
        }
        let mut kinds = 0;
        if cookies {
            kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_ALL_SITE.0;
        }
        if cache {
            kinds |= COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE.0;
        }
        if kinds == 0 {
            self.post_to_tab(tab, &ipc::cleared_message(ok));
            return;
        }
        let kinds = COREWEBVIEW2_BROWSING_DATA_KINDS(kinds);
        let profile = self
            .chrome_wv
            .cast::<ICoreWebView2_13>()
            .and_then(|w| unsafe { w.Profile() })
            .and_then(|p| p.cast::<ICoreWebView2Profile2>());
        let Ok(profile) = profile else {
            self.post_to_tab(tab, &ipc::cleared_message(false));
            return;
        };
        let weak = self.weak();
        let handler = ClearBrowsingDataCompletedHandler::create(Box::new(move |result| {
            if let Some(app) = weak.upgrade() {
                app.post_to_tab(tab, &ipc::cleared_message(ok && result.is_ok()));
            }
            Ok(())
        }));
        // Time ranges are given as seconds since the Unix epoch.
        let started = if range == ClearRange::All {
            unsafe { profile.ClearBrowsingData(kinds, &handler) }
        } else {
            unsafe {
                profile.ClearBrowsingDataInTimeRange(kinds, since as f64, now as f64, &handler)
            }
        };
        if started.is_err() {
            self.post_to_tab(tab, &ipc::cleared_message(false));
        }
    }

    fn on_permission_requested(
        &self,
        args: &ICoreWebView2PermissionRequestedEventArgs,
    ) -> windows::core::Result<()> {
        let mut p = PWSTR::null();
        unsafe { args.Uri(&mut p)? };
        let uri = take_pwstr(p);
        let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
        unsafe { args.PermissionKind(&mut kind)? };

        // Autoplay and automatic downloads keep WebView2's own policy.
        if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY
            || kind == COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS
        {
            unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DEFAULT)? };
            return Ok(());
        }
        let key = permission_key(kind);
        let origin = permissions::origin_of(&uri);
        let (Some(key), Some(origin)) = (key, origin) else {
            // Unknown kinds and non-web origins are denied without asking.
            unsafe { args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)? };
            return Ok(());
        };
        let stored = self.permissions.borrow().get(&origin, key);
        let allow = match stored {
            Some(a) => a,
            None if self.asking_permission.get() => false, // one question at a time
            None => {
                self.asking_permission.set(true);
                let text = self
                    .loc
                    .get("perm.ask_message")
                    .replace("{origin}", &origin)
                    .replace("{permission}", &self.loc.get(&format!("perm.{key}")));
                // SAFETY: modal message box owned by our window.
                let answer = unsafe {
                    MessageBoxW(
                        Some(self.hwnd),
                        &s(&text),
                        &s(&self.loc.get("perm.ask_title")),
                        MB_YESNO | MB_ICONWARNING,
                    )
                };
                self.asking_permission.set(false);
                let allow = answer == IDYES;
                self.permissions.borrow().set(&origin, key, allow);
                allow
            }
        };
        let state = if allow {
            COREWEBVIEW2_PERMISSION_STATE_ALLOW
        } else {
            COREWEBVIEW2_PERMISSION_STATE_DENY
        };
        unsafe { args.SetState(state)? };
        Ok(())
    }

    // ----------------------------------------------- find, zoom, full screen

    fn find_open(&self) {
        unsafe {
            let _ = self
                .chrome
                .MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }
        self.post_to_chrome(&ipc::find_open_message());
    }

    fn run_script(&self, js: &str) {
        if let Some(wv) = self.active_webview() {
            let done = ExecuteScriptCompletedHandler::create(Box::new(|_, _| Ok(())));
            let _ = unsafe { wv.ExecuteScript(&s(js), &done) };
        }
    }

    fn find(&self, text: &str, backwards: bool) {
        if text.is_empty() || text.chars().count() > ipc::MAX_FIND_CHARS {
            return;
        }
        // The text is embedded as a JSON string literal, which is also a
        // valid JavaScript string literal.
        let literal = serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into());
        self.run_script(&format!(
            "window.find({literal},false,{backwards},true,false,true,false)"
        ));
    }

    fn find_close(&self) {
        self.run_script("window.getSelection&&window.getSelection().removeAllRanges()");
        self.focus_content();
    }

    fn active_controller(&self) -> Option<ICoreWebView2Controller> {
        let st = self.state.borrow();
        st.tabs
            .active()
            .and_then(|id| st.views.get(&id).map(|v| v.controller.clone()))
    }

    fn zoom_active(&self, next: impl Fn(f64) -> f64) {
        let Some(ctrl) = self.active_controller() else {
            return;
        };
        let mut cur = 1.0f64;
        let _ = unsafe { ctrl.ZoomFactor(&mut cur) };
        let _ = unsafe { ctrl.SetZoomFactor(next(cur)) };
        self.push_zoom();
    }

    fn push_zoom(&self) {
        let mut cur = 1.0f64;
        if let Some(c) = self.active_controller() {
            let _ = unsafe { c.ZoomFactor(&mut cur) };
        }
        self.post_to_chrome(&ipc::zoom_message(zoom::percent(cur)));
    }

    fn toggle_fullscreen(&self) {
        self.set_fullscreen(!self.fullscreen.get());
    }

    /// Borderless full screen on the current monitor; the chrome is hidden.
    fn set_fullscreen(&self, on: bool) {
        if on == self.fullscreen.get() {
            return;
        }
        // SAFETY: Win32 calls on our own window from the UI thread; all
        // structs are initialised with their size fields.
        unsafe {
            if on {
                let style = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
                let mut placement = WINDOWPLACEMENT {
                    length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                    ..Default::default()
                };
                if GetWindowPlacement(self.hwnd, &mut placement).is_err() {
                    return;
                }
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                    return;
                }
                *self.saved_window.borrow_mut() = Some((style, placement));
                SetWindowLongPtrW(
                    self.hwnd,
                    GWL_STYLE,
                    style & !(WS_OVERLAPPEDWINDOW.0 as isize),
                );
                let r = info.rcMonitor;
                let _ = SetWindowPos(
                    self.hwnd,
                    Some(HWND_TOP),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
                );
            } else {
                let saved = self.saved_window.borrow_mut().take();
                if let Some((style, placement)) = saved {
                    SetWindowLongPtrW(self.hwnd, GWL_STYLE, style);
                    let _ = SetWindowPlacement(self.hwnd, &placement);
                    let _ = SetWindowPos(
                        self.hwnd,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOOWNERZORDER
                            | SWP_FRAMECHANGED,
                    );
                }
            }
        }
        self.fullscreen.set(on);
        unsafe {
            let _ = self.chrome.SetIsVisible(!on);
        }
        self.layout();
    }

    // -------------------------------------------------------- session, icons

    /// Write the list of open web tabs when it changed.
    fn save_session(&self) {
        if self.launch == Launch::Private {
            return;
        }
        let json = {
            let st = self.state.borrow();
            let active = st.tabs.active();
            Session::from_tabs(st.tabs.tabs().iter().map(|t| {
                (
                    t.url.as_str(),
                    t.kind == PageKind::Web,
                    Some(t.id) == active,
                )
            }))
            .to_json()
        };
        if json.is_empty() || *self.last_session.borrow() == json {
            return;
        }
        if Session::save_json(&self.data.join("session.json"), &json).is_ok() {
            *self.last_session.borrow_mut() = json;
        }
    }

    /// Open the tabs of the last session; only the active one is loaded now.
    fn restore_session(&self, session: &Session) {
        let ids: Vec<TabId> = {
            let mut st = self.state.borrow_mut();
            session
                .tabs
                .iter()
                .map(|u| {
                    let id = st.tabs.open(Some(u.clone()));
                    st.start_url.insert(id, u.clone());
                    id
                })
                .collect()
        };
        if let Some(id) = ids.get(session.active).or(ids.first()).copied() {
            self.activate_tab(id);
        }
    }

    fn on_favicon_changed(&self, id: TabId, wv: &ICoreWebView2) {
        let Ok(wv15) = wv.cast::<ICoreWebView2_15>() else {
            return;
        };
        let mut p = PWSTR::null();
        if unsafe { wv15.FaviconUri(&mut p) }.is_err() {
            return;
        }
        if take_pwstr(p).is_empty() {
            self.post_to_chrome(&ipc::favicon_message(id, None));
            return;
        }
        let weak = self.weak();
        let handler = GetFaviconCompletedHandler::create(Box::new(move |result, stream| {
            let Some(app) = weak.upgrade() else {
                return Ok(());
            };
            let icon = if result.is_ok() {
                stream
                    .and_then(|st| read_stream(&st))
                    .and_then(|bytes| favicon::png_data_url(&bytes))
            } else {
                None
            };
            app.post_to_chrome(&ipc::favicon_message(id, icon.as_deref()));
            Ok(())
        }));
        let _ = unsafe { wv15.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &handler) };
    }

    // ------------------------------------------------------------- downloads

    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }

    fn wire_downloads(&self, webview: &ICoreWebView2) {
        let Ok(wv4) = webview.cast::<ICoreWebView2_4>() else {
            return; // Old runtime: WebView2's default download handling applies.
        };
        let weak = self.weak();
        let handler = DownloadStartingEventHandler::create(Box::new(move |_wv, args| {
            if let (Some(app), Some(args)) = (weak.upgrade(), args) {
                app.on_download_starting(&args)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = unsafe { wv4.add_DownloadStarting(&handler, &mut token) };
    }

    /// Decide where a download goes. The page never influences the path:
    /// the file name is sanitised and the folder comes from the settings or
    /// from WebView2's default download folder.
    fn on_download_starting(
        &self,
        args: &ICoreWebView2DownloadStartingEventArgs,
    ) -> windows::core::Result<()> {
        let op = unsafe { args.DownloadOperation()? };
        let mut p = PWSTR::null();
        unsafe { args.ResultFilePath(&mut p)? };
        let default_path = PathBuf::from(take_pwstr(p));
        let mut p = PWSTR::null();
        unsafe { op.Uri(&mut p)? };
        let mut uri = take_pwstr(p);
        uri.truncate(512);

        let name = downloads::sanitize_file_name(
            default_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(""),
        );
        let (dir_setting, ask) = {
            let st = self.settings.borrow();
            (st.download_dir.clone(), st.ask_download_location)
        };
        let dir = if dir_setting.is_empty() {
            default_path
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_default()
        } else {
            PathBuf::from(dir_setting)
        };
        let target = if ask {
            match dialogs::pick_save_any(
                self.hwnd,
                &self.loc.get("downloads.save_title"),
                &self.loc.get("downloads.filter_all"),
                &name,
            ) {
                Some(path) => path,
                None => {
                    unsafe { args.SetCancel(true)? };
                    return Ok(());
                }
            }
        } else if dir.as_os_str().is_empty() {
            unsafe { args.SetCancel(true)? };
            return Ok(());
        } else {
            let _ = std::fs::create_dir_all(&dir);
            downloads::unique_path(&dir, &name, |p| p.exists())
        };

        let path_w = HSTRING::from(target.as_os_str());
        unsafe {
            args.SetResultFilePath(&path_w)?;
            // We show our own progress UI instead of WebView2's default one.
            args.SetHandled(true)?;
        }
        let file_name = target
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or(name);
        let id = self.downloads.borrow_mut().add(
            &file_name,
            &uri,
            &target.to_string_lossy(),
            self.now_ms(),
        );
        self.dl_ops.borrow_mut().insert(id, op.clone());

        let mut token = 0i64;
        let weak = self.weak();
        let bytes = BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
            if let (Some(app), Some(op)) = (weak.upgrade(), op) {
                app.on_download_progress(id, &op);
            }
            Ok(())
        }));
        let _ = unsafe { op.add_BytesReceivedChanged(&bytes, &mut token) };
        let weak = self.weak();
        let state = StateChangedEventHandler::create(Box::new(move |op, _| {
            if let (Some(app), Some(op)) = (weak.upgrade(), op) {
                app.on_download_state(id, &op);
            }
            Ok(())
        }));
        let _ = unsafe { op.add_StateChanged(&state, &mut token) };

        if self
            .state
            .borrow()
            .tabs
            .find_page(PageKind::Downloads)
            .is_none()
        {
            self.open_page(PageKind::Downloads);
        }
        self.push_downloads(true);
        Ok(())
    }

    fn on_download_progress(&self, id: u32, op: &ICoreWebView2DownloadOperation) {
        let (mut received, mut total) = (0i64, 0i64);
        unsafe {
            let _ = op.BytesReceived(&mut received);
            let _ = op.TotalBytesToReceive(&mut total);
        }
        let now = self.now_ms();
        self.downloads
            .borrow_mut()
            .progress(id, received, if total > 0 { total } else { -1 }, now);
        self.push_downloads(false);
    }

    fn on_download_state(&self, id: u32, op: &ICoreWebView2DownloadOperation) {
        let mut st = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
        unsafe {
            let _ = op.State(&mut st);
            let _ = op.InterruptReason(&mut reason);
        }
        let state = if st == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED {
            DlState::Completed
        } else if st == COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED {
            if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED {
                DlState::Paused
            } else if reason == COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED {
                DlState::Cancelled
            } else {
                DlState::Failed
            }
        } else {
            DlState::InProgress
        };
        if state == DlState::Completed {
            let mut p = PWSTR::null();
            if unsafe { op.ResultFilePath(&mut p) }.is_ok() {
                let path = take_pwstr(p);
                if !path.is_empty() {
                    if let Some(item) = self.downloads.borrow_mut().get_mut(id) {
                        item.path = path;
                    }
                }
            }
            let (mut received, mut total) = (0i64, 0i64);
            unsafe {
                let _ = op.BytesReceived(&mut received);
                let _ = op.TotalBytesToReceive(&mut total);
            }
            let now = self.now_ms();
            self.downloads
                .borrow_mut()
                .progress(id, received, received.max(total), now);
        }
        let mut can_resume = BOOL(0);
        let _ = unsafe { op.CanResume(&mut can_resume) };
        {
            let mut list = self.downloads.borrow_mut();
            list.set_state(id, state);
            if let Some(item) = list.get_mut(id) {
                item.can_resume = can_resume.as_bool();
            }
        }
        self.push_downloads(true);
    }

    /// Send the download list to the downloads page (throttled unless `force`).
    fn push_downloads(&self, force: bool) {
        let now = self.now_ms();
        if !force && now.saturating_sub(self.dl_last_push.get()) < 250 {
            return;
        }
        self.dl_last_push.set(now);
        let json = ipc::downloads_message(self.downloads.borrow().items());
        self.post_to_page(PageKind::Downloads, &json);
    }

    fn download_op(
        &self,
        id: u32,
        f: impl FnOnce(&ICoreWebView2DownloadOperation) -> windows::core::Result<()>,
    ) {
        let op = self.dl_ops.borrow().get(&id).cloned();
        if let Some(op) = op {
            let _ = f(&op);
        }
    }

    /// Path of a finished download from our own list (never from a page).
    fn completed_download(&self, id: u32) -> Option<(String, PathBuf)> {
        let list = self.downloads.borrow();
        let item = list.get(id)?;
        if item.state != DlState::Completed {
            return None;
        }
        Some((item.file_name.clone(), PathBuf::from(&item.path)))
    }

    fn open_download(&self, id: u32) {
        let Some((name, path)) = self.completed_download(id) else {
            return;
        };
        if !path.is_file() {
            self.info_box(&self.loc.get("downloads.error_open"));
            return;
        }
        if downloads::is_dangerous(&name) {
            let text = self
                .loc
                .get("downloads.danger_message")
                .replace("{name}", &name);
            // SAFETY: modal message box owned by our window.
            let answer = unsafe {
                MessageBoxW(
                    Some(self.hwnd),
                    &s(&text),
                    &s(&self.loc.get("downloads.danger_title")),
                    MB_YESNO | MB_ICONWARNING,
                )
            };
            if answer != IDYES {
                return;
            }
        }
        // SAFETY: ShellExecuteW with owned, NUL-terminated wide strings.
        let result = unsafe {
            ShellExecuteW(
                Some(self.hwnd),
                &s("open"),
                &HSTRING::from(path.as_os_str()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (result.0 as isize) <= 32 {
            self.info_box(&self.loc.get("downloads.error_open"));
        }
    }

    fn show_download(&self, id: u32) {
        let Some((_, path)) = self
            .downloads
            .borrow()
            .get(id)
            .map(|i| (i.state, PathBuf::from(&i.path)))
            .filter(|(st, _)| *st == DlState::Completed)
        else {
            return;
        };
        // File names cannot contain quotes (sanitised or chosen in a Windows dialog).
        let args = format!("/select,\"{}\"", path.display());
        // SAFETY: ShellExecuteW with owned, NUL-terminated wide strings.
        let _ = unsafe {
            ShellExecuteW(
                Some(self.hwnd),
                &s("open"),
                &s("explorer.exe"),
                &s(&args),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
    }

    // ------------------------------------------------------------ extensions

    fn profile7(&self) -> Option<ICoreWebView2Profile7> {
        let wv13 = self.chrome_wv.cast::<ICoreWebView2_13>().ok()?;
        let profile = unsafe { wv13.Profile() }.ok()?;
        profile.cast::<ICoreWebView2Profile7>().ok()
    }

    fn send_extensions(&self, items: &[ExtensionInfo], error: Option<&str>) {
        let json = ipc::extensions_message(items, self.launch != Launch::Private, error);
        self.post_to_page(PageKind::Extensions, &json);
    }

    /// Re-read the installed extensions from the profile and show them.
    fn refresh_extensions(&self, error: Option<&'static str>) {
        let Some(profile) = self.profile7() else {
            self.send_extensions(&[], Some("extensions.error_unsupported"));
            return;
        };
        let weak = self.weak();
        let handler =
            ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |result, list| {
                let Some(app) = weak.upgrade() else {
                    return Ok(());
                };
                let mut infos = Vec::new();
                if result.is_ok() {
                    if let Some(list) = list {
                        let mut count = 0u32;
                        unsafe { list.Count(&mut count)? };
                        for i in 0..count.min(200) {
                            let ext = unsafe { list.GetValueAtIndex(i)? };
                            infos.push(extension_info(&ext)?);
                        }
                    }
                }
                app.send_extensions(&infos, error);
                Ok(())
            }));
        if unsafe { profile.GetBrowserExtensions(&handler) }.is_err() {
            self.send_extensions(&[], Some("extensions.error_unsupported"));
        }
    }

    /// Add an unpacked extension. The folder is chosen in a native dialog,
    /// never by a web page.
    fn add_extension(&self) {
        let Some(dir) = dialogs::pick_folder(self.hwnd, &self.loc.get("extensions.pick_title"))
        else {
            return;
        };
        if !dir.join("manifest.json").is_file() {
            self.refresh_extensions(Some("extensions.error_no_manifest"));
            return;
        }
        let Some(profile) = self.profile7() else {
            self.send_extensions(&[], Some("extensions.error_unsupported"));
            return;
        };
        let weak = self.weak();
        let handler = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(
            move |result, _extension| {
                if let Some(app) = weak.upgrade() {
                    let error = if result.is_ok() {
                        None
                    } else {
                        Some("extensions.error_add")
                    };
                    app.refresh_extensions(error);
                }
                Ok(())
            },
        ));
        let path = HSTRING::from(dir.as_os_str());
        if unsafe { profile.AddBrowserExtension(&path, &handler) }.is_err() {
            self.refresh_extensions(Some("extensions.error_add"));
        }
    }

    fn extension_action(&self, id: String, action: ExtAction) {
        let Some(profile) = self.profile7() else {
            self.send_extensions(&[], Some("extensions.error_unsupported"));
            return;
        };
        let weak = self.weak();
        let handler =
            ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |result, list| {
                result?;
                let (Some(app), Some(list)) = (weak.upgrade(), list) else {
                    return Ok(());
                };
                let mut count = 0u32;
                unsafe { list.Count(&mut count)? };
                for i in 0..count.min(200) {
                    let ext = unsafe { list.GetValueAtIndex(i)? };
                    if extension_info(&ext)?.id != id {
                        continue;
                    }
                    let weak = app.weak();
                    match action {
                        ExtAction::Enable(on) => {
                            let done = BrowserExtensionEnableCompletedHandler::create(Box::new(
                                move |_| {
                                    if let Some(app) = weak.upgrade() {
                                        app.refresh_extensions(None);
                                    }
                                    Ok(())
                                },
                            ));
                            unsafe { ext.Enable(on, &done)? };
                        }
                        ExtAction::Remove => {
                            let done = BrowserExtensionRemoveCompletedHandler::create(Box::new(
                                move |_| {
                                    if let Some(app) = weak.upgrade() {
                                        app.refresh_extensions(None);
                                    }
                                    Ok(())
                                },
                            ));
                            unsafe { ext.Remove(&done)? };
                        }
                    }
                    break;
                }
                Ok(())
            }));
        let _ = unsafe { profile.GetBrowserExtensions(&handler) };
    }

    // -------------------------------------------------------------- shutdown

    /// Release every WebView. Called once from WM_DESTROY.
    pub fn shutdown(&self) {
        self.save_session();
        let views: Vec<TabView> = {
            let mut st = self.state.borrow_mut();
            st.chrome_ready = false;
            st.views.drain().map(|(_, v)| v).collect()
        };
        for v in views {
            let _ = unsafe { v.controller.Close() };
        }
        let _ = unsafe { self.chrome.Close() };
    }
}

/// Read a text file, refusing anything larger than the import limit.
fn read_text_limited(path: &std::path::Path) -> std::io::Result<String> {
    let len = std::fs::metadata(path)?.len();
    if len > bm_html::MAX_IMPORT_BYTES as u64 {
        return Err(std::io::Error::other("file is too large"));
    }
    Ok(String::from_utf8_lossy(&std::fs::read(path)?).into_owned())
}

fn history_flags(wv: &ICoreWebView2) -> (bool, bool) {
    let mut back = BOOL(0);
    let mut fwd = BOOL(0);
    // SAFETY: valid out pointers for the duration of the calls.
    unsafe {
        let _ = wv.CanGoBack(&mut back);
        let _ = wv.CanGoForward(&mut fwd);
    }
    (back.as_bool(), fwd.as_bool())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Permission kinds FrdLite asks about (see `permissions::KINDS`).
fn permission_key(kind: COREWEBVIEW2_PERMISSION_KIND) -> Option<&'static str> {
    if kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
        Some("microphone")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
        Some("camera")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION {
        Some("geolocation")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS {
        Some("notifications")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ {
        Some("clipboard_read")
    } else if kind == COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS {
        Some("other_sensors")
    } else {
        None
    }
}

/// Read a (small) COM stream completely; `None` if it is larger than 64 KB.
fn read_stream(stream: &IStream) -> Option<Vec<u8>> {
    const MAX: usize = 64 * 1024;
    let mut out = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let mut read = 0u32;
        // SAFETY: `buf` and `read` are valid for the duration of the call.
        let hr = unsafe {
            stream.Read(
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                Some(&mut read as *mut u32),
            )
        };
        if hr.is_err() || read == 0 {
            break;
        }
        out.extend_from_slice(&buf[..read as usize]);
        if out.len() > MAX {
            return None;
        }
    }
    Some(out)
}

fn apply_tracking_prevention(wv: &ICoreWebView2, level: &str) {
    let level = match level {
        "off" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_NONE,
        "basic" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BASIC,
        "strict" => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT,
        _ => COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED,
    };
    let profile = wv
        .cast::<ICoreWebView2_13>()
        .and_then(|w| unsafe { w.Profile() })
        .and_then(|p| p.cast::<ICoreWebView2Profile3>());
    if let Ok(profile) = profile {
        let _ = unsafe { profile.SetPreferredTrackingPreventionLevel(level) };
    }
}

#[derive(Clone, Copy)]
enum ExtAction {
    Enable(bool),
    Remove,
}

fn extension_info(ext: &ICoreWebView2BrowserExtension) -> windows::core::Result<ExtensionInfo> {
    let mut p = PWSTR::null();
    unsafe { ext.Id(&mut p)? };
    let id = take_pwstr(p);
    let mut p = PWSTR::null();
    unsafe { ext.Name(&mut p)? };
    let name = take_pwstr(p);
    let mut enabled = BOOL(0);
    unsafe { ext.IsEnabled(&mut enabled)? };
    Ok(ExtensionInfo {
        id,
        name,
        enabled: enabled.as_bool(),
    })
}

/// Set the profile's preferred color scheme ("device theme" = automatic).
fn apply_color_scheme(wv: &ICoreWebView2, theme: Theme) {
    let scheme = match theme {
        Theme::System => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_AUTO,
        Theme::Light => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_LIGHT,
        Theme::Dark => COREWEBVIEW2_PREFERRED_COLOR_SCHEME_DARK,
    };
    if let Ok(wv13) = wv.cast::<ICoreWebView2_13>() {
        if let Ok(profile) = unsafe { wv13.Profile() } {
            let _ = unsafe { profile.SetPreferredColorScheme(scheme) };
        }
    }
}

/// Create a controller. For private windows this uses WebView2's InPrivate
/// mode and fails (instead of silently falling back) if it is unavailable.
fn create_controller(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
    private: bool,
    handler: &ICoreWebView2CreateCoreWebView2ControllerCompletedHandler,
) -> windows::core::Result<()> {
    // SAFETY: COM calls on the UI thread with valid interface pointers.
    unsafe {
        if private {
            let env10 = env.cast::<ICoreWebView2Environment10>()?;
            let options = env10.CreateCoreWebView2ControllerOptions()?;
            options.SetIsInPrivateModeEnabled(true)?;
            env10.CreateCoreWebView2ControllerWithOptions(hwnd, &options, handler)
        } else {
            env.CreateCoreWebView2Controller(hwnd, handler)
        }
    }
}

fn create_controller_blocking(
    env: &ICoreWebView2Environment,
    hwnd: HWND,
    private: bool,
) -> Result<ICoreWebView2Controller, DynError> {
    let env = env.clone();
    let (tx, rx) = mpsc::channel();
    CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
        Box::new(move |handler| {
            create_controller(&env, hwnd, private, &handler)
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error_code, controller| {
            error_code?;
            tx.send(controller.ok_or_else(|| windows::core::Error::from(E_POINTER)))
                .expect("send over mpsc channel");
            Ok(())
        }),
    )?;
    Ok(rx.recv().map_err(|_| webview2_com::Error::SendError)??)
}

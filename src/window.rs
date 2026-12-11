//! Win32 main window, message loop and start-up checks. Windows only.
//!
//! Threading: everything runs on the single UI thread (STA). WebView2
//! callbacks are delivered on that thread through the message loop.

use std::cell::RefCell;
use std::error::Error;
use std::rc::Rc;

use webview2_com::{
    take_pwstr, Microsoft::Web::WebView2::Win32::GetAvailableCoreWebView2BrowserVersionString,
};
use windows::{
    core::{w, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::UpdateWindow,
        System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
            Shell::ShellExecuteW,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
                LoadCursorW, MessageBoxW, PostQuitMessage, RegisterClassW, SetWindowPos,
                ShowWindow, TranslateMessage, CW_USEDEFAULT, IDC_ARROW, IDYES, MB_ICONERROR,
                MB_ICONWARNING, MB_OK, MB_YESNO, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW,
                SW_SHOWNORMAL, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_SETFOCUS, WM_SIZE,
                WNDCLASSW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
            },
        },
    },
};

use crate::app::App;
use crate::cli;
use crate::localization::Localizer;
use crate::settings::Settings;
use crate::storage;

thread_local! {
    /// The single application instance (UI thread only).
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

/// Run `f` with the application, if it exists and is not currently borrowed.
fn with_app(f: impl FnOnce(&Rc<App>)) {
    let app = APP.with(|a| a.try_borrow().ok().and_then(|g| g.clone()));
    if let Some(app) = app {
        f(&app);
    }
}

/// Show a modal error box.
pub fn show_fatal_error(message: &str) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("FrdLite"),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Open an http(s) URL in the user's default handler.
fn open_in_default_browser(url: &str) {
    debug_assert!(url.starts_with("https://"));
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(url),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Installed WebView2 Runtime version, or `None` if it is not installed.
pub fn webview2_runtime_version() -> Option<String> {
    let mut version = PWSTR::null();
    // SAFETY: `version` is a valid out pointer; on success it holds a
    // CoTaskMem-allocated string that `take_pwstr` frees.
    let result =
        unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) };
    if result.is_err() || version.is_null() {
        return None;
    }
    let s = take_pwstr(version);
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// Application entry point for Windows.
pub fn run() -> Result<(), Box<dyn Error>> {
    // SAFETY: first COM call on this thread; STA is required by WebView2.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    // Best effort: per-monitor DPI awareness (fails harmlessly if already set).
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };

    let launch = cli::parse(std::env::args().skip(1));
    let data = storage::current_data_dir().ok_or("cannot determine data directory")?;
    // Language is the saved setting (default: English), not the system language.
    let settings = Settings::load(&data.join("settings.json"));
    let loc = Localizer::new(&settings.language);

    if webview2_runtime_version().is_none() {
        let answer = unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(loc.get("error.webview2_missing_message")),
                &HSTRING::from(loc.get("error.webview2_missing_title")),
                MB_YESNO | MB_ICONWARNING,
            )
        };
        if answer == IDYES {
            open_in_default_browser(crate::WEBVIEW2_DOWNLOAD_URL);
        }
        unsafe { CoUninitialize() };
        return Ok(());
    }

    let hwnd = create_main_window()?;
    let app = App::create(hwnd, settings, data, launch)?;
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));
    app.layout();
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
    }

    let mut msg = MSG::default();
    // SAFETY: standard Win32 message loop; GetMessageW returns 0 on WM_QUIT
    // and -1 on error (as_bool is true for -1, so guard explicitly).
    unsafe {
        loop {
            let r = GetMessageW(&mut msg, None, 0, 0);
            if r.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    drop(app);
    unsafe { CoUninitialize() };
    Ok(())
}

fn create_main_window() -> Result<HWND, Box<dyn Error>> {
    // SAFETY: plain Win32 class registration and window creation on the UI thread.
    unsafe {
        let module = GetModuleHandleW(None)?;
        let instance = HINSTANCE(module.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("FrdLiteMainWindow"),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err("RegisterClassW failed".into());
        }
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("FrdLiteMainWindow"),
            w!("FrdLite"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1280,
            800,
            None,
            None,
            Some(instance),
            None,
        )?;
        Ok(hwnd)
    }
}

extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            with_app(|app| app.layout());
            LRESULT(0)
        }
        WM_DPICHANGED => {
            // SAFETY: for WM_DPICHANGED, lparam points to the suggested RECT.
            let r = unsafe { &*(lparam.0 as *const RECT) };
            unsafe {
                let _ = SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            with_app(|app| app.layout());
            LRESULT(0)
        }
        WM_SETFOCUS => {
            with_app(|app| app.focus_content());
            LRESULT(0)
        }
        WM_CLOSE => {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            // Take the app out first so no callback can reach it afterwards.
            let app = APP.with(|a| a.try_borrow_mut().ok().and_then(|mut g| g.take()));
            if let Some(app) = app {
                app.shutdown();
            }
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: forwarding unhandled messages with the original arguments.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

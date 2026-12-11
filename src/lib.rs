//! FrdLite core library.
//!
//! Platform-independent logic (URL handling, search engines, the tab model,
//! IPC message validation, localization and internal page rendering) lives in
//! modules that build and are unit-tested on any platform. The Win32 and
//! WebView2 integration is Windows-only.

pub mod bookmarks;
pub mod browser;
pub mod cli;
pub mod downloads;
pub mod favicon;
pub mod history;
pub mod ipc;
pub mod localization;
pub mod permissions;
pub mod session;
pub mod settings;
pub mod storage;
pub mod ui;

#[cfg(windows)]
pub mod app;
#[cfg(windows)]
pub mod dialogs;
#[cfg(windows)]
pub mod window;

/// Application name.
pub const APP_NAME: &str = "FrdLite";
/// Application version (from Cargo.toml).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Project tagline.
pub const TAGLINE: &str = "Lightweight. Open. Simple.";
/// Source repository.
pub const REPOSITORY: &str = "https://github.com/faridridgd/FrdLite";
/// Official Microsoft WebView2 Runtime download page.
pub const WEBVIEW2_DOWNLOAD_URL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/";

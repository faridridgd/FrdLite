# FrdLite

**Lightweight. Open. Simple.**

FrdLite is a small, free and open-source desktop web browser for Windows 10/11 (x64),
written in Rust with a native Win32 window. Web content is rendered by the Microsoft
Edge WebView2 Runtime (Chromium).

<p align="center">
  <img src="docs/images/screenshot.png" alt="Preview FrdLite" width="700">
</p>

> **Status: v0.1.0 MVP scaffold.** The portable core has unit tests that pass on Linux.
> The Windows layer (`src/app.rs`, `src/window.rs`, `src/dialogs.rs`) was written against the
> `windows` 0.62 and `webview2-com` 0.39 sources but **has not yet been compiled or run
> on Windows**. The first CI run on `FrdLite-v0.1.0-release` is the first real build; expect
> compile fixes and bugs. There are no benchmarks or download numbers yet.

## Features

- Native window, high-DPI aware, with a tab strip and toolbar (Fluent-inspired)
- Multiple tabs (open, close, duplicate, restore closed), lazy per-tab WebView creation
- Combined address/search bar; search engines: Startpage (default), Google, DuckDuckGo, Brave, Bing, Yahoo, Ecosia or a custom template
- Back, forward, reload, stop; loading indicator
- Local new tab page with no external resources
- Bookmarks (SQLite): star button / Ctrl+D, bookmarks bar, folders, manager page (Ctrl+Shift+O), search, HTML import and export
- Shortcuts: Ctrl+D, Ctrl+Shift+O, Ctrl+T, Ctrl+W, Ctrl+Shift+T, Ctrl+Tab / Ctrl+Shift+Tab, Ctrl+L, Ctrl+R, F5, Alt+Left/Right
- Languages: English (default), Bahasa Melayu, Hindi, Simplified Chinese (JSON files in `assets/languages/`), chosen in Settings
- Light, dark or device theme
- Settings page, download manager (Ctrl+J), developer tools (F12 / Ctrl+Shift+I)
- New window (Ctrl+N) and private window (Ctrl+Shift+N, WebView2 InPrivate)
- Extensions: unpacked Chrome/Edge extensions via WebView2, plus your own; see [docs/EXTENSIONS.md](docs/EXTENSIONS.md)
- Standard and portable data modes
- Only `http`/`https` navigation is allowed (`file:`, `javascript:`, `data:` are blocked)

Everything else in the specification (history, permissions UI, tracker blocking, ...) is on the
[roadmap](docs/ROADMAP.md) and not implemented yet.

## System requirements

- Windows 10 or 11, 64-bit
- Microsoft Edge WebView2 Runtime (Evergreen). FrdLite detects if it is missing and offers
  to open Microsoft's official download page.

## Preview 21 Tabs Open

<p align="center">
  <img src="docs/images/21_tabs.png" alt="21 Tabs" width="700">
</p>

## Memory Used

<p align="center">
  <img src="docs/images/memory_used.png" alt="Memory Used" width="700">
</p>

## Settings Features

<p align="center">
  <img src="docs/images/right_click.png" alt="Right Click" width="700">
</p>

<p align="center">
  <img src="docs/images/downloads.png" alt="Downloads" width="700">
</p>

<p align="center">
  <img src="docs/images/extensions.png" alt="Extensions" width="700">
</p>

<p align="center">
  <img src="docs/images/history.png" alt="History" width="700">
</p>

<p align="center">
  <img src="docs/images/devtools.png" alt="DevTools" width="700">
</p>

<p align="center">
  <img src="docs/images/features_1.png" alt="Features 1" width="700">
</p>

<p align="center">
  <img src="docs/images/features_2.png" alt="Features 2" width="700">
</p>

<p align="center">
  <img src="docs/images/features_3.png" alt="Features 3" width="700">
</p>



## Installation

Portable ZIP from GitHub Releases (when published): unzip and run `FrdLite.exe`. No installer.
The executable is not code-signed. Verify the SHA-256 file published with each release.

## Build from source

```bash
rustup default stable-x86_64-pc-windows-msvc
cargo test
cargo run
cargo build --release
```

Details: [docs/BUILD.md](docs/BUILD.md).

## Technology

Rust, [`windows`](https://crates.io/crates/windows), [`webview2-com`](https://crates.io/crates/webview2-com),
serde / serde_json, url, rusqlite (bundled SQLite). No Electron, Tauri, Node.js or React.

## Privacy

FrdLite has no telemetry or analytics and no project servers. The WebView2 Runtime is a
separate Microsoft product with its own license and privacy practices. See
[docs/PRIVACY.md](docs/PRIVACY.md). History, permission choices and the session list are stored locally in the data directory (`history.sqlite`, `permissions.sqlite`, `session.json`); nothing is sent anywhere by FrdLite. The Privacy page can clear them. Tracking prevention uses WebView2's built-in levels (not FrdLite's own blocker). Private windows use WebView2 InPrivate mode and keep no history, permissions or session on disk.

## Known issues / limitations

- Windows layer untested (see Status).
- No print/PDF yet. The history, privacy, permissions, find, zoom, full-screen, session-restore and favicon code is written but has not been compiled or run by the author on Windows.
- Find in page uses `window.find`, so it does not report match counts.
- The time unit for "clear last hour/day/week" is assumed to be Unix seconds and is unverified.
- The language setting applies after restarting FrdLite.
- Settings are read at start-up; several windows running at once can overwrite each other's `settings.json`.
- Extensions: no store, no extension popups/buttons, not available in private windows; API support depends on the WebView2 Runtime ([details](docs/EXTENSIONS.md)).
- Private windows are separate processes; downloads made in them are still saved to disk.
- Bookmarks bar shows only root-level bookmarks (folders are visible in the manager); no drag-and-drop ordering.
- Certificate errors use WebView2's default interstitial; FrdLite adds no handling or indicator yet.
- Blocked address types show a message box.
- `file:` URLs are blocked by design.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and the [Code of Conduct](CODE_OF_CONDUCT.md).

## Security

Report vulnerabilities privately; see [SECURITY.md](SECURITY.md).

## License

FrdLite's source code is released under the [MIT License](LICENSE), (c) 2026 Farid Rid.

The Microsoft Edge WebView2 Runtime is **not** part of FrdLite, is not open source, and is
licensed separately by Microsoft. FrdLite does not bundle or redistribute it.

## Third-party acknowledgements

See [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt). Thanks to the maintainers of the
`windows` and `webview2-com` crates.

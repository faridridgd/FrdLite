# Changelog

All notable changes are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Fixed
- Tabs could not be closed with the X button: the tab strip switched tabs on
  `mousedown`, which re-rendered the strip before the `click` on X arrived. The
  close button now stops the event and switching happens only for inactive tabs.

### Added
- Windows file properties (Details tab): version resource embedded by `build.rs` (embed-resource); language English (United States), Copyright left empty.
- Browsing history (Ctrl+H): stored locally in `history.sqlite`, searchable, delete one entry or clear all.
  Only http(s) pages are recorded; private windows keep nothing on disk.
- Privacy page (Ctrl+Shift+Delete): clear history, cookies/site data and cache for the last hour, day,
  week or everything; manage remembered site permissions.
- Site permissions: camera, microphone, location, notifications, clipboard read and sensors are asked
  about per site and the answer is remembered (`permissions.sqlite`). Other permission kinds and
  non-http(s) origins are denied.
- Tracking prevention level (off / basic / balanced / strict) through the WebView2 profile.
- Find in page (Ctrl+F), zoom (Ctrl+= / Ctrl+- / Ctrl+0, badge in the toolbar) and full screen (F11,
  also when a page requests full screen).
- Session restore: setting "On startup" can reopen the previous web tabs (`session.json`).
- Favicons in tabs (PNG icons from WebView2, size-limited, shown as images only).
- Settings page (toolbar button): language, theme, search engine, download options, developer tools,
  windows, keyboard shortcut list. Settings are stored in `settings.json` in the data directory.
- Languages selectable in Settings (English default, Bahasa Melayu, Hindi, Simplified Chinese).
  The default is now English instead of the system language; the change applies after a restart.
- Light / dark / device theme (WebView2 profile color scheme, so FrdLite's pages and sites that
  honour `prefers-color-scheme` follow it).
- Search engines: Startpage (new default), Google, DuckDuckGo, Brave, Bing, Yahoo, Ecosia, custom template.
- Developer tools (F12, Ctrl+Shift+I, toolbar button; can be turned off in Settings).
- Download manager page (Ctrl+J): progress, speed, pause/resume/cancel, open, show in folder,
  custom folder or "ask where to save", sanitised file names, confirmation before opening
  program/script file types.
- New window (Ctrl+N) and private window (Ctrl+Shift+N). A private window is a separate FrdLite
  process using WebView2 InPrivate mode; it fails to start rather than falling back to normal mode.
- Browser extensions through WebView2: add unpacked Chrome/Edge extension folders, enable, disable,
  remove. Developer guide in `docs/EXTENSIONS.md` and a sample in `examples/extensions/`.
- Bookmarks stored in SQLite (`bookmarks.sqlite` in the data directory): add/remove
  with the star button or Ctrl+D, bookmarks bar (root-level bookmarks), folders.
- Bookmark manager page (Ctrl+Shift+O or the "Manage bookmarks" button): search, edit title,
  move to folder, rename/delete folders, delete bookmarks.
- Import and export of Netscape-format HTML bookmark files (Chrome, Edge, Firefox compatible)
  through native file dialogs. Only http(s) links are imported; duplicates are skipped.

## [0.1.0] - unreleased

### Added
- Native Win32 window with a WebView2-based browser chrome (tab strip, toolbar).
- Multiple tabs with lazy WebView creation, close, duplicate, restore closed tab.
- Combined address/search bar with URL validation; http(s) only.
- Search engines: Google, Bing, DuckDuckGo, Brave, Yahoo, custom template (Startpage is the default since the unreleased changes above).
- Back, forward, reload and stop.
- Locally generated new tab page (no external resources).
- Keyboard shortcuts: Ctrl+T, Ctrl+W, Ctrl+Shift+T, Ctrl+Tab, Ctrl+Shift+Tab,
  Ctrl+L, Ctrl+R, F5, Alt+Left, Alt+Right.
- Localization (en-US, ms-MY, hi-IN, zh-CN) from JSON files, English fallback.
- Standard and portable data directories.
- Detection of a missing WebView2 Runtime with a link to Microsoft's download page.
- GitHub Actions CI and tag-triggered release workflow.

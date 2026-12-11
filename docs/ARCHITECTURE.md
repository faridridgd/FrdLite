# Architecture

```
src/
  main.rs            entry point (Windows only; other OSes print a message)
  lib.rs             constants + module list
  window.rs   [win]  Win32 window, message loop, runtime check, DPI
  app.rs      [win]  WebView2 environment, chrome, tabs, shortcuts
  browser/           portable: url.rs (input -> URL, navigation policy),
                     search.rs (engines), tabs.rs (tab model)
  ipc.rs             portable: message formats + validation
  localization/      portable: JSON language loading with English fallback
  bookmarks/         portable: SQLite store (mod.rs), Netscape HTML import/export (html.rs)
  dialogs.rs  [win]  native open/save/folder dialogs
  storage.rs         portable: standard / portable data directories
  settings.rs        portable: validated user settings (settings.json)
  downloads.rs       portable: file-name sanitising, unique names, progress model
  cli.rs             portable: command-line arguments (--private, --new-window)
  ui/                embedded trusted pages: chrome, newtab, bookmarks, settings, downloads, extensions
```

`[win]` modules compile only on Windows. Everything else is unit-tested on any OS.

## Threading

Single UI thread (STA). WebView2 callbacks arrive through the message loop. Shared
state is `Rc<RefCell<..>>`; COM pointers are cloned out of the borrow before calling
WebView2 to avoid re-entrant borrow panics.

## Trust boundaries

- **Chrome WebView**: shows only embedded HTML. Its navigation is limited to our own
  `data:text/html` document; new windows are refused. It may send validated
  `ChromeCommand`s. Titles and URLs are inserted with `textContent` only.
- **Tab WebViews**: external content. Navigation is limited to `http`, `https`
  and `about:blank` (`file:`, `javascript:`, `data:` etc. are cancelled, except our own
  new-tab document). Messages from a tab are honoured only while it shows FrdLite's new
  tab page, and only a validated `navigate` request.
- **Internal pages** (new tab, bookmark manager) are rendered by the host as `data:` documents.
  Each tab remembers which internal page it shows; a `data:` navigation is allowed only for pages
  the host rendered itself. Commands are gated per page kind (`PageCommand::allowed_on`): the new tab
  page may only `navigate`; only the bookmark manager may use `bm_*` commands. Bookmark URLs are never
  taken from the page or the chrome: they send a bookmark id and the host looks the URL up in SQLite.
  Import/export use native file dialogs, so web content never sees file paths or contents.
- **Settings, downloads and extensions pages** follow the same rule: `settings_*`, `dl_*` and `ext_*`
  commands are accepted only from the matching page. Settings values are validated in `Settings::set`.
  Download paths and extension folders never come from a page: the host decides the file name
  (sanitised) and folder, and the extension folder comes from a native dialog. Download actions
  use ids; the host looks the path up in its own list.
- **Theme**: set through the WebView2 profile's preferred color scheme; pages use `prefers-color-scheme`.
- **New / private window**: the host starts another FrdLite process (`--new-window`, `--private`).
  Private mode uses `ICoreWebView2ControllerOptions::SetIsInPrivateModeEnabled`; if that API is
  missing the window does not start in normal mode.
- New windows from tabs open as a new tab only if user-initiated; otherwise they are dropped.

## History, permissions, session, favicons

- `history.rs`, `permissions.rs`, `session.rs`, `favicon.rs` and `browser/zoom.rs` are portable and unit
  tested; `app.rs` wires them to WebView2 (untested on Windows).
- History and Privacy pages are internal pages like Settings: they only send ids and option flags,
  never URLs or paths, and `PageCommand::allowed_on` restricts which commands each page may send.
- Permission policy: only kinds in `permissions::KINDS` on http(s) origins are ever asked about or
  allowed; everything else is denied. One prompt is shown at a time; a prompt arriving while another
  is open is denied.
- Session file: http(s) URLs only, at most 50 tabs, size-capped on load. Favicons: PNG magic check,
  24 KB cap, passed to the UI as `data:image/png` and displayed in an `<img>`.
- Find passes the text to the page as a JSON string literal inside `window.find(...)`.

## Not yet implemented

See [ROADMAP.md](ROADMAP.md).

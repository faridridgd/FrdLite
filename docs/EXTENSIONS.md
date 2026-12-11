# Extensions in FrdLite

FrdLite renders web content with Microsoft Edge WebView2 (Chromium) and uses
WebView2's **browser extensions** feature. This page explains what is supported, how
to install an extension, and how to write your own.

> **Status:** written against the WebView2 API documentation and the `webview2-com`
> bindings. The Windows layer of FrdLite has not been compiled or run yet (see the
> README), so everything here is **untested in practice**. Which `chrome.*` APIs work
> inside WebView2 is not fully documented by Microsoft in the sources used for this
> guide. Test each extension yourself before relying on it.

## What is supported

- **Unpacked Chromium extensions** (Chrome / Microsoft Edge style): a folder that contains
  a `manifest.json`. FrdLite shows an **Extensions** page (toolbar button) where you can add,
  enable, disable and remove them.
- **Custom extensions** you write yourself use the same format (see below).
- WebView2 requires a runtime that supports browser extensions (WebView2 Runtime
  1.0.2210.55 or newer, per Microsoft's API reference). If it is older, FrdLite shows
  "This WebView2 Runtime does not support extensions".
- Extensions are stored in the WebView2 profile (`Profile` folder inside the data directory)
  and stay installed between runs. Enable, disable and remove apply to all windows that use the
  profile.

## What is not supported

- **No store.** FrdLite has no Chrome Web Store or Microsoft Edge Add-ons install flow, and it
  does not unpack `.crx` files. To use a Chrome or Edge extension you must have its unpacked
  folder (for example one you built from source or extracted yourself). Check the extension's
  license first.
- **No extension toolbar UI.** FrdLite has no extension buttons, popups or options pages.
  `chrome-extension:` addresses are not opened as tabs (FrdLite only navigates to `http`/`https`).
  Extensions that depend on a popup will not be usable from the UI.
- **Not in private windows.** Private windows use WebView2 InPrivate mode, where extensions are
  not loaded by default.
- Support for individual `chrome.*` APIs, Manifest V2 vs V3 and service workers is determined by
  the installed WebView2 Runtime, not by FrdLite. Content scripts are the most likely
  thing to work; verify anything else by testing.
- Folders whose name starts with an underscore are rejected by WebView2. If two extensions have
  the same id, the later one replaces the earlier one.

## Installing an extension

1. Make sure the extension is **unpacked**: a folder with `manifest.json` at its top level.
2. In FrdLite open **Extensions** (puzzle-piece button in the toolbar).
3. Click **Add unpacked extension…** and select that folder.
4. **Keep the folder where it is.** WebView2 does not copy the files into the profile; if you
   move or delete the folder the extension stops working.

Only install extensions you trust. An extension with broad host permissions can read and change
the pages you visit. FrdLite lets only the native dialog choose the folder; web pages can never
add, enable or remove extensions.

## Writing your own extension

### 1. Folder layout

```
my-extension/
  manifest.json
  content.js        (content script)
  background.js     (optional background service worker; support depends on the runtime)
  icons/            (optional)
```

### 2. Minimal `manifest.json` (Manifest V3)

```json
{
  "manifest_version": 3,
  "name": "My extension",
  "version": "1.0.0",
  "description": "What it does.",
  "content_scripts": [
    {
      "matches": ["https://example.com/*"],
      "js": ["content.js"],
      "run_at": "document_idle"
    }
  ]
}
```

Request the **narrowest** `matches` / `permissions` / `host_permissions` that work. Do not use
`<all_urls>` unless you need it.

### 3. Content script

```js
// content.js: runs inside matching pages
document.title = "[FrdLite] " + document.title;
```

A complete working sample is in [`examples/extensions/hello-frdlite`](../examples/extensions/hello-frdlite).

### 4. Load, test and reload

1. Add the folder on the **Extensions** page.
2. Open a page that matches `matches` and check the effect.
3. After editing files, **Disable** then **Enable** the extension on the Extensions page, or
   **Remove** and add it again, then reload the page.
4. Debug the page and content script with developer tools (**F12** or Ctrl+Shift+I,
   if enabled in Settings). Content-script messages appear in the page's console; select the
   extension's context in the console's context drop-down.

### 5. Tips

- Use `textContent`, not `innerHTML`, when inserting text from pages.
- Keep a `version` in `manifest.json` and bump it when you change the extension.
- Avoid remote code: Manifest V3 forbids it, and FrdLite will not help you work around that.
- If **Add** fails, check that `manifest.json` is valid JSON, that the folder does not start with
  an underscore, and that the Extensions page does not report an unsupported runtime.

## For FrdLite developers

- `src/app.rs` enables extensions on the WebView2 environment
  (`CoreWebView2EnvironmentOptions::set_are_browser_extensions_enabled(true)`) and uses
  `ICoreWebView2Profile7::AddBrowserExtension` / `GetBrowserExtensions` and
  `ICoreWebView2BrowserExtension::{Enable, Remove}`.
- The profile is the single source of truth for the installed list; FrdLite stores no copy.
- All processes that share a user-data folder (new windows, private windows) must create their
  environment with identical options, which is why extensions are always enabled on the environment.
- Page commands `ext_*` are accepted only from the Extensions page, and ids are validated
  (`ipc::valid_extension_id`).

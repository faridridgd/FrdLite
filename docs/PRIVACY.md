# Privacy

## What FrdLite itself does

- FrdLite contains no telemetry, analytics, accounts or project-operated servers.
- FrdLite makes no network requests of its own. Network traffic comes from the
  websites you open, the search engine you use, and the WebView2 Runtime.
- The browsing profile (cookies, cache, local storage) is stored by WebView2 in the
  data directory (`%LOCALAPPDATA%\FrdLite\Profile`, or `Data\Profile` in portable mode).

## Bookmarks

Bookmarks are stored locally in `bookmarks.sqlite` in the data directory, unencrypted. They are not
synced anywhere. Exported HTML files contain your bookmark titles and URLs in plain text.

## Settings, downloads, private windows, extensions

- Settings are stored locally in `settings.json` in the data directory (language, theme, search
  engine, download options). Your search engine receives what you type in the address bar.
  The default engine is Startpage.
- Downloads go to the folder you chose (or WebView2's default download folder). FrdLite keeps the
  download list in memory only, so it is gone when you close the app; the files remain.
- Private windows use WebView2's InPrivate mode: cookies and site data of that window are not
  kept. Bookmarks you add and downloaded files are still saved, and your network, employer or
  websites can still see your activity. FrdLite does not claim more than WebView2 provides.
- Extensions you add can read and change pages according to their permissions. The extension files
  stay in the folder you picked; WebView2 stores extension state in the profile.

## What it does not do yet

These are planned (see [ROADMAP.md](ROADMAP.md)) and **not implemented**: FrdLite's own
ad/tracker blocker and sleeping tabs.

## Data FrdLite stores locally

In the data directory (not in private windows): `history.sqlite` (visited http/https URLs, titles,
visit counts and times), `permissions.sqlite` (site, permission kind, allow/deny), `session.json`
(URLs of open web tabs, used only if "On startup" is set to restore), `bookmarks.sqlite`,
`settings.json`. The Privacy page clears history, permission choices and, through WebView2, cookies
and cache. Tracking prevention uses WebView2's levels (off, basic, balanced, strict); its
effectiveness is determined by the WebView2 Runtime. Favicons are fetched by the WebView2 Runtime
as part of loading a page, not by FrdLite.

## Microsoft WebView2

Rendering is done by the Microsoft Edge WebView2 Runtime, a separate Microsoft product
that is not open source and has its own license and privacy practices. Depending on
Microsoft's runtime behaviour and your Windows settings, it may send diagnostic data to
Microsoft or use Microsoft services; FrdLite does not control that. Review Microsoft's
documentation and privacy statement for details.

## No guarantees

No protection is claimed unless it is implemented and tested. FrdLite has not had an
independent security review.

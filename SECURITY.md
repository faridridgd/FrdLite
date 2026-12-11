# Security Policy

## Reporting a vulnerability

Please **do not** open a public issue for security problems. Use GitHub's
private vulnerability reporting for this repository
(<https://github.com/faridridgd/FrdLite/security/advisories/new>).

Include the FrdLite version, Windows version, and steps to reproduce.
Reports are handled on a best-effort basis by a volunteer maintainer.

## Scope

FrdLite's own code (host application, internal pages, IPC). Vulnerabilities in
the Microsoft Edge WebView2 Runtime or Chromium should be reported to Microsoft.

## Supported versions

Only the latest release receives fixes.

## Design notes

See [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and
[docs/PRIVACY.md](docs/PRIVACY.md). Security claims there are limited to what is
implemented in the current version.

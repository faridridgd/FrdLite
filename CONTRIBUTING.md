# Contributing to FrdLite

Thanks for helping! FrdLite aims to stay lightweight, private and simple.

## Getting started

1. Install Rust stable with the MSVC toolchain (`rustup default stable-x86_64-pc-windows-msvc`)
   and the Microsoft Edge WebView2 Runtime. See [docs/BUILD.md](docs/BUILD.md).
2. Fork, create a branch, make your change.
3. Run before opening a PR:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --locked --all-targets -- -D warnings
   cargo test --locked
   ```

## Rules of the project

- No telemetry, analytics, accounts, or calls to servers run by this project.
- Never expose privileged commands to web content. Treat every web message as
  untrusted input and validate it (see `src/ipc.rs`).
- Document every `unsafe` block with a `// SAFETY:` comment.
- Dependencies must be permissively licensed (`cargo deny check`).
- Do not claim a protection in docs unless it is implemented and tested.
- Platform-independent logic belongs in modules that can be unit-tested on any OS.

## Adding a language

Copy `assets/languages/en-US.json` to `assets/languages/<tag>.json`, translate
the values (keep the keys), and add one line to `BUNDLED` in
`src/localization/mod.rs`. The unit test checks that every language has exactly
the same keys as English.

## Reporting issues

Use the issue templates. Never attach cookies, history or profile data.

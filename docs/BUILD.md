# Building FrdLite

## Requirements

- Windows 10/11 x64
- Rust stable, MSVC toolchain, plus Visual Studio Build Tools ("Desktop development with C++")
- Microsoft Edge WebView2 Runtime (to run)

```bash
rustup default stable-x86_64-pc-windows-msvc
cargo check
cargo test
cargo run
cargo build --release
cargo build --release --target x86_64-pc-windows-msvc
```

The release executable is `target/release/FrdLite.exe`. The release profile uses
`opt-level = 3`, `lto = true`, `codegen-units = 1`, `strip = true`.

## Non-Windows machines

`cargo test` runs the platform-independent unit tests (URL rules, tab model, IPC,
localization). The Win32/WebView2 modules (`src/app.rs`, `src/window.rs`) are
compiled only on Windows.

## Portable mode

Place an empty file named `portable.flag` next to `FrdLite.exe`. Data is then
stored in `Data\` next to the executable instead of `%LOCALAPPDATA%\FrdLite\`.

## WebView2

FrdLite does not bundle the WebView2 Runtime. If it is missing, FrdLite offers to open
<https://developer.microsoft.com/microsoft-edge/webview2/>. The WebView2 loader
library is statically linked via the `webview2-com-sys` crate.

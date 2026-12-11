//! FrdLite entry point.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    if let Err(err) = frdlite::window::run() {
        frdlite::window::show_fatal_error(&format!("{err}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("FrdLite supports Windows 10/11 (x86_64) only. This platform can run `cargo test` for the portable core.");
    std::process::exit(1);
}

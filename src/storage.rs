//! Local data locations (standard and portable modes).

use std::path::{Path, PathBuf};

/// Name of the marker file that enables portable mode.
pub const PORTABLE_FLAG: &str = "portable.flag";

/// Compute the data directory.
///
/// * Portable mode (a `portable.flag` file next to the executable):
///   `<exe dir>\Data\`
/// * Standard mode: `%LOCALAPPDATA%\FrdLite\`
///
/// Returns `None` only if standard mode is needed and `local_app_data` is
/// unavailable.
pub fn data_dir(exe_dir: &Path, portable: bool, local_app_data: Option<&Path>) -> Option<PathBuf> {
    if portable {
        Some(exe_dir.join("Data"))
    } else {
        local_app_data.map(|p| p.join("FrdLite"))
    }
}

/// Directory holding the WebView2 user data (profile).
pub fn profile_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("Profile")
}

/// Detect portable mode from the executable directory.
pub fn is_portable(exe_dir: &Path) -> bool {
    exe_dir.join(PORTABLE_FLAG).is_file()
}

/// Data directory for the running executable (portable or per-user).
pub fn current_data_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let local_app_data = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    data_dir(&exe_dir, is_portable(&exe_dir), local_app_data.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_and_portable() {
        let exe = Path::new("C:/Apps/FrdLite");
        let lad = Path::new("C:/Users/me/AppData/Local");
        assert_eq!(
            data_dir(exe, false, Some(lad)).unwrap(),
            lad.join("FrdLite")
        );
        assert_eq!(data_dir(exe, true, Some(lad)).unwrap(), exe.join("Data"));
        assert!(data_dir(exe, false, None).is_none());
        assert_eq!(data_dir(exe, true, None).unwrap(), exe.join("Data"));
    }

    #[test]
    fn profile_is_inside_data_dir() {
        assert_eq!(profile_dir(Path::new("D")), Path::new("D").join("Profile"));
    }
}

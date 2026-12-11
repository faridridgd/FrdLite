//! Embeds the Windows version resource (right-click the exe > Properties > Details).
//!
//! - Language: English (United States), code page Unicode (`040904B0`).
//! - Copyright: intentionally empty.
//!
//! On other host or target platforms this script does nothing.

use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts = version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u16>().unwrap_or(0));
    let (a, b, c) = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    let numeric = format!("{a},{b},{c},0");

    let rc = format!(
        r#"#include <winver.h>

VS_VERSION_INFO VERSIONINFO
 FILEVERSION {numeric}
 PRODUCTVERSION {numeric}
 FILEFLAGSMASK VS_FFI_FILEFLAGSMASK
 FILEFLAGS 0x0L
 FILEOS VOS_NT_WINDOWS32
 FILETYPE VFT_APP
 FILESUBTYPE VFT2_UNKNOWN
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "CompanyName", "\0"
            VALUE "FileDescription", "FrdLite - Lightweight. Open. Simple.\0"
            VALUE "FileVersion", "{version}\0"
            VALUE "InternalName", "FrdLite\0"
            VALUE "LegalCopyright", "\0"
            VALUE "OriginalFilename", "FrdLite.exe\0"
            VALUE "ProductName", "FrdLite\0"
            VALUE "ProductVersion", "{version}\0"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    );

    let out = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let path = out.join("frdlite.rc");
    fs::write(&path, rc).expect("cannot write version resource script");
    embed_resource::compile(&path, embed_resource::NONE)
        .manifest_optional()
        .expect("cannot embed the Windows version resource");
}

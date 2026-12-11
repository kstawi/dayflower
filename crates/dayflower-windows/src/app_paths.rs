// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Where Dayflower keeps its cache, settings, saved sign-ins and logs, as the C# app's `AppPaths` has it for the
//! installer's program (the MSIX package isn't ported, decided 2026-12-10).

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{FOLDERID_RoamingAppData, KNOWN_FOLDER_FLAG, SHGetKnownFolderPath};

/// This copy's data folder, `%AppData%\<app name>` ([`crate::app_identity::name`]), created the first time it's
/// asked for (C#'s `DataFolder`).
///
/// # Errors
///
/// Windows' reason when the folder can't be found or made.
pub fn data_folder() -> std::io::Result<PathBuf> {
    static FOLDER: OnceLock<PathBuf> = OnceLock::new();
    if let Some(folder) = FOLDER.get() {
        return Ok(folder.clone());
    }
    let folder = data_folder_for(crate::app_identity::name()).map_err(std::io::Error::other)?;
    std::fs::create_dir_all(&folder)?;
    Ok(FOLDER.get_or_init(|| folder).clone())
}

/// The cache, `dayflower.db` in the data folder.
///
/// # Errors
///
/// As [`data_folder`].
pub fn database() -> std::io::Result<PathBuf> {
    Ok(data_folder()?.join("dayflower.db"))
}

/// The logs' folder, `logs` in the data folder.
///
/// # Errors
///
/// As [`data_folder`].
pub fn logs_folder() -> std::io::Result<PathBuf> {
    Ok(data_folder()?.join("logs"))
}

/// `%AppData%\{name}`: outside the installer's folder (`%LocalAppData%\{name}`), which it replaces in part on every
/// update and deletes on uninstall. Dayflower's uninstall step deletes this folder itself. The roaming folder comes
/// from Windows' known folders, as .NET's `GetFolderPath(ApplicationData)` takes it, not from the `APPDATA` variable.
///
/// # Errors
///
/// Windows' reason when it can't say where the folder is (.NET gives an empty path there, so a relative folder;
/// not copied).
pub fn data_folder_for(name: &str) -> windows::core::Result<PathBuf> {
    // SAFETY: a known folder's ID and no token (the current user); the returned text is freed once below.
    let path =
        unsafe { SHGetKnownFolderPath(&FOLDERID_RoamingAppData, KNOWN_FOLDER_FLAG(0), None)? };
    // SAFETY: Windows returned a valid zero-terminated string.
    let folder = OsString::from_wide(unsafe { path.as_wide() });
    // SAFETY: the string SHGetKnownFolderPath allocated, freed once, after its last use above.
    unsafe { CoTaskMemFree(Some(path.as_ptr().cast())) };
    Ok(PathBuf::from(folder).join(name))
}

/// Whether two paths are the same text, ignoring case as .NET's `OrdinalIgnoreCase` compares paths.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    let (a, b): (Vec<u16>, Vec<u16>) = (
        a.as_os_str().encode_wide().collect(),
        b.as_os_str().encode_wide().collect(),
    );
    // SAFETY: two slices of UTF-16 units, read only.
    (unsafe { CompareStringOrdinal(&a, &b, true) }) == CSTR_EQUAL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_data_folder_is_in_the_roaming_folder() {
        let folder = data_folder_for("DayflowerTest").unwrap();
        assert!(folder.ends_with("DayflowerTest"));
        // The known folder is where the APPDATA variable points, unless someone moved one of them.
        let appdata = std::env::var_os("APPDATA").expect("APPDATA is set");
        assert_eq!(folder.parent(), Some(std::path::Path::new(&appdata)));
    }
}

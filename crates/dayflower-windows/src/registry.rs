// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The current user's registry (`HKEY_CURRENT_USER`), as the C# app's `Registry.CurrentUser` and the Windows App
//! SDK use it. Every path is below `HKEY_CURRENT_USER`; an empty value name is the key's default value.

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_UNSUPPORTED_TYPE, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
    REG_ROUTINE_FLAGS, REG_SZ, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_NONE, RRF_RT_REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegGetValueW, RegOpenKeyExW,
    RegSetValueExW,
};
use windows::core::{HSTRING, Result};

/// A text value's kind: plain, or with `%VARIABLES%` Windows expands when it reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Text {
    Plain,
    Expandable,
}

/// Writes a text value, creating the key and those above it when they're missing.
pub(crate) fn set_text(path: &str, name: &str, value: &str, kind: Text) -> Result<()> {
    let data: Vec<u8> = value
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    let kind = match kind {
        Text::Plain => REG_SZ,
        Text::Expandable => REG_EXPAND_SZ,
    };
    set_value(path, name, kind, &data)
}

/// Writes a value of any kind, creating the key and those above it when they're missing.
fn set_value(path: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) -> Result<()> {
    let mut key = HKEY::default();
    // SAFETY: the path outlives the call and `key` receives the opened handle, closed below.
    unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &raw mut key,
            None,
        )
    }
    .ok()?;
    // SAFETY: an open key, a name that outlives the call and the value's bytes.
    let written = unsafe { RegSetValueExW(key, &HSTRING::from(name), None, kind, Some(data)) };
    // SAFETY: the key opened above, closed once.
    let _ = unsafe { RegCloseKey(key) };
    written.ok()
}

/// A text value (`REG_SZ`, or `REG_EXPAND_SZ` with its variables expanded, as .NET's `GetValue` gives it), or
/// `None` when the key or value is missing or isn't text.
pub(crate) fn text(path: &str, name: &str) -> Result<Option<String>> {
    // Asking for REG_SZ also reads REG_EXPAND_SZ, expanded.
    let Some(bytes) = read(path, name, RRF_RT_REG_SZ)? else {
        return Ok(None);
    };
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .collect();
    let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
    Ok(Some(String::from_utf16_lossy(&units[..end])))
}

/// A binary value (`REG_BINARY` or `REG_NONE`, which .NET's `GetValue` gives as bytes), or `None` when the key or
/// value is missing or of another kind.
pub(crate) fn binary(path: &str, name: &str) -> Result<Option<Vec<u8>>> {
    read(path, name, RRF_RT_REG_BINARY | RRF_RT_REG_NONE)
}

/// Whether the key is there.
pub(crate) fn key_exists(path: &str) -> bool {
    let mut key = HKEY::default();
    // SAFETY: the path outlives the call and `key` receives the opened handle, closed below.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            windows::Win32::System::Registry::KEY_READ,
            &raw mut key,
        )
    };
    if opened.is_ok() {
        // SAFETY: the key opened above, closed once.
        let _ = unsafe { RegCloseKey(key) };
    }
    opened.is_ok()
}

/// Deletes a value; a missing key or value is no error.
pub(crate) fn delete_value(path: &str, name: &str) -> Result<()> {
    let mut key = HKEY::default();
    // SAFETY: the path outlives the call and `key` receives the opened handle, closed below.
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            &HSTRING::from(path),
            None,
            KEY_SET_VALUE,
            &raw mut key,
        )
    };
    if opened == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    opened.ok()?;
    // SAFETY: an open key and a name that outlives the call.
    let deleted = unsafe { RegDeleteValueW(key, &HSTRING::from(name)) };
    // SAFETY: the key opened above, closed once.
    let _ = unsafe { RegCloseKey(key) };
    missing_is_fine(deleted)
}

/// Deletes a key with everything below it; a missing key is no error.
pub(crate) fn delete_tree(path: &str) -> Result<()> {
    // SAFETY: the path outlives the call.
    missing_is_fine(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(path)) })
}

fn missing_is_fine(result: WIN32_ERROR) -> Result<()> {
    if result == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        result.ok()
    }
}

/// A value's bytes when it's of one of the kinds `flags` allows; `None` when it's missing or of another kind.
fn read(path: &str, name: &str, flags: REG_ROUTINE_FLAGS) -> Result<Option<Vec<u8>>> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    loop {
        let mut size = 0u32;
        // SAFETY: the strings outlive the call; with no buffer, only the size is written.
        let sized = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &path,
                &name,
                flags,
                None,
                None,
                Some(&raw mut size),
            )
        };
        if sized == ERROR_FILE_NOT_FOUND || sized == ERROR_UNSUPPORTED_TYPE {
            return Ok(None);
        }
        sized.ok()?;
        if size == 0 {
            return Ok(Some(Vec::new()));
        }
        let mut data = vec![0u8; size as usize];
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: the buffer holds `size` bytes, which the call is told, and it writes at most that many.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &path,
                &name,
                flags,
                Some(&raw mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        match read {
            // The value grew between the two calls: ask again.
            windows::Win32::Foundation::ERROR_MORE_DATA => {}
            read if read == ERROR_FILE_NOT_FOUND || read == ERROR_UNSUPPORTED_TYPE => {
                return Ok(None);
            }
            read => {
                read.ok()?;
                data.truncate(size as usize);
                return Ok(Some(data));
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A throwaway key, `Software\DayflowerTests-<GUID>`, deleted with everything below it when dropped. Each has
    /// its own top-level key, so tests running at once never delete one another's parent.
    pub(crate) struct Scratch(pub String);

    impl Scratch {
        pub(crate) fn new() -> Self {
            let id = windows::core::GUID::new().expect("a new GUID");
            Self(format!(r"Software\DayflowerTests-{id:?}"))
        }

        pub(crate) fn path(&self, below: &str) -> String {
            format!(r"{}\{below}", self.0)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = delete_tree(&self.0);
        }
    }

    /// A value's kind as stored, or `None` when it's missing.
    pub(crate) fn kind(path: &str, name: &str) -> Option<REG_VALUE_TYPE> {
        let mut kind = REG_VALUE_TYPE::default();
        // SAFETY: the strings outlive the call; only the kind is asked for.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                &HSTRING::from(path),
                &HSTRING::from(name),
                windows::Win32::System::Registry::RRF_RT_ANY
                    | windows::Win32::System::Registry::RRF_NOEXPAND,
                Some(&raw mut kind),
                None,
                None,
            )
        };
        read.is_ok().then_some(kind)
    }

    /// Writes raw bytes of a kind, as another program might have.
    pub(crate) fn set_raw(path: &str, name: &str, kind: REG_VALUE_TYPE, data: &[u8]) {
        set_value(path, name, kind, data).expect("a value written");
    }

    #[test]
    fn text_values_round_trip() {
        let scratch = Scratch::new();
        let key = scratch.path("a");
        assert_eq!(text(&key, "x").unwrap(), None);
        set_text(&key, "x", "zespół \"1\"", Text::Plain).unwrap();
        set_text(&key, "", "default", Text::Plain).unwrap();
        set_text(&key, "e", "%SystemRoot%", Text::Expandable).unwrap();
        assert_eq!(text(&key, "x").unwrap().as_deref(), Some("zespół \"1\""));
        assert_eq!(text(&key, "").unwrap().as_deref(), Some("default"));
        let expanded = text(&key, "e").unwrap().unwrap();
        assert!(
            !expanded.contains('%') && !expanded.is_empty(),
            "{expanded}"
        );
        assert_eq!(binary(&key, "x").unwrap(), None, "text isn't binary");
        delete_value(&key, "x").unwrap();
        delete_value(&key, "x").unwrap();
        delete_value(&scratch.path("missing"), "x").unwrap();
        assert_eq!(text(&key, "x").unwrap(), None);
        assert!(key_exists(&key));
        delete_tree(&key).unwrap();
        delete_tree(&key).unwrap();
        assert!(!key_exists(&key));
    }
}

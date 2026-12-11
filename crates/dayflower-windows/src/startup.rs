// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Starting with Windows, as the C# app's `StartupService` does it for the installer's program (the MSIX package's
//! startup task isn't ported, decided 2026-12-10): a Run entry for the current user that starts Dayflower hidden
//! with [`BACKGROUND_ARGUMENT`]; the installer adds it. Turning it off in Task Manager or Windows Settings (Apps >
//! Startup) wins, and Dayflower can't turn it back on.

use std::path::Path;

use crate::app_paths::same_path;
use crate::registry::{self, Text};

/// On the command line when Windows starts Dayflower at sign-in: it starts without showing its window.
pub const BACKGROUND_ARGUMENT: &str = "--background";

/// Whether Dayflower starts with Windows, as the C# app reads `StartupTaskState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupState {
    Enabled,
    /// No Run entry, or one that starts another copy (a development build, say).
    Disabled,
    /// Switched off in Task Manager or Windows Settings.
    DisabledByUser,
}

/// Where the entries are: Windows' own keys, or a test's throwaway ones.
struct Keys<'a> {
    run: &'a str,
    approved: &'a str,
}

const WINDOWS: Keys<'static> = Keys {
    run: r"Software\Microsoft\Windows\CurrentVersion\Run",
    approved: r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
};

/// Whether this copy starts with Windows under the Run entry `name` (the app's name: "Dayflower", or a test
/// install's own app ID), or `None` when that can't be read.
pub fn state(name: &str) -> Option<StartupState> {
    state_in(&WINDOWS, name, &std::env::current_exe().ok()?)
}

/// Turns starting with Windows on or off, then reads it back.
///
/// # Errors
///
/// Windows' reason when the Run entry can't be written or removed (C# lets that exception through).
pub fn set_enabled(name: &str, enabled: bool) -> windows::core::Result<Option<StartupState>> {
    if enabled {
        add_run_entry(name)?;
    } else {
        remove_run_entry(name)?;
    }
    Ok(state(name))
}

/// Adds a Run entry, under `name`, that starts this copy of Dayflower hidden.
///
/// # Errors
///
/// Windows' reason when the entry can't be written, or this program's path can't be found.
pub fn add_run_entry(name: &str) -> windows::core::Result<()> {
    add_run_entry_in(&WINDOWS, name, &std::env::current_exe()?)
}

/// Removes the Run entry `name`; a missing one is no error.
///
/// # Errors
///
/// Windows' reason when the entry can't be removed.
pub fn remove_run_entry(name: &str) -> windows::core::Result<()> {
    registry::delete_value(WINDOWS.run, name)
}

fn add_run_entry_in(keys: &Keys, name: &str, exe: &Path) -> windows::core::Result<()> {
    let command = format!("\"{}\" {BACKGROUND_ARGUMENT}", exe.display());
    registry::set_text(keys.run, name, &command, Text::Plain)
}

fn state_in(keys: &Keys, name: &str, exe: &Path) -> Option<StartupState> {
    let Some(command) = registry::text(keys.run, name).ok()? else {
        return Some(StartupState::Disabled);
    };
    if !starts(&command, exe)? {
        return Some(StartupState::Disabled);
    }
    let approved = registry::binary(keys.approved, name).ok()?;
    Some(if turned_off(approved.as_deref()) {
        StartupState::DisabledByUser
    } else {
        StartupState::Enabled
    })
}

/// Whether a Run entry's command starts `exe`: the quoted path, or up to the first space, made absolute and
/// compared ignoring case, as C#'s `RunEntryIsThisCopy` does. `None` where C# throws: a quote that isn't closed, or
/// no path at all.
fn starts(command: &str, exe: &Path) -> Option<bool> {
    let path = match command.strip_prefix('"') {
        Some(rest) => &rest[..rest.find('"')?],
        None => command.split(' ').next().unwrap_or_default(),
    };
    Some(same_path(&std::path::absolute(path).ok()?, exe))
}

/// Whether the entry is switched off in Task Manager or Windows Settings, which keep their own record: the first
/// byte of the entry's value there is odd when it's off.
fn turned_off(approved: Option<&[u8]>) -> bool {
    approved
        .and_then(<[u8]>::first)
        .is_some_and(|first| first & 1 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::{Scratch, set_raw};
    use windows::Win32::System::Registry::{REG_BINARY, REG_DWORD, REG_SZ};

    const EXE: &str = r"C:\Apps\DayflowerTest\current\Dayflower.exe";

    #[test]
    fn a_command_starts_this_copy_as_csharp_reads_it() {
        let exe = Path::new(EXE);
        let cases = [
            (
                r#""C:\Apps\DayflowerTest\current\Dayflower.exe" --background"#,
                Some(true),
            ),
            (
                r#""c:\apps\dayflowertest\CURRENT\dayflower.EXE""#,
                Some(true),
            ),
            (
                r#""C:\Apps\DayflowerTest\current\..\current\Dayflower.exe" --background"#,
                Some(true),
            ),
            (
                r"C:\Apps\DayflowerTest\current\Dayflower.exe --background",
                Some(true),
            ),
            (
                r#""C:\Apps\Dayflower\current\Dayflower.exe" --background"#,
                Some(false),
            ),
            (r"C:\Program Files\Dayflower.exe", Some(false)),
            (
                r#""C:\Apps\DayflowerTest\current\Dayflower.exe --background"#,
                None,
            ),
            (r#""""#, None),
            ("", None),
        ];
        for (command, want) in cases {
            assert_eq!(starts(command, exe), want, "{command}");
        }
        // A relative path is made absolute against the current folder, as .NET's GetFullPath does.
        let here = std::env::current_dir().unwrap().join("Dayflower.exe");
        assert_eq!(starts("Dayflower.exe --background", &here), Some(true));
    }

    #[test]
    fn switched_off_when_the_first_byte_is_odd() {
        assert!(!turned_off(None));
        assert!(!turned_off(Some(&[])));
        assert!(!turned_off(Some(&[2, 0, 0, 0])));
        assert!(turned_off(Some(&[3, 0, 0, 0])));
        assert!(turned_off(Some(&[1])));
    }

    #[test]
    fn the_run_entry_is_written_read_and_removed() {
        let scratch = Scratch::new();
        let (run, approved) = (scratch.path("Run"), scratch.path("Approved"));
        let keys = Keys {
            run: &run,
            approved: &approved,
        };
        let exe = Path::new(EXE);
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            Some(StartupState::Disabled)
        );

        add_run_entry_in(&keys, "DayflowerTest", exe).unwrap();
        assert_eq!(
            registry::text(&run, "DayflowerTest").unwrap().as_deref(),
            Some(r#""C:\Apps\DayflowerTest\current\Dayflower.exe" --background"#)
        );
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            Some(StartupState::Enabled)
        );
        assert_eq!(
            state_in(&keys, "DayflowerTest", Path::new(r"C:\Other\Dayflower.exe")),
            Some(StartupState::Disabled),
            "another copy's entry"
        );

        set_raw(
            &approved,
            "DayflowerTest",
            REG_BINARY,
            &[3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        );
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            Some(StartupState::DisabledByUser)
        );
        set_raw(
            &approved,
            "DayflowerTest",
            REG_BINARY,
            &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        );
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            Some(StartupState::Enabled)
        );
        set_raw(&approved, "DayflowerTest", REG_SZ, &[51, 0, 0, 0]);
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            Some(StartupState::Enabled),
            "only bytes count"
        );

        set_raw(
            &run,
            "DayflowerTest",
            REG_SZ,
            "\"C:\\Apps\0"
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>()
                .as_slice(),
        );
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            None,
            "a quote that isn't closed"
        );
        set_raw(&run, "DayflowerTest", REG_DWORD, &1u32.to_le_bytes());
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            Some(StartupState::Disabled),
            "not text"
        );

        registry::delete_value(&run, "DayflowerTest").unwrap();
        assert_eq!(
            state_in(&keys, "DayflowerTest", exe),
            Some(StartupState::Disabled)
        );
    }
}

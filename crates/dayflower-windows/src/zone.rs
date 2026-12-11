// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Parts of this file follow dotnet/runtime v10.0.14 (https://github.com/dotnet/runtime), Copyright (c) .NET
// Foundation and Contributors, under the MIT License; see THIRD-PARTY-NOTICES.md. They are the functions whose
// comments name a .NET source file.

//! The PC's own time zone, as the C# app gets it from .NET's `TimeZoneInfo.Local` on Windows: for now its IANA name.

use windows::Win32::Globalization::{U_ZERO_ERROR, ucal_getTimeZoneIDForWindowsID};
use windows::core::PCSTR;

/// The IANA name .NET gives a Windows time zone ID (`TimeZoneInfo.TryConvertWindowsIdToIanaId(id, out iana)`, in
/// TimeZoneInfo.FullGlobalizationData.cs, with pal_timeZoneInfo.c): "UTC" in any letter case is "Etc/UTC"; an ID
/// with a backslash, line feed or carriage return has none; otherwise Windows' ICU answers
/// (`ucal_getTimeZoneIDForWindowsID` with ICU's default region), read into .NET's 100 characters.
pub fn iana_id(windows_id: &str) -> Option<String> {
    if windows_id.eq_ignore_ascii_case("utc") {
        return Some("Etc/UTC".to_owned());
    }
    if windows_id.contains(['\\', '\n', '\r']) {
        return None;
    }
    let id: Vec<u16> = windows_id.encode_utf16().chain([0]).collect();
    let mut buffer = [0u16; 100];
    let mut status = U_ZERO_ERROR;
    // SAFETY: the ID is null-terminated (length -1), no region is passed, and the buffer is as long as given.
    let length = unsafe {
        ucal_getTimeZoneIDForWindowsID(
            id.as_ptr(),
            -1,
            PCSTR::null(),
            buffer.as_mut_ptr(),
            100,
            &mut status,
        )
    };
    // A warning (a full buffer without a closing null) still counts, as in .NET.
    let length = usize::try_from(length)
        .ok()
        .filter(|&n| n > 0 && status.0 <= 0)?;
    Some(String::from_utf16_lossy(
        &buffer[..length.min(buffer.len())],
    ))
}

/// C#'s `TimeZones.LocalId` for the zone .NET's `TimeZoneInfo.Local` names `id`: .NET counts an ID of "UTC" in any
/// letter case as an IANA name already (`HasIanaId`), so it stays as it is; another goes through [`iana_id`], and
/// "UTC" stands in when it has none (TimeZones.cs:13-16).
pub fn local_zone_id(id: &str) -> String {
    if id.eq_ignore_ascii_case("UTC") {
        return id.to_owned();
    }
    iana_id(id).unwrap_or_else(|| "UTC".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_ids_take_dotnets_iana_names() {
        assert_eq!(
            iana_id("W. Europe Standard Time").as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(
            iana_id("Pacific Standard Time").as_deref(),
            Some("America/Los_Angeles")
        );
        assert_eq!(iana_id("UTC").as_deref(), Some("Etc/UTC"));
        assert_eq!(iana_id("utc").as_deref(), Some("Etc/UTC"));
        // What .NET names the PC's zone when Windows can't say, and IDs ICU would read as separators.
        assert_eq!(iana_id("Local"), None);
        assert_eq!(iana_id(""), None);
        assert_eq!(iana_id("W. Europe Standard Time\\x"), None);
        assert_eq!(iana_id("W. Europe Standard Time\n"), None);
    }

    #[test]
    fn the_local_id_falls_back_to_utc() {
        assert_eq!(local_zone_id("W. Europe Standard Time"), "Europe/Berlin");
        // Windows' own key for UTC is "UTC", which .NET already counts as an IANA name.
        assert_eq!(local_zone_id("UTC"), "UTC");
        assert_eq!(local_zone_id("Local"), "UTC");
    }
}

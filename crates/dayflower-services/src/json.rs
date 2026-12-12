// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The app's own files as System.Text.Json writes and reads them (`tests/corpus/app-settings.json` and
//! `app-state.json` record .NET doing it): text escaped as its default encoder escapes it, moments as it writes a
//! `DateTimeOffset`, and files decoded as `File.ReadAllText` decodes them. Reading goes through `serde_json::Value`,
//! one field at a time, so each field takes exactly what .NET takes.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use jiff::ZonedDateTime;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{Offset, TimeZone};
use serde_json::Value;

/// A file .NET would refuse to read (it throws `JsonException`), so the app starts from its defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Unreadable;

/// `text` as a JSON string, quotes included, escaped as .NET's default `JavaScriptEncoder` escapes it: everything
/// outside printable ASCII, and the HTML-sensitive `"`, `&`, `'`, `+`, `<`, `>` and `` ` ``, as `\uXXXX` (upper-case,
/// UTF-16 units); `\b`, `\t`, `\n`, `\f`, `\r` and `\\` short.
pub(crate) fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '"' | '&' | '\'' | '+' | '<' | '>' | '`' => escaped(c, &mut out),
            ' '..='~' => out.push(c),
            _ => escaped(c, &mut out),
        }
    }
    out.push('"');
    out
}

fn escaped(c: char, out: &mut String) {
    let mut units = [0; 2];
    for unit in c.encode_utf16(&mut units) {
        // Writing to a String can't fail.
        let _ = write!(out, "\\u{unit:04X}");
    }
}

/// A moment as System.Text.Json writes a `DateTimeOffset`: "2026-11-06T09:05:12.3456789+01:00", the fraction cut to
/// .NET's 100-nanosecond ticks and its trailing zeros dropped (with the point when nothing is left), the offset always
/// written out.
pub(crate) fn moment(value: &ZonedDateTime) -> String {
    let clock = value.datetime();
    let mut text = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        clock.year(),
        clock.month(),
        clock.day(),
        clock.hour(),
        clock.minute(),
        clock.second()
    );
    let ticks = clock.subsec_nanosecond() / 100;
    if ticks > 0 {
        let fraction = format!("{ticks:07}");
        text.push('.');
        text.push_str(fraction.trim_end_matches('0'));
    }
    let seconds = value.offset().seconds();
    let size = seconds.unsigned_abs();
    let _ = write!(
        text,
        "{}{:02}:{:02}",
        if seconds < 0 { '-' } else { '+' },
        size / 3600,
        size / 60 % 60
    );
    text
}

/// A `DateTimeOffset` as System.Text.Json reads one: "yyyy-MM-ddTHH:mm", then optionally ":ss" and a fraction (any
/// number of digits, cut to ticks), then "Z" or an offset of "±HH" or "±HH:mm" up to 14 hours. The moment has to lie
/// in .NET's years 1 to 9999 in UTC, and here also before jiff's last moment (late on 30 December 9999; decided
/// 2026-12-07, docs/RUST-PORT.md section 8). Kept in its own offset.
///
/// A time without an offset, or a bare date, .NET reads on the PC's own clock; C# never writes one.
// Refused here, so the file reads as empty: "a time without its offset" (decided 2026-12-11, hand-edited files).
pub(crate) fn parse_moment(text: &str) -> Option<ZonedDateTime> {
    let bytes = text.as_bytes();
    let digits = |from: usize, count: usize| -> Option<i32> {
        let part = bytes.get(from..from + count)?;
        part.iter()
            .all(u8::is_ascii_digit)
            .then(|| part.iter().fold(0, |n, &b| n * 10 + i32::from(b - b'0')))
    };
    let at = |i: usize, c: u8| bytes.get(i) == Some(&c);
    if !(at(4, b'-') && at(7, b'-') && at(10, b'T') && at(13, b':')) {
        return None;
    }
    let (year, month, day) = (digits(0, 4)?, digits(5, 2)?, digits(8, 2)?);
    let (hour, minute) = (digits(11, 2)?, digits(14, 2)?);
    let mut i = 16;
    let mut second = 0;
    let mut nanos = 0;
    if at(i, b':') {
        second = digits(i + 1, 2)?;
        i += 3;
        if at(i, b'.') {
            i += 1;
            let start = i;
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            let mut ticks = text[start..i.min(start + 7)].to_owned();
            while ticks.len() < 7 {
                ticks.push('0');
            }
            nanos = ticks.parse::<i32>().ok()? * 100;
        }
    }
    let offset_seconds = match bytes.get(i) {
        Some(b'Z') if i + 1 == bytes.len() => 0,
        Some(&sign @ (b'+' | b'-')) => {
            let hours = digits(i + 1, 2)?;
            let minutes = match bytes.len() - i {
                3 => 0,
                6 if at(i + 3, b':') => digits(i + 4, 2)?,
                _ => return None,
            };
            if minutes > 59 || hours * 60 + minutes > 14 * 60 {
                return None;
            }
            let size = hours * 3600 + minutes * 60;
            if sign == b'-' { -size } else { size }
        }
        _ => return None,
    };
    if hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let date = Date::new(
        year.try_into().ok()?,
        month.try_into().ok()?,
        day.try_into().ok()?,
    )
    .ok()?;
    let clock = DateTime::from_parts(
        date,
        Time::new(
            hour.try_into().ok()?,
            minute.try_into().ok()?,
            second.try_into().ok()?,
            nanos,
        )
        .ok()?,
    );
    let offset = Offset::from_seconds(offset_seconds).ok()?;
    let moment = offset.to_timestamp(clock).ok()?;
    let utc = TimeZone::UTC.to_datetime(moment);
    if !(1..=9999).contains(&utc.year()) {
        return None;
    }
    Some(moment.to_zoned_datetime(TimeZone::fixed(offset)))
}

/// A whole number as `Utf8JsonReader.TryGetInt32` takes it: no fraction or exponent, within `i32`. `None` for a
/// negative zero ("-0", "-0.0" or "-0e0"), a form C# never writes, which reads as that setting's default: "a settings
/// value written in a form the C# app never writes (such as a whole number written "-0.0") reads as that setting's
/// default" (decided 2026-12-11, hand-edited files). serde_json reads the three as the same float, so they can't be
/// told apart; .NET reads "-0" as 0 and refuses the other two.
pub(crate) fn int32(value: &Value) -> Result<Option<i32>, Unreadable> {
    let Value::Number(n) = value else {
        return Err(Unreadable);
    };
    if let Some(n) = n.as_i64() {
        return i32::try_from(n).map(Some).map_err(|_| Unreadable);
    }
    match n.as_f64() {
        Some(f) if f == 0.0 && f.is_sign_negative() => Ok(None),
        _ => Err(Unreadable),
    }
}

pub(crate) fn boolean(value: &Value) -> Result<bool, Unreadable> {
    value.as_bool().ok_or(Unreadable)
}

/// A string, or `None` for JSON's `null`.
pub(crate) fn text(value: &Value) -> Result<Option<String>, Unreadable> {
    match value {
        Value::Null => Ok(None),
        Value::String(s) => Ok(Some(s.clone())),
        _ => Err(Unreadable),
    }
}

/// A file's text as `File.ReadAllText` decodes it: UTF-8 unless a byte-order mark says UTF-16, bytes that aren't
/// UTF-8 replaced with U+FFFD. `None` when there's no file (C# checks `File.Exists` first).
///
/// # Errors
///
/// Any other failure to read the file.
pub(crate) fn read_file(path: &Path) -> io::Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(decode(&bytes))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// UTF-32, which .NET also detects by its mark, isn't decoded: a little-endian file starts as UTF-16's mark and reads
// as UTF-16 with NULs between the letters, a big-endian one as UTF-8; either way broken JSON. A state file in "another
// text encoding" reads as empty, and "a settings.json in a text encoding the C# app never writes (UTF-32) reads as all
// the defaults" (decided 2026-12-11, hand-edited files).
fn decode(bytes: &[u8]) -> String {
    let utf16 = |little: bool| {
        let units = bytes[2..].as_chunks::<2>().0.iter().map(|&pair| {
            if little {
                u16::from_le_bytes(pair)
            } else {
                u16::from_be_bytes(pair)
            }
        });
        char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match bytes {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        [0xFF, 0xFE, ..] => utf16(true),
        [0xFE, 0xFF, ..] => utf16(false),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// Parses a whole file's JSON, as `JsonSerializer.Deserialize` does: one value and only white space around it.
pub(crate) fn parse(text: &str) -> Result<Value, Unreadable> {
    serde_json::from_str(text).map_err(|_| Unreadable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_negative_zero_reads_as_the_settings_default() {
        for zero in ["-0", "-0.0", "-0e0"] {
            assert_eq!(int32(&parse(zero).unwrap()), Ok(None), "{zero}");
        }
        assert_eq!(int32(&parse("0").unwrap()), Ok(Some(0)));
        assert_eq!(int32(&parse("0.5").unwrap()), Err(Unreadable));
        assert_eq!(int32(&parse("2147483648").unwrap()), Err(Unreadable));

        // Decided 2026-12-11 (hand-edited files): that setting's default, the others as written. C# refuses the
        // whole file for "-0.0" and reads "-0" as 0.
        let settings = crate::settings::AppSettings::from_json(
            r#"{"theme": "dark", "workdayStartHour": -0.0, "workdayEndHour": 17, "joinLeadMinutes": -0e0}"#,
        )
        .unwrap();
        let defaults = crate::settings::AppSettings::default();
        assert_eq!(settings.theme, crate::settings::Theme::Dark);
        assert_eq!(settings.workday_start_hour, defaults.workday_start_hour);
        assert_eq!(settings.workday_end_hour, 17);
        assert_eq!(settings.join_lead_minutes, defaults.join_lead_minutes);
    }

    #[test]
    fn a_file_is_decoded_as_read_all_text_decodes_it() {
        assert_eq!(decode(b"\xEF\xBB\xBF{}"), "{}");
        assert_eq!(decode(b"\xFF\xFE{\0}\0"), "{}");
        assert_eq!(decode(b"\xFE\xFF\0{\0}"), "{}");
        assert_eq!(decode(b"a\xFFb"), "a\u{FFFD}b");
    }
}

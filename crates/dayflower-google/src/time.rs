// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Google's dates and times, read and written as the C# provider does.
//!
//! Google writes times in RFC 3339. C# reads them with `DateTimeOffset.Parse`, which also takes many shapes Google
//! never sends; those are refused here (decided 2026-12-09), and what Google sends is read as C# reads it: lower-case
//! `t` and `z` and a space between date and time too, decimals turned into .NET's 100-nanosecond ticks as .NET does
//! it, and the moment in UTC between the years 1 and 9999.

use jiff::civil::{Date, DateTime};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::json::Unreadable;

/// "2026-11-06": `DateOnly.ParseExact(value, "yyyy-MM-dd")`.
pub(crate) fn parse_date(value: &str) -> Result<Date, Unreadable> {
    let unreadable = || {
        Unreadable(format!(
            "String '{value}' was not recognized as a valid DateOnly."
        ))
    };
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return Err(unreadable());
    }
    let year = number(&value[..4]).ok_or_else(unreadable)?;
    let month = small(&value[5..7]).ok_or_else(unreadable)?;
    let day = small(&value[8..]).ok_or_else(unreadable)?;
    if year == 0 {
        return Err(unreadable());
    }
    Date::new(year, month, day).map_err(|_| unreadable())
}

/// "2026-11-06T09:00:00.123+01:00": a moment in the offset it was written with.
pub(crate) fn parse_moment(value: &str) -> Result<ZonedDateTime, Unreadable> {
    let unreadable = || {
        Unreadable(format!(
            "The string '{value}' was not recognized as a valid DateTime."
        ))
    };
    // Every shape Google sends is ASCII, and the byte positions below assume it.
    if !value.is_ascii() {
        return Err(unreadable());
    }
    let date = parse_date(value.get(..10).ok_or_else(unreadable)?).map_err(|_| unreadable())?;
    let rest = &value[10..];
    let bytes = rest.as_bytes();
    if bytes.len() < 9
        || !matches!(bytes[0], b'T' | b't' | b' ')
        || bytes[3] != b':'
        || bytes[6] != b':'
    {
        return Err(unreadable());
    }
    let hour = small(&rest[1..3]).ok_or_else(unreadable)?;
    let minute = small(&rest[4..6]).ok_or_else(unreadable)?;
    let second = small(&rest[7..9]).ok_or_else(unreadable)?;
    let mut rest = &rest[9..];

    // .NET adds the decimals up as a binary fraction, a tenth smaller each time, and rounds the ticks it makes to the
    // nearest, halves to even (`DateTimeParse.ParseFraction`, then `Math.Round`). The same steps on the same doubles
    // give the same ticks.
    let mut ticks = 0_i64;
    if let Some(decimals) = rest.strip_prefix('.') {
        let count = decimals.bytes().take_while(u8::is_ascii_digit).count();
        if count == 0 {
            return Err(unreadable());
        }
        let (mut fraction, mut base) = (0.0_f64, 0.1_f64);
        for digit in decimals[..count].bytes() {
            fraction += f64::from(digit - b'0') * base;
            base *= 0.1;
        }
        // At most 10 million, so the conversion is exact.
        #[allow(clippy::cast_possible_truncation)]
        let rounded = (fraction * 10_000_000.0).round_ties_even() as i64;
        ticks = rounded;
        rest = &decimals[count..];
    }

    let offset_seconds = match rest.as_bytes() {
        [b'Z' | b'z'] => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
            let hours = i32::from(small(&rest[1..3]).ok_or_else(unreadable)?);
            let minutes = i32::from(small(&rest[4..6]).ok_or_else(unreadable)?);
            if minutes > 59 || hours * 60 + minutes > 14 * 60 {
                return Err(Unreadable(format!(
                    "The time zone offset of string '{value}' must be within plus or minus 14 hours."
                )));
            }
            let seconds = (hours * 60 + minutes) * 60;
            if *sign == b'-' { -seconds } else { seconds }
        }
        _ => return Err(unreadable()),
    };

    // Hour 24 and leap seconds are no times to .NET.
    let wall = DateTime::new(
        date.year(),
        date.month(),
        date.day(),
        hour,
        minute,
        second,
        0,
    )
    .map_err(|_| unreadable())?;
    let offset = Offset::from_seconds(offset_seconds).map_err(|_| unreadable())?;
    let outside = || {
        Unreadable(format!(
            "The UTC representation of the date '{value}' falls outside the year range 1-9999."
        ))
    };
    let moment = offset
        .to_timestamp(wall)
        .and_then(|t| t.checked_add(SignedDuration::from_nanos(ticks * 100)))
        .map_err(|_| outside())?;
    let utc_year = moment.to_zoned_datetime(TimeZone::UTC).year();
    if !(1..=9999).contains(&utc_year) {
        return Err(outside());
    }
    Ok(moment.to_zoned_datetime(TimeZone::fixed(offset)))
}

/// Four ASCII digits.
fn number(text: &str) -> Option<i16> {
    if text.bytes().all(|b| b.is_ascii_digit()) {
        text.parse().ok()
    } else {
        None
    }
}

/// Two ASCII digits.
fn small(text: &str) -> Option<i8> {
    number(text).and_then(|n| i8::try_from(n).ok())
}

/// "2026-11-06T09:00:00Z": a moment as C# sends a window's ends, in UTC to the second (`yyyy-MM-ddTHH:mm:ssZ`).
pub(crate) fn utc_seconds(moment: Timestamp) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// "2026-11-06T09:00:00+01:00": a moment as C# writes an event's time (`yyyy-MM-dd'T'HH:mm:sszzz`).
pub(crate) fn with_offset(moment: &ZonedDateTime) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(value: &str) -> Option<String> {
        parse_moment(value)
            .ok()
            .map(|m| format!("{} {}", m.timestamp(), m.offset()))
    }

    #[test]
    fn decimals_become_ticks_as_dotnet_makes_them() {
        // A binary sum rounded halves to even, not the decimal digits rounded half up.
        assert_eq!(
            read("2026-11-06T09:00:00.27564045Z").as_deref(),
            Some("2026-11-06T09:00:00.2756404Z +00")
        );
        assert_eq!(
            read("2026-11-06T09:00:00.12345665Z").as_deref(),
            Some("2026-11-06T09:00:00.1234567Z +00")
        );
        assert_eq!(
            read("2026-11-06T09:00:00.00000005Z").as_deref(),
            Some("2026-11-06T09:00:00.0000001Z +00")
        );
        assert_eq!(
            read("2026-11-06T09:00:00.000000049999Z").as_deref(),
            Some("2026-11-06T09:00:00Z +00")
        );
        assert_eq!(
            read("2026-11-06T09:00:00.99999995Z").as_deref(),
            Some("2026-11-06T09:00:01Z +00")
        );
        assert_eq!(
            read("2026-11-06T09:00:00.5-05:00").as_deref(),
            Some("2026-11-06T14:00:00.5Z -05")
        );
    }

    #[test]
    fn shapes_google_never_sends_are_refused() {
        for value in [
            "2026-11-06T09:00:00",
            "2026-11-06T09:00Z",
            "2026-11-06T09:00:00+0100",
            "2026-11-06T09:00:00+15:00",
            "2026-11-06T09:00:\u{20ac}0Z",
            "2026-11-06T09:00:0\u{e9}",
            "2026-11-06T24:00:00Z",
            "2026-12-31T23:59:60Z",
            "2026-11-06T09:00:00.Z",
            "9999-12-31T23:00:00-05:00",
            "0001-01-01T01:00:00+05:00",
            "0000-01-01T00:00:00Z",
        ] {
            assert_eq!(read(value), None, "{value}");
        }
        assert!(read("2026-11-06 09:00:00z").is_some());
        assert!(read("2026-11-06t09:00:00-00:00").is_some());
    }

    #[test]
    fn dates_are_exact() {
        assert!(parse_date("2026-11-06").is_ok());
        for value in [
            "2026-02-30",
            "2026-11-6",
            "2026-11-06T00:00:00",
            "0000-01-01",
            "+026-11-06",
        ] {
            assert!(parse_date(value).is_err(), "{value}");
        }
    }
}

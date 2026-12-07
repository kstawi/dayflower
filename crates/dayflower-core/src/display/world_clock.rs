// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The world clock in the side pane: other time zones compared with the user's own, daylight saving included.
//! Ported from `WorldClock`.

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// The time somewhere else: the wall-clock time there, how far ahead or behind it is, and on which day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WorldClockReading {
    pub time: DateTime,
    /// Their offset from UTC minus ours: positive when they're ahead.
    pub difference: SignedDuration,
    /// +1 when it's already tomorrow there, -1 when it's still yesterday.
    pub day_offset: i32,
}

/// The time in `zone` at `now`, compared with `home`.
pub fn read(now: Timestamp, zone: &TimeZone, home: &TimeZone) -> WorldClockReading {
    let (there, there_offset) = super::convert_time(now, zone);
    let (here, here_offset) = super::convert_time(now, home);
    WorldClockReading {
        time: there,
        difference: SignedDuration::from_secs(i64::from(
            there_offset.seconds() - here_offset.seconds(),
        )),
        day_offset: there.date().cmp(&here.date()) as i32,
    }
}

/// "+6h", "−6h" (with a minus sign, not a hyphen), "+5:30", or "Same time"; seconds are left out.
pub fn format_difference(difference: SignedDuration) -> String {
    if difference.is_zero() {
        return "Same time".to_owned();
    }
    let sign = if difference.is_positive() {
        "+"
    } else {
        "\u{2212}"
    };
    let seconds = difference.unsigned_abs().as_secs();
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    if minutes == 0 {
        format!("{sign}{hours}h")
    } else {
        format!("{sign}{hours}:{minutes:02}")
    }
}

/// "tomorrow", "yesterday", or `None` on the same day.
pub fn format_day(day_offset: i32) -> Option<&'static str> {
    match day_offset {
        1.. => Some("tomorrow"),
        ..0 => Some("yesterday"),
        0 => None,
    }
}

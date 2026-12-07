// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Converts the viewer's local days to UTC moments. Ported from `LocalDays`.

use jiff::civil::{Date, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp};

use super::DOTNET_FIRST;

/// Midnight at the start of `day` in `zone`, as a UTC moment.
///
/// Where clocks jump forward at midnight, midnight doesn't exist and the day starts an hour later, as in C#; where
/// that is skipped too (Pacific/Apia lost all of 30 December 2011), it starts when the clocks start again. A midnight
/// that happens twice is the later one, as .NET reads it as standard time. Moments before .NET's first (year 1) are
/// that first moment, as .NET clamps; past jiff's last moment (late on 30 December 9999), its last one.
pub fn start_utc(day: Date, zone: &TimeZone) -> Timestamp {
    let midnight = day.to_datetime(Time::midnight());
    let local = match zone.to_ambiguous_timestamp(midnight).offset() {
        AmbiguousOffset::Gap { .. } => midnight + SignedDuration::from_hours(1),
        _ => midnight,
    };
    let moment = match zone.to_ambiguous_timestamp(local).offset() {
        AmbiguousOffset::Unambiguous { offset } | AmbiguousOffset::Fold { after: offset, .. } => {
            offset.to_timestamp(local).ok()
        }
        // Still skipped: read with the offset after the gap, it is an instant before the change that ends the gap.
        AmbiguousOffset::Gap { after, .. } => after
            .to_timestamp(local)
            .ok()
            .and_then(|before_gap| zone.following(before_gap).next())
            .map(|change| change.timestamp()),
    };
    match moment {
        Some(moment) => moment.max(dotnet_first_utc()),
        None if local.year() > 0 => Timestamp::MAX,
        None => dotnet_first_utc(),
    }
}

pub(crate) fn dotnet_first_utc() -> Timestamp {
    TimeZone::UTC
        .to_timestamp(DOTNET_FIRST)
        .expect("year 1 is in jiff's range")
}

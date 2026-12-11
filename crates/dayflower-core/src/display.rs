// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Laying events out on screen: local days and spans, lanes, the time grid, merged duplicates, HTML text and the
//! world clock. Ported from `Dayflower.Core.Display`; each C# static class is a module of the same name. Also the
//! times and dates the views write (`time_text`), ported from the app's `Views/TimeText`.

pub mod cities;
pub mod duplicate_merger;
pub mod html_text;
pub mod lane_layout;
pub mod local_days;
mod local_span;
pub mod time_grid_layout;
pub mod time_text;
pub mod world_clock;

pub use local_span::{DayOutOfRange, LocalSpan};

use jiff::Timestamp;
use jiff::civil::{self, DateTime};
use jiff::tz::{Offset, TimeZone};

/// .NET's first wall-clock time, 00:00 on 1 January of year 1.
const DOTNET_FIRST: DateTime = civil::date(1, 1, 1).at(0, 0, 0, 0);

/// .NET's `TimeZoneInfo.ConvertTime(DateTimeOffset, zone)`: the wall-clock time and offset in `zone`. Before .NET's
/// first wall-clock time it gives that time with no offset, as .NET clamps.
fn convert_time(moment: Timestamp, zone: &TimeZone) -> (DateTime, Offset) {
    let offset = zone.to_offset(moment);
    let wall = offset.to_datetime(moment);
    if wall < DOTNET_FIRST {
        (DOTNET_FIRST, Offset::UTC)
    } else {
        (wall, offset)
    }
}

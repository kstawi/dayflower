// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Planning reminders, and spotting new invitations to announce. Ported from `Dayflower.Core.Reminders`; each C#
//! static class is a module of the same name.

pub mod invitation_watch;
pub mod reminder_planner;

use std::fmt;

use jiff::Timestamp;
use jiff::civil::{self, DateTime};
use jiff::tz::TimeZone;

/// A time outside the dates Dayflower handles: before the year 1, where C# throws `ArgumentOutOfRangeException`, or
/// past jiff's last moment (late on 30 December 9999), where C# gives a time Rust can't hold (docs/RUST-PORT.md,
/// section 8, 2026-12-07).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutOfRange {
    /// The occurrence key of the reminder, or the key of the invitation, that ran out of range.
    pub key: String,
}

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} falls outside the dates Dayflower handles", self.key)
    }
}

impl std::error::Error for OutOfRange {}

/// .NET's first wall-clock time, 00:00 on 1 January of year 1.
const DOTNET_FIRST: DateTime = civil::date(1, 1, 1).at(0, 0, 0, 0);

/// .NET's first moment, 00:00 UTC on 1 January of year 1.
fn dotnet_first_utc() -> Timestamp {
    TimeZone::UTC
        .to_timestamp(DOTNET_FIRST)
        .expect("year 1 is in jiff's range")
}

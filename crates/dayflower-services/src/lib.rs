// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The app's background work, step 6 of docs/RUST-PORT.md: what `src/Dayflower.App/Services` and
//! `src/Dayflower.App/Calendar` do in the C# app, without Windows. The services keep no timers and read no clock of
//! their own: the app calls them from its timers (reminders every 10 seconds, sync every 2 minutes) and they ask
//! [`platform::Platform`] for the time, so tests drive them with a stand-in clock.
//!
//! Their methods wait for the cache, the network and the window's dialogs, so the app calls them on a background
//! thread, never the window's. What they report back (a sync finished, an edit was saved, the side pane changed)
//! comes through callbacks given when they're made, on whatever thread did the work; the app passes it on to the
//! window.
//!
//! Times: a clock time becomes a moment only through [`platform::Platform::local_moment`] (C#'s reading of local
//! times, decided 2026-12-11), and a moment is shown as a clock time only through
//! [`platform::Platform::local_zone`] (Windows' own conversion).

pub mod accounts;
pub mod actions;
pub mod calendar_data;
pub mod edits;
pub mod invitations;
mod json;
pub mod platform;
pub mod reminders;
pub mod settings;
mod state;
pub mod sync;

#[cfg(test)]
mod tests;

use std::sync::Arc;

use dayflower_core::display::local_days;
use dayflower_core::providers::CalendarProvider;
use dayflower_core::security::SecretProtector;
use dayflower_core::storage::CalendarStore;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};

use platform::Platform;

/// What the services are made of, made once at start-up: C#'s `AppServices` without the logging, the HTTP client and
/// the sync, which the app owns.
pub struct AppServices {
    pub store: Arc<dyn CalendarStore>,
    pub providers: Vec<Arc<dyn CalendarProvider>>,
    pub protector: Arc<dyn SecretProtector>,
    pub platform: Arc<dyn Platform>,
}

impl AppServices {
    /// The provider with this ID, such as "google".
    pub(crate) fn provider(&self, id: &str) -> Option<&Arc<dyn CalendarProvider>> {
        self.providers.iter().find(|p| p.id() == id)
    }
}

/// The current moment in the PC's own offset, as C#'s `DateTimeOffset.Now`.
pub(crate) fn now(platform: &dyn Platform) -> ZonedDateTime {
    let now = platform.now();
    now.to_zoned_datetime(TimeZone::fixed(platform.local_zone().to_offset(now)))
}

/// The PC's clock now, as C#'s `DateTime.Now`.
pub(crate) fn clock(platform: &dyn Platform) -> DateTime {
    platform.local_zone().to_datetime(platform.now())
}

/// The start of `day` on the PC's clock, as C#'s `LocalDays.StartUtc(day, TimeZoneInfo.Local)`: midnight read as C#
/// reads a local time (skipped: an hour later; twice: the later one).
pub(crate) fn day_start(platform: &dyn Platform, day: Date) -> Timestamp {
    if (2..=9998).contains(&day.year()) {
        platform
            .local_moment(day.to_datetime(Time::midnight()))
            .map_or(Timestamp::MAX, |moment| moment.timestamp())
    } else {
        // At the ends of the dates there are, Core's own copy clamps as C# does.
        local_days::start_utc(day, &platform.local_zone())
    }
}

/// A clock time of the PC's as C#'s `new DateTimeOffset(DateTime)` reads it: as `local_moment`, except that a time
/// skipped by a clock change keeps its clock time at the offset before the change, the zone's standard offset that
/// .NET's `GetUtcOffset` gives for a skipped time. `None` past jiff's last moment (decided 2026-12-07).
pub(crate) fn local_reading(platform: &dyn Platform, clock: DateTime) -> Option<ZonedDateTime> {
    let moment = platform.local_moment(clock)?;
    if moment.datetime() == clock {
        return Some(moment);
    }
    Some(
        match platform.local_zone().to_ambiguous_timestamp(clock).offset() {
            AmbiguousOffset::Gap { before, .. } => before
                .to_timestamp(clock)
                .map_or(moment, |at| at.to_zoned_datetime(TimeZone::fixed(before))),
            _ => moment,
        },
    )
}

/// How dates and times read in notifications and the side pane, which depends on the user's language and regional
/// format. The app passes Core's version. The reminder scheduler calls it under its own locks, so it must not call back
/// into the services or wait on the window's thread.
pub trait Culture: Send + Sync {
    /// C#'s `TimeText.LongDate`: "Friday, 6 November", with the year when `day` isn't in `today`'s year.
    fn long_date(&self, day: Date, today: Date) -> String;

    /// C#'s `TimeText.TimeRange`: "09:00 – 10:00" or "9 AM – 10:30 AM".
    fn time_range(&self, start: DateTime, end: DateTime) -> String;

    /// The regional short time, as C#'s `DateTime.ToString("t", CultureInfo.CurrentCulture)`, for "Synced at …".
    fn short_time(&self, time: DateTime) -> String;
}

/// A colour, as the screens draw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// A calendar's or event's "#rrggbb" colour, or Google's blue for anything else, as C#'s
/// `CalendarItemViewModel.ParseColor`: after the "#", .NET's `NumberStyles.HexNumber` (white space either side, NULs at
/// the very end).
pub fn parse_color(hex: Option<&str>) -> Rgb {
    const WHITE: [char; 6] = ['\t', '\n', '\u{b}', '\u{c}', '\r', ' '];
    let parsed = hex
        .filter(|h| h.encode_utf16().count() == 7)
        .and_then(|h| h.strip_prefix('#'))
        .and_then(|digits| {
            let digits = digits.trim_start_matches(WHITE);
            let end = digits
                .find(|c: char| !c.is_ascii_hexdigit())
                .unwrap_or(digits.len());
            let tail = digits[end..].trim_start_matches(WHITE);
            (end > 0 && tail.chars().all(|c| c == '\0'))
                .then(|| u32::from_str_radix(&digits[..end], 16).ok())
                .flatten()
        });
    match parsed {
        Some(rgb) => Rgb {
            r: (rgb >> 16) as u8,
            g: (rgb >> 8) as u8,
            b: rgb as u8,
        },
        None => Rgb {
            r: 0x03,
            g: 0x9b,
            b: 0xe5,
        },
    }
}

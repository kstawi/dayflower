// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Editing events: the edit itself, repeat rules as the editor reads and writes them, and moving or splitting a
//! series. Ported from `Dayflower.Core.Editing`.
//!
//! Time zones come from IANA's data as jiff bundles it, not from Windows' as in the C# app (docs/RUST-PORT.md,
//! section 8, 2026-12-07); a zone jiff doesn't know is treated as no zone, as C# treats one Windows doesn't know.

use std::fmt;

use jiff::civil::{self, DateTime};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, ZonedDateTime};

use crate::model::{
    AttendeeResponse, CalendarEvent, EventKind, EventTime, EventVisibility, ReminderSettings,
    WorkspaceDetails,
};

mod recurrence_rule;
pub mod series_shift;
pub mod series_split;

pub use recurrence_rule::{
    DuplicatePart, RecurrenceRule, RepeatFrequency, UnwritableUntil, WeekOfMonth,
};

/// A guest in an edit: who, and whether they're optional.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GuestEdit {
    pub email: String,
    pub is_optional: bool,
}

/// A change to an event, or a new event. Only the properties that are set are sent, so an edit never overwrites
/// what the user didn't touch (such as a description with formatting Dayflower doesn't show).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventEdit {
    pub summary: Option<String>,
    pub location: Option<String>,
    pub description: Option<String>,
    /// Start and end are set together.
    pub start: Option<EventTime>,
    pub end: Option<EventTime>,
    /// iCalendar recurrence lines; an empty list makes the event stop repeating.
    pub recurrence: Option<Vec<String>>,
    /// The full guest list (not counting the user, who is kept as they are).
    pub guests: Option<Vec<GuestEdit>>,
    pub guests_can_modify: Option<bool>,
    pub guests_can_invite_others: Option<bool>,
    pub guests_can_see_other_guests: Option<bool>,
    /// True adds a Google Meet link, false removes it.
    pub meet: Option<bool>,
    pub reminders: Option<ReminderSettings>,
    /// An event colour ID, or an empty string for the calendar's colour.
    pub color_id: Option<String>,
    pub is_busy: Option<bool>,
    pub visibility: Option<EventVisibility>,
    /// For new events: an out of office, focus time or working location event instead of a normal one.
    pub kind: Option<EventKind>,
    pub workspace: Option<WorkspaceDetails>,
}

impl EventEdit {
    /// Whether nothing is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Whether the change is one guests get notified about: its title, place, description, time, repeat rule, guests
    /// or Meet link.
    pub fn affects_guests(&self) -> bool {
        self.summary.is_some()
            || self.location.is_some()
            || self.description.is_some()
            || self.start.is_some()
            || self.end.is_some()
            || self.recurrence.is_some()
            || self.guests.is_some()
            || self.meet.is_some()
    }
}

/// For an occurrence of a repeating event: which occurrences a change applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EditScope {
    ThisEvent,
    ThisAndFollowing,
    AllEvents,
}

/// The event a change is aimed at, as it was shown: a one-off event, an occurrence of a series (the series plus the
/// occurrence's original start), or a changed occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventTarget {
    pub event: CalendarEvent,
    pub original_start: Option<EventTime>,
    pub occurrence_start: EventTime,
    pub occurrence_end: EventTime,
}

impl EventTarget {
    pub fn calendar_id(&self) -> &str {
        &self.event.key.calendar_id
    }

    /// Whether the target is one occurrence of a repeating event, so a scope has to be chosen.
    pub fn is_repeating(&self) -> bool {
        self.event.is_series() || self.event.is_occurrence_override()
    }

    /// The series' ID for repeating events.
    pub fn series_id(&self) -> Option<&str> {
        if self.event.is_series() {
            Some(&self.event.key.event_id)
        } else {
            self.event.recurring_event_id.as_deref()
        }
    }
}

/// An answer to an invitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rsvp {
    pub response: AttendeeResponse,
    pub comment: Option<String>,
}

/// A date or time C# can't hold, where it throws: before 1 January of the year 1 or after 31 December 9999. Also a
/// time C# can hold past the last instant jiff can, late on 30 December 9999, which an `EventTime` can't hold (whether
/// that may differ from C# awaits the project owner's ruling).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfRange;

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The date falls outside the years Dayflower can hold")
    }
}

impl std::error::Error for OutOfRange {}

/// Whether `line` is an RRULE line, in any case (.NET's `OrdinalIgnoreCase`, which matches ASCII letters only with
/// ASCII ones).
fn is_rule(line: &str) -> bool {
    line.get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("RRULE:"))
}

/// The zone called `name`, if jiff's IANA database has it.
fn find_zone(name: Option<&str>) -> Option<TimeZone> {
    TimeZone::get(name?).ok()
}

/// The wall-clock time of `moment` in `zone`, kept within .NET's dates as `TimeZoneInfo.ConvertTime` keeps it, or in
/// the offset it was written with when there's no zone.
fn local(moment: &ZonedDateTime, zone: Option<&TimeZone>) -> DateTime {
    match zone {
        Some(zone) => shift_within_dotnet(
            TimeZone::UTC.to_datetime(moment.timestamp()),
            duration(zone.to_offset(moment.timestamp())),
        ),
        None => moment.datetime(),
    }
}

/// .NET's first and last `DateTime`. C# keeps a time it converts between zones within them, and throws where other
/// date arithmetic leaves them.
const DOTNET_MIN: DateTime = civil::datetime(1, 1, 1, 0, 0, 0, 0);
const DOTNET_MAX: DateTime = civil::datetime(9999, 12, 31, 23, 59, 59, 999_999_900);

/// `time` moved by `by` in civil time, kept within .NET's dates as C# keeps a time it converts between zones.
fn shift_within_dotnet(time: DateTime, by: SignedDuration) -> DateTime {
    time.checked_add(by)
        .unwrap_or(if by.is_negative() {
            DOTNET_MIN
        } else {
            DOTNET_MAX
        })
        .clamp(DOTNET_MIN, DOTNET_MAX)
}

fn duration(offset: Offset) -> SignedDuration {
    SignedDuration::from_secs(i64::from(offset.seconds()))
}

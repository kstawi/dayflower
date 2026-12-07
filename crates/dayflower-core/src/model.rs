// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Events, accounts and calendars as Dayflower sees them, whatever provider they came from. Ported from
//! `Dayflower.Core.Model`.

use std::fmt;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::text::equals_ignoring_case;

/// When an event starts or ends: a whole day, or a moment with the IANA time zone the event was created in when it's
/// known (needed to repeat it correctly across daylight saving changes).
///
/// Two moments are equal when they are the same instant, whatever offset they were written with, as .NET's
/// `DateTimeOffset` compares.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum EventTime {
    /// A whole day. An all-day end date is exclusive, as in iCalendar and Google Calendar.
    Day(Date),
    /// A moment in the fixed offset it was written with, and its IANA time zone such as "Europe/Warsaw" when known.
    At {
        moment: ZonedDateTime,
        zone: Option<String>,
    },
}

impl EventTime {
    pub fn all_day(date: Date) -> Self {
        Self::Day(date)
    }

    pub fn at(moment: ZonedDateTime, zone: Option<&str>) -> Self {
        Self::At {
            moment,
            zone: zone.map(str::to_owned),
        }
    }

    pub fn is_all_day(&self) -> bool {
        matches!(self, Self::Day(_))
    }

    /// The day of an all-day time.
    pub fn date(&self) -> Option<Date> {
        match self {
            Self::Day(date) => Some(*date),
            Self::At { .. } => None,
        }
    }

    /// The moment of a timed time.
    pub fn moment(&self) -> Option<&ZonedDateTime> {
        match self {
            Self::Day(_) => None,
            Self::At { moment, .. } => Some(moment),
        }
    }

    /// The IANA time zone of a timed time, when known.
    pub fn zone(&self) -> Option<&str> {
        match self {
            Self::Day(_) => None,
            Self::At { zone, .. } => zone.as_deref(),
        }
    }

    /// The earliest moment this time could mean anywhere in the world. A whole day starts at midnight in the viewer's
    /// time zone, up to 14 hours either side of midnight UTC, so for range queries all-day times are widened by
    /// 14 hours each way and filtered precisely later.
    pub fn earliest_utc(&self) -> Timestamp {
        match self {
            Self::Day(date) => hours_from_midnight_utc(*date, -14),
            Self::At { moment, .. } => moment.timestamp(),
        }
    }

    /// The latest moment this time could mean anywhere in the world; see [`Self::earliest_utc`].
    pub fn latest_utc(&self) -> Timestamp {
        match self {
            Self::Day(date) => hours_from_midnight_utc(*date, 14),
            Self::At { moment, .. } => moment.timestamp(),
        }
    }

    /// Identifies one occurrence of a repeating event: the date for all-day events, the UTC instant otherwise. Two
    /// times that mean the same occurrence give the same key, whatever offset they were written with.
    pub fn occurrence_key(&self) -> String {
        match self {
            Self::Day(date) => date.strftime("%Y-%m-%d").to_string(),
            Self::At { moment, .. } => moment
                .timestamp()
                .strftime("%Y-%m-%dT%H:%M:%SZ")
                .to_string(),
        }
    }
}

/// As the C# app writes it: "2026-11-06" for a day, "2026-11-06T09:00:00+01:00 [Europe/Warsaw]" for a moment.
impl fmt::Display for EventTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Day(date) => write!(f, "{}", date.strftime("%Y-%m-%d")),
            Self::At { moment, zone } => {
                write!(f, "{}", moment.strftime("%Y-%m-%dT%H:%M:%S%:z"))?;
                match zone {
                    Some(zone) => write!(f, " [{zone}]"),
                    None => Ok(()),
                }
            }
        }
    }
}

/// Midnight UTC of `date`, moved by `hours`. Past the instants jiff can hold (it ends late on 30 December 9999, a day
/// before .NET; docs/RUST-PORT.md, section 8), the first or last one it can.
fn hours_from_midnight_utc(date: Date, hours: i64) -> Timestamp {
    date.to_datetime(Time::midnight())
        .checked_add(SignedDuration::from_hours(hours))
        .and_then(|moment| TimeZone::UTC.to_timestamp(moment))
        .unwrap_or(if date.year() > 0 {
            Timestamp::MAX
        } else {
            Timestamp::MIN
        })
}

/// Identifies an event: which account, which calendar, and the provider's ID for it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EventKey {
    pub account_id: String,
    pub calendar_id: String,
    pub event_id: String,
}

impl EventKey {
    pub fn new(account_id: &str, calendar_id: &str, event_id: &str) -> Self {
        Self {
            account_id: account_id.to_owned(),
            calendar_id: calendar_id.to_owned(),
            event_id: event_id.to_owned(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EventStatus {
    #[default]
    Confirmed,
    Tentative,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EventKind {
    #[default]
    Default,
    OutOfOffice,
    FocusTime,
    WorkingLocation,
    Birthday,
    FromGmail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum EventVisibility {
    #[default]
    Default,
    Public,
    Private,
    Confidential,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AttendeeResponse {
    #[default]
    NeedsAction,
    Declined,
    Tentative,
    Accepted,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct EventPerson {
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub is_self: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Attendee {
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub response: AttendeeResponse,
    pub is_self: bool,
    pub is_organizer: bool,
    pub is_optional: bool,
    pub is_resource: bool,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReminderMethod {
    Popup,
    Email,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reminder {
    pub method: ReminderMethod,
    pub minutes_before: i32,
}

/// An event's reminders: either its calendar's default reminders, or its own list.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ReminderSettings {
    pub use_default: bool,
    pub overrides: Vec<Reminder>,
}

impl Default for ReminderSettings {
    fn default() -> Self {
        Self {
            use_default: true,
            overrides: Vec::new(),
        }
    }
}

/// One way to join a meeting, e.g. a video link or a dial-in number.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ConferenceEntryPoint {
    /// "video", "phone", "sip" or "more", as Google names them.
    pub kind: String,
    pub uri: String,
    pub label: Option<String>,
}

/// Meeting details a provider attached to the event (Google Meet, or Zoom and Teams through add-ons).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct ConferenceInfo {
    pub solution_name: Option<String>,
    pub entry_points: Vec<ConferenceEntryPoint>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AutoDeclineMode {
    #[default]
    None,
    NewInvitations,
    AllConflicting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WorkingLocationType {
    Home,
    Office,
    Custom,
}

/// The settings of Google Workspace's special event kinds.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct WorkspaceDetails {
    pub auto_decline: AutoDeclineMode,
    pub decline_message: Option<String>,
    pub location: Option<WorkingLocationType>,
    pub location_label: Option<String>,
}

/// A calendar event as Dayflower sees it, whatever provider it came from. A repeating event appears once, as its
/// series (`recurrence` set); changed or cancelled occurrences are separate events that point back to it with
/// `recurring_event_id` and `original_start`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CalendarEvent {
    pub key: EventKey,
    /// iCalendar UID. Copies of one meeting on different accounts share it.
    pub ical_uid: Option<String>,
    pub status: EventStatus,
    pub summary: Option<String>,
    pub location: Option<String>,
    /// Description as the provider stores it; Google uses limited HTML.
    pub description: Option<String>,
    pub start: EventTime,
    pub end: EventTime,
    /// iCalendar recurrence lines (RRULE, EXDATE, RDATE) for a series; empty otherwise.
    pub recurrence: Vec<String>,
    /// For a changed or cancelled occurrence: the ID of its series.
    pub recurring_event_id: Option<String>,
    /// For a changed or cancelled occurrence: when it would have started without the change.
    pub original_start: Option<EventTime>,
    pub organizer: Option<EventPerson>,
    pub attendees: Vec<Attendee>,
    pub reminders: ReminderSettings,
    pub conference: Option<ConferenceInfo>,
    /// Google Meet link Google adds to events with Meet conferencing.
    pub hangout_link: Option<String>,
    /// The event's own colour ID, if it overrides its calendar's colour.
    pub color_id: Option<String>,
    /// Whether the event blocks time (shows as busy).
    pub is_busy: bool,
    pub visibility: EventVisibility,
    pub kind: EventKind,
    /// Link to the event in the provider's web app.
    pub web_link: Option<String>,
    pub updated: Option<Timestamp>,
    /// Whether guests may change the event (Google's "Modify event" guest permission).
    pub guests_can_modify: bool,
    pub guests_can_invite_others: bool,
    pub guests_can_see_other_guests: bool,
    /// Out of office, focus time and working location details, for those kinds of event.
    pub workspace: Option<WorkspaceDetails>,
}

impl CalendarEvent {
    /// An event with the C# record's defaults for everything but its key and times.
    pub fn new(key: EventKey, start: EventTime, end: EventTime) -> Self {
        Self {
            key,
            ical_uid: None,
            status: EventStatus::Confirmed,
            summary: None,
            location: None,
            description: None,
            start,
            end,
            recurrence: Vec::new(),
            recurring_event_id: None,
            original_start: None,
            organizer: None,
            attendees: Vec::new(),
            reminders: ReminderSettings::default(),
            conference: None,
            hangout_link: None,
            color_id: None,
            is_busy: true,
            visibility: EventVisibility::Default,
            kind: EventKind::Default,
            web_link: None,
            updated: None,
            guests_can_modify: false,
            guests_can_invite_others: true,
            guests_can_see_other_guests: true,
            workspace: None,
        }
    }

    pub fn is_series(&self) -> bool {
        !self.recurrence.is_empty()
    }

    pub fn is_occurrence_override(&self) -> bool {
        self.recurring_event_id.is_some()
    }

    /// The signed-in user's own attendee entry, if they're invited.
    pub fn self_attendee(&self) -> Option<&Attendee> {
        self.attendees.iter().find(|a| a.is_self)
    }

    /// Whether the user organises the event (or it has no organiser, like most of their own events).
    pub fn is_mine(&self) -> bool {
        self.organizer.as_ref().is_none_or(|o| o.is_self)
            || self.self_attendee().is_some_and(|a| a.is_organizer)
    }

    /// Whether the user can change the event in a calendar where they have `access`: they need write access, and for
    /// someone else's invitation the organiser has to let guests modify it. The calendar itself can be the organiser
    /// of events on a shared calendar.
    pub fn can_edit(&self, access: CalendarAccess) -> bool {
        self.can_delete(access)
            || (access >= CalendarAccess::Writer
                && self.guests_can_modify
                && self.is_editable_kind())
    }

    /// Whether the user can delete the event outright: their own event, or one the calendar itself organises, in a
    /// calendar they can write to. Someone else's invitation is declined instead.
    pub fn can_delete(&self, access: CalendarAccess) -> bool {
        access >= CalendarAccess::Writer
            && self.is_editable_kind()
            && (self.is_mine()
                || self
                    .organizer
                    .as_ref()
                    .and_then(|o| o.email.as_deref())
                    .is_some_and(|email| equals_ignoring_case(email, &self.key.calendar_id)))
    }

    /// Birthdays and events Gmail made from emails are managed by Google, not edited directly.
    fn is_editable_kind(&self) -> bool {
        !matches!(self.kind, EventKind::Birthday | EventKind::FromGmail)
    }

    /// Whether the user is a guest who can answer the invitation.
    pub fn can_respond(&self) -> bool {
        self.self_attendee().is_some_and(|a| !a.is_organizer)
            && self.status != EventStatus::Cancelled
    }

    /// The other people invited, leaving out the user and rooms.
    pub fn other_guests(&self) -> impl Iterator<Item = &Attendee> {
        self.attendees
            .iter()
            .filter(|a| !a.is_self && !a.is_resource)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum AccountState {
    #[default]
    Ok,
    /// The provider no longer accepts the saved sign-in; the user has to sign in again.
    NeedsSignIn,
}

/// A signed-in account, e.g. one Google account.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AccountRecord {
    /// Stable ID: provider plus the provider's user ID, e.g. "google:1234567890".
    pub id: String,
    pub provider_id: String,
    pub email: String,
    pub display_name: Option<String>,
    pub sort_order: i32,
    pub state: AccountState,
    pub last_synced_utc: Option<Timestamp>,
}

/// What the user may do in a calendar, from least to most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CalendarAccess {
    FreeBusyReader,
    Reader,
    Writer,
    Owner,
}

/// One calendar in an account's calendar list.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CalendarRecord {
    pub account_id: String,
    pub id: String,
    pub name: String,
    pub time_zone: Option<String>,
    pub background_color: Option<String>,
    pub foreground_color: Option<String>,
    pub access: CalendarAccess,
    pub is_primary: bool,
    pub is_visible: bool,
    pub default_reminders: Vec<Reminder>,
}

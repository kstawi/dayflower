// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Which invitations to announce after a sync: ones waiting for an answer that weren't waiting before. Invitations
//! already there when an account is first seen are only remembered, so adding an account doesn't bring a flood.
//! Ported from `InvitationWatch`.

use std::collections::HashSet;

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan, ZonedDateTime};

use super::OutOfRange;
use crate::display::local_days::dotnet_first_utc;
use crate::model::{AttendeeResponse, CalendarEvent, EventKind};
use crate::recurrence::resolve;

/// A stable key for an event's copy in one calendar. The app saves it, so its text matches C#'s.
pub fn key(event: &CalendarEvent) -> String {
    let key = &event.key;
    format!("{}|{}|{}", key.account_id, key.calendar_id, key.event_id)
}

/// Whether `event` is an invitation the user hasn't answered, for something still to come at `now`: a one-off event
/// that hasn't ended, or a repeating one with occurrences in the year ahead. Changed occurrences of a series aren't
/// announced on their own.
///
/// # Errors
///
/// [`OutOfRange`] for a series when a year after `now` is past the year 9999, on `now`'s clock or in UTC, where C#
/// throws. Past jiff's last moment, the year ahead ends there instead.
pub fn is_open(event: &CalendarEvent, now: &ZonedDateTime) -> Result<bool, OutOfRange> {
    let unanswered = event.can_respond()
        && event
            .self_attendee()
            .is_some_and(|a| a.response == AttendeeResponse::NeedsAction)
        && event.kind == EventKind::Default
        && !event.is_occurrence_override();
    if !unanswered {
        return Ok(false);
    }
    if !event.is_series() {
        return Ok(event.end.latest_utc() > now.timestamp());
    }

    // As C#'s DateTimeOffset.AddYears: a year on the clock in now's own offset, whatever zone now is in, which like
    // its UTC reading must stay in the year 9999 (C# throws otherwise).
    let year_later_utc = now
        .datetime()
        .checked_add(1.year())
        .and_then(|clock| {
            clock.checked_sub(SignedDuration::from_secs(now.offset().seconds().into()))
        })
        .map_err(|_| OutOfRange { key: key(event) })?;
    // Past jiff's last moment, the year ahead ends there, as search's ranges do.
    let year_later = TimeZone::UTC
        .to_timestamp(year_later_utc)
        .unwrap_or(Timestamp::MAX);
    // The resolver leaves out a series whose rule can't be read, so it isn't announced.
    let ahead = resolve(
        std::slice::from_ref(event),
        now.timestamp(),
        year_later,
        |_, _| {},
    );
    Ok(!ahead.is_empty())
}

/// The new invitations to announce among `events` (those of the user's own primary calendars), once per meeting
/// (copies on several accounts share an iCalendar UID), by start.
///
/// `known` holds the invitations already seen and becomes the ones open now. Only accounts in `seeded_accounts`, whose
/// invitations have been looked at before, announce; afterwards it holds `synced_accounts`, the accounts synced at
/// least once, so their invitations are all in the cache. (C#'s comment says they are added; the code replaces them.)
///
/// # Errors
///
/// [`OutOfRange`] where [`is_open`] gives it, or where C# throws sorting two or more to announce, one of them a whole
/// day from the year 1. `known` and `seeded_accounts` are left as they were.
pub fn find_new<'a>(
    events: impl IntoIterator<Item = &'a CalendarEvent>,
    now: &ZonedDateTime,
    known: &mut HashSet<String>,
    seeded_accounts: &mut HashSet<String>,
    synced_accounts: &[String],
) -> Result<Vec<&'a CalendarEvent>, OutOfRange> {
    let mut open = Vec::new();
    for event in events {
        if is_open(event, now)? {
            open.push(event);
        }
    }

    let mut meetings = HashSet::new();
    let mut announce: Vec<&'a CalendarEvent> = open
        .iter()
        .copied()
        .filter(|e| seeded_accounts.contains(&e.key.account_id) && !known.contains(&key(e)))
        .filter(|e| meetings.insert(e.ical_uid.clone().unwrap_or_else(|| key(e))))
        .collect();
    // LINQ's OrderBy reads the starts only when there are two or more, and C#'s throws before the year 1.
    if announce.len() > 1
        && let Some(e) = announce
            .iter()
            .find(|e| e.start.earliest_utc() < dotnet_first_utc())
    {
        return Err(OutOfRange { key: key(e) });
    }
    // Stable, as LINQ's OrderBy is.
    announce.sort_by_key(|e| e.start.earliest_utc());

    // An answered invitation is forgotten, so it's announced again if the organiser asks again.
    known.clear();
    known.extend(open.iter().map(|e| key(e)));
    seeded_accounts.clear();
    seeded_accounts.extend(synced_accounts.iter().cloned());
    Ok(announce)
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Works out when to notify, the way Google Calendar does: each event's own pop-up reminders, or its calendar's
//! default ones when the event uses defaults. Email reminders are Google's job. Declined events don't remind. Ported
//! from `ReminderPlanner`.

use std::collections::{HashMap, HashSet};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use super::OutOfRange;
use crate::display::DOTNET_FIRST;
use crate::display::duplicate_merger::MergedOccurrence;
use crate::display::local_days;
use crate::display::local_days::dotnet_first_utc;
use crate::model::{
    AttendeeResponse, CalendarEvent, EventStatus, EventTime, Reminder, ReminderMethod,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReminderKind {
    /// One of the event's reminders, e.g. 10 minutes before.
    Reminder,
    /// The extra alert when a meeting starts.
    StartingNow,
}

/// A notification due at `fire_at` for one occurrence of an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedReminder {
    /// Unique per occurrence and reminder, so each is shown once. The app saves it, so its text matches C#'s.
    pub key: String,
    /// The same for every reminder of one occurrence.
    pub occurrence_key: String,
    /// The occurrence's index in what [`plan`] was given.
    pub occurrence: usize,
    /// In the offset C# gives it, which the app saves: the start's own offset, or UTC for an all-day event.
    pub fire_at: ZonedDateTime,
    pub minutes_before: i32,
    pub kind: ReminderKind,
    /// When the occurrence ends; reminders aren't shown after that. In the end's own offset, or UTC for a whole day.
    pub event_end: ZonedDateTime,
}

/// The reminders of `occurrences`, by the time they fire (occurrences' order for equal times).
///
/// `calendar_defaults` gives a calendar's default reminders, by account and calendar ID; `is_meeting` whether an
/// occurrence has a meeting to join, for the "starting now" alert that `starting_now_alert` turns on. All-day events
/// start at midnight in `zone`.
///
/// # Errors
///
/// [`OutOfRange`] when a reminder would fire before the year 1, as C# throws, or when its time, its event's end or its
/// event's all-day start is past jiff's last moment (decided 2026-12-07). Nothing is planned then, as in C#.
pub fn plan<'a, 'd>(
    occurrences: &[MergedOccurrence<'a>],
    calendar_defaults: impl Fn(&str, &str) -> &'d [Reminder],
    is_meeting: impl Fn(&MergedOccurrence<'a>) -> bool,
    starting_now_alert: bool,
    zone: &TimeZone,
) -> Result<Vec<PlannedReminder>, OutOfRange> {
    let mut result = Vec::new();
    for (index, occurrence) in occurrences.iter().enumerate() {
        let primary = occurrence.primary();
        if primary.event.status == EventStatus::Cancelled
            || response(primary.event) == Some(AttendeeResponse::Declined)
        {
            continue;
        }

        // None past jiff's last moment: an error once the occurrence has a reminder to plan (decided 2026-12-07).
        let start = starts_at(&primary.start, zone);
        let end = starts_at(&primary.end, zone);
        let occurrence_key = occurrence_key(occurrence);
        // A moved occurrence reminds again at its new time; unmoved ones keep their old keys.
        let key = match &primary.original_start {
            Some(original) if original.occurrence_key() != primary.start.occurrence_key() => {
                format!("{occurrence_key}|{}", primary.start.occurrence_key())
            }
            _ => occurrence_key.clone(),
        };

        // Every copy's reminders count (a meeting on two accounts may have different ones), once each.
        let mut minutes: Vec<i32> = Vec::new();
        for copy in occurrence
            .copies()
            .iter()
            .filter(|c| response(c.event) != Some(AttendeeResponse::Declined))
        {
            for m in popup_minutes(copy.event, &calendar_defaults) {
                if !minutes.contains(&m) {
                    minutes.push(m);
                }
            }
        }

        let out_of_range = || OutOfRange {
            key: occurrence_key.clone(),
        };
        let mut add =
            |key: String, minutes_before: i32, kind: ReminderKind| -> Result<(), OutOfRange> {
                result.push(PlannedReminder {
                    key,
                    occurrence_key: occurrence_key.clone(),
                    occurrence: index,
                    fire_at: start
                        .as_ref()
                        .and_then(|s| minutes_earlier(s, minutes_before))
                        .ok_or_else(out_of_range)?,
                    minutes_before,
                    kind,
                    event_end: end.clone().ok_or_else(out_of_range)?,
                });
                Ok(())
            };
        for &m in &minutes {
            add(format!("{key}@{m}"), m, ReminderKind::Reminder)?;
        }

        if starting_now_alert
            && !primary.start.is_all_day()
            && is_meeting(occurrence)
            && !minutes.contains(&0)
        {
            add(format!("{key}@start"), 0, ReminderKind::StartingNow)?;
        }
    }

    // Stable, as LINQ's OrderBy is.
    result.sort_by_key(|r| r.fire_at.timestamp());
    Ok(result)
}

/// The reminders to show at `now`: due, not in `shown` yet, and for an event that hasn't ended. Reminders missed while
/// the PC was asleep or the app wasn't running are caught up, but only the latest one per occurrence is shown (the
/// first given of equal times), in the order they fire.
pub fn due<'p>(
    plan: impl IntoIterator<Item = &'p PlannedReminder>,
    shown: &HashSet<String>,
    now: Timestamp,
) -> Vec<&'p PlannedReminder> {
    let mut latest: Vec<&'p PlannedReminder> = Vec::new();
    let mut group_of: HashMap<&str, usize> = HashMap::new();
    for reminder in plan.into_iter().filter(|r| {
        r.fire_at.timestamp() <= now && r.event_end.timestamp() > now && !shown.contains(&r.key)
    }) {
        match group_of.get(reminder.occurrence_key.as_str()) {
            Some(&group) if reminder.fire_at > latest[group].fire_at => latest[group] = reminder,
            Some(_) => {}
            None => {
                group_of.insert(&reminder.occurrence_key, latest.len());
                latest.push(reminder);
            }
        }
    }

    latest.sort_by_key(|r| r.fire_at.timestamp());
    latest
}

/// Identifies one occurrence across syncs and restarts. The app saves it, so its text matches C#'s.
pub fn occurrence_key(occurrence: &MergedOccurrence<'_>) -> String {
    let o = occurrence.primary();
    let key = &o.event.key;
    let id = o.event.recurring_event_id.as_ref().unwrap_or(&key.event_id);
    format!(
        "{}|{}|{id}|{}",
        key.account_id,
        key.calendar_id,
        o.original_start
            .as_ref()
            .unwrap_or(&o.start)
            .occurrence_key()
    )
}

fn response(event: &CalendarEvent) -> Option<AttendeeResponse> {
    event.self_attendee().map(|a| a.response)
}

fn popup_minutes<'d>(
    event: &CalendarEvent,
    calendar_defaults: impl Fn(&str, &str) -> &'d [Reminder],
) -> Vec<i32> {
    let reminders = if event.reminders.use_default {
        // Google keeps separate defaults for all-day events, and the API doesn't expose them.
        if event.start.is_all_day() {
            &[][..]
        } else {
            calendar_defaults(&event.key.account_id, &event.key.calendar_id)
        }
    } else {
        &event.reminders.overrides[..]
    };
    reminders
        .iter()
        .filter(|r| r.method == ReminderMethod::Popup && r.minutes_before >= 0)
        .map(|r| r.minutes_before)
        .collect()
}

/// When `time` starts: the moment in its own fixed offset (as a `DateTimeOffset`, so a reminder before it keeps that
/// offset), or for a whole day local midnight in `zone`, in UTC as C# has it (a reminder "15 hours before" is 9:00 the
/// day before). None past jiff's last moment.
fn starts_at(time: &EventTime, zone: &TimeZone) -> Option<ZonedDateTime> {
    match time {
        EventTime::At { moment, .. } => {
            Some(moment.with_time_zone(TimeZone::fixed(moment.offset())))
        }
        EventTime::Day(day) => {
            let midnight = local_days::start_utc(*day, zone);
            // start_utc gives jiff's last moment for any midnight past it; a real midnight is never that instant.
            (midnight != Timestamp::MAX).then(|| midnight.to_zoned_datetime(TimeZone::UTC))
        }
    }
}

/// `start` moved back `minutes`, as .NET's `DateTimeOffset.AddMinutes(-minutes)`: on the clock in start's own offset,
/// which like the instant must stay in the year 1 or later (C# throws otherwise).
fn minutes_earlier(start: &ZonedDateTime, minutes: i32) -> Option<ZonedDateTime> {
    let moment = start
        .checked_sub(SignedDuration::from_mins(i64::from(minutes)))
        .ok()?;
    (moment.datetime() >= DOTNET_FIRST && moment.timestamp() >= dotnet_first_utc())
        .then_some(moment)
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Google Calendar API resources read into the model: `GoogleEventMapper` and `GoogleCalendarMapper` in C#. Each
//! field is read in C#'s order with its accessors, so what C# throws on, an error is here, and for the same reason.

use dayflower_core::model::{
    Attendee, AttendeeResponse, AutoDeclineMode, CalendarAccess, CalendarEvent, CalendarRecord,
    ConferenceEntryPoint, ConferenceInfo, EventKey, EventKind, EventPerson, EventStatus, EventTime,
    EventVisibility, Reminder, ReminderMethod, ReminderSettings, WorkingLocationType,
    WorkspaceDetails,
};

use crate::json::{Kind, Unreadable, Value};
use crate::time::{parse_date, parse_moment};

/// An event resource.
pub(crate) fn map_event(
    e: &Value<'_>,
    account_id: &str,
    calendar_id: &str,
) -> Result<CalendarEvent, Unreadable> {
    let original_start = read_time(e, "originalStartTime")?;

    // A cancelled occurrence of a series may come back with nothing but its ID, series and original start.
    let start = match read_time(e, "start")?.or_else(|| original_start.clone()) {
        Some(start) => start,
        None => {
            let id = e.str("id")?.unwrap_or_default();
            return Err(Unreadable(format!("Event {id} has no start.")));
        }
    };
    let end = read_time(e, "end")?.unwrap_or_else(|| start.clone());
    let id = e
        .str("id")?
        .ok_or_else(|| Unreadable("Event without an ID.".to_owned()))?;

    let mut event = CalendarEvent::new(EventKey::new(account_id, calendar_id, &id), start, end);
    event.ical_uid = e.str("iCalUID")?;
    event.status = match e.str("status")?.as_deref() {
        Some("tentative") => EventStatus::Tentative,
        Some("cancelled") => EventStatus::Cancelled,
        _ => EventStatus::Confirmed,
    };
    event.summary = e.str("summary")?;
    event.location = e.str("location")?;
    event.description = e.str("description")?;
    event.recurrence = match e.get("recurrence")? {
        Some(lines) if lines.is_array() => {
            let mut kept = Vec::new();
            for line in lines.items()? {
                // C#'s string.IsNullOrWhiteSpace; a null line is dropped.
                if let Some(line) = line
                    .string()?
                    .filter(|l| !l.chars().all(char::is_whitespace))
                {
                    kept.push(line);
                }
            }
            kept
        }
        _ => Vec::new(),
    };
    event.recurring_event_id = e.str("recurringEventId")?;
    event.original_start = original_start;
    event.organizer = match e.get("organizer")? {
        Some(o) => Some(EventPerson {
            email: o.str("email")?,
            display_name: o.str("displayName")?,
            is_self: o.flag("self")?,
        }),
        None => None,
    };
    event.attendees = match e.get("attendees")? {
        Some(list) if list.is_array() => list
            .items()?
            .iter()
            .map(map_attendee)
            .collect::<Result<_, _>>()?,
        _ => Vec::new(),
    };
    event.reminders = map_reminders(e)?;
    event.conference = map_conference(e)?;
    event.hangout_link = e.str("hangoutLink")?;
    event.color_id = e.str("colorId")?;
    event.is_busy = e.str("transparency")?.as_deref() != Some("transparent");
    event.visibility = match e.str("visibility")?.as_deref() {
        Some("public") => EventVisibility::Public,
        Some("private") => EventVisibility::Private,
        Some("confidential") => EventVisibility::Confidential,
        _ => EventVisibility::Default,
    };
    event.kind = match e.str("eventType")?.as_deref() {
        Some("outOfOffice") => EventKind::OutOfOffice,
        Some("focusTime") => EventKind::FocusTime,
        Some("workingLocation") => EventKind::WorkingLocation,
        Some("birthday") => EventKind::Birthday,
        Some("fromGmail") => EventKind::FromGmail,
        _ => EventKind::Default,
    };
    event.web_link = e.str("htmlLink")?;
    event.updated = match e.str("updated")? {
        Some(updated) => Some(parse_moment(&updated)?.timestamp()),
        None => None,
    };
    event.guests_can_modify = e.flag("guestsCanModify")?;
    event.guests_can_invite_others = !is_false(e.get("guestsCanInviteOthers")?);
    event.guests_can_see_other_guests = !is_false(e.get("guestsCanSeeOtherGuests")?);
    event.workspace = map_workspace(e)?;
    Ok(event)
}

fn is_false(value: Option<&Value<'_>>) -> bool {
    matches!(
        value,
        Some(Value {
            kind: Kind::False,
            ..
        })
    )
}

fn map_workspace(e: &Value<'_>) -> Result<Option<WorkspaceDetails>, Unreadable> {
    let declining = match e.get("outOfOfficeProperties")? {
        Some(properties) => Some(properties),
        None => e.get("focusTimeProperties")?,
    };
    if let Some(properties) = declining {
        return Ok(Some(WorkspaceDetails {
            auto_decline: match properties.str("autoDeclineMode")?.as_deref() {
                Some("declineAllConflictingInvitations") => AutoDeclineMode::AllConflicting,
                Some("declineOnlyNewConflictingInvitations") => AutoDeclineMode::NewInvitations,
                _ => AutoDeclineMode::None,
            },
            decline_message: properties.str("declineMessage")?,
            ..WorkspaceDetails::default()
        }));
    }

    let Some(working) = e.get("workingLocationProperties")? else {
        return Ok(None);
    };
    let place = |kind: WorkingLocationType, name: &str| -> Result<WorkspaceDetails, Unreadable> {
        Ok(WorkspaceDetails {
            location: Some(kind),
            location_label: match working.get(name)? {
                Some(details) => details.str("label")?,
                None => None,
            },
            ..WorkspaceDetails::default()
        })
    };
    Ok(Some(match working.str("type")?.as_deref() {
        Some("officeLocation") => place(WorkingLocationType::Office, "officeLocation")?,
        Some("customLocation") => place(WorkingLocationType::Custom, "customLocation")?,
        _ => WorkspaceDetails {
            location: Some(WorkingLocationType::Home),
            ..WorkspaceDetails::default()
        },
    }))
}

fn map_attendee(a: &Value<'_>) -> Result<Attendee, Unreadable> {
    Ok(Attendee {
        email: a.str("email")?,
        display_name: a.str("displayName")?,
        response: match a.str("responseStatus")?.as_deref() {
            Some("accepted") => AttendeeResponse::Accepted,
            Some("declined") => AttendeeResponse::Declined,
            Some("tentative") => AttendeeResponse::Tentative,
            _ => AttendeeResponse::NeedsAction,
        },
        is_self: a.flag("self")?,
        is_organizer: a.flag("organizer")?,
        is_optional: a.flag("optional")?,
        is_resource: a.flag("resource")?,
        comment: a.str("comment")?,
    })
}

fn map_reminders(e: &Value<'_>) -> Result<ReminderSettings, Unreadable> {
    let Some(r) = e.get("reminders")? else {
        return Ok(ReminderSettings::default());
    };
    let overrides = match r.get("overrides")? {
        Some(list) if list.is_array() => list
            .items()?
            .iter()
            .map(map_reminder)
            .collect::<Result<_, _>>()?,
        _ => Vec::new(),
    };
    Ok(ReminderSettings {
        use_default: r.flag("useDefault")?,
        overrides,
    })
}

/// One reminder, of an event or of a calendar's defaults.
pub(crate) fn map_reminder(r: &Value<'_>) -> Result<Reminder, Unreadable> {
    Ok(Reminder {
        method: if r.str("method")?.as_deref() == Some("email") {
            ReminderMethod::Email
        } else {
            ReminderMethod::Popup
        },
        minutes_before: match r.get("minutes")? {
            Some(minutes) => minutes.int32()?,
            None => 0,
        },
    })
}

fn map_conference(e: &Value<'_>) -> Result<Option<ConferenceInfo>, Unreadable> {
    let Some(c) = e.get("conferenceData")? else {
        return Ok(None);
    };
    let solution_name = match c.get("conferenceSolution")? {
        Some(solution) => solution.str("name")?,
        None => None,
    };
    let mut entry_points = Vec::new();
    if let Some(points) = c.get("entryPoints")?.filter(|p| p.is_array()) {
        for point in points.items()? {
            if let Some(uri) = point.str("uri")? {
                entry_points.push(ConferenceEntryPoint {
                    kind: point
                        .str("entryPointType")?
                        .unwrap_or_else(|| "more".to_owned()),
                    uri,
                    label: point.str("label")?,
                });
            }
        }
    }
    Ok(Some(ConferenceInfo {
        solution_name,
        entry_points,
    }))
}

fn read_time(e: &Value<'_>, property: &str) -> Result<Option<EventTime>, Unreadable> {
    let Some(t) = e.get(property)?.filter(|t| t.is_object()) else {
        return Ok(None);
    };
    if let Some(date) = t.str("date")? {
        return Ok(Some(EventTime::all_day(parse_date(&date)?)));
    }
    match t.str("dateTime")? {
        Some(moment) => Ok(Some(EventTime::at(
            parse_moment(&moment)?,
            t.str("timeZone")?.as_deref(),
        ))),
        None => Ok(None),
    }
}

/// Whether a calendarList entry should be dropped: deleted, or hidden from the user's calendar list.
pub(crate) fn is_removed_calendar(entry: &Value<'_>) -> Result<bool, Unreadable> {
    Ok(entry.flag("deleted")? || entry.flag("hidden")?)
}

/// A calendarList entry.
pub(crate) fn map_calendar(
    entry: &Value<'_>,
    account_id: &str,
) -> Result<CalendarRecord, Unreadable> {
    let id = entry
        .str("id")?
        .ok_or_else(|| Unreadable("Calendar without an ID.".to_owned()))?;
    let name = match entry.str("summaryOverride")? {
        Some(name) => name,
        None => entry.str("summary")?.unwrap_or_else(|| id.clone()),
    };
    Ok(CalendarRecord {
        account_id: account_id.to_owned(),
        name,
        time_zone: entry.str("timeZone")?,
        background_color: entry.str("backgroundColor")?,
        foreground_color: entry.str("foregroundColor")?,
        access: match entry.str("accessRole")?.as_deref() {
            Some("owner") => CalendarAccess::Owner,
            Some("writer") => CalendarAccess::Writer,
            Some("freeBusyReader") => CalendarAccess::FreeBusyReader,
            _ => CalendarAccess::Reader,
        },
        is_primary: entry.flag("primary")?,
        is_visible: entry.flag("selected")?,
        default_reminders: match entry.get("defaultReminders")? {
            Some(list) if list.is_array() => list
                .items()?
                .iter()
                .map(map_reminder)
                .collect::<Result<_, _>>()?,
            _ => Vec::new(),
        },
        id,
    })
}

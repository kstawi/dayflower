// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! An `EventEdit` as the JSON body of a Google Calendar insert or patch: `GoogleEventWriter` in C#. Properties are
//! set in C#'s order, which is the order they're sent in.

use dayflower_core::editing::{EventEdit, GuestEdit};
use dayflower_core::model::{
    AutoDeclineMode, EventKind, EventTime, EventVisibility, ReminderMethod, WorkingLocationType,
    WorkspaceDetails,
};
use dayflower_core::text::equals_ignoring_case;

use crate::json::{Node, Object, Unreadable, Value, copy, copy_object};
use crate::time::with_offset;

/// Fields of an event resource Google sets itself, dropped when an event is copied into a new one.
const SERVER_FIELDS: [&str; 15] = [
    "kind",
    "etag",
    "id",
    "htmlLink",
    "created",
    "updated",
    "iCalUID",
    "sequence",
    "recurringEventId",
    "originalStartTime",
    "creator",
    "organizer",
    "hangoutLink",
    "privateCopy",
    "locked",
];

/// The body for an insert or a patch. `current` is the event as it is now, so guests keep their answers when the
/// guest list changes and a Meet link isn't asked for twice.
pub(crate) fn build(edit: &EventEdit, current: Option<&Value<'_>>) -> Result<Object, Unreadable> {
    let mut body = Object::new();
    apply(&mut body, edit, current)?;
    body.check()?;
    Ok(body)
}

/// The body for the new series of a "this and following" split: the old series with Google's own fields removed,
/// the given start, end and recurrence, and the edit on top. Guests, reminders and the meeting carry over.
pub(crate) fn continuation_of(
    series: &Value<'_>,
    start: &EventTime,
    end: &EventTime,
    recurrence: &[String],
    edit: &EventEdit,
) -> Result<Object, Unreadable> {
    let mut body = copy_object(series)?;
    for field in SERVER_FIELDS {
        body.remove(field);
    }
    body.set("start", time(start));
    body.set("end", time(end));
    body.set("recurrence", lines(recurrence));
    apply(&mut body, edit, Some(series))?;
    body.check()?;
    Ok(body)
}

fn apply(
    body: &mut Object,
    edit: &EventEdit,
    current: Option<&Value<'_>>,
) -> Result<(), Unreadable> {
    if let Some(summary) = &edit.summary {
        body.set("summary", summary.as_str());
    }
    if let Some(location) = &edit.location {
        body.set("location", location.as_str());
    }
    if let Some(description) = &edit.description {
        body.set("description", description.as_str());
    }
    if let Some(start) = &edit.start {
        body.set("start", time(start));
    }
    if let Some(end) = &edit.end {
        body.set("end", time(end));
    }
    if let Some(recurrence) = &edit.recurrence {
        body.set("recurrence", lines(recurrence));
    }
    if let Some(guests) = &edit.guests {
        body.set("attendees", attendees(guests, current)?);
    }
    if let Some(modify) = edit.guests_can_modify {
        body.set("guestsCanModify", modify);
    }
    if let Some(invite) = edit.guests_can_invite_others {
        body.set("guestsCanInviteOthers", invite);
    }
    if let Some(see) = edit.guests_can_see_other_guests {
        body.set("guestsCanSeeOtherGuests", see);
    }

    if edit.meet == Some(true) && !has_meet(current)? {
        let request = Object::with([
            ("requestId", Node::from(request_id()?)),
            (
                "conferenceSolutionKey",
                Object::with([("type", Node::from("hangoutsMeet"))]).into(),
            ),
        ]);
        body.set(
            "conferenceData",
            Object::with([("createRequest", request.into())]),
        );
    } else if edit.meet == Some(false) {
        body.set("conferenceData", Node::Null);
    }

    if let Some(reminders) = &edit.reminders {
        let overrides = if reminders.use_default {
            Vec::new()
        } else {
            reminders
                .overrides
                .iter()
                .map(|r| {
                    let method = match r.method {
                        ReminderMethod::Email => "email",
                        ReminderMethod::Popup => "popup",
                    };
                    Object::with([
                        ("method", method.into()),
                        ("minutes", r.minutes_before.into()),
                    ])
                    .into()
                })
                .collect()
        };
        body.set(
            "reminders",
            Object::with([
                ("useDefault", reminders.use_default.into()),
                ("overrides", Node::Array(overrides)),
            ]),
        );
    }

    if let Some(color) = &edit.color_id {
        body.set("colorId", Some(color.as_str()).filter(|c| !c.is_empty()));
    }
    if let Some(busy) = edit.is_busy {
        body.set("transparency", if busy { "opaque" } else { "transparent" });
    }
    if let Some(visibility) = edit.visibility {
        body.set(
            "visibility",
            match visibility {
                EventVisibility::Default => "default",
                EventVisibility::Public => "public",
                EventVisibility::Private => "private",
                EventVisibility::Confidential => "confidential",
            },
        );
    }

    let workspace = edit.workspace.as_ref();
    match edit.kind {
        Some(EventKind::OutOfOffice) => {
            body.set("eventType", "outOfOffice");
            body.set("transparency", "opaque");
            body.set("outOfOfficeProperties", decline_properties(workspace));
        }
        Some(EventKind::FocusTime) => {
            body.set("eventType", "focusTime");
            body.set("transparency", "opaque");
            let mut focus = decline_properties(workspace);
            focus.set("chatStatus", "doNotDisturb");
            body.set("focusTimeProperties", focus);
        }
        Some(EventKind::WorkingLocation) => {
            body.set("eventType", "workingLocation");
            body.set("visibility", "public");
            body.set("transparency", "transparent");
            body.set("workingLocationProperties", working_location(workspace));
        }
        _ => {}
    }
    Ok(())
}

/// An event's start or end as Google takes it, the unused half sent as null.
pub(crate) fn time(time: &EventTime) -> Object {
    match time {
        EventTime::Day(date) => Object::with([
            ("date", Node::from(date.strftime("%Y-%m-%d").to_string())),
            ("dateTime", Node::Null),
            ("timeZone", Node::Null),
        ]),
        EventTime::At { moment, zone } => Object::with([
            ("dateTime", Node::from(with_offset(moment))),
            ("timeZone", Node::from(zone.as_deref())),
            ("date", Node::Null),
        ]),
    }
}

pub(crate) fn lines(lines: &[String]) -> Node {
    Node::Array(lines.iter().map(|l| Node::from(l.as_str())).collect())
}

/// The guest list; guests already invited keep their answer, and the user and rooms stay as they are.
fn attendees(guests: &[GuestEdit], current: Option<&Value<'_>>) -> Result<Node, Unreadable> {
    // Known guests by address, ignoring case; a later one with the same address replaces an earlier one.
    let mut existing: Vec<(String, Node)> = Vec::new();
    let mut kept = Vec::new();
    if let Some(list) = current
        .map(|e| e.get("attendees"))
        .transpose()?
        .flatten()
        .filter(|l| l.is_array())
    {
        for a in list.items()? {
            let node = copy(a);
            if a.flag("self")? || a.flag("resource")? {
                kept.push(node);
            } else if let Some(email) = a.str("email")? {
                match existing
                    .iter_mut()
                    .find(|(known, _)| equals_ignoring_case(known, &email))
                {
                    Some((_, old)) => *old = node,
                    None => existing.push((email, node)),
                }
            }
        }
    }

    let mut seen: Vec<&str> = Vec::new();
    for guest in guests {
        if seen.iter().any(|s| equals_ignoring_case(s, &guest.email)) {
            continue;
        }
        seen.push(&guest.email);
        let mut node = match existing
            .iter()
            .find(|(known, _)| equals_ignoring_case(known, &guest.email))
        {
            Some((_, known)) => known.clone(),
            None => Object::with([("email", Node::from(guest.email.as_str()))]).into(),
        };
        match &mut node {
            Node::Object(object) if guest.is_optional => object.set("optional", true),
            Node::Object(object) => object.remove("optional"),
            // C# changes the guest, so a part it can't copy fails here.
            Node::Invalid(error) => return Err(error.clone()),
            _ => {
                return Err(Unreadable(
                    "Unable to cast the guest to an object.".to_owned(),
                ));
            }
        }
        kept.push(node);
    }
    Ok(Node::Array(kept))
}

fn has_meet(current: Option<&Value<'_>>) -> Result<bool, Unreadable> {
    Ok(match current {
        Some(e) => e.get("conferenceData")?.is_some_and(Value::is_object),
        None => false,
    })
}

fn decline_properties(details: Option<&WorkspaceDetails>) -> Object {
    let mode = match details.map(|d| d.auto_decline).unwrap_or_default() {
        AutoDeclineMode::AllConflicting => "declineAllConflictingInvitations",
        AutoDeclineMode::NewInvitations => "declineOnlyNewConflictingInvitations",
        AutoDeclineMode::None => "declineNone",
    };
    let message = details
        .and_then(|d| d.decline_message.as_deref())
        .unwrap_or_default();
    Object::with([
        ("autoDeclineMode", mode.into()),
        ("declineMessage", message.into()),
    ])
}

fn working_location(details: Option<&WorkspaceDetails>) -> Object {
    let label = details
        .and_then(|d| d.location_label.as_deref())
        .unwrap_or_default();
    match details.and_then(|d| d.location) {
        Some(WorkingLocationType::Office) => Object::with([
            ("type", "officeLocation".into()),
            (
                "officeLocation",
                Object::with([("label", label.into())]).into(),
            ),
        ]),
        Some(WorkingLocationType::Custom) => Object::with([
            ("type", "customLocation".into()),
            (
                "customLocation",
                Object::with([("label", label.into())]).into(),
            ),
        ]),
        _ => Object::with([
            ("type", "homeOffice".into()),
            ("homeOffice", Object::new().into()),
        ]),
    }
}

/// A Meet request's ID: a fresh random GUID in 32 lower-case hex digits, as `Guid.NewGuid().ToString("N")`.
fn request_id() -> Result<String, Unreadable> {
    let mut bytes = [0_u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|e| Unreadable(format!("No random numbers for a Meet request: {e}")))?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use dayflower_core::model::{Reminder, ReminderSettings};
    use jiff::civil::date;

    use super::*;

    fn written(edit: EventEdit) -> String {
        build(&edit, None).unwrap().to_json().unwrap()
    }

    #[test]
    fn writer_removes_the_meeting_and_colour_with_nulls() {
        let edit = EventEdit {
            meet: Some(false),
            color_id: Some(String::new()),
            ..EventEdit::default()
        };

        assert_eq!(written(edit), r#"{"conferenceData":null,"colorId":null}"#);
    }

    #[test]
    fn writer_writes_reminders_and_all_day_times() {
        let body = written(EventEdit {
            start: Some(EventTime::all_day(date(2026, 12, 24))),
            end: Some(EventTime::all_day(date(2026, 12, 27))),
            reminders: Some(ReminderSettings {
                use_default: false,
                overrides: vec![
                    Reminder {
                        method: ReminderMethod::Popup,
                        minutes_before: 30,
                    },
                    Reminder {
                        method: ReminderMethod::Email,
                        minutes_before: 1440,
                    },
                ],
            }),
            is_busy: Some(false),
            ..EventEdit::default()
        });

        assert!(
            body.contains(r#""start":{"date":"2026-12-24","dateTime":null,"timeZone":null}"#),
            "{body}"
        );
        assert!(
            body.contains(r#""reminders":{"useDefault":false,"overrides":[{"method":"popup","minutes":30},{"method":"email","minutes":1440}]}"#),
            "{body}"
        );
        assert!(body.contains(r#""transparency":"transparent""#), "{body}");
    }

    #[test]
    fn writer_writes_workspace_event_types() {
        let out_of_office = written(EventEdit {
            kind: Some(EventKind::OutOfOffice),
            workspace: Some(WorkspaceDetails {
                auto_decline: AutoDeclineMode::AllConflicting,
                decline_message: Some("On holiday".to_owned()),
                ..WorkspaceDetails::default()
            }),
            ..EventEdit::default()
        });
        let office = written(EventEdit {
            kind: Some(EventKind::WorkingLocation),
            workspace: Some(WorkspaceDetails {
                location: Some(WorkingLocationType::Office),
                location_label: Some("Krak\u{f3}w".to_owned()),
                ..WorkspaceDetails::default()
            }),
            ..EventEdit::default()
        });

        assert!(
            out_of_office.contains(r#""eventType":"outOfOffice""#),
            "{out_of_office}"
        );
        assert!(
            out_of_office.contains(r#""outOfOfficeProperties":{"autoDeclineMode":"declineAllConflictingInvitations","declineMessage":"On holiday"}"#),
            "{out_of_office}"
        );
        assert!(
            office.contains(r#""workingLocationProperties":{"type":"officeLocation","officeLocation":{"label":"Krak\u00F3w"}}"#),
            "{office}"
        );
    }
}

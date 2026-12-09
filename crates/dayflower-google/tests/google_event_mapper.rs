// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `GoogleEventMapperTests`, ported one to one, through the provider's `parse_event`.

mod common;

use std::sync::Arc;

use common::{FakeHttp, fixture, provider};
use dayflower_core::model::{
    AttendeeResponse, CalendarEvent, EventKey, EventKind, EventStatus, EventVisibility, Reminder,
    ReminderMethod, WorkingLocationType, WorkspaceDetails,
};
use dayflower_core::providers::CalendarProvider;
use jiff::{SignedDuration, Timestamp};

fn parse(payload: &str) -> CalendarEvent {
    provider(&Arc::new(FakeHttp::default()))
        .parse_event("google:1", "me@example.com", payload)
        .unwrap()
}

/// One item of the recorded events answer.
fn event(id: &str) -> CalendarEvent {
    let answer: serde_json::Value = serde_json::from_str(&fixture("events.json")).unwrap();
    let item = answer["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == id)
        .unwrap_or_else(|| panic!("no {id}"));
    parse(&item.to_string())
}

fn utc(text: &str) -> Timestamp {
    text.parse().unwrap()
}

#[test]
fn meeting_with_guests_and_meet() {
    let e = event("meeting");

    assert_eq!(
        e.key,
        EventKey::new("google:1", "me@example.com", "meeting")
    );
    assert_eq!(e.ical_uid.as_deref(), Some("meeting@google.com"));
    assert_eq!(e.summary.as_deref(), Some("Design review"));
    assert_eq!(e.location.as_deref(), Some("Room 4"));
    assert_eq!(
        e.start.moment().unwrap().timestamp(),
        utc("2026-11-06T09:00:00Z")
    );
    assert_eq!(e.start.zone(), Some("Europe/Warsaw"));
    assert_eq!(
        e.end
            .moment()
            .unwrap()
            .timestamp()
            .duration_since(e.start.moment().unwrap().timestamp()),
        SignedDuration::from_hours(1)
    );
    assert_eq!(e.color_id.as_deref(), Some("5"));
    assert!(e.is_busy);
    assert_eq!(e.kind, EventKind::Default);

    assert_eq!(
        e.organizer.as_ref().unwrap().display_name.as_deref(),
        Some("Boss")
    );
    assert_eq!(e.attendees.len(), 4);
    assert_eq!(
        e.attendees.iter().find(|a| a.is_self).unwrap().response,
        AttendeeResponse::NeedsAction
    );
    let rooms: Vec<_> = e.attendees.iter().filter(|a| a.is_resource).collect();
    assert!(rooms.len() == 1 && rooms[0].response == AttendeeResponse::Accepted);
    let ana = e
        .attendees
        .iter()
        .find(|a| a.email.as_deref() == Some("ana@example.com"))
        .unwrap();
    assert!(ana.is_optional);
    assert_eq!(ana.comment.as_deref(), Some("Might be late"));

    assert_eq!(
        e.hangout_link.as_deref(),
        Some("https://meet.google.com/abc-defg-hij")
    );
    let conference = e.conference.as_ref().unwrap();
    assert_eq!(conference.solution_name.as_deref(), Some("Google Meet"));
    let kinds: Vec<&str> = conference
        .entry_points
        .iter()
        .map(|p| p.kind.as_str())
        .collect();
    assert_eq!(kinds, ["video", "phone"]);

    assert!(!e.reminders.use_default);
    assert_eq!(
        e.reminders.overrides,
        [
            Reminder {
                method: ReminderMethod::Popup,
                minutes_before: 5
            },
            Reminder {
                method: ReminderMethod::Email,
                minutes_before: 60
            },
        ]
    );
}

#[test]
fn all_day_event_shown_as_free() {
    let e = event("allday");

    assert!(e.start.is_all_day());
    assert_eq!(e.start.date(), Some(jiff::civil::date(2026, 11, 9)));
    assert_eq!(e.end.date(), Some(jiff::civil::date(2026, 11, 11)));
    assert!(!e.is_busy);
    assert!(e.reminders.use_default);
}

#[test]
fn series_keeps_its_recurrence_lines() {
    let e = event("series");

    assert!(e.is_series());
    assert_eq!(
        e.recurrence,
        [
            "EXDATE;TZID=Europe/Warsaw:20261125T090000",
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE"
        ]
    );
}

#[test]
fn changed_occurrence_points_to_its_series() {
    let e = event("series_20261111T080000Z");

    assert!(e.is_occurrence_override());
    assert_eq!(e.recurring_event_id.as_deref(), Some("series"));
    assert_eq!(
        e.original_start.as_ref().unwrap().occurrence_key(),
        "2026-11-11T08:00:00Z"
    );
    assert_eq!(
        e.start.moment().unwrap().timestamp(),
        utc("2026-11-11T10:00:00Z")
    );
}

#[test]
fn cancelled_occurrence_with_only_its_original_start() {
    let e = event("series_20261118T080000Z");

    assert_eq!(e.status, EventStatus::Cancelled);
    assert_eq!(e.recurring_event_id.as_deref(), Some("series"));
    assert_eq!(e.original_start.as_ref(), Some(&e.start));
    assert_eq!(e.start, e.end);
}

#[test]
fn out_of_office_is_private_and_its_own_kind() {
    let e = event("ooo");

    assert_eq!(e.kind, EventKind::OutOfOffice);
    assert_eq!(e.visibility, EventVisibility::Private);
}

/// `GoogleEventWriteTests.Mapper_reads_guest_permissions_and_workspace_details`.
#[test]
fn mapper_reads_guest_permissions_and_workspace_details() {
    let e = parse(
        r#"
        {"id":"wl","start":{"date":"2026-11-10"},"end":{"date":"2026-11-11"},"eventType":"workingLocation",
         "guestsCanModify":true,"guestsCanInviteOthers":false,
         "workingLocationProperties":{"type":"customLocation","customLocation":{"label":"Café"}}}
        "#,
    );

    assert!(e.guests_can_modify);
    assert!(!e.guests_can_invite_others);
    assert!(e.guests_can_see_other_guests);
    assert_eq!(
        e.workspace,
        Some(WorkspaceDetails {
            location: Some(WorkingLocationType::Custom),
            location_label: Some("Café".to_owned()),
            ..WorkspaceDetails::default()
        })
    );
}

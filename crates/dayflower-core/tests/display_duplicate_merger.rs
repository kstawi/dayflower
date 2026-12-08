// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `DuplicateMergerTests` from the C# tests, one to one.

mod common;

use common::{WARSAW, timed, utc};
use dayflower_core::display::duplicate_merger::merge;
use dayflower_core::model::{Attendee, AttendeeResponse, CalendarEvent, EventKey, EventPerson};
use dayflower_core::recurrence::{EventOccurrence, resolve};

const MEETING: &str = "meeting@google.com";

fn copy(
    account: &str,
    calendar_id: &str,
    response: Option<AttendeeResponse>,
    organizer: bool,
    uid: &str,
) -> CalendarEvent {
    CalendarEvent {
        key: EventKey::new(account, calendar_id, "m"),
        ical_uid: Some(uid.to_owned()),
        organizer: Some(EventPerson {
            email: Some("boss@example.com".to_owned()),
            display_name: None,
            is_self: organizer,
        }),
        attendees: response
            .map(|response| Attendee {
                email: Some(format!("{account}@example.com")),
                response,
                is_self: true,
                is_organizer: organizer,
                ..Attendee::default()
            })
            .into_iter()
            .collect(),
        ..timed(
            &format!("m-{account}"),
            "2026-11-06T10:00:00+01:00",
            "2026-11-06T11:00:00+01:00",
            Some(WARSAW),
            &[],
        )
    }
}

fn occurrence(event: &CalendarEvent) -> EventOccurrence<'_> {
    EventOccurrence {
        event,
        start: event.start.clone(),
        end: event.end.clone(),
        original_start: None,
    }
}

fn order(account: &str) -> i32 {
    match account {
        "personal" => 0,
        "work" => 1,
        _ => 2,
    }
}

#[test]
fn same_meeting_on_two_accounts_shows_once_with_both_copies() {
    let events = [
        copy(
            "personal",
            "p",
            Some(AttendeeResponse::NeedsAction),
            false,
            MEETING,
        ),
        copy(
            "work",
            "w",
            Some(AttendeeResponse::Accepted),
            false,
            MEETING,
        ),
    ];
    let merged = merge(events.iter().map(occurrence), order);

    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].copies().len(), 2);
    // the accepted copy wins over the unanswered one
    assert_eq!(merged[0].primary().event.key.account_id, "work");
}

#[test]
fn organisers_copy_wins() {
    let events = [
        copy(
            "personal",
            "p",
            Some(AttendeeResponse::Accepted),
            false,
            MEETING,
        ),
        copy("work", "w", Some(AttendeeResponse::Accepted), true, MEETING),
    ];
    let merged = merge(events.iter().map(occurrence), order);

    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].primary().event.key.account_id, "work");
}

#[test]
fn ties_go_to_the_earlier_account() {
    let events = [
        copy(
            "work",
            "w",
            Some(AttendeeResponse::Accepted),
            false,
            MEETING,
        ),
        copy(
            "personal",
            "p",
            Some(AttendeeResponse::Accepted),
            false,
            MEETING,
        ),
    ];
    let merged = merge(events.iter().map(occurrence), order);

    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].primary().event.key.account_id, "personal");
}

#[test]
fn different_meetings_and_events_without_a_uid_stay_apart() {
    let events = [
        copy("personal", "p", None, false, "a@google.com"),
        copy("work", "w", None, false, "b@google.com"),
        copy("work", "w2", None, false, ""),
        copy("work", "w3", None, false, ""),
    ];

    assert_eq!(merge(events.iter().map(occurrence), order).len(), 4);
}

#[test]
fn occurrences_of_one_series_stay_apart() {
    let series = CalendarEvent {
        ical_uid: Some("series@google.com".to_owned()),
        ..timed(
            "s",
            "2026-11-02T09:00:00+01:00",
            "2026-11-02T09:15:00+01:00",
            Some(WARSAW),
            &["RRULE:FREQ=DAILY;COUNT=3"],
        )
    };
    let events = [series];
    let occurrences = resolve(
        &events,
        utc(2026, 11, 1, 0),
        utc(2026, 11, 10, 0),
        |_, _| {},
    );

    assert_eq!(merge(occurrences, order).len(), 3);
}

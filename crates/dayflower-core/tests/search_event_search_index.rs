// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `EventSearchTests` from the C# tests (`SearchAndClockTests.cs`). C#'s `Assert.Same` on an event becomes equality:
//! the index holds copies.

mod common;

use common::{WARSAW, at, override_of, timed};
use dayflower_core::model::{Attendee, AttendeeResponse, CalendarEvent, EventStatus};
use dayflower_core::search::{DEFAULT_LIMIT, EventSearchIndex};
use jiff::ZonedDateTime;

fn now() -> ZonedDateTime {
    at("2026-11-06T12:00:00+01:00")
}

fn named(id: &str, summary: &str, start: &str, end: &str, recurrence: &[&str]) -> CalendarEvent {
    CalendarEvent {
        summary: Some(summary.to_owned()),
        ..timed(id, start, end, Some(WARSAW), recurrence)
    }
}

/// The IDs of what `query` finds, in order.
fn found(index: &EventSearchIndex, query: &str) -> Vec<String> {
    index
        .find(query, &now(), DEFAULT_LIMIT)
        .unwrap()
        .iter()
        .map(|o| o.event.key.event_id.clone())
        .collect()
}

#[test]
fn every_word_must_match_ignoring_case_and_accents() {
    let index = EventSearchIndex::new(&[
        named(
            "a",
            "Święta w Polsce",
            "2026-12-24T10:00:00+01:00",
            "2026-12-24T11:00:00+01:00",
            &[],
        ),
        named(
            "b",
            "Łódź office visit",
            "2026-11-20T10:00:00+01:00",
            "2026-11-20T11:00:00+01:00",
            &[],
        ),
        named(
            "c",
            "Polish lessons",
            "2026-11-10T10:00:00+01:00",
            "2026-11-10T11:00:00+01:00",
            &[],
        ),
    ])
    .unwrap();

    assert_eq!(found(&index, "swieta polsce"), ["a"]);
    assert_eq!(found(&index, "LODZ"), ["b"]);
    assert!(found(&index, "swieta lessons").is_empty());
    assert!(found(&index, "   ").is_empty());
}

#[test]
fn location_description_and_guests_are_searched() {
    let event = CalendarEvent {
        location: Some("Room Orion".to_owned()),
        description: Some("<p>Agenda: <b>budget</b></p>".to_owned()),
        attendees: vec![Attendee {
            email: Some("anna.nowak@example.com".to_owned()),
            display_name: Some("Anna Nowak".to_owned()),
            response: AttendeeResponse::Accepted,
            is_self: false,
            is_organizer: false,
            is_optional: false,
            is_resource: false,
            comment: None,
        }],
        ..named(
            "a",
            "Sync",
            "2026-11-10T10:00:00+01:00",
            "2026-11-10T11:00:00+01:00",
            &[],
        )
    };
    let index = EventSearchIndex::new(&[event]).unwrap();

    assert_eq!(found(&index, "orion").len(), 1);
    assert_eq!(found(&index, "budget").len(), 1);
    assert_eq!(found(&index, "nowak").len(), 1);
    assert_eq!(found(&index, "anna.nowak@example").len(), 1);
    assert!(found(&index, "agenda budget orion zebra").is_empty());
}

#[test]
fn upcoming_results_come_first_soonest_first_then_past_ones_latest_first() {
    let index = EventSearchIndex::new(&[
        named(
            "old",
            "Review",
            "2026-10-01T10:00:00+02:00",
            "2026-10-01T11:00:00+02:00",
            &[],
        ),
        named(
            "later",
            "Review",
            "2026-12-01T10:00:00+01:00",
            "2026-12-01T11:00:00+01:00",
            &[],
        ),
        named(
            "recent",
            "Review",
            "2026-11-02T10:00:00+01:00",
            "2026-11-02T11:00:00+01:00",
            &[],
        ),
        named(
            "soon",
            "Review",
            "2026-11-09T10:00:00+01:00",
            "2026-11-09T11:00:00+01:00",
            &[],
        ),
        named(
            "now",
            "Review",
            "2026-11-06T11:30:00+01:00",
            "2026-11-06T12:30:00+01:00",
            &[],
        ),
    ])
    .unwrap();

    assert_eq!(
        found(&index, "review"),
        ["now", "soon", "later", "recent", "old"]
    );
}

#[test]
fn a_repeating_event_shows_once_at_its_next_occurrence() {
    let weekly = named(
        "weekly",
        "Standup",
        "2026-10-01T09:00:00+02:00",
        "2026-10-01T09:15:00+02:00",
        &["RRULE:FREQ=WEEKLY"],
    );
    let moved = override_of(
        &weekly,
        "weekly_x",
        "2026-11-12T09:00:00+01:00",
        "2026-11-12T14:00:00+01:00",
        "2026-11-12T14:15:00+01:00",
        EventStatus::Confirmed,
    );
    let index = EventSearchIndex::new(&[weekly.clone(), moved.clone()]).unwrap();

    let alone = EventSearchIndex::new(std::slice::from_ref(&weekly)).unwrap();
    let [next] = &alone.find("standup", &now(), DEFAULT_LIMIT).unwrap()[..] else {
        panic!("one result");
    };
    assert_eq!(
        next.start.earliest_utc(),
        at("2026-11-12T09:00:00+01:00").timestamp()
    );

    // The next occurrence was moved, so that's the one shown; the changed occurrence isn't listed twice.
    let [result] = &index.find("standup", &now(), DEFAULT_LIMIT).unwrap()[..] else {
        panic!("one result");
    };
    assert_eq!(result.event, &moved);
    assert_eq!(
        result.start.earliest_utc(),
        at("2026-11-12T14:00:00+01:00").timestamp()
    );
    let [changed] = &index.find("changed", &now(), DEFAULT_LIMIT).unwrap()[..] else {
        panic!("one result");
    };
    assert_eq!(changed.event, &moved);
}

#[test]
fn a_repeating_event_that_ended_shows_its_last_occurrence() {
    let ended = named(
        "ended",
        "Course",
        "2026-09-01T18:00:00+02:00",
        "2026-09-01T19:00:00+02:00",
        &["RRULE:FREQ=WEEKLY;COUNT=4"],
    );

    let index = EventSearchIndex::new(&[ended]).unwrap();
    let [result] = &index.find("course", &now(), DEFAULT_LIMIT).unwrap()[..] else {
        panic!("one result");
    };

    assert_eq!(
        result.start.earliest_utc(),
        at("2026-09-22T18:00:00+02:00").timestamp()
    );
}

#[test]
fn cancelled_events_are_not_found() {
    let cancelled = CalendarEvent {
        status: EventStatus::Cancelled,
        ..named(
            "x",
            "Offsite",
            "2026-11-10T10:00:00+01:00",
            "2026-11-10T11:00:00+01:00",
            &[],
        )
    };

    assert!(found(&EventSearchIndex::new(&[cancelled]).unwrap(), "offsite").is_empty());
}

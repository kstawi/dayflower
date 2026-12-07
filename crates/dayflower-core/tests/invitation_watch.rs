// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `InvitationWatchTests` from the C# tests (in `SearchAndClockTests.cs`), one to one, and two Rust-only tests: `now`
//! in a time zone counts a year as C#'s `DateTimeOffset` does, in its offset, and what an out-of-range error names.

mod common;

use std::collections::HashSet;

use common::{WARSAW, at, date, timed};
use dayflower_core::model::{
    Attendee, AttendeeResponse, CalendarEvent, EventKey, EventPerson, EventTime,
};
use dayflower_core::reminders::invitation_watch::{find_new, is_open};
use jiff::SignedDuration;
use jiff::tz::TimeZone;

fn now() -> jiff::ZonedDateTime {
    at("2026-11-06T12:00:00+01:00")
}

fn set(items: &[&str]) -> HashSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

fn accounts(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

/// `Invite` in the C# tests: an hour-long invitation from someone else, in Warsaw.
fn invite(
    id: &str,
    start: &str,
    response: AttendeeResponse,
    account: &str,
    uid: Option<&str>,
    recurrence: &[&str],
) -> CalendarEvent {
    let end = at(start)
        .checked_add(SignedDuration::from_hours(1))
        .unwrap();
    CalendarEvent {
        key: EventKey::new(account, "me@example.com", id),
        ical_uid: Some(uid.map_or_else(|| format!("{id}@google.com"), str::to_owned)),
        end: EventTime::at(end, Some(WARSAW)),
        organizer: Some(EventPerson {
            email: Some("boss@example.com".to_owned()),
            display_name: None,
            is_self: false,
        }),
        attendees: vec![Attendee {
            email: Some("me@example.com".to_owned()),
            response,
            is_self: true,
            ..Attendee::default()
        }],
        ..timed(id, start, start, Some(WARSAW), recurrence)
    }
}

fn unanswered(id: &str, start: &str) -> CalendarEvent {
    invite(
        id,
        start,
        AttendeeResponse::NeedsAction,
        "google:1",
        None,
        &[],
    )
}

fn ids(events: &[&CalendarEvent]) -> Vec<String> {
    events.iter().map(|e| e.key.event_id.clone()).collect()
}

#[test]
fn announces_new_unanswered_invitations_once() {
    let mut known = HashSet::new();
    let mut seeded = set(&["google:1"]);
    let invite = unanswered("a", "2026-11-10T10:00:00+01:00");
    let synced = accounts(&["google:1"]);

    let first = find_new([&invite], &now(), &mut known, &mut seeded, &synced).unwrap();
    let second = find_new([&invite], &now(), &mut known, &mut seeded, &synced).unwrap();

    assert_eq!(first.len(), 1);
    assert!(second.is_empty());
}

#[test]
fn answered_past_and_own_events_are_not_announced() {
    let mut seeded = set(&["google:1"]);
    let events = [
        invite(
            "answered",
            "2026-11-10T10:00:00+01:00",
            AttendeeResponse::Accepted,
            "google:1",
            None,
            &[],
        ),
        unanswered("past", "2026-11-01T10:00:00+01:00"),
        timed(
            "own",
            "2026-11-10T10:00:00+01:00",
            "2026-11-10T11:00:00+01:00",
            Some(WARSAW),
            &[],
        ),
    ];

    let announced = find_new(
        &events,
        &now(),
        &mut HashSet::new(),
        &mut seeded,
        &accounts(&["google:1"]),
    )
    .unwrap();

    assert!(announced.is_empty());
}

#[test]
fn a_repeating_invitation_with_occurrences_ahead_is_announced() {
    let weekly = invite(
        "weekly",
        "2026-10-01T10:00:00+02:00",
        AttendeeResponse::NeedsAction,
        "google:1",
        None,
        &["RRULE:FREQ=WEEKLY"],
    );

    let announced = find_new(
        [&weekly],
        &now(),
        &mut HashSet::new(),
        &mut set(&["google:1"]),
        &accounts(&["google:1"]),
    )
    .unwrap();

    assert_eq!(announced.len(), 1);
}

#[test]
fn a_repeating_invitation_whose_rule_cant_be_read_is_not_announced() {
    let broken = invite(
        "broken",
        "2026-10-01T10:00:00+02:00",
        AttendeeResponse::NeedsAction,
        "google:1",
        None,
        &["RRULE:FREQ=SOMETIMES"],
    );
    let fine = unanswered("fine", "2026-11-10T10:00:00+01:00");

    let announced = find_new(
        [&broken, &fine],
        &now(),
        &mut HashSet::new(),
        &mut set(&["google:1"]),
        &accounts(&["google:1"]),
    )
    .unwrap();

    assert_eq!(ids(&announced), ["fine"]);
}

#[test]
fn a_newly_added_account_is_remembered_without_announcing() {
    let mut known = HashSet::new();
    let mut seeded = set(&["google:1"]);
    let synced = accounts(&["google:1", "google:2"]);
    let existing = invite(
        "old",
        "2026-11-10T10:00:00+01:00",
        AttendeeResponse::NeedsAction,
        "google:2",
        None,
        &[],
    );

    assert!(
        find_new([&existing], &now(), &mut known, &mut seeded, &synced)
            .unwrap()
            .is_empty()
    );
    let later = invite(
        "new",
        "2026-11-11T10:00:00+01:00",
        AttendeeResponse::NeedsAction,
        "google:2",
        None,
        &[],
    );
    let announced = find_new(
        [&existing, &later],
        &now(),
        &mut known,
        &mut seeded,
        &synced,
    )
    .unwrap();
    assert_eq!(ids(&announced), ["new"]);
}

#[test]
fn a_meeting_on_two_accounts_is_announced_once() {
    let copies = [
        invite(
            "a",
            "2026-11-10T10:00:00+01:00",
            AttendeeResponse::NeedsAction,
            "google:1",
            Some("same@google.com"),
            &[],
        ),
        invite(
            "b",
            "2026-11-10T10:00:00+01:00",
            AttendeeResponse::NeedsAction,
            "google:2",
            Some("same@google.com"),
            &[],
        ),
    ];

    let announced = find_new(
        &copies,
        &now(),
        &mut HashSet::new(),
        &mut set(&["google:1", "google:2"]),
        &accounts(&["google:1", "google:2"]),
    )
    .unwrap();

    assert_eq!(announced.len(), 1);
}

#[test]
fn an_invitation_answered_and_then_reset_is_announced_again() {
    let mut known = HashSet::new();
    let mut seeded = set(&["google:1"]);
    let synced = accounts(&["google:1"]);
    let open = unanswered("a", "2026-11-10T10:00:00+01:00");
    let accepted = invite(
        "a",
        "2026-11-10T10:00:00+01:00",
        AttendeeResponse::Accepted,
        "google:1",
        None,
        &[],
    );

    find_new([&open], &now(), &mut known, &mut seeded, &synced).unwrap();
    find_new([&accepted], &now(), &mut known, &mut seeded, &synced).unwrap();

    let announced = find_new([&open], &now(), &mut known, &mut seeded, &synced).unwrap();
    assert_eq!(announced.len(), 1);
}

/// Rust only: C# takes `now` as a `DateTimeOffset`, an offset and no zone, so a year later is a year on that offset's
/// clock. A `now` in a zone with clock changes counts the same.
#[test]
fn now_in_a_time_zone_counts_a_year_in_its_offset() {
    // 28 March 2027 is after Warsaw's spring change, so a year after noon at +01:00 is 11:00 UTC, not 10:00.
    let warsaw = at("2026-03-28T12:00:00+01:00").with_time_zone(TimeZone::get(WARSAW).unwrap());
    let series = invite(
        "yearly",
        "2027-03-28T10:30:00Z",
        AttendeeResponse::NeedsAction,
        "google:1",
        None,
        &["RRULE:FREQ=YEARLY"],
    );

    assert_eq!(is_open(&series, &warsaw), Ok(true));
    assert_eq!(is_open(&series, &at("2026-03-28T12:00:00+01:00")), Ok(true));
}

/// Rust only: where checking fails, the error names the invitation's key, and `find_new` leaves what it knows alone.
#[test]
fn an_out_of_range_check_names_the_invitation() {
    let last_year = at("9999-03-01T00:00:00Z");
    let weekly = invite(
        "weekly",
        "9999-01-04T10:00:00Z",
        AttendeeResponse::NeedsAction,
        "google:1",
        None,
        &["RRULE:FREQ=WEEKLY"],
    );
    let next = unanswered("a", "2026-11-10T10:00:00+01:00");
    let ancient = CalendarEvent {
        start: EventTime::all_day(date(1, 1, 1)),
        end: EventTime::all_day(date(2027, 1, 1)),
        ..unanswered("ancient", "2026-11-10T10:00:00+01:00")
    };
    let mut known = set(&["kept"]);
    let mut seeded = set(&["google:1"]);
    let synced = accounts(&["google:2"]);

    assert_eq!(
        is_open(&weekly, &last_year).unwrap_err().key,
        "google:1|me@example.com|weekly"
    );
    let passed_on = find_new([&weekly], &last_year, &mut known, &mut seeded, &synced);
    let sorting = find_new([&next, &ancient], &now(), &mut known, &mut seeded, &synced);

    assert_eq!(passed_on.unwrap_err().key, "google:1|me@example.com|weekly");
    assert_eq!(sorting.unwrap_err().key, "google:1|me@example.com|ancient");
    assert_eq!(known, set(&["kept"]));
    assert_eq!(seeded, set(&["google:1"]));
}

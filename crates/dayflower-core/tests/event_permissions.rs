// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The event-permission tests of the C# `EditingTests` (the ones that test `CalendarEvent` itself), one to one.

mod common;

use common::{WARSAW, timed};
use dayflower_core::model::{
    Attendee, AttendeeResponse, CalendarAccess, CalendarEvent, EventKind, EventPerson,
};

fn invite(
    guests_can_modify: bool,
    organizer_is_self: bool,
    organizer_email: Option<&str>,
) -> CalendarEvent {
    let me = Attendee {
        email: Some("me@example.com".to_owned()),
        response: AttendeeResponse::NeedsAction,
        is_self: true,
        ..Attendee::default()
    };
    CalendarEvent {
        organizer: Some(EventPerson {
            email: organizer_email.map(str::to_owned),
            display_name: None,
            is_self: organizer_is_self,
        }),
        attendees: if organizer_is_self {
            Vec::new()
        } else {
            vec![me]
        },
        guests_can_modify,
        ..timed(
            "e",
            "2026-11-06T10:00:00+01:00",
            "2026-11-06T11:00:00+01:00",
            Some(WARSAW),
            &[],
        )
    }
}

const BOSS: Option<&str> = Some("boss@example.com");

#[test]
fn own_events_can_be_edited_with_write_access() {
    assert!(invite(false, true, BOSS).can_edit(CalendarAccess::Owner));
    assert!(!invite(false, true, BOSS).can_edit(CalendarAccess::Reader));
}

#[test]
fn someone_elses_invitation_can_only_be_answered_unless_guests_may_modify() {
    assert!(!invite(false, false, BOSS).can_edit(CalendarAccess::Owner));
    assert!(invite(false, false, BOSS).can_respond());
    assert!(invite(true, false, BOSS).can_edit(CalendarAccess::Owner));
}

#[test]
fn events_organised_by_a_shared_calendar_can_be_edited_by_its_writers() {
    assert!(invite(false, false, Some("primary")).can_edit(CalendarAccess::Writer));
}

#[test]
fn guests_who_may_modify_still_cant_delete() {
    assert!(!invite(true, false, BOSS).can_delete(CalendarAccess::Owner));
    assert!(invite(false, true, BOSS).can_delete(CalendarAccess::Owner));
    assert!(!invite(false, true, BOSS).can_delete(CalendarAccess::Reader));
}

#[test]
fn birthdays_and_gmail_events_are_left_to_google() {
    let birthday = CalendarEvent {
        kind: EventKind::Birthday,
        ..invite(false, true, BOSS)
    };
    let from_gmail = CalendarEvent {
        kind: EventKind::FromGmail,
        ..invite(false, true, BOSS)
    };
    assert!(!birthday.can_edit(CalendarAccess::Owner));
    assert!(!from_gmail.can_delete(CalendarAccess::Owner));
}

#[test]
fn organiser_cant_respond_to_their_own_event() {
    assert!(!invite(false, true, BOSS).can_respond());
}

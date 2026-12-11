// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `EventEditService.cs`: the change, the cache, the sync after it, the errors worded for the user, the connection
//! per account, free/busy and the guest suggestions.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use dayflower_core::editing::{EditScope, EventEdit};
use dayflower_core::model::{AccountState, Attendee, EventKey};
use dayflower_core::providers::{CancellationToken, EventChange, EventUpdate, ProviderError};
use dayflower_core::storage::CalendarStore;
use jiff::Timestamp;

use super::common::*;
use crate::edits::{EditFailed, EventEditService, KnownPerson};

struct Edits {
    world: World,
    edits: EventEditService,
    syncs: Arc<AtomicUsize>,
    changed: Arc<AtomicUsize>,
}

fn edits() -> Edits {
    let world = World::new("2026-11-06T09:00:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    let (sync, syncs) = quick_sync(world.platform.clone());
    let changed = Arc::new(AtomicUsize::new(0));
    let counted = changed.clone();
    let edits = EventEditService::new(world.services.clone(), sync, move || {
        counted.fetch_add(1, Ordering::SeqCst);
    });
    Edits {
        world,
        edits,
        syncs,
        changed,
    }
}

fn summary(text: &str) -> EventEdit {
    EventEdit {
        summary: Some(text.to_owned()),
        ..EventEdit::default()
    }
}

#[test]
fn a_change_goes_into_the_cache_and_a_sync_follows() {
    let e = edits();
    let created = timed(
        ME,
        "primary",
        "new",
        "2026-11-07T09:00:00+01:00",
        "2026-11-07T10:00:00+01:00",
    );
    let payload = e.world.provider.payload(&created);
    e.world.provider.answer(Ok(vec![EventChange {
        event_id: "new".to_owned(),
        update: Some(EventUpdate {
            event: created.clone(),
            payload,
        }),
    }]));

    e.edits
        .create(ME, "primary", &summary("New"), false)
        .unwrap();

    assert_eq!(
        e.world.provider.calls(),
        [
            Call::Connect(ME.to_owned(), "secret".to_owned()),
            Call::Create("primary".to_owned(), summary("New"), false)
        ]
    );
    assert!(
        e.world
            .store
            .event(&EventKey::new(ME, "primary", "new"))
            .unwrap()
            .is_some()
    );
    assert_eq!(e.changed.load(Ordering::SeqCst), 1);
    eventually(|| e.syncs.load(Ordering::SeqCst) >= 1);
}

#[test]
fn offline_nothing_is_sent_and_no_sync_follows() {
    let e = edits();
    e.world.platform.online.store(false, Ordering::Relaxed);
    let failed = e
        .edits
        .create(ME, "primary", &summary("New"), false)
        .unwrap_err();
    assert_eq!(failed.title, "You're offline");
    assert_eq!(
        failed.message,
        "Changes need an internet connection. Your calendar is still here to look at."
    );
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(e.world.provider.calls().is_empty());
    assert_eq!(e.syncs.load(Ordering::SeqCst), 0);
    assert_eq!(e.changed.load(Ordering::SeqCst), 0);
}

fn failure(error: ProviderError) -> EditFailed {
    let e = edits();
    e.world.provider.answer(Err(error));
    let failed = e
        .edits
        .create(ME, "primary", &summary("New"), false)
        .unwrap_err();
    // Whatever happened, a sync follows (EventEditService.cs:170-174); nothing changed.
    eventually(|| e.syncs.load(Ordering::SeqCst) >= 1);
    assert_eq!(e.changed.load(Ordering::SeqCst), 0);
    failed
}

fn worded(title: &str, message: &str) -> EditFailed {
    EditFailed {
        title: title.to_owned(),
        message: message.to_owned(),
    }
}

fn refused(status: u16, message: &str) -> ProviderError {
    ProviderError::Refused {
        status,
        reason: None,
        message: message.to_owned(),
    }
}

#[test]
fn errors_are_worded_as_csharp_words_them() {
    assert_eq!(
        failure(refused(
            403,
            "Google Calendar API error 403 (forbidden): You need to have writer access"
        )),
        worded(
            "Google didn't allow that",
            "Google says: You need to have writer access"
        )
    );
    assert_eq!(
        failure(refused(403, "Google Calendar API error 403 (forbidden): ")),
        worded(
            "Google didn't allow that",
            "You may not have permission to change this event."
        )
    );
    assert_eq!(
        failure(refused(403, "Forbidden")),
        worded(
            "Google didn't allow that",
            "You may not have permission to change this event."
        )
    );
    for status in [404, 410] {
        assert_eq!(
            failure(refused(status, "Google Calendar API error: Not Found")),
            worded(
                "The event is gone",
                "It was deleted or moved elsewhere. Dayflower is syncing to catch up."
            )
        );
    }
    assert_eq!(
        failure(refused(
            500,
            "Google Calendar API error 500: Backend Error: try later"
        )),
        worded(
            "Google couldn't save that",
            "Google says: Backend Error: try later"
        )
    );
    assert_eq!(
        failure(refused(400, "Bad Request")),
        worded("Google couldn't save that", "Try again in a moment.")
    );
    assert_eq!(
        failure(ProviderError::Offline("No such host is known.".to_owned())),
        worded(
            "Couldn't reach Google",
            "Check your internet connection and try again."
        )
    );
    // The error's own wording, where C# shows .NET's (an accepted difference, 2026-12-11).
    assert_eq!(
        failure(ProviderError::TimedOut("The request timed out.".to_owned())),
        worded("Something went wrong", "The request timed out.")
    );
}

#[test]
fn a_refused_sign_in_marks_the_account() {
    let e = edits();
    e.world.provider.answer(Err(ProviderError::SignInRequired(
        "invalid_grant".to_owned(),
    )));
    let failed = e
        .edits
        .create(ME, "primary", &summary("New"), false)
        .unwrap_err();
    assert_eq!(
        failed,
        worded(
            "Sign in again",
            "Google stopped accepting this account's saved sign-in. Sign in again from the side pane, then try once more."
        )
    );
    assert_eq!(
        e.world.store.accounts().unwrap()[0].state,
        AccountState::NeedsSignIn
    );
}

#[test]
fn a_secret_that_cant_be_read_is_something_that_went_wrong() {
    let e = edits();
    e.world
        .store
        .save_account(&e.world.store.accounts().unwrap()[0], b"broken")
        .unwrap();
    let failed = e
        .edits
        .create(ME, "primary", &summary("New"), false)
        .unwrap_err();
    assert_eq!(
        failed,
        worded("Something went wrong", "The data is invalid.")
    );
}

#[test]
fn a_connection_is_kept_per_account_until_its_sign_in_changes() {
    let e = edits();
    e.edits.create(ME, "primary", &summary("1"), false).unwrap();
    e.edits.create(ME, "primary", &summary("2"), false).unwrap();
    let account = e.world.store.accounts().unwrap()[0].clone();
    e.world.store.save_account(&account, b"renewed").unwrap();
    e.edits.create(ME, "primary", &summary("3"), false).unwrap();
    let connects: Vec<Call> = e
        .world
        .provider
        .calls()
        .into_iter()
        .filter(|c| matches!(c, Call::Connect(..)))
        .collect();
    assert_eq!(
        connects,
        [
            Call::Connect(ME.to_owned(), "secret".to_owned()),
            Call::Connect(ME.to_owned(), "renewed".to_owned())
        ]
    );
}

#[test]
fn every_kind_of_change_reaches_the_provider() {
    let e = edits();
    let event = timed(
        ME,
        "primary",
        "e",
        "2026-11-07T09:00:00+01:00",
        "2026-11-07T10:00:00+01:00",
    );
    let target = dayflower_core::editing::EventTarget {
        event: event.clone(),
        original_start: None,
        occurrence_start: event.start.clone(),
        occurrence_end: event.end.clone(),
    };
    let rsvp = dayflower_core::editing::Rsvp {
        response: dayflower_core::model::AttendeeResponse::Accepted,
        comment: None,
    };
    e.edits
        .update(&target, &summary("x"), EditScope::AllEvents, true)
        .unwrap();
    e.edits
        .delete(&target, EditScope::ThisAndFollowing, false)
        .unwrap();
    e.edits
        .respond(&target, &rsvp, EditScope::ThisEvent)
        .unwrap();
    assert_eq!(
        e.world.provider.calls()[1..],
        [
            Call::Update(target.clone(), summary("x"), EditScope::AllEvents, true),
            Call::Delete(target.clone(), EditScope::ThisAndFollowing, false),
            Call::Respond(target, rsvp, EditScope::ThisEvent),
        ]
    );
    assert_eq!(e.changed.load(Ordering::SeqCst), 3);
}

fn guest(email: &str, name: Option<&str>) -> Attendee {
    Attendee {
        email: Some(email.to_owned()),
        display_name: name.map(str::to_owned),
        ..Attendee::default()
    }
}

#[test]
fn known_people_are_counted_ignoring_case_most_frequent_first() {
    let e = edits();
    let mut one = timed(
        ME,
        "primary",
        "1",
        "2026-11-02T09:00:00+01:00",
        "2026-11-02T10:00:00+01:00",
    );
    one.attendees = vec![
        guest("Bob@Example.com", None),
        guest("ann@example.com", Some("Ann")),
        guest("me@example.com", Some("Me")),
        guest("", None),
        Attendee {
            email: Some("room@example.com".to_owned()),
            is_resource: true,
            ..Attendee::default()
        },
    ];
    let mut two = timed(
        ME,
        "primary",
        "2",
        "2026-11-03T09:00:00+01:00",
        "2026-11-03T10:00:00+01:00",
    );
    two.attendees = vec![
        guest("bob@example.com", Some("Bob")),
        guest("ME@EXAMPLE.COM", None),
    ];
    let mut far = timed(
        ME,
        "primary",
        "3",
        "2027-06-01T09:00:00+01:00",
        "2027-06-01T10:00:00+01:00",
    );
    far.attendees = vec![guest("far@example.com", None)];
    for event in [&one, &two, &far] {
        e.world.event(event);
    }

    let people = e.edits.known_people().unwrap();
    assert_eq!(
        people,
        [
            KnownPerson {
                email: "Bob@Example.com".to_owned(),
                name: Some("Bob".to_owned())
            },
            KnownPerson {
                email: "ann@example.com".to_owned(),
                name: Some("Ann".to_owned())
            },
        ]
    );

    // Kept until a change is made.
    e.world.event(&far.clone());
    let mut more = timed(
        ME,
        "primary",
        "4",
        "2026-11-04T09:00:00+01:00",
        "2026-11-04T10:00:00+01:00",
    );
    more.attendees = vec![guest("new@example.com", None)];
    e.world.event(&more);
    assert_eq!(e.edits.known_people().unwrap().len(), 2);
    e.edits.create(ME, "primary", &summary("x"), false).unwrap();
    assert_eq!(e.edits.known_people().unwrap().len(), 3);
}

#[test]
fn free_busy_is_none_when_it_cant_be_found_out() {
    let e = edits();
    let emails = vec!["ann@example.com".to_owned()];
    let (from, to) = (Timestamp::UNIX_EPOCH, Timestamp::UNIX_EPOCH);
    let none = CancellationToken::new();
    assert!(e.edits.free_busy(ME, &[], from, to, &none).is_none());
    assert!(e.world.provider.calls().is_empty());

    assert_eq!(
        e.edits
            .free_busy(ME, &emails, from, to, &none)
            .unwrap()
            .len(),
        1
    );

    e.world
        .provider
        .answer(Err(ProviderError::Offline("down".to_owned())));
    assert!(e.edits.free_busy(ME, &emails, from, to, &none).is_none());

    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(
        e.edits
            .free_busy(ME, &emails, from, to, &cancelled)
            .is_none()
    );

    e.world.platform.online.store(false, Ordering::Relaxed);
    let calls = e.world.provider.calls().len();
    assert!(e.edits.free_busy(ME, &emails, from, to, &none).is_none());
    assert_eq!(e.world.provider.calls().len(), calls);
}

/// An account with no saved sign-in (EventEditService.cs:186-187): "Sign in again", and nothing reaches the provider.
#[test]
fn an_account_with_no_saved_sign_in_is_asked_to_sign_in_again() {
    let e = edits();
    let failed = e
        .edits
        .create("google:9", "primary", &summary("New"), false)
        .unwrap_err();
    assert_eq!(failed.title, "Sign in again");
    assert!(e.world.provider.calls().is_empty());
}

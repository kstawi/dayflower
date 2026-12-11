// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `InvitationWatcher.cs`: announcing new invitations, the state between runs, answering from a notification and
//! finding an invitation's day; and the two bugs fixed by decision.

use std::sync::Arc;

use dayflower_core::editing::EditScope;
use dayflower_core::model::{AccountState, CalendarEvent};
use dayflower_core::providers::ProviderError;
use dayflower_core::storage::CalendarStore;

use super::common::*;
use crate::edits::EventEditService;
use crate::invitations::InvitationWatcher;
use crate::platform::InvitationToast;
use crate::settings::Settings;

struct Watch {
    world: World,
    notifier: Arc<TestNotifier>,
    settings: Arc<Settings>,
    watcher: InvitationWatcher,
}

fn watch() -> Watch {
    let world = World::new("2026-11-06T09:00:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    let notifier = Arc::new(TestNotifier::default());
    let settings = Arc::new(Settings::load(&world.folder));
    let (sync, _) = quick_sync(world.platform.clone());
    let edits = Arc::new(EventEditService::new(world.services.clone(), sync, || {}));
    let watcher = InvitationWatcher::new(
        world.services.clone(),
        settings.clone(),
        notifier.clone(),
        Arc::new(TestCulture),
        edits,
        world.folder.clone(),
    );
    Watch {
        world,
        notifier,
        settings,
        watcher,
    }
}

impl Watch {
    fn invite(&self, id: &str, start: &str, end: &str) -> CalendarEvent {
        let event = invitation(timed(ME, "primary", id, start, end), "me@example.com");
        self.world.event(&event);
        event
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.world.folder.join("invitations.json")).unwrap_or_default()
    }

    fn toasts(&self) -> Vec<InvitationToast> {
        self.notifier.invitations.lock().unwrap().clone()
    }

    fn notices(&self) -> Vec<(String, String)> {
        self.notifier.notices.lock().unwrap().clone()
    }
}

#[test]
fn an_account_seen_for_the_first_time_only_remembers_then_new_ones_are_announced() {
    let w = watch();
    w.invite(
        "a",
        "2026-11-09T10:00:00+01:00",
        "2026-11-09T11:00:00+01:00",
    );
    w.watcher.check();
    assert!(w.toasts().is_empty());
    assert_eq!(
        w.file(),
        r#"{"Known":["google:1|primary|a"],"Seeded":["google:1"]}"#
    );

    w.invite(
        "b",
        "2026-11-10T23:30:00+01:00",
        "2026-11-11T00:30:00+01:00",
    );
    w.watcher.check();
    assert_eq!(
        w.toasts(),
        [InvitationToast {
            key: "google:1|primary|b".to_owned(),
            title: "Event b".to_owned(),
            when: "LongDate(2026-11-10) · TimeRange(2026-11-10T23:30:00|2026-11-11T00:30:00)"
                .to_owned(),
            from: Some("Olivia Organizer".to_owned()),
        }]
    );
    w.watcher.check();
    assert_eq!(w.toasts().len(), 1);
}

#[test]
fn a_series_is_announced_at_its_next_occurrence() {
    let w = watch();
    w.watcher.check();
    let mut series = invitation(
        all_day(ME, "primary", "s", "2026-10-20", "2026-10-21"),
        "me@example.com",
    );
    series.recurrence = vec!["RRULE:FREQ=WEEKLY;COUNT=5".to_owned()];
    w.world.event(&series);
    w.watcher.check();
    assert_eq!(
        w.toasts()[0].when,
        "LongDate(2026-11-10) · All day (repeats)"
    );
}

#[test]
fn with_notifications_off_invitations_are_remembered_not_announced() {
    let w = watch();
    w.watcher.check();
    w.settings
        .change(|s| s.invitation_notifications = false)
        .unwrap();
    w.invite(
        "a",
        "2026-11-09T10:00:00+01:00",
        "2026-11-09T11:00:00+01:00",
    );
    w.watcher.check();
    w.settings
        .change(|s| s.invitation_notifications = true)
        .unwrap();
    w.watcher.check();
    assert!(w.toasts().is_empty());
}

#[test]
fn at_most_five_are_announced_and_a_notice_counts_the_rest() {
    let w = watch();
    w.watcher.check();
    for i in 1..=7 {
        w.invite(
            &format!("i{i}"),
            &format!("2026-11-{:02}T10:00:00+01:00", 10 + i),
            &format!("2026-11-{:02}T11:00:00+01:00", 10 + i),
        );
    }
    w.watcher.check();
    let titles: Vec<String> = w.toasts().into_iter().map(|t| t.title).collect();
    assert_eq!(
        titles,
        ["Event i1", "Event i2", "Event i3", "Event i4", "Event i5"]
    );
    assert_eq!(
        w.notices(),
        [(
            "More invitations".to_owned(),
            "2 more invitations are waiting in Dayflower.".to_owned()
        )]
    );
}

#[test]
fn accounts_not_synced_or_needing_sign_in_announce_nothing() {
    let w = watch();
    w.world
        .store
        .set_account_state(ME, AccountState::NeedsSignIn)
        .unwrap();
    w.watcher.check();
    w.invite(
        "a",
        "2026-11-09T10:00:00+01:00",
        "2026-11-09T11:00:00+01:00",
    );
    w.watcher.check();
    assert!(w.toasts().is_empty());
    assert_eq!(w.file(), r#"{"Known":["google:1|primary|a"],"Seeded":[]}"#);
}

/// Fixed by decision (docs/RUST-PORT.md, section 7, bug 5): hiding the main calendar forgot its invitations but not
/// the account, so showing it again announced them all again. Invitations that arrived meanwhile are announced then
/// (decided 2026-12-11).
#[test]
fn hiding_the_main_calendar_and_showing_it_again_announces_only_what_arrived_meanwhile() {
    let w = watch();
    w.invite(
        "a",
        "2026-11-09T10:00:00+01:00",
        "2026-11-09T11:00:00+01:00",
    );
    w.watcher.check();
    w.world
        .store
        .set_calendar_visible(ME, "primary", false)
        .unwrap();
    w.watcher.check();
    assert_eq!(
        w.file(),
        r#"{"Known":["google:1|primary|a"],"Seeded":["google:1"]}"#
    );
    w.invite(
        "b",
        "2026-11-10T10:00:00+01:00",
        "2026-11-10T11:00:00+01:00",
    );
    w.watcher.check();
    assert!(w.toasts().is_empty());

    w.world
        .store
        .set_calendar_visible(ME, "primary", true)
        .unwrap();
    w.watcher.check();
    let keys: Vec<String> = w.toasts().into_iter().map(|t| t.key).collect();
    assert_eq!(keys, ["google:1|primary|b"]);
}

#[test]
fn answering_from_a_notification() {
    let w = watch();
    let mut series = invitation(
        timed(
            ME,
            "primary",
            "s",
            "2026-11-09T10:00:00+01:00",
            "2026-11-09T11:00:00+01:00",
        ),
        "me@example.com",
    );
    series.recurrence = vec!["RRULE:FREQ=DAILY;COUNT=3".to_owned()];
    series.attendees[0].comment = Some("Late".to_owned());
    w.world.event(&series);

    w.watcher
        .respond(Some("google:1|primary|s"), Some("tentative"));
    let calls = w.world.provider.calls();
    let Some(Call::Respond(target, rsvp, scope)) = calls.last() else {
        panic!("{calls:?}")
    };
    assert_eq!(target.event, series);
    assert_eq!(target.original_start, None);
    assert_eq!(*scope, EditScope::AllEvents);
    assert_eq!(rsvp.comment.as_deref(), Some("Late"));
    assert_eq!(
        rsvp.response,
        dayflower_core::model::AttendeeResponse::Tentative
    );

    // Nothing for an answer it doesn't know or a key that isn't one.
    let before = w.world.provider.calls().len();
    w.watcher.respond(Some("google:1|primary|s"), Some("maybe"));
    w.watcher
        .respond(Some("google:1|primary"), Some("accepted"));
    w.watcher.respond(None, Some("accepted"));
    assert_eq!(w.world.provider.calls().len(), before);
    assert!(w.notices().is_empty());

    w.watcher
        .respond(Some("google:1|primary|gone"), Some("accepted"));
    w.world.provider.answer(Err(ProviderError::Refused {
        status: 403,
        reason: None,
        message: "Forbidden".to_owned(),
    }));
    w.watcher
        .respond(Some("google:1|primary|s"), Some("declined"));
    assert_eq!(
        w.notices(),
        [
            (
                "Invitation not found".to_owned(),
                "It may have been cancelled or moved. Open Dayflower to see your calendar."
                    .to_owned()
            ),
            (
                "Couldn't answer “Event s”".to_owned(),
                "Google didn't allow that. You may not have permission to change this event."
                    .to_owned()
            ),
        ]
    );
}

/// Fixed by decision (docs/RUST-PORT.md, section 7, bug 6): an invitation whose event can't be read threw from code
/// nobody waited for; it's not found now (decided 2026-12-11).
#[test]
fn an_invitation_that_cant_be_read_is_not_found() {
    let w = watch();
    w.invite(
        "bad",
        "2026-11-09T10:00:00+01:00",
        "2026-11-09T11:00:00+01:00",
    );
    w.world
        .provider
        .events
        .lock()
        .unwrap()
        .insert(format!("{ME}|primary|bad"), Err("broken".to_owned()));
    w.watcher
        .respond(Some("google:1|primary|bad"), Some("accepted"));
    assert_eq!(w.notices().len(), 1);
    assert_eq!(w.notices()[0].0, "Invitation not found");

    // Opening it says so too, and gives no day (review 1, finding 10).
    assert_eq!(w.watcher.find_day(Some("google:1|primary|bad")), None);
    assert_eq!(w.notices().len(), 2);
    assert_eq!(w.notices()[1].0, "Invitation not found");

    // One that isn't there opens the window quietly, as in C#.
    assert_eq!(w.watcher.find_day(Some("google:1|primary|gone")), None);
    assert_eq!(w.notices().len(), 2);
}

#[test]
fn an_invitations_day_is_the_pcs_and_a_series_its_next() {
    let w = watch();
    w.invite(
        "late",
        "2026-11-10T23:30:00+00:00",
        "2026-11-11T00:30:00+00:00",
    );
    let mut series = invitation(
        all_day(ME, "primary", "s", "2026-10-20", "2026-10-21"),
        "me@example.com",
    );
    series.recurrence = vec!["RRULE:FREQ=WEEKLY;COUNT=5".to_owned()];
    w.world.event(&series);
    w.world.event(&invitation(
        all_day(ME, "primary", "d", "2026-12-24", "2026-12-25"),
        "me@example.com",
    ));
    assert_eq!(
        w.watcher.find_day(Some("google:1|primary|late")),
        Some(day("2026-11-11"))
    );
    assert_eq!(
        w.watcher.find_day(Some("google:1|primary|s")),
        Some(day("2026-11-10"))
    );
    assert_eq!(
        w.watcher.find_day(Some("google:1|primary|d")),
        Some(day("2026-12-24"))
    );
    assert_eq!(w.watcher.find_day(Some("google:1|primary|none")), None);
    assert_eq!(w.watcher.find_day(Some("nonsense")), None);
}

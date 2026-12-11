// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `EventActions.cs`: the questions an edit asks, in C#'s order, the change, the error dialog and the saving bar.

use std::sync::{Arc, Mutex};

use dayflower_core::editing::{EditScope, EventEdit, GuestEdit, Rsvp};
use dayflower_core::model::{Attendee, AttendeeResponse, CalendarAccess, CalendarEvent, EventTime};
use dayflower_core::providers::ProviderError;
use dayflower_core::storage::CalendarStore;

use super::common::*;
use crate::actions::{EditorResult, EventActions, GuestNotice, NewEventDraft};
use crate::calendar_data::{CalendarData, CalendarItem};
use crate::edits::EventEditService;
use crate::settings::Settings;

struct Actions {
    world: World,
    dialogs: Arc<TestDialogs>,
    settings: Arc<Settings>,
    actions: EventActions,
    working: Arc<Mutex<Vec<bool>>>,
}

fn actions() -> Actions {
    let world = World::new("2026-11-06T09:20:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    let dialogs = Arc::new(TestDialogs::default());
    let settings = Arc::new(Settings::load(&world.folder));
    let (sync, _) = quick_sync(world.platform.clone());
    let edits = Arc::new(EventEditService::new(world.services.clone(), sync, || {}));
    let working = Arc::new(Mutex::new(Vec::new()));
    let seen = working.clone();
    let actions = EventActions::new(
        world.services.clone(),
        edits,
        settings.clone(),
        dialogs.clone(),
        move |on| seen.lock().unwrap().push(on),
    );
    Actions {
        world,
        dialogs,
        settings,
        actions,
        working,
    }
}

impl Actions {
    /// The item of `event`, as the view loads it.
    fn item(&self, event: &CalendarEvent) -> CalendarItem {
        self.world.event(event);
        CalendarData::new(self.world.services.clone(), || true)
            .load(day("2026-11-01"), day("2026-12-01"))
            .unwrap()
            .into_iter()
            .find(|i| {
                i.copies()
                    .iter()
                    .any(|c| c.occurrence.event.key == event.key)
            })
            .unwrap()
    }

    fn sent(&self) -> Vec<Call> {
        self.world
            .provider
            .calls()
            .into_iter()
            .filter(|c| !matches!(c, Call::Connect(..)))
            .collect()
    }

    fn errors(&self) -> Vec<(String, String)> {
        self.dialogs.errors.lock().unwrap().clone()
    }
}

fn mine() -> CalendarEvent {
    timed(
        ME,
        "primary",
        "e",
        "2026-11-06T10:00:00+01:00",
        "2026-11-06T11:00:00+01:00",
    )
}

fn with_guest(mut event: CalendarEvent) -> CalendarEvent {
    event.attendees.push(Attendee {
        email: Some("guest@other.com".to_owned()),
        ..Attendee::default()
    });
    event
}

fn repeating(mut event: CalendarEvent) -> CalendarEvent {
    event.recurrence = vec!["RRULE:FREQ=DAILY;COUNT=3".to_owned()];
    event
}

#[test]
fn dragging_an_event_saves_its_new_times_in_its_own_zone() {
    let a = actions();
    let mut event = mine();
    event.start = EventTime::at(at("2026-11-06T04:00:00-05:00"), Some("America/New_York"));
    event.end = EventTime::at(at("2026-11-06T05:00:00-05:00"), Some("America/New_York"));
    let item = a.item(&event);
    assert!(
        a.actions
            .move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:30"))
    );
    let [Call::Update(target, edit, scope, notify)] = &a.sent()[..] else {
        panic!("{:?}", a.sent())
    };
    assert_eq!(target.event, event);
    assert_eq!(*scope, EditScope::ThisEvent);
    assert!(!notify);
    // The PC's clock time read as C# reads it, in the PC's offset, named with the event's zone; written out, as
    // Google gets it.
    let written = |time: &Option<EventTime>| time.as_ref().unwrap().to_string();
    assert_eq!(
        written(&edit.start),
        "2026-11-06T12:00:00+01:00 [America/New_York]"
    );
    assert_eq!(
        written(&edit.end),
        "2026-11-06T13:30:00+01:00 [America/New_York]"
    );
    assert!(a.dialogs.asked().is_empty());
    assert_eq!(*a.working.lock().unwrap(), [true, false]);
}

#[test]
fn an_event_without_a_zone_gets_the_pcs_and_a_skipped_time_is_read_an_hour_on() {
    let a = actions();
    let mut event = mine();
    event.start = EventTime::at(at("2026-11-06T10:00:00+01:00"), None);
    event.end = EventTime::at(at("2026-11-06T11:00:00+01:00"), None);
    let item = a.item(&event);
    assert!(
        a.actions
            .move_event(&item, clock("2027-03-28T02:30"), clock("2027-03-28T03:30"))
    );
    let [Call::Update(_, edit, ..)] = &a.sent()[..] else {
        panic!()
    };
    // Written out, as Google gets it: the offset counts, not only the moment.
    assert_eq!(
        edit.start.as_ref().unwrap().to_string(),
        "2027-03-28T03:30:00+02:00 [Europe/Warsaw]"
    );
    assert_eq!(
        edit.end,
        Some(EventTime::at(
            at("2027-03-28T03:30:00+02:00"),
            Some("Europe/Warsaw")
        ))
    );
}

#[test]
fn dragging_an_all_day_event_moves_its_days() {
    let a = actions();
    let item = a.item(&all_day(ME, "primary", "d", "2026-11-06", "2026-11-08"));
    assert!(
        a.actions
            .move_event(&item, clock("2026-11-09T00:00"), clock("2026-11-11T00:00"))
    );
    let [Call::Update(_, edit, ..)] = &a.sent()[..] else {
        panic!()
    };
    assert_eq!(edit.start, Some(EventTime::all_day(day("2026-11-09"))));
    assert_eq!(edit.end, Some(EventTime::all_day(day("2026-11-11"))));
}

#[test]
fn a_repeating_event_asks_which_occurrences_and_guests_whether_to_email() {
    let a = actions();
    let item = a.item(&with_guest(repeating(mine())));
    a.dialogs
        .scopes
        .lock()
        .unwrap()
        .push_back(Some(EditScope::AllEvents));
    a.dialogs.notify.lock().unwrap().push_back(Some(true));
    assert!(
        a.actions
            .move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
    );
    assert_eq!(
        a.dialogs.asked(),
        ["scope: Edit repeating event (true, true)", "notify: Update"]
    );
    let [Call::Update(_, _, scope, notify)] = &a.sent()[..] else {
        panic!()
    };
    assert_eq!((*scope, *notify), (EditScope::AllEvents, true));

    // Backing out of either question sends nothing, and the drag snaps back.
    a.dialogs.scopes.lock().unwrap().push_back(None);
    assert!(
        !a.actions
            .move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
    );
    a.dialogs
        .scopes
        .lock()
        .unwrap()
        .push_back(Some(EditScope::ThisEvent));
    a.dialogs.notify.lock().unwrap().push_back(None);
    assert!(
        !a.actions
            .move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
    );
    assert_eq!(a.sent().len(), 1);
}

#[test]
fn offline_or_failing_a_drag_shows_why_and_snaps_back() {
    let a = actions();
    let item = a.item(&mine());
    a.world
        .platform
        .online
        .store(false, std::sync::atomic::Ordering::Relaxed);
    assert!(
        !a.actions
            .move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
    );
    a.world
        .platform
        .online
        .store(true, std::sync::atomic::Ordering::Relaxed);
    a.world
        .provider
        .answer(Err(ProviderError::Offline("down".to_owned())));
    assert!(
        !a.actions
            .move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
    );
    assert_eq!(
        a.errors(),
        [
            (
                "You're offline".to_owned(),
                "Changes need an internet connection. Your calendar is still here to look at."
                    .to_owned()
            ),
            (
                "Couldn't reach Google".to_owned(),
                "Check your internet connection and try again.".to_owned()
            ),
        ]
    );
    assert_eq!(*a.working.lock().unwrap(), [true, false]);
}

#[test]
fn deleting_asks_once_what_it_needs_to() {
    let a = actions();
    let item = a.item(&mine());
    a.dialogs.confirm.lock().unwrap().extend([false, true]);
    a.actions.delete(&item);
    assert!(a.sent().is_empty());
    a.actions.delete(&item);
    assert_eq!(
        a.dialogs.asked(),
        ["confirm: Delete event? / “Event e” will be deleted from Me. / Delete"; 2]
    );
    assert!(matches!(
        &a.sent()[..],
        [Call::Delete(_, EditScope::ThisEvent, false)]
    ));

    // A repeating event asks which occurrences, and that's enough: no confirmation.
    let a = actions();
    let item = a.item(&repeating(mine()));
    a.dialogs
        .scopes
        .lock()
        .unwrap()
        .push_back(Some(EditScope::AllEvents));
    a.actions.delete(&item);
    assert_eq!(
        a.dialogs.asked(),
        ["scope: Delete repeating event (true, true)"]
    );
    assert!(matches!(
        &a.sent()[..],
        [Call::Delete(_, EditScope::AllEvents, false)]
    ));

    let a = actions();
    let item = a.item(&with_guest(repeating(mine())));
    a.dialogs
        .scopes
        .lock()
        .unwrap()
        .push_back(Some(EditScope::ThisAndFollowing));
    a.dialogs.notify.lock().unwrap().push_back(Some(false));
    a.actions.delete(&item);
    assert_eq!(
        a.dialogs.asked(),
        [
            "scope: Delete repeating event (true, true)",
            "notify: Cancellation"
        ]
    );
    assert!(matches!(
        &a.sent()[..],
        [Call::Delete(_, EditScope::ThisAndFollowing, false)]
    ));
}

#[test]
fn deleting_someone_elses_invitation_declines_it() {
    let a = actions();
    let item = a.item(&invitation(mine(), "me@example.com"));
    a.actions.delete(&item);
    let [Call::Respond(_, rsvp, EditScope::ThisEvent)] = &a.sent()[..] else {
        panic!("{:?}", a.sent())
    };
    assert_eq!(rsvp.response, AttendeeResponse::Declined);
    assert!(a.dialogs.asked().is_empty());
}

#[test]
fn answering_a_repeating_invitation_asks_which_but_not_following() {
    let a = actions();
    let mut event = invitation(repeating(mine()), "me@example.com");
    event.attendees[0].comment = Some("Kept".to_owned());
    let item = a.item(&event);
    a.dialogs
        .scopes
        .lock()
        .unwrap()
        .push_back(Some(EditScope::AllEvents));
    a.actions.respond(&item, AttendeeResponse::Accepted, None);
    assert_eq!(
        a.dialogs.asked(),
        ["scope: Reply to repeating event (true, false)"]
    );
    let [Call::Respond(_, rsvp, EditScope::AllEvents)] = &a.sent()[..] else {
        panic!()
    };
    assert_eq!(rsvp.comment.as_deref(), Some("Kept"));

    // With a note: the dialog starts from the current answer and note; an empty note is sent as empty.
    a.dialogs.rsvp.lock().unwrap().push_back(Some(Rsvp {
        response: AttendeeResponse::Tentative,
        comment: None,
    }));
    a.dialogs
        .scopes
        .lock()
        .unwrap()
        .push_back(Some(EditScope::ThisEvent));
    a.actions.respond_with_note(&item);
    assert_eq!(
        a.dialogs.asked()[1],
        "rsvp: Some(NeedsAction) Some(\"Kept\")"
    );
    let Call::Respond(_, rsvp, EditScope::ThisEvent) = &a.sent()[1] else {
        panic!()
    };
    assert_eq!(
        rsvp,
        &Rsvp {
            response: AttendeeResponse::Tentative,
            comment: Some(String::new())
        }
    );
}

fn new_event() -> EventEdit {
    EventEdit {
        summary: Some("New".to_owned()),
        start: Some(EventTime::at(
            at("2026-11-07T09:00:00+01:00"),
            Some("Europe/Warsaw"),
        )),
        end: Some(EventTime::at(
            at("2026-11-07T10:00:00+01:00"),
            Some("Europe/Warsaw"),
        )),
        ..EventEdit::default()
    }
}

/// Kept for parity (docs/RUST-PORT.md, section 7): the calendar is remembered as the last one used before the
/// provider confirms the event (EventActions.cs:92-94).
#[test]
fn creating_remembers_the_calendar_even_when_it_fails() {
    let a = actions();
    let calendars = a.actions.writable_calendars().unwrap();
    let mut edit = new_event();
    edit.guests = Some(vec![GuestEdit {
        email: "guest@other.com".to_owned(),
        is_optional: false,
    }]);
    a.dialogs.notify.lock().unwrap().extend([None, Some(true)]);
    assert!(!a.actions.create(&calendars[0], &edit));
    assert_eq!(a.settings.get().last_calendar, None);

    a.world
        .provider
        .answer(Err(ProviderError::Offline("down".to_owned())));
    assert!(!a.actions.create(&calendars[0], &edit));
    assert_eq!(a.dialogs.asked(), ["notify: Invitation"; 2]);
    assert_eq!(
        a.settings.get().last_calendar.as_deref(),
        Some("google:1|primary")
    );
    assert!(matches!(&a.sent()[..], [Call::Create(_, _, true)]));
}

#[test]
fn new_events_go_to_the_chosen_then_the_last_then_the_main_calendar() {
    let a = actions();
    a.world.calendar(ME, "b-team", false);
    a.world.calendar(ME, "a-team", false);
    let mut read_only = a.world.calendar(ME, "holidays", false);
    read_only.access = CalendarAccess::Reader;
    a.world.save_calendar(&read_only);
    a.world.calendar(ME, "hidden", false);
    a.world
        .store
        .set_calendar_visible(ME, "hidden", false)
        .unwrap();

    let calendars = a.actions.writable_calendars().unwrap();
    let ids: Vec<&str> = calendars.iter().map(|c| c.calendar.id.as_str()).collect();
    assert_eq!(ids, ["primary", "a-team", "b-team"]);
    let chosen = |a: &Actions| a.actions.default_calendar(&calendars).unwrap().calendar.id;
    assert_eq!(chosen(&a), "primary");
    a.settings
        .change(|s| s.last_calendar = Some("google:1|b-team".to_owned()))
        .unwrap();
    assert_eq!(chosen(&a), "b-team");
    a.settings
        .change(|s| s.default_calendar = Some("google:1|a-team".to_owned()))
        .unwrap();
    assert_eq!(chosen(&a), "a-team");
    a.settings
        .change(|s| s.default_calendar = Some("google:1|holidays".to_owned()))
        .unwrap();
    assert_eq!(chosen(&a), "b-team");
}

#[test]
fn the_editor_opens_at_the_next_hour_and_again_after_a_failed_save() {
    let a = actions();
    let calendar = a.actions.writable_calendars().unwrap().remove(0);
    let result = EditorResult {
        calendar: calendar.clone(),
        edit: new_event(),
    };
    a.dialogs
        .editor_results
        .lock()
        .unwrap()
        .extend([Some(result.clone()), Some(result)]);
    a.world
        .provider
        .answer(Err(ProviderError::Offline("down".to_owned())));
    a.actions.new_event(None).unwrap();

    let setup = a.dialogs.editors.lock().unwrap()[0].clone();
    assert_eq!(
        setup.draft,
        Some(NewEventDraft {
            start: clock("2026-11-06T10:00"),
            end: clock("2026-11-06T11:00"),
            all_day: false,
            title: None,
            calendar: Some(calendar),
        })
    );
    assert_eq!(a.errors().len(), 1);
    assert_eq!(a.sent().len(), 2);
    assert!(a.dialogs.editor_results.lock().unwrap().is_empty());
}

#[test]
fn a_new_event_needs_the_network_and_a_calendar() {
    let a = actions();
    let mut primary = a.actions.writable_calendars().unwrap().remove(0).calendar;
    primary.access = CalendarAccess::Reader;
    a.world.save_calendar(&primary);
    a.actions.new_event(None).unwrap();
    a.world
        .platform
        .online
        .store(false, std::sync::atomic::Ordering::Relaxed);
    a.actions.new_event(None).unwrap();
    let titles: Vec<String> = a.errors().into_iter().map(|(t, _)| t).collect();
    assert_eq!(titles, ["No calendar to add to", "You're offline"]);
    assert!(a.dialogs.editors.lock().unwrap().is_empty());
}

#[test]
fn editing_a_changed_occurrence_shows_its_series_rule_and_an_empty_edit_saves_nothing() {
    let a = actions();
    let series = repeating(mine());
    a.world.event(&series);
    let mut changed = timed(
        ME,
        "primary",
        "e_1",
        "2026-11-07T12:00:00+01:00",
        "2026-11-07T13:00:00+01:00",
    );
    changed.recurring_event_id = Some("e".to_owned());
    changed.original_start = Some(series.start.clone());
    let item = a.item(&changed);
    a.dialogs
        .editor_results
        .lock()
        .unwrap()
        .push_back(Some(EditorResult {
            calendar: a.actions.writable_calendars().unwrap().remove(0),
            edit: EventEdit::default(),
        }));
    a.actions.edit(&item).unwrap();
    let setup = a.dialogs.editors.lock().unwrap()[0].clone();
    assert_eq!(setup.series_recurrence, Some(series.recurrence.clone()));
    assert_eq!(setup.existing.unwrap().event, changed);
    assert!(a.sent().is_empty());
}

#[test]
fn guest_notices_follow_what_the_edit_does_to_guests() {
    // A change that adds the first guests is an invitation; one that doesn't affect guests asks nothing.
    let a = actions();
    let item = a.item(&mine());
    let calendar = a.actions.writable_calendars().unwrap().remove(0);
    let mut edit = EventEdit {
        guests: Some(vec![GuestEdit {
            email: "new@other.com".to_owned(),
            is_optional: true,
        }]),
        ..EventEdit::default()
    };
    a.dialogs.notify.lock().unwrap().push_back(Some(false));
    a.dialogs
        .editor_results
        .lock()
        .unwrap()
        .push_back(Some(EditorResult {
            calendar: calendar.clone(),
            edit: edit.clone(),
        }));
    a.actions.edit(&item).unwrap();
    edit = EventEdit {
        color_id: Some("11".to_owned()),
        ..EventEdit::default()
    };
    let item = a.item(&with_guest(mine()));
    a.dialogs
        .editor_results
        .lock()
        .unwrap()
        .push_back(Some(EditorResult { calendar, edit }));
    a.actions.edit(&item).unwrap();
    assert_eq!(
        a.dialogs.asked(),
        [format!("notify: {:?}", GuestNotice::Invitation)]
    );
    assert_eq!(a.sent().len(), 2);
}

/// Past jiff's last moment, where the Rust app's dates end (decided 2026-12-07), a drag isn't saved and snaps back.
#[test]
fn a_drag_past_the_last_date_there_is_snaps_back() {
    let a = actions();
    let item = a.item(&mine());
    assert!(
        !a.actions
            .move_event(&item, clock("9999-12-31T10:00"), clock("9999-12-31T11:00"))
    );
    assert!(a.sent().is_empty());
}

/// Review 1, finding 9: the saving bar can't go out while another change is still being saved. The callback for the
/// bar going out is slowed down, and a second change starts while it runs.
#[test]
fn the_saving_bar_stays_while_a_change_starts_as_another_ends() {
    let a = actions();
    let item = a.item(&mine());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let (ending, ended) = std::sync::mpsc::channel::<()>();
    let ending = Mutex::new(Some(ending));
    let seen = calls.clone();
    let (sync, _) = quick_sync(a.world.platform.clone());
    let edits = Arc::new(EventEditService::new(a.world.services.clone(), sync, || {}));
    let actions = Arc::new(EventActions::new(
        a.world.services.clone(),
        edits,
        a.settings.clone(),
        a.dialogs.clone(),
        move |on| {
            if !on {
                if let Some(ending) = ending.lock().unwrap().take() {
                    let _ = ending.send(());
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            seen.lock().unwrap().push(on);
        },
    ));
    let first = {
        let (actions, item) = (actions.clone(), item.clone());
        std::thread::spawn(move || {
            actions.move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
        })
    };
    ended.recv().unwrap();
    assert!(actions.move_event(&item, clock("2026-11-06T14:00"), clock("2026-11-06T15:00")));
    assert!(first.join().unwrap());
    assert_eq!(*calls.lock().unwrap(), [true, false, true, false]);
}

/// Editing an event whose calendar isn't among the signed-in accounts' (EventActions.cs:105-109) does nothing.
#[test]
fn editing_where_the_calendar_isnt_found_does_nothing() {
    let a = actions();
    let item = a.item(&mine());
    a.world
        .store
        .set_account_state(ME, dayflower_core::model::AccountState::NeedsSignIn)
        .unwrap();
    a.actions.edit(&item).unwrap();
    assert!(a.dialogs.editors.lock().unwrap().is_empty());
    assert!(a.sent().is_empty());
}

/// A changed occurrence whose series can't be read (EventActions.cs:330-342): logged, and the editor opens without the
/// series' rule.
#[test]
fn a_series_that_cant_be_read_leaves_the_editor_without_its_rule() {
    let a = actions();
    let series = repeating(mine());
    a.world.event(&series);
    a.world
        .provider
        .events
        .lock()
        .unwrap()
        .insert(format!("{ME}|primary|e"), Err("broken".to_owned()));
    let mut changed = timed(
        ME,
        "primary",
        "e_1",
        "2026-11-07T12:00:00+01:00",
        "2026-11-07T13:00:00+01:00",
    );
    changed.recurring_event_id = Some("e".to_owned());
    changed.original_start = Some(series.start.clone());
    let item = a.item(&changed);
    a.actions.edit(&item).unwrap();
    let setup = a.dialogs.editors.lock().unwrap()[0].clone();
    assert_eq!(setup.series_recurrence, None);
    assert_eq!(setup.existing.unwrap().event, changed);
}

/// Review 2, finding 2: a panic during a change doesn't leave the saving bar up (C# counts down in `finally`). The
/// edit service's change callback panics once.
#[test]
fn a_panic_during_a_change_takes_the_saving_bar_down() {
    let a = actions();
    let item = a.item(&mine());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let (sync, _) = quick_sync(a.world.platform.clone());
    let panicked = std::sync::atomic::AtomicBool::new(false);
    let edits = Arc::new(EventEditService::new(
        a.world.services.clone(),
        sync,
        move || {
            if !panicked.swap(true, std::sync::atomic::Ordering::SeqCst) {
                panic!("the view's reload failed");
            }
        },
    ));
    let actions = EventActions::new(
        a.world.services.clone(),
        edits,
        a.settings.clone(),
        a.dialogs.clone(),
        move |on| seen.lock().unwrap().push(on),
    );
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        actions.move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
    }));
    assert!(first.is_err());
    assert!(actions.move_event(&item, clock("2026-11-06T14:00"), clock("2026-11-06T15:00")));
    assert_eq!(*calls.lock().unwrap(), [true, false, true, false]);
}

/// Review 3, finding 2: a panic from hiding the saving bar while another panic unwinds doesn't end the app (a panic in
/// a `Drop` during an unwind aborts the process). The caller gets the first panic, and the next change works.
#[test]
fn a_panic_hiding_the_saving_bar_during_another_doesnt_end_the_app() {
    let a = actions();
    let item = a.item(&mine());
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let (sync, _) = quick_sync(a.world.platform.clone());
    let reloaded = std::sync::atomic::AtomicBool::new(false);
    let edits = Arc::new(EventEditService::new(
        a.world.services.clone(),
        sync,
        move || {
            if !reloaded.swap(true, std::sync::atomic::Ordering::SeqCst) {
                panic!("the view's reload failed");
            }
        },
    ));
    let hidden = std::sync::atomic::AtomicBool::new(false);
    let actions = EventActions::new(
        a.world.services.clone(),
        edits,
        a.settings.clone(),
        a.dialogs.clone(),
        move |on| {
            seen.lock().unwrap().push(on);
            if !on && !hidden.swap(true, std::sync::atomic::Ordering::SeqCst) {
                panic!("the bar failed to hide");
            }
        },
    );
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        actions.move_event(&item, clock("2026-11-06T12:00"), clock("2026-11-06T13:00"))
    }));
    let panic = first.expect_err("the change panics");
    assert_eq!(
        panic.downcast_ref::<&str>(),
        Some(&"the view's reload failed")
    );
    assert!(actions.move_event(&item, clock("2026-11-06T14:00"), clock("2026-11-06T15:00")));
    assert_eq!(*calls.lock().unwrap(), [true, false, true, false]);
}

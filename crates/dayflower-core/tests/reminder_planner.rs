// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `ReminderPlannerTests` from the C# tests, one to one. The C# tests build a merged occurrence by hand; Rust builds
//! every one through `merge`, as the app does, with the account order giving the primary the C# test picks. Two
//! Rust-only tests follow: a start given in a time zone, and what an out-of-range error names.

mod common;

use std::collections::HashSet;

use common::{WARSAW, all_day, at, date, override_of, timed, utc};
use dayflower_core::display::duplicate_merger::{MergedOccurrence, merge};
use dayflower_core::model::{
    Attendee, AttendeeResponse, CalendarEvent, EventKey, EventStatus, EventTime, Reminder,
    ReminderMethod, ReminderSettings,
};
use dayflower_core::recurrence::{EventOccurrence, resolve};
use dayflower_core::reminders::reminder_planner::{PlannedReminder, ReminderKind, due, plan};
use jiff::tz::TimeZone;

const TEN_MINUTES: &[Reminder] = &[popup(10)];

const fn popup(minutes_before: i32) -> Reminder {
    Reminder {
        method: ReminderMethod::Popup,
        minutes_before,
    }
}

fn own(reminders: &[Reminder]) -> ReminderSettings {
    ReminderSettings {
        use_default: false,
        overrides: reminders.to_vec(),
    }
}

fn occurrence(e: &CalendarEvent) -> EventOccurrence<'_> {
    EventOccurrence {
        event: e,
        start: e.start.clone(),
        end: e.end.clone(),
        original_start: e.original_start.clone(),
    }
}

/// `One` in the C# tests: an occurrence merged on its own.
fn one(o: EventOccurrence<'_>) -> MergedOccurrence<'_> {
    merge([o], |_| 0)
        .pop()
        .expect("one occurrence merges into one")
}

/// `Single` in the C# tests.
fn single(e: &CalendarEvent) -> MergedOccurrence<'_> {
    one(occurrence(e))
}

fn meeting(id: &str) -> CalendarEvent {
    CalendarEvent {
        ical_uid: Some(format!("{id}@google.com")),
        ..timed(
            id,
            "2026-11-06T10:00:00+01:00",
            "2026-11-06T10:30:00+01:00",
            Some(WARSAW),
            &[],
        )
    }
}

fn answered(e: CalendarEvent, response: AttendeeResponse) -> CalendarEvent {
    CalendarEvent {
        attendees: vec![Attendee {
            email: Some("me@example.com".to_owned()),
            response,
            is_self: true,
            ..Attendee::default()
        }],
        ..e
    }
}

fn on_account(e: CalendarEvent, account: &str) -> CalendarEvent {
    CalendarEvent {
        key: EventKey::new(account, "primary", &e.key.event_id),
        ..e
    }
}

fn warsaw() -> TimeZone {
    TimeZone::get(WARSAW).unwrap()
}

/// `Plan` in the C# tests: the calendar's defaults are 10 minutes, in Warsaw.
fn plan_of<'a>(
    occurrences: &'a [MergedOccurrence<'a>],
    starting_now: bool,
    meetings: bool,
) -> Vec<PlannedReminder> {
    plan(
        occurrences,
        |_, _| TEN_MINUTES,
        |_| meetings,
        starting_now,
        &warsaw(),
    )
    .expect("every reminder is in range")
}

fn minutes(plan: &[PlannedReminder]) -> Vec<i32> {
    plan.iter().map(|r| r.minutes_before).collect()
}

fn kinds(plan: &[PlannedReminder]) -> Vec<ReminderKind> {
    plan.iter().map(|r| r.kind).collect()
}

#[test]
fn event_using_defaults_gets_its_calendars_reminders() {
    let e = meeting("m");
    let merged = [single(&e)];

    let plan = plan_of(&merged, false, true);

    let [only] = &plan[..] else {
        panic!("one reminder: {plan:?}")
    };
    assert_eq!(only.fire_at, at("2026-11-06T08:50:00Z"));
    assert_eq!(only.event_end, at("2026-11-06T09:30:00Z"));
    assert_eq!(only.kind, ReminderKind::Reminder);
}

#[test]
fn event_with_its_own_reminders_uses_only_the_popup_ones() {
    let reminders = own(&[
        popup(30),
        Reminder {
            method: ReminderMethod::Email,
            minutes_before: 60,
        },
        popup(5),
    ]);
    let e = CalendarEvent {
        reminders,
        ..meeting("m")
    };
    let merged = [single(&e)];

    let plan = plan_of(&merged, false, true);

    assert_eq!(minutes(&plan), [30, 5]);
}

#[test]
fn event_with_reminders_turned_off_gets_none() {
    let e = CalendarEvent {
        reminders: own(&[]),
        ..meeting("m")
    };
    let merged = [single(&e)];

    assert!(plan_of(&merged, false, true).is_empty());
}

#[test]
fn declined_events_dont_remind() {
    let e = answered(meeting("m"), AttendeeResponse::Declined);
    let merged = [single(&e)];

    assert!(plan_of(&merged, true, true).is_empty());
}

#[test]
fn all_day_reminder_counts_from_local_midnight() {
    let e = CalendarEvent {
        reminders: own(&[popup(15 * 60)]),
        ..all_day("trip", date(2026, 11, 9), date(2026, 11, 10), &[])
    };
    let merged = [single(&e)];

    let plan = plan_of(&merged, false, true);

    let [only] = &plan[..] else {
        panic!("one reminder: {plan:?}")
    };
    assert_eq!(only.fire_at, at("2026-11-08T09:00:00+01:00")); // 9:00 the day before, in Warsaw
}

#[test]
fn all_day_event_using_defaults_gets_none_because_google_doesnt_share_them() {
    let e = all_day("holiday", date(2026, 11, 11), date(2026, 11, 12), &[]);
    let merged = [single(&e)];

    assert!(plan_of(&merged, false, true).is_empty());
}

#[test]
fn meeting_on_two_accounts_reminds_once_per_distinct_time() {
    let personal = CalendarEvent {
        reminders: own(&[popup(10)]),
        ..on_account(meeting("m"), "google:p")
    };
    let work = CalendarEvent {
        reminders: own(&[popup(10), popup(1)]),
        ..on_account(meeting("m"), "google:w")
    };
    // The C# test makes work's copy the primary; the account order does here.
    let merged = merge([occurrence(&work), occurrence(&personal)], |account| {
        i32::from(account != "google:w")
    });

    let plan = plan_of(&merged, false, true);

    assert_eq!(minutes(&plan), [10, 1]);
    let keys: HashSet<&str> = plan.iter().map(|r| r.occurrence_key.as_str()).collect();
    assert_eq!(keys.len(), 1);
}

#[test]
fn meetings_get_a_starting_now_alert_unless_a_reminder_is_already_at_the_start() {
    let m = meeting("m");
    let at_start_event = CalendarEvent {
        reminders: own(&[popup(0)]),
        ..meeting("m")
    };
    let merged = [single(&m)];
    let at_start_merged = [single(&at_start_event)];

    let plan = plan_of(&merged, true, true);
    let at_start = plan_of(&at_start_merged, true, true);
    let not_a_meeting = plan_of(&merged, true, false);

    assert_eq!(
        kinds(&plan),
        [ReminderKind::Reminder, ReminderKind::StartingNow]
    );
    assert_eq!(plan[1].fire_at, at("2026-11-06T09:00:00Z"));
    assert_eq!(kinds(&at_start), [ReminderKind::Reminder]);
    assert_eq!(kinds(&not_a_meeting), [ReminderKind::Reminder]);
}

fn daily() -> CalendarEvent {
    timed(
        "daily",
        "2026-11-02T09:00:00+01:00",
        "2026-11-02T09:15:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=DAILY;COUNT=3"],
    )
}

#[test]
fn each_occurrence_of_a_series_has_its_own_reminders() {
    let events = [daily()];
    let merged: Vec<_> = resolve(
        &events,
        utc(2026, 11, 1, 0),
        utc(2026, 11, 10, 0),
        |_, _| {},
    )
    .into_iter()
    .map(one)
    .collect();

    let plan = plan_of(&merged, false, true);

    let keys: HashSet<&str> = plan.iter().map(|r| r.occurrence_key.as_str()).collect();
    assert_eq!(keys.len(), 3);
    assert_eq!(plan[1].fire_at, at("2026-11-03T07:50:00Z"));
}

/// `PlanFor` in the C# test: the reminders of `events` on 3 November.
fn plan_on_3_november(events: &[CalendarEvent]) -> Vec<MergedOccurrence<'_>> {
    resolve(events, utc(2026, 11, 3, 0), utc(2026, 11, 4, 0), |_, _| {})
        .into_iter()
        .map(one)
        .collect()
}

#[test]
fn a_moved_occurrence_reminds_again_at_its_new_time() {
    let series = daily();
    let moved = override_of(
        &series,
        "daily_20261103T080000Z",
        "2026-11-03T09:00:00+01:00",
        "2026-11-03T14:00:00+01:00",
        "2026-11-03T14:15:00+01:00",
        EventStatus::Confirmed,
    );
    let before = [series.clone()];
    let after = [series, moved];
    let before_merged = plan_on_3_november(&before);
    let after_merged = plan_on_3_november(&after);

    // The 8:50 reminder was shown, then the meeting was moved to 14:00.
    let shown: HashSet<String> = plan_of(&before_merged, false, true)
        .into_iter()
        .map(|r| r.key)
        .collect();
    let after_plan = plan_of(&after_merged, false, true);
    let due = due(
        &after_plan,
        &shown,
        at("2026-11-03T13:55:00+01:00").timestamp(),
    );

    let [only] = &due[..] else {
        panic!("one due: {due:?}")
    };
    assert_eq!(only.fire_at, at("2026-11-03T13:50:00+01:00"));
    // An occurrence that wasn't moved keeps the key it had, so updating the app doesn't show its reminders again.
    let [shown_key] = &shown.iter().collect::<Vec<_>>()[..] else {
        panic!("one shown: {shown:?}")
    };
    assert!(
        shown_key.ends_with("|daily|2026-11-03T08:00:00Z@10"),
        "{shown_key}"
    );
}

#[test]
fn due_skips_what_was_shown_and_events_that_have_ended() {
    let (a, b) = (meeting("a"), meeting("b"));
    let merged = [single(&a), single(&b)];
    let plan = plan_of(&merged, false, true);
    let shown: HashSet<String> = plan
        .iter()
        .filter(|r| r.key.contains("|a|"))
        .map(|r| r.key.clone())
        .collect();
    assert_eq!(shown.len(), 1);

    let due_during = due(&plan, &shown, at("2026-11-06T09:05:00Z").timestamp());
    let due_after = due(
        &plan,
        &HashSet::new(),
        at("2026-11-06T09:31:00Z").timestamp(),
    );
    let due_before = due(
        &plan,
        &HashSet::new(),
        at("2026-11-06T08:49:00Z").timestamp(),
    );

    let [only] = &due_during[..] else {
        panic!("one due: {due_during:?}")
    };
    assert!(only.key.contains("|b|"), "{}", only.key);
    assert!(due_after.is_empty());
    assert!(due_before.is_empty());
}

#[test]
fn missed_reminders_catch_up_with_only_the_latest_per_occurrence() {
    // Asleep from 8:00 to 9:05 UTC: the 30- and 10-minute reminders and the start alert were all missed.
    let e = CalendarEvent {
        reminders: own(&[popup(30), popup(10)]),
        ..meeting("m")
    };
    let merged = [single(&e)];
    let plan = plan_of(&merged, true, true);

    let due = due(
        &plan,
        &HashSet::new(),
        at("2026-11-06T09:05:00Z").timestamp(),
    );

    let [only] = &due[..] else {
        panic!("one due: {due:?}")
    };
    assert_eq!(only.kind, ReminderKind::StartingNow);
}

/// Rust only: a start that carries an IANA zone rather than a fixed offset. C# holds it as a `DateTimeOffset`, so a
/// reminder before it keeps the start's offset, and the app saves that text; jiff would otherwise take the zone's
/// offset at the reminder's time, an hour earlier here, before the spring change.
#[test]
fn a_reminder_keeps_the_offset_of_a_start_given_in_a_time_zone() {
    let start = at("2026-03-29T03:30:00+02:00").with_time_zone(warsaw());
    let end = at("2026-03-29T04:00:00+02:00").with_time_zone(warsaw());
    let e = CalendarEvent {
        start: EventTime::at(start, Some(WARSAW)),
        end: EventTime::at(end, Some(WARSAW)),
        reminders: own(&[popup(60)]),
        ..meeting("m")
    };
    let merged = [single(&e)];

    let plan = plan_of(&merged, false, true);

    let [only] = &plan[..] else {
        panic!("one reminder: {plan:?}")
    };
    let text = |t: &jiff::ZonedDateTime| t.strftime("%Y-%m-%dT%H:%M:%S%:z").to_string();
    assert_eq!(text(&only.fire_at), "2026-03-29T02:30:00+02:00");
    assert_eq!(text(&only.event_end), "2026-03-29T04:00:00+02:00");
}

/// Rust only: where planning fails, the error names the occurrence's key.
#[test]
fn an_out_of_range_reminder_names_its_occurrence() {
    let fine = CalendarEvent {
        reminders: own(&[popup(10)]),
        ..meeting("m")
    };
    let early = CalendarEvent {
        reminders: own(&[popup(10)]),
        ..timed(
            "early",
            "0001-01-01T00:05:00Z",
            "0001-01-01T00:30:00Z",
            None,
            &[],
        )
    };
    let last = CalendarEvent {
        reminders: own(&[popup(60)]),
        ..all_day("day", date(9999, 12, 31), date(9999, 12, 30), &[])
    };
    let before_year_1 = [single(&fine), single(&early)];
    let past_jiff = [single(&last)];

    let error = |merged| {
        plan(merged, |_, _| TEN_MINUTES, |_| false, false, &warsaw())
            .unwrap_err()
            .key
    };

    assert_eq!(
        error(&before_year_1),
        "google:1|primary|early|0001-01-01T00:05:00Z"
    );
    assert_eq!(error(&past_jiff), "google:1|primary|day|9999-12-31");
}

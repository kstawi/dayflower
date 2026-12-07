// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `OccurrenceResolverTests`, one to one.

mod common;

use common::{WARSAW, override_of, timed, utc};
use dayflower_core::model::{CalendarEvent, EventStatus};
use dayflower_core::recurrence::resolve;

fn daily() -> CalendarEvent {
    timed(
        "daily",
        "2026-11-02T09:00:00+01:00",
        "2026-11-02T09:15:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=DAILY;COUNT=5"],
    )
}

fn day_of(o: &dayflower_core::recurrence::EventOccurrence<'_>) -> i8 {
    o.start.moment().unwrap().day()
}

#[test]
fn moved_occurrence_replaces_the_scheduled_one() {
    let daily = daily();
    let moved = override_of(
        &daily,
        "daily_20261104",
        "2026-11-04T09:00:00+01:00",
        "2026-11-04T11:00:00+01:00",
        "2026-11-04T11:30:00+01:00",
        EventStatus::Confirmed,
    );
    let events = [daily, moved];
    let result = resolve(&events, utc(2026, 11, 2, 0), utc(2026, 11, 7, 0), |_, _| {});

    assert_eq!(result.len(), 5);
    let wednesdays: Vec<_> = result.iter().filter(|o| day_of(o) == 4).collect();
    let [wednesday] = wednesdays.as_slice() else {
        panic!("one occurrence on the 4th, not {wednesdays:?}")
    };
    assert!(std::ptr::eq(wednesday.event, &events[1]));
    assert_eq!(wednesday.start.moment().unwrap().hour(), 11);
    assert_eq!(
        wednesday.original_start.as_ref().unwrap().occurrence_key(),
        "2026-11-04T08:00:00Z"
    );
}

#[test]
fn a_series_whose_rule_cant_be_read_is_skipped_and_reported() {
    let broken = timed(
        "broken",
        "2026-11-02T10:00:00+01:00",
        "2026-11-02T10:30:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=SOMETIMES"],
    );
    let events = [daily(), broken];
    let mut skipped = Vec::new();
    let result = resolve(&events, utc(2026, 11, 2, 0), utc(2026, 11, 7, 0), |e, _| {
        skipped.push(e.key.event_id.clone());
    });

    assert_eq!(result.len(), 5);
    assert_eq!(skipped, ["broken"]);
}

#[test]
fn cancelled_occurrence_disappears() {
    let daily = daily();
    let cancelled = override_of(
        &daily,
        "daily_20261103",
        "2026-11-03T09:00:00+01:00",
        "2026-11-03T09:00:00+01:00",
        "2026-11-03T09:15:00+01:00",
        EventStatus::Cancelled,
    );
    let events = [daily, cancelled];
    let result = resolve(&events, utc(2026, 11, 2, 0), utc(2026, 11, 7, 0), |_, _| {});

    assert_eq!(result.iter().map(day_of).collect::<Vec<_>>(), [2, 4, 5, 6]);
}

#[test]
fn occurrence_moved_out_of_the_range_shows_in_neither_place() {
    let daily = daily();
    let moved_away = override_of(
        &daily,
        "daily_20261102",
        "2026-11-02T09:00:00+01:00",
        "2026-11-20T09:00:00+01:00",
        "2026-11-20T09:15:00+01:00",
        EventStatus::Confirmed,
    );
    let events = [daily, moved_away];
    let result = resolve(&events, utc(2026, 11, 2, 0), utc(2026, 11, 3, 0), |_, _| {});

    assert!(result.is_empty(), "{result:?}");
}

#[test]
fn one_off_events_are_filtered_to_the_range_and_cancelled_ones_dropped() {
    let inside = timed(
        "inside",
        "2026-11-06T09:00:00+01:00",
        "2026-11-06T10:00:00+01:00",
        Some(WARSAW),
        &[],
    );
    let outside = timed(
        "outside",
        "2026-11-16T09:00:00+01:00",
        "2026-11-16T10:00:00+01:00",
        Some(WARSAW),
        &[],
    );
    let cancelled = CalendarEvent {
        status: EventStatus::Cancelled,
        ..timed(
            "cancelled",
            "2026-11-06T12:00:00+01:00",
            "2026-11-06T13:00:00+01:00",
            Some(WARSAW),
            &[],
        )
    };
    let events = [inside, outside, cancelled];
    let result = resolve(&events, utc(2026, 11, 2, 0), utc(2026, 11, 9, 0), |_, _| {});

    let [only] = result.as_slice() else {
        panic!("one occurrence, not {result:?}")
    };
    assert!(std::ptr::eq(only.event, &events[0]));
}

#[test]
fn results_are_in_start_order() {
    let late = timed(
        "late",
        "2026-11-02T18:00:00+01:00",
        "2026-11-02T19:00:00+01:00",
        Some(WARSAW),
        &[],
    );
    let early = timed(
        "early",
        "2026-11-02T07:00:00+01:00",
        "2026-11-02T08:00:00+01:00",
        Some(WARSAW),
        &[],
    );
    let events = [late, daily(), early];
    let result = resolve(&events, utc(2026, 11, 2, 0), utc(2026, 11, 3, 0), |_, _| {});

    let ids: Vec<_> = result
        .iter()
        .map(|o| o.event.key.event_id.as_str())
        .collect();
    assert_eq!(ids, ["early", "daily", "late"]);
}

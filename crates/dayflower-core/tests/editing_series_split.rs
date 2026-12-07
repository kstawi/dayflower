// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `SeriesSplitTests` from the C# tests, one to one.

mod common;

use common::{WARSAW, at, date, timed, utc};
use dayflower_core::editing::series_split::{continue_after, end_before, occurrences_before};
use dayflower_core::model::{CalendarEvent, EventKey, EventTime};
use dayflower_core::recurrence::resolve;

fn lines(lines: &[&str]) -> Vec<String> {
    lines.iter().map(|line| (*line).to_owned()).collect()
}

fn warsaw(iso: &str) -> EventTime {
    EventTime::at(at(iso), Some(WARSAW))
}

fn daily() -> CalendarEvent {
    timed(
        "daily",
        "2026-11-02T09:00:00+01:00",
        "2026-11-02T09:15:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=DAILY;COUNT=10"],
    )
}

#[test]
fn original_series_ends_just_before_the_split() {
    let lines = end_before(
        &lines(&[
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=20",
            "EXDATE;TZID=Europe/Warsaw:20261111T090000",
        ]),
        &warsaw("2026-11-16T09:00:00+01:00"),
    )
    .unwrap();

    assert_eq!(
        lines,
        [
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;UNTIL=20261116T075959Z",
            "EXDATE;TZID=Europe/Warsaw:20261111T090000"
        ]
    );
}

#[test]
fn all_day_series_ends_the_day_before() {
    let lines = end_before(
        &lines(&["RRULE:FREQ=DAILY;UNTIL=20270101"]),
        &EventTime::all_day(date(2026, 11, 20)),
    )
    .unwrap();

    assert_eq!(lines, ["RRULE:FREQ=DAILY;UNTIL=20261119"]);
}

#[test]
fn new_series_gets_the_remaining_count() {
    assert_eq!(
        continue_after(&lines(&["RRULE:FREQ=DAILY;COUNT=10"]), 3),
        Ok(lines(&["RRULE:FREQ=DAILY;COUNT=7"]))
    );
    assert_eq!(
        continue_after(&lines(&["RRULE:FREQ=WEEKLY;BYDAY=FR"]), 3),
        Ok(lines(&["RRULE:FREQ=WEEKLY;BYDAY=FR"]))
    );
}

#[test]
fn occurrences_before_the_split_are_counted() {
    let series = daily();

    assert_eq!(
        occurrences_before(&series, &warsaw("2026-11-06T09:00:00+01:00")),
        Ok(4)
    );
    assert_eq!(occurrences_before(&series, &series.start), Ok(0));
}

#[test]
fn split_series_together_have_the_same_occurrences() {
    let series = daily();
    let split = warsaw("2026-11-06T09:00:00+01:00");
    let before = CalendarEvent {
        recurrence: end_before(&series.recurrence, &split).unwrap(),
        ..series.clone()
    };
    let after = CalendarEvent {
        key: EventKey {
            event_id: "daily_new".into(),
            ..series.key.clone()
        },
        start: split.clone(),
        end: warsaw("2026-11-06T09:15:00+01:00"),
        recurrence: continue_after(
            &series.recurrence,
            occurrences_before(&series, &split).unwrap(),
        )
        .unwrap(),
        ..series.clone()
    };
    let events = [before, after];

    let all = resolve(
        &events,
        utc(2026, 11, 1, 0),
        utc(2026, 12, 1, 0),
        |e, error| panic!("{} skipped: {error}", e.key.event_id),
    );

    assert_eq!(
        all.iter()
            .map(|o| o.start.moment().unwrap().day())
            .collect::<Vec<_>>(),
        (2..=11).collect::<Vec<i8>>()
    );
}

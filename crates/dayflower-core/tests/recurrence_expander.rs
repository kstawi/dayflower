// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `RecurrenceExpanderTests`, one to one.

mod common;

use common::{WARSAW, all_day, date, timed, utc};
use dayflower_core::recurrence::expand;
use jiff::SignedDuration;
use jiff::tz::Offset;

#[test]
fn weekly_meeting_keeps_its_local_time_across_the_october_clock_change() {
    // Mondays and Wednesdays 09:00-09:30 in Warsaw. Clocks go back on Sunday 25 October 2026.
    let series = timed(
        "standup",
        "2026-10-19T09:00:00+02:00",
        "2026-10-19T09:30:00+02:00",
        Some(WARSAW),
        &["RRULE:FREQ=WEEKLY;BYDAY=MO,WE"],
    );
    let occurrences = expand(&series, utc(2026, 10, 19, 0), utc(2026, 11, 2, 0)).unwrap();
    let starts: Vec<_> = occurrences
        .iter()
        .map(|o| o.start.moment().unwrap())
        .collect();

    assert_eq!(
        starts.iter().map(|s| s.timestamp()).collect::<Vec<_>>(),
        [
            utc(2026, 10, 19, 7),
            utc(2026, 10, 21, 7),
            utc(2026, 10, 26, 8),
            utc(2026, 10, 28, 8)
        ]
    );
    assert!(starts.iter().all(|s| s.hour() == 9));
    assert_eq!(
        starts.last().unwrap().offset(),
        Offset::from_hours(1).unwrap()
    );
    assert!(occurrences.iter().all(|o| {
        o.end
            .moment()
            .unwrap()
            .timestamp()
            .duration_since(o.start.moment().unwrap().timestamp())
            == SignedDuration::from_mins(30)
    }));
}

#[test]
fn excluded_dates_are_skipped() {
    let series = timed(
        "daily",
        "2026-11-06T09:00:00+01:00",
        "2026-11-06T10:00:00+01:00",
        Some(WARSAW),
        &[
            "RRULE:FREQ=DAILY;COUNT=5",
            "EXDATE;TZID=Europe/Warsaw:20261108T090000",
        ],
    );
    let occurrences = expand(&series, utc(2026, 11, 1, 0), utc(2026, 12, 1, 0)).unwrap();

    let days: Vec<_> = occurrences
        .iter()
        .map(|o| o.start.moment().unwrap().day())
        .collect();
    assert_eq!(days, [6, 7, 9, 10]);
}

#[test]
fn until_in_utc_ends_the_series() {
    let series = timed(
        "weekly",
        "2026-11-02T15:00:00+01:00",
        "2026-11-02T16:00:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=WEEKLY;UNTIL=20261116T225959Z"],
    );
    let occurrences = expand(&series, utc(2026, 11, 1, 0), utc(2027, 1, 1, 0)).unwrap();

    let days: Vec<_> = occurrences
        .iter()
        .map(|o| o.start.moment().unwrap().day())
        .collect();
    assert_eq!(days, [2, 9, 16]);
}

#[test]
fn yearly_all_day_event_repeats_on_its_date() {
    let birthday = all_day(
        "birthday",
        date(2020, 3, 15),
        date(2020, 3, 16),
        &["RRULE:FREQ=YEARLY"],
    );
    let occurrences = expand(&birthday, utc(2026, 1, 1, 0), utc(2027, 1, 1, 0)).unwrap();

    let [only] = occurrences.as_slice() else {
        panic!("one occurrence, not {occurrences:?}")
    };
    assert_eq!(only.start.date(), Some(date(2026, 3, 15)));
    assert_eq!(only.end.date(), Some(date(2026, 3, 16)));
}

#[test]
fn last_friday_of_the_month() {
    let series = timed(
        "review",
        "2026-10-30T14:00:00+01:00",
        "2026-10-30T15:00:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=MONTHLY;BYDAY=-1FR"],
    );
    let occurrences = expand(&series, utc(2026, 10, 1, 0), utc(2027, 1, 1, 0)).unwrap();

    let days: Vec<_> = occurrences
        .iter()
        .map(|o| o.start.moment().unwrap().date())
        .collect();
    assert_eq!(
        days,
        [date(2026, 10, 30), date(2026, 11, 27), date(2026, 12, 25)]
    );
}

#[test]
fn occurrence_that_started_before_the_range_but_is_still_going_is_included() {
    // Every night 23:00-01:00 UTC; the range starts at midnight.
    let series = timed(
        "night",
        "2026-11-01T23:00:00Z",
        "2026-11-02T01:00:00Z",
        Some("UTC"),
        &["RRULE:FREQ=DAILY"],
    );
    let occurrences = expand(&series, utc(2026, 11, 5, 0), utc(2026, 11, 6, 0)).unwrap();

    let starts: Vec<_> = occurrences
        .iter()
        .map(|o| o.start.moment().unwrap().timestamp())
        .collect();
    assert_eq!(starts, [utc(2026, 11, 4, 23), utc(2026, 11, 5, 23)]);
}

#[test]
fn infinite_series_is_limited_to_the_range() {
    let series = timed(
        "forever",
        "2020-01-01T08:00:00+01:00",
        "2020-01-01T08:15:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=DAILY"],
    );
    let occurrences = expand(&series, utc(2026, 11, 1, 0), utc(2026, 11, 8, 0)).unwrap();

    assert_eq!(occurrences.len(), 7);
}

#[test]
fn event_without_recurrence_has_no_occurrences() {
    let single = timed(
        "once",
        "2026-11-06T09:00:00+01:00",
        "2026-11-06T10:00:00+01:00",
        Some(WARSAW),
        &[],
    );

    assert!(
        expand(&single, utc(2026, 11, 1, 0), utc(2026, 12, 1, 0))
            .unwrap()
            .is_empty()
    );
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `SeriesShiftTests` from the C# tests, one to one. C# compares the moves as `DateTimeOffset`s, which are equal when
//! they are the same instant; so are these.

mod common;

use common::{WARSAW, all_day, at, date, timed};
use dayflower_core::editing::series_shift::move_series;
use dayflower_core::model::EventTime;

fn warsaw(iso: &str) -> EventTime {
    EventTime::at(at(iso), Some(WARSAW))
}

fn instant(time: &EventTime) -> jiff::Timestamp {
    time.moment().expect("a timed result").timestamp()
}

#[test]
fn moving_an_occurrence_later_moves_the_series_by_the_same_local_time() {
    // Series started in October (summer time); the November occurrence moves from 09:00 to 11:30, 45 minutes long.
    let series = timed(
        "s",
        "2026-10-19T09:00:00+02:00",
        "2026-10-19T09:30:00+02:00",
        Some(WARSAW),
        &["RRULE:FREQ=WEEKLY;BYDAY=MO"],
    );

    let (start, end) = move_series(
        &series,
        &warsaw("2026-11-16T09:00:00+01:00"),
        &warsaw("2026-11-16T11:30:00+01:00"),
        &warsaw("2026-11-16T12:15:00+01:00"),
    )
    .unwrap();

    assert_eq!(instant(&start), at("2026-10-19T11:30:00+02:00").timestamp());
    assert_eq!(instant(&end), at("2026-10-19T12:15:00+02:00").timestamp());
}

#[test]
fn moving_an_occurrence_to_another_day_moves_the_series_start_by_days() {
    let series = timed(
        "s",
        "2026-11-02T09:00:00+01:00",
        "2026-11-02T09:30:00+01:00",
        Some(WARSAW),
        &["RRULE:FREQ=WEEKLY;BYDAY=MO"],
    );

    let (start, _) = move_series(
        &series,
        &warsaw("2026-11-16T09:00:00+01:00"),
        &warsaw("2026-11-17T09:00:00+01:00"),
        &warsaw("2026-11-17T09:30:00+01:00"),
    )
    .unwrap();

    assert_eq!(instant(&start), at("2026-11-03T09:00:00+01:00").timestamp());
}

#[test]
fn all_day_series_moves_by_days() {
    let series = all_day(
        "a",
        date(2026, 11, 2),
        date(2026, 11, 3),
        &["RRULE:FREQ=WEEKLY"],
    );

    let (start, end) = move_series(
        &series,
        &EventTime::all_day(date(2026, 11, 16)),
        &EventTime::all_day(date(2026, 11, 18)),
        &EventTime::all_day(date(2026, 11, 20)),
    )
    .unwrap();

    assert_eq!(start.date(), Some(date(2026, 11, 4)));
    assert_eq!(end.date(), Some(date(2026, 11, 6)));
}

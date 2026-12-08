// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `LocalSpanTests` from the C# tests, one to one, and two Rust-only tests of `local_days::start_utc`.

mod common;

use common::{at, date};
use dayflower_core::display::{LocalSpan, local_days};
use dayflower_core::model::EventTime;
use jiff::tz::TimeZone;

fn warsaw() -> TimeZone {
    TimeZone::get("Europe/Warsaw").unwrap()
}

fn timed(start: &str, end: &str) -> LocalSpan {
    LocalSpan::of(
        &EventTime::at(at(start), None),
        &EventTime::at(at(end), None),
        &warsaw(),
    )
    .expect("a timed event has a span")
}

#[test]
fn timed_event_is_shown_in_the_viewers_zone() {
    let span = timed("2026-11-06T15:00:00Z", "2026-11-06T16:00:00Z");

    assert_eq!(span.start, date(2026, 11, 6).at(16, 0, 0, 0));
    assert_eq!(span.end, date(2026, 11, 6).at(17, 0, 0, 0));
    assert!(!span.is_all_day_like());
}

#[test]
fn all_day_event_covers_its_days() {
    let span = LocalSpan::of(
        &EventTime::all_day(date(2026, 11, 9)),
        &EventTime::all_day(date(2026, 11, 11)),
        &warsaw(),
    )
    .expect("the event ends by 31 December 9999");

    assert!(span.is_all_day_like());
    assert_eq!(span.first_day(), date(2026, 11, 9));
    assert_eq!(span.last_day(), date(2026, 11, 10));
    assert!(span.overlaps_days(date(2026, 11, 10), date(2026, 11, 11)));
    assert!(!span.overlaps_days(date(2026, 11, 11), date(2026, 11, 12)));
}

#[test]
fn timed_event_of_a_day_or_more_goes_in_the_all_day_area() {
    let span = timed("2026-11-20T00:00:00+01:00", "2026-11-21T00:00:00+01:00");

    assert!(span.is_all_day_like());
    assert_eq!(span.first_day(), span.last_day());
}

#[test]
fn event_ending_at_midnight_doesnt_touch_the_next_day() {
    let span = timed("2026-11-06T22:00:00+01:00", "2026-11-07T00:00:00+01:00");

    assert_eq!(span.last_day(), date(2026, 11, 6));
}

#[test]
fn local_midnight_converts_to_utc() {
    assert_eq!(
        local_days::start_utc(date(2026, 11, 6), &warsaw()),
        at("2026-11-05T23:00:00Z").timestamp()
    );
    assert_eq!(
        local_days::start_utc(date(2026, 7, 6), &warsaw()),
        at("2026-07-05T22:00:00Z").timestamp()
    );
}

/// Rust only: in IANA's data Samoa skipped all of 30 December 2011 when it moved across the date line (the Windows
/// data the C# app uses doesn't), so that day starts when the clocks start again, at midnight of the 31st.
#[test]
fn a_day_skipped_entirely_starts_when_the_clocks_start_again() {
    let apia = TimeZone::get("Pacific/Apia").unwrap();

    assert_eq!(
        local_days::start_utc(date(2011, 12, 30), &apia),
        at("2011-12-31T00:00:00+14:00").timestamp()
    );
}

/// Rust only: C# has no days before the year 1, and clamps to its first moment there; Rust does the same for every
/// earlier day, including the first ones, whose midnight east of UTC is before jiff's first instant.
#[test]
fn days_before_the_year_1_start_at_dotnets_first_moment() {
    let far_east = TimeZone::get("Etc/GMT-14").unwrap();
    let first = at("0001-01-01T00:00:00Z").timestamp();

    assert_eq!(local_days::start_utc(date(-5000, 6, 1), &far_east), first);
    assert_eq!(local_days::start_utc(date(-9999, 1, 1), &far_east), first);
}

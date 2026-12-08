// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `CalendarPeriodTests` from the C# tests, one to one; each `[Theory]` is one test with a table of its rows.

mod common;

use common::date;
use dayflower_core::calendar::{CalendarPeriod, CalendarViewKind};
use jiff::ToSpan;
use jiff::civil::{Date, Weekday};

/// Friday 6 November 2026.
const FRIDAY: Date = date(2026, 11, 6);

#[test]
fn week_starts_on_the_regional_first_day() {
    let rows = [
        (Weekday::Monday, date(2026, 11, 2)),
        (Weekday::Sunday, date(2026, 11, 1)),
        (Weekday::Saturday, date(2026, 10, 31)),
        (Weekday::Friday, date(2026, 11, 6)),
    ];
    for (first_day, start) in rows {
        let period = CalendarPeriod::new(CalendarViewKind::Week, FRIDAY, first_day);

        assert_eq!(period.start(), start, "first day {first_day:?}");
        assert_eq!(
            period.end(),
            period.start() + 7.days(),
            "first day {first_day:?}"
        );
    }
}

#[test]
fn day_covers_one_day() {
    let period = CalendarPeriod::new(CalendarViewKind::Day, FRIDAY, Weekday::Monday);

    assert_eq!(period.start(), FRIDAY);
    assert_eq!(period.end(), FRIDAY + 1.day());
}

#[test]
fn month_covers_the_calendar_month() {
    let period = CalendarPeriod::new(CalendarViewKind::Month, FRIDAY, Weekday::Monday);

    assert_eq!(period.start(), date(2026, 11, 1));
    assert_eq!(period.end(), date(2026, 12, 1));
}

#[test]
fn agenda_starts_on_the_anchor() {
    let period = CalendarPeriod::new(CalendarViewKind::Agenda, FRIDAY, Weekday::Monday);

    assert_eq!(period.start(), FRIDAY);
    assert_eq!(period.end(), FRIDAY + CalendarPeriod::AGENDA_DAYS.days());
}

#[test]
fn next_moves_the_anchor_by_one_view() {
    let rows = [
        (CalendarViewKind::Day, date(2026, 11, 7)),
        (CalendarViewKind::Week, date(2026, 11, 13)),
        (CalendarViewKind::Month, date(2026, 12, 6)),
        (CalendarViewKind::Agenda, date(2026, 12, 6)),
    ];
    for (kind, anchor) in rows {
        let next = CalendarPeriod::new(kind, FRIDAY, Weekday::Monday).next();

        assert_eq!(next.anchor(), anchor, "{kind:?}");
        assert_eq!(next.kind(), kind);
    }
}

#[test]
fn previous_undoes_next() {
    let period = CalendarPeriod::new(CalendarViewKind::Week, FRIDAY, Weekday::Monday);

    assert_eq!(period.next().previous(), period);
}

#[test]
fn next_month_from_the_31st_lands_on_the_last_day() {
    let period = CalendarPeriod::new(CalendarViewKind::Month, date(2027, 1, 31), Weekday::Monday);

    assert_eq!(period.next().anchor(), date(2027, 2, 28));
}

#[test]
fn switching_view_keeps_the_anchor() {
    let week = CalendarPeriod::new(CalendarViewKind::Month, FRIDAY, Weekday::Monday)
        .with_kind(CalendarViewKind::Week);

    assert_eq!(week.anchor(), FRIDAY);
    assert!(week.contains(FRIDAY));
}

#[test]
fn contains_excludes_the_end() {
    let period = CalendarPeriod::new(CalendarViewKind::Day, FRIDAY, Weekday::Monday);

    assert!(period.contains(FRIDAY));
    assert!(!period.contains(FRIDAY + 1.day()));
    assert!(!period.contains(FRIDAY - 1.day()));
}

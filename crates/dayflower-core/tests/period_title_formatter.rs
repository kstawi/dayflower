// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `PeriodTitleFormatterTests` from the C# tests, one to one. C# passes .NET's en-US and pl-PL cultures; here the
//! English names are written out, and each regional format is its short date pattern.

mod common;

use common::date;
use dayflower_core::calendar::{
    CalendarPeriod, CalendarSystem, CalendarViewKind, DateNames, PeriodTitleFormatter,
};
use jiff::civil::{Date, Weekday};

const POLISH: &str = "dd.MM.yyyy";
const ENGLISH: &str = "M/d/yyyy";

fn english() -> DateNames {
    let list = |names: &str| names.split(' ').map(str::to_owned).collect::<Vec<_>>();
    DateNames {
        calendar: CalendarSystem::Gregorian,
        day_names: list("Sunday Monday Tuesday Wednesday Thursday Friday Saturday")
            .try_into()
            .unwrap(),
        month_names: list(
            "January February March April May June July August September October November December",
        )
        .try_into()
        .unwrap(),
        month_genitive_names: list(
            "January February March April May June July August September October November December",
        )
        .try_into()
        .unwrap(),
        abbreviated_month_names: list("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec")
            .try_into()
            .unwrap(),
        abbreviated_month_genitive_names: list("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec")
            .try_into()
            .unwrap(),
    }
}

fn title(kind: CalendarViewKind, anchor: Date, regional: &str) -> String {
    PeriodTitleFormatter::new(english(), regional)
        .format(&CalendarPeriod::new(kind, anchor, Weekday::Monday))
        .unwrap()
}

#[test]
fn day_uses_english_names_in_polish_day_month_order() {
    assert_eq!(
        title(CalendarViewKind::Day, date(2026, 11, 6), POLISH),
        "Friday, 6 November 2026"
    );
}

#[test]
fn day_uses_month_first_order_for_us_regional_format() {
    assert_eq!(
        title(CalendarViewKind::Day, date(2026, 11, 6), ENGLISH),
        "Friday, November 6, 2026"
    );
}

#[test]
fn month_shows_month_and_year() {
    assert_eq!(
        title(CalendarViewKind::Month, date(2026, 11, 20), POLISH),
        "November 2026"
    );
}

#[test]
fn week_within_one_month_shows_that_month() {
    // Monday 2 – Sunday 8 November
    assert_eq!(
        title(CalendarViewKind::Week, date(2026, 11, 6), POLISH),
        "November 2026"
    );
}

#[test]
fn week_across_two_months_shows_both() {
    // Monday 26 October – Sunday 1 November
    assert_eq!(
        title(CalendarViewKind::Week, date(2026, 10, 28), POLISH),
        "Oct – Nov 2026"
    );
}

#[test]
fn week_across_new_year_shows_both_years() {
    // Monday 28 December 2026 – Sunday 3 January 2027
    assert_eq!(
        title(CalendarViewKind::Week, date(2026, 12, 30), POLISH),
        "Dec 2026 – Jan 2027"
    );
}

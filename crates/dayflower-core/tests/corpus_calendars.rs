// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/calendars.json, recorded from .NET's `ThaiBuddhistCalendar`, `PersianCalendar` and
//! `UmAlQuraCalendar` by `dayflower-dev record-corpus`: every year in each calendar's range must start on the same
//! day, with months of the same lengths, and the days just outside the range can't be written.

use dayflower_core::calendar::{CalendarDate, CalendarSystem};
use jiff::ToSpan;
use jiff::civil::Date;
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/calendars.json"
);

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

fn day(value: &str) -> Date {
    value
        .parse()
        .unwrap_or_else(|e| panic!("{value:?} is a date: {e}"))
}

/// Every month start in the calendar, as .NET has it: (Gregorian day, year, month, length of the month before).
fn month_starts(case: &Value) -> Vec<(Date, i32, i8, i8)> {
    let first_year = i32::try_from(case["first_year"].as_i64().unwrap()).unwrap();
    let mut starts = Vec::new();
    let mut previous_length = 0;
    if let Some(leap) = case["leap_years"].as_str() {
        let mut start = day(&text(case, "first_day"));
        for (year, flag) in (first_year..).zip(leap.chars()) {
            for month in 1..=12_i8 {
                starts.push((start, year, month, previous_length));
                previous_length = match month {
                    1..=6 => 31,
                    7..=11 => 30,
                    _ if flag == '1' => 30,
                    _ => 29,
                };
                start = match start.checked_add(i64::from(previous_length).days()) {
                    Ok(next) => next,
                    Err(_) => return starts,
                };
            }
        }
    }
    for (year, line) in (first_year..).zip(case["years"].as_array().into_iter().flatten()) {
        let mut parts = line.as_str().unwrap().split(' ');
        let mut start = day(parts.next().unwrap());
        for (month, length) in (1..).zip(parts) {
            starts.push((start, year, month, previous_length));
            previous_length = length.parse().unwrap();
            start = start
                .checked_add(i64::from(previous_length).days())
                .unwrap();
        }
    }
    starts
}

#[test]
fn every_recorded_year_starts_and_ends_as_in_dotnet() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert_eq!(
        cases.len(),
        3,
        "the three calendars other than the Gregorian one"
    );

    let mut compared = 0;
    let mut differences = Vec::new();
    let mut check = |calendar: &CalendarSystem, date: Date, want: Option<CalendarDate>| {
        compared += 1;
        let got = calendar.date(date).ok();
        if got != want {
            differences.push(format!("{calendar:?} {date}: .NET {want:?}, Rust {got:?}"));
        }
    };
    for case in cases {
        let calendar = match text(case, "calendar").as_str() {
            "ThaiBuddhistCalendar" => CalendarSystem::ThaiBuddhist,
            "PersianCalendar" => CalendarSystem::Persian,
            "UmAlQuraCalendar" => CalendarSystem::UmAlQura,
            other => panic!("{other:?} is a calendar the port knows"),
        };
        let (min, max) = (
            day(&text(case, "min_supported")),
            day(&text(case, "max_supported")),
        );
        if let Some(offset) = case["year_offset"].as_i64() {
            let year = |d: Date| i32::from(d.year()) + i32::try_from(offset).unwrap();
            for d in [min, max] {
                let parts = CalendarDate {
                    year: year(d),
                    month: d.month(),
                    day: d.day(),
                };
                check(&calendar, d, Some(parts));
            }
        }
        for (start, year, month, previous_length) in month_starts(case) {
            if start > max {
                break;
            }
            check(
                &calendar,
                start,
                Some(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
            );
            if start > min {
                let (year, month) = if month == 1 {
                    (year - 1, 12)
                } else {
                    (year, month - 1)
                };
                let last = CalendarDate {
                    year,
                    month,
                    day: previous_length,
                };
                check(&calendar, start - 1.day(), Some(last));
            }
        }
        // Just outside the range: the day before the first, and the day after the last if there is one.
        check(&calendar, min - 1.day(), None);
        if let Ok(after) = max.checked_add(1.day()) {
            check(&calendar, after, None);
        }
    }

    eprintln!(
        "calendars: {compared} days compared, {} different",
        differences.len()
    );
    assert!(
        differences.is_empty(),
        "{} different, the first ones:\n{}",
        differences.len(),
        differences[..differences.len().min(20)].join("\n")
    );
}

/// Persian dates .NET's `PersianCalendar` gave for these days (printed on 2026-12-07), checked apart from the leap-year
/// table that the test above builds its expectations from.
#[test]
fn persian_dates_match_dotnet_spot_checks() {
    let rows = [
        ("9999-12-31", 9378, 10, 13),
        ("2026-11-06", 1405, 8, 15),
        ("1000-01-01", 378, 10, 11),
        ("5000-06-15", 4379, 3, 25),
    ];
    for (gregorian, year, month, day_of_month) in rows {
        assert_eq!(
            CalendarSystem::Persian.date(day(gregorian)),
            Ok(CalendarDate {
                year,
                month,
                day: day_of_month
            }),
            "{gregorian}"
        );
    }
}

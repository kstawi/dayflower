// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/calendars.json, recorded from .NET's calendars by `dayflower-dev record-corpus`: the
//! Thai Buddhist, Persian and Umm al-Qura ones .NET cultures default to, and the Japanese, Taiwan, Korean, Hijri and
//! Hebrew ones a user can pick. Every year in each calendar's range must start on the same day, with months of the same
//! lengths, and the days just outside the range can't be written.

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

/// Every month start in the calendar, as .NET has it: (Gregorian day, year, month, length).
fn months(case: &Value) -> Vec<(Date, i32, i8, i8)> {
    let first_year = i32::try_from(case["first_year"].as_i64().unwrap()).unwrap();
    let persian = text(case, "calendar") == "PersianCalendar";
    let mut months = Vec::new();
    if let Some(leap) = case["leap_years"].as_str() {
        let mut start = day(&text(case, "first_day"));
        for (year, flag) in (first_year..).zip(leap.chars()) {
            for month in 1..=12_i8 {
                // Persian months of 31 days, then 30, the last 29 or 30; Hijri months of 30 and 29 days in turn,
                // the last 30 in a leap year.
                let length = match month {
                    1..=6 if persian => 31,
                    7..=11 if persian => 30,
                    12 if flag == '1' => 30,
                    12 => 29,
                    _ if month % 2 == 1 => 30,
                    _ => 29,
                };
                months.push((start, year, month, length));
                start = match start.checked_add(i64::from(length).days()) {
                    Ok(next) => next,
                    Err(_) => return months,
                };
            }
        }
    }
    for (year, line) in (first_year..).zip(case["years"].as_array().into_iter().flatten()) {
        let mut parts = line.as_str().unwrap().split(' ');
        let mut start = day(parts.next().unwrap());
        for (month, length) in (1..).zip(parts) {
            let length = length.parse().unwrap();
            months.push((start, year, month, length));
            start = start.checked_add(i64::from(length).days()).unwrap();
        }
    }
    months
}

fn case(calendar: &str) -> Value {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| text(c, "calendar") == calendar)
        .unwrap_or_else(|| panic!("the {calendar} table"))
        .clone()
}

/// The year .NET gave `date` in the Japanese calendar: the Gregorian year plus the offset recorded from the day it
/// last changed.
fn dotnet_japanese_year(case: &Value, date: Date) -> i32 {
    let (_, offset) = case["year_offsets"]
        .as_array()
        .expect("the year offsets")
        .iter()
        .map(|row| {
            let (start, offset) = row.as_str().unwrap().split_once(' ').unwrap();
            (day(start), offset.parse::<i32>().unwrap())
        })
        .take_while(|(start, _)| *start <= date)
        .last()
        .unwrap_or_else(|| panic!("{date} is in the Japanese calendar"));
    i32::from(date.year()) + offset
}

/// The calendar of a case, as .NET names its class; Hijri without an adjustment.
fn calendar(case: &Value) -> CalendarSystem {
    match text(case, "calendar").as_str() {
        "ThaiBuddhistCalendar" => CalendarSystem::ThaiBuddhist,
        "PersianCalendar" => CalendarSystem::Persian,
        "UmAlQuraCalendar" => CalendarSystem::UmAlQura,
        "JapaneseCalendar" => CalendarSystem::Japanese {
            era_starts: case["era_starts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|d| day(d.as_str().unwrap()))
                .collect(),
        },
        "TaiwanCalendar" => CalendarSystem::Taiwan,
        "KoreanCalendar" => CalendarSystem::Korean,
        "HijriCalendar" => CalendarSystem::Hijri { adjustment: 0 },
        "HebrewCalendar" => CalendarSystem::Hebrew,
        other => panic!("{other:?} is a calendar the port knows"),
    }
}

#[test]
fn every_recorded_year_starts_and_ends_as_in_dotnet() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert_eq!(
        cases.len(),
        8,
        "the eight calendars other than the Gregorian one"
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
    let gregorian = |date: Date, year: i32| CalendarDate {
        year,
        month: date.month(),
        day: date.day(),
    };
    for case in cases {
        let calendar = calendar(case);
        let (min, max) = (
            day(&text(case, "min_supported")),
            day(&text(case, "max_supported")),
        );
        // Calendars of Gregorian months: the range's ends, every 1 January and 31 December, and for the Japanese one
        // each era's first day and the day before, with the years .NET gave.
        let year = |date: Date| -> i32 {
            match case["year_offset"].as_i64() {
                Some(offset) => i32::from(date.year()) + i32::try_from(offset).unwrap(),
                None => dotnet_japanese_year(case, date),
            }
        };
        if case["year_offset"].is_i64() || case["era_starts"].is_array() {
            let mut days = vec![min, max];
            for y in min.year()..=max.year() {
                days.extend([jiff::civil::date(y, 1, 1), jiff::civil::date(y, 12, 31)]);
            }
            for start in case["era_starts"].as_array().into_iter().flatten() {
                let start = day(start.as_str().unwrap());
                days.extend([start, start - 1.day()]);
            }
            for d in days.into_iter().filter(|d| (min..=max).contains(d)) {
                check(&calendar, d, Some(gregorian(d, year(d))));
            }
        }
        // Calendars of their own months: each month's first day, and the day before it as the last of the month
        // before; in the Hebrew one, whose range is short, every day. The Hebrew table's first year starts before the
        // range.
        let every_day = calendar == CalendarSystem::Hebrew;
        let mut previous: Option<(i32, i8, i8)> = None;
        for (start, year, month, length) in months(case) {
            if start > max {
                break;
            }
            for day_of_month in 1..=if every_day { length } else { 1 } {
                let date = start + i64::from(day_of_month - 1).days();
                if (min..=max).contains(&date) {
                    let want = CalendarDate {
                        year,
                        month,
                        day: day_of_month,
                    };
                    check(&calendar, date, Some(want));
                }
            }
            if let Some((year, month, length)) = previous
                && start > min
            {
                check(
                    &calendar,
                    start - 1.day(),
                    Some(CalendarDate {
                        year,
                        month,
                        day: length,
                    }),
                );
            }
            previous = Some((year, month, length));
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
        compared >= 781_880,
        "only {compared} days: was the golden file recorded in full?"
    );
    assert!(
        differences.is_empty(),
        "{} different, the first ones:\n{}",
        differences.len(),
        differences[..differences.len().min(20)].join("\n")
    );
}

/// The era list may come in any order (.NET lists it newest first), and .NET's own list, used when ICU fails (Meiji
/// from 1 January 1868, the calendar still from 8 September), gives the years .NET gave with ICU's; with none, no
/// year can be written.
#[test]
fn japanese_years_take_any_era_order_and_dotnets_own_list() {
    let japanese = case("JapaneseCalendar");
    let newest_first = CalendarSystem::Japanese {
        era_starts: [
            "2019-05-01",
            "1989-01-08",
            "1926-12-25",
            "1912-07-30",
            "1868-09-08",
        ]
        .map(day)
        .to_vec(),
    };
    let built_in = CalendarSystem::Japanese {
        era_starts: [
            "2019-05-01",
            "1989-01-08",
            "1926-12-25",
            "1912-07-30",
            "1868-01-01",
        ]
        .map(day)
        .to_vec(),
    };
    for date in [
        "1868-09-08",
        "1912-07-29",
        "1912-07-30",
        "2019-04-30",
        "2019-05-01",
        "2026-11-06",
        "9999-12-31",
    ]
    .map(day)
    {
        let want = CalendarDate {
            year: dotnet_japanese_year(&japanese, date),
            month: date.month(),
            day: date.day(),
        };
        assert_eq!(newest_first.date(date), Ok(want), "{date}");
        assert_eq!(built_in.date(date), Ok(want), "{date}");
    }
    assert!(built_in.date(day("1868-09-07")).is_err());

    let none = CalendarSystem::Japanese {
        era_starts: Vec::new(),
    };
    assert!(none.date(day("2026-11-06")).is_err());
}

/// An adjustment of n days writes, on each month's first day and the day before, the date .NET gives n days later
/// without one (the table), as the recorder checked .NET does on every day of its range; its first days, where that
/// doesn't hold, are in titles.json. An adjustment outside -2 to 2 counts as 0, as .NET's registry reader takes it.
#[test]
fn a_hijri_adjustment_moves_dates_by_its_days() {
    let hijri = case("HijriCalendar");
    let mut compared = 0;
    let mut previous = None;
    for (start, year, month, length) in months(&hijri) {
        let first = CalendarDate {
            year,
            month,
            day: 1,
        };
        let days = [
            Some((start, first)),
            previous.map(|last| (start - 1.day(), last)),
        ];
        for (date, want) in days.into_iter().flatten().filter(|_| year > 1) {
            for adjustment in [-2_i8, -1, 0, 1, 2, 3, -3, i8::MIN, i8::MAX] {
                let applied = if (-2..=2).contains(&adjustment) {
                    adjustment
                } else {
                    0
                };
                let Ok(moved) = date.checked_sub(i64::from(applied).days()) else {
                    continue;
                };
                let adjusted = CalendarSystem::Hijri { adjustment };
                assert_eq!(adjusted.date(moved), Ok(want), "{adjustment:+} on {moved}");
                compared += 1;
            }
        }
        previous = Some(CalendarDate {
            year,
            month,
            day: length,
        });
    }
    eprintln!("hijri adjustments: {compared} days compared with .NET's");
    assert!(
        compared >= 2_087_496,
        "only {compared} days: was the golden file recorded in full?"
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

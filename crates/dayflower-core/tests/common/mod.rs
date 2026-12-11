// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Builders for test events, as `TestEvents` in the C# tests. Each test file uses some of them.
#![allow(dead_code)]

use std::collections::HashMap;

use dayflower_core::calendar::{CalendarSystem, CalendarViewKind, DateNames};
use dayflower_core::model::{CalendarEvent, EventKey, EventStatus, EventTime};
use jiff::civil::{Date, Weekday};
use jiff::fmt::temporal::Pieces;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};

pub const WARSAW: &str = "Europe/Warsaw";

/// "2026-11-02T09:00:00+01:00" as a moment in that fixed offset, as .NET's `DateTimeOffset.Parse` reads it.
pub fn at(iso: &str) -> ZonedDateTime {
    let pieces = Pieces::parse(iso).unwrap_or_else(|e| panic!("{iso:?} is an RFC 3339 time: {e}"));
    let offset = pieces
        .to_numeric_offset()
        .unwrap_or_else(|| panic!("{iso:?} has an offset"));
    let wall = pieces.date().to_datetime(
        pieces
            .time()
            .unwrap_or_else(|| panic!("{iso:?} has a time")),
    );
    offset
        .to_timestamp(wall)
        .unwrap()
        .to_zoned_datetime(TimeZone::fixed(offset))
}

/// A view kind as the golden files write it: "Day", "Week", "Month" or "Agenda".
pub fn view_kind(name: &str) -> CalendarViewKind {
    match name {
        "Day" => CalendarViewKind::Day,
        "Week" => CalendarViewKind::Week,
        "Month" => CalendarViewKind::Month,
        "Agenda" => CalendarViewKind::Agenda,
        _ => panic!("{name:?} is a view kind"),
    }
}

/// A weekday as .NET's `DayOfWeek` writes it: "Monday" and so on.
pub fn weekday(name: &str) -> Weekday {
    let days = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let offset = days
        .iter()
        .position(|d| *d == name)
        .unwrap_or_else(|| panic!("{name:?} is a weekday"));
    Weekday::from_sunday_zero_offset(i8::try_from(offset).unwrap()).unwrap()
}

pub fn utc(year: i16, month: i8, day: i8, hour: i8) -> Timestamp {
    TimeZone::UTC
        .to_timestamp(date(year, month, day).at(hour, 0, 0, 0))
        .unwrap()
}

pub const fn date(year: i16, month: i8, day: i8) -> Date {
    jiff::civil::date(year, month, day)
}

/// A time as the golden files write it: "2026-11-02" for a day, anything longer for a moment.
pub fn time(value: &str, zone: Option<&str>) -> EventTime {
    if value.len() == 10 {
        EventTime::all_day(
            value
                .parse()
                .unwrap_or_else(|e| panic!("{value:?} is a date: {e}")),
        )
    } else {
        EventTime::at(at(value), zone)
    }
}

pub fn timed(
    id: &str,
    start: &str,
    end: &str,
    zone: Option<&str>,
    recurrence: &[&str],
) -> CalendarEvent {
    CalendarEvent {
        summary: Some(id.to_owned()),
        recurrence: recurrence.iter().map(|l| (*l).to_owned()).collect(),
        ..CalendarEvent::new(
            EventKey::new("google:1", "primary", id),
            EventTime::at(at(start), zone),
            EventTime::at(at(end), zone),
        )
    }
}

pub fn all_day(id: &str, start: Date, end: Date, recurrence: &[&str]) -> CalendarEvent {
    CalendarEvent {
        summary: Some(id.to_owned()),
        recurrence: recurrence.iter().map(|l| (*l).to_owned()).collect(),
        ..CalendarEvent::new(
            EventKey::new("google:1", "primary", id),
            EventTime::all_day(start),
            EventTime::all_day(end),
        )
    }
}

/// A changed (or, with `EventStatus::Cancelled`, cancelled) occurrence of `series`.
pub fn override_of(
    series: &CalendarEvent,
    id: &str,
    original_start: &str,
    start: &str,
    end: &str,
    status: EventStatus,
) -> CalendarEvent {
    let zone = series.start.zone();
    CalendarEvent {
        summary: series.summary.as_ref().map(|s| format!("{s} (changed)")),
        status,
        recurring_event_id: Some(series.key.event_id.clone()),
        original_start: Some(EventTime::at(at(original_start), zone)),
        ..CalendarEvent::new(
            EventKey {
                event_id: id.to_owned(),
                ..series.key.clone()
            },
            EventTime::at(at(start), zone),
            EventTime::at(at(end), zone),
        )
    }
}

/// The display languages' day and month names in tests/corpus/date-names.json, recorded from .NET, by the name of the
/// culture C# recorded them under.
pub fn date_names() -> HashMap<String, DateNames> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/corpus/date-names.json"
    );
    let corpus: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"]
        .as_array()
        .expect("a list of cases")
        .iter()
        .map(|c| {
            let text = |field: &str| {
                c[field]
                    .as_str()
                    .unwrap_or_else(|| panic!("{field} in {c}"))
                    .to_owned()
            };
            let names = DateNames {
                calendar: calendar(c),
                day_names: names(c, "day_names"),
                abbreviated_day_names: names(c, "abbreviated_day_names"),
                month_names: names(c, "month_names"),
                month_genitive_names: names(c, "month_genitive_names"),
                abbreviated_month_names: names(c, "abbreviated_month_names"),
                abbreviated_month_genitive_names: names(c, "abbreviated_month_genitive_names"),
                leap_year_month_names: names(c, "leap_year_month_names"),
            };
            (text("culture"), names)
        })
        .collect()
}

/// The calendar of a names entry, as .NET names its class, with its era starts or adjustment.
fn calendar(case: &serde_json::Value) -> CalendarSystem {
    match case["calendar"].as_str().unwrap() {
        "GregorianCalendar" => CalendarSystem::Gregorian,
        "ThaiBuddhistCalendar" => CalendarSystem::ThaiBuddhist,
        "UmAlQuraCalendar" => CalendarSystem::UmAlQura,
        "PersianCalendar" => CalendarSystem::Persian,
        "JapaneseCalendar" => CalendarSystem::Japanese {
            era_starts: case["era_starts"]
                .as_array()
                .expect("the era starts")
                .iter()
                .map(|d| d.as_str().unwrap().parse().unwrap())
                .collect(),
        },
        "TaiwanCalendar" => CalendarSystem::Taiwan,
        "KoreanCalendar" => CalendarSystem::Korean,
        "HijriCalendar" => CalendarSystem::Hijri {
            adjustment: i8::try_from(case["hijri_adjustment"].as_i64().expect("the adjustment"))
                .unwrap(),
        },
        "HebrewCalendar" => CalendarSystem::Hebrew,
        name => panic!("{name:?} is a calendar the port knows"),
    }
}

fn names<const N: usize>(value: &serde_json::Value, field: &str) -> [String; N] {
    let names: Vec<String> = value[field]
        .as_array()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .iter()
        .map(|n| n.as_str().unwrap().to_owned())
        .collect();
    names
        .try_into()
        .unwrap_or_else(|n: Vec<_>| panic!("{field} has {} names, not {N}", n.len()))
}

/// .NET's en-US names, written out as the C# tests' `CultureInfo("en-US")` has them.
pub fn english_names() -> DateNames {
    let list = |names: &str| -> [String; 13] {
        let mut list: Vec<String> = names.split(' ').map(str::to_owned).collect();
        list.push(String::new());
        list.try_into().unwrap()
    };
    let days = |names: &str| -> [String; 7] {
        names
            .split(' ')
            .map(str::to_owned)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap()
    };
    let months = list(
        "January February March April May June July August September October November December",
    );
    let abbreviated = list("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec");
    DateNames {
        calendar: CalendarSystem::Gregorian,
        day_names: days("Sunday Monday Tuesday Wednesday Thursday Friday Saturday"),
        abbreviated_day_names: days("Sun Mon Tue Wed Thu Fri Sat"),
        month_names: months.clone(),
        month_genitive_names: months.clone(),
        abbreviated_month_names: abbreviated.clone(),
        abbreviated_month_genitive_names: abbreviated,
        leap_year_month_names: months,
    }
}

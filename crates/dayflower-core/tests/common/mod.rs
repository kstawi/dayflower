// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Builders for test events, as `TestEvents` in the C# tests. Each test file uses some of them.
#![allow(dead_code)]

use dayflower_core::model::{CalendarEvent, EventKey, EventStatus, EventTime};
use jiff::civil::Date;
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

pub fn utc(year: i16, month: i8, day: i8, hour: i8) -> Timestamp {
    TimeZone::UTC
        .to_timestamp(date(year, month, day).at(hour, 0, 0, 0))
        .unwrap()
}

pub fn date(year: i16, month: i8, day: i8) -> Date {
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

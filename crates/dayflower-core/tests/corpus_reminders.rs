// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files tests/corpus/reminders-*.json, recorded from the C# `Dayflower.Core.Reminders` by `dayflower-dev
//! record-corpus`: every case must come out the same in Rust, apart from the differences the project owner decided
//! in docs/RUST-PORT.md, section 8, each written out in a `DECIDED` list below.
//!
//! Zone rules come from IANA's data in Rust and from Windows' in C# (decided on 2026-12-07). A case that turns on a
//! zone lists the offsets C# used; a case may differ only where jiff gives one of those another offset, and from 2020
//! on only in the zones where Windows' data is known to be behind. The Rust app's dates end where jiff's do, late on
//! 30 December 9999 (decided the same day): a time C# gives past that is an error in Rust. At the year 1, where C#
//! throws only because a time falls before .NET's first moment, Rust gives its normal results, and in the year 9999 it
//! finds occurrences Ical.Net loses (both decided on 2026-12-08). Each decided case names its reason, which a check
//! confirms applies; where the decided output can be, it is checked whole against C#'s output for a twin recorded from
//! C#, the same case moved by whole 400-year cycles or kept from its point past jiff, with only differences a ruling
//! names (`TWINS`, `TWIN_DIFFERENCES`).

mod common;

use std::collections::{HashMap, HashSet};

use common::{at, time};
use dayflower_core::display::duplicate_merger::{MergedOccurrence, merge};
use dayflower_core::model::{
    Attendee, AttendeeResponse, CalendarEvent, EventKey, EventKind, EventPerson, EventStatus,
    Reminder, ReminderMethod, ReminderSettings,
};
use dayflower_core::recurrence::EventOccurrence;
use dayflower_core::reminders::OutOfRange;
use dayflower_core::reminders::invitation_watch::{find_new, is_open, key};
use dayflower_core::reminders::reminder_planner::{
    PlannedReminder, ReminderKind, due, occurrence_key, plan,
};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use regex::{Captures, Regex};
use serde_json::{Value, json};

/// A case the project owner decided should differ from the C# output (docs/RUST-PORT.md, section 8).
struct Decided {
    case: &'static str,
    why: Why,
    /// What C# gave when it was decided, as JSON; if that changes, the decision needs a fresh look.
    csharp: &'static str,
    /// What Rust gives instead, written out by hand.
    rust: &'static str,
}

/// Which decision in docs/RUST-PORT.md, section 8, lets a case differ.
#[derive(Clone, Copy, Debug)]
enum Why {
    /// 2026-12-07: zone rules come from IANA's data, not Windows': jiff gives something the case placed in a zone
    /// another offset.
    ZoneData,
    /// 2026-12-07: the Rust app's dates end where jiff's do; C#'s answer depends on a time whose start or end is after
    /// 22:00 UTC on 30 December 9999. For invitations, the look-ahead rule of 2026-12-08.
    PastJiff,
    /// 2026-12-08: where C# throws only because a time falls before .NET's first moment (a reminder's, or an all-day
    /// invitation's start read through `EarliestUtc`), Rust gives its normal results.
    BeforeYear1,
    /// 2026-12-08: in the year 9999 Ical.Net loses occurrences of a repeat rule, depending on where it starts looking;
    /// Rust finds them.
    LostIn9999,
}

const DECIDED_PLAN: &[Decided] = &[
    // IANA's data has British Columbia on summer time from November 2026; Windows' moves it back to -08:00.
    Decided {
        case: "zone data: Vancouver on 2 November 2026",
        why: Why::ZoneData,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"2026-11-03T08:00:00+00:00","fire_at":"2026-11-02T07:00:00+00:00","key":"google:1|primary|day|2026-11-02@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|2026-11-02"}]}"#,
        rust: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"2026-11-03T07:00:00+00:00","fire_at":"2026-11-02T06:00:00+00:00","key":"google:1|primary|day|2026-11-02@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|2026-11-02"}]}"#,
    },
    // The event ends at midnight of 31 December in Warsaw, 23:00 UTC on the 30th.
    Decided {
        case: "range: the last days in Warsaw, ending past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-30T23:00:00+00:00","fire_at":"9999-12-29T22:00:00+00:00","key":"google:1|primary|day|9999-12-30@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-30"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
    // The day starts at noon UTC on 31 December, 12 hours behind.
    Decided {
        case: "range: the last day 12 hours behind UTC, starting past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-31T12:00:00+00:00","fire_at":"9999-12-31T11:00:00+00:00","key":"google:1|primary|day|9999-12-31@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-31"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
    // The day starts at 23:00 UTC on 30 December in Warsaw, past jiff's last moment, though its reminder and its end
    // (which comes before its start) don't. The Rust app's dates end where jiff's do, so an all-day event that starts
    // past jiff's last moment is the error (docs/RUST-PORT.md, section 8, 2026-12-07).
    Decided {
        case: "range: the last day in Warsaw, starting past jiff's last moment, its reminder and end before it",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-29T23:00:00+00:00","fire_at":"9999-12-30T22:00:00+00:00","key":"google:1|primary|day|9999-12-31@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-31"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
    Decided {
        case: "range: the last day in Warsaw, starting past jiff's last moment, with a timed end before it",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-30T12:00:00+00:00","fire_at":"9999-12-30T21:00:00+00:00","key":"google:1|primary|day|9999-12-31@120","kind":"Reminder","minutes_before":120,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-31"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
    // 2026-12-08, the year-1 rule: C# throws where a reminder fires before .NET's first moment; Rust plans it.
    // The reminder fires at 23:55 UTC on 31 December of the year 0, before .NET's first moment.
    Decided {
        case: "range: ten minutes before .NET's first moment",
        why: Why::BeforeYear1,
        csharp: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
        rust: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"0001-01-01T00:30:00+00:00","fire_at":"0000-12-31T23:55:00+00:00","key":"google:1|primary|early|0001-01-01T00:05:00Z@10","kind":"Reminder","minutes_before":10,"occurrence":0,"occurrence_key":"google:1|primary|early|0001-01-01T00:05:00Z"}]}"#,
    },
    // The reminder fires at 23:55 on 31 December of the year 0 on a clock five hours behind UTC (04:55 UTC, year 1).
    Decided {
        case: "range: behind UTC, the clock goes before the year 1",
        why: Why::BeforeYear1,
        csharp: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
        rust: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"0001-01-01T00:30:00-05:00","fire_at":"0000-12-31T23:55:00-05:00","key":"google:1|primary|early|0001-01-01T05:05:00Z@10","kind":"Reminder","minutes_before":10,"occurrence":0,"occurrence_key":"google:1|primary|early|0001-01-01T05:05:00Z"}]}"#,
    },
    // The reminder fires at 08:59 at +09:00 on 1 January of the year 1, 23:59 UTC the day before.
    Decided {
        case: "range: ahead of UTC, the instant goes before the year 1",
        why: Why::BeforeYear1,
        csharp: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
        rust: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"0001-01-01T10:30:00+09:00","fire_at":"0001-01-01T08:59:00+09:00","key":"google:1|primary|early|0001-01-01T01:00:00Z@61","kind":"Reminder","minutes_before":61,"occurrence":0,"occurrence_key":"google:1|primary|early|0001-01-01T01:00:00Z"}]}"#,
    },
    // The day starts at .NET's first moment (its midnight at +09:00 is clamped there), so the reminder fires a minute before.
    Decided {
        case: "range: the first day ahead of UTC, a minute before",
        why: Why::BeforeYear1,
        csharp: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
        rust: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"0001-01-01T15:00:00+00:00","fire_at":"0000-12-31T23:59:00+00:00","key":"google:1|primary|day|0001-01-01@1","kind":"Reminder","minutes_before":1,"occurrence":0,"occurrence_key":"google:1|primary|day|0001-01-01"}]}"#,
    },
    // 2,147,483,647 minutes before 09:00 UTC on 6 November 2026 is 06:53 UTC on 15 October 2058 BC (year -2057).
    Decided {
        case: "range: the most minutes there are",
        why: Why::BeforeYear1,
        csharp: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
        rust: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"2026-11-06T10:30:00+01:00","fire_at":"-2057-10-15T07:53:00+01:00","key":"google:1|primary|m|2026-11-06T09:00:00Z@2147483647","kind":"Reminder","minutes_before":2147483647,"occurrence":0,"occurrence_key":"google:1|primary|m|2026-11-06T09:00:00Z"},{"event_end":"2026-11-06T10:30:00+01:00","fire_at":"2026-11-06T09:50:00+01:00","key":"google:1|primary|m|2026-11-06T09:00:00Z@10","kind":"Reminder","minutes_before":10,"occurrence":0,"occurrence_key":"google:1|primary|m|2026-11-06T09:00:00Z"}]}"#,
    },
    // The early event's reminder fires at 23:55 UTC on 31 December of the year 0; the meeting's is as usual.
    Decided {
        case: "range: one occurrence out of range fails the whole plan",
        why: Why::BeforeYear1,
        csharp: r#"{"error":"ArgumentOutOfRangeException","merged":["0","1"],"reminders":null}"#,
        rust: r#"{"error":null,"merged":["0","1"],"reminders":[{"event_end":"0001-01-01T00:30:00+00:00","fire_at":"0000-12-31T23:55:00+00:00","key":"google:1|primary|early|0001-01-01T00:05:00Z@10","kind":"Reminder","minutes_before":10,"occurrence":1,"occurrence_key":"google:1|primary|early|0001-01-01T00:05:00Z"},{"event_end":"2026-11-06T10:30:00+01:00","fire_at":"2026-11-06T09:50:00+01:00","key":"google:1|primary|m|2026-11-06T09:00:00Z@10","kind":"Reminder","minutes_before":10,"occurrence":0,"occurrence_key":"google:1|primary|m|2026-11-06T09:00:00Z"}]}"#,
    },
    // The second occurrence's day ends at midnight of 31 December in Warsaw, 23:00 UTC on the 30th, past jiff's last
    // moment, so the whole plan fails there.
    Decided {
        case: "range: a meeting, then the last days in Warsaw ending past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0","1"],"reminders":[{"event_end":"2026-11-06T10:30:00+01:00","fire_at":"2026-11-06T09:50:00+01:00","key":"google:1|primary|m|2026-11-06T09:00:00Z@10","kind":"Reminder","minutes_before":10,"occurrence":0,"occurrence_key":"google:1|primary|m|2026-11-06T09:00:00Z"},{"event_end":"9999-12-30T23:00:00+00:00","fire_at":"9999-12-29T22:00:00+00:00","key":"google:1|primary|day|9999-12-30@60","kind":"Reminder","minutes_before":60,"occurrence":1,"occurrence_key":"google:1|primary|day|9999-12-30"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0","1"],"reminders":null}"#,
    },
];
const DECIDED_PLAN_COUNT: usize = 12;

const DECIDED_DUE: &[Decided] = &[];
const DECIDED_DUE_COUNT: usize = 0;

const DECIDED_INVITATIONS: &[Decided] = &[
    // C# finds the series open through its occurrence at 23:00 UTC on 30 December 9999, after jiff's last moment, so
    // Rust can't see it: not open, nothing announced. Invitations follow the look-ahead rule: the year ahead ends at
    // jiff's last moment, and an invitation whose only occurrence ahead lies past it isn't open, where C# announces it
    // (docs/RUST-PORT.md, section 8, 2026-12-08).
    Decided {
        case: "year: the only occurrence ahead is past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"keys":["google:1|me@example.com|yearly"],"open":["true"],"steps":[{"announced":[0],"error":null,"known":["google:1|me@example.com|yearly"],"seeded":["google:1"]}]}"#,
        rust: r#"{"keys":["google:1|me@example.com|yearly"],"open":["false"],"steps":[{"announced":[],"error":null,"known":[],"seeded":["google:1"]}]}"#,
    },
    // The same, through an occurrence that starts at 21:30 UTC on 30 December 9999 and ends at 22:30, after jiff's last
    // moment: Rust can't hold its end, so it can't see it either (the look-ahead rule, section 8, 2026-12-08).
    Decided {
        case: "year: the only occurrence ahead ends past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"keys":["google:1|me@example.com|yearly"],"open":["true"],"steps":[{"announced":[0],"error":null,"known":["google:1|me@example.com|yearly"],"seeded":["google:1"]}]}"#,
        rust: r#"{"keys":["google:1|me@example.com|yearly"],"open":["false"],"steps":[{"announced":[],"error":null,"known":[],"seeded":["google:1"]}]}"#,
    },
    // C# throws sorting the two, as the whole day from the year 1 starts 14 hours before .NET's first moment;
    // Rust announces it first.
    Decided {
        case: "announce: a whole day from the year 1 beside another",
        why: Why::BeforeYear1,
        csharp: r#"{"keys":["google:1|me@example.com|a","google:1|me@example.com|ancient"],"open":["true","true"],"steps":[{"announced":null,"error":"ArgumentOutOfRangeException","known":[],"seeded":["google:1"]}]}"#,
        rust: r#"{"keys":["google:1|me@example.com|a","google:1|me@example.com|ancient"],"open":["true","true"],"steps":[{"announced":[1,0],"error":null,"known":["google:1|me@example.com|a","google:1|me@example.com|ancient"],"seeded":["google:1"]}]}"#,
    },
    // 2026-12-08, any repeat rule: Ical.Net loses the weekly whole day on 29 December 9999, the only occurrence ahead;
    // Rust finds it, so the invitation is open and announced.
    Decided {
        case: "year: a weekly whole day in late December 9999, which C# loses",
        why: Why::LostIn9999,
        csharp: r#"{"keys":["google:1|me@example.com|days"],"open":["false"],"steps":[{"announced":[],"error":null,"known":[],"seeded":["google:1"]}]}"#,
        rust: r#"{"keys":["google:1|me@example.com|days"],"open":["true"],"steps":[{"announced":[0],"error":null,"known":["google:1|me@example.com|days"],"seeded":["google:1"]}]}"#,
    },
];
const DECIDED_INVITATIONS_COUNT: usize = 4;

/// Zones whose offsets jiff and Windows' data may give differently from 2020 on (docs/RUST-PORT.md, section 8).
const BEHIND_IN_WINDOWS: [&str; 9] = [
    "America/Vancouver",
    "America/Edmonton",
    "Africa/Casablanca",
    "Asia/Almaty",
    "America/Scoresbysund",
    "Europe/Volgograd",
    "America/Chihuahua",
    // Zones .NET doesn't know, so C# treats them as no zone.
    "Antarctica/Troll",
    "America/Ciudad_Juarez",
];

/// What C# throws, and how Rust's [`OutOfRange`] is written in the comparisons and the `DECIDED` lists.
const THROWN: &str = "ArgumentOutOfRangeException";

fn corpus(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../tests/corpus/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"].as_array().expect("a list of cases").clone()
}

fn text<'v>(value: &'v Value, field: &str) -> &'v str {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
}

fn list(value: &Value) -> &[Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list: {value}"))
}

fn strings(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

fn indexes(value: &Value) -> Vec<usize> {
    list(value)
        .iter()
        .map(|i| usize::try_from(i.as_u64().unwrap()).unwrap())
        .collect()
}

/// Whether jiff gives anything the case recorded in a zone another offset than C# used: an instant read in the zone
/// ("...Z"), or a wall-clock time placed in it, the later pass where it happens twice, none where it is skipped.
/// Panics on a difference from 2020 on outside the zones where Windows' data is known to be behind: that is a finding,
/// not a decided difference.
fn zone_data_differs(case: &Value) -> bool {
    let mut differs = false;
    for entry in list(&case["offsets"]) {
        let entry = entry.as_str().unwrap();
        let [zone, when, offset] = entry.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{entry:?} is a zone, a time and an offset");
        };
        let csharp = (offset != "skipped").then(|| {
            let sign = if offset.starts_with('-') { -1 } else { 1 };
            let [hours, minutes, seconds] = offset[1..]
                .split(':')
                .map(|n| n.parse::<i32>().unwrap())
                .collect::<Vec<_>>()[..]
            else {
                panic!("{offset:?} is hours, minutes and seconds");
            };
            sign * (hours * 3600 + minutes * 60 + seconds)
        });
        let tz =
            TimeZone::get(zone).unwrap_or_else(|e| panic!("{zone} is in jiff's database: {e}"));
        let jiff = match when.strip_suffix('Z') {
            Some(_) => {
                // C# can go up to 31 December 9999; jiff's last instant is late on the 30th.
                let instant: Timestamp = when.parse().unwrap_or_else(|e| {
                    assert!(when.starts_with("9999-12-3"), "{when:?} is an instant: {e}");
                    Timestamp::MAX
                });
                Some(tz.to_offset(instant))
            }
            None => {
                let local: DateTime = when.parse().unwrap();
                match tz.to_ambiguous_timestamp(local).offset() {
                    AmbiguousOffset::Unambiguous { offset } => Some(offset),
                    AmbiguousOffset::Fold { after, .. } => Some(after),
                    AmbiguousOffset::Gap { .. } => None,
                }
            }
        };
        if jiff.map(|o| o.seconds()) != csharp {
            let year: i32 = when[..4].parse().unwrap();
            assert!(
                year < 2020 || BEHIND_IN_WINDOWS.contains(&zone),
                "{}: jiff puts {when} in {zone} at {jiff:?} where C# used {offset}; a finding to report",
                text(case, "name")
            );
            differs = true;
        }
    }
    differs
}

/// A time as the golden files write it, read as (its wall clock, its UTC reading), both civil so that times outside
/// jiff's instants (past its last moment, before .NET's first) still read: "2026-11-06T09:50:00+01:00", with or without
/// fractions of a second, "Z" or a trailing " [Europe/Warsaw]", or "2026-11-06", a whole day, read at midnight UTC.
/// Panics on anything else, so a guard never passes over a time it can't read.
fn civil_times(text: &str) -> (DateTime, DateTime) {
    let text = text.split(" [").next().unwrap();
    if text.len() == 10 {
        let midnight = text
            .parse::<Date>()
            .unwrap_or_else(|e| panic!("{text:?} is a day: {e}"))
            .to_datetime(Time::midnight());
        return (midnight, midnight);
    }
    let text = text
        .strip_suffix('Z')
        .map_or_else(|| text.to_owned(), |t| format!("{t}+00:00"));
    let parsed = jiff::fmt::strtime::parse("%Y-%m-%dT%H:%M:%S%.f%:z", &text)
        .unwrap_or_else(|e| panic!("{text:?} is a time with an offset: {e}"));
    let clock = parsed.to_datetime().unwrap();
    let offset = parsed.offset().unwrap();
    let utc = clock
        .checked_sub(SignedDuration::from_secs(offset.seconds().into()))
        .unwrap();
    (clock, utc)
}

/// jiff's last moment, 22:00:00.999999999 UTC on 30 December 9999, as a UTC wall clock.
fn jiff_last() -> DateTime {
    Timestamp::MAX.to_zoned_datetime(TimeZone::UTC).datetime()
}

/// .NET's first moment, 00:00 on 1 January of the year 1.
const DOTNET_FIRST: DateTime = jiff::civil::date(1, 1, 1).at(0, 0, 0, 0);

/// Whether the time is after jiff's last moment.
fn past_jiff(text: &str) -> bool {
    civil_times(text).1 > jiff_last()
}

/// Whether the time is before .NET's first moment, in UTC or on its own clock (one behind UTC).
fn before_year_1(text: &str) -> bool {
    let (clock, utc) = civil_times(text);
    utc < DOTNET_FIRST || clock < DOTNET_FIRST
}

/// The events whose open answer `decided` changes from C#'s.
fn changed_events(want: &Value, decided: &Value) -> Vec<usize> {
    (0..list(&want["open"]).len())
        .filter(|&i| want["open"][i] != decided["open"][i])
        .collect()
}

/// A decided case checked against a twin recorded from C#: Rust's decided output must equal C#'s output for `twin`
/// with every date moved back `years` (whole 400-year Gregorian cycles, so every date keeps its day of the week), apart
/// from the differences named in `TWIN_DIFFERENCES`. The two cases' zone offsets must match.
struct Twin {
    case: &'static str,
    twin: &'static str,
    /// How many years later than the case the twin is.
    years: i32,
}

const TWINS: &[Twin] = &[
    // Before the year 1: the same events 400 years later, where C# doesn't throw.
    Twin {
        case: "range: ten minutes before .NET's first moment",
        twin: "twin: range: ten minutes before .NET's first moment, 400 years later",
        years: 400,
    },
    Twin {
        case: "range: behind UTC, the clock goes before the year 1",
        twin: "twin: range: behind UTC, the clock goes before the year 1, 400 years later",
        years: 400,
    },
    Twin {
        case: "range: ahead of UTC, the instant goes before the year 1",
        twin: "twin: range: ahead of UTC, the instant goes before the year 1, 400 years later",
        years: 400,
    },
    Twin {
        case: "range: the first day ahead of UTC, a minute before",
        twin: "twin: range: the first day ahead of UTC, a minute before, 400 years later",
        years: 400,
    },
    // 2,147,483,647 minutes, some 4,083 years, before 2026 is still before the year 1 400 years later; 2,400 years
    // (six cycles) later it isn't.
    Twin {
        case: "range: the most minutes there are",
        twin: "twin: range: the most minutes there are, 2,400 years later",
        years: 2400,
    },
    Twin {
        case: "range: one occurrence out of range fails the whole plan",
        twin: "twin: range: one occurrence out of range fails the whole plan, 400 years later",
        years: 400,
    },
    Twin {
        case: "announce: a whole day from the year 1 beside another",
        twin: "twin: announce: a whole day from the year 1 beside another, 400 years later",
        years: 400,
    },
    // Lost in 9999: the same case 400 years earlier, where Ical.Net finds the occurrence.
    Twin {
        case: "year: a weekly whole day in late December 9999, which C# loses",
        twin: "twin: year: a weekly whole day in late December 9999, which C# loses, 400 years earlier",
        years: -400,
    },
    // Past jiff's last moment: the same series ending a second before its occurrence past jiff, so C# itself has
    // nothing ahead.
    Twin {
        case: "year: the only occurrence ahead is past jiff's last moment",
        twin: "twin: year: the only occurrence ahead is past jiff's last moment, ending a second before it",
        years: 0,
    },
    Twin {
        case: "year: the only occurrence ahead ends past jiff's last moment",
        twin: "twin: year: the only occurrence ahead ends past jiff's last moment, ending a second before it",
        years: 0,
    },
];

/// A difference between a decided output and its twin's, mapped back, that a ruling allows: at `pointer` (a JSON
/// pointer into the output) the twin gives `twin` and Rust gives `rust`.
struct TwinDifference {
    case: &'static str,
    pointer: &'static str,
    twin: &'static str,
    rust: &'static str,
}

const TWIN_DIFFERENCES: &[TwinDifference] = &[
    // The day starts at midnight at +09:00, 15:00 UTC on 31 December of the year 0, before .NET's first moment, where
    // LocalDays.StartUtc clamps it as .NET's ConvertTimeToUtc does (ported with that clamp in
    // display::local_days::start_utc); C# then throws at the reminder a minute before. Rust gives that reminder, a
    // minute before the clamped start (the year-1 rule, docs/RUST-PORT.md, section 8, 2026-12-08). Four hundred years
    // later nothing is clamped, so the twin's reminder is a minute before 15:00 UTC.
    TwinDifference {
        case: "range: the first day ahead of UTC, a minute before",
        pointer: "/reminders/0/fire_at",
        twin: "0000-12-31T14:59:00+00:00",
        rust: "0000-12-31T23:59:00+00:00",
    },
];

/// Every date ("yyyy-MM-dd") in the strings of `value` moved by `years`, a year before 1 written as jiff writes it
/// ("-2057", "-001", "0000"). Compact iCalendar dates ("99981215") aren't moved.
fn shift_years(value: &Value, years: i32) -> Value {
    match value {
        Value::String(text) => {
            let date = Regex::new(r"\b(\d{4})-(\d{2})-(\d{2})").unwrap();
            let shifted = date.replace_all(text, |c: &Captures<'_>| {
                let year = c[1].parse::<i32>().unwrap() + years;
                let year = if year < 0 {
                    format!("-{:03}", -year)
                } else {
                    format!("{year:04}")
                };
                format!("{year}-{}-{}", &c[2], &c[3])
            });
            json!(shifted)
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| shift_years(v, years)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(k, v)| (k.clone(), shift_years(v, years)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// What a case is given: everything but its name and what C# made of it.
fn inputs(case: &Value) -> Value {
    if case["ahead"].is_array() {
        let steps: Vec<Value> = list(&case["steps"])
            .iter()
            .map(|s| json!({"events": s["events"], "synced": s["synced"]}))
            .collect();
        json!({"now": case["now"], "events": case["events"], "known": case["known"], "seeded": case["seeded"], "steps": steps})
    } else {
        let mut given = json!({});
        for field in [
            "zone",
            "culture",
            "starting_now",
            "meetings",
            "defaults",
            "account_order",
            "events",
            "occurrences",
        ] {
            given[field] = case[field].clone();
        }
        given
    }
}

/// Checks a decided output against C#'s for its twin, mapped back, or says why not. The twin must be the case itself,
/// its inputs moved by the twin's years; a twin in the same years differs only by an UNTIL a second before the start
/// of each changed invitation's occurrence ahead, so C# itself has nothing ahead.
fn check_twin(
    twin: &Twin,
    case: &Value,
    cases: &[Value],
    csharp: &impl Fn(&Value) -> Value,
    want: &Value,
    decided: &Value,
) -> Result<(), String> {
    let recorded = cases
        .iter()
        .find(|c| c["name"] == twin.twin)
        .ok_or_else(|| format!("its twin {:?} isn't recorded", twin.twin))?;
    // `shift_years` moves only dashed dates, so a twin years away can't tie an UNTIL, EXDATE or RDATE to its case.
    let compact_dates = |c: &Value| {
        list(&c["events"]).iter().any(|e| {
            e["recurrence"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|line| {
                    let line = line.as_str().unwrap();
                    !line.starts_with("RRULE:") || line.contains("UNTIL=")
                })
        })
    };
    if twin.years != 0 && (compact_dates(case) || compact_dates(recorded)) {
        return Err(
            "its events have an UNTIL, EXDATE or RDATE, which a twin years away can't move"
                .to_owned(),
        );
    }
    let mut expected_inputs = inputs(case);
    if twin.years == 0 {
        for i in changed_events(want, decided) {
            let ahead = case["ahead"][i]
                .as_str()
                .ok_or("a changed invitation has nothing ahead")?;
            let start = civil_times(ahead.split(' ').next().unwrap()).1;
            let until = start
                .checked_sub(SignedDuration::from_secs(1))
                .unwrap()
                .strftime("%Y%m%dT%H%M%SZ")
                .to_string();
            for line in expected_inputs["events"][i]["recurrence"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .filter(|l| l.as_str().is_some_and(|l| l.starts_with("RRULE")))
            {
                *line = json!(format!("{};UNTIL={until}", line.as_str().unwrap()));
            }
        }
    }
    let twin_inputs = shift_years(&inputs(recorded), -twin.years);
    if twin_inputs != expected_inputs {
        return Err(format!(
            "its twin isn't the case {} years away\n  twin, moved back: {twin_inputs}\n  case:             {expected_inputs}",
            twin.years
        ));
    }
    // The same zones with the same offsets, at the times each case placed in them.
    let offsets = |c: &Value| -> Vec<(String, String)> {
        list(&c["offsets"])
            .iter()
            .map(|entry| {
                let parts: Vec<&str> = entry.as_str().unwrap().split(' ').collect();
                (parts[0].to_owned(), parts[2].to_owned())
            })
            .collect()
    };
    if offsets(case) != offsets(recorded) {
        return Err(format!(
            "its twin's zone offsets differ: {:?} against {:?}",
            offsets(recorded),
            offsets(case)
        ));
    }
    let mut expected = shift_years(&csharp(recorded), -twin.years);
    for difference in TWIN_DIFFERENCES.iter().filter(|d| d.case == twin.case) {
        let slot = expected
            .pointer_mut(difference.pointer)
            .ok_or_else(|| format!("its twin has no {}", difference.pointer))?;
        if *slot != difference.twin {
            return Err(format!(
                "its twin gives {slot} at {}, not the named {}",
                difference.pointer, difference.twin
            ));
        }
        *slot = json!(difference.rust);
    }
    if *decided == expected {
        Ok(())
    } else {
        Err(format!(
            "the decided output isn't C#'s for its twin, mapped back\n  twin:    {expected}\n  decided: {decided}"
        ))
    }
}

/// Checks that a decision is for its reason, or says why not; `check_twin` checks the decided output itself.
fn justify(
    why: Why,
    case: &Value,
    want: &Value,
    decided: &Value,
    zone_data: bool,
) -> Result<(), String> {
    let check = |ok: bool, why: &str| if ok { Ok(()) } else { Err(why.to_owned()) };
    match why {
        Why::ZoneData => check(zone_data, "jiff gives everything the offset C# used"),
        Why::PastJiff if case["ahead"].is_array() => {
            // Every changed invitation is open in C# through an occurrence ahead that starts or ends past jiff's last
            // moment, and not open in Rust.
            let changed = changed_events(want, decided);
            check(!changed.is_empty(), "no invitation's answer changes")?;
            for &i in &changed {
                let ahead = case["ahead"][i].as_str().unwrap_or("");
                check(
                    want["open"][i] == "true" && decided["open"][i] == "false",
                    "a changed invitation isn't open in C# and closed in Rust",
                )?;
                check(
                    ahead.split(' ').filter(|t| !t.is_empty()).any(past_jiff),
                    "a changed invitation's occurrence ahead neither starts nor ends past jiff's last moment",
                )?;
            }
            Ok(())
        }
        Why::PastJiff => {
            // C# planned a reminder whose time, its event's end, or its event's start (the time plus its minutes) is
            // past jiff's last moment, and Rust fails the plan (at that occurrence: `rust_plan` pins the key).
            check(want["error"].is_null(), "C# failed")?;
            check(
                decided["error"] == THROWN && decided["reminders"].is_null(),
                "Rust plans",
            )?;
            check(
                want["merged"] == decided["merged"],
                "the merged occurrences differ",
            )?;
            check(
                list(&want["reminders"]).iter().any(reminder_past_jiff),
                "no reminder C# planned has a time, end or start past jiff's last moment",
            )
        }
        Why::BeforeYear1 if case["ahead"].is_array() => {
            // C# threw sorting new invitations, one a whole day whose earliest moment (14 hours before its midnight
            // UTC) is before .NET's first; Rust announces it.
            let steps = (list(&want["steps"]), list(&decided["steps"]));
            let thrown = (0..steps.0.len())
                .find(|&i| steps.0[i]["error"] == THROWN)
                .ok_or("C# didn't throw")?;
            let step = &steps.1[thrown];
            check(step["error"].is_null(), "Rust fails too")?;
            check(
                indexes(&step["announced"]).iter().any(|&i| {
                    let start = text(&case["events"][i], "start");
                    let earliest = civil_times(start)
                        .1
                        .checked_sub(SignedDuration::from_hours(14));
                    start.len() == 10 && earliest.is_ok_and(|e| e < DOTNET_FIRST)
                }),
                "no invitation announced is a whole day whose earliest moment is before the year 1",
            )
        }
        Why::BeforeYear1 => {
            // C# threw because a reminder fires before .NET's first moment; Rust plans it.
            check(want["error"] == THROWN, "C# didn't throw")?;
            check(decided["error"].is_null(), "Rust fails too")?;
            check(
                list(&decided["reminders"])
                    .iter()
                    .any(|r| before_year_1(text(r, "fire_at"))),
                "no reminder fires before the year 1",
            )
        }
        Why::LostIn9999 => {
            // C# found nothing ahead for a repeating invitation that Rust finds open.
            check(
                case["ahead"].is_array(),
                "only an invitation's look ahead can lose an occurrence in 9999",
            )?;
            let changed = changed_events(want, decided);
            check(!changed.is_empty(), "no invitation's answer changes")?;
            for &i in &changed {
                check(
                    want["open"][i] == "false"
                        && case["ahead"][i].is_null()
                        && decided["open"][i] == "true",
                    "a changed invitation isn't closed in C# with nothing ahead, and open in Rust",
                )?;
                check(
                    strings(&case["events"][i]["recurrence"])
                        .iter()
                        .any(|l| l.starts_with("RRULE")),
                    "a changed invitation has no repeat rule",
                )?;
            }
            Ok(())
        }
    }
}

/// Whether a reminder C# planned has a time, an end, or a start (its time plus its minutes) past jiff's last moment.
fn reminder_past_jiff(reminder: &Value) -> bool {
    let start = civil_times(text(reminder, "fire_at"))
        .1
        .checked_add(SignedDuration::from_mins(
            reminder["minutes_before"].as_i64().unwrap(),
        ))
        .unwrap();
    past_jiff(text(reminder, "fire_at"))
        || past_jiff(text(reminder, "event_end"))
        || start > jiff_last()
}

/// Compares every case's C# output with Rust's, letting only `decided` cases differ, and checks that the file has
/// at least `minimum` cases and there were `expected_decided` decided ones, figures written by hand at each call.
fn compare(
    file: &str,
    minimum: usize,
    decided: &[Decided],
    expected_decided: usize,
    csharp: impl Fn(&Value) -> Value,
    rust: impl Fn(&Value) -> Value,
) {
    let cases = corpus(file);
    assert!(
        cases.len() >= minimum,
        "{file}: only {} cases: was the golden file recorded in full?",
        cases.len()
    );
    let mut differences = Vec::new();
    let mut used = 0;
    for case in &cases {
        let name = text(case, "name");
        let mut want = csharp(case);
        let zone_data = zone_data_differs(case);
        if let Some(decision) = decided.iter().find(|d| d.case == name) {
            assert_eq!(
                want,
                serde_json::from_str::<Value>(decision.csharp).unwrap(),
                "{name}: the C# output changed, so the decision needs a fresh look"
            );
            let rust_decided: Value = serde_json::from_str(decision.rust).unwrap();
            assert_ne!(
                want, rust_decided,
                "{name}: decided to differ from C#, but the decided output is C#'s"
            );
            if let Err(why_not) = justify(decision.why, case, &want, &rust_decided, zone_data) {
                panic!("{name}: decided as {:?}, but {why_not}", decision.why);
            }
            // Before the year 1, lost in 9999 and (for invitations) past jiff's last moment, the decided output is
            // checked against C#'s for a twin; a past-jiff plan error and zone data have none.
            let needs_twin = match decision.why {
                Why::BeforeYear1 | Why::LostIn9999 => true,
                Why::PastJiff => case["ahead"].is_array(),
                Why::ZoneData => false,
            };
            match TWINS.iter().find(|t| t.case == name) {
                Some(twin) => {
                    if let Err(why_not) =
                        check_twin(twin, case, &cases, &csharp, &want, &rust_decided)
                    {
                        panic!("{name}: decided as {:?}, but {why_not}", decision.why);
                    }
                }
                None => assert!(
                    !needs_twin,
                    "{name}: decided as {:?}, but it has no twin to check the decided output against",
                    decision.why
                ),
            }
            want = rust_decided;
            used += 1;
        }
        let got = rust(case);
        if got != want {
            differences.push(format!("{name}\n  C#:   {want}\n  Rust: {got}"));
        }
    }

    eprintln!(
        "{file}: {} cases compared, {} different, {used} decided",
        cases.len(),
        differences.len()
    );
    assert_eq!(
        used, expected_decided,
        "{file}: {used} decided cases, not {expected_decided}"
    );
    assert!(
        differences.is_empty(),
        "{} of {} cases differ:\n{}",
        differences.len(),
        cases.len(),
        differences.join("\n")
    );
}

// ---- Inputs as the golden files write them -------------------------------------------------------------------

fn reminder(text: &str) -> Reminder {
    let (method, minutes) = text.split_once(' ').unwrap();
    Reminder {
        method: match method {
            "Popup" => ReminderMethod::Popup,
            "Email" => ReminderMethod::Email,
            _ => panic!("{method:?} is a reminder method"),
        },
        minutes_before: minutes.parse().unwrap(),
    }
}

/// An event as the recorder's `ReminderCalendarEvent` builds it.
fn event(value: &Value) -> CalendarEvent {
    let zone = value["zone"].as_str();
    let id = text(value, "id");
    CalendarEvent {
        ical_uid: value["uid"].as_str().map(str::to_owned),
        summary: Some(id.to_owned()),
        status: match text(value, "status") {
            "Confirmed" => EventStatus::Confirmed,
            "Tentative" => EventStatus::Tentative,
            "Cancelled" => EventStatus::Cancelled,
            other => panic!("{other:?} is a status"),
        },
        kind: match text(value, "kind") {
            "Default" => EventKind::Default,
            "OutOfOffice" => EventKind::OutOfOffice,
            "FocusTime" => EventKind::FocusTime,
            "WorkingLocation" => EventKind::WorkingLocation,
            "Birthday" => EventKind::Birthday,
            "FromGmail" => EventKind::FromGmail,
            other => panic!("{other:?} is a kind"),
        },
        recurrence: strings(&value["recurrence"]),
        recurring_event_id: value["recurring_event_id"].as_str().map(str::to_owned),
        original_start: value["original_start"].as_str().map(|s| time(s, zone)),
        organizer: value["organizer_is_self"]
            .as_bool()
            .map(|is_self| EventPerson {
                email: Some("organiser@example.com".to_owned()),
                display_name: None,
                is_self,
            }),
        attendees: value["self_response"]
            .as_str()
            .map(|response| Attendee {
                email: Some("me@example.com".to_owned()),
                response: match response {
                    "NeedsAction" => AttendeeResponse::NeedsAction,
                    "Declined" => AttendeeResponse::Declined,
                    "Tentative" => AttendeeResponse::Tentative,
                    "Accepted" => AttendeeResponse::Accepted,
                    other => panic!("{other:?} is a response"),
                },
                is_self: true,
                is_organizer: value["self_is_organizer"].as_bool().unwrap(),
                ..Attendee::default()
            })
            .into_iter()
            .collect(),
        reminders: ReminderSettings {
            use_default: value["use_default"].as_bool().unwrap(),
            overrides: strings(&value["reminders"])
                .iter()
                .map(|r| reminder(r))
                .collect(),
        },
        ..CalendarEvent::new(
            EventKey::new(text(value, "account"), text(value, "calendar"), id),
            time(text(value, "start"), zone),
            time(text(value, "end"), zone),
        )
    }
}

fn events(case: &Value) -> Vec<CalendarEvent> {
    list(&case["events"]).iter().map(event).collect()
}

/// The case's occurrences, each of the event at its index.
fn occurrences<'a>(case: &Value, events: &'a [CalendarEvent]) -> Vec<EventOccurrence<'a>> {
    list(&case["occurrences"])
        .iter()
        .map(|o| {
            let event = &events[usize::try_from(o["event"].as_u64().unwrap()).unwrap()];
            let zone = event.start.zone();
            EventOccurrence {
                event,
                start: time(text(o, "start"), zone),
                end: time(text(o, "end"), zone),
                original_start: o["original_start"].as_str().map(|s| time(s, zone)),
            }
        })
        .collect()
}

/// The occurrences merged with the case's account order (accounts it doesn't list last, as the app has it).
fn merged<'a>(case: &Value, given: &[EventOccurrence<'a>]) -> Vec<MergedOccurrence<'a>> {
    let order = strings(&case["account_order"]);
    merge(given.iter().cloned(), |account| {
        order
            .iter()
            .position(|a| a == account)
            .map_or(i32::MAX, |i| i32::try_from(i).unwrap())
    })
}

/// Each merged occurrence's copies as indexes into the given occurrences, primary first: "0 1".
fn groups(given: &[EventOccurrence<'_>], merged: &[MergedOccurrence<'_>]) -> Value {
    let mut used = vec![false; given.len()];
    let groups: Vec<String> = merged
        .iter()
        .map(|m| {
            m.copies()
                .iter()
                .map(|copy| {
                    let i = (0..given.len())
                        .find(|&i| !used[i] && given[i] == *copy)
                        .expect("every copy was given");
                    used[i] = true;
                    i.to_string()
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    json!(groups)
}

fn planned<'a>(
    case: &Value,
    merged: &'a [MergedOccurrence<'a>],
) -> Result<Vec<PlannedReminder>, OutOfRange> {
    let defaults: HashMap<(String, String), Vec<Reminder>> = list(&case["defaults"])
        .iter()
        .map(|d| {
            (
                (
                    text(d, "account").to_owned(),
                    text(d, "calendar").to_owned(),
                ),
                strings(&d["reminders"])
                    .iter()
                    .map(|r| reminder(r))
                    .collect(),
            )
        })
        .collect();
    let meetings = strings(&case["meetings"]);
    let zone = text(case, "zone");
    plan(
        merged,
        |account, calendar| {
            defaults
                .get(&(account.to_owned(), calendar.to_owned()))
                .map_or(&[][..], Vec::as_slice)
        },
        |m| meetings.contains(&m.primary().event.key.event_id),
        case["starting_now"].as_bool().unwrap(),
        &TimeZone::get(zone).unwrap_or_else(|e| panic!("{zone} is in jiff's database: {e}")),
    )
}

/// "2026-11-06T08:50:00+01:00", as the recorder writes a moment.
fn moment(time: &ZonedDateTime) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%S%.f%:z").to_string()
}

fn reminder_json(r: &PlannedReminder) -> Value {
    json!({
        "occurrence": r.occurrence,
        "kind": match r.kind {
            ReminderKind::Reminder => "Reminder",
            ReminderKind::StartingNow => "StartingNow",
        },
        "minutes_before": r.minutes_before,
        "fire_at": moment(&r.fire_at),
        "event_end": moment(&r.event_end),
        "occurrence_key": r.occurrence_key,
        "key": r.key,
    })
}

/// What C# planned for a case, and for a due case what each call gave.
fn csharp_plan(case: &Value) -> Value {
    let mut output =
        json!({"merged": case["merged"], "reminders": case["reminders"], "error": case["error"]});
    if case["due"].is_array() {
        output["due"] = json!(
            list(&case["due"])
                .iter()
                .map(|call| call["due"].clone())
                .collect::<Vec<_>>()
        );
    }
    output
}

/// What Rust plans for a case, written as `csharp_plan` writes C#'s. An error must name the first occurrence C# planned
/// a time past jiff's last moment for, or, where C# planned nothing, one of the case's occurrences.
fn rust_plan(case: &Value) -> Value {
    let events = events(case);
    let given = occurrences(case, &events);
    let merged = merged(case, &given);
    let mut output = json!({"merged": groups(&given, &merged), "reminders": null, "error": null});
    match planned(case, &merged) {
        Ok(plan) => {
            output["reminders"] = json!(plan.iter().map(reminder_json).collect::<Vec<_>>());
            if case["due"].is_array() {
                output["due"] = json!(
                    list(&case["due"])
                        .iter()
                        .map(|call| due_json(call, &plan))
                        .collect::<Vec<_>>()
                );
            }
        }
        Err(error) => {
            // Rust fails at the first occurrence C# planned a time past jiff's last moment for.
            let expected = case["reminders"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|r| reminder_past_jiff(r))
                .min_by_key(|r| r["occurrence"].as_u64().unwrap())
                .map(|r| text(r, "occurrence_key"));
            // Where C# threw (say for a reminder before the year 1 in the same plan), there is no key to pin; the
            // comparison then shows whether Rust should have failed.
            if case["reminders"].is_array() {
                let expected = expected.unwrap_or_else(|| {
                    panic!(
                        "{}: Rust fails where C# planned no time past jiff's last moment",
                        text(case, "name")
                    )
                });
                assert_eq!(
                    error.key,
                    expected,
                    "{}: the error names another occurrence than the first C# planned past jiff's last moment for",
                    text(case, "name")
                );
            }
            assert!(
                merged.iter().any(|m| occurrence_key(m) == error.key),
                "{}: the error names {:?}, which is no occurrence of the case",
                text(case, "name"),
                error.key
            );
            output["error"] = json!(THROWN);
        }
    }
    output
}

/// One due call: the reminders it gave, as indexes into the plan.
fn due_json(call: &Value, plan: &[PlannedReminder]) -> Value {
    let shown: HashSet<String> = strings(&call["shown"]).into_iter().collect();
    let passed = indexes(&call["plan"]).into_iter().map(|i| &plan[i]);
    let due = due(passed, &shown, at(text(call, "now")).timestamp());
    json!(
        due.iter()
            .map(|r| plan.iter().position(|p| std::ptr::eq(p, *r)).unwrap())
            .collect::<Vec<_>>()
    )
}

// ---- The tests -----------------------------------------------------------------------------------------------

#[test]
fn every_plan_matches_csharp() {
    compare(
        "reminders-plan",
        87,
        DECIDED_PLAN,
        DECIDED_PLAN_COUNT,
        csharp_plan,
        rust_plan,
    );
}

#[test]
fn every_due_matches_csharp() {
    compare(
        "reminders-due",
        11,
        DECIDED_DUE,
        DECIDED_DUE_COUNT,
        csharp_plan,
        rust_plan,
    );
}

#[test]
fn every_invitation_check_matches_csharp() {
    compare(
        "reminders-invitations",
        54,
        DECIDED_INVITATIONS,
        DECIDED_INVITATIONS_COUNT,
        |case| {
            let steps: Vec<Value> = list(&case["steps"])
                .iter()
                .map(|s| {
                    json!({"announced": s["announced"], "known": s["known"], "seeded": s["seeded"], "error": s["error"]})
                })
                .collect();
            json!({"keys": case["keys"], "open": case["open"], "steps": steps})
        },
        |case| {
            let name = text(case, "name");
            let events = events(case);
            let now = at(text(case, "now"));
            let open: Vec<&str> = events
                .iter()
                .map(|e| match is_open(e, &now) {
                    Ok(true) => "true",
                    Ok(false) => "false",
                    Err(error) => {
                        assert_eq!(error.key, key(e), "{name}: the error names the invitation");
                        THROWN
                    }
                })
                .collect();
            let mut known: HashSet<String> = strings(&case["known"]).into_iter().collect();
            let mut seeded: HashSet<String> = strings(&case["seeded"]).into_iter().collect();
            let steps: Vec<Value> = list(&case["steps"])
                .iter()
                .map(|step| {
                    let given: Vec<&CalendarEvent> =
                        indexes(&step["events"]).into_iter().map(|i| &events[i]).collect();
                    let synced = strings(&step["synced"]);
                    let (announced, error) =
                        match find_new(given.iter().copied(), &now, &mut known, &mut seeded, &synced) {
                            Ok(announced) => (
                                json!(
                                    announced
                                        .iter()
                                        .map(|a| events
                                            .iter()
                                            .position(|e| std::ptr::eq(e, *a))
                                            .unwrap())
                                        .collect::<Vec<_>>()
                                ),
                                Value::Null,
                            ),
                            Err(error) => {
                                // Rust fails at the first invitation given whose check C# threw on.
                                let expected = indexes(&step["events"])
                                    .into_iter()
                                    .find(|&i| case["open"][i] == THROWN)
                                    .map(|i| key(&events[i]));
                                let Some(expected) = expected else {
                                    panic!(
                                        "{name}: Rust fails at {:?}, where C# threw on no invitation given",
                                        error.key
                                    );
                                };
                                assert_eq!(
                                    error.key, expected,
                                    "{name}: the error names another invitation than the first C# threw on"
                                );
                                (Value::Null, json!(THROWN))
                            }
                        };
                    let mut known_now: Vec<&String> = known.iter().collect();
                    let mut seeded_now: Vec<&String> = seeded.iter().collect();
                    known_now.sort();
                    seeded_now.sort();
                    json!({"announced": announced, "known": known_now, "seeded": seeded_now, "error": error})
                })
                .collect();
            json!({"keys": events.iter().map(key).collect::<Vec<_>>(), "open": open, "steps": steps})
        },
    );
}

/// Twins are moved back by whole years into years before 1, which `moment` writes with jiff's `%Y`.
#[test]
fn twins_move_dates_as_jiff_writes_them() {
    for year in [-2057, -999, -99, -1, 0, 1, 343] {
        let jiff = jiff::civil::date(year, 12, 31)
            .strftime("%Y-%m-%d")
            .to_string();
        let twin = jiff::civil::date(year + 2400, 12, 31)
            .strftime("%Y-%m-%d")
            .to_string();
        assert_eq!(
            shift_years(&json!(twin), -2400),
            json!(jiff),
            "the year {year}"
        );
    }
    assert_eq!(
        shift_years(&json!("RRULE:FREQ=WEEKLY;UNTIL=99981215T000000Z"), -400),
        json!("RRULE:FREQ=WEEKLY;UNTIL=99981215T000000Z"),
        "compact dates aren't moved, so a twin with them is refused"
    );
}

/// The guards read times in every form the golden files and decisions write them, rather than passing over one.
#[test]
fn guards_read_times_in_every_form() {
    let at = |s: &str| s.parse::<DateTime>().unwrap();
    let nine_fifty = (at("2026-11-06T09:50"), at("2026-11-06T08:50"));
    assert_eq!(civil_times("2026-11-06T09:50:00+01:00"), nine_fifty);
    assert_eq!(
        civil_times("2026-11-06T09:50:00+01:00 [Europe/Warsaw]"),
        nine_fifty
    );
    assert_eq!(civil_times("2026-11-06T08:50:00Z").1, nine_fifty.1);
    assert_eq!(
        civil_times("2026-11-06T09:50:00.5+01:00").1,
        at("2026-11-06T08:50:00.5")
    );
    assert_eq!(
        civil_times("2026-11-06"),
        (at("2026-11-06T00:00"), at("2026-11-06T00:00"))
    );

    assert!(past_jiff("9999-12-30T23:00:00+00:00"));
    assert!(past_jiff("9999-12-31T13:00:00+14:00 [Pacific/Kiritimati]"));
    assert!(past_jiff("9999-12-31"));
    assert!(!past_jiff("9999-12-30T22:00:00Z"));
    assert!(!past_jiff("9999-12-31T08:00:00+14:00"));

    assert!(before_year_1("0000-12-31T23:59:00+00:00"));
    assert!(before_year_1("0001-01-01T08:59:00+09:00"));
    assert!(before_year_1("0000-12-31T23:55:00-05:00"));
    assert!(before_year_1("-2057-10-15T07:53:00+01:00"));
    assert!(!before_year_1("0001-01-01T00:00:00+00:00"));
    assert!(!before_year_1("0001-01-01T09:00:00+09:00"));
}

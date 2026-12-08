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
//! finds occurrences Ical.Net loses (both decided on 2026-12-08). Each decided case names its reason, and a guard per
//! reason proves the case is what the reason says.

mod common;

use std::collections::{HashMap, HashSet};

use common::{at, time};
use dayflower_core::display::duplicate_merger::{MergedOccurrence, merge};
use dayflower_core::model::{
    Attendee, AttendeeResponse, CalendarEvent, EventKey, EventKind, EventPerson, EventStatus,
    EventTime, Reminder, ReminderMethod, ReminderSettings,
};
use dayflower_core::recurrence::{EventOccurrence, resolve};
use dayflower_core::reminders::OutOfRange;
use dayflower_core::reminders::invitation_watch::{find_new, is_open, key};
use dayflower_core::reminders::reminder_planner::{
    PlannedReminder, ReminderKind, due, occurrence_key, plan,
};
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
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
    /// 22:00 UTC on 30 December 9999.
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
    // Rust can't see it: not open, nothing announced (docs/RUST-PORT.md, section 8, 2026-12-07; the same limit as
    // recurrence's "limit: a rule running past the last representable date").
    Decided {
        case: "year: the only occurrence ahead is past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"keys":["google:1|me@example.com|yearly"],"open":["true"],"steps":[{"announced":[0],"error":null,"known":["google:1|me@example.com|yearly"],"seeded":["google:1"]}]}"#,
        rust: r#"{"keys":["google:1|me@example.com|yearly"],"open":["false"],"steps":[{"announced":[],"error":null,"known":[],"seeded":["google:1"]}]}"#,
    },
    // The same, through an occurrence that starts at 21:30 UTC on 30 December 9999 and ends at 22:30, after jiff's last
    // moment: Rust can't hold its end, so it can't see it either.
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

/// The invitation steps with the `changed` events taken out of what was announced and known.
fn steps_without(output: &Value, case: &Value, changed: &[usize]) -> Value {
    let keys: Vec<&Value> = changed.iter().map(|&i| &case["keys"][i]).collect();
    let mut steps = output["steps"].clone();
    for step in steps.as_array_mut().unwrap() {
        if let Some(announced) = step["announced"].as_array_mut() {
            announced.retain(|a| !changed.contains(&usize::try_from(a.as_u64().unwrap()).unwrap()));
        }
        step["known"]
            .as_array_mut()
            .unwrap()
            .retain(|k| !keys.contains(&k));
    }
    steps
}

/// Checks that a decision is what its reason says, or says why not.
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
            // moment, and not open in Rust; nothing else differs.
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
            check(want["keys"] == decided["keys"], "the keys differ")?;
            check(
                steps_without(want, case, &changed) == steps_without(decided, case, &changed),
                "the steps differ through more than the changed invitations",
            )
        }
        Why::PastJiff => {
            // C# planned a reminder whose time, its event's end, or its event's start (the time plus its minutes) is
            // past jiff's last moment, and Rust fails the plan.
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
            // C# threw sorting two or more new invitations, one a whole day from the year 1 (its earliest moment, 14
            // hours before midnight UTC, is before .NET's first); Rust announces them, that one among them.
            check(want["keys"] == decided["keys"], "the keys differ")?;
            check(
                want["open"] == decided["open"],
                "an invitation's answer differs",
            )?;
            let steps = (list(&want["steps"]), list(&decided["steps"]));
            let thrown = (0..steps.0.len())
                .find(|&i| steps.0[i]["error"] == THROWN)
                .ok_or("C# didn't throw")?;
            check(
                steps.0[..thrown] == steps.1[..thrown],
                "steps before C# threw differ",
            )?;
            let step = &steps.1[thrown];
            check(step["error"].is_null(), "Rust fails too")?;
            let announced = indexes(&step["announced"]);
            check(
                announced.len() > 1,
                "Rust announces fewer than two, so C# wouldn't sort",
            )?;
            check(
                announced.iter().any(|&i| {
                    let start = text(&case["events"][i], "start");
                    let earliest = civil_times(start)
                        .1
                        .checked_sub(SignedDuration::from_hours(14));
                    start.len() == 10 && earliest.is_ok_and(|e| e < DOTNET_FIRST)
                }),
                "no invitation announced is a whole day whose earliest moment is before the year 1",
            )?;
            // Rust announces only invitations given that are open, knows every one of them, and is seeded as synced.
            let given = &case["steps"][thrown];
            let open: Vec<usize> = indexes(&given["events"])
                .into_iter()
                .filter(|&i| want["open"][i] == "true")
                .collect();
            check(
                announced.iter().all(|i| open.contains(i)),
                "Rust announces an invitation that isn't given and open",
            )?;
            let mut known: Vec<&str> = open
                .iter()
                .map(|&i| case["keys"][i].as_str().unwrap())
                .collect();
            known.sort_unstable();
            known.dedup();
            check(
                step["known"] == json!(known),
                "Rust doesn't know exactly the open invitations given",
            )?;
            let mut synced = strings(&given["synced"]);
            synced.sort();
            synced.dedup();
            check(
                step["seeded"] == json!(synced),
                "Rust isn't seeded with the accounts synced",
            )
        }
        Why::BeforeYear1 => {
            // C# threw because a reminder fires before .NET's first moment; Rust plans it, from an event that has it.
            check(want["error"] == THROWN, "C# didn't throw")?;
            check(decided["error"].is_null(), "Rust fails too")?;
            check(
                want["merged"] == decided["merged"],
                "the merged occurrences differ",
            )?;
            let reminders = list(&decided["reminders"]);
            check(
                reminders.iter().all(|r| reminder_is_the_events(case, r)),
                "a reminder Rust plans doesn't belong to its event",
            )?;
            check(
                reminders.iter().any(|r| before_year_1(text(r, "fire_at"))),
                "no reminder fires before the year 1",
            )
        }
        Why::LostIn9999 => {
            // Ical.Net lost the only occurrence ahead of a repeating invitation in the year 9999: C# found none and
            // says it isn't open; Rust finds it, in 9999, and announces it. Nothing else differs.
            let changed = changed_events(want, decided);
            check(!changed.is_empty(), "no invitation's answer changes")?;
            let events = events(case);
            let now = at(text(case, "now"));
            // The year ahead is_open looks in: a year on now's clock, ending at jiff's last moment past it.
            let year_ahead = now
                .datetime()
                .checked_add(jiff::ToSpan::year(1))
                .and_then(|clock| {
                    clock.checked_sub(SignedDuration::from_secs(now.offset().seconds().into()))
                })
                .ok()
                .and_then(|utc| TimeZone::UTC.to_timestamp(utc).ok())
                .unwrap_or(Timestamp::MAX);
            for &i in &changed {
                check(
                    want["open"][i] == "false"
                        && case["ahead"][i].is_null()
                        && decided["open"][i] == "true",
                    "a changed invitation isn't closed in C# with nothing ahead, and open in Rust",
                )?;
                let event = &events[i];
                check(
                    event.recurrence.iter().any(|l| l.starts_with("RRULE")),
                    "a changed invitation has no repeat rule",
                )?;
                let first = resolve(
                    std::slice::from_ref(event),
                    now.timestamp(),
                    year_ahead,
                    |_, _| {},
                );
                let year = first.first().map(|o| match &o.start {
                    EventTime::Day(day) => day.year(),
                    EventTime::At { moment, .. } => {
                        moment.timestamp().to_zoned_datetime(TimeZone::UTC).year()
                    }
                });
                check(
                    year == Some(9999),
                    "Rust's first occurrence ahead isn't in the year 9999",
                )?;
            }
            check(want["keys"] == decided["keys"], "the keys differ")?;
            check(
                steps_without(want, case, &changed) == steps_without(decided, case, &changed),
                "the steps differ through more than the changed invitations",
            )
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

/// Whether a planned reminder belongs to its occurrence's event: the primary copy is neither cancelled nor declined;
/// it has the reminder's minutes as a pop-up (its own, or its calendar's defaults), or the reminder is a starting-now
/// alert (0 minutes) for a meeting with the alert on; the keys name its account, calendar and event and end in its
/// minutes; its start is the reminder's time plus its minutes and its end the reminder's event end (for a whole day,
/// within a day's offsets of that day's midnight UTC).
///
/// Not seen: the start part of the keys, the order, and a reminder the event has that Rust leaves out.
fn reminder_is_the_events(case: &Value, reminder: &Value) -> bool {
    let group = usize::try_from(reminder["occurrence"].as_u64().unwrap()).unwrap();
    let copies = list(&case["merged"])[group].as_str().unwrap();
    let primary: usize = copies.split(' ').next().unwrap().parse().unwrap();
    let occurrence = &case["occurrences"][primary];
    let event = &case["events"][usize::try_from(occurrence["event"].as_u64().unwrap()).unwrap()];
    let minutes = reminder["minutes_before"].as_i64().unwrap();
    let popup = format!("Popup {minutes}");
    let reminders = if event["use_default"].as_bool().unwrap() {
        list(&case["defaults"])
            .iter()
            .find(|d| d["account"] == event["account"] && d["calendar"] == event["calendar"])
            .map_or_else(Vec::new, |d| strings(&d["reminders"]))
    } else {
        strings(&event["reminders"])
    };
    let (has_it, suffix) = if reminder["kind"] == "StartingNow" {
        let meeting = list(&case["meetings"]).contains(&event["id"]);
        (
            minutes == 0 && meeting && case["starting_now"] == true,
            "@start".to_owned(),
        )
    } else {
        (reminders.contains(&popup), format!("@{minutes}"))
    };
    let id = event["recurring_event_id"]
        .as_str()
        .unwrap_or_else(|| text(event, "id"));
    let occurrence_key = text(reminder, "occurrence_key");
    let keyed = occurrence_key.starts_with(&format!(
        "{}|{}|{id}|",
        text(event, "account"),
        text(event, "calendar")
    )) && text(reminder, "key").starts_with(occurrence_key)
        && text(reminder, "key").ends_with(&suffix);
    let start = civil_times(text(reminder, "fire_at"))
        .1
        .checked_add(SignedDuration::from_mins(minutes))
        .unwrap();
    let near = |time: DateTime, written: &str| {
        let expected = civil_times(written).1;
        if written.len() == 10 {
            time.duration_since(expected).abs() <= SignedDuration::from_hours(26)
        } else {
            time == expected
        }
    };
    event["status"] != "Cancelled"
        && event["self_response"] != "Declined"
        && has_it
        && keyed
        && near(start, text(occurrence, "start"))
        && near(
            civil_times(text(reminder, "event_end")).1,
            text(occurrence, "end"),
        )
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
            if let Err(why_not) = justify(decision.why, case, &want, &rust_decided, zone_data) {
                panic!("{name}: decided as {:?}, but {why_not}", decision.why);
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

/// What Rust plans for a case, written as `csharp_plan` writes C#'s. An error must name one of the case's occurrences.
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
            let Some(expected) = expected else {
                panic!(
                    "{}: Rust fails at {:?}, where C# planned no time past jiff's last moment",
                    text(case, "name"),
                    error.key
                );
            };
            assert_eq!(
                error.key,
                expected,
                "{}: the error names another occurrence than the first C# planned past jiff's last moment for",
                text(case, "name")
            );
            assert!(merged.iter().any(|m| occurrence_key(m) == error.key));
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
        81,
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
        50,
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

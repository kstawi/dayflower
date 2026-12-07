// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files tests/corpus/editing-*.json, recorded from the C# `Dayflower.Core.Editing` by `dayflower-dev
//! record-corpus`: every case must come out the same in Rust, apart from the differences the project owner decided
//! in docs/RUST-PORT.md, section 8, each written out in `DECIDED` below.
//!
//! Zone rules come from IANA's data in Rust and from Windows' in C# (decided on 2026-12-07). A case that turns on a
//! zone lists the offsets C# used; a case may differ only where jiff gives one of those instants another offset, and
//! from 2020 on that may only happen in the zones where Windows' data is known to be behind.

mod common;

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use common::{time, weekday};
use dayflower_core::calendar::{CalendarSystem, DateNames};
use dayflower_core::editing::series_shift::move_series;
use dayflower_core::editing::series_split::{continue_after, end_before, occurrences_before};
use dayflower_core::editing::{
    EventEdit, EventTarget, GuestEdit, OutOfRange, RecurrenceRule, RepeatFrequency,
    UnwritableUntil, WeekOfMonth,
};
use dayflower_core::model::{
    CalendarEvent, EventKey, EventKind, EventTime, EventVisibility, ReminderSettings,
    WorkspaceDetails,
};
use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, TimeZone};
use serde_json::{Map, Value, json};

/// A case the project owner decided should differ from the C# output (docs/RUST-PORT.md, section 8).
struct Decided {
    case: &'static str,
    why: Why,
    /// What C# gave when it was decided; if that changes, the decision needs a fresh look.
    csharp: &'static str,
    /// What Rust gives instead, written out by hand.
    rust: &'static str,
}

/// Which decision of 2026-12-07 lets a case differ.
#[derive(Clone, Copy)]
enum Why {
    /// Zone rules come from IANA's data, not Windows': jiff gives something the case placed in a zone another offset.
    ZoneData,
    /// The Rust app's dates end where jiff's do, late on 30 December 9999, about a day before .NET's: C# gives a time
    /// on 31 December 9999.
    PastJiff,
}

/// 2026-12-07: zone rules come from IANA's data, not Windows'.
const DECIDED_BUILD: &[Decided] = &[
    // Windows' data has summer time in Poland in 1975; IANA's doesn't, so 23:59:59 is an hour later in UTC.
    Decided {
        why: Why::ZoneData,
        case: "zone data: Warsaw in summer 1975",
        csharp: r#"RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=19750627T215959Z | {"days":["Friday"],"frequency":"Weekly","interval":1,"until":"1975-06-27"}"#,
        rust: r#"RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=19750627T225959Z | {"days":["Friday"],"frequency":"Weekly","interval":1,"until":"1975-06-27"}"#,
    },
    // Samoa skipped 30 December 2011 in IANA's data, so its 23:59:59 can't be written, as where C# finds a time
    // skipped; Windows' data has that day at -10:00.
    Decided {
        why: Why::ZoneData,
        case: "zone data: Apia's skipped 30 December 2011",
        csharp: r#"RRULE:FREQ=DAILY;UNTIL=20111231T095959Z | {"days":[],"frequency":"Daily","interval":1,"until":"2011-12-30"}"#,
        rust: "throws ArgumentException",
    },
    // Almaty moved from +06:00 to +05:00 at midnight on 1 March 2024 in IANA's data, so 23:00 to 24:00 on 29 February
    // happens twice and the later pass (+05:00) is taken; Windows' data on the recording PC has no change.
    Decided {
        why: Why::ZoneData,
        case: "zone data: Almaty until 2024-02-29",
        csharp: r#"RRULE:FREQ=DAILY;UNTIL=20240229T175959Z | {"days":[],"frequency":"Daily","interval":1,"until":"2024-02-29"}"#,
        rust: r#"RRULE:FREQ=DAILY;UNTIL=20240229T185959Z | {"days":[],"frequency":"Daily","interval":1,"until":"2024-02-29"}"#,
    },
    // Volgograd moved from +04:00 to +03:00 on 27 December 2020 in IANA's data; Windows' data on the recording PC has
    // +05:00 before that.
    Decided {
        why: Why::ZoneData,
        case: "zone data: Volgograd until 2020-12-26",
        csharp: r#"RRULE:FREQ=DAILY;UNTIL=20201226T185959Z | {"days":[],"frequency":"Daily","interval":1,"until":"2020-12-26"}"#,
        rust: r#"RRULE:FREQ=DAILY;UNTIL=20201226T195959Z | {"days":[],"frequency":"Daily","interval":1,"until":"2020-12-26"}"#,
    },
    // The same move: 1 March 2024 is +05:00 in IANA's data.
    Decided {
        why: Why::ZoneData,
        case: "zone data: Almaty until 2024-03-01",
        csharp: r#"RRULE:FREQ=DAILY;UNTIL=20240301T175959Z | {"days":[],"frequency":"Daily","interval":1,"until":"2024-03-01"}"#,
        rust: r#"RRULE:FREQ=DAILY;UNTIL=20240301T185959Z | {"days":[],"frequency":"Daily","interval":1,"until":"2024-03-01"}"#,
    },
];

/// 2026-12-07, as above: in the year 1, IANA's data has New York on local mean time (-04:56:02), Windows' on -05:00.
const DECIDED_PARSE: &[Decided] = &[Decided {
    why: Why::ZoneData,
    case: "zone data: the first second .NET has, read in New York",
    csharp: r#"{"days":[],"frequency":"Daily","interval":1,"until":"0001-01-01"} | RRULE:FREQ=DAILY;UNTIL=00010102T045959Z"#,
    rust: r#"{"days":[],"frequency":"Daily","interval":1,"until":"0001-01-01"} | RRULE:FREQ=DAILY;UNTIL=00010102T045601Z"#,
}];

const DECIDED_SHIFT: &[Decided] = &[
    // 2026-12-07, as above: the series' first day keeps 10:00 local time, which IANA's data puts at +01:00.
    Decided {
        why: Why::ZoneData,
        case: "zone data: a series that started in Warsaw in summer 1975",
        csharp: "1975-06-02T10:00:00+02:00 [Europe/Warsaw] | 1975-06-02T10:30:00+02:00 [Europe/Warsaw]",
        rust: "1975-06-02T10:00:00+01:00 [Europe/Warsaw] | 1975-06-02T10:30:00+01:00 [Europe/Warsaw]",
    },
    // Volgograd moved from +04:00 to +03:00 at 02:00 on 27 December 2020 in IANA's data, so 01:30 that night happens
    // twice and the later pass (+03:00) is taken; Windows' data on the recording PC has +04:00.
    Decided {
        why: Why::ZoneData,
        case: "zone data: Volgograd's first day, the night its clocks went back",
        csharp: "2020-12-27T01:30:00+04:00 [Europe/Volgograd] | 2020-12-27T02:30:00+04:00 [Europe/Volgograd]",
        rust: "2020-12-27T01:30:00+03:00 [Europe/Volgograd] | 2020-12-27T02:30:00+03:00 [Europe/Volgograd]",
    },
    // .NET doesn't know Troll, so C# moves the series in the start's offset. In IANA's data, Troll's clocks skip from
    // 01:00 to 03:00 that day; 01:30 is still skipped an hour later, so it is the later of its two readings.
    Decided {
        why: Why::ZoneData,
        case: "zone data: Troll, a zone .NET doesn't know, skips two hours",
        csharp: "2026-03-29T01:30:00+02:00 [Antarctica/Troll] | 2026-03-29T02:00:00+02:00 [Antarctica/Troll]",
        rust: "2026-03-29T04:30:00+02:00 [Antarctica/Troll] | 2026-03-29T05:00:00+02:00 [Antarctica/Troll]",
    },
    // 2026-12-07: the Rust app's dates end where jiff's do, so a series moved to 9999-12-31T10:00Z is out of range.
    Decided {
        why: Why::PastJiff,
        case: "jiff range: a timed move past jiff's last instant",
        csharp: "9999-12-31T10:00:00+00:00 | 9999-12-31T11:00:00+00:00",
        rust: "throws ArgumentOutOfRangeException",
    },
    // The same, through New York's zone: the new start is 04:30 UTC on 31 December 9999.
    Decided {
        why: Why::PastJiff,
        case: "jiff range: a move in New York past jiff's last instant",
        csharp: "9999-12-30T23:30:00-05:00 [America/New_York] | 9999-12-31T00:00:00-05:00 [America/New_York]",
        rust: "throws ArgumentOutOfRangeException",
    },
];

/// Zones whose offsets jiff and Windows' data may give differently from 2020 on (docs/RUST-PORT.md, section 8).
const BEHIND_IN_WINDOWS: [&str; 8] = [
    "America/Vancouver",
    "America/Edmonton",
    "Africa/Casablanca",
    "Asia/Almaty",
    "America/Scoresbysund",
    "Europe/Volgograd",
    // Zones .NET doesn't know, so C# treats them as no zone.
    "Antarctica/Troll",
    "America/Ciudad_Juarez",
];

/// The message `move_series` panics with where C# throws.
const MIXED_KINDS: &str = "the new start and end must both be all-day or both timed";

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

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

fn lines(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list of lines: {value}"))
        .iter()
        .map(|line| line.as_str().unwrap().to_owned())
        .collect()
}

/// A case's start: an all-day date, or a moment in its zone.
fn start(case: &Value, field: &str, zone: &str) -> EventTime {
    time(&text(case, field), case[zone].as_str())
}

/// Whether jiff gives anything the case recorded in a zone another offset than C# used: an instant read in the zone
/// ("...Z"), or a wall-clock time placed in it, the later pass where it happens twice, none where it is skipped.
/// Panics on a difference from 2020 on outside the zones where Windows' data is known to be behind: that is a finding,
/// not a decided difference.
fn zone_data_differs(case: &Value) -> bool {
    let Some(offsets) = case["offsets"].as_array() else {
        return false;
    };
    let mut differs = false;
    for entry in offsets {
        let entry = entry.as_str().unwrap();
        // A zone .NET doesn't know: C# treated it as no zone, which differs where jiff knows it.
        if let Some(zone) = entry.strip_suffix(" unknown") {
            if TimeZone::get(zone).is_ok() {
                assert!(
                    BEHIND_IN_WINDOWS.contains(&zone),
                    "{}: jiff knows {zone} where .NET doesn't; a finding to report",
                    text(case, "name")
                );
                differs = true;
            }
            continue;
        }
        let [zone, when, offset] = entry.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{entry:?} is a zone, a time and an offset");
        };
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let (hours, minutes) = offset[1..].split_once(':').unwrap();
        let csharp =
            sign * (hours.parse::<i32>().unwrap() * 3600 + minutes.parse::<i32>().unwrap() * 60);
        let tz =
            TimeZone::get(zone).unwrap_or_else(|e| panic!("{zone} is in jiff's database: {e}"));
        let (jiff, year) = match when.strip_suffix('Z') {
            Some(_) => {
                // C# can go up to 31 December 9999; jiff's last instant is late on the 30th.
                let instant: Timestamp = when.parse().unwrap_or_else(|e| {
                    assert!(when.starts_with("9999-12-3"), "{when:?} is an instant: {e}");
                    Timestamp::MAX
                });
                (
                    Some(tz.to_offset(instant)),
                    when[..4].parse::<i32>().unwrap(),
                )
            }
            None => {
                let local: DateTime = when.parse().unwrap();
                let offset = match tz.to_ambiguous_timestamp(local).offset() {
                    AmbiguousOffset::Unambiguous { offset } => Some(offset),
                    AmbiguousOffset::Fold { after, .. } => Some(after),
                    AmbiguousOffset::Gap { .. } => None,
                };
                (offset, i32::from(local.year()))
            }
        };
        if jiff.map(|o| o.seconds()) != Some(csharp) {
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

/// Compares every case's C# output with Rust's, both as text, letting only `decided` cases differ, and checks that
/// the file has at least `minimum` cases and there were `expected_decided` decided ones, figures written by hand at
/// each call.
fn compare(
    file: &str,
    minimum: usize,
    decided: &[Decided],
    expected_decided: usize,
    csharp: impl Fn(&Value) -> String,
    rust: impl Fn(&Value) -> String,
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
                want, decision.csharp,
                "{name}: the C# output changed, so the decision needs a fresh look"
            );
            match decision.why {
                Why::ZoneData => assert!(
                    zone_data,
                    "{name}: decided as zone data, but jiff gives everything the offset C# used"
                ),
                Why::PastJiff => assert!(
                    want.contains("9999-12-31T"),
                    "{name}: decided as past jiff's last instant, but C# gives no time on 31 December 9999"
                ),
            }
            want = decision.rust.to_owned();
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

// ---- Rules as the golden files write them --------------------------------------------------------------------

fn frequency_name(frequency: RepeatFrequency) -> &'static str {
    match frequency {
        RepeatFrequency::Daily => "Daily",
        RepeatFrequency::Weekly => "Weekly",
        RepeatFrequency::Monthly => "Monthly",
        RepeatFrequency::Yearly => "Yearly",
    }
}

const WEEKS: [(WeekOfMonth, i64); 5] = [
    (WeekOfMonth::First, 1),
    (WeekOfMonth::Second, 2),
    (WeekOfMonth::Third, 3),
    (WeekOfMonth::Fourth, 4),
    (WeekOfMonth::Last, -1),
];

/// A rule as the recorder writes it, null fields left out.
fn rule_json(rule: &RecurrenceRule) -> Value {
    let mut fields = Map::new();
    fields.insert("frequency".into(), json!(frequency_name(rule.frequency)));
    fields.insert("interval".into(), json!(rule.interval));
    let days: Vec<_> = rule.days.iter().map(|d| format!("{d:?}")).collect();
    fields.insert("days".into(), json!(days));
    if let Some(week) = rule.week_of_month {
        let number = WEEKS.iter().find(|(w, _)| *w == week).unwrap().1;
        fields.insert("week_of_month".into(), json!(number));
    }
    if let Some(count) = rule.count {
        fields.insert("count".into(), json!(count));
    }
    if let Some(until) = rule.until {
        fields.insert("until".into(), json!(until.to_string()));
    }
    Value::Object(fields)
}

fn rule_of(value: &Value) -> RecurrenceRule {
    let frequency = [
        RepeatFrequency::Daily,
        RepeatFrequency::Weekly,
        RepeatFrequency::Monthly,
        RepeatFrequency::Yearly,
    ]
    .into_iter()
    .find(|f| frequency_name(*f) == value["frequency"])
    .unwrap();
    RecurrenceRule {
        frequency,
        interval: u32::try_from(value["interval"].as_u64().unwrap()).unwrap(),
        days: value["days"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| weekday(d.as_str().unwrap()))
            .collect(),
        week_of_month: value["week_of_month"]
            .as_i64()
            .map(|n| WEEKS.iter().find(|(_, number)| *number == n).unwrap().0),
        count: value["count"].as_u64().map(|n| u32::try_from(n).unwrap()),
        until: value["until"].as_str().map(|d| d.parse().unwrap()),
    }
}

/// The .NET exception C# throws where `to_rrule` returns `error`.
fn thrown(error: UnwritableUntil) -> String {
    match error {
        UnwritableUntil::Skipped { .. } => "throws ArgumentException".into(),
        UnwritableUntil::OutOfRange { .. } => "throws ArgumentOutOfRangeException".into(),
    }
}

/// What `RecurrenceRule::parse` gave: "error", "none", or the rule and the line it writes.
fn parsed(
    result: Result<Option<RecurrenceRule>, impl std::error::Error>,
    start: &EventTime,
) -> String {
    match result {
        Err(_) => "error".into(),
        Ok(None) => "none".into(),
        Ok(Some(rule)) => format!(
            "{} | {}",
            rule_json(&rule),
            rule.to_rrule(start).unwrap_or_else(thrown)
        ),
    }
}

// ---- The golden files ----------------------------------------------------------------------------------------

#[test]
fn every_recorded_rule_reads_as_in_csharp() {
    compare(
        "editing-parse",
        111,
        DECIDED_PARSE,
        1,
        |case| match (case.get("error"), case.get("rule")) {
            (Some(_), _) => "error".into(),
            (None, None) => "none".into(),
            (None, Some(rule)) => format!("{rule} | {}", text(case, "rewritten")),
        },
        |case| {
            let start = start(case, "start", "time_zone");
            parsed(RecurrenceRule::parse(&text(case, "line"), &start), &start)
        },
    );
}

#[test]
fn every_built_rule_is_written_as_in_csharp() {
    compare(
        "editing-build",
        49,
        DECIDED_BUILD,
        5,
        |case| match (case.get("error"), case.get("read_back")) {
            (Some(error), _) => format!("throws {}", error.as_str().unwrap()),
            (None, Some(rule)) => format!("{} | {rule}", text(case, "line")),
            (None, None) => format!("{} | none", text(case, "line")),
        },
        |case| {
            let start = start(case, "start", "time_zone");
            let line = match rule_of(&case["rule"]).to_rrule(&start) {
                Ok(line) => line,
                Err(error) => return thrown(error),
            };
            match RecurrenceRule::parse(&line, &start) {
                Ok(Some(rule)) => format!("{line} | {}", rule_json(&rule)),
                Ok(None) => format!("{line} | none"),
                Err(_) => format!("{line} | error"),
            }
        },
    );
}

/// A calendar as .NET names its class.
fn calendar(name: &str) -> CalendarSystem {
    match name {
        "GregorianCalendar" => CalendarSystem::Gregorian,
        "ThaiBuddhistCalendar" => CalendarSystem::ThaiBuddhist,
        "UmAlQuraCalendar" => CalendarSystem::UmAlQura,
        "PersianCalendar" => CalendarSystem::Persian,
        _ => panic!("{name:?} is a calendar the port knows"),
    }
}

fn names_list<const N: usize>(value: &Value, field: &str) -> [String; N] {
    let names: Vec<String> = value[field]
        .as_array()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .iter()
        .map(|n| n.as_str().unwrap().to_owned())
        .collect();
    names.try_into().unwrap()
}

#[test]
fn every_description_reads_as_in_csharp() {
    let names: HashMap<String, DateNames> = corpus("date-names")
        .iter()
        .map(|c| {
            let names = DateNames {
                calendar: calendar(&text(c, "calendar")),
                day_names: names_list(c, "day_names"),
                month_names: names_list(c, "month_names"),
                month_genitive_names: names_list(c, "month_genitive_names"),
                abbreviated_month_names: names_list(c, "abbreviated_month_names"),
                abbreviated_month_genitive_names: names_list(c, "abbreviated_month_genitive_names"),
            };
            (text(c, "culture"), names)
        })
        .collect();
    compare(
        "editing-describe",
        209,
        &[],
        0,
        |case| match case.get("description") {
            Some(description) => description.as_str().unwrap().to_owned(),
            None => "error".into(),
        },
        |case| {
            let start = start(case, "start", "time_zone");
            let rule = RecurrenceRule::parse(&text(case, "line"), &start)
                .unwrap()
                .expect("a rule the editor can show");
            rule.describe(&start, &names[&text(case, "names")])
                .unwrap_or_else(|_| "error".into())
        },
    );
}

#[test]
fn every_split_matches_csharp() {
    compare(
        "editing-split",
        53,
        &[],
        0,
        // In the order the app calls them: OccurrencesBefore (or the given count), ContinueAfter, EndBefore; the
        // calls after one that throws aren't made.
        |case| {
            let before = case["occurrences_before"]
                .as_u64()
                .map_or("-".into(), |n| n.to_string());
            match case.get("error") {
                // Which call threw: "OccurrencesBefore: ArgumentOutOfRangeException".
                Some(error) => format!(
                    "{before} | error in {}",
                    error.as_str().unwrap().split(':').next().unwrap()
                ),
                None => format!(
                    "{before} | {} | {}",
                    lines(&case["continue_after"]).join(" / "),
                    lines(&case["end_before"]).join(" / ")
                ),
            }
        },
        |case| {
            let recurrence = lines(&case["recurrence"]);
            let occurrence = start(case, "occurrence_start", "time_zone");
            let (before, count) = match case["start"].as_str() {
                Some(_) => {
                    let mut series = CalendarEvent::new(
                        EventKey::new("google:corpus", "primary", &text(case, "name")),
                        start(case, "start", "time_zone"),
                        start(case, "end", "time_zone"),
                    );
                    series.recurrence = recurrence.clone();
                    match occurrences_before(&series, &occurrence) {
                        Ok(count) => (count.to_string(), count),
                        Err(_) => return "- | error in OccurrencesBefore".into(),
                    }
                }
                None => (
                    "-".into(),
                    usize::try_from(case["given"].as_u64().unwrap()).unwrap(),
                ),
            };
            let Ok(after) = continue_after(&recurrence, count) else {
                return format!("{before} | error in ContinueAfter");
            };
            let Ok(end) = end_before(&recurrence, &occurrence) else {
                return format!("{before} | error in EndBefore");
            };
            format!("{before} | {} | {}", after.join(" / "), end.join(" / "))
        },
    );
}

#[test]
fn every_shift_matches_csharp() {
    compare(
        "editing-shift",
        34,
        DECIDED_SHIFT,
        5,
        |case| match case.get("error") {
            Some(error) => format!("throws {}", error.as_str().unwrap()),
            None => format!("{} | {}", text(case, "start"), text(case, "end")),
        },
        |case| {
            let mut series = CalendarEvent::new(
                EventKey::new("google:corpus", "primary", &text(case, "name")),
                start(case, "series_start", "series_time_zone"),
                start(case, "series_end", "series_time_zone"),
            );
            series.recurrence = vec!["RRULE:FREQ=WEEKLY".into()];
            let occurrence = start(case, "occurrence_start", "series_time_zone");
            let (new_start, new_end) = (
                start(case, "new_start", "new_time_zone"),
                start(case, "new_end", "new_time_zone"),
            );
            // C# throws where the new start and end aren't the same kind; Rust panics, and only there. Where C# throws
            // for a date out of its range, Rust returns an error.
            match catch_unwind(AssertUnwindSafe(|| {
                move_series(&series, &occurrence, &new_start, &new_end)
            })) {
                Ok(Ok((start, end))) => format!("{start} | {end}"),
                Ok(Err(OutOfRange)) => "throws ArgumentOutOfRangeException".into(),
                Err(panic) if panic.downcast_ref::<&str>() == Some(&MIXED_KINDS) => {
                    "throws InvalidOperationException".into()
                }
                Err(panic) => resume_unwind(panic),
            }
        },
    );
}

#[test]
fn every_edit_says_what_it_sets_as_in_csharp() {
    compare(
        "editing-edits",
        18,
        &[],
        0,
        |case| format!("{} {}", case["is_empty"], case["affects_guests"]),
        |case| {
            let day = Some(EventTime::all_day(common::date(2026, 11, 6)));
            let mut edit = EventEdit::default();
            match case["set"].as_str() {
                None => {}
                Some("Summary") => edit.summary = Some("Planning".into()),
                Some("Location") => edit.location = Some("Room 1".into()),
                Some("Description") => edit.description = Some("Notes".into()),
                Some("Start") => edit.start = day,
                Some("End") => edit.end = day,
                Some("Recurrence") => edit.recurrence = Some(Vec::new()),
                Some("Guests") => edit.guests = Some(Vec::<GuestEdit>::new()),
                Some("GuestsCanModify") => edit.guests_can_modify = Some(false),
                Some("GuestsCanInviteOthers") => edit.guests_can_invite_others = Some(false),
                Some("GuestsCanSeeOtherGuests") => edit.guests_can_see_other_guests = Some(false),
                Some("Meet") => edit.meet = Some(false),
                Some("Reminders") => edit.reminders = Some(ReminderSettings::default()),
                Some("ColorId") => edit.color_id = Some(String::new()),
                Some("IsBusy") => edit.is_busy = Some(false),
                Some("Visibility") => edit.visibility = Some(EventVisibility::Default),
                Some("Kind") => edit.kind = Some(EventKind::Default),
                Some("Workspace") => edit.workspace = Some(WorkspaceDetails::default()),
                Some(other) => panic!("{other} is a property of EventEdit"),
            }
            format!("{} {}", edit.is_empty(), edit.affects_guests())
        },
    );
}

#[test]
fn every_target_names_its_series_as_in_csharp() {
    compare(
        "editing-targets",
        4,
        &[],
        0,
        |case| {
            format!(
                "{} {} {:?}",
                text(case, "calendar_id"),
                case["is_repeating"],
                case["series_id"].as_str()
            )
        },
        |case| {
            let start = time("2026-11-06T10:00:00+01:00", Some(common::WARSAW));
            let end = time("2026-11-06T11:00:00+01:00", Some(common::WARSAW));
            let recurring = case["recurring_event_id"].as_str().map(str::to_owned);
            let mut event = CalendarEvent::new(
                EventKey::new("google:corpus", "team@example.com", "event1"),
                start.clone(),
                end.clone(),
            );
            if case["has_recurrence"].as_bool().unwrap() {
                event.recurrence = vec!["RRULE:FREQ=WEEKLY".into()];
            }
            event.original_start = recurring.as_ref().map(|_| start.clone());
            event.recurring_event_id = recurring;
            let target = EventTarget {
                original_start: event.original_start.clone(),
                event,
                occurrence_start: start,
                occurrence_end: end,
            };
            format!(
                "{} {} {:?}",
                target.calendar_id(),
                target.is_repeating(),
                target.series_id()
            )
        },
    );
}

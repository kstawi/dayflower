// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files of the display maths that depend on time zones, recorded by `dayflower-dev record-corpus` from
//! the C# `LocalSpan`, `LocalDays`, `WorldClock` and `Cities`: display-spans.json, display-local-days.json,
//! display-world-clock.json, display-zone-sweep.json, display-clock-text.json and display-cities.json.
//!
//! Zone rules come from IANA's data as jiff bundles it, not from Windows' as in C# (docs/RUST-PORT.md, section 8,
//! 2026-12-07). Each case records the UTC offsets .NET used, at instants and at the wall-clock times it placed in a
//! zone, and a case may differ from C# only where jiff gives one of those another offset, or past the end of jiff's
//! range (decided the same day). From 2020 on, zone data may only differ in the zones where Windows' data is known to
//! be behind. Every such case is written out by hand below, with what Rust gives instead.

mod common;

use common::time;
use dayflower_core::display::world_clock::{self, format_day, format_difference};
use dayflower_core::display::{LocalSpan, cities, local_days};
use jiff::civil::{Date, DateTime};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

/// Why a case is decided to differ from C#.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// jiff's offset at the instant differs from the one .NET used.
    ZoneData,
    /// C#'s answer is past jiff's last moment, so Rust gives that last moment.
    Range,
}

/// A case decided to differ from C#, and what Rust gives instead, written as the golden file writes it.
struct Decided {
    case: &'static str,
    rust: &'static str,
    why: Why,
}

const fn zone_data(case: &'static str, rust: &'static str) -> Decided {
    Decided {
        case,
        rust,
        why: Why::ZoneData,
    }
}

const DECIDED_SPANS: &[Decided] = &[];
const DECIDED_SPANS_COUNT: usize = 0;

const DECIDED_LOCAL_DAYS: &[Decided] = &[
    // Windows' data has Morocco on +00 from 1 January to 22 March 2026; IANA's only from 15 February (Ramadan).
    zone_data("zone: Africa/Casablanca 2026-01-15", "2026-01-14T23:00:00Z"),
    // C# gives midnight of 31 December 9999, after jiff's last moment (22:00:00.999999999 UTC on 30 December).
    Decided {
        case: "range: the last day in UTC",
        rust: "9999-12-30T22:00:00.999999999Z",
        why: Why::Range,
    },
    Decided {
        case: "range: the last day, 12 hours behind UTC",
        rust: "9999-12-30T22:00:00.999999999Z",
        why: Why::Range,
    },
];
const DECIDED_LOCAL_DAYS_COUNT: usize = 3;

const DECIDED_WORLD_CLOCK: &[Decided] = &[
    // Older history: Windows applies today's EU rule to 1990; Poland's summer time had ended on 30 September.
    zone_data(
        "older history: Warsaw in October 1990",
        "1990-10-15T13:00:00 +01:00:00 0",
    ),
];
const DECIDED_WORLD_CLOCK_COUNT: usize = 1;

/// Readings of the zone sweep, named "zone now", with Rust's "time difference day-offset". British Columbia and
/// Alberta keep summer time from 8 March 2026 in IANA's data; Windows' still has them change back each November.
/// Windows' data has Morocco on +00 from 1 January 2026; IANA's from 15 February.
const DECIDED_READINGS: &[Decided] = &[
    zone_data(
        "America/Vancouver 2026-11-01T09:00:00Z",
        "2026-11-01T02:00:00 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2027-03-14T09:59:59Z",
        "2027-03-14T02:59:59 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2027-11-07T09:00:00Z",
        "2027-11-07T02:00:00 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2028-03-12T09:59:59Z",
        "2028-03-12T02:59:59 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2028-11-05T09:00:00Z",
        "2028-11-05T02:00:00 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2029-03-11T09:59:59Z",
        "2029-03-11T02:59:59 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2029-11-04T09:00:00Z",
        "2029-11-04T02:00:00 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2030-01-15T12:00:00Z",
        "2030-01-15T05:00:00 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2030-03-10T09:59:59Z",
        "2030-03-10T02:59:59 -07:00:00 0",
    ),
    zone_data(
        "America/Vancouver 2030-11-03T09:00:00Z",
        "2030-11-03T02:00:00 -07:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2026-11-01T08:00:00Z",
        "2026-11-01T02:00:00 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2027-03-14T08:59:59Z",
        "2027-03-14T02:59:59 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2027-11-07T08:00:00Z",
        "2027-11-07T02:00:00 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2028-03-12T08:59:59Z",
        "2028-03-12T02:59:59 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2028-11-05T08:00:00Z",
        "2028-11-05T02:00:00 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2029-03-11T08:59:59Z",
        "2029-03-11T02:59:59 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2029-11-04T08:00:00Z",
        "2029-11-04T02:00:00 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2030-01-15T12:00:00Z",
        "2030-01-15T06:00:00 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2030-03-10T08:59:59Z",
        "2030-03-10T02:59:59 -06:00:00 0",
    ),
    zone_data(
        "America/Edmonton 2030-11-03T08:00:00Z",
        "2030-11-03T02:00:00 -06:00:00 0",
    ),
    zone_data(
        "Africa/Casablanca 2026-01-01T00:00:00Z",
        "2026-01-01T01:00:00 +01:00:00 0",
    ),
    zone_data(
        "Africa/Casablanca 2026-01-15T12:00:00Z",
        "2026-01-15T13:00:00 +01:00:00 0",
    ),
];
const DECIDED_READINGS_COUNT: usize = 22;

/// A zone whose offset changes from 2020 to 2030 differ: the changes only C# has, and those only jiff has.
struct DecidedChanges {
    zone: &'static str,
    csharp_only: &'static [&'static str],
    jiff_only: &'static [&'static str],
}

const DECIDED_CHANGES: &[DecidedChanges] = &[
    DecidedChanges {
        zone: "America/Vancouver",
        csharp_only: &[
            "2026-11-01T09:00:00Z -08:00:00",
            "2027-03-14T10:00:00Z -07:00:00",
            "2027-11-07T09:00:00Z -08:00:00",
            "2028-03-12T10:00:00Z -07:00:00",
            "2028-11-05T09:00:00Z -08:00:00",
            "2029-03-11T10:00:00Z -07:00:00",
            "2029-11-04T09:00:00Z -08:00:00",
            "2030-03-10T10:00:00Z -07:00:00",
            "2030-11-03T09:00:00Z -08:00:00",
        ],
        jiff_only: &[],
    },
    DecidedChanges {
        zone: "America/Edmonton",
        csharp_only: &[
            "2026-11-01T08:00:00Z -07:00:00",
            "2027-03-14T09:00:00Z -06:00:00",
            "2027-11-07T08:00:00Z -07:00:00",
            "2028-03-12T09:00:00Z -06:00:00",
            "2028-11-05T08:00:00Z -07:00:00",
            "2029-03-11T09:00:00Z -06:00:00",
            "2029-11-04T08:00:00Z -07:00:00",
            "2030-03-10T09:00:00Z -06:00:00",
            "2030-11-03T08:00:00Z -07:00:00",
        ],
        jiff_only: &[],
    },
    DecidedChanges {
        zone: "Africa/Casablanca",
        csharp_only: &["2026-01-01T00:00:00Z +00:00:00"],
        jiff_only: &["2026-02-15T02:00:00Z +00:00:00"],
    },
];
const DECIDED_CHANGES_COUNT: usize = 3;

fn corpus(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../tests/corpus/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"].as_array().expect("a list of cases").clone()
}

fn text<'a>(case: &'a Value, field: &str) -> &'a str {
    case[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {case}"))
}

fn zone(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn wall(value: &str) -> DateTime {
    value
        .parse()
        .unwrap_or_else(|e| panic!("{value:?} is a wall-clock time: {e}"))
}

fn day(value: &str) -> Date {
    value
        .parse()
        .unwrap_or_else(|e| panic!("{value:?} is a date: {e}"))
}

fn instant(value: &str) -> Timestamp {
    value
        .parse()
        .unwrap_or_else(|e| panic!("{value:?} is an instant: {e}"))
}

/// "+01:00:00", "-04:56:02" or "+26:00:00" in seconds.
fn seconds(offset: &str) -> i32 {
    let (sign, rest) = offset.split_at(1);
    let parts: Vec<i32> = rest.split(':').map(|p| p.parse().unwrap()).collect();
    let size = parts[0] * 3600 + parts[1] * 60 + parts[2];
    if sign == "-" { -size } else { size }
}

/// As the golden files write a difference: "+01:00:00".
fn offset_text(difference: SignedDuration) -> String {
    let size = difference.unsigned_abs().as_secs();
    let sign = if difference.is_negative() { '-' } else { '+' };
    format!(
        "{sign}{:02}:{:02}:{:02}",
        size / 3600,
        size / 60 % 60,
        size % 60
    )
}

/// As the golden files write an instant: fractions of a second only where there are some.
fn utc_text(moment: Timestamp) -> String {
    moment.strftime("%Y-%m-%dT%H:%M:%S%.fZ").to_string()
}

/// As the golden files write a wall-clock time: fractions of a second only where there are some.
fn wall_text(time: DateTime) -> String {
    let text = time.strftime("%Y-%m-%dT%H:%M:%S%.f").to_string();
    match text.split_once('.') {
        Some((whole, fraction)) if fraction.trim_end_matches('0').is_empty() => whole.to_owned(),
        Some((whole, fraction)) => format!("{whole}.{}", fraction.trim_end_matches('0')),
        None => text,
    }
}

/// Zones whose offsets jiff and Windows' data may give differently from 2020 on (docs/RUST-PORT.md, section 8).
const BEHIND_IN_WINDOWS: [&str; 5] = [
    "America/Vancouver",
    "America/Edmonton",
    "Africa/Casablanca",
    "Asia/Almaty",
    "America/Scoresbysund",
];

/// Whether jiff gives `zone` another offset (in seconds; `None` where the time is skipped) than C# did, at a time of
/// `year`. Panics on a difference from 2020 on outside the zones where Windows' data is known to be behind: that is a
/// finding to report, not a decided difference.
fn offsets_differ(
    case: &str,
    zone: &str,
    when: &str,
    jiff: Option<i32>,
    csharp: Option<i32>,
    year: i32,
) -> bool {
    let differs = jiff != csharp;
    assert!(
        !differs || year < 2020 || BEHIND_IN_WINDOWS.contains(&zone),
        "{case}: jiff puts {when} in {zone} at {jiff:?} where C# used {csharp:?}; a finding to report"
    );
    differs
}

/// Whether jiff gives anything the case recorded in a zone ("zone when offset") another offset than C# used: an
/// instant read in the zone ("...Z"), or a wall-clock time placed in it, looked up as `local_days::start_utc` does
/// (the later pass where it happens twice, none where it is skipped).
fn zone_data_differs(case: &Value) -> bool {
    let name = text(case, "name");
    let mut differs = false;
    for entry in case["offsets"].as_array().expect("offsets") {
        let entry = entry.as_str().unwrap();
        let [zone_name, when, offset] = entry.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{entry:?} is a zone, a time and an offset");
        };
        let csharp = (offset != "skipped").then(|| seconds(offset));
        let tz = zone(zone_name);
        let (jiff, year) = if when.ends_with('Z') {
            // C# goes up to 31 December 9999; jiff's last instant is late on the 30th.
            let moment = when.parse().unwrap_or_else(|e| {
                assert!(when.starts_with("9999-12-3"), "{when:?} is an instant: {e}");
                Timestamp::MAX
            });
            (
                Some(tz.to_offset(moment).seconds()),
                when[..4].parse().unwrap(),
            )
        } else {
            let local = wall(when);
            let offset = match tz.to_ambiguous_timestamp(local).offset() {
                AmbiguousOffset::Unambiguous { offset }
                | AmbiguousOffset::Fold { after: offset, .. } => Some(offset.seconds()),
                AmbiguousOffset::Gap { .. } => None,
            };
            (offset, i32::from(local.year()))
        };
        differs |= offsets_differ(name, zone_name, when, jiff, csharp, year);
    }
    differs
}

/// Compares Rust's answer to C#'s, allowing only the decided differences: returns the difference to report, if any,
/// and counts the decided cases.
fn check(
    name: &str,
    csharp: &str,
    rust: &str,
    why: Option<Why>,
    decided: &[Decided],
    decided_seen: &mut usize,
) -> Option<String> {
    let entry = decided.iter().find(|d| d.case == name);
    match entry {
        None if rust == csharp => None,
        None => Some(format!("{name}\n  C#:   {csharp}\n  Rust: {rust}")),
        Some(entry) if rust == entry.rust && rust != csharp && why == Some(entry.why) => {
            *decided_seen += 1;
            None
        }
        Some(entry) => Some(format!(
            "{name}: decided to differ ({:?}) as {}\n  C#:   {csharp}\n  Rust: {rust} (zone data or range differs: {why:?})",
            entry.why, entry.rust
        )),
    }
}

fn report(
    file: &str,
    compared: usize,
    differences: &[String],
    decided: usize,
    decided_count: usize,
) {
    eprintln!(
        "{file}: {compared} compared, {} different, {decided} decided",
        differences.len()
    );
    assert!(
        differences.is_empty(),
        "{} of {compared} differ:\n{}",
        differences.len(),
        differences.join("\n")
    );
    assert_eq!(decided, decided_count, "{file}: the decided cases changed");
}

/// "start end all-day" for a span.
fn span_text(span: &LocalSpan) -> String {
    format!(
        "{} {} {}",
        wall_text(span.start),
        wall_text(span.end),
        span.is_all_day
    )
}

#[test]
fn every_recorded_span_is_the_same_as_in_csharp() {
    let cases = corpus("display-spans");
    assert!(cases.len() >= 42, "only {} cases", cases.len());

    let (mut differences, mut decided) = (Vec::new(), 0);
    for case in &cases {
        let name = text(case, "name");
        let viewer = zone(text(case, "zone"));
        let (start, end) = (
            time(text(case, "start"), None),
            time(text(case, "end"), None),
        );
        let rust = match (LocalSpan::of(&start, &end, &viewer), case["error"].as_str()) {
            (Ok(span), None) => span,
            // C# throws for an all-day event with no day after its first; Rust returns that day as an error.
            (Err(e), Some("ArgumentOutOfRangeException")) if Some(e.day) == start.date() => {
                continue;
            }
            (rust, csharp) => {
                differences.push(format!("{name}\n  C#:   {csharp:?}\n  Rust: {rust:?}"));
                continue;
            }
        };

        let csharp = LocalSpan {
            start: wall(text(case, "span_start")),
            end: wall(text(case, "span_end")),
            is_all_day: case["is_all_day"].as_bool().unwrap(),
        };
        let zone_differs = zone_data_differs(case);
        differences.extend(check(
            name,
            &span_text(&csharp),
            &span_text(&rust),
            zone_differs.then_some(Why::ZoneData),
            DECIDED_SPANS,
            &mut decided,
        ));

        // The rest is arithmetic on the span, checked on C#'s own span.
        let mut members = vec![
            format!("all-day-like {}", csharp.is_all_day_like()),
            format!("first {}", csharp.first_day()),
            format!("last {}", csharp.last_day()),
        ];
        let mut recorded = vec![
            format!(
                "all-day-like {}",
                case["is_all_day_like"].as_bool().unwrap()
            ),
            format!("first {}", text(case, "first_day")),
            format!("last {}", text(case, "last_day")),
        ];
        for row in case["overlaps"].as_array().unwrap() {
            let parts: Vec<&str> = row.as_str().unwrap().split(' ').collect();
            let got = csharp.overlaps(wall(parts[0]), wall(parts[1]));
            members.push(format!("{} {} {}", parts[0], parts[1], capital(got)));
            recorded.push(row.as_str().unwrap().to_owned());
        }
        for row in case["overlaps_days"].as_array().unwrap() {
            let parts: Vec<&str> = row.as_str().unwrap().split(' ').collect();
            let got = csharp.overlaps_days(day(parts[0]), day(parts[1]));
            members.push(format!("{} {} {}", parts[0], parts[1], capital(got)));
            recorded.push(row.as_str().unwrap().to_owned());
        }
        if members != recorded {
            differences.push(format!(
                "{name}: the span's members\n  C#:   {recorded:?}\n  Rust: {members:?}"
            ));
        }
    }
    report(
        "display-spans",
        cases.len(),
        &differences,
        decided,
        DECIDED_SPANS_COUNT,
    );
}

/// .NET writes booleans as "True" and "False".
fn capital(value: bool) -> &'static str {
    if value { "True" } else { "False" }
}

#[test]
fn every_recorded_day_starts_at_the_same_moment_as_in_csharp() {
    let cases = corpus("display-local-days");
    assert!(cases.len() >= 389, "only {} cases", cases.len());

    let (mut differences, mut decided) = (Vec::new(), 0);
    for case in &cases {
        let name = text(case, "name");
        assert!(
            case["error"].is_null(),
            "{name}: C# throws {}, which needs a decision",
            case["error"]
        );
        let viewer = zone(text(case, "zone"));
        let csharp = text(case, "utc");
        let rust = utc_text(local_days::start_utc(day(text(case, "day")), &viewer));
        let past_jiff = csharp.parse::<Timestamp>().is_err() && rust == utc_text(Timestamp::MAX);
        let why = if zone_data_differs(case) {
            Some(Why::ZoneData)
        } else {
            past_jiff.then_some(Why::Range)
        };
        differences.extend(check(
            name,
            csharp,
            &rust,
            why,
            DECIDED_LOCAL_DAYS,
            &mut decided,
        ));
    }
    report(
        "display-local-days",
        cases.len(),
        &differences,
        decided,
        DECIDED_LOCAL_DAYS_COUNT,
    );
}

/// "time difference day-offset" of a reading.
fn reading_text(reading: &world_clock::WorldClockReading) -> String {
    format!(
        "{} {} {}",
        wall_text(reading.time),
        offset_text(reading.difference),
        reading.day_offset
    )
}

#[test]
fn every_recorded_reading_is_the_same_as_in_csharp() {
    let cases = corpus("display-world-clock");
    assert!(cases.len() >= 29, "only {} cases", cases.len());

    let (mut differences, mut decided) = (Vec::new(), 0);
    for case in &cases {
        let name = text(case, "name");
        let (there, home) = (zone(text(case, "zone")), zone(text(case, "home")));
        let now = instant(text(case, "now"));
        let csharp = format!(
            "{} {} {}",
            text(case, "time"),
            text(case, "difference"),
            case["day_offset"].as_i64().unwrap()
        );
        let rust = reading_text(&world_clock::read(now, &there, &home));
        let zone_differs = zone_data_differs(case);
        differences.extend(check(
            name,
            &csharp,
            &rust,
            zone_differs.then_some(Why::ZoneData),
            DECIDED_WORLD_CLOCK,
            &mut decided,
        ));
    }
    report(
        "display-world-clock",
        cases.len(),
        &differences,
        decided,
        DECIDED_WORLD_CLOCK_COUNT,
    );
}

/// jiff's offset changes in `zone` from `from` up to `to`, as "instant offset".
fn jiff_changes(zone: &TimeZone, from: Timestamp, to: Timestamp) -> Vec<String> {
    let mut current = zone.to_offset(from);
    let mut changes = Vec::new();
    for transition in zone.following(from) {
        if transition.timestamp() >= to {
            break;
        }
        if transition.offset() != current {
            current = transition.offset();
            changes.push(format!(
                "{} {}",
                utc_text(transition.timestamp()),
                offset_text(SignedDuration::from_secs(i64::from(current.seconds())))
            ));
        }
    }
    changes
}

#[test]
fn every_city_zone_changes_and_reads_as_in_csharp() {
    let cases = corpus("display-zone-sweep");
    assert_eq!(
        cases.len(),
        88,
        "one case for each city zone: was the golden file recorded in full?"
    );

    let utc = zone("Etc/UTC");
    let (mut differences, mut readings, mut decided_readings, mut decided_changes) =
        (Vec::new(), 0, 0, 0);
    for case in &cases {
        let name = text(case, "zone");
        let tz = zone(name);
        let (from, to) = (instant(text(case, "from")), instant(text(case, "to")));

        // Every change, so one only jiff has is caught too.
        let start = offset_text(SignedDuration::from_secs(i64::from(
            tz.to_offset(from).seconds(),
        )));
        let csharp: Vec<String> = case["changes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_str().unwrap().to_owned())
            .collect();
        let rust = jiff_changes(&tz, from, to);
        if start != text(case, "start_offset") {
            differences.push(format!(
                "{name}: offset on {from}\n  C#:   {}\n  Rust: {start}",
                text(case, "start_offset")
            ));
        }
        if rust != csharp {
            let only = |a: &[String], b: &[String]| -> Vec<String> {
                a.iter().filter(|c| !b.contains(c)).cloned().collect()
            };
            let (csharp_only, jiff_only) = (only(&csharp, &rust), only(&rust, &csharp));
            assert!(
                BEHIND_IN_WINDOWS.contains(&name),
                "{name}: changes from 2020 on differ outside the zones where Windows' data is known to be behind; a \
                 finding to report\n  C# only:   {csharp_only:?}\n  jiff only: {jiff_only:?}"
            );
            match DECIDED_CHANGES.iter().find(|d| d.zone == name) {
                Some(d) if d.csharp_only == csharp_only && d.jiff_only == jiff_only => {
                    decided_changes += 1;
                }
                _ => differences.push(format!(
                    "{name}: changes\n  C# only:   {csharp_only:?}\n  jiff only: {jiff_only:?}"
                )),
            }
        } else if DECIDED_CHANGES.iter().any(|d| d.zone == name) {
            differences.push(format!(
                "{name}: decided to have other changes, but they're the same"
            ));
        }

        for row in case["readings"].as_array().unwrap() {
            readings += 1;
            let row = row.as_str().unwrap();
            let (now_text, csharp) = row.split_once(' ').unwrap();
            let now = instant(now_text);
            let rust = reading_text(&world_clock::read(now, &tz, &utc));
            // Read against UTC, so the difference is the zone's offset.
            let case_name = format!("{name} {now_text}");
            let zone_differs = offsets_differ(
                &case_name,
                name,
                now_text,
                Some(tz.to_offset(now).seconds()),
                Some(seconds(csharp.split(' ').nth(1).unwrap())),
                now_text[..4].parse().unwrap(),
            );
            differences.extend(check(
                &case_name,
                csharp,
                &rust,
                zone_differs.then_some(Why::ZoneData),
                DECIDED_READINGS,
                &mut decided_readings,
            ));
        }
    }

    eprintln!(
        "display-zone-sweep: {} zones' changes compared, {decided_changes} decided",
        cases.len()
    );
    assert_eq!(
        decided_changes, DECIDED_CHANGES_COUNT,
        "the decided zones changed"
    );
    report(
        "display-zone-sweep readings",
        readings,
        &differences,
        decided_readings,
        DECIDED_READINGS_COUNT,
    );
}

#[test]
fn every_recorded_difference_and_day_is_written_as_in_csharp() {
    let cases = corpus("display-clock-text");
    assert!(cases.len() >= 48, "only {} cases", cases.len());

    let mut differences = Vec::new();
    for case in &cases {
        let (got, label) = match case["difference_ticks"].as_i64() {
            Some(ticks) => (
                Some(format_difference(SignedDuration::from_nanos(ticks * 100))),
                format!("difference of {ticks} ticks"),
            ),
            None => {
                let day = i32::try_from(case["day_offset"].as_i64().unwrap()).unwrap();
                (format_day(day).map(str::to_owned), format!("day {day}"))
            }
        };
        let want = case["text"].as_str();
        if got.as_deref() != want {
            differences.push(format!("{label}\n  C#:   {want:?}\n  Rust: {got:?}"));
        }
    }
    eprintln!(
        "display-clock-text: {} cases compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn the_cities_are_the_same_as_in_csharp() {
    let cases = corpus("display-cities");
    let csharp: Vec<(&str, &str, &str)> = cases
        .iter()
        .map(|c| (text(c, "name"), text(c, "country"), text(c, "zone_id")))
        .collect();
    let rust: Vec<(&str, &str, &str)> = cities::ALL
        .iter()
        .map(|c| (c.name, c.country, c.zone_id))
        .collect();

    eprintln!(
        "display-cities: {} cities compared, {} different",
        csharp.len(),
        csharp.iter().zip(&rust).filter(|(a, b)| a != b).count()
            + csharp.len().abs_diff(rust.len())
    );
    assert_eq!(rust, csharp);
}

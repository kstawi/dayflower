// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files tests/corpus/search-*.json and display-city-search.json, recorded from the C#
//! `Dayflower.Core.Search` and `Cities.Find` by `dayflower-dev record-corpus`: every case must come out the same in
//! Rust, apart from the differences the project owner decided in docs/RUST-PORT.md, section 8, each written out in
//! `DECIDED_FIND` below.
//!
//! Zone rules come from IANA's data in Rust and from Windows' in C# (decided on 2026-12-07). A search case lists the
//! offsets C# used for the occurrences it worked out; a case may differ only where jiff gives one of those instants
//! another offset, and from 2020 on that may only happen in the zones where Windows' data is known to be behind. The
//! other decided cases sit at the ends of .NET's dates, each with a check that it is the kind the owner ruled on.
//!
//! City search takes the order of names from the caller (decided on 2026-12-07): each case runs with the order its
//! culture gave every city name in C#, so no city case may differ.

mod common;

use std::collections::{HashMap, HashSet};

use common::{at, time};
use dayflower_core::display::cities::{self, invariant_order};
use dayflower_core::model::{
    Attendee, AttendeeResponse, CalendarEvent, EventKey, EventPerson, EventStatus,
};
use dayflower_core::search::{DEFAULT_LIMIT, EventSearchIndex, FindError, fold, words};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use serde_json::Value;

/// A search case the project owner decided should differ from the C# output (docs/RUST-PORT.md, section 8).
struct Decided {
    case: &'static str,
    why: Why,
    /// What C# gave when it was decided; if that changes, the decision needs a fresh look.
    csharp: &'static str,
    /// What Rust gives instead, written out by hand.
    rust: &'static str,
}

/// Which decision lets a case differ; each is checked against the case.
#[derive(Debug, Clone, Copy)]
enum Why {
    /// 2026-12-07: zone rules come from IANA's data, not Windows'.
    ZoneData,
    /// 2026-12-07: the Rust app's dates end where jiff's do, and C# finds an occurrence past jiff's last moment.
    PastJiff,
    /// 2026-12-08: C# throws only because a time falls before .NET's first moment, on a clock or 14 hours before an
    /// all-day event, where Rust gives results.
    BeforeYear1,
    /// 2026-12-08: C#'s Ical.Net loses an occurrence in the year 9999 that Rust finds.
    LostIn9999,
}

const ALL_DAY_ON_DOTNETS_FIRST_DAY: &str = "count 2\n\
     google:1/primary/soon | 2026-11-09T10:00:00+01:00 [Europe/Warsaw] | 2026-11-09T11:00:00+01:00 [Europe/Warsaw] | -\n\
     google:1/primary/year1 | 0001-01-01 | 0001-01-02 | -";

const DECIDED_FIND: &[Decided] = &[
    // Windows' data has British Columbia back on standard time (-08:00) from 1 November 2026; IANA's keeps -07:00, so
    // the series' 09:00 is 16:00 UTC, before the Warsaw event at 16:30 UTC instead of after it.
    Decided {
        case: "zone data: a weekly series in Vancouver against an event in Warsaw",
        why: Why::ZoneData,
        csharp: "count 2\n\
                 google:1/primary/warsaw | 2026-11-06T17:30:00+01:00 [Europe/Warsaw] | 2026-11-06T18:00:00+01:00 [Europe/Warsaw] | -\n\
                 google:1/primary/vancouver | 2026-11-06T09:00:00-08:00 [America/Vancouver] | 2026-11-06T09:30:00-08:00 [America/Vancouver] | 2026-11-06T09:00:00-08:00 [America/Vancouver]",
        rust: "count 2\n\
               google:1/primary/vancouver | 2026-11-06T09:00:00-07:00 [America/Vancouver] | 2026-11-06T09:30:00-07:00 [America/Vancouver] | 2026-11-06T09:00:00-07:00 [America/Vancouver]\n\
               google:1/primary/warsaw | 2026-11-06T17:30:00+01:00 [Europe/Warsaw] | 2026-11-06T18:00:00+01:00 [Europe/Warsaw] | -",
    },
    // 31 December 9999 is past jiff's last moment, so Rust's 60 days ahead end before it, and 730 days ahead run past
    // the year 9999, as in C#.
    Decided {
        case: "range: every 60 days, the next occurrence on 31 December 9999",
        why: Why::PastJiff,
        csharp: "count 1\n\
                 google:1/primary/d60 | 9999-12-31T00:00:00+00:00 | 9999-12-31T01:00:00+00:00 | 9999-12-31T00:00:00+00:00",
        rust: "count 1\nfind: ArgumentOutOfRangeException",
    },
    Decided {
        case: "range: monthly on the 31st, the next occurrence on 31 December 9999",
        why: Why::PastJiff,
        csharp: "count 1\n\
                 google:1/primary/m31 | 9999-12-31T10:00:00+00:00 | 9999-12-31T11:00:00+00:00 | 9999-12-31T10:00:00+00:00",
        rust: "count 1\nfind: ArgumentOutOfRangeException",
    },
    // C# finds 31 December 9999 looking 730 days ahead; Rust's 730 days stop at jiff's last moment, so it shows the
    // last occurrence, as a past one.
    Decided {
        case: "range: every 730 days, the next occurrence on 31 December 9999, found 730 days ahead",
        why: Why::PastJiff,
        csharp: "count 1\n\
                 google:1/primary/d730 | 9999-12-31T00:00:00+00:00 | 9999-12-31T01:00:00+00:00 | 9999-12-31T00:00:00+00:00",
        rust: "count 1\n\
               google:1/primary/d730 | 9997-12-31T00:00:00+00:00 | 9997-12-31T01:00:00+00:00 | 9997-12-31T00:00:00+00:00",
    },
    // Ical.Net misses 29 June 9999 within 60 days, so C# looks 730 days ahead, past the year 9999, and throws.
    Decided {
        case: "range: a yearly series in 9999, which Ical.Net loses",
        why: Why::LostIn9999,
        csharp: "count 1\nfind: ArgumentOutOfRangeException",
        rust: "count 1\n\
               google:1/primary/yearly | 9999-06-29T15:00:00+00:00 | 9999-06-29T15:30:00+00:00 | 9999-06-29T15:00:00+00:00",
    },
    // C#'s resolver runs now's clock (-05:00) before the year 1, so it skips the series, then throws looking back.
    Decided {
        case: "range: now on New Year's Day of the year 1 at -05:00, a series that starts in the year 2",
        why: Why::BeforeYear1,
        csharp: "count 1\nfind: ArgumentOutOfRangeException",
        rust: "count 1\n\
               google:1/primary/e40 | 0002-12-27T23:30:00+00:00 | 0002-12-28T00:30:00+00:00 | 0002-12-27T23:30:00+00:00",
    },
    // C# throws sorting the past results, 14 hours before the all-day event; with limit 1 it never sorts them.
    Decided {
        case: "range: an all-day event on 1 January of the year 1",
        why: Why::BeforeYear1,
        csharp: "count 2\nfind: ArgumentOutOfRangeException",
        rust: ALL_DAY_ON_DOTNETS_FIRST_DAY,
    },
    Decided {
        case: "range: an all-day event on 1 January of the year 1, limit 2",
        why: Why::BeforeYear1,
        csharp: "count 2\nfind: ArgumentOutOfRangeException",
        rust: ALL_DAY_ON_DOTNETS_FIRST_DAY,
    },
];

/// Zones whose offsets jiff and Windows' data may give differently from 2020 on (docs/RUST-PORT.md, section 8).
const BEHIND_IN_WINDOWS: [&str; 6] = [
    "America/Vancouver",
    "America/Edmonton",
    "Africa/Casablanca",
    "Asia/Almaty",
    "America/Scoresbysund",
    "Europe/Volgograd",
];

/// Combining marks with a low and a high combining class (1 and 230), which the sweep puts next to every code point.
const LOW: char = '\u{1D167}';
const HIGH: char = '\u{1D185}';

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

fn text<'a>(value: &'a Value, field: &str) -> &'a str {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list: {value}"))
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

/// Prints the counts, then fails on any difference or on another number of decided cases than written by hand.
fn report(file: &str, compared: usize, differences: &[String], decided: usize, expected: usize) {
    eprintln!(
        "{file}: {compared} cases compared, {} different, {decided} decided",
        differences.len()
    );
    assert!(
        differences.is_empty(),
        "{} of {compared} differ, the first ones:\n{}",
        differences.len(),
        differences[..differences.len().min(40)].join("\n")
    );
    assert_eq!(
        decided, expected,
        "{file}: {decided} decided cases, not {expected}"
    );
}

// ---- Fold and Words -------------------------------------------------------------------------------------------

/// "0061 0301" as text; nothing for no code points.
fn from_hex(hex: &str) -> String {
    hex.split_whitespace()
        .map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap())
        .collect()
}

/// A sweep's rows, "XXXX: YYYY ZZZZ" or "XXXX: throws", by code point: what C# gave, or `None` where it threw.
fn sweep(cases: &[Value], name: &str) -> HashMap<u32, Option<String>> {
    let case = cases
        .iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("{name:?} is in the golden file"));
    strings(&case["rows"])
        .iter()
        .map(|row| {
            let (code_point, folded) = row.split_once(':').unwrap();
            let folded = folded.trim();
            (
                u32::from_str_radix(code_point, 16).unwrap(),
                (folded != "throws").then(|| from_hex(folded)),
            )
        })
        .collect()
}

/// "9-D 20 85" as the code points it covers.
fn runs(text: &str) -> HashSet<u32> {
    text.split_whitespace()
        .flat_map(|run| {
            let (first, last) = run.split_once('-').unwrap_or((run, run));
            u32::from_str_radix(first, 16).unwrap()..=u32::from_str_radix(last, 16).unwrap()
        })
        .collect()
}

fn hex(text: &str) -> String {
    text.chars()
        .map(|c| format!("{:04X}", u32::from(c)))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn every_code_point_folds_as_in_dotnet() {
    let cases = corpus("search-text");
    let changed = sweep(&cases, "sweep: every code point Fold changes");
    assert!(
        changed.len() >= 15_082,
        "only {} rows: was the golden file recorded in full?",
        changed.len()
    );

    let (mut compared, mut differences) = (0, Vec::new());
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        compared += 1;
        let alone = c.to_string();
        let want = changed
            .get(&u32::from(c))
            .cloned()
            .unwrap_or(Some(alone.clone()));
        let got = fold(&alone).ok();
        if got != want {
            differences.push(format!(
                "U+{:04X}: .NET {:?}, Rust {:?}",
                u32::from(c),
                want.as_deref().map(hex),
                got.as_deref().map(hex)
            ));
        }
    }
    report(
        "search-text.json, each code point folded",
        compared,
        &differences,
        0,
        0,
    );
}

#[test]
fn marks_are_ordered_and_words_split_as_in_dotnet() {
    let cases = corpus("search-text");
    let before_low = sweep(
        &cases,
        "sweep: each code point followed by U+1D167, where Fold moves them",
    );
    let after_high = sweep(
        &cases,
        "sweep: U+1D185 followed by each code point, where Fold moves them",
    );
    let splits = runs(text(
        cases
            .iter()
            .find(|c| c["name"] == "sweep: the code points Words splits at")
            .expect("the split sweep is in the golden file"),
        "code_points",
    ));
    assert!(before_low.len() >= 231 && after_high.len() >= 110 && splits.len() >= 25);

    let (mut compared, mut differences) = (0, Vec::new());
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        // U+FFFE throws on its own, which the other test checks.
        let Ok(folded) = fold(&c.to_string()) else {
            continue;
        };
        compared += 1;
        let code_point = u32::from(c);
        // Building the plain answer from Rust's own `folded` is sound: `every_code_point_folds_as_in_dotnet` pins `fold`
        // of each code point to .NET's.
        let checks = [
            (
                "followed by U+1D167",
                before_low.get(&code_point).cloned().flatten(),
                format!("{folded}{LOW}"),
                fold(&format!("{c}{LOW}")).unwrap(),
            ),
            (
                "after U+1D185",
                after_high.get(&code_point).cloned().flatten(),
                format!("{HIGH}{folded}"),
                fold(&format!("{HIGH}{c}")).unwrap(),
            ),
        ];
        for (how, recorded, plain, got) in checks {
            let want = recorded.unwrap_or(plain);
            if got != want {
                differences.push(format!(
                    "U+{code_point:04X} {how}: .NET {}, Rust {}",
                    hex(&want),
                    hex(&got)
                ));
            }
        }
        let split = words(&format!("x{c}y")).unwrap().len() == 2;
        if split != splits.contains(&code_point) {
            differences.push(format!(
                "U+{code_point:04X}: Rust splits words there: {split}"
            ));
        }
    }
    report(
        "search-text.json, marks and white space by code point",
        compared,
        &differences,
        0,
        0,
    );
}

#[test]
fn every_recorded_text_folds_and_splits_as_in_csharp() {
    let cases: Vec<Value> = corpus("search-text")
        .into_iter()
        .filter(|c| c.get("text").is_some())
        .collect();
    assert!(
        cases.len() >= 48,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in &cases {
        let input = text(case, "text");
        let want = match case["error"].as_str() {
            Some(error) => error.to_owned(),
            None => format!("{:?} {:?}", text(case, "folded"), strings(&case["words"])),
        };
        let got = match (fold(input), words(input)) {
            (Ok(folded), Ok(words)) => format!("{folded:?} {words:?}"),
            (Err(_), Err(_)) => "ArgumentException".to_owned(),
            (folded, words) => format!("fold and words disagree: {folded:?} {words:?}"),
        };
        if got != want {
            differences.push(format!(
                "{}\n  C#:   {want}\n  Rust: {got}",
                text(case, "name")
            ));
        }
    }
    report("search-text.json", cases.len(), &differences, 0, 0);
}

// ---- EventSearchIndex -----------------------------------------------------------------------------------------

/// A guest or organiser as (display name, email).
fn person(spec: &Value) -> (Option<String>, Option<String>) {
    (
        spec["name"].as_str().map(str::to_owned),
        spec["email"].as_str().map(str::to_owned),
    )
}

fn event(spec: &Value) -> CalendarEvent {
    let zone = spec["time_zone"].as_str();
    CalendarEvent {
        summary: spec["summary"].as_str().map(str::to_owned),
        location: spec["location"].as_str().map(str::to_owned),
        description: spec["description"].as_str().map(str::to_owned),
        status: match spec["status"].as_str() {
            None => EventStatus::Confirmed,
            Some("Cancelled") => EventStatus::Cancelled,
            Some(other) => panic!("status {other}"),
        },
        recurrence: spec.get("recurrence").map(strings).unwrap_or_default(),
        recurring_event_id: spec["recurring_event_id"].as_str().map(str::to_owned),
        original_start: spec["original_start"].as_str().map(|s| time(s, zone)),
        attendees: spec
            .get("guests")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|guest| {
                let (display_name, email) = person(guest);
                Attendee {
                    email,
                    display_name,
                    response: AttendeeResponse::NeedsAction,
                    is_self: false,
                    is_organizer: false,
                    is_optional: false,
                    is_resource: false,
                    comment: None,
                }
            })
            .collect(),
        organizer: spec.get("organizer").map(|o| {
            let (display_name, email) = person(o);
            EventPerson {
                email,
                display_name,
                is_self: false,
            }
        }),
        ..CalendarEvent::new(
            EventKey::new(
                spec["account"].as_str().unwrap_or("google:1"),
                spec["calendar"].as_str().unwrap_or("primary"),
                text(spec, "id"),
            ),
            time(text(spec, "start"), zone),
            time(text(spec, "end"), zone),
        )
    }
}

/// What C# gave, as `rust_find` writes Rust's answer.
fn csharp_find(case: &Value) -> String {
    match case["error"].as_str() {
        Some(error) if error.starts_with("new: ") => error.to_owned(),
        Some(error) => format!("count {}\n{error}", case["count"]),
        None => [format!("count {}", case["count"])]
            .into_iter()
            .chain(strings(&case["results"]))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// "count N" and each result as "account/calendar/id | start | end | original start", or the exception C# threw.
fn rust_find(case: &Value) -> String {
    let events: Vec<CalendarEvent> = case["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(event)
        .collect();
    let index = match EventSearchIndex::new(&events) {
        Ok(index) => index,
        Err(_) => return "new: ArgumentException".to_owned(),
    };
    let limit = case["limit"]
        .as_u64()
        .map_or(DEFAULT_LIMIT, |l| usize::try_from(l).unwrap());
    let found = match index.find(text(case, "query"), &at(text(case, "now")), limit) {
        Ok(found) => found,
        Err(FindError::InvalidUnicode) => {
            return format!("count {}\nfind: ArgumentException", index.len());
        }
        Err(FindError::OutOfRange) => {
            return format!("count {}\nfind: ArgumentOutOfRangeException", index.len());
        }
    };
    [format!("count {}", index.len())]
        .into_iter()
        .chain(found.iter().map(|o| {
            let key = &o.event.key;
            let original = o
                .original_start
                .as_ref()
                .map_or("-".to_owned(), ToString::to_string);
            format!(
                "{}/{}/{} | {} | {} | {original}",
                key.account_id, key.calendar_id, key.event_id, o.start, o.end
            )
        }))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether jiff gives any instant the case lists ("zone instant offset", the offset as "+01:00:00") another offset
/// than C# used. Panics on a difference from 2020 on outside the zones where Windows' data is known to be behind: that
/// is a finding, not a decided difference.
fn zone_data_differs(case: &Value) -> bool {
    let mut differs = false;
    for entry in case.get("offsets").map(strings).unwrap_or_default() {
        let [zone, when, offset] = entry.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{entry:?} is a zone, an instant and an offset");
        };
        let sign = if offset.starts_with('-') { -1 } else { 1 };
        let csharp = sign
            * offset[1..]
                .split(':')
                .map(|part| part.parse::<i32>().unwrap())
                .fold(0, |seconds, part| seconds * 60 + part);
        let instant: Timestamp = when.parse().unwrap();
        let jiff = TimeZone::get(zone).unwrap().to_offset(instant).seconds();
        if jiff != csharp {
            assert!(
                when < "2020" || BEHIND_IN_WINDOWS.contains(&zone),
                "{}: jiff puts {when} in {zone} at {jiff} s where C# used {offset}; a finding to report",
                text(case, "name")
            );
            differs = true;
        }
    }
    differs
}

fn throws(output: &str) -> bool {
    output.ends_with("find: ArgumentOutOfRangeException")
}

/// Whether C#'s output holds a time past jiff's last moment, late on 30 December 9999.
fn past_jiff(output: &str) -> bool {
    output
        .split([' ', '\n'])
        .filter(|t| t.starts_with("9999-12-3") && t.contains('T'))
        .any(|t| t.parse::<Timestamp>().is_err())
}

/// Whether Rust finds an occurrence in 9999 that C# doesn't list, starting within 60 days of now, where C# searched
/// first: those 60 days stay inside .NET's dates on now's clock and in UTC.
fn lost_in_9999(case: &Value, csharp: &str, rust: &str) -> bool {
    let now = at(text(case, "now"));
    let sixty_days = SignedDuration::from_hours(60 * 24);
    let searched = now.datetime().checked_add(sixty_days).is_ok()
        && TimeZone::UTC
            .to_datetime(now.timestamp())
            .checked_add(sixty_days)
            .is_ok();
    let found_within = rust.lines().skip(1).any(|line| {
        let start = line.split(" | ").nth(1).unwrap_or_default();
        start.starts_with("9999-")
            && !csharp.contains(start)
            && start.parse::<Timestamp>().is_ok_and(|start| {
                start >= now.timestamp()
                    && now
                        .timestamp()
                        .checked_add(sixty_days)
                        .is_ok_and(|end| start < end)
            })
    });
    searched && found_within
}

/// Whether a time in the case falls before .NET's first moment: 60 days back on now's clock (where C#'s look back
/// throws), or the start of an event, all-day ones 14 hours before their day.
fn before_dotnets_first_moment(case: &Value) -> bool {
    let first = jiff::civil::date(1, 1, 1).at(0, 0, 0, 0);
    let clock_back = at(text(case, "now"))
        .datetime()
        .checked_sub(SignedDuration::from_hours(60 * 24))
        .map_or(true, |t| t < first);
    let first_instant = TimeZone::UTC.to_timestamp(first).unwrap();
    clock_back
        || case["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|spec| event(spec).start.earliest_utc() < first_instant)
}

#[test]
fn every_recorded_search_finds_the_same_as_in_csharp() {
    let cases = corpus("search-find");
    assert!(
        cases.len() >= 93,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let (mut differences, mut decided) = (Vec::new(), 0);
    for case in &cases {
        let name = text(case, "name");
        let mut want = csharp_find(case);
        let zone_data = zone_data_differs(case);
        if let Some(decision) = DECIDED_FIND.iter().find(|d| d.case == name) {
            assert_eq!(
                want, decision.csharp,
                "{name}: the C# output changed, so the decision needs a fresh look"
            );
            let proven = match decision.why {
                Why::ZoneData => zone_data,
                Why::PastJiff => past_jiff(&want),
                Why::BeforeYear1 => {
                    throws(&want) && !throws(decision.rust) && before_dotnets_first_moment(case)
                }
                Why::LostIn9999 => lost_in_9999(case, &want, decision.rust),
            };
            assert!(
                proven,
                "{name}: decided as {:?}, but the case isn't that kind",
                decision.why
            );
            want = decision.rust.to_owned();
            decided += 1;
        }
        let got = rust_find(case);
        if got != want {
            differences.push(format!("{name}\n  C#:   {want}\n  Rust: {got}"));
        }
    }
    report("search-find.json", cases.len(), &differences, decided, 8);
}

// ---- Cities.Find ----------------------------------------------------------------------------------------------

/// Every culture's order of the city names, from the cases without a query, as each name's place.
fn culture_orders(cases: &[Value]) -> HashMap<&str, HashMap<String, usize>> {
    cases
        .iter()
        .filter(|c| c.get("query").is_none())
        .map(|c| {
            let order = strings(&c["names"]);
            assert_eq!(
                order.len(),
                cities::ALL.len(),
                "{} lists every city",
                text(c, "name")
            );
            (
                text(c, "culture"),
                order.into_iter().enumerate().map(|(i, n)| (n, i)).collect(),
            )
        })
        .collect()
}

/// The names `cities::find` gives for a case's query and limit, in `order`, or the exception C# threw.
fn rust_cities(case: &Value, order: impl FnMut(&str, &str) -> std::cmp::Ordering) -> String {
    let limit = case["limit"]
        .as_u64()
        .map_or(cities::DEFAULT_LIMIT, |l| usize::try_from(l).unwrap());
    match cities::find(text(case, "query"), limit, order) {
        Ok(found) => format!("{:?}", found.iter().map(|c| c.name).collect::<Vec<_>>()),
        Err(_) => "ArgumentException".to_owned(),
    }
}

fn csharp_cities(case: &Value) -> String {
    match case["error"].as_str() {
        Some(error) => error.to_owned(),
        None => format!("{:?}", strings(&case["names"])),
    }
}

#[test]
fn every_recorded_city_search_is_the_same_as_in_csharp() {
    let cases = corpus("search-cities");
    let orders = culture_orders(&cases);
    assert!(orders.len() >= 8, "only {} culture orders", orders.len());
    let searches: Vec<&Value> = cases.iter().filter(|c| c.get("query").is_some()).collect();
    assert!(
        searches.len() >= 100,
        "only {} searches: was the golden file recorded in full?",
        searches.len()
    );

    let mut differences = Vec::new();
    for case in &searches {
        let place = &orders[text(case, "culture")];
        let got = rust_cities(case, |a, b| place[a].cmp(&place[b]));
        let want = csharp_cities(case);
        if got != want {
            differences.push(format!(
                "{}\n  C#:   {want}\n  Rust: {got}",
                text(case, "name")
            ));
        }
    }
    report("search-cities.json", searches.len(), &differences, 0, 0);
}

#[test]
fn every_recorded_city_search_is_the_same_as_in_csharp_in_the_invariant_order() {
    let cases = corpus("display-city-search");
    assert!(
        cases.len() >= 37,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in &cases {
        let got = rust_cities(case, invariant_order);
        let want = csharp_cities(case);
        if got != want {
            differences.push(format!(
                "{:?}, {}\n  C#:   {want}\n  Rust: {got}",
                text(case, "query"),
                case["limit"]
            ));
        }
    }
    report("display-city-search.json", cases.len(), &differences, 0, 0);
}

#[test]
fn the_invariant_order_is_dotnets_for_every_city() {
    let cases = corpus("search-cities");
    let recorded = strings(
        &cases
            .iter()
            .find(|c| c["name"] == "order: invariant")
            .expect("the invariant order is in the golden file")["names"],
    );
    let mut names: Vec<&str> = cities::ALL.iter().map(|c| c.name).collect();
    names.sort_by(|a, b| invariant_order(a, b));

    let differences: Vec<String> = names
        .iter()
        .zip(&recorded)
        .enumerate()
        .filter(|(_, (rust, csharp))| *rust != csharp)
        .map(|(i, (rust, csharp))| format!("place {i}: C# {csharp}, Rust {rust}"))
        .collect();
    assert_eq!(names.len(), recorded.len());
    report(
        "search-cities.json, the invariant order",
        names.len(),
        &differences,
        0,
        0,
    );
}

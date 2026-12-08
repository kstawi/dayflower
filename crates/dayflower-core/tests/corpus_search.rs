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
//! another offset, and from 2020 on that may only happen in the zones where Windows' data is known to be behind.
//!
//! The other decided cases sit at the ends of .NET's dates. Each has a twin recorded from C# (`SearchTwin` in
//! tools/Dayflower.DevTool/CorpusSearch.cs) where C# isn't hit by the edge: the same moment in UTC, the case 400 years
//! later or earlier, or its series ending before jiff's last moment. The Rust answer written out for the case must be
//! C#'s answer for its twin, moved back (approved by the project owner on 2026-12-08).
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
use jiff::civil::{Date, DateTime};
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

/// Which decision lets a case differ; each but zone data is checked against a twin recorded from C#.
#[derive(Debug, Clone, Copy)]
enum Why {
    /// 2026-12-07: zone rules come from IANA's data, not Windows'.
    ZoneData,
    /// 2026-12-07 and 2026-12-08: the Rust app's dates end where jiff's do; C#'s answer depends on an occurrence past
    /// jiff's last moment, and Rust gives what C# gives with that series ending before it (the last past occurrence,
    /// or C#'s error where 730 days ahead run past 9999).
    PastJiff,
    /// 2026-12-08: C# throws, or gets a series wrong, only because a time it reads falls before .NET's first moment: on
    /// a clock behind UTC, on the series' own clock, or 14 hours before an all-day event. Rust gives the real results.
    BeforeYear1,
    /// 2026-12-08: C#'s Ical.Net loses an occurrence in the year 9999, of any repeat rule, that Rust finds.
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
    // C# finds 31 December 9999 looking 730 days ahead. When search looks ahead and its window ends at jiff's last
    // moment, Rust shows what it finds before that, so it shows the last past occurrence (section 8, 2026-12-08).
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
    // Ical.Net loses 25 December 9999 within 60 days, so C# looks 730 days ahead, past the year 9999, and throws.
    Decided {
        case: "range: a weekly series on 25 December 9999, which Ical.Net loses",
        why: Why::LostIn9999,
        csharp: "count 1\nfind: ArgumentOutOfRangeException",
        rust: "count 1\n\
               google:1/primary/e0 | 9999-12-25T07:45:00+00:00 | 9999-12-25T08:45:00+00:00 | 9999-12-25T07:45:00+00:00",
    },
    Decided {
        case: "range: a weekly series in Kolkata on 25 December 9999, which Ical.Net loses",
        why: Why::LostIn9999,
        csharp: "count 1\nfind: ArgumentOutOfRangeException",
        rust: "count 1\n\
               google:1/primary/e0 | 9999-12-25T13:15:00+05:30 [Asia/Kolkata] | 9999-12-25T14:15:00+05:30 [Asia/Kolkata] | 9999-12-25T13:15:00+05:30 [Asia/Kolkata]",
    },
    // C#'s resolver takes the series' two hours off 60 days back on now's clock, before the year 1, so it skips the
    // series; 730 days back then throws.
    Decided {
        case: "range: now in March of the year 1 at -05:00, a weekly series that ended",
        why: Why::BeforeYear1,
        csharp: "count 1\nfind: ArgumentOutOfRangeException",
        rust: "count 1\n\
               google:1/primary/e1 | 0001-01-08T10:00:00+00:00 | 0001-01-08T12:00:00+00:00 | 0001-01-08T10:00:00+00:00",
    },
    // C#'s look ahead takes the series' hour off now's clock, before the year 1, so it skips the series and shows its
    // change instead of its next occurrence.
    Decided {
        case: "range: now on New Year's Day of the year 1 at -05:00, a daily series and a change",
        why: Why::BeforeYear1,
        csharp: "count 2\n\
                 google:1/primary/e1_0 | 0001-01-03T08:00:00+00:00 | 0001-01-03T09:00:00+00:00 | 0001-01-03T06:00:00+00:00",
        rust: "count 2\n\
               google:1/primary/e1 | 0001-01-01T06:00:00+00:00 | 0001-01-01T07:00:00+00:00 | 0001-01-01T06:00:00+00:00",
    },
    // The series starts at 22:00 on 31 December of the year 0 on its own clock; C# gives it a zero-length occurrence
    // at midnight.
    Decided {
        case: "range: a daily series that starts before the year 1 on its own clock",
        why: Why::BeforeYear1,
        csharp: "count 1\n\
                 google:1/primary/s | 0001-01-05T00:00:00-05:00 [Etc/GMT+5] | 0001-01-05T00:00:00-05:00 [Etc/GMT+5] | 0001-01-05T00:00:00-05:00 [Etc/GMT+5]",
        rust: "count 1\n\
               google:1/primary/s | 0001-01-04T22:00:00-05:00 [Etc/GMT+5] | 0001-01-04T23:00:00-05:00 [Etc/GMT+5] | 0001-01-04T22:00:00-05:00 [Etc/GMT+5]",
    },
    // e0's next occurrence is 31 December 9999, past jiff's last moment, so Rust's 730 days ahead run past the year
    // 9999; C#'s limit 1 shows e1 only, and the same search without the limit shows e0's too.
    Decided {
        case: "range: monthly on the 31st past jiff's end, limit 1 shows only another series",
        why: Why::PastJiff,
        csharp: "count 3\n\
                 google:1/primary/e1 | 9999-11-12T18:00:00+00:00 | 9999-11-15T18:00:00+00:00 | 9999-11-12T18:00:00+00:00",
        rust: "count 3\nfind: ArgumentOutOfRangeException",
    },
    Decided {
        case: "range: monthly on the 31st past jiff's end, with another series",
        why: Why::PastJiff,
        csharp: "count 3\n\
                 google:1/primary/e1 | 9999-11-12T18:00:00+00:00 | 9999-11-15T18:00:00+00:00 | 9999-11-12T18:00:00+00:00\n\
                 google:1/primary/e0 | 9999-12-31T00:30:00+00:00 | 9999-12-31T01:00:00+00:00 | 9999-12-31T00:30:00+00:00",
        rust: "count 3\nfind: ArgumentOutOfRangeException",
    },
    // 60 days back from 22:00 on 1 March of the year 1 at -05:00 is before the year 1 on that clock, so C# throws; Rust
    // looks back from the moment in UTC, as for any clock behind UTC at the year 1.
    Decided {
        case: "range: now 5 hours behind UTC, 60 days back runs before the year 1 on its clock",
        why: Why::BeforeYear1,
        csharp: "count 1\nfind: ArgumentOutOfRangeException",
        rust: "count 1\n\
               google:1/primary/ended | 0001-01-12T10:00:00+00:00 | 0001-01-12T11:00:00+00:00 | 0001-01-12T10:00:00+00:00",
    },
    // Ical.Net loses the yearly occurrence under way at now, so C# looks 730 days ahead, past the year 9999, and throws.
    Decided {
        case: "range: a yearly occurrence under way on 31 October 9999, which Ical.Net loses",
        why: Why::LostIn9999,
        csharp: "count 2\nfind: ArgumentOutOfRangeException",
        rust: "count 2\n\
               google:1/primary/e1 | 9999-08-21T05:45:00+00:00 | 9999-11-29T05:45:00+00:00 | 9999-08-21T05:45:00+00:00\n\
               google:1/primary/e0 | 9999-05-08 | 9999-05-10 | -",
    },
    // The same throw, with events that don't repeat shown beside the series.
    Decided {
        case: "range: a yearly series Ical.Net loses in 9999, beside events that don't repeat",
        why: Why::LostIn9999,
        csharp: "count 6\nfind: ArgumentOutOfRangeException",
        rust: "count 6\n\
               google:1/primary/e1 | 9999-11-12T22:30:00+00:00 | 9999-11-15T22:30:00+00:00 | 9999-11-12T22:30:00+00:00\n\
               google:1/primary/e3 | 9999-10-01 | 9999-10-02 | -\n\
               google:1/primary/e2 | 9998-11-04 | 9998-11-05 | -\n\
               google:1/primary/e0 | 9997-12-20 | 9997-12-22 | -",
    },
    Decided {
        case: "range: an all-day yearly series Ical.Net loses in 9999, beside events in other zones",
        why: Why::LostIn9999,
        csharp: "count 4\nfind: ArgumentOutOfRangeException",
        rust: "count 4\n\
               google:1/primary/e1 | 9999-10-10 | 9999-11-19 | 9999-10-10\n\
               google:1/primary/e3 | 9998-12-02 | 9998-12-03 | -\n\
               google:1/primary/e2 | 9998-10-22T09:15:00-05:00 [America/New_York] | 9998-10-25T09:15:00-05:00 [America/New_York] | -",
    },
    // Ical.Net loses 28 December 9999 within 730 days ahead, which here stay inside .NET's dates, so C# doesn't throw
    // and leaves the series out.
    Decided {
        case: "range: a single weekly occurrence on 28 December 9999, found 730 days ahead",
        why: Why::LostIn9999,
        csharp: "count 6\n\
                 google:1/primary/e0 | 9998-05-17T19:30:00-05:00 [Etc/GMT+5] | 9998-05-17T20:30:00-05:00 [Etc/GMT+5] | -\n\
                 google:1/primary/e2_0 | 9999-09-15T17:00:00+05:00 [Etc/GMT-5] | 9999-09-15T18:00:00+05:00 [Etc/GMT-5] | 9999-09-15T17:00:00+05:00 [Etc/GMT-5]\n\
                 google:1/primary/e3 | 9997-08-20T18:00:00+14:00 [Etc/GMT-14] | 9997-08-20T18:00:00+14:00 [Etc/GMT-14] | -",
        rust: "count 6\n\
               google:1/primary/e0 | 9998-05-17T19:30:00-05:00 [Etc/GMT+5] | 9998-05-17T20:30:00-05:00 [Etc/GMT+5] | -\n\
               google:1/primary/e2_0 | 9999-09-15T17:00:00+05:00 [Etc/GMT-5] | 9999-09-15T18:00:00+05:00 [Etc/GMT-5] | 9999-09-15T17:00:00+05:00 [Etc/GMT-5]\n\
               google:1/primary/e1 | 9999-12-28T19:30:00+00:00 | 9999-12-28T20:30:00+00:00 | 9999-12-28T19:30:00+00:00\n\
               google:1/primary/e3 | 9997-08-20T18:00:00+14:00 [Etc/GMT-14] | 9997-08-20T18:00:00+14:00 [Etc/GMT-14] | -",
    },
    // C# throws looking for the lost occurrence before it applies the limit; Rust shows nothing, as limit 0 asks.
    Decided {
        case: "range: limit 0, with a yearly series Ical.Net loses in 9999",
        why: Why::LostIn9999,
        csharp: "count 3\nfind: ArgumentOutOfRangeException",
        rust: "count 3",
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

/// .NET's first moment, 00:00 on 1 January of the year 1.
const DOTNET_FIRST: DateTime = jiff::civil::date(1, 1, 1).at(0, 0, 0, 0);

/// The UNTIL a PastJiff twin gives its series: the last second of 30 December 9999, past jiff's last moment, so it
/// ends nothing Rust can hold.
const UNTIL_PAST_JIFF: &str = ";UNTIL=99991230T235959Z";

/// How a decided case's twin is recorded (`SearchTwin` in tools/Dayflower.DevTool/CorpusSearch.cs).
#[derive(Debug, Clone, Copy)]
enum Twin {
    /// The same case with now at the same moment in UTC, for a clock behind UTC in the year 1 or 2.
    Utc,
    /// The case moved by whole years: 400 later for a time read before the year 1, 400 earlier for an occurrence
    /// Ical.Net loses in 9999 (one Gregorian cycle, so the weekdays stay). Its answer is moved back.
    Years(i32),
    /// The series given an UNTIL past jiff's last moment, so C# shows what is left without the occurrence past it.
    Until,
}

/// The twin a decision's ruling needs for this case, or why the case isn't of the kind the ruling covers.
fn twin_kind(case: &Value, why: Why) -> Result<Twin, String> {
    let now = at(text(case, "now"));
    match why {
        Why::ZoneData => Err("a zone-data case has no twin".to_owned()),
        Why::PastJiff => Ok(Twin::Until),
        Why::LostIn9999 if now.year() >= 9997 => Ok(Twin::Years(-400)),
        Why::LostIn9999 => Err(format!(
            "now is in the year {}, not near the end of 9999",
            now.year()
        )),
        Why::BeforeYear1 if now.offset().seconds() < 0 && now.year() <= 2 => Ok(Twin::Utc),
        Why::BeforeYear1 if reads_before_dotnets_first(case) => Ok(Twin::Years(400)),
        Why::BeforeYear1 => Err(
            "now's clock isn't behind UTC in the year 1 or 2, and it reads no time before the year 1".to_owned(),
        ),
    }
}

/// The case's events that the search reads: not cancelled, with every query word in their title.
fn matched_events(case: &Value) -> Vec<CalendarEvent> {
    let words = words(text(case, "query")).unwrap();
    case["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(event)
        .filter(|e| e.status != EventStatus::Cancelled)
        .filter(|e| {
            let title = fold(e.summary.as_deref().unwrap_or_default()).unwrap();
            words.iter().all(|w| title.contains(w.as_str()))
        })
        .collect()
}

/// Whether the search reads a time before .NET's first moment: an all-day event on 1 January of the year 1 (14 hours
/// before its day), or a series that starts before the year 1 on its own clock.
fn reads_before_dotnets_first(case: &Value) -> bool {
    let first = TimeZone::UTC.to_timestamp(DOTNET_FIRST).unwrap();
    matched_events(case).iter().any(|e| {
        e.start.earliest_utc() < first
            || (e.is_series()
                && e.start.moment().is_some_and(|start| {
                    let zone = e
                        .start
                        .zone()
                        .map_or(TimeZone::UTC, |z| TimeZone::get(z).unwrap());
                    zone.to_datetime(start.timestamp()) < DOTNET_FIRST
                }))
    })
}

/// A time as the golden files write it ("0001-01-01", "0001-01-01T10:00:00+00:00", or either with " [zone]"), moved by
/// whole years.
fn shift_years(time: &str, years: i32) -> String {
    let year: i32 = time[..4].parse().unwrap();
    format!("{:04}{}", year + years, &time[4..])
}

/// The case's events with every time moved by whole years.
fn shifted_events(case: &Value, years: i32) -> Result<Value, String> {
    let mut events = case["events"].clone();
    for event in events.as_array_mut().unwrap() {
        for field in ["start", "end", "original_start"] {
            if let Some(time) = event[field].as_str() {
                event[field] = Value::from(shift_years(time, years));
            }
        }
        // Only dashed dates are moved, so a rule holding a date (UNTIL, EXDATE, RDATE) can't be twinned this way.
        let dated = event["recurrence"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|line| {
                let line = line.as_str().unwrap();
                !line.starts_with("RRULE:") || line.contains("UNTIL=")
            });
        if dated {
            return Err(
                "its events' rules hold dates (UNTIL, EXDATE or RDATE), which a twin years away can't move"
                    .to_owned(),
            );
        }
    }
    Ok(events)
}

/// `find`'s answer as `csharp_find` writes it, every time in its rows moved by whole years. Where a row's time is in a
/// zone, jiff must give the zone the same offset at both times, so the move keeps it.
fn shift_answer(answer: &str, years: i32) -> String {
    answer
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split(" | ").collect();
            if fields.len() != 4 {
                return line.to_owned();
            }
            let mut moved = vec![fields[0].to_owned()];
            for time in &fields[1..] {
                if *time == "-" {
                    moved.push("-".to_owned());
                    continue;
                }
                let shifted = shift_years(time, years);
                if let Some((at_time, zone)) = time.split_once(" [") {
                    let zone = TimeZone::get(zone.trim_end_matches(']')).unwrap();
                    let offset = |t: &str| {
                        let instant: Timestamp = t.split(" [").next().unwrap().parse().unwrap();
                        zone.to_offset(instant)
                    };
                    assert_eq!(
                        offset(at_time),
                        offset(&shifted),
                        "{time}: the zone's offset differs {years} years away"
                    );
                }
                moved.push(shifted);
            }
            moved.join(" | ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether `twin` is `case` recorded as `kind` says: the same query and limit, with now and the events moved.
fn is_twin(case: &Value, twin: &Value, kind: Twin) -> Result<(), String> {
    if case["query"] != twin["query"] || case["limit"] != twin["limit"] {
        return Err("its twin searches for something else".to_owned());
    }
    let (now, twin_now) = (at(text(case, "now")), at(text(twin, "now")));
    let same_events = |events: &Value| {
        if *events == twin["events"] {
            Ok(())
        } else {
            Err("its twin's events aren't the case's, moved".to_owned())
        }
    };
    match kind {
        Twin::Utc
            if twin_now.timestamp() == now.timestamp() && twin_now.offset().seconds() == 0 =>
        {
            same_events(&case["events"])
        }
        Twin::Utc => Err("its twin's now isn't the same moment in UTC".to_owned()),
        Twin::Years(years) if text(twin, "now") == shift_years(text(case, "now"), years) => {
            same_events(&shifted_events(case, years)?)
        }
        Twin::Years(years) => Err(format!("its twin's now isn't {years} years away")),
        Twin::Until if twin_now == now => {
            let mut events = case["events"].clone();
            let mut ended = 0;
            for (event, twin_event) in events
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .zip(twin["events"].as_array().unwrap())
            {
                if event != twin_event {
                    for line in event["recurrence"].as_array_mut().into_iter().flatten() {
                        if line.as_str().unwrap().starts_with("RRULE:") {
                            *line =
                                Value::from(format!("{}{UNTIL_PAST_JIFF}", line.as_str().unwrap()));
                        }
                    }
                    ended += 1;
                }
            }
            if ended == 0 {
                return Err("its twin ends no series".to_owned());
            }
            same_events(&events)
        }
        Twin::Until => Err("its twin's now isn't the case's".to_owned()),
    }
}

const NEAR: i64 = 60;
const FAR: i64 = 730;

/// The result rows of an answer, "account/calendar/id | start | end | original start"; none where it threw.
fn rows(answer: &str) -> Vec<&str> {
    answer
        .lines()
        .skip(1)
        .filter(|row| !row.starts_with("find: ") && !row.starts_with("new: "))
        .collect()
}

/// A row's event, "account/calendar/id", and its start or end (1 or 2) without its zone.
fn row_part(row: &str, field: usize) -> &str {
    let part = row.split(" | ").nth(field).unwrap();
    part.split(" [").next().unwrap()
}

/// The earliest moment a written start can be, as a UTC wall clock: an instant, or a day 14 hours before its midnight
/// in UTC (where its earliest zone starts it).
fn earliest(time: &str) -> DateTime {
    match time.parse::<Timestamp>() {
        Ok(instant) => TimeZone::UTC.to_datetime(instant),
        Err(_) => match time.parse::<Date>().ok().filter(|_| time.len() == 10) {
            Some(day) => day
                .to_datetime(jiff::civil::Time::midnight())
                .checked_sub(SignedDuration::from_hours(14))
                .unwrap_or(DateTime::MIN),
            None => {
                let (clock, offset) = time.split_at(19);
                let clock: DateTime = clock.parse().unwrap();
                let sign = if offset.starts_with('-') { 1 } else { -1 };
                let (hours, minutes) = offset[1..].split_once(':').unwrap();
                let shift = SignedDuration::from_mins(
                    sign * (hours.parse::<i64>().unwrap() * 60 + minutes.parse::<i64>().unwrap()),
                );
                clock.checked_add(shift).unwrap_or(DateTime::MAX)
            }
        },
    }
}

/// Whether a written start or end is past jiff's last moment: an all-day 31 December 9999, or an instant jiff can't
/// hold.
fn past_jiffs_end(time: &str) -> bool {
    if time.len() == 10 {
        time == "9999-12-31"
    } else {
        time.parse::<Timestamp>().is_err()
            && earliest(time) > TimeZone::UTC.to_datetime(Timestamp::MAX)
    }
}

/// Whether `now` moved by `days` stays within .NET's dates on now's clock and in UTC, as `DateTimeOffset` checks.
fn within_dotnet(now: &jiff::ZonedDateTime, days: i64) -> bool {
    let by = SignedDuration::from_hours(days * 24);
    let moved = |clock: DateTime| clock.checked_add(by).is_ok_and(|t| t.year() >= 1);
    moved(now.datetime()) && moved(TimeZone::UTC.to_datetime(now.timestamp()))
}

/// Checks what the twin can't see: that the edge behind the decision is the one its ruling covers, not one Rust keeps
/// as C# has it.
/// - Lost in 9999 (a twin 400 years earlier): C#'s 60 days ahead stay within .NET's dates on both clocks, so C# did
///   search them, and every row Rust adds starts before the end of the days ahead C# could search (730 where those stay
///   within .NET's dates too). C#'s throw where they run past 9999 is kept.
/// - Before the year 1 with a twin 400 years later: every past occurrence of a repeating event Rust shows comes from a
///   look back that stays from the year 1 in UTC, where Rust keeps C#'s throw.
/// - Past jiff's end (an UNTIL twin): the series the twin ends is one C# shows past jiff's end, in this answer or, for
///   a limited search, in the same search recorded without the limit.
fn cause_holds(
    case: &Value,
    cases: &[Value],
    twin: &Value,
    kind: Twin,
    rust: &str,
) -> Result<(), String> {
    let now = at(text(case, "now"));
    let csharp = csharp_find(case);
    match kind {
        Twin::Years(years) if years < 0 => {
            if !within_dotnet(&now, NEAR) {
                return Err(
                    "C#'s 60 days ahead run past 9999 on now's clock or in UTC, a throw Rust keeps"
                        .to_owned(),
                );
            }
            let reach = if within_dotnet(&now, FAR) { FAR } else { NEAR };
            let end = TimeZone::UTC
                .to_datetime(now.timestamp())
                .checked_add(SignedDuration::from_hours(reach * 24))
                .unwrap_or(DateTime::MAX);
            let ours = rows(&csharp);
            if rows(rust)
                .iter()
                .filter(|row| !ours.contains(row))
                .any(|row| earliest(row_part(row, 1)) >= end)
            {
                return Err(format!(
                    "a row Rust adds starts past the {reach} days ahead C# could search"
                ));
            }
            Ok(())
        }
        Twin::Years(_) => {
            let repeating: Vec<String> = case["events"]
                .as_array()
                .unwrap()
                .iter()
                .map(event)
                .filter(|e| e.is_series() || e.recurring_event_id.is_some())
                .map(|e| {
                    format!(
                        "{}/{}/{}",
                        e.key.account_id, e.key.calendar_id, e.key.event_id
                    )
                })
                .collect();
            let now_utc = TimeZone::UTC.to_datetime(now.timestamp());
            for row in rows(rust) {
                let event = row.split(" | ").next().unwrap();
                if !repeating.iter().any(|key| key == event) || earliest(row_part(row, 2)) > now_utc
                {
                    continue;
                }
                let near_start = now_utc
                    .checked_sub(SignedDuration::from_hours(NEAR * 24))
                    .ok();
                let back = if near_start.is_some_and(|start| earliest(row_part(row, 1)) >= start) {
                    NEAR
                } else {
                    FAR
                };
                if !within_dotnet(&now, -back) {
                    return Err(format!(
                        "{event} is shown as a past occurrence, from a look back of {back} days before the year 1 in \
                         UTC, a throw Rust keeps"
                    ));
                }
            }
            Ok(())
        }
        Twin::Until => {
            let unlimited = cases.iter().find(|other| {
                other.get("limit").is_none()
                    && !text(other, "name").starts_with("twin: ")
                    && ["now", "query", "events"]
                        .iter()
                        .all(|f| other[*f] == case[*f])
            });
            let answers = [Some(csharp.clone()), unlimited.map(csharp_find)];
            let past: Vec<&str> = answers
                .iter()
                .flatten()
                .flat_map(|answer| rows(answer))
                .filter(|row| past_jiffs_end(row_part(row, 1)) || past_jiffs_end(row_part(row, 2)))
                .map(|row| row.split(" | ").next().unwrap())
                .collect();
            for (ours, theirs) in case["events"]
                .as_array()
                .unwrap()
                .iter()
                .zip(twin["events"].as_array().unwrap())
            {
                if ours != theirs {
                    let e = event(ours);
                    let key = format!(
                        "{}/{}/{}",
                        e.key.account_id, e.key.calendar_id, e.key.event_id
                    );
                    if !past.contains(&key.as_str()) {
                        return Err(format!(
                            "its twin ends {key}, which C# doesn't show past jiff's end"
                        ));
                    }
                }
            }
            Ok(())
        }
        Twin::Utc => Ok(()),
    }
}

/// Checks a decision against its twin: the twin is the case recorded as its ruling says, and C#'s answer for the twin,
/// moved back, is the Rust answer the decision writes out. An error says what doesn't hold.
fn check_twin(case: &Value, cases: &[Value], why: Why, rust: &str) -> Result<(), String> {
    let kind = twin_kind(case, why)?;
    let name = format!("twin: {}", text(case, "name"));
    let twin = cases
        .iter()
        .find(|c| c["name"] == name)
        .ok_or("its twin isn't recorded")?;
    is_twin(case, twin, kind)?;
    cause_holds(case, cases, twin, kind, rust)?;
    let twin_answer = csharp_find(twin);
    if let Twin::Until = kind
        && twin_answer == csharp_find(case)
    {
        return Err("its twin's UNTIL changes nothing in C#'s answer".to_owned());
    }
    let expected = match kind {
        Twin::Years(years) => shift_answer(&twin_answer, -years),
        Twin::Utc | Twin::Until => twin_answer,
    };
    if expected == rust {
        Ok(())
    } else {
        Err(format!(
            "the decided Rust answer isn't its twin's C# answer ({kind:?}):\n    twin:    {}\n    decided: {}",
            expected.replace('\n', " // "),
            rust.replace('\n', " // ")
        ))
    }
}

#[test]
fn every_recorded_search_finds_the_same_as_in_csharp() {
    let cases = corpus("search-find");
    assert!(
        cases.len() >= 130,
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
            let checked = match decision.why {
                Why::ZoneData if zone_data => Ok(()),
                Why::ZoneData => {
                    Err("jiff gives every recorded instant the offset C# used".to_owned())
                }
                why => check_twin(case, &cases, why, decision.rust),
            };
            if let Err(why_not) = checked {
                differences.push(format!(
                    "{name}: decided as {:?}, but {why_not}",
                    decision.why
                ));
                continue;
            }
            want = decision.rust.to_owned();
            decided += 1;
        }
        let got = rust_find(case);
        if got != want {
            differences.push(format!("{name}\n  C#:   {want}\n  Rust: {got}"));
        }
    }
    report("search-find.json", cases.len(), &differences, decided, 21);
}

/// The cause checks read rows' times in every form the answers write them: an instant jiff holds, one past its last
/// moment, and a whole day.
#[test]
fn the_cause_checks_read_every_time() {
    let utc = |t: &str| TimeZone::UTC.to_datetime(t.parse::<Timestamp>().unwrap());
    assert_eq!(
        earliest("2026-11-06T09:00:00+01:00"),
        utc("2026-11-06T08:00:00Z")
    );
    assert_eq!(
        earliest("9999-12-31T01:45:00+14:00"),
        utc("9999-12-30T11:45:00Z")
    );
    assert_eq!(
        earliest("9999-12-31T00:30:00+00:00"),
        jiff::civil::date(9999, 12, 31).at(0, 30, 0, 0)
    );
    assert_eq!(earliest("2026-11-06"), utc("2026-11-05T10:00:00Z"));
    assert!(past_jiffs_end("9999-12-31T00:30:00+00:00"));
    assert!(past_jiffs_end("9999-12-31"));
    assert!(!past_jiffs_end("9999-12-31T01:45:00+14:00"));
    assert!(!past_jiffs_end("9999-12-30"));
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

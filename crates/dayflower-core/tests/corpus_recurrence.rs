// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/recurrence.json, recorded from the C# `RecurrenceExpander` by
//! `dayflower-dev record-corpus`: every case must expand the same in Rust, apart from the differences the project
//! owner decided in docs/RUST-PORT.md, section 8.

mod common;

use common::time;
use dayflower_core::model::{CalendarEvent, EventKey};
use dayflower_core::recurrence::expand;
use jiff::Timestamp;
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/recurrence.json"
);

/// Cases with more occurrences than this keep only their count, first and last (as `Corpus.MaxListed`).
const MAX_LISTED: usize = 60;

/// A case the project owner decided should differ from the C# output (docs/RUST-PORT.md, section 8).
struct Decided {
    case: &'static str,
    /// How many occurrences C# gave when it was decided; if that changes, the decision needs a fresh look.
    csharp_count: usize,
    /// The zone every time in the case is labelled with; empty for an all-day case.
    zone: &'static str,
    /// What Rust gives instead, written out by hand.
    rust: &'static [(&'static str, &'static str)],
}

const DECIDED: &[Decided] = &[
    // 2026-12-05: an occurrence that starts in the repeated autumn hour ends its length after its start (C# ended it
    // before its start).
    Decided {
        case: "dst: start time that happens twice on the autumn change",
        csharp_count: 5,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-10-22T02:30:00+02:00", "2026-10-22T03:00:00+02:00"),
            ("2026-10-23T02:30:00+02:00", "2026-10-23T03:00:00+02:00"),
            ("2026-10-24T02:30:00+02:00", "2026-10-24T03:00:00+02:00"),
            ("2026-10-25T02:30:00+02:00", "2026-10-25T02:00:00+01:00"),
            ("2026-10-26T02:30:00+01:00", "2026-10-26T03:00:00+01:00"),
        ],
    },
    Decided {
        case: "exdate: a UTC time on the second pass of the repeated autumn hour",
        csharp_count: 5,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-10-23T02:30:00+02:00", "2026-10-23T03:00:00+02:00"),
            ("2026-10-24T02:30:00+02:00", "2026-10-24T03:00:00+02:00"),
            ("2026-10-25T02:30:00+02:00", "2026-10-25T02:00:00+01:00"),
            ("2026-10-26T02:30:00+01:00", "2026-10-26T03:00:00+01:00"),
            ("2026-10-27T02:30:00+01:00", "2026-10-27T03:00:00+01:00"),
        ],
    },
    Decided {
        case: "until: a UTC time between the two passes of the repeated autumn hour",
        csharp_count: 3,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-10-23T02:30:00+02:00", "2026-10-23T03:00:00+02:00"),
            ("2026-10-24T02:30:00+02:00", "2026-10-24T03:00:00+02:00"),
            ("2026-10-25T02:30:00+02:00", "2026-10-25T02:00:00+01:00"),
        ],
    },
    // 2026-12-07: an occurrence that runs across the autumn change keeps its full length (C# cut it to one hour).
    Decided {
        case: "dst: occurrence that runs across the autumn change",
        csharp_count: 4,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-10-23T01:30:00+02:00", "2026-10-23T03:30:00+02:00"),
            ("2026-10-24T01:30:00+02:00", "2026-10-24T03:30:00+02:00"),
            ("2026-10-25T01:30:00+02:00", "2026-10-25T02:30:00+01:00"),
            ("2026-10-26T01:30:00+01:00", "2026-10-26T03:30:00+01:00"),
        ],
    },
    // 2026-12-07: hourly series step through every real hour, both passes of the repeated autumn hour included (C#
    // lost the occurrences after it).
    Decided {
        case: "dst: hourly in Warsaw across the autumn change",
        csharp_count: 3,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-10-25T00:00:00+02:00", "2026-10-25T00:30:00+02:00"),
            ("2026-10-25T01:00:00+02:00", "2026-10-25T01:30:00+02:00"),
            ("2026-10-25T02:00:00+02:00", "2026-10-25T02:30:00+02:00"),
            ("2026-10-25T02:00:00+01:00", "2026-10-25T02:30:00+01:00"),
            ("2026-10-25T03:00:00+01:00", "2026-10-25T03:30:00+01:00"),
        ],
    },
    Decided {
        case: "sub-daily: hourly at chosen hours in Warsaw across the autumn change",
        csharp_count: 5,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-10-24T01:00:00+02:00", "2026-10-24T01:30:00+02:00"),
            ("2026-10-24T02:00:00+02:00", "2026-10-24T02:30:00+02:00"),
            ("2026-10-24T03:00:00+02:00", "2026-10-24T03:30:00+02:00"),
            ("2026-10-25T01:00:00+02:00", "2026-10-25T01:30:00+02:00"),
            ("2026-10-25T02:00:00+02:00", "2026-10-25T02:30:00+02:00"),
            ("2026-10-25T02:00:00+01:00", "2026-10-25T02:30:00+01:00"),
            ("2026-10-25T03:00:00+01:00", "2026-10-25T03:30:00+01:00"),
            ("2026-10-26T01:00:00+01:00", "2026-10-26T01:30:00+01:00"),
            ("2026-10-26T02:00:00+01:00", "2026-10-26T02:30:00+01:00"),
        ],
    },
    // 2026-12-07: jiff's instants end at 22:00 UTC on 30 December 9999, a day before .NET's.
    Decided {
        case: "limit: a rule running past the last representable date",
        csharp_count: 7,
        zone: "UTC",
        rust: &[
            ("9999-12-25T10:00:00+00:00", "9999-12-25T11:00:00+00:00"),
            ("9999-12-26T10:00:00+00:00", "9999-12-26T11:00:00+00:00"),
            ("9999-12-27T10:00:00+00:00", "9999-12-27T11:00:00+00:00"),
            ("9999-12-28T10:00:00+00:00", "9999-12-28T11:00:00+00:00"),
            ("9999-12-29T10:00:00+00:00", "9999-12-29T11:00:00+00:00"),
            ("9999-12-30T10:00:00+00:00", "9999-12-30T11:00:00+00:00"),
        ],
    },
    // 2026-12-07: zone rules come from IANA's data, not Windows': British Columbia no longer falls back from
    // 1 November 2026 (Windows' data on the recording PC still has it).
    Decided {
        case: "zone data: daily in Vancouver across 1 November 2026",
        csharp_count: 6,
        zone: "America/Vancouver",
        rust: &[
            ("2026-10-29T09:00:00-07:00", "2026-10-29T09:30:00-07:00"),
            ("2026-10-30T09:00:00-07:00", "2026-10-30T09:30:00-07:00"),
            ("2026-10-31T09:00:00-07:00", "2026-10-31T09:30:00-07:00"),
            ("2026-11-01T09:00:00-07:00", "2026-11-01T09:30:00-07:00"),
            ("2026-11-02T09:00:00-07:00", "2026-11-02T09:30:00-07:00"),
            ("2026-11-03T09:00:00-07:00", "2026-11-03T09:30:00-07:00"),
        ],
    },
    // 2026-12-08: C# shows nothing for a series whose UNTIL is dated 31 December 9999; Rust shows it as it shows the
    // same series ending on 30 December (checked against that case in `TWINS`).
    Decided {
        case: "until: the last second of 9999 in UTC",
        csharp_count: 0,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00"),
            ("2026-11-09T15:00:00+01:00", "2026-11-09T16:00:00+01:00"),
            ("2026-11-16T15:00:00+01:00", "2026-11-16T16:00:00+01:00"),
            ("2026-11-23T15:00:00+01:00", "2026-11-23T16:00:00+01:00"),
            ("2026-11-30T15:00:00+01:00", "2026-11-30T16:00:00+01:00"),
        ],
    },
    Decided {
        case: "until: the last second of 9999 as local time",
        csharp_count: 0,
        zone: "Europe/Warsaw",
        rust: &[
            ("2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00"),
            ("2026-11-09T15:00:00+01:00", "2026-11-09T16:00:00+01:00"),
            ("2026-11-16T15:00:00+01:00", "2026-11-16T16:00:00+01:00"),
            ("2026-11-23T15:00:00+01:00", "2026-11-23T16:00:00+01:00"),
            ("2026-11-30T15:00:00+01:00", "2026-11-30T16:00:00+01:00"),
        ],
    },
    Decided {
        case: "until: the last day of 9999 on an all-day series",
        csharp_count: 0,
        zone: "",
        rust: &[
            ("2026-11-03", "2026-11-04"),
            ("2026-11-10", "2026-11-11"),
            ("2026-11-17", "2026-11-18"),
            ("2026-11-24", "2026-11-25"),
            ("2026-12-01", "2026-12-02"),
        ],
    },
    // 2026-12-08: a series that starts before the year 1 on its own clock gets its real occurrences; C# clamps its start
    // to .NET's first moment (and its look back on that clock throws only from 30 minutes later than Rust's would).
    Decided {
        case: "range: a series that starts before the year 1 on its own clock, its look back there before the year 1",
        csharp_count: 1,
        zone: "Etc/GMT+5",
        rust: &[("0001-01-31T23:30:00-05:00", "0001-02-01T01:30:00-05:00")],
    },
];

/// Decided cases whose Rust output must equal C#'s for another recorded case, its dates moved back by whole years:
/// (decided, twin, years the twin is later).
const TWINS: &[(&str, &str, i32)] = &[
    (
        "until: the last second of 9999 in UTC",
        "until: the last second of 30 December 9999 in UTC, past jiff's last moment",
        0,
    ),
    (
        "until: the last second of 9999 as local time",
        "until: local time late on 30 December 9999, past jiff's last moment",
        0,
    ),
    (
        "until: the last day of 9999 on an all-day series",
        "until: 30 December 9999 on an all-day series",
        0,
    ),
    (
        "range: a series that starts before the year 1 on its own clock, its look back there before the year 1",
        "range: a series that starts before the year 1 on its own clock, 400 years later",
        400,
    ),
];

/// A time as the golden file writes it, its year moved back by `years` (a multiple of 400 keeps every weekday).
fn earlier(time: &str, years: i32) -> String {
    let year: i32 = time[..4].parse().unwrap();
    format!("{:04}{}", year - years, &time[4..])
}

/// What a case expanded to: its occurrences as `EventTime`'s text, or `None` for a rule that can't be read. Long
/// lists keep only their count, first and last, as the golden file does.
type Outcome = Option<(usize, Vec<(String, String)>)>;

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

/// A range bound as an instant. jiff ends at 22:00 UTC on 30 December 9999, so a later bound is its last instant.
fn bound(value: &str) -> Timestamp {
    value.parse().unwrap_or_else(|e| {
        assert!(
            value.starts_with("9999-12-3"),
            "{value:?} is an instant: {e}"
        );
        Timestamp::MAX
    })
}

fn shorten(occurrences: Vec<(String, String)>) -> Outcome {
    let count = occurrences.len();
    if count <= MAX_LISTED {
        return Some((count, occurrences));
    }
    Some((
        count,
        vec![occurrences[0].clone(), occurrences[count - 1].clone()],
    ))
}

fn recorded(case: &Value) -> Outcome {
    if case.get("error").is_some() {
        return None;
    }
    let pair = |o: &Value| (text(o, "start"), text(o, "end"));
    match case.get("occurrences") {
        Some(list) => shorten(list.as_array().unwrap().iter().map(pair).collect()),
        None => Some((
            case["count"].as_u64().unwrap() as usize,
            vec![pair(&case["first"]), pair(&case["last"])],
        )),
    }
}

fn rust(case: &Value) -> Outcome {
    let zone = case["time_zone"].as_str();
    let mut series = CalendarEvent::new(
        EventKey::new("google:corpus", "primary", &text(case, "name")),
        time(&text(case, "start"), zone),
        time(&text(case, "end"), zone),
    );
    series.recurrence = case["recurrence"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap().to_owned())
        .collect();
    let (from, to) = (bound(&text(case, "from")), bound(&text(case, "to")));
    let occurrences = expand(&series, from, to).ok()?;
    shorten(
        occurrences
            .into_iter()
            .map(|o| (o.start.to_string(), o.end.to_string()))
            .collect(),
    )
}

#[test]
fn every_recorded_case_expands_as_in_csharp() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert!(
        cases.len() >= 110,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in cases {
        let name = text(case, "name");
        let mut want = recorded(case);
        if let Some(decided) = DECIDED.iter().find(|d| d.case == name) {
            let csharp = want.as_ref().expect("a decided case has occurrences");
            assert_eq!(
                csharp.0, decided.csharp_count,
                "{name}: the C# output changed, so the decision needs a fresh look"
            );
            let label = |t: &str| match decided.zone {
                "" => t.to_owned(),
                zone => format!("{t} [{zone}]"),
            };
            want = shorten(
                decided
                    .rust
                    .iter()
                    .map(|(s, e)| (label(s), label(e)))
                    .collect(),
            );
            assert_ne!(
                &want,
                &recorded(case),
                "{name}: Rust is decided to differ from C# here, but the two lists are the same"
            );
            if let Some((_, twin, years)) = TWINS.iter().find(|(case, ..)| *case == name) {
                assert_eq!(
                    years % 400,
                    0,
                    "{name}: a twin moves by whole 400-year cycles"
                );
                let twin = cases
                    .iter()
                    .find(|c| c["name"] == *twin)
                    .unwrap_or_else(|| panic!("{name}: its twin {twin:?} is recorded"));
                for field in ["start", "end", "from", "to"] {
                    assert_eq!(
                        earlier(&text(twin, field), *years),
                        text(case, field),
                        "{name}: its twin's {field} isn't its own, {years} years later"
                    );
                }
                // A twin moved by years repeats the same, with no dates in its rule that would need moving too; one in
                // the same years differs only in its UNTIL.
                let rule = |c: &Value| -> Vec<String> {
                    c["recurrence"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|line| {
                            let line = line.as_str().unwrap();
                            assert!(
                                *years == 0 || (line.starts_with("RRULE:") && !line.contains("UNTIL=")),
                                "{name}: its rule has dates a twin {years} years later would need moved"
                            );
                            line.split(';').filter(|part| !part.starts_with("UNTIL=")).collect::<Vec<_>>().join(";")
                        })
                        .collect()
                };
                assert_eq!(
                    (&case["time_zone"], rule(case)),
                    (&twin["time_zone"], rule(twin)),
                    "{name}: its twin repeats differently"
                );
                let moved_back = recorded(twin).map(|(count, list)| {
                    let back = |t: &String| earlier(t, *years);
                    (
                        count,
                        list.iter().map(|(s, e)| (back(s), back(e))).collect(),
                    )
                });
                assert_eq!(
                    want, moved_back,
                    "{name}: the decided output isn't C#'s for its twin, moved back"
                );
            }
        }
        let got = rust(case);
        if got != want {
            differences.push(format!("{name}\n  C#:   {want:?}\n  Rust: {got:?}"));
        }
    }

    eprintln!(
        "recurrence: {} cases compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(
        differences.is_empty(),
        "{} of {} cases differ:\n{}",
        differences.len(),
        cases.len(),
        differences.join("\n")
    );
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/display-time-text.json, recorded by `dayflower-dev record-corpus` from a copy of the
//! app's `TimeText` (the dev tool can't reference the app), with the names of tests/corpus/date-names.json: every time
//! and date must read the same in Rust, and a date C# couldn't write must be an error.

mod common;

use dayflower_core::display::LocalSpan;
use dayflower_core::display::time_text::TimeText;
use jiff::civil::{Date, DateTime, Time};
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/display-time-text.json"
);

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

fn day(value: &Value, field: &str) -> Date {
    text(value, field).parse().unwrap()
}

/// "13:05" as a time, or "2026-11-06T13:05" as a wall-clock time.
fn clock(value: &Value, field: &str) -> Time {
    let value = text(value, field);
    format!("{value}:00").parse().unwrap()
}

fn moment(value: &Value, field: &str) -> DateTime {
    format!("{}:00", text(value, field)).parse().unwrap()
}

#[test]
fn every_time_and_date_reads_as_in_csharp() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert!(
        cases.len() >= 1045,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );
    let names = common::date_names();

    let mut differences = Vec::new();
    for case in cases {
        let time_text = TimeText::new(
            names[&text(case, "names")].clone(),
            &text(case, "short_date_pattern"),
            &text(case, "short_time_pattern"),
        );
        let call = text(case, "call");
        let rust = match call.as_str() {
            "Time" => Ok(time_text.time(clock(case, "start"))),
            "Hour" => Ok(time_text.hour(u8::try_from(case["hour"].as_u64().unwrap()).unwrap())),
            "TimeRange" => Ok(time_text.time_range(clock(case, "start"), clock(case, "end"))),
            "DayName" => time_text.day_name(day(case, "day")),
            "LongDate" => time_text.long_date(day(case, "day"), day(case, "today")),
            "ShortDate" => time_text.short_date(day(case, "day")),
            "When" => {
                let span = LocalSpan {
                    start: moment(case, "start"),
                    end: moment(case, "end"),
                    is_all_day: case["is_all_day"].as_bool().unwrap(),
                };
                time_text.when(&span, day(case, "today"))
            }
            other => panic!("{other:?} is a TimeText call"),
        };
        // A date C# couldn't write (it threw) must be an error in Rust too.
        let csharp = case["text"].as_str().map(str::to_owned);
        if rust.as_ref().ok() != csharp.as_ref() {
            differences.push(format!(
                "{call} in {} ({} / {}) {case}\n  C#:   {csharp:?}\n  Rust: {rust:?}",
                text(case, "names"),
                text(case, "short_date_pattern"),
                text(case, "short_time_pattern"),
            ));
        }
    }

    eprintln!(
        "display-time-text: {} cases compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

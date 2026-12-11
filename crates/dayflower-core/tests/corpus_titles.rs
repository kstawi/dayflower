// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/titles.json, recorded from the C# `PeriodTitleFormatter` by `dayflower-dev
//! record-corpus`, with the names .NET gave it, from tests/corpus/date-names.json: every heading must read the same
//! in Rust.

mod common;

use common::view_kind;
use dayflower_core::calendar::{CalendarPeriod, PeriodTitleFormatter};
use jiff::civil::Weekday;
use serde_json::Value;

const TITLES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/titles.json"
);

fn read(path: &str) -> Vec<Value> {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"].as_array().expect("a list of cases").clone()
}

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

#[test]
fn every_recorded_heading_reads_as_in_csharp() {
    let names = common::date_names();
    let cases = read(TITLES);
    assert!(
        cases.len() >= 1080,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in &cases {
        let formatter = PeriodTitleFormatter::new(
            names[&text(case, "names")].clone(),
            &text(case, "short_date_pattern"),
        );
        let period = CalendarPeriod::new(
            view_kind(&text(case, "kind")),
            text(case, "anchor").parse().unwrap(),
            Weekday::Monday,
        );
        // A heading C# couldn't write (it threw) must be an error in Rust too.
        let csharp = case["title"].as_str().map(str::to_owned);
        let rust = formatter.format(&period).ok();
        if rust != csharp {
            differences.push(format!(
                "{} names, {} format, {} {}\n  C#:   {csharp:?}\n  Rust: {rust:?}",
                text(case, "names"),
                text(case, "regional"),
                text(case, "kind"),
                text(case, "anchor")
            ));
        }
    }

    eprintln!(
        "titles: {} cases compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

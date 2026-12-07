// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/periods.json, recorded from the C# `CalendarPeriod` by `dayflower-dev
//! record-corpus`: every case must cover the same dates in Rust.

mod common;

use common::{view_kind, weekday};
use dayflower_core::calendar::CalendarPeriod;
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/periods.json"
);

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

#[test]
fn every_recorded_period_covers_the_same_dates_as_in_csharp() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert!(
        cases.len() >= 84,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let fields = [
        "start",
        "end",
        "grid_start",
        "grid_end",
        "next_anchor",
        "previous_anchor",
    ];
    let mut differences = Vec::new();
    for case in cases {
        let period = CalendarPeriod::new(
            view_kind(&text(case, "kind")),
            text(case, "anchor").parse().unwrap(),
            weekday(&text(case, "first_day_of_week")),
        );
        let rust = [
            period.start(),
            period.end(),
            period.grid_start(),
            period.grid_end(),
            period.next().anchor(),
            period.previous().anchor(),
        ]
        .map(|d| d.to_string());
        let csharp = fields.map(|f| text(case, f));
        if rust != csharp {
            differences.push(format!(
                "{} {} from {}\n  C#:   {csharp:?}\n  Rust: {rust:?}",
                text(case, "kind"),
                text(case, "anchor"),
                text(case, "first_day_of_week")
            ));
        }
    }

    eprintln!(
        "periods: {} cases compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

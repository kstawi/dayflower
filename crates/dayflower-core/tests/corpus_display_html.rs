// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/display-html.json, recorded from the C# `HtmlText` by `dayflower-dev record-corpus`:
//! every description must become the same plain text.

use dayflower_core::display::html_text::to_plain_text;
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/display-html.json"
);

fn text<'a>(case: &'a Value, field: &str) -> &'a str {
    case[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {case}"))
}

#[test]
fn every_recorded_description_becomes_the_same_text_as_in_csharp() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert!(
        cases.len() >= 96,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in cases {
        let html = case["html"].as_str();
        let (want, got) = (text(case, "text"), to_plain_text(html));
        if got != want {
            differences.push(format!(
                "{}: {html:?}\n  C#:   {want:?}\n  Rust: {got:?}",
                text(case, "name")
            ));
        }
    }

    eprintln!(
        "display-html: {} cases compared, {} different",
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

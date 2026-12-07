// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/html-decode.json, recorded from .NET's `WebUtility.HtmlDecode` by
//! `dayflower-dev record-corpus`: every case must decode to the same text. It holds every named entity .NET knows, so
//! with the Rust table's length fixed at the same count, the two tables hold the same names.

use dayflower_core::text::html_decode;
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/html-decode.json"
);

fn text<'a>(case: &'a Value, field: &str) -> &'a str {
    case[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {case}"))
}

#[test]
fn every_recorded_case_decodes_as_in_dotnet() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    let entities = cases
        .iter()
        .filter(|c| text(c, "name").starts_with("entity: "))
        .count();
    assert_eq!(
        entities, 253,
        "the Rust table holds 253 names; .NET's now has {entities}"
    );
    assert!(
        cases.len() >= 405,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in cases {
        let (want, got) = (text(case, "decoded"), html_decode(text(case, "text")));
        if got != want {
            differences.push(format!(
                "{}: {:?}\n  C#:   {want:?}\n  Rust: {got:?}",
                text(case, "name"),
                text(case, "text")
            ));
        }
    }

    eprintln!(
        "html-decode: {} cases compared, {} different",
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

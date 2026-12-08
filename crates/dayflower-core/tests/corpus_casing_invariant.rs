// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/casing-invariant.json: every code point .NET's `ToUpperInvariant` or
//! `ToLowerInvariant` changes, recorded by `dayflower-dev record-corpus`. Every other code point must stay as it is.

use std::collections::HashMap;

use dayflower_core::text::{to_lower_invariant, to_upper_invariant};
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/casing-invariant.json"
);

#[test]
fn every_code_point_changes_case_as_in_dotnet() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert!(
        cases.len() >= 2877,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );
    let changed: HashMap<u32, (&str, &str)> = cases
        .iter()
        .map(|c| {
            let code_point = u32::try_from(c["code_point"].as_u64().unwrap()).unwrap();
            (
                code_point,
                (c["upper"].as_str().unwrap(), c["lower"].as_str().unwrap()),
            )
        })
        .collect();

    let mut compared = 0;
    let mut differences = Vec::new();
    for c in (0..=0x10FFFF).filter_map(char::from_u32) {
        compared += 1;
        let text = c.to_string();
        let (upper, lower) = changed
            .get(&u32::from(c))
            .copied()
            .unwrap_or((&text, &text));
        let (rust_upper, rust_lower) = (to_upper_invariant(&text), to_lower_invariant(&text));
        if rust_upper != upper || rust_lower != lower {
            differences.push(format!(
                "U+{:04X}: .NET {upper:?} {lower:?}, Rust {rust_upper:?} {rust_lower:?}",
                u32::from(c)
            ));
        }
    }

    eprintln!(
        "casing-invariant: {compared} code points compared, {} different",
        differences.len()
    );
    assert!(
        differences.is_empty(),
        "{} different, the first ones:\n{}",
        differences.len(),
        differences[..differences.len().min(40)].join("\n")
    );
}

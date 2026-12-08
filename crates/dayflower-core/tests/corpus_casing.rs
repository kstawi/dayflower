// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/casing.json: .NET's `StringComparison.OrdinalIgnoreCase` on tricky letters, recorded
//! by `dayflower-dev record-corpus`.

use dayflower_core::text::equals_ignoring_case;
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/casing.json"
);

#[test]
fn ignoring_case_matches_dotnet() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert!(
        cases.len() >= 21,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let differences: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let (a, b) = (case["a"].as_str().unwrap(), case["b"].as_str().unwrap());
            let want = case["equal_ignoring_case"].as_bool().unwrap();
            (equals_ignoring_case(a, b) != want).then(|| format!("{a:?} and {b:?}: C# says {want}"))
        })
        .collect();

    eprintln!(
        "casing: {} cases compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

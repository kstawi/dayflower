// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Which characters .NET's normaliser doesn't know, as the C# app's .NET had it when the golden files were recorded,
//! where Rust's newer Unicode data differs. Meeting-link hosts (NFC) and search (FormD) both leave these as .NET does.
//! `tests/corpus/meetings-chars.json` records .NET's answers; the test below checks the table against them.

/// Whether .NET's normaliser treats `c` as a plain character, where Rust's newer Unicode data gives it a combining
/// class, a decomposition or a part in a composition (characters added in Unicode 16 and 17). .NET leaves these as they
/// are and composes nothing across them.
pub(crate) fn unknown_to_dotnet_normaliser(c: char) -> bool {
    let code = u32::from(c);
    UNKNOWN_TO_DOTNET_NORMALISER
        .as_chunks::<2>()
        .0
        .iter()
        .any(|&[first, last]| (first..=last).contains(&code))
}

/// First and last code point of each run, tracking the Unicode data .NET's normaliser had when recording: Rust's
/// normaliser knows these and .NET's doesn't. The two Todhri, seven Tulu-Tigalari, eight Gurung Khema and three Kirat
/// Rai compositions with the letters they're made of, and combining marks added since.
const UNKNOWN_TO_DOTNET_NORMALISER: [u32; 68] = [
    0x5C8, 0x5C9, 0x897, 0x897, 0x1ACF, 0x1AF0, 0x105C9, 0x105C9, 0x105D2, 0x105D2, 0x105DA,
    0x105DA, 0x105E4, 0x105E4, 0x10D69, 0x10D6D, 0x10ECB, 0x10ECF, 0x10EF0, 0x10EFB, 0x11382,
    0x11385, 0x1138B, 0x1138B, 0x1138E, 0x1138E, 0x11390, 0x11391, 0x113B8, 0x113B8, 0x113BB,
    0x113BB, 0x113C2, 0x113C2, 0x113C5, 0x113C5, 0x113C7, 0x113C9, 0x113CE, 0x113D0, 0x1611E,
    0x16129, 0x1612F, 0x1612F, 0x16D63, 0x16D63, 0x16D67, 0x16D6A, 0x1D127, 0x1D128, 0x1D250,
    0x1D252, 0x1D25B, 0x1D25C, 0x1D25F, 0x1D25F, 0x1D280, 0x1D281, 0x1E5EE, 0x1E5EF, 0x1E6E3,
    0x1E6E3, 0x1E6E6, 0x1E6E6, 0x1E6EE, 0x1E6EF, 0x1E6F5, 0x1E6F5,
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use serde_json::Value;

    use super::unknown_to_dotnet_normaliser;

    /// The table holds exactly what `tests/corpus/meetings-chars.json` implies: every character Rust's normaliser treats
    /// otherwise than .NET's did when recording (whether NFD decomposes it, or moves it before U+0301 or after U+0316),
    /// with the letters such a character decomposes into, less any .NET's normaliser knows.
    #[test]
    fn the_normaliser_table_is_what_the_golden_file_implies() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/corpus/meetings-chars.json"
        );
        let corpus: Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("the golden file is there"))
                .expect("the golden file is JSON");
        let rows = corpus["cases"].as_array().expect("a list of cases");
        let runs = |sweep: &str| -> Vec<(u32, u32)> {
            let text = rows
                .iter()
                .find(|row| row["sweep"] == sweep && row.get("code_points").is_some())
                .and_then(|row| row["code_points"].as_str())
                .unwrap_or_else(|| panic!("{sweep:?} is in the golden file"));
            text.split(' ')
                .map(|run| {
                    let (first, last) = run.split_once('-').unwrap_or((run, run));
                    let hex = |text: &str| u32::from_str_radix(text, 16).expect("hex");
                    (hex(first), hex(last))
                })
                .collect()
        };
        let dotnet = [
            runs("dotnet nfd decomposes"),
            runs("dotnet nfd moves before U+0301"),
            runs("dotnet nfd moves after U+0316"),
        ];
        let in_runs = |runs: &[(u32, u32)], code: u32| {
            runs.iter()
                .any(|&(first, last)| (first..=last).contains(&code))
        };
        let nfd = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd();
        let changes = |text: &str| nfd.normalize(text) != text;

        let mut expected = BTreeSet::new();
        // Planes 4 to 13 have no characters, and 15 and 16 are private use.
        for code in (0x80..0x4_0000).chain(0xE_0000..0xF_0000) {
            let Some(c) = char::from_u32(code) else {
                continue;
            };
            let rust = [
                changes(&c.to_string()),
                changes(&format!("\u{301}{c}")),
                changes(&format!("{c}\u{316}")),
            ];
            if rust != dotnet.each_ref().map(|runs| in_runs(runs, code)) {
                expected.insert(code);
                expected.extend(nfd.normalize(&c.to_string()).chars().map(u32::from));
            }
        }
        expected.retain(|&code| !dotnet.iter().any(|runs| in_runs(runs, code)));

        let table: BTreeSet<u32> = (0..=0x10FFFF)
            .filter(|&code| char::from_u32(code).is_some_and(unknown_to_dotnet_normaliser))
            .collect();
        assert_eq!(table, expected);
    }
}

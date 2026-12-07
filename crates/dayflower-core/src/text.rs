// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Text rules the C# app gets from .NET, written out so the Rust port behaves the same (docs/RUST-PORT.md, risk 4).

/// .NET's `string.Equals(a, b, StringComparison.OrdinalIgnoreCase)`: equal once each character is upper-cased on its
/// own. .NET keeps a letter whose capital is longer than one character (ß, ﬀ) as it is, and never matches a non-ASCII
/// letter with an ASCII one (ı with I, ſ with S); `tests/corpus/casing.json` records its answers.
pub fn equals_ignoring_case(a: &str, b: &str) -> bool {
    a.chars()
        .map(ordinal_upper)
        .eq(b.chars().map(ordinal_upper))
}

fn ordinal_upper(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(single), None) if c.is_ascii() || !single.is_ascii() => single,
        _ => c,
    }
}

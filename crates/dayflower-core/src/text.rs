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

/// .NET's `ToUpperInvariant`: each character's simple upper-case mapping, so "ß" stays "ß" and "ᾳ" becomes "ᾼ"; "ı"
/// stays "ı", as .NET's invariant culture has it. `tests/corpus/casing-invariant.json` records .NET's answers.
pub fn to_upper_invariant(text: &str) -> String {
    text.chars().map(invariant_upper).collect()
}

/// .NET's `ToLowerInvariant`: each character's simple lower-case mapping, so "İ" stays "İ".
pub fn to_lower_invariant(text: &str) -> String {
    text.chars().map(invariant_lower).collect()
}

fn invariant_upper(c: char) -> char {
    if c == 'ı' || without_case_in_dotnet(c) {
        return c;
    }
    // Greek letters with iota subscript: one capital in the simple mapping, two letters in Rust's full one.
    match c {
        '\u{1F80}'..='\u{1F87}' | '\u{1F90}'..='\u{1F97}' | '\u{1FA0}'..='\u{1FA7}' => {
            return char::from_u32(u32::from(c) + 8).unwrap_or(c);
        }
        '\u{1FB3}' => return '\u{1FBC}',
        '\u{1FC3}' => return '\u{1FCC}',
        '\u{1FF3}' => return '\u{1FFC}',
        _ => {}
    }
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(single), None) => single,
        _ => c,
    }
}

/// Letters that Rust's Unicode tables give a case and the Unicode data .NET had when recording doesn't (letters added
/// in recent Unicode versions), so .NET leaves them as they are.
fn without_case_in_dotnet(c: char) -> bool {
    const RANGES: [(u32, u32); 21] = [
        (0x019B, 0x019B),
        (0x0264, 0x0264),
        (0x0277, 0x0277),
        (0x027C, 0x027C),
        (0x1C89, 0x1C8A),
        (0xA7CB, 0xA7CF),
        (0xA7D2, 0xA7D5),
        (0xA7DA, 0xA7DD),
        (0xA7E2, 0xA7E2),
        (0xAB4B, 0xAB4C),
        (0xAB6C, 0xAB6D),
        (0x10D50, 0x10D65),
        (0x10D70, 0x10D85),
        (0x16EA0, 0x16EB8),
        (0x16EBB, 0x16ED3),
        (0x1DF40, 0x1DF41),
        (0x1DF48, 0x1DF4B),
        (0x1DF4D, 0x1DF4E),
        (0x1DF51, 0x1DF52),
        (0x1DF68, 0x1DF6F),
        (0x1DF72, 0x1DF7F),
    ];
    let c = u32::from(c);
    RANGES
        .iter()
        .any(|&(first, last)| (first..=last).contains(&c))
}

fn invariant_lower(c: char) -> char {
    if without_case_in_dotnet(c) {
        return c;
    }
    let mut lower = c.to_lowercase();
    match (lower.next(), lower.next()) {
        (Some(single), None) => single,
        _ => c,
    }
}

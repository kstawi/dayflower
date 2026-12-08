// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Text rules the C# app gets from .NET, written out so the Rust port behaves the same (docs/RUST-PORT.md, risk 4).

mod normaliser;

pub(crate) use normaliser::unknown_to_dotnet_normaliser;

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

/// .NET's `WebUtility.HtmlDecode`: named entities from HTML 4 (and `&apos;`), case-sensitive and only with their `;`,
/// and numbers as .NET reads them (`&#65;`, `&#x41;`, also `&# +65 ;` and `&#-0;`). Anything else, a surrogate or a
/// number past U+10FFFF included, stays as written. `tests/corpus/html-decode.json` records .NET's answers.
pub fn html_decode(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        // A name runs to the next ';', unless another '&' comes first.
        if let Some(end) = rest
            .find([';', '&'])
            .filter(|&end| rest.as_bytes()[end] == b';')
        {
            let name = &rest[..end];
            let entity = match name.strip_prefix('#') {
                Some(number) if !number.is_empty() => numeric_entity(number),
                _ => named_entity(name),
            };
            if let Some(c) = entity {
                decoded.push(c);
                rest = &rest[end + 1..];
                continue;
            }
        }
        decoded.push('&');
    }
    decoded.push_str(rest);
    decoded
}

fn named_entity(name: &str) -> Option<char> {
    // .NET looks names up packed into a ulong, a byte per character: names past eight characters and characters past
    // U+00FF are never found, and NULs before a name drop out: up to 8 minus the name's length (5 before "amp").
    if name.chars().count() > 8 || name.chars().any(|c| c > '\u{ff}') {
        return None;
    }
    let name = name.trim_start_matches('\0');
    HTML_ENTITIES
        .iter()
        .find(|(known, _)| *known == name)
        .map(|&(_, c)| c)
}

/// `&#...;` without the `&#` and `;`: decimal, or hex after an `x` or `X`.
fn numeric_entity(number: &str) -> Option<char> {
    let value = match number.strip_prefix(['x', 'X']) {
        Some(hex) => parse_hex(hex)?,
        None => parse_decimal(number)?,
    };
    // Rules out surrogates and anything past U+10FFFF, as .NET does.
    char::from_u32(value)
}

/// `uint.TryParse(text, NumberStyles.Integer, CultureInfo.InvariantCulture)`: white space either side, one sign
/// (minus only with zero), ASCII digits, and NULs at the very end.
fn parse_decimal(text: &str) -> Option<u32> {
    let text = text.trim_start_matches(is_number_white);
    let (negative, text) = match text.strip_prefix('-') {
        Some(unsigned) => (true, unsigned),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let end = text
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(text.len());
    let value: u32 = text[..end].parse().ok()?;
    let after = text[end..].trim_start_matches(is_number_white);
    (after.chars().all(|c| c == '\0') && !(negative && value != 0)).then_some(value)
}

/// `uint.TryParse(text, NumberStyles.AllowHexSpecifier, ...)`: hex digits only, then NULs at the very end.
fn parse_hex(text: &str) -> Option<u32> {
    let end = text
        .find(|c: char| !c.is_ascii_hexdigit())
        .unwrap_or(text.len());
    let value = u32::from_str_radix(&text[..end], 16).ok()?;
    text[end..].chars().all(|c| c == '\0').then_some(value)
}

/// The white space .NET's number parsing skips: space, and tab to carriage return.
fn is_number_white(c: char) -> bool {
    matches!(c, ' ' | '\t'..='\r')
}

/// The names `WebUtility.HtmlDecode` knows, in its own order (HTML 4's 252 and `apos`); `tests` below checks them
/// against `tests/corpus/html-decode.json`. U+2329 and U+232A are written as escapes because normalising the file to
/// NFC would turn them into U+3008 and U+3009.
const HTML_ENTITIES: &[(&str, char)] = &[
    ("quot", '"'),
    ("amp", '&'),
    ("apos", '\''),
    ("lt", '<'),
    ("gt", '>'),
    ("nbsp", '\u{a0}'),
    ("iexcl", '¡'),
    ("cent", '¢'),
    ("pound", '£'),
    ("curren", '¤'),
    ("yen", '¥'),
    ("brvbar", '¦'),
    ("sect", '§'),
    ("uml", '¨'),
    ("copy", '©'),
    ("ordf", 'ª'),
    ("laquo", '«'),
    ("not", '¬'),
    ("shy", '\u{ad}'),
    ("reg", '®'),
    ("macr", '¯'),
    ("deg", '°'),
    ("plusmn", '±'),
    ("sup2", '²'),
    ("sup3", '³'),
    ("acute", '´'),
    ("micro", 'µ'),
    ("para", '¶'),
    ("middot", '·'),
    ("cedil", '¸'),
    ("sup1", '¹'),
    ("ordm", 'º'),
    ("raquo", '»'),
    ("frac14", '¼'),
    ("frac12", '½'),
    ("frac34", '¾'),
    ("iquest", '¿'),
    ("Agrave", 'À'),
    ("Aacute", 'Á'),
    ("Acirc", 'Â'),
    ("Atilde", 'Ã'),
    ("Auml", 'Ä'),
    ("Aring", 'Å'),
    ("AElig", 'Æ'),
    ("Ccedil", 'Ç'),
    ("Egrave", 'È'),
    ("Eacute", 'É'),
    ("Ecirc", 'Ê'),
    ("Euml", 'Ë'),
    ("Igrave", 'Ì'),
    ("Iacute", 'Í'),
    ("Icirc", 'Î'),
    ("Iuml", 'Ï'),
    ("ETH", 'Ð'),
    ("Ntilde", 'Ñ'),
    ("Ograve", 'Ò'),
    ("Oacute", 'Ó'),
    ("Ocirc", 'Ô'),
    ("Otilde", 'Õ'),
    ("Ouml", 'Ö'),
    ("times", '×'),
    ("Oslash", 'Ø'),
    ("Ugrave", 'Ù'),
    ("Uacute", 'Ú'),
    ("Ucirc", 'Û'),
    ("Uuml", 'Ü'),
    ("Yacute", 'Ý'),
    ("THORN", 'Þ'),
    ("szlig", 'ß'),
    ("agrave", 'à'),
    ("aacute", 'á'),
    ("acirc", 'â'),
    ("atilde", 'ã'),
    ("auml", 'ä'),
    ("aring", 'å'),
    ("aelig", 'æ'),
    ("ccedil", 'ç'),
    ("egrave", 'è'),
    ("eacute", 'é'),
    ("ecirc", 'ê'),
    ("euml", 'ë'),
    ("igrave", 'ì'),
    ("iacute", 'í'),
    ("icirc", 'î'),
    ("iuml", 'ï'),
    ("eth", 'ð'),
    ("ntilde", 'ñ'),
    ("ograve", 'ò'),
    ("oacute", 'ó'),
    ("ocirc", 'ô'),
    ("otilde", 'õ'),
    ("ouml", 'ö'),
    ("divide", '÷'),
    ("oslash", 'ø'),
    ("ugrave", 'ù'),
    ("uacute", 'ú'),
    ("ucirc", 'û'),
    ("uuml", 'ü'),
    ("yacute", 'ý'),
    ("thorn", 'þ'),
    ("yuml", 'ÿ'),
    ("OElig", 'Œ'),
    ("oelig", 'œ'),
    ("Scaron", 'Š'),
    ("scaron", 'š'),
    ("Yuml", 'Ÿ'),
    ("fnof", 'ƒ'),
    ("circ", 'ˆ'),
    ("tilde", '˜'),
    ("Alpha", 'Α'),
    ("Beta", 'Β'),
    ("Gamma", 'Γ'),
    ("Delta", 'Δ'),
    ("Epsilon", 'Ε'),
    ("Zeta", 'Ζ'),
    ("Eta", 'Η'),
    ("Theta", 'Θ'),
    ("Iota", 'Ι'),
    ("Kappa", 'Κ'),
    ("Lambda", 'Λ'),
    ("Mu", 'Μ'),
    ("Nu", 'Ν'),
    ("Xi", 'Ξ'),
    ("Omicron", 'Ο'),
    ("Pi", 'Π'),
    ("Rho", 'Ρ'),
    ("Sigma", 'Σ'),
    ("Tau", 'Τ'),
    ("Upsilon", 'Υ'),
    ("Phi", 'Φ'),
    ("Chi", 'Χ'),
    ("Psi", 'Ψ'),
    ("Omega", 'Ω'),
    ("alpha", 'α'),
    ("beta", 'β'),
    ("gamma", 'γ'),
    ("delta", 'δ'),
    ("epsilon", 'ε'),
    ("zeta", 'ζ'),
    ("eta", 'η'),
    ("theta", 'θ'),
    ("iota", 'ι'),
    ("kappa", 'κ'),
    ("lambda", 'λ'),
    ("mu", 'μ'),
    ("nu", 'ν'),
    ("xi", 'ξ'),
    ("omicron", 'ο'),
    ("pi", 'π'),
    ("rho", 'ρ'),
    ("sigmaf", 'ς'),
    ("sigma", 'σ'),
    ("tau", 'τ'),
    ("upsilon", 'υ'),
    ("phi", 'φ'),
    ("chi", 'χ'),
    ("psi", 'ψ'),
    ("omega", 'ω'),
    ("thetasym", 'ϑ'),
    ("upsih", 'ϒ'),
    ("piv", 'ϖ'),
    ("ensp", '\u{2002}'),
    ("emsp", '\u{2003}'),
    ("thinsp", '\u{2009}'),
    ("zwnj", '\u{200c}'),
    ("zwj", '\u{200d}'),
    ("lrm", '\u{200e}'),
    ("rlm", '\u{200f}'),
    ("ndash", '–'),
    ("mdash", '—'),
    ("lsquo", '‘'),
    ("rsquo", '’'),
    ("sbquo", '‚'),
    ("ldquo", '“'),
    ("rdquo", '”'),
    ("bdquo", '„'),
    ("dagger", '†'),
    ("Dagger", '‡'),
    ("bull", '•'),
    ("hellip", '…'),
    ("permil", '‰'),
    ("prime", '′'),
    ("Prime", '″'),
    ("lsaquo", '‹'),
    ("rsaquo", '›'),
    ("oline", '‾'),
    ("frasl", '⁄'),
    ("euro", '€'),
    ("image", 'ℑ'),
    ("weierp", '℘'),
    ("real", 'ℜ'),
    ("trade", '™'),
    ("alefsym", 'ℵ'),
    ("larr", '←'),
    ("uarr", '↑'),
    ("rarr", '→'),
    ("darr", '↓'),
    ("harr", '↔'),
    ("crarr", '↵'),
    ("lArr", '⇐'),
    ("uArr", '⇑'),
    ("rArr", '⇒'),
    ("dArr", '⇓'),
    ("hArr", '⇔'),
    ("forall", '∀'),
    ("part", '∂'),
    ("exist", '∃'),
    ("empty", '∅'),
    ("nabla", '∇'),
    ("isin", '∈'),
    ("notin", '∉'),
    ("ni", '∋'),
    ("prod", '∏'),
    ("sum", '∑'),
    ("minus", '−'),
    ("lowast", '∗'),
    ("radic", '√'),
    ("prop", '∝'),
    ("infin", '∞'),
    ("ang", '∠'),
    ("and", '∧'),
    ("or", '∨'),
    ("cap", '∩'),
    ("cup", '∪'),
    ("int", '∫'),
    ("there4", '∴'),
    ("sim", '∼'),
    ("cong", '≅'),
    ("asymp", '≈'),
    ("ne", '≠'),
    ("equiv", '≡'),
    ("le", '≤'),
    ("ge", '≥'),
    ("sub", '⊂'),
    ("sup", '⊃'),
    ("nsub", '⊄'),
    ("sube", '⊆'),
    ("supe", '⊇'),
    ("oplus", '⊕'),
    ("otimes", '⊗'),
    ("perp", '⊥'),
    ("sdot", '⋅'),
    ("lceil", '⌈'),
    ("rceil", '⌉'),
    ("lfloor", '⌊'),
    ("rfloor", '⌋'),
    ("lang", '\u{2329}'),
    ("rang", '\u{232a}'),
    ("loz", '◊'),
    ("spades", '♠'),
    ("clubs", '♣'),
    ("hearts", '♥'),
    ("diams", '♦'),
];

#[cfg(test)]
mod tests {
    use super::HTML_ENTITIES;

    /// `HTML_ENTITIES` holds exactly the names .NET knows, in its order: `tests/corpus/html-decode.json` lists them as
    /// its "entity: " cases, and `tests/corpus_html_decode.rs` checks what each decodes to.
    #[test]
    fn html_entities_are_the_names_dotnet_knows() {
        let corpus: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../tests/corpus/html-decode.json"
            ))
            .expect("the golden file is there"),
        )
        .expect("the golden file is JSON");
        let recorded: Vec<&str> = corpus["cases"]
            .as_array()
            .expect("a list of cases")
            .iter()
            .filter_map(|case| case["name"].as_str()?.strip_prefix("entity: "))
            .collect();
        let ours: Vec<&str> = HTML_ENTITIES.iter().map(|&(name, _)| name).collect();

        assert_eq!(ours, recorded);
    }
}

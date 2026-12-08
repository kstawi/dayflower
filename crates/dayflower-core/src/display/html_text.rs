// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Turns the limited HTML of event descriptions (Google uses b, i, u, a, br, p, ul, li) into plain text. Ported from
//! `HtmlText`, with .NET's patterns as they are (none needs a look-around or a back-reference).

use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::text::html_decode;

/// The description as plain text: line breaks, paragraphs and list items on their own lines, table cells joined with
/// " · ", links as "label (address)", entities decoded and blank lines kept to one.
pub fn to_plain_text(html: Option<&str>) -> String {
    let Some(html) = html.filter(|h| !h.trim().is_empty()) else {
        return String::new();
    };

    let text = html.replace("\r\n", "\n");
    let text = LINE_BREAK.replace_all(&text, "\n");
    let text = CELL_END.replace_all(&text, " \u{b7} ");
    let text = BLOCK_END.replace_all(&text, "\n");
    let text = LIST_ITEM.replace_all(&text, "\n\u{2022} ");
    let text = LINK.replace_all(&text, |link: &Captures<'_>| {
        let href = html_decode(&link["href"]);
        let label = TAG.replace_all(&link["label"], "");
        let label = label.trim();
        if label.is_empty() || html_decode(label) == href {
            href
        } else {
            format!("{label} ({href})")
        }
    });
    let text = TAG.replace_all(&text, "");
    let text = html_decode(&text).replace('\u{a0}', " ");
    let text = TRAILING_CELL_SEPARATOR.replace_all(&text, "\n");
    let text = TRAILING_SPACES.replace_all(&text, "\n");
    let text = MANY_BLANK_LINES.replace_all(&text, "\n\n");
    text.trim().to_owned()
}

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the patterns are written out here")
}

static LINE_BREAK: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)<br\s*/?>"));
static BLOCK_END: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?i)</(p|div|h[1-6]|ul|ol|tr|table)\s*>"));
static CELL_END: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)</t[dh]\s*>"));
/// .NET's `$` also matches before a final newline; `\s*` takes that newline first, so Rust's end of text matches the
/// same.
static TRAILING_CELL_SEPARATOR: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"( \x{B7} )+\s*(\n|$)"));
static LIST_ITEM: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)<li[^>]*>"));
static LINK: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?is)<a\s[^>]*href="(?<href>[^"]*)"[^>]*>(?<label>.*?)</a>"#));
static TAG: LazyLock<Regex> = LazyLock::new(|| pattern(r"<[^>]+>"));
static TRAILING_SPACES: LazyLock<Regex> = LazyLock::new(|| pattern(r"[ \t]+\n"));
static MANY_BLANK_LINES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\n{3,}"));

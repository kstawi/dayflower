// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `HtmlTextTests` from the C# tests: the `[Theory]` is one test with a table of its rows.

use dayflower_core::display::html_text::to_plain_text;

#[test]
fn descriptions_become_plain_text() {
    let rows = [
        (
            Some("Agenda:<br>1. Intro<br/>2. Demo"),
            "Agenda:\n1. Intro\n2. Demo",
        ),
        (
            Some("<b>Bold</b> &amp; <i>italic</i>&nbsp;text"),
            "Bold & italic text",
        ),
        (
            Some("<ul><li>One</li><li>Two</li></ul>"),
            "\u{2022} One\n\u{2022} Two",
        ),
        (
            Some("Join <a href=\"https://zoom.us/j/1\">here</a>"),
            "Join here (https://zoom.us/j/1)",
        ),
        (
            Some("<a href=\"https://zoom.us/j/1\">https://zoom.us/j/1</a>"),
            "https://zoom.us/j/1",
        ),
        (Some("<p>One</p><p>Two</p>"), "One\nTwo"),
        (
            Some(
                "<table><tr><td>Segue</td><td>5 min</td></tr><tr><td>Scorecard</td><td>5 min</td></tr></table>",
            ),
            "Segue \u{b7} 5 min\nScorecard \u{b7} 5 min",
        ),
        (
            Some("Plain text\n\n\n\nwith gaps"),
            "Plain text\n\nwith gaps",
        ),
        (None, ""),
    ];
    for (html, expected) in rows {
        assert_eq!(to_plain_text(html), expected, "{html:?}");
    }
}

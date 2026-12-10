// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The parts of the checks that need no cache or network, kept apart so they're tested on made-up events.

use std::cmp::Ordering;
use std::sync::LazyLock;

use dayflower_core::model::EventTime;
use dayflower_core::recurrence::EventOccurrence;
use dayflower_core::text::html_decode;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};
use regex::Regex;

/// What .NET's `AddDays` and `AddHours` throw past its dates.
pub(crate) const OUT_OF_RANGE: &str =
    "The added or subtracted value results in an un-representable DateTime. (Parameter 'value')";

/// The range a check looks at, and inside it the part whose events are compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Window {
    pub(crate) from: Timestamp,
    pub(crate) to: Timestamp,
    pub(crate) inner_from: Timestamp,
    pub(crate) inner_to: Timestamp,
}

impl Window {
    /// From `--from` (UTC midnight of that day) or a week before today in UTC, `days` long. With `inner`, as
    /// `audit` and `compare` have it, the inner part leaves a day out at each end, so edge effects (all-day events in
    /// other zones, events across the ends) can't make false differences; `meetings` has none, so its ends alone
    /// must be dates.
    ///
    /// # Errors
    ///
    /// The kind and message of the exception C# throws: `FormatException` for a day not written `yyyy-MM-dd`, and
    /// `ArgumentOutOfRangeException` for a range before the year 1 or past jiff's last moment, late on 30 December
    /// 9999 (where Rust's dates end, decided 2026-12-07; .NET's go a day further).
    pub(crate) fn new(
        from: Option<&str>,
        days: i32,
        now: Timestamp,
        inner: bool,
    ) -> Result<Self, (&'static str, String)> {
        let first = match from {
            Some(text) => parse_day(text).ok_or_else(|| {
                (
                    "FormatException",
                    format!("String '{text}' was not recognized as a valid DateTime."),
                )
            })?,
            None => now.to_zoned_datetime(TimeZone::UTC).date() - 7.days(),
        };
        let out_of_range = || ("ArgumentOutOfRangeException", OUT_OF_RANGE.to_owned());
        let from = first
            .to_zoned_datetime(TimeZone::UTC)
            .map_err(|_| out_of_range())?
            .timestamp();
        // C#'s `AddDays`, which refuses a date before the year 1 (jiff's go back further) or past 9999.
        let add = |moment: Timestamp, days: i64| {
            moment
                .checked_add(SignedDuration::from_hours(24 * days))
                .ok()
                .filter(|t| t.to_zoned_datetime(TimeZone::UTC).year() >= 1)
                .ok_or_else(out_of_range)
        };
        let to = add(from, i64::from(days))?;
        let (inner_from, inner_to) = if inner {
            (add(from, 1)?, add(to, -1)?)
        } else {
            (from, to)
        };
        Ok(Self {
            from,
            to,
            inner_from,
            inner_to,
        })
    }

    /// Whether `time` lies in the inner part: an all-day time by the moment it starts in the latest zone.
    pub(crate) fn inside(&self, time: &EventTime) -> bool {
        let earliest = time.earliest_utc();
        let shifted = if time.is_all_day() {
            earliest
                .checked_add(SignedDuration::from_hours(14))
                .unwrap_or(Timestamp::MAX)
        } else {
            earliest
        };
        shifted >= self.inner_from && earliest < self.inner_to
    }
}

/// A day written `yyyy-MM-dd`, as .NET's `DateTime.ParseExact` takes it: four, two and two ASCII digits with nothing
/// around them, from the year 1.
fn parse_day(text: &str) -> Option<Date> {
    let bytes = text.as_bytes();
    let shape = bytes.len() == 10
        && bytes.iter().enumerate().all(|(at, &b)| {
            if at == 4 || at == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        });
    let day = Date::strptime("%Y-%m-%d", text).ok().filter(|_| shape)?;
    (day.year() >= 1).then_some(day)
}

/// The day a moment falls on in UTC, as the C# tool prints its ranges.
pub(crate) fn utc_day(moment: Timestamp) -> String {
    moment.strftime("%Y-%m-%d").to_string()
}

/// Both all-day or both timed, at the same moment.
pub(crate) fn same(a: &EventTime, b: &EventTime) -> bool {
    a.is_all_day() == b.is_all_day() && a.occurrence_key() == b.occurrence_key()
}

/// The suffix of a series split off by a "this and following" change: `abc_R20261105T170000`.
static SPLIT_SUFFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"_R\d{8}(T\d{6})?$").expect("a fixed pattern"));

/// Google's name for what an occurrence is: `<series>_<original start>` (`abc_20261106T090000Z`, `abc_20261106`),
/// where a split-off series' occurrences keep the original series' name; a one-off event's own ID.
pub(crate) fn instance_id(occurrence: &EventOccurrence<'_>) -> String {
    let event = occurrence.event;
    if !event.is_series() {
        return event.key.event_id.clone();
    }
    let series = SPLIT_SUFFIX.replace(&event.key.event_id, "");
    let start = match &occurrence.original_start {
        Some(EventTime::Day(date)) => date.strftime("%Y%m%d").to_string(),
        Some(EventTime::At { moment, .. }) => {
            moment.timestamp().strftime("%Y%m%dT%H%M%SZ").to_string()
        }
        // A series' occurrences always have one.
        None => String::new(),
    };
    format!("{series}_{start}")
}

/// Words that mean an event probably is a call.
const MEETING_HINTS: [&str; 10] = [
    "zoom",
    "teams.",
    "meet.google",
    "webex",
    "whereby",
    "gotomeet",
    "goto.com",
    "jit.si",
    "chime.aws",
    "huddle",
];

/// Whether `text` mentions a meeting service, ignoring case as .NET's `OrdinalIgnoreCase` does (which never matches
/// a non-ASCII letter with an ASCII one, so comparing bytes ASCII-only is the same).
pub(crate) fn mentions_meeting(text: &str) -> bool {
    MEETING_HINTS.iter().any(|hint| {
        text.as_bytes()
            .windows(hint.len())
            .any(|bytes| bytes.eq_ignore_ascii_case(hint.as_bytes()))
    })
}

static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"https?://[^\s<>"'/]+"#).expect("a fixed pattern"));

/// The scheme and host of each link in `text` once HTML entities are decoded, each once, in the order they come.
pub(crate) fn link_hosts(text: &str) -> Vec<String> {
    let decoded = html_decode(text);
    let mut hosts: Vec<String> = Vec::new();
    for link in LINK.find_iter(&decoded) {
        if !hosts.iter().any(|host| host == link.as_str()) {
            hosts.push(link.as_str().to_owned());
        }
    }
    hosts
}

/// Punctuation and symbols, then digits, in the order .NET's culture-aware comparison puts them.
const DOTNET_ORDER: &str = " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789";

/// The order LINQ's `Order()` gives text with .NET 10's culture-aware comparison, ICU's root order for ASCII:
/// punctuation and symbols first, then digits, then letters ignoring case, with lower case first on a tie.
/// Measured for every printable ASCII character and 3,000 random ID-like strings. Other characters, which IDs and
/// keys don't have, come after, by code point.
pub(crate) fn dotnet_order(a: &str, b: &str) -> Ordering {
    let primary = |c: char| match DOTNET_ORDER.find(c) {
        Some(at) => u32::try_from(at).unwrap_or(u32::MAX),
        None if c.is_ascii_alphabetic() => 100 + u32::from(c.to_ascii_lowercase()),
        None => 1000 + u32::from(c),
    };
    a.chars()
        .map(primary)
        .cmp(b.chars().map(primary))
        .then_with(|| {
            a.chars()
                .map(|c| c.is_ascii_uppercase())
                .cmp(b.chars().map(|c| c.is_ascii_uppercase()))
        })
}

/// `text` padded with spaces to `width` UTF-16 units, as .NET's `{text,-width}` pads.
pub(crate) fn pad(text: &str, width: usize) -> String {
    let units = text.encode_utf16().count();
    format!("{text}{}", " ".repeat(width.saturating_sub(units)))
}

#[cfg(test)]
mod tests {
    use dayflower_core::model::{CalendarEvent, EventKey};
    use jiff::civil::date;

    use super::*;

    fn moment(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn at(text: &str) -> EventTime {
        EventTime::at(
            moment(text).to_zoned_datetime(TimeZone::fixed(jiff::tz::offset(1))),
            Some("Europe/Warsaw"),
        )
    }

    #[test]
    fn windows_start_a_week_back_in_utc_or_on_the_day_given() {
        let now = moment("2026-12-10T00:30:00Z");
        let w = Window::new(None, 42, now, true).unwrap();
        assert_eq!(
            (w.from, w.to, w.inner_from, w.inner_to),
            (
                moment("2026-12-03T00:00:00Z"),
                moment("2027-01-14T00:00:00Z"),
                moment("2026-12-04T00:00:00Z"),
                moment("2027-01-13T00:00:00Z"),
            )
        );
        let w = Window::new(Some("2026-03-29"), 2, now, true).unwrap();
        assert_eq!(
            (w.from, w.to),
            (
                moment("2026-03-29T00:00:00Z"),
                moment("2026-03-31T00:00:00Z")
            )
        );
        // .NET's `ParseExact("yyyy-MM-dd")` takes nothing else, and no year before 1.
        for text in [
            "29.03.2026",
            "2026-1-5",
            "2026-01-5",
            "+2026-01-05",
            " 2026-01-05",
            "2026-01-05 ",
            "-0001-01-01",
            "0000-01-01",
            "2026-02-30",
        ] {
            assert_eq!(
                Window::new(Some(text), 2, now, true).map_err(|e| e.0),
                Err("FormatException"),
                "{text}"
            );
        }
        // A range past .NET's dates, either way.
        for (text, days) in [("9999-12-01", 60), ("0001-01-05", -10), ("0001-01-01", 0)] {
            assert_eq!(
                Window::new(Some(text), days, now, true).map_err(|e| e.0),
                Err("ArgumentOutOfRangeException"),
                "{text} {days}"
            );
        }
        assert!(Window::new(Some("0001-01-01"), 2, now, true).is_ok());
        // `meetings` has no inner part, so only its ends must be dates, as in C#.
        assert!(Window::new(Some("0001-01-01"), 0, now, false).is_ok());
        assert!(Window::new(Some("0001-01-02"), -1, now, false).is_ok());
        assert!(Window::new(Some("0001-01-01"), -1, now, false).is_err());
        assert_eq!(utc_day(w.to), "2026-03-31");
    }

    #[test]
    fn only_times_well_inside_count() {
        let w = Window::new(Some("2026-11-01"), 10, Timestamp::now(), true).unwrap();
        for (time, inside) in [
            (at("2026-11-02T00:00:00Z"), true),
            (at("2026-11-01T23:59:59Z"), false),
            (at("2026-11-09T23:59:59Z"), true),
            (at("2026-11-10T00:00:00Z"), false),
            // An all-day day counts from its start in the latest zone, 14 hours ahead of UTC.
            (EventTime::all_day(date(2026, 11, 2)), true),
            (EventTime::all_day(date(2026, 11, 1)), false),
            (EventTime::all_day(date(2026, 11, 10)), true),
            (EventTime::all_day(date(2026, 11, 11)), false),
        ] {
            assert_eq!(w.inside(&time), inside, "{time}");
        }
    }

    #[test]
    fn the_same_is_the_same_moment_and_kind() {
        assert!(same(
            &at("2026-11-06T08:00:00Z"),
            &at("2026-11-06T08:00:00Z")
        ));
        assert!(!same(
            &at("2026-11-06T08:00:00Z"),
            &at("2026-11-06T08:00:01Z")
        ));
        assert!(!same(
            &EventTime::all_day(date(2026, 11, 6)),
            &at("2026-11-06T00:00:00Z")
        ));
    }

    #[test]
    fn occurrences_are_named_as_google_names_them() {
        let event = |id: &str, series: bool| {
            let mut e = CalendarEvent::new(
                EventKey::new("a", "c", id),
                at("2026-11-06T08:00:00Z"),
                at("2026-11-06T09:00:00Z"),
            );
            if series {
                e.recurrence = vec!["RRULE:FREQ=DAILY".to_owned()];
            }
            e
        };
        let name = |e: &CalendarEvent, original: Option<EventTime>| {
            instance_id(&EventOccurrence {
                event: e,
                start: e.start.clone(),
                end: e.end.clone(),
                original_start: original,
            })
        };
        let one_off = event("abc", false);
        assert_eq!(name(&one_off, None), "abc");
        let series = event("abc", true);
        assert_eq!(
            name(&series, Some(at("2026-11-06T08:00:00Z"))),
            "abc_20261106T080000Z"
        );
        assert_eq!(
            name(&series, Some(EventTime::all_day(date(2026, 11, 6)))),
            "abc_20261106"
        );
        let split = event("abc_R20261105T170000", true);
        assert_eq!(
            name(&split, Some(at("2026-11-12T16:00:00Z"))),
            "abc_20261112T160000Z"
        );
        assert_eq!(
            name(
                &event("abc_R20261105", true),
                Some(EventTime::all_day(date(2026, 11, 12)))
            ),
            "abc_20261112"
        );
        // Only a split's suffix at the end goes.
        assert_eq!(
            name(
                &event("abc_R20261105xyz", true),
                Some(EventTime::all_day(date(2026, 11, 12)))
            ),
            "abc_R20261105xyz_20261112"
        );
        assert_eq!(
            name(
                &event("abc_R2026110", true),
                Some(EventTime::all_day(date(2026, 11, 12)))
            ),
            "abc_R2026110_20261112"
        );
    }

    #[test]
    fn meeting_services_are_noticed_ignoring_case() {
        for (text, mentioned) in [
            ("Dial in on ZOOM", true),
            ("ms Teams.microsoft.com", true),
            ("Teams meeting", false),
            ("https://Meet.Google.com/abc", true),
            ("chime.aws/123", true),
            ("Huddle in room 4", true),
            ("lunch", false),
            ("z\u{f6}om", false),
        ] {
            assert_eq!(mentions_meeting(text), mentioned, "{text}");
        }
    }

    #[test]
    fn links_are_listed_once_each_by_host() {
        assert_eq!(
            link_hosts(
                "Join https://example.zoom.us/j/1 or https://example.zoom.us/j/2 &lt;http://x.test&gt; https://y.test"
            ),
            ["https://example.zoom.us", "http://x.test", "https://y.test"]
        );
        assert_eq!(
            link_hosts("<a href=\"https://a.test/x\">https://a.test</a>"),
            ["https://a.test"]
        );
        assert!(link_hosts("no links").is_empty());
    }

    #[test]
    fn text_sorts_as_dotnet_sorts_it() {
        // As .NET 10 sorted them.
        let dotnet = [
            "_probe",
            "0probe",
            "2026-11-06",
            "2026-11-06T09:00:00Z",
            "2026-11-06T10:00:00Z",
            "2026-11-07",
            "a_probe",
            "a-probe",
            "a.probe",
            "a0probe",
            "ab_c",
            "abc",
            "abc_",
            "abc_20261106T090000Z",
            "abc_R20261105T170000_20261112T170000Z",
            "abc1",
            "abcz",
            "abcZ",
            "aprobe",
            "Aprobe",
        ];
        let mut sorted = dotnet.to_vec();
        sorted.reverse();
        sorted.sort_by(|a, b| dotnet_order(a, b));
        assert_eq!(sorted, dotnet);
        let mut characters: Vec<String> = (32_u8..127)
            .map(|c| format!("a{}", char::from(c)))
            .collect();
        characters.sort_by(|a, b| dotnet_order(a, b));
        let order: String = characters.iter().filter_map(|s| s.chars().nth(1)).collect();
        assert_eq!(
            order,
            " _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$0123456789aAbBcCdDeEfFgGhHiIjJkKlLmMnNoOpPqQrRsStTuUvVwWxXyYzZ"
        );
    }

    #[test]
    fn padding_counts_utf16_units() {
        assert_eq!(pad("ab", 4), "ab  ");
        assert_eq!(pad("abcde", 4), "abcde");
        // One character outside the BMP is two UTF-16 units.
        assert_eq!(pad("\u{1f4c5}", 4), "\u{1f4c5}  ");
        assert_eq!(pad("\u{e9}", 3), "\u{e9}  ");
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Search over the cached events: every word of the query has to appear in the title, location, description, guests
//! or organiser, ignoring case and accents ("swieta" finds "Święta"). Works offline. Ported from
//! `Dayflower.Core.Search`; `EventSearchIndex.Fold` and `Words` are [`fold`] and [`words`].

mod unicode;

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fmt;

use icu_normalizer::DecomposingNormalizerBorrowed;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::display::html_text::to_plain_text;
use crate::model::{CalendarEvent, EventStatus};
use crate::recurrence::{EventOccurrence, resolve};
use crate::text::{to_lower_invariant, unknown_to_dotnet_normaliser};

/// How many results [`EventSearchIndex::find`] gives at most, as C#'s default.
pub const DEFAULT_LIMIT: usize = 200;

/// How far a repeating event's next or last occurrence is looked for first, then at most.
const NEAR_WINDOW: SignedDuration = SignedDuration::from_hours(60 * 24);
const FAR_WINDOW: SignedDuration = SignedDuration::from_hours(730 * 24);

/// Text holding U+FFFE, which .NET's normaliser refuses: C# throws `ArgumentException` ("String contains invalid
/// Unicode code points") where Rust returns this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidUnicode;

impl fmt::Display for InvalidUnicode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the text holds U+FFFE, which .NET's normaliser refuses")
    }
}

impl std::error::Error for InvalidUnicode {}

/// Why [`EventSearchIndex::find`] gives no results, where C# throws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FindError {
    /// The query holds U+FFFE (C#'s `ArgumentException`).
    InvalidUnicode,
    /// A repeating event's next or last occurrence is looked for past 9999 on `now`'s clock or in UTC, or before the
    /// year 1 in UTC, with `now` within 730 days of either end (C#'s `ArgumentOutOfRangeException`).
    OutOfRange,
}

impl fmt::Display for FindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUnicode => InvalidUnicode.fmt(f),
            Self::OutOfRange => f.write_str("the search runs past the years 1 to 9999"),
        }
    }
}

impl std::error::Error for FindError {}

impl From<InvalidUnicode> for FindError {
    fn from(_: InvalidUnicode) -> Self {
        Self::InvalidUnicode
    }
}

/// The cached events, each with its text folded for searching.
#[derive(Debug, Clone)]
pub struct EventSearchIndex {
    /// Every event that isn't cancelled, in the order given.
    entries: Vec<Entry>,
}

#[derive(Debug, Clone)]
struct Entry {
    /// The event, then for a series its changed and cancelled occurrences: what [`resolve`] needs to find its next or
    /// last occurrence. Never empty.
    group: Vec<CalendarEvent>,
    /// The event's searchable text, folded.
    text: String,
}

impl Entry {
    fn event(&self) -> &CalendarEvent {
        &self.group[0]
    }
}

type SeriesKey<'a> = (&'a str, &'a str, &'a str);

impl EventSearchIndex {
    /// An index of `events`, which it copies. An error if the text of an event that isn't cancelled holds U+FFFE, as
    /// C# throws (one such event then stops every search).
    pub fn new(events: &[CalendarEvent]) -> Result<Self, InvalidUnicode> {
        let mut changes: HashMap<SeriesKey, Vec<&CalendarEvent>> = HashMap::new();
        for event in events {
            if let Some(series) = &event.recurring_event_id {
                changes
                    .entry((&event.key.account_id, &event.key.calendar_id, series))
                    .or_default()
                    .push(event);
            }
        }

        let entries = events
            .iter()
            .filter(|e| e.status != EventStatus::Cancelled)
            .map(|event| {
                let mut group = vec![event.clone()];
                if event.is_series()
                    && let Some(changed) = changes.get(&series_key(event))
                {
                    group.extend(changed.iter().map(|&e| e.clone()));
                }
                Ok(Entry {
                    text: fold(&text(event))?,
                    group,
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { entries })
    }

    /// How many events are searched: those that aren't cancelled.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// What to show for `query`, at most `limit` of them: one-off events and changed occurrences as they are, and for
    /// a repeating event its next occurrence (or its last, once it has ended). Upcoming ones come first, soonest
    /// first, then past ones, most recent first. `now` is read as C#'s `DateTimeOffset`, in its own offset.
    pub fn find(
        &self,
        query: &str,
        now: &ZonedDateTime,
        limit: usize,
    ) -> Result<Vec<EventOccurrence<'_>>, FindError> {
        let words = words(query)?;
        if words.is_empty() {
            return Ok(Vec::new());
        }

        let matches: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|e| words.iter().all(|w| e.text.contains(w.as_str())))
            .collect();
        let matched_series: HashSet<SeriesKey> = matches
            .iter()
            .map(|e| e.event())
            .filter(|e| e.is_series())
            .map(series_key)
            .collect();

        let mut results = Vec::new();
        for entry in matches {
            let event = entry.event();
            if event.is_series() {
                results.extend(representative(&entry.group, now)?);
            } else if !event.recurring_event_id.as_deref().is_some_and(|series| {
                matched_series.contains(&(
                    event.key.account_id.as_str(),
                    event.key.calendar_id.as_str(),
                    series,
                ))
            }) {
                // A changed occurrence is shown on its own only when its series didn't match too.
                results.push(EventOccurrence {
                    event,
                    start: event.start.clone(),
                    end: event.end.clone(),
                    original_start: event.original_start.clone(),
                });
            }
        }

        let (mut upcoming, mut past): (Vec<_>, Vec<_>) = results
            .into_iter()
            .partition(|o| o.end.latest_utc() > now.timestamp());
        // Both stable, as LINQ's OrderBy and OrderByDescending are: ties keep the order above.
        upcoming.sort_by_key(|o| o.start.earliest_utc());
        past.sort_by_key(|o| Reverse(o.start.earliest_utc()));
        Ok(upcoming.into_iter().chain(past).take(limit).collect())
    }
}

/// The query's words, folded like the indexed text, each once, in the order they first appear.
pub fn words(query: &str) -> Result<Vec<String>, InvalidUnicode> {
    let folded = fold(query)?;
    // The first of each, as C#'s Distinct keeps them.
    let mut seen = HashSet::new();
    // .NET's char.IsWhiteSpace and Rust's agree on every code point (search-text.json).
    Ok(folded
        .split(char::is_whitespace)
        .filter(|w| !w.is_empty() && seen.insert(*w))
        .map(str::to_owned)
        .collect())
}

/// Lower case without accents, so "Łódź" and "lodz" compare equal: .NET's FormD, without the non-spacing marks below
/// U+FFFF, lower-cased below U+FFFF, with ł, ø, đ and ı as l, o, d and i, and ß as "ss". An error for text holding
/// U+FFFE, as C# throws.
pub fn fold(text: &str) -> Result<String, InvalidUnicode> {
    if text.contains('\u{FFFE}') {
        return Err(InvalidUnicode);
    }
    Ok(fold_valid(text))
}

/// [`fold`] for text known to hold no U+FFFE, such as the world clock's city names.
pub(crate) fn fold_valid(text: &str) -> String {
    let kept: String = decompose_as_dotnet(text)
        .chars()
        .filter(|&c| !unicode::is_nonspacing_mark(c))
        .collect();
    // ToLowerInvariant gives one character for each, so the two line up. C# lower-cases one UTF-16 unit at a time, and
    // a surrogate has no case, so a letter above U+FFFF keeps its own.
    let folded: String = kept
        .chars()
        .zip(to_lower_invariant(&kept).chars())
        .map(|(c, lower)| {
            let c = if c > '\u{FFFF}' { c } else { lower };
            // Letters with a stroke have no separate accent to drop.
            match c {
                'ł' => 'l',
                'ø' => 'o',
                'đ' => 'd',
                'ı' => 'i',
                other => other,
            }
        })
        .collect();
    folded.replace('ß', "ss")
}

/// Unicode normalisation form D as .NET's normaliser gives it: characters it doesn't know are left as they are, and
/// nothing is reordered across them.
fn decompose_as_dotnet(text: &str) -> String {
    let normaliser = DecomposingNormalizerBorrowed::new_nfd();
    let mut out = String::with_capacity(text.len());
    let mut run_start = 0;
    for (at, c) in text
        .char_indices()
        .filter(|&(_, c)| unknown_to_dotnet_normaliser(c))
    {
        out.push_str(&normaliser.normalize(&text[run_start..at]));
        out.push(c);
        run_start = at + c.len_utf8();
    }
    out.push_str(&normaliser.normalize(&text[run_start..]));
    out
}

fn series_key(event: &CalendarEvent) -> SeriesKey<'_> {
    (
        &event.key.account_id,
        &event.key.calendar_id,
        &event.key.event_id,
    )
}

/// What is searched: title, location and the description as plain text, then each guest's and the organiser's name
/// and email, each on its own line.
fn text(event: &CalendarEvent) -> String {
    let mut text = [
        event.summary.as_deref().unwrap_or_default(),
        event.location.as_deref().unwrap_or_default(),
        &to_plain_text(event.description.as_deref()),
    ]
    .join("\n");
    let people = event
        .attendees
        .iter()
        .map(|a| (&a.display_name, &a.email))
        .chain(event.organizer.iter().map(|o| (&o.display_name, &o.email)));
    for (name, email) in people {
        text.push('\n');
        text.push_str(name.as_deref().unwrap_or_default());
        text.push(' ');
        text.push_str(email.as_deref().unwrap_or_default());
    }
    text
}

/// A repeating event's next occurrence from `now` (one under way counts), or its last one if it has ended; `group` is
/// the series and its changed and cancelled occurrences. C#'s check that an occurrence belongs to the series is left
/// out: every event in the group does.
fn representative<'a>(
    group: &'a [CalendarEvent],
    now: &ZonedDateTime,
) -> Result<Option<EventOccurrence<'a>>, FindError> {
    let instant = now.timestamp();
    for window in [NEAR_WINDOW, FAR_WINDOW] {
        let next = resolve(group, instant, shifted(now, window)?, |_, _| {})
            .into_iter()
            .find(|o| o.end.latest_utc() > instant);
        if next.is_some() {
            return Ok(next);
        }
    }

    for window in [NEAR_WINDOW, FAR_WINDOW] {
        let last = resolve(group, shifted(now, -window)?, instant, |_, _| {}).pop();
        if last.is_some() {
            return Ok(last);
        }
    }

    Ok(None)
}

/// `now` moved by `by` as C#'s `DateTimeOffset` arithmetic does, but for a clock behind UTC at the year 1: an error
/// unless the moment in UTC stays within the years 1 to 9999 and the time on `now`'s own clock stays within 9999, and
/// jiff's last instant where .NET's dates go on past it, late on 30 December 9999. Where only a clock behind UTC runs
/// before the year 1, C# throws and Rust looks on (decided 2026-12-08).
fn shifted(now: &ZonedDateTime, by: SignedDuration) -> Result<Timestamp, FindError> {
    // `now`'s clock is the one a DateTimeOffset in its fixed offset has, whatever zone `now` is in.
    let clock_within_9999 = now.datetime().checked_add(by).is_ok();
    let utc = TimeZone::UTC
        .to_datetime(now.timestamp())
        .checked_add(by)
        .ok()
        .filter(|t| t.year() >= 1);
    match utc {
        Some(utc) if clock_within_9999 => {
            Ok(TimeZone::UTC.to_timestamp(utc).unwrap_or(Timestamp::MAX))
        }
        _ => Err(FindError::OutOfRange),
    }
}

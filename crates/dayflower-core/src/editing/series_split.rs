// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Splitting a repeating event for "this and following" changes, as Google Calendar does: the original series ends
//! just before the chosen occurrence, and a new series takes over from it. Ported from `SeriesSplit`.

use std::fmt;
use std::sync::LazyLock;

use jiff::{RoundMode, SignedDuration, Timestamp, TimestampRound, ToSpan, Unit};
use regex::{NoExpand, Regex};

use super::is_rule;
use crate::model::{CalendarEvent, EventTime};
use crate::recurrence::{RecurrenceError, expand};

/// A COUNT anywhere in the line, in any case, as C#'s pattern finds it (inside "X-COUNT=" too).
static COUNT_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)COUNT=(\d+)").expect("a valid pattern"));
/// A COUNT part after a semicolon, to take out.
static COUNT_AFTER_SEMICOLON: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i);COUNT=[^;]*").expect("a valid pattern"));
static UNTIL_PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)UNTIL=[^;]*").expect("a valid pattern"));

/// A COUNT that isn't an `i32` in ASCII digits, such as Arabic-Indic digits or one past 2,147,483,647 (C# throws
/// there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableCount {
    pub value: String,
}

impl fmt::Display for UnreadableCount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "The repeat rule's COUNT {:?} can't be read", self.value)
    }
}

impl std::error::Error for UnreadableCount {}

/// The series' recurrence lines, ending just before `occurrence_start`: each RRULE line loses a COUNT that follows a
/// semicolon and gets an UNTIL instead, the day before for an all-day occurrence, the second before in UTC for a
/// timed one.
pub fn end_before(recurrence: &[String], occurrence_start: &EventTime) -> Vec<String> {
    let until = match occurrence_start {
        EventTime::Day(date) => (*date - 1.day()).strftime("%Y%m%d").to_string(),
        EventTime::At { moment, .. } => (moment.timestamp() - SignedDuration::from_secs(1))
            .strftime("%Y%m%dT%H%M%SZ")
            .to_string(),
    };
    recurrence
        .iter()
        .map(|line| {
            if !is_rule(line) {
                return line.clone();
            }
            let line = COUNT_AFTER_SEMICOLON.replace_all(line, "");
            if UNTIL_PART.is_match(&line) {
                UNTIL_PART
                    .replace_all(&line, NoExpand(&format!("UNTIL={until}")))
                    .into_owned()
            } else {
                format!("{line};UNTIL={until}")
            }
        })
        .collect()
}

/// The recurrence for the new series that starts at the chosen occurrence: the same rule, with any COUNT reduced by
/// the `occurrences_before` the original series keeps (to 1 at least). Every "COUNT=" in the line gets the first one's
/// new value.
pub fn continue_after(
    recurrence: &[String],
    occurrences_before: usize,
) -> Result<Vec<String>, UnreadableCount> {
    recurrence
        .iter()
        .map(|line| {
            let Some(count) = COUNT_PART.captures(line).filter(|_| is_rule(line)) else {
                return Ok(line.clone());
            };
            let value = &count[1];
            let count: i32 = value.parse().map_err(|_| UnreadableCount {
                value: value.to_owned(),
            })?;
            let before = i64::try_from(occurrences_before).unwrap_or(i64::MAX);
            let remaining = (i64::from(count) - before).max(1);
            Ok(COUNT_PART
                .replace_all(line, NoExpand(&format!("COUNT={remaining}")))
                .into_owned())
        })
        .collect()
}

/// How many occurrences of `series` come before `occurrence_start`, as [`expand`] finds them: at most
/// [`MAX_OCCURRENCES`](crate::recurrence::MAX_OCCURRENCES), without the dates EXDATE takes out and with those RDATE
/// adds. An error is a series whose repeat rule can't be read.
pub fn occurrences_before(
    series: &CalendarEvent,
    occurrence_start: &EventTime,
) -> Result<usize, RecurrenceError> {
    let from = series
        .start
        .earliest_utc()
        .checked_sub(SignedDuration::from_hours(24))
        .unwrap_or(Timestamp::MIN);
    let to = occurrence_start.earliest_utc();
    if to <= from {
        return Ok(0);
    }
    // C# hands Ical.Net the range's end cut to whole seconds, so an occurrence in the same second as a later
    // `occurrence_start` isn't found. `expand` keeps the fraction, so it gets the cut end here.
    let search_to = to
        .round(
            TimestampRound::new()
                .smallest(Unit::Second)
                .mode(RoundMode::Floor),
        )
        .unwrap_or(to);
    Ok(expand(series, from, search_to)?
        .iter()
        .filter(|occurrence| occurrence.start.earliest_utc() < to)
        .count())
}

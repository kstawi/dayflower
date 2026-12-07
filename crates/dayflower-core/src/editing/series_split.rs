// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Splitting a repeating event for "this and following" changes, as Google Calendar does: the original series ends
//! just before the chosen occurrence, and a new series takes over from it. Ported from `SeriesSplit`.

use std::fmt;
use std::sync::LazyLock;

use jiff::SignedDuration;
use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use regex::{NoExpand, Regex};

use super::{DOTNET_MIN, OutOfRange, is_rule};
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

/// Why [`occurrences_before`] can't count, where C# throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CountError {
    /// [`expand`] can't go through the series: its repeat rule can't be read, or its search runs past the years 1 to
    /// 9999 (an all-day series that starts on .NET's third or fourth day, for one).
    Unreadable(RecurrenceError),
    /// The series starts too close to 1 January of the year 1 for C#'s search to start a day before it, or the
    /// occurrence is an all-day one on that day, whose earliest instant is before .NET's first.
    OutOfRange,
}

impl From<RecurrenceError> for CountError {
    fn from(error: RecurrenceError) -> Self {
        Self::Unreadable(error)
    }
}

impl From<OutOfRange> for CountError {
    fn from(_: OutOfRange) -> Self {
        Self::OutOfRange
    }
}

impl fmt::Display for CountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) => error.fmt(f),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl std::error::Error for CountError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Unreadable(error) => Some(error),
            Self::OutOfRange => None,
        }
    }
}

/// The series' recurrence lines, ending just before `occurrence_start`: each RRULE line loses a COUNT that follows a
/// semicolon and gets an UNTIL instead, the day before for an all-day occurrence, the second before in UTC for a
/// timed one. An error where that day or second is before 1 January of the year 1 (C# throws there).
pub fn end_before(
    recurrence: &[String],
    occurrence_start: &EventTime,
) -> Result<Vec<String>, OutOfRange> {
    let until = match occurrence_start {
        EventTime::Day(date) => {
            let day = date.yesterday().ok().filter(|day| day.year() >= 1);
            day.ok_or(OutOfRange)?.strftime("%Y%m%d").to_string()
        }
        EventTime::At { moment, .. } => {
            let utc = TimeZone::UTC.to_datetime(moment.timestamp());
            let second_before = utc.checked_sub(SignedDuration::from_secs(1)).ok();
            second_before
                .filter(|time| *time >= DOTNET_MIN)
                .ok_or(OutOfRange)?
                .strftime("%Y%m%dT%H%M%SZ")
                .to_string()
        }
    };
    Ok(recurrence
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
        .collect())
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
/// adds. An error where C# throws: a series that starts too close to 1 January of the year 1, an all-day occurrence on
/// that day, or a series `expand` can't go through (an unreadable rule, or a search past the years 1 to 9999).
pub fn occurrences_before(
    series: &CalendarEvent,
    occurrence_start: &EventTime,
) -> Result<usize, CountError> {
    // C# throws where the day before the series' earliest instant, or the occurrence's earliest instant, is before its
    // first date: checked here, since `expand` returns nothing at once for an event without recurrence lines. Nearer
    // the year 1, `expand` returns the errors C#'s expander throws.
    let earliest = dotnet_earliest_utc(&series.start)?;
    if !earliest
        .checked_sub(SignedDuration::from_hours(24))
        .is_ok_and(|from| from >= DOTNET_MIN)
    {
        return Err(CountError::OutOfRange);
    }
    dotnet_earliest_utc(occurrence_start)?;

    let from = series
        .start
        .earliest_utc()
        .checked_sub(SignedDuration::from_hours(24))
        .map_err(|_| CountError::OutOfRange)?;
    let to = occurrence_start.earliest_utc();
    if to <= from {
        return Ok(0);
    }
    Ok(expand(series, from, to)?
        .iter()
        .filter(|occurrence| occurrence.start.earliest_utc() < to)
        .count())
}

/// C#'s `EarliestUtc`, as a time in UTC: an all-day time's midnight 14 hours early, a timed one's instant. An error
/// before 1 January of the year 1, where C# throws.
fn dotnet_earliest_utc(time: &EventTime) -> Result<DateTime, OutOfRange> {
    let utc = match time {
        EventTime::Day(date) => date
            .to_datetime(Time::midnight())
            .checked_sub(SignedDuration::from_hours(14))
            .map_err(|_| OutOfRange)?,
        EventTime::At { moment, .. } => TimeZone::UTC.to_datetime(moment.timestamp()),
    };
    if utc < DOTNET_MIN {
        Err(OutOfRange)
    } else {
        Ok(utc)
    }
}

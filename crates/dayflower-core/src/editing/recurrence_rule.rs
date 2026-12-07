// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Repeat rules as the editor shows and changes them, read from and written as the RRULE lines Google uses. Ported
//! from `RecurrenceRule`.

use std::collections::HashMap;
use std::fmt::{self, Write as _};

use jiff::civil::{self, Date, DateTime, Time, Weekday};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use jiff::{SignedDuration, Timestamp};

use super::{find_zone, is_rule, local};
use crate::calendar::{CalendarDate, DateNames, DateOutsideCalendar};
use crate::model::EventTime;
use crate::text::to_upper_invariant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RepeatFrequency {
    #[default]
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

impl RepeatFrequency {
    fn code(self) -> &'static str {
        match self {
            Self::Daily => "DAILY",
            Self::Weekly => "WEEKLY",
            Self::Monthly => "MONTHLY",
            Self::Yearly => "YEARLY",
        }
    }
}

/// Which of the month's weekdays a monthly rule repeats on: the first to the fourth, or the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WeekOfMonth {
    First,
    Second,
    Third,
    Fourth,
    Last,
}

impl WeekOfMonth {
    /// The number BYDAY writes it with: 1 to 4, or -1 for the last.
    fn number(self) -> i8 {
        match self {
            Self::First => 1,
            Self::Second => 2,
            Self::Third => 3,
            Self::Fourth => 4,
            Self::Last => -1,
        }
    }

    fn from_number(number: i32) -> Option<Self> {
        Some(match number {
            1 => Self::First,
            2 => Self::Second,
            3 => Self::Third,
            4 => Self::Fourth,
            -1 => Self::Last,
            _ => return None,
        })
    }

    fn ordinal(self) -> &'static str {
        match self {
            Self::First => "first",
            Self::Second => "second",
            Self::Third => "third",
            Self::Fourth => "fourth",
            Self::Last => "last",
        }
    }
}

/// A repeat rule the editor can show and change: every N days, weeks, months or years, on chosen weekdays, on a day
/// of the month or a weekday of the month (such as the last Friday), ending never, on a date or after a number of
/// times. Rules Google can make but this can't describe are kept as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceRule {
    pub frequency: RepeatFrequency,
    /// Every this many days, weeks, months or years; 1 by default.
    pub interval: u32,
    /// For weekly rules: the days; empty means the start's weekday.
    pub days: Vec<Weekday>,
    /// For monthly rules: repeat on that weekday of the month (the start's weekday) instead of the day of the month.
    pub week_of_month: Option<WeekOfMonth>,
    pub count: Option<u32>,
    /// The last day it can occur on.
    pub until: Option<Date>,
}

impl Default for RecurrenceRule {
    fn default() -> Self {
        Self {
            frequency: RepeatFrequency::default(),
            interval: 1,
            days: Vec::new(),
            week_of_month: None,
            count: None,
            until: None,
        }
    }
}

/// An RRULE line that gives one part twice, once upper-cased, such as "FREQ=DAILY;freq=daily" (C# throws there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicatePart {
    /// The part's name, upper-cased.
    pub name: String,
}

impl fmt::Display for DuplicatePart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "The repeat rule gives {} more than once", self.name)
    }
}

impl std::error::Error for DuplicatePart {}

/// An UNTIL day whose end can't be written as a time in UTC (C# throws there).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnwritableUntil {
    /// A clock change skips 23:59:59 that day in the series' zone.
    Skipped { until: Date },
    /// The series has no zone jiff knows, and 23:59:59 that day in its offset is after 31 December 9999 in UTC.
    OutOfRange { until: Date },
}

impl fmt::Display for UnwritableUntil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Skipped { until } => write!(
                f,
                "The repeat rule can't end on {until}: a clock change skips the end of that day"
            ),
            Self::OutOfRange { until } => write!(
                f,
                "The repeat rule can't end on {until}: the end of that day is after 31 December 9999 in UTC"
            ),
        }
    }
}

impl std::error::Error for UnwritableUntil {}

/// iCalendar's weekday codes, Sunday first, as .NET numbers `DayOfWeek`.
const DAY_CODES: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];

/// The parts a rule may have and still be shown.
const KNOWN_PARTS: [&str; 8] = [
    "FREQ",
    "INTERVAL",
    "BYDAY",
    "COUNT",
    "UNTIL",
    "WKST",
    "BYMONTHDAY",
    "BYMONTH",
];

impl RecurrenceRule {
    /// Reads an RRULE line for a series starting at `start`. `Ok(None)` is a rule this model can't represent; an
    /// error is a line that gives a part twice.
    pub fn parse(line: &str, start: &EventTime) -> Result<Option<Self>, DuplicatePart> {
        let body = if is_rule(line) { &line[6..] } else { line };
        let mut parts = HashMap::new();
        for (name, value) in body
            .split(';')
            .filter(|part| !part.is_empty())
            .filter_map(|part| part.split_once('='))
        {
            let name = to_upper_invariant(name);
            if parts.contains_key(&name) {
                return Err(DuplicatePart { name });
            }
            parts.insert(name, to_upper_invariant(value));
        }
        Ok(Self::from_parts(&parts, start))
    }

    fn from_parts(parts: &HashMap<String, String>, start: &EventTime) -> Option<Self> {
        let frequency = match parts.get("FREQ")?.as_str() {
            "DAILY" => RepeatFrequency::Daily,
            "WEEKLY" => RepeatFrequency::Weekly,
            "MONTHLY" => RepeatFrequency::Monthly,
            "YEARLY" => RepeatFrequency::Yearly,
            _ => return None,
        };
        if parts
            .keys()
            .any(|name| !KNOWN_PARTS.contains(&name.as_str()))
        {
            return None;
        }

        let mut rule = Self {
            frequency,
            ..Self::default()
        };
        if let Some(interval) = parts.get("INTERVAL") {
            rule.interval = positive(interval)?;
        }

        let start_date = start_date(start);
        if let Some(by_day) = parts.get("BYDAY") {
            match frequency {
                RepeatFrequency::Weekly => {
                    let mut days = by_day
                        .split(',')
                        .map(weekday_of)
                        .collect::<Option<Vec<_>>>()?;
                    days.sort_by_key(|day| day.to_monday_zero_offset());
                    rule.days = days;
                }
                RepeatFrequency::Monthly => {
                    rule.week_of_month = Some(week_of_month(by_day, start_date.weekday())?);
                }
                _ => return None,
            }
        }

        // BYMONTHDAY and BYMONTH that only repeat the start's own day or month carry no extra meaning.
        if parts
            .get("BYMONTHDAY")
            .is_some_and(|day| *day != start_date.day().to_string())
            || parts
                .get("BYMONTH")
                .is_some_and(|month| *month != start_date.month().to_string())
        {
            return None;
        }

        if let Some(count) = parts.get("COUNT") {
            rule.count = Some(positive(count)?);
        }
        if let Some(until) = parts.get("UNTIL") {
            rule.until = Some(parse_until(until, start)?);
        }
        Some(rule)
    }

    /// The RRULE line for an event starting at `start`, or an error for an UNTIL day whose end can't be written in
    /// UTC, where C# throws.
    pub fn to_rrule(&self, start: &EventTime) -> Result<String, UnwritableUntil> {
        let start_date = start_date(start);
        let mut text = format!("RRULE:FREQ={}", self.frequency.code());
        if self.interval > 1 {
            write!(text, ";INTERVAL={}", self.interval).unwrap();
        }

        match (self.frequency, self.week_of_month) {
            (RepeatFrequency::Weekly, _) => {
                let codes: Vec<_> = self.weekly_days(start_date).into_iter().map(code).collect();
                write!(text, ";BYDAY={}", codes.join(",")).unwrap();
            }
            (RepeatFrequency::Monthly, Some(week)) => {
                write!(
                    text,
                    ";BYDAY={}{}",
                    week.number(),
                    code(start_date.weekday())
                )
                .unwrap();
            }
            _ => {}
        }

        if let Some(count) = self.count {
            write!(text, ";COUNT={count}").unwrap();
        } else if let Some(until) = self.until {
            write!(text, ";UNTIL={}", format_until(until, start)?).unwrap();
        }
        Ok(text)
    }

    /// "Weekly on Monday and Wednesday", "Every 2 months on the last Friday, 10 times": English words with the day
    /// and month names of `names`, and dates in their calendar. An error is a date that calendar can't write, where
    /// C# throws (Saudi Arabic after 16 November 2077, for one).
    pub fn describe(
        &self,
        start: &EventTime,
        names: &DateNames,
    ) -> Result<String, DateOutsideCalendar> {
        let start_date = start_date(start);
        let mut text = if self.interval == 1 {
            match self.frequency {
                RepeatFrequency::Daily => "Daily",
                RepeatFrequency::Weekly => "Weekly",
                RepeatFrequency::Monthly => "Monthly",
                RepeatFrequency::Yearly => "Annually",
            }
            .to_owned()
        } else {
            let unit = match self.frequency {
                RepeatFrequency::Daily => "day",
                RepeatFrequency::Weekly => "week",
                RepeatFrequency::Monthly => "month",
                RepeatFrequency::Yearly => "year",
            };
            format!("Every {} {unit}s", self.interval)
        };

        let day_name = |day: Weekday| names.day_names[sunday_first(day)].as_str();
        match self.frequency {
            RepeatFrequency::Weekly => {
                let days = self.weekly_days(start_date);
                if days.len() == 5
                    && !days.contains(&Weekday::Saturday)
                    && !days.contains(&Weekday::Sunday)
                {
                    text.push_str(" on weekdays");
                } else {
                    let days: Vec<_> = days.into_iter().map(day_name).collect();
                    write!(text, " on {}", join_with_and(&days)).unwrap();
                }
            }
            RepeatFrequency::Monthly => match self.week_of_month {
                Some(week) => {
                    let day = day_name(start_date.weekday());
                    write!(text, " on the {} {day}", week.ordinal()).unwrap();
                }
                // The Gregorian day, whatever calendar the names belong to.
                None => write!(text, " on day {}", start_date.day()).unwrap(),
            },
            RepeatFrequency::Yearly => {
                let date = names.calendar.date(start_date)?;
                let month = &names.month_genitive_names[month_index(date)];
                write!(text, " on {} {month}", date.day).unwrap();
            }
            RepeatFrequency::Daily => {}
        }

        match (self.count, self.until) {
            (Some(1), _) => text.push_str(", once"),
            (Some(count), _) => write!(text, ", {count} times").unwrap(),
            (None, Some(until)) => {
                let date = names.calendar.date(until)?;
                let month = &names.abbreviated_month_genitive_names[month_index(date)];
                write!(text, ", until {} {month}", date.day).unwrap();
                // Whether the year shows is judged on the Gregorian years, as C# does.
                if until.year() != start_date.year() {
                    write!(text, " {:04}", date.year).unwrap();
                }
            }
            (None, None) => {}
        }
        Ok(text)
    }

    /// The weekly rule's days, once each, Monday first; the start's weekday when none are chosen.
    fn weekly_days(&self, start: Date) -> Vec<Weekday> {
        let mut days = if self.days.is_empty() {
            vec![start.weekday()]
        } else {
            self.days.clone()
        };
        days.sort_by_key(|day| day.to_monday_zero_offset());
        days.dedup();
        days
    }
}

/// The day a rule starts on: an all-day start's date, or a timed start's date in its own zone.
fn start_date(start: &EventTime) -> Date {
    match start {
        EventTime::Day(date) => *date,
        EventTime::At { moment, zone } => local(moment, find_zone(zone.as_deref()).as_ref()).date(),
    }
}

fn sunday_first(day: Weekday) -> usize {
    usize::from(day.to_sunday_zero_offset().unsigned_abs())
}

fn code(day: Weekday) -> &'static str {
    DAY_CODES[sunday_first(day)]
}

fn weekday_of(code: &str) -> Option<Weekday> {
    let index = DAY_CODES.iter().position(|c| *c == code)?;
    Weekday::from_sunday_zero_offset(i8::try_from(index).ok()?).ok()
}

/// A monthly BYDAY such as "-1FR": a week number, then the start's own weekday.
fn week_of_month(by_day: &str, start_day: Weekday) -> Option<WeekOfMonth> {
    // C# splits off the last two UTF-16 units; when they are a day code they are two ASCII bytes here too.
    let (number, day) = by_day.split_at_checked(by_day.len().checked_sub(2)?)?;
    if number.is_empty() || weekday_of(day)? != start_day {
        return None;
    }
    WeekOfMonth::from_number(parse_int(number)?)
}

fn month_index(date: CalendarDate) -> usize {
    usize::from(date.month.unsigned_abs()) - 1
}

/// A number of 1 or more.
fn positive(text: &str) -> Option<u32> {
    u32::try_from(parse_int(text)?).ok().filter(|n| *n >= 1)
}

/// .NET's `int.TryParse` in the invariant culture: ASCII digits with an optional sign, white space around them, and
/// any number of NULs at the very end.
fn parse_int(text: &str) -> Option<i32> {
    let white = |c: char| c == ' ' || ('\t'..='\r').contains(&c);
    let text = text.trim_end_matches('\0').trim_matches(white);
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let magnitude: i64 = digits.parse().ok()?;
    i32::try_from(if negative { -magnitude } else { magnitude }).ok()
}

/// UNTIL as C# reads it: a date, or a time with or without "Z" that is read as UTC either way, then taken as the day
/// it falls on in the start's zone, kept within .NET's dates (in UTC when the zone is missing or unknown).
fn parse_until(value: &str, start: &EventTime) -> Option<Date> {
    if value.len() == 8
        && let Some(date) = read_date(value)
    {
        return Some(date);
    }

    let (date, time) = value.split_at_checked(8)?;
    let time = time.strip_prefix('T')?;
    let time = time.strip_suffix('Z').unwrap_or(time);
    if time.len() != 6 || !time.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = |at: usize| time[at..at + 2].parse::<i8>().ok();
    let utc = read_date(date)?.to_datetime(Time::new(number(0)?, number(2)?, number(4)?, 0).ok()?);
    Some(match find_zone(start.zone()) {
        Some(zone) => shift_within_dotnet(utc, duration(offset_at(&zone, utc))).date(),
        None => utc.date(),
    })
}

/// "yyyyMMdd" as .NET reads it: eight ASCII digits making a date in the years 1 to 9999.
fn read_date(text: &str) -> Option<Date> {
    if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year: i16 = text[..4].parse().ok()?;
    if year < 1 {
        return None;
    }
    Date::new(year, text[4..6].parse().ok()?, text[6..].parse().ok()?).ok()
}

/// UNTIL as Google writes it: a date for all-day series, the end of that day in UTC for timed ones.
fn format_until(until: Date, start: &EventTime) -> Result<String, UnwritableUntil> {
    let EventTime::At { moment, zone } = start else {
        return Ok(until.strftime("%Y%m%d").to_string());
    };
    let end_of_day = until.at(23, 59, 59, 0);
    let utc = match find_zone(zone.as_deref()) {
        Some(zone) => {
            let offset = match zone.to_ambiguous_timestamp(end_of_day).offset() {
                AmbiguousOffset::Unambiguous { offset } => offset,
                // A 23:59:59 that happens twice is its later pass, the zone's standard time, as .NET takes it.
                AmbiguousOffset::Fold { after, .. } => after,
                AmbiguousOffset::Gap { .. } => return Err(UnwritableUntil::Skipped { until }),
            };
            shift_within_dotnet(end_of_day, -duration(offset))
        }
        // Without a zone C# builds a DateTimeOffset, which throws past 31 December 9999 in UTC, where jiff's dates end
        // too.
        None => end_of_day
            .checked_sub(duration(moment.offset()))
            .map_err(|_| UnwritableUntil::OutOfRange { until })?,
    };
    Ok(utc.strftime("%Y%m%dT%H%M%SZ").to_string())
}

/// .NET's first and last `DateTime`. C# keeps a time it converts between zones within them.
const DOTNET_MIN: DateTime = civil::datetime(1, 1, 1, 0, 0, 0, 0);
const DOTNET_MAX: DateTime = civil::datetime(9999, 12, 31, 23, 59, 59, 999_999_900);

/// `time` moved by `by` in civil time, kept within .NET's dates as C# keeps it.
fn shift_within_dotnet(time: DateTime, by: SignedDuration) -> DateTime {
    time.checked_add(by)
        .unwrap_or(if by.is_negative() {
            DOTNET_MIN
        } else {
            DOTNET_MAX
        })
        .clamp(DOTNET_MIN, DOTNET_MAX)
}

/// The offset `zone` has at the UTC time `utc`; past the instants jiff can hold, the one it has at the nearest.
fn offset_at(zone: &TimeZone, utc: DateTime) -> Offset {
    let instant = TimeZone::UTC
        .to_timestamp(utc)
        .unwrap_or(if utc.year() > 0 {
            Timestamp::MAX
        } else {
            Timestamp::MIN
        });
    zone.to_offset(instant)
}

fn duration(offset: Offset) -> SignedDuration {
    SignedDuration::from_secs(i64::from(offset.seconds()))
}

/// "a", "a and b", "a, b and c".
fn join_with_and(items: &[&str]) -> String {
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => items.concat(),
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Times and dates as the views, reminders and invitations write them. Ported from the app's `Views/TimeText`.

use jiff::civil::{Date, Time};

use super::LocalSpan;
use crate::calendar::{DateNames, DateOutsideCalendar, day_before_month};

/// Times and dates as the app writes them: the clock (12 or 24 hours) and the order of day and month from the
/// regional format, the day and month names from the display language, and dates in its calendar, as the headings
/// have them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeText {
    names: DateNames,
    uses_24_hour: bool,
    day_before_month: bool,
}

impl TimeText {
    /// `names` in the display language; the regional format's short date and time patterns in .NET's letters, such as
    /// "dd.MM.yyyy" and "HH:mm". The clock has 24 hours when the time pattern has an `H`; the day comes first when the
    /// date pattern's first `d` comes before its first `M`.
    pub fn new(names: DateNames, short_date_pattern: &str, short_time_pattern: &str) -> Self {
        Self {
            names,
            uses_24_hour: short_time_pattern.contains('H'),
            day_before_month: day_before_month(short_date_pattern),
        }
    }

    /// "13:05", or "1:05 PM", and "1 PM" on the hour (with .NET's invariant AM and PM).
    pub fn time(&self, time: Time) -> String {
        if self.uses_24_hour {
            format!("{:02}:{:02}", time.hour(), time.minute())
        } else {
            let (hour, half) = twelve_hour(time.hour());
            match time.minute() {
                0 => format!("{hour} {half}"),
                minute => format!("{hour}:{minute:02} {half}"),
            }
        }
    }

    /// An hour label for the time grid: "13:00" or "1 PM".
    ///
    /// # Panics
    ///
    /// Past 23 on a 12-hour clock, where C# throws; a 24-hour clock writes any hour, "24:00" too.
    pub fn hour(&self, hour: u8) -> String {
        if self.uses_24_hour {
            format!("{hour:02}:00")
        } else {
            assert!(hour < 24, "hour {hour} isn't on a 12-hour clock");
            let (hour, half) = twelve_hour(i8::try_from(hour).unwrap_or_default());
            format!("{hour} {half}")
        }
    }

    pub fn time_range(&self, start: Time, end: Time) -> String {
        format!("{} – {}", self.time(start), self.time(end))
    }

    /// The abbreviated weekday, "Fri". An error where C# throws: before the Japanese or Taiwan calendar starts.
    pub fn day_name(&self, day: Date) -> Result<String, DateOutsideCalendar> {
        self.names.format(day, "ddd")
    }

    /// "Friday, 6 November" or "Friday, November 6", with the year when it isn't `today`'s (judged on the Gregorian
    /// years). An error where C# throws: a day outside the calendar.
    pub fn long_date(&self, day: Date, today: Date) -> Result<String, DateOutsideCalendar> {
        let pattern = match (self.day_before_month, day.year() == today.year()) {
            (true, true) => "dddd, d MMMM",
            (true, false) => "dddd, d MMMM yyyy",
            (false, true) => "dddd, MMMM d",
            (false, false) => "dddd, MMMM d, yyyy",
        };
        self.names.format(day, pattern)
    }

    /// "6 Nov" or "Nov 6".
    pub fn short_date(&self, day: Date) -> Result<String, DateOutsideCalendar> {
        self.names.format(
            day,
            if self.day_before_month {
                "d MMM"
            } else {
                "MMM d"
            },
        )
    }

    /// When an item happens, in one line for lists and flyouts: "Friday, 6 November · 10:00 – 11:30", "6 Nov – 9 Nov ·
    /// All day".
    pub fn when(&self, span: &LocalSpan, today: Date) -> Result<String, DateOutsideCalendar> {
        let (first, last) = (span.first_day(), span.last_day());
        Ok(match (span.is_all_day, first == last) {
            (true, true) => format!("{} · All day", self.long_date(first, today)?),
            (true, false) => format!(
                "{} – {} · All day",
                self.short_date(first)?,
                self.short_date(last)?
            ),
            (false, true) => format!(
                "{} · {}",
                self.long_date(first, today)?,
                self.time_range(span.start.time(), span.end.time())
            ),
            (false, false) => format!(
                "{}, {} – {}, {}",
                self.short_date(first)?,
                self.time(span.start.time()),
                self.short_date(last)?,
                self.time(span.end.time())
            ),
        })
    }
}

/// An hour of 0 to 23 on a 12-hour clock: 12 AM, 1 AM, … 12 PM, 1 PM, …
fn twelve_hour(hour: i8) -> (i8, &'static str) {
    let half = if hour < 12 { "AM" } else { "PM" };
    match hour % 12 {
        0 => (12, half),
        hour => (hour, half),
    }
}

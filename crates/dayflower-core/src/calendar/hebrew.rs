// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The Hebrew calendar, numbered as .NET's `HebrewCalendar` numbers it, over the dates .NET can write in it: 1 January
//! 1583 to 29 September 2239. .NET reads a table; this works the dates out with the calendar's own rules (the mean new
//! moon of Tishri and the postponements of the new year), and tests/corpus/calendars.json checks every day of that
//! range against .NET.

use jiff::civil::{Date, date};

use super::CalendarDate;

const FIRST_DAY: Date = date(1583, 1, 1);
const LAST_DAY: Date = date(2239, 9, 29);

/// Tishri 1 of the year 1, the first day of the Hebrew calendar, as a day number (1 January of the year 1 is day 1).
const EPOCH: i64 = -1_373_427;

/// `day` in the Hebrew calendar: the months from Tishri, 13 in a leap year (Adar I 6th, Adar II 7th), 12 in a common
/// year (Adar 6th, Nisan 7th).
pub(super) fn hebrew(day: Date) -> Option<CalendarDate> {
    if !(FIRST_DAY..=LAST_DAY).contains(&day) {
        return None;
    }
    let day_number = super::day_number(day);
    let mut year = i64::from(day.year()) + 3761;
    while new_year(year) > day_number {
        year -= 1;
    }
    let length = new_year(year + 1) - new_year(year);
    let mut days = day_number - new_year(year);
    for (month, month_length) in (1..).zip(month_lengths(is_leap_year(year), length)) {
        if days < month_length {
            return Some(CalendarDate {
                year: i32::try_from(year).ok()?,
                month,
                day: i8::try_from(days + 1).ok()?,
            });
        }
        days -= month_length;
    }
    None
}

/// .NET's rule (`HebrewCalendar.IsLeapYear`): years 3, 6, 8, 11, 14, 17 and 19 of each 19-year cycle.
pub(super) fn is_leap_year(year: i64) -> bool {
    (7 * year + 1).rem_euclid(19) < 7
}

/// The months' lengths in a year of `length` days. Heshvan has 30 days in a full year (355 or 385 days) and Kislev 29
/// in a short one (353 or 383).
fn month_lengths(leap: bool, length: i64) -> impl Iterator<Item = i64> {
    let heshvan = if length % 10 == 5 { 30 } else { 29 };
    let kislev = if length % 10 == 3 { 29 } else { 30 };
    let adar_i = leap.then_some(30);
    [30, heshvan, kislev, 29, 30]
        .into_iter()
        .chain(adar_i)
        .chain([29, 30, 29, 30, 29, 30, 29])
}

/// The day number of Tishri 1 of `year`.
fn new_year(year: i64) -> i64 {
    let (before, this, after) = (
        elapsed_days(year - 1),
        elapsed_days(year),
        elapsed_days(year + 1),
    );
    // A year can't have 356 days (the new year moves two days) nor a leap year 382 (it moves one).
    let delay = if after - this == 356 {
        2
    } else if this - before == 382 {
        1
    } else {
        0
    };
    EPOCH + this + delay
}

/// Days from the epoch to the day of Tishri's mean new moon in `year`, moved a day when that falls on a Sunday,
/// Wednesday or Friday, or at noon or later.
fn elapsed_days(year: i64) -> i64 {
    let months = (235 * year - 234).div_euclid(19);
    let parts = 12_084 + 13_753 * months;
    let day = 29 * months + parts.div_euclid(25_920);
    if (3 * (day + 1)).rem_euclid(7) < 3 {
        day + 1
    } else {
        day
    }
}

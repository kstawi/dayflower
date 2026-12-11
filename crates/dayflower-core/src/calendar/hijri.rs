// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Parts of this file follow dotnet/runtime v10.0.14 (src/libraries/System.Private.CoreLib/src/System/Globalization/
// HijriCalendar.cs), Copyright (c) .NET Foundation and Contributors, licensed under the MIT License; see
// THIRD-PARTY-NOTICES.md at the root of the repository.

//! .NET's arithmetic Hijri calendar (`HijriCalendar`, not Umm al-Qura), step by step as .NET works it out, so the
//! first days of its range give what .NET gives there with an adjustment: year 0 on some days, nothing on others.

use jiff::civil::{Date, date};

use super::CalendarDate;

/// 1 Muharram of the year 1 without an adjustment, the first day .NET takes.
const FIRST_DAY: Date = date(622, 7, 18);
const LAST_YEAR: i64 = 9666;
/// Days in a year before each month.
const DAYS_BEFORE_MONTH: [i64; 13] = [0, 30, 59, 89, 118, 148, 177, 207, 236, 266, 295, 325, 355];

/// `day` moved by `adjustment` days, as .NET's `GetDatePart` numbers it; `None` where .NET throws. An adjustment
/// outside -2 to 2 counts as 0, as .NET's registry reader takes one.
pub(super) fn hijri(day: Date, adjustment: i8) -> Option<CalendarDate> {
    if day < FIRST_DAY {
        return None;
    }
    let adjustment = if (-2..=2).contains(&adjustment) {
        adjustment
    } else {
        0
    };
    let mut days = super::day_number(day) + i64::from(adjustment);
    // An estimate of the year, then a step back or forward; the divisions truncate, as C#'s do.
    let mut year = (days - 227_013) * 30 / 10_631 + 1;
    let mut days_to_year = days_up_to_year(year);
    let days_of_year = days_in_year(year)?;
    if days < days_to_year {
        // .NET steps back by the length of the estimated year, not the one before it.
        days_to_year -= days_of_year;
        year -= 1;
    } else if days == days_to_year {
        year -= 1;
        days_to_year -= days_in_year(year)?;
    } else if days > days_to_year + days_of_year {
        days_to_year += days_of_year;
        year += 1;
    }

    days -= days_to_year;
    let mut month = 1;
    while month <= 12 && days > DAYS_BEFORE_MONTH[month - 1] {
        month += 1;
    }
    month -= 1;
    let day_of_month = days - DAYS_BEFORE_MONTH.get(month.checked_sub(1)?)?;
    Some(CalendarDate {
        year: i32::try_from(year).ok()?,
        month: i8::try_from(month).ok()?,
        day: i8::try_from(day_of_month).ok()?,
    })
}

/// The day number of the day before the year starts (1 January of the year 1 is day 1).
fn days_up_to_year(year: i64) -> i64 {
    let whole_cycles = (year - 1) / 30 * 30;
    let mut days = whole_cycles * 10_631 / 30 + 227_013;
    for year_in_cycle in 1..year - whole_cycles {
        days += 354 + i64::from(is_leap_year(year_in_cycle));
    }
    days
}

/// .NET's `GetDaysInYear`, which throws outside the years 1 to 9666.
fn days_in_year(year: i64) -> Option<i64> {
    (1..=LAST_YEAR)
        .contains(&year)
        .then(|| 354 + i64::from(is_leap_year(year)))
}

/// Years 2, 5, 7, 10, 13, 16, 18, 21, 24, 26 and 29 of each 30-year cycle.
fn is_leap_year(year: i64) -> bool {
    (year * 11 + 14) % 30 < 11
}

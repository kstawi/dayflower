// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The dates a calendar view shows, and the heading above it. Ported from `Dayflower.Core.Calendar`.

use jiff::ToSpan;
use jiff::civil::{Date, Weekday};

mod systems;

pub use systems::{CalendarDate, CalendarSystem, DateOutsideCalendar};

/// The ways the main window can show the calendar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CalendarViewKind {
    Day,
    Week,
    Month,
    Agenda,
}

/// The dates one calendar view shows, from [`Self::start`] (inclusive) to [`Self::end`] (exclusive).
///
/// [`Self::anchor`] is the date the user is on. Switching views keeps it, so going from month to week shows the week
/// that contains it, and moving forward or back moves it by one view's length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CalendarPeriod {
    kind: CalendarViewKind,
    anchor: Date,
    first_day_of_week: Weekday,
    start: Date,
    end: Date,
}

impl CalendarPeriod {
    /// How many days the agenda list covers at a time.
    pub const AGENDA_DAYS: i32 = 30;

    /// The period of `kind` that contains `anchor`, with weeks starting on `first_day_of_week`.
    ///
    /// # Panics
    ///
    /// If the period would end after 31 December 9999, the last date there is (C# throws there).
    pub fn new(kind: CalendarViewKind, anchor: Date, first_day_of_week: Weekday) -> Self {
        let (start, end) = match kind {
            CalendarViewKind::Day => (anchor, anchor + 1.day()),
            CalendarViewKind::Week => {
                let start = start_of_week(anchor, first_day_of_week);
                (start, start + 7.days())
            }
            CalendarViewKind::Month => {
                let start = anchor.first_of_month();
                (start, start + 1.month())
            }
            CalendarViewKind::Agenda => (anchor, anchor + Self::AGENDA_DAYS.days()),
        };
        Self {
            kind,
            anchor,
            first_day_of_week,
            start,
            end,
        }
    }

    pub fn kind(&self) -> CalendarViewKind {
        self.kind
    }

    pub fn anchor(&self) -> Date {
        self.anchor
    }

    pub fn first_day_of_week(&self) -> Weekday {
        self.first_day_of_week
    }

    pub fn start(&self) -> Date {
        self.start
    }

    /// The day after the last day shown.
    pub fn end(&self) -> Date {
        self.end
    }

    /// The first day on screen. The month view shows whole weeks, so it starts on the first day of the week that
    /// contains the 1st; other views start at [`Self::start`].
    pub fn grid_start(&self) -> Date {
        match self.kind {
            CalendarViewKind::Month => start_of_week(self.start, self.first_day_of_week),
            _ => self.start,
        }
    }

    /// The day after the last day on screen; see [`Self::grid_start`].
    pub fn grid_end(&self) -> Date {
        match self.kind {
            CalendarViewKind::Month => {
                start_of_week(self.end - 1.day(), self.first_day_of_week) + 7.days()
            }
            _ => self.end,
        }
    }

    pub fn contains(&self, date: Date) -> bool {
        date >= self.start && date < self.end
    }

    /// The next period of the same kind. Months keep the day, or move to the last day of a shorter month.
    ///
    /// # Panics
    ///
    /// Past the last or first date there is, as [`Self::new`].
    pub fn next(&self) -> Self {
        self.with_anchor(self.step(1))
    }

    /// The period before; see [`Self::next`].
    pub fn previous(&self) -> Self {
        self.with_anchor(self.step(-1))
    }

    pub fn with_anchor(&self, anchor: Date) -> Self {
        Self::new(self.kind, anchor, self.first_day_of_week)
    }

    pub fn with_kind(&self, kind: CalendarViewKind) -> Self {
        Self::new(kind, self.anchor, self.first_day_of_week)
    }

    fn step(&self, direction: i32) -> Date {
        match self.kind {
            CalendarViewKind::Day => self.anchor + direction.days(),
            CalendarViewKind::Week => self.anchor + (7 * direction).days(),
            CalendarViewKind::Month => self.anchor + direction.months(),
            CalendarViewKind::Agenda => self.anchor + (Self::AGENDA_DAYS * direction).days(),
        }
    }
}

/// The first day of the week that contains `date`.
pub fn start_of_week(date: Date, first_day_of_week: Weekday) -> Date {
    date - i64::from(date.weekday().since(first_day_of_week)).days()
}

/// Day and month names in one language, as the system lists them, for the calendar that language writes dates in.
/// The month lists are .NET's: 13 names, the last empty in a calendar of 12 months.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateNames {
    pub calendar: CalendarSystem,
    /// Sunday first, as .NET and Windows list them.
    pub day_names: [String; 7],
    /// Sunday first.
    pub abbreviated_day_names: [String; 7],
    /// The calendar's first month first. In the Hebrew calendar these are the names for a common year, where .NET
    /// puts Adar 6th and Adar II 7th.
    pub month_names: [String; 13],
    /// The form a month takes after a day number, such as "listopada" in Polish "6 listopada"; the same as
    /// `month_names` in languages without one.
    pub month_genitive_names: [String; 13],
    pub abbreviated_month_names: [String; 13],
    /// The abbreviated form after a day number, such as Russian "5 мая" where the plain one is "май". Repeat rule
    /// descriptions use it; headings don't.
    pub abbreviated_month_genitive_names: [String; 13],
    /// The names in a Hebrew leap year, Adar I 6th and Adar II 7th; the same as `month_names` in other calendars.
    pub leap_year_month_names: [String; 13],
}

/// Formats the heading above a calendar view: "Friday, 6 November 2026", "November 2026" or "Oct – Nov 2026".
///
/// Month and day names come from the app's display language, while the order of day and month follows the Windows
/// regional format. An English app on a PC with Polish regional settings shows "Friday, 6 November 2026", not
/// "piątek, 6 listopada 2026" and not "Friday, November 6, 2026".
///
/// Dates are written in the display language's calendar, as the C# app does (kept by the project owner's decision of
/// 2026-12-07): Thai shows Buddhist years. Whether a week spans two months or years is still judged on the Gregorian
/// dates, so a Saudi Arabic week can read "جمادى الأولى – جمادى الأولى 1448".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodTitleFormatter {
    names: DateNames,
    day_before_month: bool,
}

const RANGE_SEPARATOR: &str = " – ";

impl PeriodTitleFormatter {
    /// `names` in the display language; `short_date_pattern` is the regional short date format in .NET's letters,
    /// such as "dd.MM.yyyy", and only whether its first `d` comes before its first `M` is read from it.
    pub fn new(names: DateNames, short_date_pattern: &str) -> Self {
        let day_before_month = matches!(
            (short_date_pattern.find('d'), short_date_pattern.find('M')),
            (Some(day), Some(month)) if day < month
        );
        Self {
            names,
            day_before_month,
        }
    }

    /// The heading for `period`, or an error when a date it writes is outside what the calendar can write, where C#
    /// throws.
    pub fn format(&self, period: &CalendarPeriod) -> Result<String, DateOutsideCalendar> {
        match period.kind() {
            CalendarViewKind::Day => self.day(period.start()),
            CalendarViewKind::Month => self.month_and_year(period.start()),
            CalendarViewKind::Week | CalendarViewKind::Agenda => {
                self.range(period.start(), period.end() - 1.day())
            }
        }
    }

    fn day(&self, date: Date) -> Result<String, DateOutsideCalendar> {
        let weekday = &self.names.day_names
            [usize::from(date.weekday().to_sunday_zero_offset().unsigned_abs())];
        let parts = self.names.calendar.date(date)?;
        let month = &self.names.month_genitive_names[month_index(parts)];
        let (day, year) = (parts.day, year(parts));
        Ok(if self.day_before_month {
            format!("{weekday}, {day} {month} {year}")
        } else {
            format!("{weekday}, {month} {day}, {year}")
        })
    }

    fn month_and_year(&self, date: Date) -> Result<String, DateOutsideCalendar> {
        let parts = self.names.calendar.date(date)?;
        Ok(format!(
            "{} {}",
            self.names.month_names[month_index(parts)],
            year(parts)
        ))
    }

    /// The abbreviated month of `date`, and its year.
    fn short(&self, date: Date) -> Result<(&str, String), DateOutsideCalendar> {
        let parts = self.names.calendar.date(date)?;
        Ok((
            &self.names.abbreviated_month_names[month_index(parts)],
            year(parts),
        ))
    }

    fn range(&self, first: Date, last: Date) -> Result<String, DateOutsideCalendar> {
        if first.year() == last.year() && first.month() == last.month() {
            return self.month_and_year(first);
        }
        let ((first_month, first_year), (last_month, last_year)) =
            (self.short(first)?, self.short(last)?);
        Ok(if first.year() == last.year() {
            format!("{first_month}{RANGE_SEPARATOR}{last_month} {last_year}")
        } else {
            format!("{first_month} {first_year}{RANGE_SEPARATOR}{last_month} {last_year}")
        })
    }
}

fn month_index(date: CalendarDate) -> usize {
    usize::from(date.month.unsigned_abs()) - 1
}

/// The year as .NET's "yyyy" writes it: at least four digits.
fn year(date: CalendarDate) -> String {
    format!("{:04}", date.year)
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `CalendarGridTests` from the C# tests (in `DisplayTests.cs`), one to one.

mod common;

use common::date;
use dayflower_core::calendar::{CalendarPeriod, CalendarViewKind};
use jiff::civil::Weekday;

#[test]
fn month_grid_shows_whole_weeks() {
    // November 2026 starts on a Sunday and ends on a Monday.
    let period = CalendarPeriod::new(CalendarViewKind::Month, date(2026, 11, 6), Weekday::Monday);

    assert_eq!(period.grid_start(), date(2026, 10, 26));
    assert_eq!(period.grid_end(), date(2026, 12, 7));
}

#[test]
fn other_views_show_their_own_dates() {
    let week = CalendarPeriod::new(CalendarViewKind::Week, date(2026, 11, 6), Weekday::Monday);

    assert_eq!(week.start(), week.grid_start());
    assert_eq!(week.end(), week.grid_end());
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Rust only: the ends of the range of instants jiff can hold, which stops at 22:00 UTC on 30 December 9999, a day
//! before .NET (docs/RUST-PORT.md, section 8, decided 2026-12-07). Nothing there may panic.

mod common;

use common::{all_day, date, utc};
use dayflower_core::model::EventTime;
use dayflower_core::recurrence::expand;
use jiff::Timestamp;

#[test]
fn whole_days_at_the_ends_of_the_range_are_widened_as_far_as_jiff_goes() {
    let last = EventTime::all_day(date(9999, 12, 31));
    assert_eq!(last.earliest_utc(), utc(9999, 12, 30, 10));
    assert_eq!(last.latest_utc(), Timestamp::MAX);

    let first = EventTime::all_day(date(-9999, 1, 1));
    assert_eq!(first.earliest_utc(), Timestamp::MIN);
}

#[test]
fn a_series_near_the_last_day_expands_until_dotnet_would_throw() {
    let series = all_day(
        "new-years-eve",
        date(9990, 12, 31),
        date(9991, 1, 1),
        &["RRULE:FREQ=YEARLY"],
    );

    let occurrences = expand(&series, utc(9995, 6, 1, 0), utc(9999, 12, 29, 0)).unwrap();

    let days: Vec<_> = occurrences
        .iter()
        .map(|o| o.start.date().unwrap())
        .collect();
    assert_eq!(
        days,
        [
            date(9995, 12, 31),
            date(9996, 12, 31),
            date(9997, 12, 31),
            date(9998, 12, 31)
        ]
    );
    // C# looks two days past the range's last day, past 31 December 9999, and throws.
    assert!(expand(&series, utc(9995, 6, 1, 0), Timestamp::MAX).is_err());
}

/// C# writes a series' start and end into the iCalendar text Ical.Net reads in whole seconds, so fractions of a
/// second are dropped from both, and from the occurrences' length (`RecurrenceExpander.cs`, `AppendDateTime`). The
/// golden files write times to the second, so they can't show this; it is checked here.
#[test]
fn fractions_of_a_second_are_dropped_as_ical_net_drops_them() {
    let series = common::timed(
        "fractions",
        "2026-11-02T09:00:00.25Z",
        "2026-11-02T10:00:00.75Z",
        None,
        &["RRULE:FREQ=DAILY;COUNT=2"],
    );

    let occurrences = expand(&series, utc(2026, 11, 1, 0), utc(2026, 11, 5, 0)).unwrap();

    let times: Vec<_> = occurrences
        .iter()
        .map(|o| {
            (
                o.start.moment().unwrap().timestamp(),
                o.end.moment().unwrap().timestamp(),
            )
        })
        .collect();
    assert_eq!(
        times,
        [
            (utc(2026, 11, 2, 9), utc(2026, 11, 2, 10)),
            (utc(2026, 11, 3, 9), utc(2026, 11, 3, 10)),
        ]
    );
}

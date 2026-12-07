// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

use jiff::SignedDuration;
use jiff::civil::{Date, DateTime, Time};
use jiff::tz::TimeZone;

use crate::model::EventTime;

/// When an event happens in the viewer's time zone, as wall-clock times. All-day events run from midnight of their
/// first day to midnight after their last day.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LocalSpan {
    pub start: DateTime,
    pub end: DateTime,
    pub is_all_day: bool,
}

impl LocalSpan {
    /// The span of an event from `start` to `end`, seen in `zone`. A timed end before the start (on the wall clock)
    /// becomes the start; an all-day end on or before the first day becomes the day after it.
    ///
    /// # Panics
    ///
    /// For an all-day event on 31 December 9999 whose end doesn't come after it, where C# throws.
    pub fn of(start: &EventTime, end: &EventTime, zone: &TimeZone) -> Self {
        match start {
            EventTime::Day(first_day) => {
                let first = midnight(*first_day);
                let after = midnight(end.date().unwrap_or_else(|| day_after(*first_day)));
                Self {
                    start: first,
                    end: if after > first {
                        after
                    } else {
                        midnight(day_after(*first_day))
                    },
                    is_all_day: true,
                }
            }
            EventTime::At { moment, .. } => {
                let start = super::convert_time(moment.timestamp(), zone).0;
                let end = end
                    .moment()
                    .map_or(start, |m| super::convert_time(m.timestamp(), zone).0);
                Self {
                    start,
                    end: end.max(start),
                    is_all_day: false,
                }
            }
        }
    }

    /// Shown in the all-day area rather than the hour grid: all-day events and anything a day or longer on the wall
    /// clock.
    pub fn is_all_day_like(&self) -> bool {
        self.is_all_day || self.end.duration_since(self.start) >= SignedDuration::from_hours(24)
    }

    pub fn first_day(&self) -> Date {
        self.start.date()
    }

    /// The last day the event touches.
    pub fn last_day(&self) -> Date {
        if self.end > self.start {
            (self.end - SignedDuration::from_nanos(1)).date()
        } else {
            self.first_day()
        }
    }

    /// Whether the span touches `from` to `to`; an event with no length counts at its start.
    pub fn overlaps(&self, from: DateTime, to: DateTime) -> bool {
        self.start < to && (self.end > from || (self.start == self.end && self.start >= from))
    }

    /// [`Self::overlaps`] for the days from `first` up to `after_last`.
    pub fn overlaps_days(&self, first: Date, after_last: Date) -> bool {
        self.overlaps(midnight(first), midnight(after_last))
    }
}

fn midnight(day: Date) -> DateTime {
    day.to_datetime(Time::midnight())
}

fn day_after(day: Date) -> Date {
    day.tomorrow()
        .expect("an all-day event ends by 31 December 9999, as in C#")
}

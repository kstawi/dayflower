// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Moving a whole series when one occurrence is moved with "All events". Ported from `SeriesShift`.

use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use jiff::{ToSpan, ZonedDateTime};

use super::{find_zone, local};
use crate::model::{CalendarEvent, EventTime};

/// Changing the time of one occurrence with "All events" moves the whole series by the same wall-clock difference, in
/// the event's own time zone, so a series that started before a clock change keeps its local time.
///
/// `occurrence_start` is when the edited occurrence was scheduled; `new_start` and `new_end` are where the user moved
/// it. Returns the series' new start and end. Days and times are read in `new_start`'s zone, or the series' one when
/// `new_start` has none.
///
/// # Panics
///
/// If `new_start` and `new_end` aren't both all-day or both timed (C# throws there; the editor always sets them
/// together), or if the series would move outside the dates jiff can hold.
pub fn move_series(
    series: &CalendarEvent,
    occurrence_start: &EventTime,
    new_start: &EventTime,
    new_end: &EventTime,
) -> (EventTime, EventTime) {
    let zone_name = new_start.zone().or(series.start.zone());
    let zone = find_zone(zone_name);
    let local_date = |time: &EventTime| match time {
        EventTime::Day(date) => *date,
        EventTime::At { moment, .. } => local(moment, zone.as_ref()).date(),
    };
    let day_shift = local_date(new_start) - local_date(occurrence_start);
    let first_day = local_date(&series.start) + day_shift;

    match (new_start, new_end) {
        (EventTime::Day(start), EventTime::Day(end)) => {
            let days = (*end - *start).get_days().max(1);
            (
                EventTime::all_day(first_day),
                EventTime::all_day(first_day + days.days()),
            )
        }
        (EventTime::At { moment: start, .. }, EventTime::At { moment: end, .. }) => {
            // Keep the new time of day on the series' (shifted) first day, then the new length.
            let local_start = first_day.to_datetime(local(start, zone.as_ref()).time());
            let moved = from_local(local_start, zone.as_ref(), start.offset());
            let length = end.timestamp().duration_since(start.timestamp());
            let moved_end = moved
                .checked_add(length)
                .expect("the series' new end is a time jiff can hold");
            (
                EventTime::at(moved, zone_name),
                EventTime::at(moved_end, zone_name),
            )
        }
        _ => panic!("the new start and end must both be all-day or both timed"),
    }
}

/// `local` in `zone` as .NET places it: a skipped time moves on by one hour (even where the clocks skip half an hour),
/// and a repeated one is its later pass, the zone's standard time. Without a zone, `local` in `fallback`. The result
/// is in the fixed offset it falls in.
fn from_local(local: DateTime, zone: Option<&TimeZone>, fallback: Offset) -> ZonedDateTime {
    let Some(zone) = zone else {
        return fallback
            .to_timestamp(local)
            .expect("the series' new start is a time jiff can hold")
            .to_zoned_datetime(TimeZone::fixed(fallback));
    };
    let mut placed = zone.to_ambiguous_timestamp(local);
    if matches!(placed.offset(), AmbiguousOffset::Gap { .. }) {
        placed = zone.to_ambiguous_timestamp(local + 1.hour());
    }
    let instant = placed
        .later()
        .expect("the series' new start is a time jiff can hold");
    instant.to_zoned_datetime(TimeZone::fixed(zone.to_offset(instant)))
}

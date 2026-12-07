// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Moving a whole series when one occurrence is moved with "All events". Ported from `SeriesShift`.

use jiff::civil::{Date, DateTime};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use jiff::{ToSpan, ZonedDateTime};

use super::{DOTNET_MIN, OutOfRange, find_zone, local};
use crate::model::{CalendarEvent, EventTime};

/// Changing the time of one occurrence with "All events" moves the whole series by the same wall-clock difference, in
/// the event's own time zone, so a series that started before a clock change keeps its local time.
///
/// `occurrence_start` is when the edited occurrence was scheduled; `new_start` and `new_end` are where the user moved
/// it. Returns the series' new start and end. Days and times are read in `new_start`'s zone, or the series' one when
/// `new_start` has none.
///
/// An error where the series would move outside C#'s dates, before 1 January of the year 1 or after 31 December 9999
/// (C# throws there), or past the last instant jiff can hold, late on 30 December 9999, which an `EventTime` can't
/// hold (C# gives a value there; whether that may differ awaits the project owner's ruling). An occurrence an RDATE
/// puts before the series' start can do that.
///
/// # Panics
///
/// If `new_start` and `new_end` aren't both all-day or both timed (C# throws there too; the editor always sets them
/// together).
pub fn move_series(
    series: &CalendarEvent,
    occurrence_start: &EventTime,
    new_start: &EventTime,
    new_end: &EventTime,
) -> Result<(EventTime, EventTime), OutOfRange> {
    let zone_name = new_start.zone().or(series.start.zone());
    let zone = find_zone(zone_name);
    let local_date = |time: &EventTime| match time {
        EventTime::Day(date) => *date,
        EventTime::At { moment, .. } => local(moment, zone.as_ref()).date(),
    };
    let day_shift = local_date(new_start) - local_date(occurrence_start);
    let first_day = in_dotnet_days(local_date(&series.start).checked_add(day_shift).ok())?;

    match (new_start, new_end) {
        (EventTime::Day(start), EventTime::Day(end)) => {
            let days = (*end - *start).get_days().max(1);
            let end = in_dotnet_days(first_day.checked_add(days.days()).ok())?;
            Ok((EventTime::all_day(first_day), EventTime::all_day(end)))
        }
        (EventTime::At { moment: start, .. }, EventTime::At { moment: end, .. }) => {
            // Keep the new time of day on the series' (shifted) first day, then the new length.
            let local_start = first_day.to_datetime(local(start, zone.as_ref()).time());
            let moved = from_local(local_start, zone.as_ref(), start.offset())?;
            let length = end.timestamp().duration_since(start.timestamp());
            let moved_end = moved
                .checked_add(length)
                .ok()
                .filter(in_dotnet)
                .ok_or(OutOfRange)?;
            Ok((
                EventTime::at(moved, zone_name),
                EventTime::at(moved_end, zone_name),
            ))
        }
        _ => panic!("the new start and end must both be all-day or both timed"),
    }
}

/// `local` in `zone` as .NET places it: a skipped time moves on by one hour (even where the clocks skip half an hour),
/// and a repeated one is its later pass, the zone's standard time. Without a zone, `local` in `fallback`. The result
/// is in the fixed offset it falls in, or an error outside the dates C# and jiff can both hold.
fn from_local(
    local: DateTime,
    zone: Option<&TimeZone>,
    fallback: Offset,
) -> Result<ZonedDateTime, OutOfRange> {
    let instant = match zone {
        None => fallback.to_timestamp(local),
        Some(zone) => {
            let mut local = local;
            if matches!(
                zone.to_ambiguous_timestamp(local).offset(),
                AmbiguousOffset::Gap { .. }
            ) {
                local = local.checked_add(1.hour()).map_err(|_| OutOfRange)?;
            }
            zone.to_ambiguous_timestamp(local).later()
        }
    }
    .map_err(|_| OutOfRange)?;
    let offset = zone.map_or(fallback, |zone| zone.to_offset(instant));
    Some(instant.to_zoned_datetime(TimeZone::fixed(offset)))
        .filter(in_dotnet)
        .ok_or(OutOfRange)
}

/// `date`, if C#'s `DateOnly` can hold it (jiff's dates end where .NET's do, on 31 December 9999).
fn in_dotnet_days(date: Option<Date>) -> Result<Date, OutOfRange> {
    date.filter(|date| date.year() >= 1).ok_or(OutOfRange)
}

/// Whether C#'s `DateTimeOffset` can hold `moment`: both its time in UTC and its wall-clock time on or after
/// 1 January of the year 1 (jiff's instants end before .NET's).
fn in_dotnet(moment: &ZonedDateTime) -> bool {
    TimeZone::UTC.to_datetime(moment.timestamp()) >= DOTNET_MIN && moment.datetime() >= DOTNET_MIN
}

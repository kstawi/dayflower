// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Repeating events: expanding a series into occurrences, and turning cached series, changed occurrences and one-off
//! events into what happens in a range. Ported from `Dayflower.Core.Recurrence`.
//!
//! The rrule crate steps through the rule patterns, in place of Ical.Net. It is only ever given wall-clock times
//! written as UTC; jiff turns them into instants in the series' zone. The dates a series adds (RDATE), leaves out
//! (EXDATE, EXRULE) and ends at (UNTIL), and its COUNT, are applied here to instants, so the two passes of a repeated
//! autumn hour stay apart.

use std::collections::HashMap;
use std::fmt;

use jiff::civil::{Date, DateTime, Time};
use jiff::tz::{AmbiguousOffset, Offset, TimeZone};
use jiff::{RoundMode, SignedDuration, Timestamp, TimestampRound, ToSpan, Unit};
use rrule::RRuleSet;

use crate::model::{CalendarEvent, EventStatus, EventTime};

/// Stops runaway rules; no view needs more occurrences of one event than this.
pub const MAX_OCCURRENCES: usize = 5000;

/// .NET's first date; jiff's last is .NET's too.
const DOTNET_FIRST_DAY: Date = jiff::civil::date(1, 1, 1);

const OUTSIDE_DOTNET: &str = "the range to look in runs past the years 1 to 9999";

/// Ical.Net won't build an occurrence with a negative length, whatever the range (tests/corpus/recurrence.json,
/// "length: ...").
const ENDS_BEFORE_START: &str = "the series ends before it starts";

/// One occurrence of a repeating event, before any per-occurrence changes are applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesOccurrence {
    pub start: EventTime,
    pub end: EventTime,
}

/// A series whose repeat rule can't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceError {
    event_id: String,
    reason: String,
}

impl fmt::Display for RecurrenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Couldn't read the recurrence of event {}: {}",
            self.event_id, self.reason
        )
    }
}

impl std::error::Error for RecurrenceError {}

/// Occurrences of `series` that overlap [`from`, `to`), in its own time zone, so occurrences keep their wall-clock time
/// across daylight saving changes. Each occurrence lasts as long as the series' first one.
pub fn expand(
    series: &CalendarEvent,
    from: Timestamp,
    to: Timestamp,
) -> Result<Vec<SeriesOccurrence>, RecurrenceError> {
    if !series.is_series() || to <= from {
        return Ok(Vec::new());
    }
    let error = |reason: String| RecurrenceError {
        event_id: series.key.event_id.clone(),
        reason,
    };
    // Outside .NET's dates C# throws: where its own search start falls before the year 1, and, for a series with a
    // rule, where Ical.Net takes the event's length off the search start once more (tests/corpus/recurrence.json,
    // "range: ...").
    let has_rule = series.recurrence.iter().any(|line| {
        line.trim()
            .split([':', ';'])
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("RRULE"))
    });
    match (&series.start, &series.end) {
        (EventTime::Day(start), EventTime::Day(end)) => {
            let length = (*end - *start).get_days();
            if length < 0 {
                return Err(error(ENDS_BEFORE_START.to_owned()));
            }
            // Start looking one event length plus a day before the range, so occurrences that began earlier but are
            // still going are included.
            let search_from = utc_date(from)
                .checked_sub((length.max(1) + 1).days())
                .ok()
                .filter(|day| {
                    *day >= DOTNET_FIRST_DAY
                        && (!has_rule
                            || day
                                .checked_sub(length.days())
                                .is_ok_and(|day| day >= DOTNET_FIRST_DAY))
                })
                .ok_or_else(|| error(OUTSIDE_DOTNET.to_owned()))?;
            let search_to = utc_date(to)
                .checked_add(2.days())
                .map_err(|_| error(OUTSIDE_DOTNET.to_owned()))?;
            // All-day series are laid out in UTC, so a day is the same day everywhere.
            let layout = Layout {
                first: midnight_utc(*start),
                start: start.to_datetime(Time::midnight()),
                zone: TimeZone::UTC,
                all_day: true,
            };
            let window = (midnight_utc(search_from), midnight_utc(search_to));
            let starts = occurrence_starts(&series.recurrence, &layout, window).map_err(error)?;
            Ok(expand_days(
                starts,
                length,
                search_from,
                search_to,
                from,
                to,
            ))
        }
        (
            EventTime::At {
                moment: start,
                zone,
            },
            EventTime::At { moment: end, .. },
        ) => {
            // Ical.Net is given the start and end as text in whole seconds, and the search range cut to whole seconds
            // too, the start after taking off the uncut length (RecurrenceExpander.cs).
            let (first, last) = (
                whole_seconds(start.timestamp()),
                whole_seconds(end.timestamp()),
            );
            let length = last.duration_since(first);
            if length.is_negative() {
                return Err(error(ENDS_BEFORE_START.to_owned()));
            }
            // An unknown or missing zone repeats in UTC, keeping its name, as Ical.Net does.
            let known = zone.as_deref().and_then(|name| TimeZone::get(name).ok());
            let dotnet_first = midnight_utc(DOTNET_FIRST_DAY);
            // Ical.Net's second look back is read as a wall-clock time in the series' zone. Not for a series that
            // starts before the year 1 on that clock: C# clamps its start there, and Rust gives its real occurrences
            // (docs/RUST-PORT.md, section 8, 2026-12-08).
            let wall_clock_from_year_1 = |moment: Timestamp| {
                known.as_ref().is_none_or(|zone| {
                    zone.to_datetime(moment) >= DOTNET_FIRST_DAY.to_datetime(Time::midnight())
                })
            };
            let starts_from_year_1 = wall_clock_from_year_1(first);
            let after_dotnet_first = |moment: Timestamp| {
                moment >= dotnet_first && (!starts_from_year_1 || wall_clock_from_year_1(moment))
            };
            let search_from = from
                .checked_sub(end.timestamp().duration_since(start.timestamp()))
                .ok()
                .filter(|moment| *moment >= dotnet_first)
                .map(whole_seconds)
                .filter(|moment| {
                    !has_rule || moment.checked_sub(length).is_ok_and(after_dotnet_first)
                })
                .ok_or_else(|| error(OUTSIDE_DOTNET.to_owned()))?;
            // `Timestamp::MAX` stands for any end past jiff's last instant, which C# would cut after it.
            let search_to = if to == Timestamp::MAX {
                to
            } else {
                whole_seconds(to)
            };
            let layout_zone = known.clone().unwrap_or(TimeZone::UTC);
            let layout = Layout {
                first,
                start: first.to_zoned_datetime(layout_zone.clone()).datetime(),
                zone: layout_zone,
                all_day: false,
            };
            let starts = occurrence_starts(&series.recurrence, &layout, (search_from, search_to))
                .map_err(error)?;
            Ok(expand_moments(
                starts,
                length,
                known.as_ref(),
                zone.as_deref(),
                (search_from, search_to),
                from,
                to,
            ))
        }
        _ => Err(error(
            "the series starts and ends in different kinds of time".to_owned(),
        )),
    }
}

/// Whether an event from `start` to `end` shows in the range [`from`, `to`).
pub fn overlaps(start: &EventTime, end: &EventTime, from: Timestamp, to: Timestamp) -> bool {
    let (s, e) = (start.earliest_utc(), end.latest_utc());
    s < to && (e > from || (s == e && s >= from))
}

fn expand_days(
    starts: Vec<Timestamp>,
    length: i32,
    search_from: Date,
    search_to: Date,
    from: Timestamp,
    to: Timestamp,
) -> Vec<SeriesOccurrence> {
    let mut found = Vec::new();
    let mut seen = 0;
    for start in starts {
        let day = utc_date(start);
        if day < search_from {
            continue;
        }
        seen += 1;
        // Past the last date that can be written, as Ical.Net, keep what was found so far.
        let Ok(last) = day.checked_add(length.days()) else {
            break;
        };
        if day >= search_to || seen > MAX_OCCURRENCES {
            break;
        }
        let item = SeriesOccurrence {
            start: EventTime::Day(day),
            end: EventTime::Day(last),
        };
        if overlaps(&item.start, &item.end, from, to) {
            found.push(item);
        }
    }
    found
}

fn expand_moments(
    starts: Vec<Timestamp>,
    length: SignedDuration,
    zone: Option<&TimeZone>,
    zone_name: Option<&str>,
    (search_from, search_to): (Timestamp, Timestamp),
    from: Timestamp,
    to: Timestamp,
) -> Vec<SeriesOccurrence> {
    // In the zone's offset at that moment, fixed, as a .NET DateTimeOffset holds it.
    let show = |moment: Timestamp| {
        let offset = zone.map_or(jiff::tz::Offset::UTC, |zone| zone.to_offset(moment));
        EventTime::at(moment.to_zoned_datetime(TimeZone::fixed(offset)), zone_name)
    };

    let mut found = Vec::new();
    let mut seen = 0;
    for start in starts {
        if start < search_from {
            continue;
        }
        seen += 1;
        // Past the last moment that can be written, as Ical.Net, keep what was found so far.
        let Ok(end) = start.checked_add(length) else {
            break;
        };
        if start >= search_to || seen > MAX_OCCURRENCES {
            break;
        }
        // Start plus length, not Ical.Net's end, which in the repeated autumn hour came before the start or cut the
        // occurrence short (docs/RUST-PORT.md, section 8, decided 2026-12-05 and 2026-12-07).
        let item = SeriesOccurrence {
            start: show(start),
            end: show(end),
        };
        if overlaps(&item.start, &item.end, from, to) {
            found.push(item);
        }
    }
    found
}

/// Where a series' rules are laid out: its first occurrence, and that as a wall-clock time in `zone`.
struct Layout {
    first: Timestamp,
    start: DateTime,
    zone: TimeZone,
    all_day: bool,
}

/// How a rule's wall-clock steps become instants.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Steps {
    /// Daily and longer: each step is a wall-clock time in the series' zone; one the clocks skip moves forward past
    /// the change, and one they repeat is its earlier pass, as Ical.Net does.
    Days,
    /// Hourly and shorter with no BY part: steps of real time, laid out in UTC, as Ical.Net does in spring (decided
    /// 2026-12-07 for autumn too).
    RealTime,
    /// Hourly and shorter with a BY part, which Ical.Net reads in the series' zone: each wall-clock step is every
    /// instant that has that reading, none in the spring gap and two in the repeated autumn hour (decided
    /// 2026-12-07).
    // shortcut: with INTERVAL above 1 the steps after a clock change are a clock interval apart, not a real one;
    // lay such rules out in UTC and filter the BY parts in the zone if a real calendar ever has one.
    ClockReadings,
}

/// One RRULE or EXRULE line: its pattern for rrule, without COUNT and UNTIL, which are applied here.
struct Rule {
    pattern: String,
    count: Option<usize>,
    until: Option<Timestamp>,
    steps: Steps,
}

/// The starts of a series' occurrences from `window.0`, in order: what its rules and RDATEs give, less its EXDATEs and
/// what its EXRULEs give. Stops at `window.1`, or once more than `MAX_OCCURRENCES` are found.
fn occurrence_starts(
    lines: &[String],
    layout: &Layout,
    window: (Timestamp, Timestamp),
) -> Result<Vec<Timestamp>, String> {
    let (mut rules, mut exclusion_rules, mut excluded, mut added) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for line in lines {
        let line = line.trim();
        let (head, values) = line
            .split_once(':')
            .ok_or_else(|| format!("{line:?} has no value"))?;
        let mut head_parts = head.split(';');
        // Names, parameters and rule parts are case-insensitive in iCalendar, as Ical.Net reads them.
        let name = head_parts.next().unwrap_or_default().to_ascii_uppercase();
        let params: Vec<&str> = head_parts.collect();
        match name.as_str() {
            "RRULE" => rules.push(read_rule(values, layout)?),
            "EXRULE" => exclusion_rules.push(read_rule(values, layout)?),
            "EXDATE" => excluded.extend(read_dates(&params, values)?),
            "RDATE" => added.extend(read_dates(&params, values)?),
            // Ignored, as Ical.Net does ("rule: a line that isn't a rule or a date, beside a rule").
            _ => {}
        }
    }

    // What the exclusion rules take out first, so the limit below can allow for it.
    // shortcut: EXRULE starts are kept up to the end of the range, so a SECONDLY one over a long range is slow; cap it
    // if a real calendar has one.
    for rule in &exclusion_rules {
        excluded.extend(rule_starts(rule, layout, window, usize::MAX)?);
    }
    excluded.sort();
    let limit = MAX_OCCURRENCES + excluded.len() + 1;
    let mut starts = added;
    // With no rule, the series' own start is an occurrence too, as Ical.Net has it ("rdate: added dates and no rule").
    if rules.is_empty() {
        starts.push(layout.first);
    }
    for rule in &rules {
        starts.extend(rule_starts(rule, layout, window, limit)?);
    }
    starts.retain(|start| excluded.binary_search(start).is_err());
    starts.sort();
    starts.dedup();
    Ok(starts)
}

fn read_rule(values: &str, layout: &Layout) -> Result<Rule, String> {
    let (mut pattern, mut count, mut until) = (Vec::new(), None, None);
    let (mut sub_daily, mut by_part) = (false, false);
    for part in values.to_ascii_uppercase().split(';') {
        match part.split_once('=') {
            Some(("COUNT", value)) => {
                count = Some(
                    value
                        .parse()
                        .map_err(|_| format!("COUNT={value} isn't a number"))?,
                );
            }
            Some(("UNTIL", value)) => {
                until = Some(
                    read_until(value, layout)
                        .ok_or_else(|| format!("UNTIL={value} isn't a date"))?,
                );
            }
            Some((key, value)) => {
                sub_daily |= key == "FREQ" && matches!(value, "HOURLY" | "MINUTELY" | "SECONDLY");
                by_part |= key.starts_with("BY");
                pattern.push(part.to_owned());
            }
            None => pattern.push(part.to_owned()),
        }
    }
    if count.is_some() && until.is_some() {
        return Err("a rule can't have both COUNT and UNTIL".to_owned());
    }
    let steps = match (sub_daily, by_part) {
        (false, _) => Steps::Days,
        (true, false) => Steps::RealTime,
        (true, true) => Steps::ClockReadings,
    };
    Ok(Rule {
        pattern: format!("RRULE:{}", pattern.join(";")),
        count,
        until,
        steps,
    })
}

/// The starts `rule` gives from `window.0`, up to `window.1` or past `limit` of them.
fn rule_starts(
    rule: &Rule,
    layout: &Layout,
    window: (Timestamp, Timestamp),
    limit: usize,
) -> Result<Vec<Timestamp>, String> {
    let (start, zone) = match rule.steps {
        Steps::RealTime => {
            let first = layout
                .zone
                .to_ambiguous_timestamp(layout.start)
                .compatible()
                .map_err(|e| e.to_string())?;
            (
                first.to_zoned_datetime(TimeZone::UTC).datetime(),
                &TimeZone::UTC,
            )
        }
        Steps::Days | Steps::ClockReadings => (layout.start, &layout.zone),
    };
    let text = format!(
        "DTSTART:{}Z\n{}",
        start.strftime("%Y%m%dT%H%M%S"),
        rule.pattern
    );
    let set: RRuleSet = text.parse().map_err(|e: rrule::RRuleError| e.to_string())?;

    let (mut found, mut given) = (Vec::new(), 0);
    'steps: for step in &set {
        // rrule was given the wall clock written as UTC, so its UTC reading is the wall clock, which in a zone ahead of
        // UTC can run past jiff's last instant while the moment it stands for doesn't. Past the instants jiff can hold,
        // the series ends (docs/RUST-PORT.md, section 8).
        let Ok(wall) = UNIX_EPOCH.checked_add(SignedDuration::from_secs(step.timestamp())) else {
            break;
        };
        if zone.to_ambiguous_timestamp(wall).compatible().is_err() {
            break;
        }
        for instant in instants_of(wall, rule.steps, zone).into_iter().flatten() {
            if rule.count.is_some_and(|count| given >= count)
                || rule.until.is_some_and(|until| instant > until)
            {
                break 'steps;
            }
            given += 1;
            if instant >= window.0 {
                found.push(instant);
            }
            if instant >= window.1 || found.len() > limit {
                break 'steps;
            }
        }
    }
    Ok(found)
}

/// The instants a wall-clock step of a rule stands for; see [`Steps`].
fn instants_of(wall: DateTime, steps: Steps, zone: &TimeZone) -> [Option<Timestamp>; 2] {
    let offset = zone.to_ambiguous_timestamp(wall).offset();
    let at = |offset: jiff::tz::Offset| offset.to_timestamp(wall).ok();
    match (steps, offset) {
        (_, AmbiguousOffset::Unambiguous { offset }) => [at(offset), None],
        (Steps::ClockReadings, AmbiguousOffset::Gap { .. }) => [None, None],
        (Steps::ClockReadings, AmbiguousOffset::Fold { before, after }) => [at(before), at(after)],
        // Skipped: the offset before the change moves it forward by the gap. Repeated: the earlier pass.
        (_, AmbiguousOffset::Gap { before, .. } | AmbiguousOffset::Fold { before, .. }) => {
            [at(before), None]
        }
    }
}

/// An UNTIL value as an instant, as Ical.Net reads it (tests/corpus/recurrence.json, "until: ..."): on an all-day series
/// only its date counts and that day is included; a zoneless time is wall clock in the series' zone, the earlier pass
/// when the clocks repeat it and with the offset that follows the change when they skip it. Past jiff's last instant
/// it ends nothing jiff can hold, so it reads as that instant (docs/RUST-PORT.md, section 8).
fn read_until(value: &str, layout: &Layout) -> Option<Timestamp> {
    let (wall, offset) = if layout.all_day {
        (read_wall_clock(value.get(..8)?)?, Offset::UTC)
    } else {
        let wall = read_wall_clock(value)?;
        if value.ends_with('Z') {
            (wall, Offset::UTC)
        } else {
            let offset = match layout.zone.to_ambiguous_timestamp(wall).offset() {
                AmbiguousOffset::Unambiguous { offset } => offset,
                AmbiguousOffset::Fold { before, .. } => before,
                AmbiguousOffset::Gap { after, .. } => after,
            };
            (wall, offset)
        }
    };
    // A wall clock that reads is never before jiff's first instant, so only the last can be passed.
    Some(offset.to_timestamp(wall).unwrap_or(Timestamp::MAX))
}

/// EXDATE or RDATE values as instants, as Ical.Net reads them: with TZID, wall clock in that zone; a date, midnight
/// UTC (where all-day series are laid out); a zoneless time, UTC. A value that can't be read is left out, and an
/// unknown zone makes the line unreadable (tests/corpus/recurrence.json, "exdate: ...").
fn read_dates(params: &[&str], values: &str) -> Result<Vec<Timestamp>, String> {
    let mut zone = None;
    let mut dates_only = false;
    for param in params {
        match param.split_once('=') {
            Some((key, name)) if key.eq_ignore_ascii_case("TZID") => {
                zone =
                    Some(TimeZone::get(name).map_err(|_| format!("unknown time zone {name:?}"))?);
            }
            Some((key, kind)) if key.eq_ignore_ascii_case("VALUE") => {
                dates_only = kind.eq_ignore_ascii_case("DATE");
            }
            _ => {}
        }
    }
    let dates = values
        .to_ascii_uppercase()
        .split(',')
        .filter_map(|value| {
            let value = value.trim();
            let wall = read_wall_clock(value)?;
            match &zone {
                Some(zone) if !dates_only && value.contains('T') && !value.ends_with('Z') => {
                    zone.to_ambiguous_timestamp(wall).compatible().ok()
                }
                _ => TimeZone::UTC.to_timestamp(wall).ok(),
            }
        })
        .collect();
    Ok(dates)
}

/// "20261102" or "20261102T090000", with or without a trailing Z, as a wall-clock time.
fn read_wall_clock(value: &str) -> Option<DateTime> {
    let value = value.trim_end_matches('Z');
    if value.len() == 8 {
        Date::strptime("%Y%m%d", value)
            .ok()
            .map(|day| day.to_datetime(Time::midnight()))
    } else {
        DateTime::strptime("%Y%m%dT%H%M%S", value).ok()
    }
}

/// `moment` without its fraction of a second, as .NET's text and Ical.Net's `CalDateTime` hold it.
fn whole_seconds(moment: Timestamp) -> Timestamp {
    moment
        .round(
            TimestampRound::new()
                .smallest(Unit::Second)
                .mode(RoundMode::Floor),
        )
        .unwrap_or(moment)
}

const UNIX_EPOCH: DateTime = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);

fn utc_date(moment: Timestamp) -> Date {
    moment.to_zoned_datetime(TimeZone::UTC).date()
}

fn midnight_utc(day: Date) -> Timestamp {
    TimeZone::UTC
        .to_timestamp(day.to_datetime(Time::midnight()))
        .unwrap_or(if day.year() > 0 {
            Timestamp::MAX
        } else {
            Timestamp::MIN
        })
}

/// An event as it actually happens in a range: a one-off event, an unchanged occurrence of a series, or a changed
/// occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventOccurrence<'a> {
    /// The event the details come from: the one-off event, the series, or the changed occurrence.
    pub event: &'a CalendarEvent,
    pub start: EventTime,
    pub end: EventTime,
    /// For occurrences of a series, when the occurrence was scheduled by the rule.
    pub original_start: Option<EventTime>,
}

/// Everything that happens between `from` and `to`, in start order.
///
/// `events` are the cached events for the range, including every changed or cancelled occurrence whose original start
/// is in the range (even if it was moved out of it). `skipped` is told about each series left out because its repeat
/// rule can't be read.
pub fn resolve<'a>(
    events: &'a [CalendarEvent],
    from: Timestamp,
    to: Timestamp,
    mut skipped: impl FnMut(&'a CalendarEvent, &RecurrenceError),
) -> Vec<EventOccurrence<'a>> {
    // Changed and cancelled occurrences by series, then by the occurrence they replace; the first one wins.
    let mut overrides: HashMap<(&str, &str, &str), HashMap<String, &'a CalendarEvent>> =
        HashMap::new();
    for event in events {
        if let (Some(series_id), Some(original)) =
            (&event.recurring_event_id, &event.original_start)
        {
            overrides
                .entry((&event.key.account_id, &event.key.calendar_id, series_id))
                .or_default()
                .entry(original.occurrence_key())
                .or_insert(event);
        }
    }

    let mut result = Vec::new();
    for series in events
        .iter()
        .filter(|e| e.is_series() && e.status != EventStatus::Cancelled)
    {
        let occurrences = match expand(series, from, to) {
            Ok(occurrences) => occurrences,
            Err(error) => {
                // A rule that can't be read mustn't hide every other event.
                skipped(series, &error);
                continue;
            }
        };
        let changed = overrides.get(&(
            series.key.account_id.as_str(),
            series.key.calendar_id.as_str(),
            series.key.event_id.as_str(),
        ));
        for occurrence in occurrences {
            // Replaced or cancelled; a changed occurrence is added below on its own dates.
            if changed.is_some_and(|c| c.contains_key(&occurrence.start.occurrence_key())) {
                continue;
            }
            result.push(EventOccurrence {
                event: series,
                original_start: Some(occurrence.start.clone()),
                start: occurrence.start,
                end: occurrence.end,
            });
        }
    }

    for event in events
        .iter()
        .filter(|e| !e.is_series() && e.status != EventStatus::Cancelled)
    {
        if overlaps(&event.start, &event.end, from, to) {
            result.push(EventOccurrence {
                event,
                start: event.start.clone(),
                end: event.end.clone(),
                original_start: event.original_start.clone(),
            });
        }
    }

    // Stable, as LINQ's OrderBy is, so ties keep the order above.
    result.sort_by(|a, b| {
        (a.start.earliest_utc(), a.end.latest_utc())
            .cmp(&(b.start.earliest_utc(), b.end.latest_utc()))
    });
    result
}

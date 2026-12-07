// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files tests/corpus/reminders-*.json, recorded from the C# `Dayflower.Core.Reminders` by `dayflower-dev
//! record-corpus`: every case must come out the same in Rust, apart from the differences the project owner decided
//! in docs/RUST-PORT.md, section 8, each written out in a `DECIDED` list below.
//!
//! Zone rules come from IANA's data in Rust and from Windows' in C# (decided on 2026-12-07). A case that turns on a
//! zone lists the offsets C# used; a case may differ only where jiff gives one of those another offset, and from 2020
//! on only in the zones where Windows' data is known to be behind. The Rust app's dates end where jiff's do, late on
//! 30 December 9999 (decided the same day): a time C# gives past that is an error in Rust.

mod common;

use std::collections::{HashMap, HashSet};

use common::{at, time};
use dayflower_core::display::duplicate_merger::{MergedOccurrence, merge};
use dayflower_core::model::{
    Attendee, AttendeeResponse, CalendarEvent, EventKey, EventKind, EventPerson, EventStatus,
    Reminder, ReminderMethod, ReminderSettings,
};
use dayflower_core::recurrence::EventOccurrence;
use dayflower_core::reminders::OutOfRange;
use dayflower_core::reminders::invitation_watch::{find_new, is_open, key};
use dayflower_core::reminders::reminder_planner::{PlannedReminder, ReminderKind, due, plan};
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};
use serde_json::{Value, json};

/// A case the project owner decided should differ from the C# output (docs/RUST-PORT.md, section 8).
struct Decided {
    case: &'static str,
    why: Why,
    /// What C# gave when it was decided, as JSON; if that changes, the decision needs a fresh look.
    csharp: &'static str,
    /// What Rust gives instead, written out by hand.
    rust: &'static str,
}

/// Which decision of 2026-12-07 lets a case differ.
#[derive(Clone, Copy)]
enum Why {
    /// Zone rules come from IANA's data, not Windows': jiff gives something the case placed in a zone another offset.
    ZoneData,
    /// The Rust app's dates end where jiff's do: C# gives a time after 22:00 UTC on 30 December 9999.
    PastJiff,
}

const DECIDED_PLAN: &[Decided] = &[
    // IANA's data has British Columbia on summer time from November 2026; Windows' moves it back to -08:00.
    Decided {
        case: "zone data: Vancouver on 2 November 2026",
        why: Why::ZoneData,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"2026-11-03T08:00:00+00:00","fire_at":"2026-11-02T07:00:00+00:00","key":"google:1|primary|day|2026-11-02@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|2026-11-02"}]}"#,
        rust: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"2026-11-03T07:00:00+00:00","fire_at":"2026-11-02T06:00:00+00:00","key":"google:1|primary|day|2026-11-02@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|2026-11-02"}]}"#,
    },
    // The event ends at midnight of 31 December in Warsaw, 23:00 UTC on the 30th.
    Decided {
        case: "range: the last days in Warsaw, ending past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-30T23:00:00+00:00","fire_at":"9999-12-29T22:00:00+00:00","key":"google:1|primary|day|9999-12-30@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-30"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
    // The day starts at noon UTC on 31 December, 12 hours behind.
    Decided {
        case: "range: the last day 12 hours behind UTC, starting past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-31T12:00:00+00:00","fire_at":"9999-12-31T11:00:00+00:00","key":"google:1|primary|day|9999-12-31@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-31"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
    // The day starts at 23:00 UTC on 30 December in Warsaw, past jiff's last moment, though its reminder and its end
    // (which comes before its start) don't. An all-day event that starts past jiff's last moment is the error, as in
    // LocalSpan::of (decided 2026-12-07).
    Decided {
        case: "range: the last day in Warsaw, starting past jiff's last moment, its reminder and end before it",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-29T23:00:00+00:00","fire_at":"9999-12-30T22:00:00+00:00","key":"google:1|primary|day|9999-12-31@60","kind":"Reminder","minutes_before":60,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-31"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
    Decided {
        case: "range: the last day in Warsaw, starting past jiff's last moment, with a timed end before it",
        why: Why::PastJiff,
        csharp: r#"{"error":null,"merged":["0"],"reminders":[{"event_end":"9999-12-30T12:00:00+00:00","fire_at":"9999-12-30T21:00:00+00:00","key":"google:1|primary|day|9999-12-31@120","kind":"Reminder","minutes_before":120,"occurrence":0,"occurrence_key":"google:1|primary|day|9999-12-31"}]}"#,
        rust: r#"{"error":"ArgumentOutOfRangeException","merged":["0"],"reminders":null}"#,
    },
];
const DECIDED_PLAN_COUNT: usize = 5;

const DECIDED_DUE: &[Decided] = &[];
const DECIDED_DUE_COUNT: usize = 0;

const DECIDED_INVITATIONS: &[Decided] = &[
    // A year after noon UTC on 31 December 9998 is noon UTC on 31 December 9999, so the series can't be looked at.
    Decided {
        case: "year: a year from now runs past jiff's last moment",
        why: Why::PastJiff,
        csharp: r#"{"keys":["google:1|me@example.com|weekly","google:1|me@example.com|once"],"open":["true","true"],"steps":[{"announced":[1],"error":null,"known":["google:1|me@example.com|once"],"seeded":["google:1"]},{"announced":[0],"error":null,"known":["google:1|me@example.com|once","google:1|me@example.com|weekly"],"seeded":["google:1"]}]}"#,
        rust: r#"{"keys":["google:1|me@example.com|weekly","google:1|me@example.com|once"],"open":["ArgumentOutOfRangeException","true"],"steps":[{"announced":[1],"error":null,"known":["google:1|me@example.com|once"],"seeded":["google:1"]},{"announced":null,"error":"ArgumentOutOfRangeException","known":["google:1|me@example.com|once"],"seeded":["google:1"]}]}"#,
    },
];
const DECIDED_INVITATIONS_COUNT: usize = 1;

/// Zones whose offsets jiff and Windows' data may give differently from 2020 on (docs/RUST-PORT.md, section 8).
const BEHIND_IN_WINDOWS: [&str; 9] = [
    "America/Vancouver",
    "America/Edmonton",
    "Africa/Casablanca",
    "Asia/Almaty",
    "America/Scoresbysund",
    "Europe/Volgograd",
    "America/Chihuahua",
    // Zones .NET doesn't know, so C# treats them as no zone.
    "Antarctica/Troll",
    "America/Ciudad_Juarez",
];

/// What C# throws, and how Rust's [`OutOfRange`] is written in the comparisons and the `DECIDED` lists.
const THROWN: &str = "ArgumentOutOfRangeException";

fn corpus(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../tests/corpus/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"].as_array().expect("a list of cases").clone()
}

fn text<'v>(value: &'v Value, field: &str) -> &'v str {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
}

fn list(value: &Value) -> &[Value] {
    value
        .as_array()
        .unwrap_or_else(|| panic!("a list: {value}"))
}

fn strings(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect()
}

fn indexes(value: &Value) -> Vec<usize> {
    list(value)
        .iter()
        .map(|i| usize::try_from(i.as_u64().unwrap()).unwrap())
        .collect()
}

/// Whether jiff gives anything the case recorded in a zone another offset than C# used: an instant read in the zone
/// ("...Z"), or a wall-clock time placed in it, the later pass where it happens twice, none where it is skipped.
/// Panics on a difference from 2020 on outside the zones where Windows' data is known to be behind: that is a finding,
/// not a decided difference.
fn zone_data_differs(case: &Value) -> bool {
    let mut differs = false;
    for entry in list(&case["offsets"]) {
        let entry = entry.as_str().unwrap();
        let [zone, when, offset] = entry.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{entry:?} is a zone, a time and an offset");
        };
        let csharp = (offset != "skipped").then(|| {
            let sign = if offset.starts_with('-') { -1 } else { 1 };
            let [hours, minutes, seconds] = offset[1..]
                .split(':')
                .map(|n| n.parse::<i32>().unwrap())
                .collect::<Vec<_>>()[..]
            else {
                panic!("{offset:?} is hours, minutes and seconds");
            };
            sign * (hours * 3600 + minutes * 60 + seconds)
        });
        let tz =
            TimeZone::get(zone).unwrap_or_else(|e| panic!("{zone} is in jiff's database: {e}"));
        let jiff = match when.strip_suffix('Z') {
            Some(_) => {
                // C# can go up to 31 December 9999; jiff's last instant is late on the 30th.
                let instant: Timestamp = when.parse().unwrap_or_else(|e| {
                    assert!(when.starts_with("9999-12-3"), "{when:?} is an instant: {e}");
                    Timestamp::MAX
                });
                Some(tz.to_offset(instant))
            }
            None => {
                let local: DateTime = when.parse().unwrap();
                match tz.to_ambiguous_timestamp(local).offset() {
                    AmbiguousOffset::Unambiguous { offset } => Some(offset),
                    AmbiguousOffset::Fold { after, .. } => Some(after),
                    AmbiguousOffset::Gap { .. } => None,
                }
            }
        };
        if jiff.map(|o| o.seconds()) != csharp {
            let year: i32 = when[..4].parse().unwrap();
            assert!(
                year < 2020 || BEHIND_IN_WINDOWS.contains(&zone),
                "{}: jiff puts {when} in {zone} at {jiff:?} where C# used {offset}; a finding to report",
                text(case, "name")
            );
            differs = true;
        }
    }
    differs
}

/// Whether C#'s output, or an instant C# placed in a zone (such as an all-day start, from the case's offsets), is after
/// jiff's last moment (22:00 UTC on 30 December 9999), so jiff can't read it.
fn past_jiff(case: &Value, want: &Value) -> bool {
    fn times(value: &Value, found: &mut Vec<String>) {
        match value {
            Value::String(s) => found.push(s.clone()),
            Value::Array(items) => items.iter().for_each(|v| times(v, found)),
            Value::Object(fields) => fields.values().for_each(|v| times(v, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    times(want, &mut found);
    // Only instants: a wall-clock time in a zone never reads as one.
    for entry in list(&case["offsets"]) {
        found.extend(
            entry
                .as_str()
                .unwrap()
                .split(' ')
                .nth(1)
                .filter(|when| when.ends_with('Z'))
                .map(str::to_owned),
        );
    }
    found
        .iter()
        .any(|t| t.starts_with("9999-12-3") && t.len() > 10 && t.parse::<Timestamp>().is_err())
}

/// Compares every case's C# output with Rust's, letting only `decided` cases differ, and checks that the file has
/// at least `minimum` cases and there were `expected_decided` decided ones, figures written by hand at each call.
fn compare(
    file: &str,
    minimum: usize,
    decided: &[Decided],
    expected_decided: usize,
    csharp: impl Fn(&Value) -> Value,
    rust: impl Fn(&Value) -> Value,
) {
    let cases = corpus(file);
    assert!(
        cases.len() >= minimum,
        "{file}: only {} cases: was the golden file recorded in full?",
        cases.len()
    );
    let mut differences = Vec::new();
    let mut used = 0;
    for case in &cases {
        let name = text(case, "name");
        let mut want = csharp(case);
        let zone_data = zone_data_differs(case);
        if let Some(decision) = decided.iter().find(|d| d.case == name) {
            assert_eq!(
                want,
                serde_json::from_str::<Value>(decision.csharp).unwrap(),
                "{name}: the C# output changed, so the decision needs a fresh look"
            );
            match decision.why {
                Why::ZoneData => assert!(
                    zone_data,
                    "{name}: decided as zone data, but jiff gives everything the offset C# used"
                ),
                Why::PastJiff => assert!(
                    past_jiff(case, &want),
                    "{name}: decided as past jiff's last moment, but C# gives no time after it"
                ),
            }
            want = serde_json::from_str(decision.rust).unwrap();
            used += 1;
        }
        let got = rust(case);
        if got != want {
            differences.push(format!("{name}\n  C#:   {want}\n  Rust: {got}"));
        }
    }

    eprintln!(
        "{file}: {} cases compared, {} different, {used} decided",
        cases.len(),
        differences.len()
    );
    assert_eq!(
        used, expected_decided,
        "{file}: {used} decided cases, not {expected_decided}"
    );
    assert!(
        differences.is_empty(),
        "{} of {} cases differ:\n{}",
        differences.len(),
        cases.len(),
        differences.join("\n")
    );
}

// ---- Inputs as the golden files write them -------------------------------------------------------------------

fn reminder(text: &str) -> Reminder {
    let (method, minutes) = text.split_once(' ').unwrap();
    Reminder {
        method: match method {
            "Popup" => ReminderMethod::Popup,
            "Email" => ReminderMethod::Email,
            _ => panic!("{method:?} is a reminder method"),
        },
        minutes_before: minutes.parse().unwrap(),
    }
}

/// An event as the recorder's `ReminderCalendarEvent` builds it.
fn event(value: &Value) -> CalendarEvent {
    let zone = value["zone"].as_str();
    let id = text(value, "id");
    CalendarEvent {
        ical_uid: value["uid"].as_str().map(str::to_owned),
        summary: Some(id.to_owned()),
        status: match text(value, "status") {
            "Confirmed" => EventStatus::Confirmed,
            "Tentative" => EventStatus::Tentative,
            "Cancelled" => EventStatus::Cancelled,
            other => panic!("{other:?} is a status"),
        },
        kind: match text(value, "kind") {
            "Default" => EventKind::Default,
            "OutOfOffice" => EventKind::OutOfOffice,
            "FocusTime" => EventKind::FocusTime,
            "WorkingLocation" => EventKind::WorkingLocation,
            "Birthday" => EventKind::Birthday,
            "FromGmail" => EventKind::FromGmail,
            other => panic!("{other:?} is a kind"),
        },
        recurrence: strings(&value["recurrence"]),
        recurring_event_id: value["recurring_event_id"].as_str().map(str::to_owned),
        original_start: value["original_start"].as_str().map(|s| time(s, zone)),
        organizer: value["organizer_is_self"]
            .as_bool()
            .map(|is_self| EventPerson {
                email: Some("organiser@example.com".to_owned()),
                display_name: None,
                is_self,
            }),
        attendees: value["self_response"]
            .as_str()
            .map(|response| Attendee {
                email: Some("me@example.com".to_owned()),
                response: match response {
                    "NeedsAction" => AttendeeResponse::NeedsAction,
                    "Declined" => AttendeeResponse::Declined,
                    "Tentative" => AttendeeResponse::Tentative,
                    "Accepted" => AttendeeResponse::Accepted,
                    other => panic!("{other:?} is a response"),
                },
                is_self: true,
                is_organizer: value["self_is_organizer"].as_bool().unwrap(),
                ..Attendee::default()
            })
            .into_iter()
            .collect(),
        reminders: ReminderSettings {
            use_default: value["use_default"].as_bool().unwrap(),
            overrides: strings(&value["reminders"])
                .iter()
                .map(|r| reminder(r))
                .collect(),
        },
        ..CalendarEvent::new(
            EventKey::new(text(value, "account"), text(value, "calendar"), id),
            time(text(value, "start"), zone),
            time(text(value, "end"), zone),
        )
    }
}

fn events(case: &Value) -> Vec<CalendarEvent> {
    list(&case["events"]).iter().map(event).collect()
}

/// The case's occurrences, each of the event at its index.
fn occurrences<'a>(case: &Value, events: &'a [CalendarEvent]) -> Vec<EventOccurrence<'a>> {
    list(&case["occurrences"])
        .iter()
        .map(|o| {
            let event = &events[usize::try_from(o["event"].as_u64().unwrap()).unwrap()];
            let zone = event.start.zone();
            EventOccurrence {
                event,
                start: time(text(o, "start"), zone),
                end: time(text(o, "end"), zone),
                original_start: o["original_start"].as_str().map(|s| time(s, zone)),
            }
        })
        .collect()
}

/// The occurrences merged with the case's account order (accounts it doesn't list last, as the app has it).
fn merged<'a>(case: &Value, given: &[EventOccurrence<'a>]) -> Vec<MergedOccurrence<'a>> {
    let order = strings(&case["account_order"]);
    merge(given.iter().cloned(), |account| {
        order
            .iter()
            .position(|a| a == account)
            .map_or(i32::MAX, |i| i32::try_from(i).unwrap())
    })
}

/// Each merged occurrence's copies as indexes into the given occurrences, primary first: "0 1".
fn groups(given: &[EventOccurrence<'_>], merged: &[MergedOccurrence<'_>]) -> Value {
    let mut used = vec![false; given.len()];
    let groups: Vec<String> = merged
        .iter()
        .map(|m| {
            m.copies()
                .iter()
                .map(|copy| {
                    let i = (0..given.len())
                        .find(|&i| !used[i] && given[i] == *copy)
                        .expect("every copy was given");
                    used[i] = true;
                    i.to_string()
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect();
    json!(groups)
}

fn planned<'a>(
    case: &Value,
    merged: &'a [MergedOccurrence<'a>],
) -> Result<Vec<PlannedReminder<'a>>, OutOfRange> {
    let defaults: HashMap<(String, String), Vec<Reminder>> = list(&case["defaults"])
        .iter()
        .map(|d| {
            (
                (
                    text(d, "account").to_owned(),
                    text(d, "calendar").to_owned(),
                ),
                strings(&d["reminders"])
                    .iter()
                    .map(|r| reminder(r))
                    .collect(),
            )
        })
        .collect();
    let meetings = strings(&case["meetings"]);
    let zone = text(case, "zone");
    plan(
        merged,
        |account, calendar| {
            defaults
                .get(&(account.to_owned(), calendar.to_owned()))
                .map_or(&[][..], Vec::as_slice)
        },
        |m| meetings.contains(&m.primary().event.key.event_id),
        case["starting_now"].as_bool().unwrap(),
        &TimeZone::get(zone).unwrap_or_else(|e| panic!("{zone} is in jiff's database: {e}")),
    )
}

/// "2026-11-06T08:50:00+01:00", as the recorder writes a moment.
fn moment(time: &ZonedDateTime) -> String {
    time.strftime("%Y-%m-%dT%H:%M:%S%.f%:z").to_string()
}

fn reminder_json(r: &PlannedReminder<'_>, merged: &[MergedOccurrence<'_>]) -> Value {
    json!({
        "occurrence": merged.iter().position(|m| std::ptr::eq(m, r.occurrence)).unwrap(),
        "kind": match r.kind {
            ReminderKind::Reminder => "Reminder",
            ReminderKind::StartingNow => "StartingNow",
        },
        "minutes_before": r.minutes_before,
        "fire_at": moment(&r.fire_at),
        "event_end": moment(&r.event_end),
        "occurrence_key": r.occurrence_key,
        "key": r.key,
    })
}

// ---- The tests -----------------------------------------------------------------------------------------------

#[test]
fn every_plan_matches_csharp() {
    compare(
        "reminders-plan",
        80,
        DECIDED_PLAN,
        DECIDED_PLAN_COUNT,
        |case| json!({"merged": case["merged"], "reminders": case["reminders"], "error": case["error"]}),
        |case| {
            let events = events(case);
            let given = occurrences(case, &events);
            let merged = merged(case, &given);
            let (reminders, error) = match planned(case, &merged) {
                Ok(plan) => (
                    json!(
                        plan.iter()
                            .map(|r| reminder_json(r, &merged))
                            .collect::<Vec<_>>()
                    ),
                    Value::Null,
                ),
                Err(_) => (Value::Null, json!(THROWN)),
            };
            json!({"merged": groups(&given, &merged), "reminders": reminders, "error": error})
        },
    );
}

#[test]
fn every_due_matches_csharp() {
    compare(
        "reminders-due",
        11,
        DECIDED_DUE,
        DECIDED_DUE_COUNT,
        |case| {
            json!(
                list(&case["due"])
                    .iter()
                    .map(|call| call["due"].clone())
                    .collect::<Vec<_>>()
            )
        },
        |case| {
            let events = events(case);
            let given = occurrences(case, &events);
            let merged = merged(case, &given);
            let plan = planned(case, &merged).expect("a due case plans");
            let calls: Vec<Value> = list(&case["due"])
                .iter()
                .map(|call| {
                    let shown: HashSet<String> = strings(&call["shown"]).into_iter().collect();
                    let passed = indexes(&call["plan"]).into_iter().map(|i| &plan[i]);
                    let due = due(passed, &shown, at(text(call, "now")).timestamp());
                    json!(
                        due.iter()
                            .map(|r| plan.iter().position(|p| std::ptr::eq(p, *r)).unwrap())
                            .collect::<Vec<_>>()
                    )
                })
                .collect();
            json!(calls)
        },
    );
}

#[test]
fn every_invitation_check_matches_csharp() {
    compare(
        "reminders-invitations",
        42,
        DECIDED_INVITATIONS,
        DECIDED_INVITATIONS_COUNT,
        |case| {
            let steps: Vec<Value> = list(&case["steps"])
                .iter()
                .map(|s| {
                    json!({"announced": s["announced"], "known": s["known"], "seeded": s["seeded"], "error": s["error"]})
                })
                .collect();
            json!({"keys": case["keys"], "open": case["open"], "steps": steps})
        },
        |case| {
            let events = events(case);
            let now = at(text(case, "now"));
            let open: Vec<&str> = events
                .iter()
                .map(|e| match is_open(e, &now) {
                    Ok(true) => "true",
                    Ok(false) => "false",
                    Err(_) => THROWN,
                })
                .collect();
            let mut known: HashSet<String> = strings(&case["known"]).into_iter().collect();
            let mut seeded: HashSet<String> = strings(&case["seeded"]).into_iter().collect();
            let steps: Vec<Value> = list(&case["steps"])
                .iter()
                .map(|step| {
                    let given = indexes(&step["events"]).into_iter().map(|i| &events[i]);
                    let synced = strings(&step["synced"]);
                    let (announced, error) =
                        match find_new(given, &now, &mut known, &mut seeded, &synced) {
                            Ok(announced) => (
                                json!(
                                    announced
                                        .iter()
                                        .map(|a| events
                                            .iter()
                                            .position(|e| std::ptr::eq(e, *a))
                                            .unwrap())
                                        .collect::<Vec<_>>()
                                ),
                                Value::Null,
                            ),
                            Err(_) => (Value::Null, json!(THROWN)),
                        };
                    let mut known_now: Vec<&String> = known.iter().collect();
                    let mut seeded_now: Vec<&String> = seeded.iter().collect();
                    known_now.sort();
                    seeded_now.sort();
                    json!({"announced": announced, "known": known_now, "seeded": seeded_now, "error": error})
                })
                .collect();
            json!({"keys": events.iter().map(key).collect::<Vec<_>>(), "open": open, "steps": steps})
        },
    );
}

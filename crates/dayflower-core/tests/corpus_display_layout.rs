// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files tests/corpus/display-lanes.json, display-time-grid.json and display-merge.json, recorded from
//! the C# `LaneLayout`, `TimeGridLayout` and `DuplicateMerger` by `dayflower-dev record-corpus`: every case must give
//! the same placements, in the same order, and the same groups of copies.

mod common;

use common::time;
use dayflower_core::display::duplicate_merger::merge;
use dayflower_core::display::lane_layout::{self, DaySpan};
use dayflower_core::display::time_grid_layout::{self, TimeSlot};
use dayflower_core::model::{Attendee, AttendeeResponse, CalendarEvent, EventKey, EventPerson};
use dayflower_core::recurrence::EventOccurrence;
use serde_json::Value;

fn corpus(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../tests/corpus/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"].as_array().expect("a list of cases").clone()
}

fn text<'a>(case: &'a Value, field: &str) -> &'a str {
    case[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {case}"))
}

fn texts<'a>(case: &'a Value, field: &str) -> Vec<&'a str> {
    case[field]
        .as_array()
        .unwrap_or_else(|| panic!("{field} in {case}"))
        .iter()
        .map(|v| v.as_str().expect("text"))
        .collect()
}

/// "1 2 3" as numbers of any kind.
fn numbers<T: std::str::FromStr>(row: &str) -> Vec<T> {
    row.split(' ')
        .map(|n| n.parse().unwrap_or_else(|_| panic!("{row:?}")))
        .collect()
}

fn report(file: &str, cases: usize, differences: &[String]) {
    eprintln!(
        "{file}: {cases} cases compared, {} different",
        differences.len()
    );
    assert!(
        differences.is_empty(),
        "{} of {cases} cases differ:\n{}",
        differences.len(),
        differences.join("\n")
    );
}

#[test]
fn every_recorded_row_of_days_gets_the_same_lanes_as_in_csharp() {
    let cases = corpus("display-lanes");
    assert!(cases.len() >= 30, "only {} cases", cases.len());

    let mut differences = Vec::new();
    for case in &cases {
        let spans: Vec<DaySpan> = texts(case, "spans")
            .into_iter()
            .map(|row| {
                let n: Vec<i32> = numbers(row);
                DaySpan {
                    index: usize::try_from(n[0]).unwrap(),
                    first_day: n[1],
                    last_day: n[2],
                }
            })
            .collect();
        let want = texts(case, "placements");
        let got: Vec<String> = lane_layout::arrange(&spans)
            .iter()
            .map(|p| format!("{} {}", p.index, p.lane))
            .collect();
        if got != want {
            differences.push(format!(
                "{}\n  C#:   {want:?}\n  Rust: {got:?}",
                text(case, "name")
            ));
        }
    }
    report("display-lanes", cases.len(), &differences);
}

#[test]
fn every_recorded_day_of_the_grid_gets_the_same_columns_as_in_csharp() {
    let cases = corpus("display-time-grid");
    assert!(cases.len() >= 42, "only {} cases", cases.len());

    let mut differences = Vec::new();
    for case in &cases {
        // Minutes as .NET's round-trip text: "540", "-0", "NaN", "Infinity".
        let minimum: f64 = text(case, "minimum_minutes").parse().unwrap();
        let slots: Vec<TimeSlot> = texts(case, "slots")
            .into_iter()
            .map(|row| {
                let parts: Vec<&str> = row.split(' ').collect();
                TimeSlot {
                    index: parts[0].parse().unwrap(),
                    start_minutes: parts[1].parse().unwrap(),
                    end_minutes: parts[2].parse().unwrap(),
                }
            })
            .collect();
        let want = texts(case, "placements");
        let got: Vec<String> = time_grid_layout::arrange(&slots, minimum)
            .iter()
            .map(|p| format!("{} {} {}", p.index, p.column, p.columns))
            .collect();
        if got != want {
            differences.push(format!(
                "{}\n  C#:   {want:?}\n  Rust: {got:?}",
                text(case, "name")
            ));
        }
    }
    report("display-time-grid", cases.len(), &differences);
}

fn response(name: &str) -> AttendeeResponse {
    match name {
        "NeedsAction" => AttendeeResponse::NeedsAction,
        "Declined" => AttendeeResponse::Declined,
        "Tentative" => AttendeeResponse::Tentative,
        "Accepted" => AttendeeResponse::Accepted,
        _ => panic!("{name:?} is a response"),
    }
}

/// An event as the recorder built it from one input.
fn event(input: &Value) -> CalendarEvent {
    let account = text(input, "account");
    CalendarEvent {
        ical_uid: input["uid"].as_str().map(str::to_owned),
        summary: Some(text(input, "id").to_owned()),
        organizer: input["organizer_is_self"]
            .as_bool()
            .map(|is_self| EventPerson {
                email: Some("organiser@example.com".to_owned()),
                display_name: None,
                is_self,
            }),
        attendees: input["self_response"]
            .as_str()
            .map(|r| Attendee {
                email: Some(format!("{account}@example.com")),
                response: response(r),
                is_self: true,
                is_organizer: input["self_is_organizer"].as_bool().unwrap(),
                ..Attendee::default()
            })
            .into_iter()
            .collect(),
        ..CalendarEvent::new(
            EventKey::new(account, text(input, "calendar"), text(input, "id")),
            time(text(input, "start"), None),
            time(text(input, "end"), None),
        )
    }
}

#[test]
fn every_recorded_set_of_copies_merges_as_in_csharp() {
    let cases = corpus("display-merge");
    assert!(cases.len() >= 27, "only {} cases", cases.len());

    let mut differences = Vec::new();
    for case in &cases {
        let inputs = case["occurrences"].as_array().unwrap();
        let events: Vec<CalendarEvent> = inputs.iter().map(event).collect();
        let occurrences = events.iter().zip(inputs).map(|(e, input)| EventOccurrence {
            event: e,
            start: e.start.clone(),
            end: e.end.clone(),
            original_start: input["original_start"].as_str().map(|s| time(s, None)),
        });
        let accounts = texts(case, "account_order");
        let order = |account: &str| {
            accounts
                .iter()
                .position(|a| *a == account)
                .map_or(i32::MAX, |i| i32::try_from(i).unwrap())
        };
        let index_of = |o: &EventOccurrence<'_>| {
            events
                .iter()
                .position(|e| std::ptr::eq(e, o.event))
                .unwrap()
        };

        let want = texts(case, "groups");
        let got: Vec<String> = merge(occurrences, order)
            .iter()
            .map(|group| {
                assert_eq!(group.primary(), &group.copies()[0]);
                group
                    .copies()
                    .iter()
                    .map(|o| index_of(o).to_string())
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        if got != want {
            differences.push(format!(
                "{}\n  C#:   {want:?}\n  Rust: {got:?}",
                text(case, "name")
            ));
        }
    }
    report("display-merge", cases.len(), &differences);
}

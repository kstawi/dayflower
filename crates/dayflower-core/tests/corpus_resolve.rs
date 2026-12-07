// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/resolve.json, recorded from the C# `OccurrenceResolver` by
//! `dayflower-dev record-corpus`: every case must resolve to the same occurrences, in the same order, with the same
//! series skipped.

mod common;

use common::time;
use dayflower_core::model::{CalendarEvent, EventKey, EventStatus};
use dayflower_core::recurrence::resolve;
use jiff::Timestamp;
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/resolve.json"
);

/// Each occurrence as (event, start, end, original start), and the series skipped.
type Outcome = (Vec<(String, String, String, Option<String>)>, Vec<String>);

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

fn event(spec: &Value) -> CalendarEvent {
    let zone = spec["time_zone"].as_str();
    let id = text(spec, "id");
    CalendarEvent {
        summary: Some(id.clone()),
        status: match spec["status"].as_str() {
            None | Some("Confirmed") => EventStatus::Confirmed,
            Some("Tentative") => EventStatus::Tentative,
            Some("Cancelled") => EventStatus::Cancelled,
            Some(other) => panic!("status {other}"),
        },
        recurrence: spec["recurrence"]
            .as_array()
            .map(|lines| {
                lines
                    .iter()
                    .map(|l| l.as_str().unwrap().to_owned())
                    .collect()
            })
            .unwrap_or_default(),
        recurring_event_id: spec["recurring_event_id"].as_str().map(str::to_owned),
        original_start: spec["original_start"].as_str().map(|s| time(s, zone)),
        ..CalendarEvent::new(
            EventKey::new("google:corpus", "primary", &id),
            time(&text(spec, "start"), zone),
            time(&text(spec, "end"), zone),
        )
    }
}

fn recorded(case: &Value) -> Outcome {
    let occurrences = case["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            (
                text(o, "id"),
                text(o, "start"),
                text(o, "end"),
                o["original_start"].as_str().map(str::to_owned),
            )
        })
        .collect();
    let skipped = case["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s.as_str().unwrap().to_owned())
        .collect();
    (occurrences, skipped)
}

fn rust(case: &Value) -> Outcome {
    let events: Vec<CalendarEvent> = case["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(event)
        .collect();
    let from: Timestamp = text(case, "from").parse().unwrap();
    let to: Timestamp = text(case, "to").parse().unwrap();
    let mut skipped = Vec::new();
    let occurrences = resolve(&events, from, to, |e, _| {
        skipped.push(e.key.event_id.clone())
    })
    .into_iter()
    .map(|o| {
        (
            o.event.key.event_id.clone(),
            o.start.to_string(),
            o.end.to_string(),
            o.original_start.map(|s| s.to_string()),
        )
    })
    .collect();
    (occurrences, skipped)
}

#[test]
fn every_recorded_case_resolves_as_in_csharp() {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases");
    assert!(
        cases.len() >= 11,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in cases {
        let (want, got) = (recorded(case), rust(case));
        if got != want {
            differences.push(format!(
                "{}\n  C#:   {want:?}\n  Rust: {got:?}",
                text(case, "name")
            ));
        }
    }

    eprintln!(
        "resolve: {} cases compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(
        differences.is_empty(),
        "{} of {} cases differ:\n{}",
        differences.len(),
        cases.len(),
        differences.join("\n")
    );
}

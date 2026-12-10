// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Every HTTP exchange the C# provider had with a scripted Google (`tests/corpus/google-http.json`, recorded by
//! `tools/Dayflower.DevTool/CorpusGoogle.cs`), replayed through the Rust connection: the same requests (method,
//! address, token, content type and body, word for word), the same waits between retries, and the same result or
//! error.

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{
    Clock, FakeHttp, body_text, cases, edit_of, environment, moment_of, s, same_error, same_waits,
    scope_of, show_calendar, show_change, show_event, target_of, utc_text,
};
use dayflower_core::editing::Rsvp;
use dayflower_core::model::{AttendeeResponse, CalendarEvent};
use dayflower_core::providers::{
    CalendarConnection, CalendarProvider, CancellationToken, EventChange, ProviderError,
};
use dayflower_google::{GoogleCalendarProvider, GoogleOAuthSettings};
use jiff::Timestamp;
use serde_json::{Value, json};

/// Where C# reads what Google never sends and Rust refuses it (decided 2026-12-09): a removed calendar without an ID
/// (C# keeps a null one), a `null` access token (C# sends a bare "Bearer"), another guest with a property twice (C#
/// sends it back as it came), and answers labelled in ways Rust doesn't read: a `Content-Type` .NET can't parse (it
/// reads such an answer as unlabelled) and another name for UTF-8. Rust may only fail there; its requests and waits
/// until then are C#'s.
const REFUSED: [&str; 5] = [
    "calendar list: a removed entry without an ID",
    "token: an access token that is null",
    "respond: another guest with a property twice",
    "events: a label with a semicolon at its end",
    "events: a label .NET reads as UTF-8 by another name",
];

fn changes(list: &[EventChange]) -> Value {
    list.iter().map(show_change).collect()
}

fn events(list: &[CalendarEvent]) -> Value {
    list.iter().map(show_event).collect()
}

fn at(value: &Value) -> Timestamp {
    moment_of(s(value)).timestamp()
}

/// One recorded call on the connection, its result shown as the recorder shows C#'s.
fn run(
    c: &dyn CalendarConnection,
    op: &Value,
    parse: &dyn Fn(&str) -> Result<CalendarEvent, ProviderError>,
) -> Result<Value, ProviderError> {
    let cancel = CancellationToken::new();
    let calendar = || s(&op["calendar"]);
    let notify = || op["notify"].as_bool().unwrap();
    Ok(match s(&op["op"]) {
        "calendar_changes" => {
            let ch = c.calendar_changes(op["token"].as_str(), &cancel)?;
            json!({
                "full": ch.is_full_sync,
                "changed": ch.changed.iter().map(show_calendar).collect::<Vec<_>>(),
                "removed": ch.removed_ids,
                "token": ch.next_sync_token,
            })
        }
        "event_changes" => {
            let ch = c.event_changes(calendar(), op["token"].as_str(), &cancel)?;
            json!({ "full": ch.is_full_sync, "changes": changes(&ch.changes), "token": ch.next_sync_token })
        }
        "occurrences" => events(&c.occurrences(
            calendar(),
            s(&op["series"]),
            at(&op["from"]),
            at(&op["to"]),
            &cancel,
        )?),
        "expanded" => {
            events(&c.expanded_events(calendar(), at(&op["from"]), at(&op["to"]), &cancel)?)
        }
        "revoke" => {
            c.revoke(&cancel)?;
            json!("done")
        }
        "create" => {
            changes(&c.create_event(calendar(), &edit_of(&op["edit"]), notify(), &cancel)?)
        }
        "update" => changes(&c.update_event(
            &target_of(&op["target"], parse),
            &edit_of(&op["edit"]),
            scope_of(&op["scope"]),
            notify(),
            &cancel,
        )?),
        "delete" => changes(&c.delete_event(
            &target_of(&op["target"], parse),
            scope_of(&op["scope"]),
            notify(),
            &cancel,
        )?),
        "respond" => {
            let response = [
                AttendeeResponse::NeedsAction,
                AttendeeResponse::Declined,
                AttendeeResponse::Tentative,
                AttendeeResponse::Accepted,
            ]
            .into_iter()
            .find(|r| format!("{r:?}") == s(&op["response"]))
            .unwrap();
            let rsvp = Rsvp {
                response,
                comment: op["comment"].as_str().map(str::to_owned),
            };
            changes(&c.respond(
                &target_of(&op["target"], parse),
                &rsvp,
                scope_of(&op["scope"]),
                &cancel,
            )?)
        }
        "free_busy" => {
            let emails: Vec<String> = op["emails"]
                .as_array()
                .unwrap()
                .iter()
                .map(|e| s(e).to_owned())
                .collect();
            let answer = c.free_busy(&emails, at(&op["from"]), at(&op["to"]), &cancel)?;
            answer
                .iter()
                .map(|(email, fb)| {
                    json!({
                        "email": email,
                        "busy": fb.busy.iter().map(|(start, end)| json!([utc_text(*start), utc_text(*end)])).collect::<Vec<_>>(),
                        "unknown": fb.is_unknown,
                    })
                })
                .collect()
        }
        other => panic!("unknown op {other}"),
    })
}

#[test]
fn every_recorded_exchange_goes_as_in_csharp() {
    let (mut compared, mut steps) = (0, 0);
    let mut decided = Vec::new();
    let mut differences = Vec::new();
    for case in cases("google-http.json") {
        compared += 1;
        let name = s(&case["name"]);
        let http = Arc::new(FakeHttp::new(case["script"].as_array().unwrap()));
        let clock = Clock::new();
        let waits: Arc<Mutex<Vec<Duration>>> = Arc::new(Mutex::new(Vec::new()));
        let provider = GoogleCalendarProvider::new(
            Some(GoogleOAuthSettings {
                client_id: "client-id".to_owned(),
                client_secret: "client-secret".to_owned(),
            }),
            environment(
                http.clone(),
                clock.clone(),
                waits.clone(),
                Arc::new(|_: &str| Ok(())),
            ),
        );
        let connection = provider.connect("google:1", "refresh-1");
        let parse = |payload: &str| provider.parse_event("google:1", "me@example.com", payload);

        for (index, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let op = &step["op"];
            if op["op"] == "advance" {
                clock.advance(op["seconds"].as_i64().unwrap());
                continue;
            }
            steps += 1;
            let (requests_before, waits_before) = (
                http.requests.lock().unwrap().len(),
                waits.lock().unwrap().len(),
            );
            let outcome = run(&*connection, op, &parse);

            let same = match (&outcome, step.get("throws")) {
                (Ok(result), None) => *result == step["result"],
                (Err(error), Some(thrown)) => same_error(thrown, error),
                (Err(ProviderError::Other(_)), None) if REFUSED.contains(&name) => {
                    let sent = http.requests.lock().unwrap()[requests_before..].to_vec();
                    let csharp = step["requests"].as_array().unwrap();
                    if sent.len() > csharp.len()
                        || sent.iter().zip(csharp).any(|(r, c)| {
                            let mut r = r.clone();
                            if let Some(body) = r["body"].as_str() {
                                r["body"] = json!(body_text(body));
                            }
                            r != *c
                        })
                    {
                        differences.push(format!(
                            "{name}, step {index}: requests before the refusal differ"
                        ));
                    }
                    let waited = waits.lock().unwrap()[waits_before..].to_vec();
                    let csharp_waits = step["waits"].as_array().unwrap();
                    if waited.len() > csharp_waits.len()
                        || !same_waits(&json!(csharp_waits[..waited.len()]), &waited)
                    {
                        differences.push(format!(
                            "{name}, step {index}: waits before the refusal differ"
                        ));
                    }
                    decided.push(name.to_owned());
                    continue;
                }
                _ => false,
            };
            if !same {
                differences.push(format!(
                    "{name}, step {index}\n  C#:   {step}\n  Rust: {outcome:?}"
                ));
            }

            let requests: Vec<Value> = http.requests.lock().unwrap()[requests_before..]
                .iter()
                .cloned()
                .map(|mut r| {
                    if let Some(body) = r["body"].as_str() {
                        r["body"] = json!(body_text(body));
                    }
                    r
                })
                .collect();
            if json!(requests) != step["requests"] {
                differences.push(format!(
                    "{name}, step {index}: the requests differ\n  C#:   {}\n  Rust: {}",
                    step["requests"],
                    json!(requests)
                ));
            }
            let waits = waits.lock().unwrap()[waits_before..].to_vec();
            if !same_waits(&step["waits"], &waits) {
                differences.push(format!(
                    "{name}, step {index}: waits {waits:?}, C# {}",
                    step["waits"]
                ));
            }
        }
    }
    println!(
        "google-http: {compared} conversations ({steps} calls) compared, {} different, {} decided",
        differences.len(),
        decided.len()
    );
    assert!(compared >= 110, "only {compared} conversations");
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    decided.sort_unstable();
    let mut refused = REFUSED.to_vec();
    refused.sort_unstable();
    assert_eq!(decided, refused, "each decided case is used, once");
}

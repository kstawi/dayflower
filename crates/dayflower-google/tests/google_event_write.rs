// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `GoogleEventWriteTests` that go through a connection, ported one to one. Those of the instance IDs and of the
//! writer alone are unit tests in `src/connection.rs` and `src/writer.rs`; the mapper's one is in
//! `google_event_mapper.rs`.

mod common;

use std::sync::Arc;

use common::{FakeHttp, TOKEN, TOKEN_URL, api_requests, moment_of, provider, s};
use dayflower_core::editing::{EditScope, EventEdit, EventTarget, GuestEdit, Rsvp};
use dayflower_core::model::{AttendeeResponse, CalendarEvent, EventStatus, EventTime};
use dayflower_core::providers::{
    CalendarConnection, CalendarProvider, CancellationToken, ProviderError,
};
use serde_json::Value;

const CALENDAR: &str = "me@example.com";
const WARSAW: &str = "Europe/Warsaw";

/// A weekly half-hour meeting on Thursdays at 9:00 Warsaw time, ten times from 5 November 2026.
const SERIES: &str = r#"
    {"kind":"calendar#event","etag":"\"1\"","id":"series","status":"confirmed","htmlLink":"https://www.google.com/calendar/event?eid=x",
     "summary":"Weekly sync","iCalUID":"series@google.com","sequence":0,
     "creator":{"email":"me@example.com","self":true},"organizer":{"email":"me@example.com","self":true},
     "start":{"dateTime":"2026-11-05T09:00:00+01:00","timeZone":"Europe/Warsaw"},
     "end":{"dateTime":"2026-11-05T09:30:00+01:00","timeZone":"Europe/Warsaw"},
     "recurrence":["RRULE:FREQ=WEEKLY;COUNT=10"],
     "attendees":[{"email":"me@example.com","self":true,"organizer":true,"responseStatus":"accepted"},
                  {"email":"anna@example.com","responseStatus":"accepted"}],
     "reminders":{"useDefault":true}}
    "#;

const ONE_OFF: &str = r#"
    {"id":"lunch","status":"confirmed","summary":"Lunch","organizer":{"email":"me@example.com","self":true},
     "start":{"dateTime":"2026-11-10T12:00:00+01:00","timeZone":"Europe/Warsaw"},
     "end":{"dateTime":"2026-11-10T13:00:00+01:00","timeZone":"Europe/Warsaw"},
     "attendees":[{"email":"me@example.com","self":true,"organizer":true,"responseStatus":"accepted"},
                  {"email":"anna@example.com","responseStatus":"accepted","comment":"Yum"},
                  {"email":"bob@example.com","responseStatus":"declined"},
                  {"email":"room@resource.calendar.google.com","resource":true,"responseStatus":"accepted"}]}
    "#;

struct Test {
    http: Arc<FakeHttp>,
    provider: dayflower_google::GoogleCalendarProvider,
}

impl Test {
    fn new() -> Self {
        let http = Arc::new(FakeHttp::default());
        http.on(TOKEN_URL, 200, TOKEN);
        let provider = provider(&http);
        Self { http, provider }
    }

    fn on(&self, fragment: &str, status: u16, body: &str) -> &Self {
        self.http.on(fragment, status, body);
        self
    }

    fn connect(&self) -> Box<dyn CalendarConnection> {
        self.provider.connect("google:1", "refresh-1")
    }

    fn parse(&self, payload: &str) -> CalendarEvent {
        self.provider
            .parse_event("google:1", CALENDAR, payload)
            .unwrap()
    }

    fn requests(&self) -> Vec<Value> {
        api_requests(&self.http)
    }

    fn only(&self, method: &str) -> Value {
        let found: Vec<Value> = self
            .requests()
            .into_iter()
            .filter(|r| r["method"] == method)
            .collect();
        assert_eq!(found.len(), 1, "{method} requests: {found:?}");
        found[0].clone()
    }

    /// The series' third occurrence, on 19 November.
    fn third_occurrence(&self) -> EventTarget {
        EventTarget {
            event: self.parse(SERIES),
            original_start: Some(at("2026-11-19T09:00:00+01:00")),
            occurrence_start: at("2026-11-19T09:00:00+01:00"),
            occurrence_end: at("2026-11-19T09:30:00+01:00"),
        }
    }
}

fn at(iso: &str) -> EventTime {
    EventTime::at(moment_of(iso), Some(WARSAW))
}

fn body(request: &Value) -> Value {
    serde_json::from_str(s(&request["body"])).unwrap()
}

fn echo(id: &str, summary: &str) -> String {
    format!(
        r#"{{"id":"{id}","status":"confirmed","summary":"{summary}","start":{{"dateTime":"2026-11-19T09:00:00+01:00"}},"end":{{"dateTime":"2026-11-19T09:30:00+01:00"}}}}"#
    )
}

fn none() -> CancellationToken {
    CancellationToken::new()
}

#[test]
fn create_posts_the_event_and_asks_for_a_meet_link() {
    let t = Test::new();
    t.on("/events?sendUpdates", 200, &echo("new-id", "Planning"));
    let edit = EventEdit {
        summary: Some("Planning".to_owned()),
        start: Some(at("2026-11-20T15:00:00+01:00")),
        end: Some(at("2026-11-20T16:00:00+01:00")),
        guests: Some(vec![
            GuestEdit {
                email: "anna@example.com".to_owned(),
                is_optional: false,
            },
            GuestEdit {
                email: "bob@example.com".to_owned(),
                is_optional: true,
            },
        ]),
        meet: Some(true),
        ..EventEdit::default()
    };

    let changes = t
        .connect()
        .create_event(CALENDAR, &edit, true, &none())
        .unwrap();

    let requests = t.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "POST");
    assert!(
        s(&requests[0]["url"])
            .ends_with("calendars/me%40example.com/events?sendUpdates=all&conferenceDataVersion=1")
    );
    let body = body(&requests[0]);
    assert_eq!(body["summary"], "Planning");
    assert_eq!(body["start"]["dateTime"], "2026-11-20T15:00:00+01:00");
    assert_eq!(body["start"]["timeZone"], WARSAW);
    assert_eq!(
        body["conferenceData"]["createRequest"]["conferenceSolutionKey"]["type"],
        "hangoutsMeet"
    );
    let emails: Vec<&str> = body["attendees"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| s(&a["email"]))
        .collect();
    assert_eq!(emails, ["anna@example.com", "bob@example.com"]);
    assert_eq!(body["attendees"][1]["optional"], true);
    assert_eq!(changes.len(), 1);
    assert_eq!(
        changes[0].update.as_ref().unwrap().event.summary.as_deref(),
        Some("Planning")
    );
}

#[test]
fn patch_sends_only_what_changed() {
    let t = Test::new();
    t.on("events/lunch?", 200, &echo("lunch", "Late lunch"));
    let target = EventTarget {
        event: t.parse(ONE_OFF),
        original_start: None,
        occurrence_start: at("2026-11-10T12:00:00+01:00"),
        occurrence_end: at("2026-11-10T13:00:00+01:00"),
    };
    let edit = EventEdit {
        summary: Some("Late lunch".to_owned()),
        ..EventEdit::default()
    };

    let changes = t
        .connect()
        .update_event(&target, &edit, EditScope::ThisEvent, false, &none())
        .unwrap();

    let request = t.requests().into_iter().next().unwrap();
    assert_eq!(t.requests().len(), 1);
    assert_eq!(request["method"], "PATCH");
    assert!(s(&request["url"]).contains("events/lunch?sendUpdates=none"));
    assert_eq!(request["body"], r#"{"summary":"Late lunch"}"#);
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].event_id, "lunch");
}

#[test]
fn changing_guests_keeps_answers_the_user_and_rooms() {
    let t = Test::new();
    t.on("events/lunch?", 200, &echo("lunch", "Saved"))
        .on("events/lunch", 200, ONE_OFF);
    let target = EventTarget {
        event: t.parse(ONE_OFF),
        original_start: None,
        occurrence_start: at("2026-11-10T12:00:00+01:00"),
        occurrence_end: at("2026-11-10T13:00:00+01:00"),
    };
    let edit = EventEdit {
        guests: Some(vec![
            GuestEdit {
                email: "anna@example.com".to_owned(),
                is_optional: false,
            },
            GuestEdit {
                email: "carol@example.com".to_owned(),
                is_optional: true,
            },
        ]),
        ..EventEdit::default()
    };

    t.connect()
        .update_event(&target, &edit, EditScope::ThisEvent, true, &none())
        .unwrap();

    let attendees = body(&t.only("PATCH"))["attendees"].clone();
    let emails: Vec<&str> = attendees
        .as_array()
        .unwrap()
        .iter()
        .map(|a| s(&a["email"]))
        .collect();
    assert_eq!(
        emails,
        [
            "me@example.com",
            "room@resource.calendar.google.com",
            "anna@example.com",
            "carol@example.com"
        ]
    );
    assert_eq!(attendees[2]["responseStatus"], "accepted");
    assert_eq!(attendees[2]["comment"], "Yum");
    assert_eq!(attendees[3]["optional"], true);
}

#[test]
fn this_event_patches_the_occurrence() {
    let t = Test::new();
    t.on(
        "events/series_20261119T080000Z?",
        200,
        &echo("series_20261119T080000Z", "Saved"),
    );
    let edit = EventEdit {
        summary: Some("Just this one".to_owned()),
        ..EventEdit::default()
    };

    t.connect()
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::ThisEvent,
            true,
            &none(),
        )
        .unwrap();

    let requests = t.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "PATCH");
    assert!(s(&requests[0]["url"]).contains("events/series_20261119T080000Z?sendUpdates=all"));
}

#[test]
fn moving_all_events_shifts_the_series_by_as_much() {
    let t = Test::new();
    t.on("events/series?", 200, &echo("series", "Saved"))
        .on("events/series", 200, SERIES);
    let edit = EventEdit {
        start: Some(at("2026-11-20T10:00:00+01:00")),
        end: Some(at("2026-11-20T11:00:00+01:00")),
        ..EventEdit::default()
    };

    t.connect()
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::AllEvents,
            true,
            &none(),
        )
        .unwrap();

    let patch = t.only("PATCH");
    assert!(s(&patch["url"]).contains("events/series?"));
    let body = body(&patch);
    assert_eq!(body["start"]["dateTime"], "2026-11-06T10:00:00+01:00");
    assert_eq!(body["end"]["dateTime"], "2026-11-06T11:00:00+01:00");
    assert_eq!(body["start"]["timeZone"], WARSAW);
}

#[test]
fn this_and_following_ends_the_series_and_starts_a_new_one() {
    let t = Test::new();
    t.on("events/series?", 200, &echo("series", "Saved"))
        .on("events/series", 200, SERIES)
        .on("/events?sendUpdates", 200, &echo("continuation", "Renamed"));
    let edit = EventEdit {
        summary: Some("Renamed".to_owned()),
        ..EventEdit::default()
    };

    let changes = t
        .connect()
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::ThisAndFollowing,
            true,
            &none(),
        )
        .unwrap();

    assert_eq!(
        t.only("PATCH")["body"],
        r#"{"recurrence":["RRULE:FREQ=WEEKLY;UNTIL=20261119T075959Z"]}"#
    );
    let body = body(&t.only("POST"));
    assert_eq!(body["summary"], "Renamed");
    assert_eq!(body["start"]["dateTime"], "2026-11-19T09:00:00+01:00");
    assert_eq!(body["end"]["dateTime"], "2026-11-19T09:30:00+01:00");
    assert_eq!(body["start"]["timeZone"], WARSAW);
    assert_eq!(body["recurrence"][0], "RRULE:FREQ=WEEKLY;COUNT=8");
    assert_eq!(body["attendees"].as_array().unwrap().len(), 2);
    for field in [
        "id",
        "etag",
        "iCalUID",
        "htmlLink",
        "organizer",
        "creator",
        "sequence",
    ] {
        assert!(body.get(field).is_none(), "{field}");
    }

    let ids: Vec<&str> = changes.iter().map(|c| c.event_id.as_str()).collect();
    assert_eq!(ids, ["series", "continuation"]);
    // The continuation exists before the series is shortened, so a failure in between can't lose occurrences.
    let methods: Vec<String> = t
        .requests()
        .iter()
        .map(|r| s(&r["method"]).to_owned())
        .collect();
    assert_eq!(methods, ["GET", "POST", "PATCH"]);
}

#[test]
fn this_and_following_leaves_the_series_alone_when_the_new_one_fails() {
    let t = Test::new();
    t.on("events/series?", 200, &echo("series", "Saved"))
        .on("events/series", 200, SERIES)
        .on(
            "/events?sendUpdates",
            400,
            r#"{"error":{"code":400,"message":"Invalid"}}"#,
        );
    let edit = EventEdit {
        summary: Some("Renamed".to_owned()),
        ..EventEdit::default()
    };

    let error = t
        .connect()
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::ThisAndFollowing,
            true,
            &none(),
        )
        .unwrap_err();

    assert!(matches!(error, ProviderError::Refused { .. }), "{error:?}");
    assert!(t.requests().iter().all(|r| r["method"] != "PATCH"));
}

#[test]
fn this_and_following_removes_the_new_series_when_ending_the_old_one_fails() {
    let t = Test::new();
    t.on(
        "events/series?",
        403,
        r#"{"error":{"code":403,"message":"Forbidden"}}"#,
    )
    .on("events/series", 200, SERIES)
    .on("/events?sendUpdates", 200, &echo("continuation", "Renamed"))
    .on("events/continuation?", 204, "");
    let edit = EventEdit {
        summary: Some("Renamed".to_owned()),
        ..EventEdit::default()
    };

    let error = t
        .connect()
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::ThisAndFollowing,
            true,
            &none(),
        )
        .unwrap_err();

    assert!(
        matches!(error, ProviderError::Refused { status: 403, .. }),
        "{error:?}"
    );
    assert!(s(&t.only("DELETE")["url"]).ends_with("events/continuation?sendUpdates=all"));
}

#[test]
fn this_and_following_keeps_the_new_series_when_ending_the_old_one_may_have_worked() {
    // A server error leaves it unknown whether the series was shortened; removing the new one could lose occurrences.
    let t = Test::new();
    t.on(
        "events/series?",
        500,
        r#"{"error":{"code":500,"message":"Backend error"}}"#,
    )
    .on("events/series", 200, SERIES)
    .on("/events?sendUpdates", 200, &echo("continuation", "Renamed"))
    .on("events/continuation?", 204, "");
    let edit = EventEdit {
        summary: Some("Renamed".to_owned()),
        ..EventEdit::default()
    };

    let error = t
        .connect()
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::ThisAndFollowing,
            true,
            &none(),
        )
        .unwrap_err();

    assert!(matches!(error, ProviderError::Refused { .. }), "{error:?}");
    assert!(t.requests().iter().all(|r| r["method"] != "DELETE"));
}

#[test]
fn this_and_following_from_a_moved_occurrence_continues_from_its_slot() {
    let t = Test::new();
    t.on("events/series?", 200, &echo("series", "Saved"))
        .on("events/series", 200, SERIES)
        .on("/events?sendUpdates", 200, &echo("continuation", "Saved"));
    let moved = t.parse(
        r#"
        {"id":"series_20261119T080000Z","status":"confirmed","recurringEventId":"series",
         "originalStartTime":{"dateTime":"2026-11-19T09:00:00+01:00","timeZone":"Europe/Warsaw"},
         "start":{"dateTime":"2026-11-19T14:00:00+01:00","timeZone":"Europe/Warsaw"},
         "end":{"dateTime":"2026-11-19T14:30:00+01:00","timeZone":"Europe/Warsaw"}}
        "#,
    );
    let target = EventTarget {
        original_start: moved.original_start.clone(),
        occurrence_start: moved.start.clone(),
        occurrence_end: moved.end.clone(),
        event: moved,
    };
    let edit = EventEdit {
        location: Some("Room 2".to_owned()),
        ..EventEdit::default()
    };

    t.connect()
        .update_event(&target, &edit, EditScope::ThisAndFollowing, false, &none())
        .unwrap();

    let body = body(&t.only("POST"));
    assert_eq!(body["start"]["dateTime"], "2026-11-19T09:00:00+01:00");
    assert_eq!(body["location"], "Room 2");
}

#[test]
fn deleting_an_occurrence_leaves_a_cancelled_exception() {
    let t = Test::new();
    t.on("events/series_20261119T080000Z?", 204, "");

    let changes = t
        .connect()
        .delete_event(&t.third_occurrence(), EditScope::ThisEvent, true, &none())
        .unwrap();

    let requests = t.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "DELETE");
    assert!(s(&requests[0]["url"]).ends_with("events/series_20261119T080000Z?sendUpdates=all"));
    assert_eq!(changes.len(), 1);
    assert!(!changes[0].is_removed());
    let event = &changes[0].update.as_ref().unwrap().event;
    assert_eq!(event.status, EventStatus::Cancelled);
    assert_eq!(event.recurring_event_id.as_deref(), Some("series"));
    assert_eq!(
        event.original_start.as_ref().unwrap().occurrence_key(),
        at("2026-11-19T09:00:00+01:00").occurrence_key()
    );
}

#[test]
fn deleting_all_events_deletes_the_series() {
    let t = Test::new();
    t.on("events/series?", 204, "")
        .on("events/series", 200, SERIES);

    let changes = t
        .connect()
        .delete_event(&t.third_occurrence(), EditScope::AllEvents, false, &none())
        .unwrap();

    assert!(s(&t.only("DELETE")["url"]).ends_with("events/series?sendUpdates=none"));
    assert!(changes.len() == 1 && changes[0].is_removed());
}

#[test]
fn deleting_this_and_following_ends_the_series_early() {
    let t = Test::new();
    t.on("events/series?", 200, &echo("series", "Saved"))
        .on("events/series", 200, SERIES);

    t.connect()
        .delete_event(
            &t.third_occurrence(),
            EditScope::ThisAndFollowing,
            true,
            &none(),
        )
        .unwrap();

    assert_eq!(
        t.only("PATCH")["body"],
        r#"{"recurrence":["RRULE:FREQ=WEEKLY;UNTIL=20261119T075959Z"]}"#
    );
    assert!(t.requests().iter().all(|r| r["method"] != "DELETE"));
}

#[test]
fn answering_changes_only_the_users_own_answer() {
    const INVITATION: &str = r#"
        {"id":"invite","status":"confirmed","organizer":{"email":"boss@example.com"},
         "start":{"dateTime":"2026-11-10T12:00:00+01:00"},"end":{"dateTime":"2026-11-10T13:00:00+01:00"},
         "attendees":[{"email":"boss@example.com","organizer":true,"responseStatus":"accepted"},
                      {"email":"me@example.com","self":true,"responseStatus":"needsAction"},
                      {"email":"anna@example.com","responseStatus":"tentative","comment":"Maybe"}]}
        "#;
    let t = Test::new();
    t.on("events/invite?", 200, &echo("invite", "Saved"))
        .on("events/invite", 200, INVITATION);
    let target = EventTarget {
        event: t.parse(INVITATION),
        original_start: None,
        occurrence_start: EventTime::at(moment_of("2026-11-10T12:00:00+01:00"), None),
        occurrence_end: EventTime::at(moment_of("2026-11-10T13:00:00+01:00"), None),
    };
    let rsvp = Rsvp {
        response: AttendeeResponse::Accepted,
        comment: Some("See you there".to_owned()),
    };

    t.connect()
        .respond(&target, &rsvp, EditScope::ThisEvent, &none())
        .unwrap();

    let patch = t.only("PATCH");
    assert!(s(&patch["url"]).ends_with("events/invite?sendUpdates=all"));
    let attendees = body(&patch)["attendees"].clone();
    assert_eq!(attendees.as_array().unwrap().len(), 3);
    assert_eq!(attendees[1]["responseStatus"], "accepted");
    assert_eq!(attendees[1]["comment"], "See you there");
    assert_eq!(attendees[2]["responseStatus"], "tentative");
    assert_eq!(attendees[2]["comment"], "Maybe");
}

#[test]
fn answering_all_events_answers_the_series() {
    let t = Test::new();
    t.on("events/series?", 200, &echo("series", "Saved"))
        .on("events/series", 200, SERIES);
    let rsvp = Rsvp {
        response: AttendeeResponse::Declined,
        comment: None,
    };

    t.connect()
        .respond(&t.third_occurrence(), &rsvp, EditScope::AllEvents, &none())
        .unwrap();

    assert!(s(&t.only("PATCH")["url"]).contains("events/series?"));
}

#[test]
fn free_busy_reads_busy_times_and_hidden_calendars() {
    let t = Test::new();
    t.on(
        "freeBusy",
        200,
        r#"
        {"kind":"calendar#freeBusy","calendars":{
          "anna@example.com":{"busy":[{"start":"2026-11-10T08:00:00Z","end":"2026-11-10T09:00:00Z"}]},
          "stranger@other.com":{"errors":[{"domain":"global","reason":"notFound"}],"busy":[]}}}
        "#,
    );
    let emails = [
        "anna@example.com".to_owned(),
        "stranger@other.com".to_owned(),
    ];

    let result = t
        .connect()
        .free_busy(
            &emails,
            "2026-11-10T00:00:00Z".parse().unwrap(),
            "2026-11-11T00:00:00Z".parse().unwrap(),
            &none(),
        )
        .unwrap();

    let requests = t.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["method"], "POST");
    assert_eq!(body(&requests[0])["timeMin"], "2026-11-10T00:00:00Z");
    assert_eq!(body(&requests[0])["items"].as_array().unwrap().len(), 2);
    // Looked up ignoring case, as C#'s dictionary was.
    let find = |email: &str| {
        &result
            .iter()
            .find(|(known, _)| dayflower_core::text::equals_ignoring_case(known, email))
            .unwrap()
            .1
    };
    let anna = find("ANNA@example.com");
    assert!(!anna.is_unknown);
    assert_eq!(anna.busy.len(), 1);
    assert_eq!(anna.busy[0].0, "2026-11-10T08:00:00Z".parse().unwrap());
    assert!(find("stranger@other.com").is_unknown);
}

#[test]
fn a_failed_create_is_not_repeated_but_a_failed_patch_is() {
    const UNAVAILABLE: &str =
        r#"{"error":{"code":503,"message":"Backend Error","errors":[{"reason":"backendError"}]}}"#;
    let t = Test::new();
    t.on("/events?sendUpdates", 503, UNAVAILABLE)
        .on("events/lunch?", 503, UNAVAILABLE)
        .on("events/lunch?", 200, &echo("lunch", "Saved"));
    let connection = t.connect();
    let edit = EventEdit {
        summary: Some("x".to_owned()),
        start: Some(at("2026-11-10T12:00:00+01:00")),
        end: Some(at("2026-11-10T13:00:00+01:00")),
        ..EventEdit::default()
    };

    let error = connection
        .create_event(CALENDAR, &edit, false, &none())
        .unwrap_err();
    assert!(matches!(error, ProviderError::Refused { .. }), "{error:?}");
    t.only("POST");

    let target = EventTarget {
        event: t.parse(ONE_OFF),
        original_start: None,
        occurrence_start: edit.start.clone().unwrap(),
        occurrence_end: edit.end.clone().unwrap(),
    };
    let edit = EventEdit {
        summary: Some("y".to_owned()),
        ..EventEdit::default()
    };
    connection
        .update_event(&target, &edit, EditScope::ThisEvent, false, &none())
        .unwrap();
    assert_eq!(
        t.requests()
            .iter()
            .filter(|r| r["method"] == "PATCH")
            .count(),
        2
    );
}

#[test]
fn gone_outside_a_sync_is_an_ordinary_error() {
    let t = Test::new();
    t.on(
        "events/series",
        410,
        r#"{"error":{"code":410,"message":"Resource has been deleted"}}"#,
    );
    let edit = EventEdit {
        summary: Some("x".to_owned()),
        ..EventEdit::default()
    };

    let error = t
        .connect()
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::AllEvents,
            false,
            &none(),
        )
        .unwrap_err();

    assert!(
        matches!(error, ProviderError::Refused { status: 410, .. }),
        "{error:?}"
    );
}

/// Rust only: the cancel flag is the Rust app's way of stopping work, and C# takes the new series away with no token
/// at all, so cancelling while Google refuses to shorten the old one still leaves no copy behind.
#[test]
fn a_refused_split_is_undone_even_when_cancelled_meanwhile() {
    struct CancelOnPatch {
        inner: Arc<FakeHttp>,
        cancel: CancellationToken,
    }

    impl dayflower_google::Http for CancelOnPatch {
        fn send(
            &self,
            request: &dayflower_google::Request<'_>,
        ) -> Result<dayflower_google::Response, dayflower_google::HttpError> {
            if request.method == "PATCH" {
                self.cancel.cancel();
            }
            self.inner.send(request)
        }
    }

    let t = Test::new();
    t.on(
        "events/series?",
        403,
        r#"{"error":{"code":403,"message":"Forbidden"}}"#,
    )
    .on("events/series", 200, SERIES)
    .on("/events?sendUpdates", 200, &echo("continuation", "Renamed"))
    .on("events/continuation?", 204, "");
    let cancel = CancellationToken::new();
    let http = Arc::new(CancelOnPatch {
        inner: t.http.clone(),
        cancel: cancel.clone(),
    });
    let mut env = common::environment(
        t.http.clone(),
        common::Clock::new(),
        Arc::new(std::sync::Mutex::new(Vec::new())),
        Arc::new(|_: &str| Ok(())),
    );
    env.http = http;
    let provider = dayflower_google::GoogleCalendarProvider::new(
        Some(dayflower_google::GoogleOAuthSettings {
            client_id: "client-id".to_owned(),
            client_secret: "client-secret".to_owned(),
        }),
        env,
    );
    let edit = EventEdit {
        summary: Some("Renamed".to_owned()),
        ..EventEdit::default()
    };

    let error = provider
        .connect("google:1", "refresh-1")
        .update_event(
            &t.third_occurrence(),
            &edit,
            EditScope::ThisAndFollowing,
            true,
            &cancel,
        )
        .unwrap_err();

    assert!(
        matches!(error, ProviderError::Refused { status: 403, .. }),
        "{error:?}"
    );
    assert!(s(&t.only("DELETE")["url"]).ends_with("events/continuation?sendUpdates=all"));
}

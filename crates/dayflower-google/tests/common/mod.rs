// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Shared by the golden-file tests: what the C# recorder (`tools/Dayflower.DevTool/CorpusGoogle.cs`) writes for an
//! event, a calendar, a change or an error, built the same way from Rust's values, and its inputs read back.

#![allow(dead_code)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dayflower_core::editing::{EditScope, EventEdit, EventTarget, GuestEdit};
use dayflower_core::model::{
    AutoDeclineMode, CalendarEvent, CalendarRecord, EventKind, EventTime, EventVisibility,
    Reminder, ReminderMethod, ReminderSettings, WorkingLocationType, WorkspaceDetails,
};
use dayflower_core::providers::{CancellationToken, EventChange, ProviderError};
use dayflower_google::{Environment, Http, HttpError, Request, Response};
use jiff::tz::{Offset, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};
use serde_json::{Value, json};

pub const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/");

/// A golden file's cases.
pub fn cases(name: &str) -> Vec<Value> {
    let path = format!("{CORPUS}{name}");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let file: Value = serde_json::from_str(&text).unwrap();
    file["cases"].as_array().unwrap().clone()
}

pub fn s(value: &Value) -> &str {
    value
        .as_str()
        .unwrap_or_else(|| panic!("{value} isn't text"))
}

/// A moment as C#'s `yyyy-MM-dd'T'HH:mm:ss.fffffffzzz` writes it.
pub fn moment_text(moment: &ZonedDateTime) -> String {
    format!(
        "{}.{:07}{}",
        moment.strftime("%Y-%m-%dT%H:%M:%S"),
        moment.subsec_nanosecond() / 100,
        moment.strftime("%:z")
    )
}

/// A moment in UTC as C#'s `yyyy-MM-dd'T'HH:mm:ss.fffffff'Z'` writes it.
pub fn utc_text(moment: Timestamp) -> String {
    let utc = moment.to_zoned_datetime(TimeZone::UTC);
    format!(
        "{}.{:07}Z",
        utc.strftime("%Y-%m-%dT%H:%M:%S"),
        utc.subsec_nanosecond() / 100
    )
}

pub fn show_time(time: &EventTime) -> Value {
    match time {
        EventTime::Day(date) => json!({ "date": date.strftime("%Y-%m-%d").to_string() }),
        EventTime::At { moment, zone } => json!({ "at": moment_text(moment), "zone": zone }),
    }
}

fn reminders(list: &[Reminder]) -> Value {
    list.iter()
        .map(|r| json!({ "method": format!("{:?}", r.method), "minutes_before": r.minutes_before }))
        .collect()
}

pub fn show_event(e: &CalendarEvent) -> Value {
    json!({
        "account_id": e.key.account_id,
        "calendar_id": e.key.calendar_id,
        "event_id": e.key.event_id,
        "ical_uid": e.ical_uid,
        "status": format!("{:?}", e.status),
        "summary": e.summary,
        "location": e.location,
        "description": e.description,
        "start": show_time(&e.start),
        "end": show_time(&e.end),
        "recurrence": e.recurrence,
        "recurring_event_id": e.recurring_event_id,
        "original_start": e.original_start.as_ref().map(show_time),
        "organizer": e.organizer.as_ref().map(|o| json!({
            "email": o.email, "display_name": o.display_name, "is_self": o.is_self,
        })),
        "attendees": e.attendees.iter().map(|a| json!({
            "email": a.email,
            "display_name": a.display_name,
            "response": format!("{:?}", a.response),
            "is_self": a.is_self,
            "is_organizer": a.is_organizer,
            "is_optional": a.is_optional,
            "is_resource": a.is_resource,
            "comment": a.comment,
        })).collect::<Vec<_>>(),
        "reminders": { "use_default": e.reminders.use_default, "overrides": reminders(&e.reminders.overrides) },
        "conference": e.conference.as_ref().map(|c| json!({
            "solution_name": c.solution_name,
            "entry_points": c.entry_points.iter().map(|p| json!({
                "kind": p.kind, "uri": p.uri, "label": p.label,
            })).collect::<Vec<_>>(),
        })),
        "hangout_link": e.hangout_link,
        "color_id": e.color_id,
        "is_busy": e.is_busy,
        "visibility": format!("{:?}", e.visibility),
        "kind": format!("{:?}", e.kind),
        "web_link": e.web_link,
        "updated": e.updated.map(utc_text),
        "guests_can_modify": e.guests_can_modify,
        "guests_can_invite_others": e.guests_can_invite_others,
        "guests_can_see_other_guests": e.guests_can_see_other_guests,
        "workspace": e.workspace.as_ref().map(|w| json!({
            "auto_decline": format!("{:?}", w.auto_decline),
            "decline_message": w.decline_message,
            "location": w.location.map(|l| format!("{l:?}")),
            "location_label": w.location_label,
        })),
    })
}

pub fn show_calendar(c: &CalendarRecord) -> Value {
    json!({
        "account_id": c.account_id,
        "id": c.id,
        "name": c.name,
        "time_zone": c.time_zone,
        "background_color": c.background_color,
        "foreground_color": c.foreground_color,
        "access": format!("{:?}", c.access),
        "is_primary": c.is_primary,
        "is_visible": c.is_visible,
        "default_reminders": reminders(&c.default_reminders),
    })
}

pub fn show_change(change: &EventChange) -> Value {
    json!({
        "id": change.event_id,
        "event": change.update.as_ref().map(|u| show_event(&u.event)),
        "payload": change.update.as_ref().map(|u| u.payload.clone()),
    })
}

/// C#'s own error texts, which Rust gives word for word; .NET's texts for its own exceptions are only matched by
/// kind (they reach the log alone).
fn ours(message: &str) -> bool {
    [
        "Event without an ID.",
        "Calendar without an ID.",
        "Malformed ID token.",
        "The sign-in response didn't match the request.",
        "Google didn't return a refresh token.",
        "This build of Dayflower has no Google OAuth client.",
    ]
    .contains(&message)
        || (message.starts_with("Event ") && message.ends_with(" has no start."))
        || message.starts_with("Google sign-in failed (")
        || message.starts_with("Google OAuth error ")
}

/// Whether Rust's error is what C# threw: the same kind, and the same text where the text is C#'s own.
pub fn same_error(thrown: &Value, got: &ProviderError) -> bool {
    let message = s(&thrown["message"]);
    match (s(&thrown["type"]), got) {
        ("AccountSignInRequiredException", ProviderError::SignInRequired(m))
        | ("SyncTokenExpiredException", ProviderError::SyncTokenExpired(m)) => m == message,
        (
            "GoogleApiException",
            ProviderError::Refused {
                status,
                reason,
                message: m,
            },
        ) => {
            Some(u64::from(*status)) == thrown["status"].as_u64()
                && reason.as_deref() == thrown["reason"].as_str()
                && m == message
        }
        ("MissingPermissionsException", ProviderError::MissingPermissions(missing)) => {
            json!(missing) == thrown["missing"]
        }
        ("HttpRequestException", ProviderError::Offline(_))
        | ("OperationCanceledException" | "TaskCanceledException", ProviderError::Cancelled) => {
            true
        }
        // A property twice in a part C# copies: Rust gives .NET's text without its parameter name.
        ("ArgumentException", ProviderError::Other(m)) => {
            m.as_str() == message.trim_end_matches(" (Parameter 'key')")
        }
        // C#'s own error kinds for answers it can't use, which reach the caller as any other failure.
        (
            "FormatException"
            | "InvalidCastException"
            | "InvalidOperationException"
            | "JsonReaderException"
            | "KeyNotFoundException"
            | "NullReferenceException"
            | "OAuthErrorException",
            ProviderError::Other(m),
        ) => !ours(message) || m == message,
        _ => false,
    }
}

pub fn time_of(value: &Value) -> EventTime {
    if let Some(date) = value["date"].as_str() {
        return EventTime::all_day(date.parse().unwrap());
    }
    EventTime::at(moment_of(s(&value["at"])), value["zone"].as_str())
}

/// "2026-11-19T09:00:00+01:00" as a moment in that offset, as .NET's `DateTimeOffset.Parse` reads it.
pub fn moment_of(text: &str) -> ZonedDateTime {
    let pieces = jiff::fmt::temporal::Pieces::parse(text).unwrap();
    let offset: Offset = pieces.to_numeric_offset().unwrap();
    let wall = pieces.date().to_datetime(pieces.time().unwrap());
    offset
        .to_timestamp(wall)
        .unwrap()
        .to_zoned_datetime(TimeZone::fixed(offset))
}

fn parse_enum<T: Copy + std::fmt::Debug>(name: &str, all: &[T]) -> T {
    *all.iter()
        .find(|v| format!("{v:?}") == name)
        .unwrap_or_else(|| panic!("unknown {name}"))
}

pub fn scope_of(value: &Value) -> EditScope {
    parse_enum(
        s(value),
        &[
            EditScope::ThisEvent,
            EditScope::ThisAndFollowing,
            EditScope::AllEvents,
        ],
    )
}

/// An edit as the recorder writes it.
pub fn edit_of(value: &Value) -> EventEdit {
    let text = |key: &str| value[key].as_str().map(str::to_owned);
    let flag = |key: &str| value[key].as_bool();
    EventEdit {
        summary: text("summary"),
        location: text("location"),
        description: text("description"),
        start: value.get("start").map(time_of),
        end: value.get("end").map(time_of),
        recurrence: value["recurrence"]
            .as_array()
            .map(|lines| lines.iter().map(|l| s(l).to_owned()).collect()),
        guests: value["guests"].as_array().map(|guests| {
            guests
                .iter()
                .map(|g| GuestEdit {
                    email: s(&g["email"]).to_owned(),
                    is_optional: g["optional"].as_bool().unwrap_or(false),
                })
                .collect()
        }),
        guests_can_modify: flag("guests_can_modify"),
        guests_can_invite_others: flag("guests_can_invite_others"),
        guests_can_see_other_guests: flag("guests_can_see_other_guests"),
        meet: flag("meet"),
        reminders: value.get("reminders").map(|r| ReminderSettings {
            use_default: r["use_default"].as_bool().unwrap(),
            overrides: r["overrides"]
                .as_array()
                .unwrap()
                .iter()
                .map(|o| Reminder {
                    method: parse_enum(
                        s(&o["method"]),
                        &[ReminderMethod::Popup, ReminderMethod::Email],
                    ),
                    minutes_before: i32::try_from(o["minutes_before"].as_i64().unwrap()).unwrap(),
                })
                .collect(),
        }),
        color_id: text("color_id"),
        is_busy: flag("is_busy"),
        visibility: value["visibility"].as_str().map(|v| {
            parse_enum(
                v,
                &[
                    EventVisibility::Default,
                    EventVisibility::Public,
                    EventVisibility::Private,
                    EventVisibility::Confidential,
                ],
            )
        }),
        kind: value["kind"].as_str().map(|k| {
            parse_enum(
                k,
                &[
                    EventKind::Default,
                    EventKind::OutOfOffice,
                    EventKind::FocusTime,
                    EventKind::WorkingLocation,
                    EventKind::Birthday,
                    EventKind::FromGmail,
                ],
            )
        }),
        workspace: value.get("workspace").map(|w| WorkspaceDetails {
            auto_decline: w["auto_decline"]
                .as_str()
                .map_or(AutoDeclineMode::None, |m| {
                    parse_enum(
                        m,
                        &[
                            AutoDeclineMode::None,
                            AutoDeclineMode::NewInvitations,
                            AutoDeclineMode::AllConflicting,
                        ],
                    )
                }),
            decline_message: w["decline_message"].as_str().map(str::to_owned),
            location: w["location"].as_str().map(|l| {
                parse_enum(
                    l,
                    &[
                        WorkingLocationType::Home,
                        WorkingLocationType::Office,
                        WorkingLocationType::Custom,
                    ],
                )
            }),
            location_label: w["location_label"].as_str().map(str::to_owned),
        }),
    }
}

/// A target as the recorder writes it, its event read from its payload with `parse`.
pub fn target_of(
    value: &Value,
    parse: impl Fn(&str) -> Result<CalendarEvent, ProviderError>,
) -> EventTarget {
    EventTarget {
        event: parse(s(&value["event"])).unwrap(),
        original_start: value["original_start"]
            .as_object()
            .map(|_| time_of(&value["original_start"])),
        occurrence_start: time_of(&value["occurrence_start"]),
        occurrence_end: time_of(&value["occurrence_end"]),
    }
}

/// A body with its Meet request ID, a fresh GUID each time, checked and named as the recorder does.
pub fn body_text(body: &str) -> String {
    let re = regex::Regex::new(r#""requestId":"([0-9a-f]{32})""#).unwrap();
    re.replace(body, r#""requestId":"<request-id>""#)
        .into_owned()
}

/// Google as the recorder scripted it, after the C# tests' FakeHttp: the first fragment registered that the address
/// contains and that has answers left answers, each answer once and the last one for good; anything else is a 404.
/// Every request is kept as the recorder shows it.
/// Answers by address fragment, in the order they were registered.
type Routes = Vec<(String, VecDeque<Answer>)>;

/// A scripted answer: status, body, and the content type when it isn't C#'s `StringContent` in UTF-8.
type Answer = (u16, String, Option<String>);

/// What C#'s `StringContent(text, Encoding.UTF8, "application/json")` labels its body with.
pub const JSON_UTF8: &str = "application/json; charset=utf-8";

#[derive(Default)]
pub struct FakeHttp {
    routes: Mutex<Routes>,
    pub requests: Mutex<Vec<Value>>,
}

impl FakeHttp {
    pub fn new(script: &[Value]) -> Self {
        let fake = Self::default();
        for line in script {
            fake.answer(
                s(&line["fragment"]),
                (
                    u16::try_from(line["status"].as_u64().unwrap()).unwrap(),
                    s(&line["body"]).to_owned(),
                    line["content_type"].as_str().map(str::to_owned),
                ),
            );
        }
        fake
    }

    pub fn on(&self, fragment: &str, status: u16, body: &str) {
        self.answer(fragment, (status, body.to_owned(), None));
    }

    fn answer(&self, fragment: &str, answer: Answer) {
        let mut routes = self.routes.lock().unwrap();
        match routes.iter_mut().find(|(f, _)| f == fragment) {
            Some((_, answers)) => answers.push_back(answer),
            None => routes.push((fragment.to_owned(), VecDeque::from([answer]))),
        }
    }
}

impl Http for FakeHttp {
    fn send(&self, request: &Request<'_>) -> Result<Response, HttpError> {
        self.requests.lock().unwrap().push(json!({
            "method": request.method,
            "url": request.url,
            "authorization": request.authorization,
            "content_type": request.content.map(|(t, _)| t),
            "body": request.content.map(|(_, b)| String::from_utf8(b.to_vec()).unwrap()),
        }));
        let mut routes = self.routes.lock().unwrap();
        for (fragment, answers) in routes.iter_mut() {
            if request.url.contains(fragment.as_str()) && !answers.is_empty() {
                let (status, body, content_type) = if answers.len() > 1 {
                    answers.pop_front().unwrap()
                } else {
                    answers[0].clone()
                };
                return Ok(Response {
                    status,
                    body: body.into_bytes(),
                    content_type: Some(content_type.unwrap_or_else(|| JSON_UTF8.to_owned())),
                });
            }
        }
        Ok(Response {
            status: 404,
            body: br#"{"error":{"code":404,"message":"No fake for this address"}}"#.to_vec(),
            content_type: Some(JSON_UTF8.to_owned()),
        })
    }
}

/// The recorder's clock: 6 November 2026, 08:00 UTC, moved on by hand.
pub struct Clock(pub Mutex<Timestamp>);

impl Clock {
    pub fn new() -> Arc<Self> {
        Arc::new(Self(Mutex::new("2026-11-06T08:00:00Z".parse().unwrap())))
    }

    pub fn advance(&self, seconds: i64) {
        let mut now = self.0.lock().unwrap();
        *now = now.checked_add(SignedDuration::from_secs(seconds)).unwrap();
    }
}

/// A scripted Google, the recorder's clock, and retry waits kept instead of waited.
pub fn environment(
    http: Arc<FakeHttp>,
    clock: Arc<Clock>,
    waits: Arc<Mutex<Vec<Duration>>>,
    open_browser: Arc<dayflower_google::OpenBrowser>,
) -> Environment {
    Environment {
        http,
        open_browser,
        now: Arc::new(move || *clock.0.lock().unwrap()),
        wait: Arc::new(move |wait: Duration, cancel: &CancellationToken| {
            waits.lock().unwrap().push(wait);
            if cancel.is_cancelled() {
                Err(ProviderError::Cancelled)
            } else {
                Ok(())
            }
        }),
    }
}

/// Whether the waits are the recorder's: 1, 2, 4 and 8 seconds, each with less than a quarter second more.
pub fn same_waits(want: &Value, got: &[Duration]) -> bool {
    let want: Vec<u64> = want
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_u64().unwrap())
        .collect();
    want.len() == got.len()
        && want
            .iter()
            .zip(got)
            .all(|(&seconds, wait)| wait.as_secs() == seconds && wait.subsec_millis() < 250)
}

/// Google's token endpoint answering as the C# tests' FakeHttp.OnToken does.
pub const TOKEN: &str = r#"{"access_token":"access-1","expires_in":3599,"token_type":"Bearer"}"#;
pub const TOKEN_URL: &str = "oauth2.googleapis.com/token";

/// One of the C# Google tests' recorded answers.
pub fn fixture(name: &str) -> String {
    let path = format!("{CORPUS}../Dayflower.Providers.Google.Tests/Fixtures/{name}");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// The provider the C# tests set up: client "client-id", the scripted Google, retries without waiting.
pub fn provider(http: &Arc<FakeHttp>) -> dayflower_google::GoogleCalendarProvider {
    dayflower_google::GoogleCalendarProvider::new(
        Some(dayflower_google::GoogleOAuthSettings {
            client_id: "client-id".to_owned(),
            client_secret: "client-secret".to_owned(),
        }),
        environment(
            http.clone(),
            Clock::new(),
            Arc::new(Mutex::new(Vec::new())),
            Arc::new(|_: &str| Ok(())),
        ),
    )
}

/// The requests a test made to the Calendar API itself, without the token endpoint's.
pub fn api_requests(http: &FakeHttp) -> Vec<Value> {
    http.requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| s(&r["url"]).contains("/calendar/v3/"))
        .cloned()
        .collect()
}

/// The addresses of the requests a test made that contain `fragment`.
pub fn urls_containing(http: &FakeHttp, fragment: &str) -> Vec<String> {
    http.requests
        .lock()
        .unwrap()
        .iter()
        .map(|r| s(&r["url"]).to_owned())
        .filter(|u| u.contains(fragment))
        .collect()
}

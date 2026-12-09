// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `GoogleCalendarConnectionTests`, ported one to one.

mod common;

use std::sync::Arc;

use common::{FakeHttp, TOKEN, TOKEN_URL, fixture, provider, s, urls_containing};
use dayflower_core::model::{CalendarAccess, EventStatus, Reminder, ReminderMethod};
use dayflower_core::providers::{
    CalendarConnection, CalendarProvider, CancellationToken, ProviderError,
};

fn http() -> Arc<FakeHttp> {
    let http = Arc::new(FakeHttp::default());
    http.on(TOKEN_URL, 200, TOKEN);
    http
}

fn connect(http: &Arc<FakeHttp>) -> Box<dyn CalendarConnection> {
    provider(http).connect("google:1", "refresh-1")
}

fn none() -> CancellationToken {
    CancellationToken::new()
}

#[test]
fn calendar_list_drops_hidden_and_deleted_calendars() {
    let http = http();
    http.on("calendarList", 200, &fixture("calendar-list.json"));

    let changes = connect(&http).calendar_changes(None, &none()).unwrap();

    assert!(changes.is_full_sync);
    assert_eq!(changes.next_sync_token.as_deref(), Some("list-sync-1"));
    let names: Vec<&str> = changes.changed.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["me@example.com", "Team", "Holidays in Poland"]);
    assert_eq!(
        changes.removed_ids,
        [
            "hidden@group.calendar.google.com",
            "gone@group.calendar.google.com"
        ]
    );

    let primary = &changes.changed[0];
    assert!(primary.is_primary);
    assert!(primary.is_visible);
    assert_eq!(primary.access, CalendarAccess::Owner);
    assert_eq!(primary.background_color.as_deref(), Some("#039be5"));
    assert_eq!(
        primary.default_reminders,
        [Reminder {
            method: ReminderMethod::Popup,
            minutes_before: 10
        }]
    );
    assert!(!changes.changed[2].is_visible);
    assert_eq!(changes.changed[1].access, CalendarAccess::Writer);
}

#[test]
fn requests_carry_the_access_token() {
    let http = http();
    http.on("calendarList", 200, &fixture("calendar-list.json"));

    connect(&http).calendar_changes(None, &none()).unwrap();

    let requests = http.requests.lock().unwrap().clone();
    let list: Vec<_> = requests
        .iter()
        .filter(|r| s(&r["url"]).contains("calendarList"))
        .collect();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["authorization"], "Bearer access-1");
    let refresh: Vec<_> = requests
        .iter()
        .filter(|r| s(&r["url"]).contains(TOKEN_URL))
        .collect();
    assert_eq!(refresh.len(), 1);
    assert!(s(&refresh[0]["body"]).contains("grant_type=refresh_token"));
    assert!(s(&refresh[0]["body"]).contains("refresh_token=refresh-1"));
}

#[test]
fn event_pages_are_combined_and_the_last_page_gives_the_sync_token() {
    let http = http();
    http.on("pageToken=p2", 200, &fixture("events.json"));
    http.on(
        "/events?",
        200,
        r#"{"items":[{"id":"first","status":"confirmed","start":{"date":"2026-11-01"},"end":{"date":"2026-11-02"}}],"nextPageToken":"p2"}"#,
    );

    let changes = connect(&http)
        .event_changes(
            "pl.polish#holiday@group.v.calendar.google.com",
            None,
            &none(),
        )
        .unwrap();

    assert!(changes.is_full_sync);
    assert_eq!(changes.next_sync_token.as_deref(), Some("sync-abc"));
    assert_eq!(changes.changes.len(), 8);
    assert!(
        !urls_containing(
            &http,
            "calendars/pl.polish%23holiday%40group.v.calendar.google.com/events"
        )
        .is_empty()
    );
    assert!(
        urls_containing(&http, "/events")
            .iter()
            .all(|u| u.contains("singleEvents=false"))
    );
}

#[test]
fn an_event_that_cant_be_read_is_skipped_and_the_sync_goes_on() {
    let http = http();
    http.on(
        "/events?",
        200,
        r#"
        {"items":[{"id":"broken","status":"confirmed"},
                  {"id":"fine","status":"confirmed","start":{"date":"2026-11-01"},"end":{"date":"2026-11-02"}}],
         "nextSyncToken":"sync-1"}
        "#,
    );

    let changes = connect(&http)
        .event_changes("me@example.com", Some("old-token"), &none())
        .unwrap();

    let ids: Vec<&str> = changes
        .changes
        .iter()
        .map(|c| c.event_id.as_str())
        .collect();
    assert_eq!(ids, ["fine"]);
    assert_eq!(changes.next_sync_token.as_deref(), Some("sync-1"));
}

#[test]
fn cancelled_one_off_event_is_a_removal_but_a_cancelled_occurrence_is_kept() {
    let http = http();
    http.on("/events?", 200, &fixture("events.json"));

    let changes = connect(&http)
        .event_changes("me@example.com", Some("old-token"), &none())
        .unwrap();

    assert!(!changes.is_full_sync);
    let deleted: Vec<_> = changes
        .changes
        .iter()
        .filter(|c| c.event_id == "deleted")
        .collect();
    assert!(deleted.len() == 1 && deleted[0].is_removed());
    let cancelled: Vec<_> = changes
        .changes
        .iter()
        .filter(|c| c.event_id == "series_20261118T080000Z")
        .collect();
    assert_eq!(cancelled.len(), 1);
    let update = cancelled[0].update.as_ref().unwrap();
    assert_eq!(update.event.status, EventStatus::Cancelled);
    assert!(!update.payload.is_empty());
    assert!(!urls_containing(&http, "syncToken=old-token").is_empty());
}

#[test]
fn gone_means_the_sync_token_expired() {
    let http = http();
    http.on(
        "/events?",
        410,
        r#"{"error":{"code":410,"message":"Sync token is no longer valid, a full sync is required.","errors":[{"reason":"fullSyncRequired"}]}}"#,
    );

    let error = connect(&http)
        .event_changes("me@example.com", Some("old-token"), &none())
        .unwrap_err();

    assert!(
        matches!(error, ProviderError::SyncTokenExpired(_)),
        "{error:?}"
    );
}

#[test]
fn unauthorized_refreshes_the_token_once_and_retries() {
    let http = http();
    http.on(
        TOKEN_URL,
        200,
        r#"{"access_token":"access-2","expires_in":3599}"#,
    );
    http.on(
        "calendarList",
        401,
        r#"{"error":{"code":401,"message":"Invalid Credentials"}}"#,
    );
    http.on("calendarList", 200, &fixture("calendar-list.json"));

    let changes = connect(&http).calendar_changes(None, &none()).unwrap();

    assert_eq!(changes.changed.len(), 3);
    let tokens: Vec<String> = http
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|r| s(&r["url"]).contains("calendarList"))
        .map(|r| s(&r["authorization"]).to_owned())
        .collect();
    assert_eq!(tokens, ["Bearer access-1", "Bearer access-2"]);
}

#[test]
fn rate_limit_is_retried() {
    let http = http();
    http.on(
        "calendarList",
        403,
        r#"{"error":{"code":403,"message":"Rate Limit Exceeded","errors":[{"reason":"rateLimitExceeded"}]}}"#,
    );
    http.on("calendarList", 200, &fixture("calendar-list.json"));

    let changes = connect(&http).calendar_changes(None, &none()).unwrap();

    assert_eq!(changes.changed.len(), 3);
    assert_eq!(urls_containing(&http, "calendarList").len(), 2);
}

#[test]
fn other_errors_are_not_retried() {
    let http = http();
    http.on(
        "/events?",
        404,
        r#"{"error":{"code":404,"message":"Not Found","errors":[{"reason":"notFound"}]}}"#,
    );

    let error = connect(&http)
        .event_changes("gone@example.com", None, &none())
        .unwrap_err();

    assert!(
        matches!(error, ProviderError::Refused { status: 404, .. }),
        "{error:?}"
    );
    assert_eq!(urls_containing(&http, "/events").len(), 1);
}

#[test]
fn revoked_refresh_token_means_sign_in_again() {
    let http = Arc::new(FakeHttp::default());
    http.on(
        TOKEN_URL,
        400,
        r#"{"error":"invalid_grant","error_description":"Token has been expired or revoked."}"#,
    );

    let error = connect(&http).calendar_changes(None, &none()).unwrap_err();

    assert!(
        matches!(error, ProviderError::SignInRequired(_)),
        "{error:?}"
    );
}

#[test]
fn occurrences_come_from_the_instances_endpoint_without_cancelled_ones() {
    let http = http();
    http.on("/instances?", 200, &fixture("events.json"));

    let occurrences = connect(&http)
        .occurrences(
            "me@example.com",
            "series",
            "2026-11-01T00:00:00Z".parse().unwrap(),
            "2026-12-01T00:00:00Z".parse().unwrap(),
            &none(),
        )
        .unwrap();

    assert!(
        occurrences
            .iter()
            .all(|o| o.status != EventStatus::Cancelled)
    );
    let urls = urls_containing(&http, "/instances");
    assert_eq!(urls.len(), 1);
    assert!(urls[0].contains("events/series/instances"));
    assert!(urls[0].contains("timeMin=2026-11-01T00%3A00%3A00Z"));
}

/// Rust only: work cancelled before it starts sends nothing, the access token's renewal included.
#[test]
fn a_call_already_cancelled_sends_nothing() {
    let http = http();
    http.on("calendarList", 200, &fixture("calendar-list.json"));
    let cancel = CancellationToken::new();
    cancel.cancel();

    let error = connect(&http).calendar_changes(None, &cancel).unwrap_err();

    assert_eq!(error, ProviderError::Cancelled);
    assert_eq!(
        connect(&http).revoke(&cancel),
        Err(ProviderError::Cancelled)
    );
    assert!(http.requests.lock().unwrap().is_empty());
}

/// Rust only: a call cancelled while another renews the access token stops when its turn comes, as C#'s wait for the
/// token's lock does, instead of sending its request.
#[test]
fn a_call_cancelled_while_another_renews_sends_nothing() {
    use std::sync::Mutex;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    /// The scripted Google, its token endpoint slow and saying when it starts.
    struct SlowRenewal {
        inner: Arc<FakeHttp>,
        renewing: Mutex<Option<mpsc::Sender<()>>>,
    }

    impl dayflower_google::Http for SlowRenewal {
        fn send(
            &self,
            request: &dayflower_google::Request<'_>,
        ) -> Result<dayflower_google::Response, dayflower_google::HttpError> {
            if request.url.contains(TOKEN_URL) {
                if let Some(started) = self.renewing.lock().unwrap().take() {
                    started.send(()).unwrap();
                }
                thread::sleep(Duration::from_millis(400));
            }
            self.inner.send(request)
        }
    }

    let fake = http();
    fake.on("calendarList", 200, r#"{"items":[],"nextSyncToken":"s"}"#);
    let (started, renewing) = mpsc::channel();
    let mut env = common::environment(
        fake.clone(),
        common::Clock::new(),
        Arc::new(Mutex::new(Vec::new())),
        Arc::new(|_: &str| Ok(())),
    );
    env.http = Arc::new(SlowRenewal {
        inner: fake.clone(),
        renewing: Mutex::new(Some(started)),
    });
    let provider = dayflower_google::GoogleCalendarProvider::new(
        Some(dayflower_google::GoogleOAuthSettings {
            client_id: "client-id".to_owned(),
            client_secret: "client-secret".to_owned(),
        }),
        env,
    );
    let connection: Arc<dyn CalendarConnection> =
        Arc::from(provider.connect("google:1", "refresh-1"));

    let first = connection.clone();
    let renewal =
        thread::spawn(move || first.calendar_changes(Some("first"), &CancellationToken::new()));
    renewing.recv().unwrap();
    let cancel = CancellationToken::new();
    let waiting = {
        let (second, cancel) = (connection.clone(), cancel.clone());
        thread::spawn(move || second.calendar_changes(Some("second"), &cancel))
    };
    thread::sleep(Duration::from_millis(100));
    cancel.cancel();

    assert!(renewal.join().unwrap().is_ok());
    assert_eq!(waiting.join().unwrap(), Err(ProviderError::Cancelled));
    assert!(urls_containing(&fake, "syncToken=second").is_empty());
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Golden test for the sync engine: `tests/corpus/sync.json`, recorded from the C# `SyncEngine` run against scripted
//! stand-ins (`tools/Dayflower.DevTool/CorpusSync.cs`). Here the stand-ins replay that recording: every call the Rust
//! engine makes must be the next one C#'s made, and gets C#'s answer, and each step must end as C#'s did. So the cache,
//! the connections, the protector and the clock behave exactly as they did for C#, without a second script.

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use dayflower_core::editing::{EditScope, EventEdit, EventTarget, Rsvp};
use dayflower_core::model::{
    AccountRecord, AccountState, CalendarAccess, CalendarEvent, CalendarRecord, EventKey, EventTime,
};
use dayflower_core::providers::{
    CalendarConnection, CalendarListChanges, CalendarProvider, CancellationToken, EventChange,
    EventChangeSet, EventUpdate, FreeBusy, NewAccount, ProviderError,
};
use dayflower_core::security::{SecretError, SecretProtector};
use dayflower_core::storage::{CacheStats, CalendarStore, StoreError, StoredEvent};
use dayflower_core::sync::{AccountSyncResult, SyncEngine, SyncError, SyncReport};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde_json::{Value, json};

const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/corpus/sync.json");

/// The calls C# made in the step being replayed, in order, and the sync's token, which a call cancels where C#'s
/// did (the app quitting while it ran).
#[derive(Default)]
struct Recording {
    step: String,
    calls: VecDeque<Value>,
    cancel: CancellationToken,
}

type Shared = Arc<Mutex<Recording>>;

/// Takes the next recorded call, which must be `call`, and gives C#'s answer, or what it threw: (type, message,
/// whether it cancelled the token first).
fn answer(recording: &Shared, call: &str) -> Result<Value, (String, String, bool)> {
    let mut recording = recording
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let step = recording.step.clone();
    let Some(next) = recording.calls.pop_front() else {
        panic!("{step}: Rust calls {call:?} after the last call C# made");
    };
    let recorded = next["call"].as_str().unwrap();
    assert_eq!(
        recorded, call,
        "{step}: C# made the first call, Rust the second"
    );
    if next["cancelled"] == true {
        recording.cancel.cancel();
    }
    match next.get("throws") {
        Some(kind) => Err((
            kind.as_str().unwrap().to_owned(),
            next["message"].as_str().unwrap().to_owned(),
            next["cancelled"] == true,
        )),
        None => Ok(next.get("answer").cloned().unwrap_or(Value::Null)),
    }
}

fn token(value: Option<&str>) -> &str {
    value.unwrap_or("-")
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn texts(value: &Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

fn store_error((kind, message, _): (String, String, bool)) -> StoreError {
    assert_eq!(kind, "StoreFailure", "the cache throws StoreFailure");
    StoreError { message }
}

fn calendar(account: &str, id: &str) -> CalendarRecord {
    CalendarRecord {
        account_id: account.to_owned(),
        id: id.to_owned(),
        name: id.to_owned(),
        time_zone: Some("Europe/Warsaw".to_owned()),
        background_color: Some("#4285f4".to_owned()),
        foreground_color: Some("#ffffff".to_owned()),
        access: CalendarAccess::Owner,
        is_primary: id == "primary",
        is_visible: true,
        default_reminders: Vec::new(),
    }
}

fn state(value: &str) -> AccountState {
    match value {
        "Ok" => AccountState::Ok,
        "NeedsSignIn" => AccountState::NeedsSignIn,
        other => panic!("account state {other}"),
    }
}

struct ReplayStore(Shared);

impl CalendarStore for ReplayStore {
    fn accounts(&self) -> Result<Vec<AccountRecord>, StoreError> {
        let answer = answer(&self.0, "store.accounts").map_err(store_error)?;
        Ok(answer
            .as_array()
            .unwrap()
            .iter()
            .map(|a| AccountRecord {
                id: text(&a["id"]).unwrap(),
                provider_id: text(&a["provider_id"]).unwrap(),
                email: text(&a["email"]).unwrap(),
                display_name: None,
                sort_order: i32::try_from(a["sort_order"].as_i64().unwrap()).unwrap(),
                state: state(a["state"].as_str().unwrap()),
                last_synced_utc: a["last_synced_utc"].as_str().map(|t| t.parse().unwrap()),
            })
            .collect())
    }

    fn account_secret(&self, account_id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let answer =
            answer(&self.0, &format!("store.account_secret {account_id}")).map_err(store_error)?;
        Ok(text(&answer).map(String::into_bytes))
    }

    fn set_account_state(&self, account_id: &str, state: AccountState) -> Result<(), StoreError> {
        answer(
            &self.0,
            &format!("store.set_account_state {account_id} {state:?}"),
        )
        .map_err(store_error)?;
        Ok(())
    }

    fn set_account_synced(&self, account_id: &str, synced: Timestamp) -> Result<(), StoreError> {
        answer(
            &self.0,
            &format!("store.set_account_synced {account_id} {synced}"),
        )
        .map_err(store_error)?;
        Ok(())
    }

    fn calendars(&self, account_id: Option<&str>) -> Result<Vec<CalendarRecord>, StoreError> {
        let account_id = account_id.expect("the sync engine reads one account's calendars");
        let answer =
            answer(&self.0, &format!("store.calendars {account_id}")).map_err(store_error)?;
        Ok(texts(&answer)
            .iter()
            .map(|id| calendar(account_id, id))
            .collect())
    }

    fn calendar_list_sync_token(&self, account_id: &str) -> Result<Option<String>, StoreError> {
        let answer = answer(
            &self.0,
            &format!("store.calendar_list_sync_token {account_id}"),
        )
        .map_err(store_error)?;
        Ok(text(&answer))
    }

    fn apply_calendar_changes(
        &self,
        account_id: &str,
        changes: &CalendarListChanges,
    ) -> Result<(), StoreError> {
        let changed: Vec<&str> = changes.changed.iter().map(|c| c.id.as_str()).collect();
        let call = format!(
            "store.apply_calendar_changes {account_id} full={} changed=[{}] removed=[{}] next={}",
            changes.is_full_sync,
            changed.join(","),
            changes.removed_ids.join(","),
            token(changes.next_sync_token.as_deref())
        );
        answer(&self.0, &call).map_err(store_error)?;
        Ok(())
    }

    fn event_sync_token(
        &self,
        account_id: &str,
        calendar_id: &str,
    ) -> Result<Option<String>, StoreError> {
        let answer = answer(
            &self.0,
            &format!("store.event_sync_token {account_id} {calendar_id}"),
        )
        .map_err(store_error)?;
        Ok(text(&answer))
    }

    fn apply_event_changes(
        &self,
        account_id: &str,
        calendar_id: &str,
        changes: &EventChangeSet,
    ) -> Result<(), StoreError> {
        let ids: Vec<String> = changes
            .changes
            .iter()
            .map(|c| format!("{}{}", if c.is_removed() { "-" } else { "" }, c.event_id))
            .collect();
        let call = format!(
            "store.apply_event_changes {account_id} {calendar_id} full={} changes=[{}] next={}",
            changes.is_full_sync,
            ids.join(","),
            token(changes.next_sync_token.as_deref())
        );
        answer(&self.0, &call).map_err(store_error)?;
        Ok(())
    }

    fn save_account(&self, _: &AccountRecord, _: &[u8]) -> Result<(), StoreError> {
        unreachable!("the sync engine doesn't save accounts")
    }

    fn remove_account(&self, _: &str) -> Result<(), StoreError> {
        unreachable!("the sync engine doesn't remove accounts")
    }

    fn set_calendar_visible(&self, _: &str, _: &str, _: bool) -> Result<(), StoreError> {
        unreachable!("the sync engine doesn't hide calendars")
    }

    fn apply_local_changes(&self, _: &str, _: &str, _: &[EventChange]) -> Result<(), StoreError> {
        unreachable!("the sync engine doesn't apply edits")
    }

    fn events(&self, _: Timestamp, _: Timestamp) -> Result<Vec<StoredEvent>, StoreError> {
        unreachable!("the sync engine doesn't read events")
    }

    fn event(&self, _: &EventKey) -> Result<Option<StoredEvent>, StoreError> {
        unreachable!("the sync engine doesn't read events")
    }

    fn occurrence_overrides(&self, _: &EventKey) -> Result<Vec<StoredEvent>, StoreError> {
        unreachable!("the sync engine doesn't read events")
    }

    fn stats(&self) -> Result<CacheStats, StoreError> {
        unreachable!("the sync engine doesn't count")
    }
}

struct ReplayProtector(Shared);

impl SecretProtector for ReplayProtector {
    fn protect(&self, _: &str) -> Result<Vec<u8>, SecretError> {
        unreachable!("the sync engine doesn't save sign-ins")
    }

    fn unprotect(&self, protected_secret: &[u8]) -> Result<String, SecretError> {
        let secret = String::from_utf8(protected_secret.to_vec()).unwrap();
        match answer(&self.0, &format!("protector.unprotect {secret}")) {
            Ok(answer) => Ok(text(&answer).unwrap()),
            Err((kind, message, _)) => {
                assert_eq!(kind, "CryptographicException");
                Err(SecretError { message })
            }
        }
    }
}

struct ReplayProvider {
    id: String,
    recording: Shared,
}

impl CalendarProvider for ReplayProvider {
    fn id(&self) -> &str {
        &self.id
    }

    fn connect(&self, account_id: &str, secret: &str) -> Box<dyn CalendarConnection> {
        answer(
            &self.recording,
            &format!("provider.connect {} {account_id} {secret}", self.id),
        )
        .expect("connecting never fails");
        Box::new(ReplayConnection {
            account: account_id.to_owned(),
            recording: self.recording.clone(),
        })
    }

    fn is_configured(&self) -> bool {
        unreachable!("the sync engine doesn't ask whether it can sign in")
    }

    fn sign_in(
        &self,
        _login_hint: Option<&str>,
        _cancel: &CancellationToken,
    ) -> Result<NewAccount, ProviderError> {
        unreachable!("the sync engine doesn't sign in")
    }

    fn parse_event(
        &self,
        _account_id: &str,
        _calendar_id: &str,
        _payload: &str,
    ) -> Result<CalendarEvent, ProviderError> {
        unreachable!("the sync engine doesn't read payloads")
    }

    fn event_color(&self, _color_id: &str) -> Option<&str> {
        unreachable!("the sync engine doesn't colour events")
    }
}

struct ReplayConnection {
    account: String,
    recording: Shared,
}

/// A connection's exception as the error the Rust provider gives for it, by its type alone: the engine tells a time-out
/// from cancelling by the token, which `answer` has cancelled where C#'s was.
fn provider_error((kind, message, _): (String, String, bool)) -> ProviderError {
    match kind.as_str() {
        "AccountSignInRequiredException" => ProviderError::SignInRequired(message),
        "HttpRequestException" => ProviderError::Offline(message),
        "OperationCanceledException" => ProviderError::Cancelled,
        "TaskCanceledException" => ProviderError::TimedOut(message),
        "SyncTokenExpiredException" => ProviderError::SyncTokenExpired(message),
        "InvalidOperationException" => ProviderError::Other(message),
        other => panic!("a connection throwing {other}"),
    }
}

impl CalendarConnection for ReplayConnection {
    fn calendar_changes(
        &self,
        sync_token: Option<&str>,
        _cancel: &CancellationToken,
    ) -> Result<CalendarListChanges, ProviderError> {
        let call = format!(
            "connection.calendar_changes {} token={}",
            self.account,
            token(sync_token)
        );
        let answer = answer(&self.recording, &call).map_err(provider_error)?;
        Ok(CalendarListChanges {
            is_full_sync: answer["full"].as_bool().unwrap(),
            changed: texts(&answer["changed"])
                .iter()
                .map(|id| calendar(&self.account, id))
                .collect(),
            removed_ids: texts(&answer["removed"]),
            next_sync_token: text(&answer["next"]),
        })
    }

    fn event_changes(
        &self,
        calendar_id: &str,
        sync_token: Option<&str>,
        _cancel: &CancellationToken,
    ) -> Result<EventChangeSet, ProviderError> {
        let call = format!(
            "connection.event_changes {} {calendar_id} token={}",
            self.account,
            token(sync_token)
        );
        let answer = answer(&self.recording, &call).map_err(provider_error)?;
        let epoch = Timestamp::UNIX_EPOCH.to_zoned_datetime(TimeZone::UTC);
        let change = |id: String| match id.strip_prefix('-') {
            Some(removed) => EventChange {
                event_id: removed.to_owned(),
                update: None,
            },
            None => EventChange {
                update: Some(EventUpdate {
                    event: CalendarEvent::new(
                        EventKey::new(&self.account, calendar_id, &id),
                        EventTime::at(epoch.clone(), None),
                        EventTime::at(
                            epoch
                                .checked_add(jiff::SignedDuration::from_hours(1))
                                .unwrap(),
                            None,
                        ),
                    ),
                    payload: "{}".to_owned(),
                }),
                event_id: id,
            },
        };
        Ok(EventChangeSet {
            is_full_sync: answer["full"].as_bool().unwrap(),
            changes: texts(&answer["changes"]).into_iter().map(change).collect(),
            next_sync_token: text(&answer["next"]),
        })
    }

    fn occurrences(
        &self,
        _calendar_id: &str,
        _series_id: &str,
        _from: Timestamp,
        _to: Timestamp,
        _cancel: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        unreachable!("the sync engine doesn't ask for occurrences")
    }

    fn expanded_events(
        &self,
        _calendar_id: &str,
        _from: Timestamp,
        _to: Timestamp,
        _cancel: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        unreachable!("the sync engine doesn't ask for expanded events")
    }

    fn revoke(&self, _cancel: &CancellationToken) -> Result<(), ProviderError> {
        unreachable!("the sync engine doesn't revoke")
    }

    fn create_event(
        &self,
        _calendar_id: &str,
        _edit: &EventEdit,
        _notify_guests: bool,
        _cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        unreachable!("the sync engine doesn't edit")
    }

    fn update_event(
        &self,
        _target: &EventTarget,
        _edit: &EventEdit,
        _scope: EditScope,
        _notify_guests: bool,
        _cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        unreachable!("the sync engine doesn't edit")
    }

    fn delete_event(
        &self,
        _target: &EventTarget,
        _scope: EditScope,
        _notify_guests: bool,
        _cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        unreachable!("the sync engine doesn't edit")
    }

    fn respond(
        &self,
        _target: &EventTarget,
        _rsvp: &Rsvp,
        _scope: EditScope,
        _cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        unreachable!("the sync engine doesn't answer invitations")
    }

    fn free_busy(
        &self,
        _emails: &[String],
        _from: Timestamp,
        _to: Timestamp,
        _cancel: &CancellationToken,
    ) -> Result<Vec<(String, FreeBusy)>, ProviderError> {
        unreachable!("the sync engine doesn't ask for availability")
    }
}

fn account_json(result: &AccountSyncResult) -> Value {
    json!({
        "account_id": result.account_id,
        "outcome": format!("{:?}", result.outcome),
        "calendars_synced": result.calendars_synced,
        "events_changed": result.events_changed,
        "failed_calendars": result.failed_calendars,
        "error": result.error,
    })
}

fn report_json(report: &SyncReport) -> Value {
    json!({
        "accounts": report.accounts.iter().map(account_json).collect::<Vec<_>>(),
        "events_changed": report.events_changed(),
        "is_offline": report.is_offline(),
    })
}

/// A step's error as the exception C# threw for it; cancelling is compared by kind only, as C# throws either
/// `OperationCanceledException` or its `TaskCanceledException` with .NET's own message.
fn error_json(error: &SyncError) -> Value {
    match error {
        SyncError::NoAccount(_) => {
            json!({"throws": "InvalidOperationException", "message": error.to_string()})
        }
        SyncError::Store(e) => json!({"throws": "StoreFailure", "message": e.message}),
        SyncError::Secret(e) => json!({"throws": "CryptographicException", "message": e.message}),
        SyncError::Cancelled => json!({"throws": "cancelled"}),
    }
}

fn csharp_result(result: &Value) -> Value {
    match result["throws"].as_str() {
        Some("OperationCanceledException" | "TaskCanceledException") => {
            json!({"throws": "cancelled"})
        }
        _ => result.clone(),
    }
}

/// Replays one case's steps on one engine; the differences, as text.
fn replay(case: &Value) -> Vec<String> {
    let name = case["name"].as_str().unwrap();
    let recording = Shared::default();
    let providers = texts(&case["providers"])
        .into_iter()
        .map(|id| -> Box<dyn CalendarProvider> {
            Box::new(ReplayProvider {
                id,
                recording: recording.clone(),
            })
        })
        .collect();
    let clock = recording.clone();
    let mut engine = SyncEngine::new(
        Arc::new(ReplayStore(recording.clone())),
        providers,
        Box::new(ReplayProtector(recording.clone())),
        move || {
            answer(&clock, "clock")
                .unwrap()
                .as_str()
                .unwrap()
                .parse()
                .unwrap()
        },
    );
    let cancel = recording.lock().unwrap().cancel.clone();

    let mut differences = Vec::new();
    for (index, step) in case["steps"].as_array().unwrap().iter().enumerate() {
        let action = step["action"].as_str().unwrap();
        {
            let mut recording = recording.lock().unwrap();
            recording.step = format!("{name}, step {index} ({action})");
            recording.calls = step["calls"].as_array().unwrap().iter().cloned().collect();
        }
        let got = match action.strip_prefix("sync_account ") {
            None => engine.sync_all(&cancel).map(|r| report_json(&r)),
            Some(account) => engine
                .sync_account(account, &cancel)
                .map(|r| account_json(&r)),
        };
        let got = got.unwrap_or_else(|e| error_json(&e));
        let mut left: Vec<Value> = recording.lock().unwrap().calls.drain(..).collect();
        // C#'s cache refuses a call once the token is cancelled; Rust's engine checks the token instead of making it.
        if let [call] = left.as_slice()
            && call["call"].as_str().unwrap().starts_with("store.")
            && call["throws"] == "TaskCanceledException"
        {
            left.clear();
        }
        if !left.is_empty() {
            differences.push(format!(
                "{name}, step {index}: Rust stopped with {} of C#'s calls still to make",
                left.len()
            ));
        }
        let want = csharp_result(&step["result"]);
        if got != want {
            differences.push(format!(
                "{name}, step {index}\n  C#:   {want}\n  Rust: {got}"
            ));
        }
    }
    differences
}

#[test]
fn every_recorded_sync_makes_the_same_calls_and_ends_as_in_csharp() {
    let corpus: Value = serde_json::from_str(&std::fs::read_to_string(CORPUS).unwrap()).unwrap();
    let cases = corpus["cases"].as_array().unwrap();
    assert!(
        cases.len() >= 42,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let (mut steps, mut differences) = (0, Vec::new());
    for case in cases {
        steps += case["steps"].as_array().unwrap().len();
        // A call out of order panics in the stand-in; that case differs, and the others still run.
        match catch_unwind(AssertUnwindSafe(|| replay(case))) {
            Ok(found) => differences.extend(found),
            Err(panic) => differences.push(
                panic
                    .downcast_ref::<String>()
                    .cloned()
                    .unwrap_or_else(|| format!("{}: panicked", case["name"])),
            ),
        }
    }

    eprintln!(
        "sync: {} cases ({steps} steps) compared, {} different",
        cases.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

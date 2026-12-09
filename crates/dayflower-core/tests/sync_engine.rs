// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `SyncEngineTests`, ported one to one, with the same stand-ins for the cache, the connection and the clock.

use std::collections::{HashMap, HashSet};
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
use dayflower_core::sync::{SyncEngine, SyncOutcome};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

const ACCOUNT_ID: &str = "google:1";

fn calendar(id: &str) -> CalendarRecord {
    CalendarRecord {
        account_id: ACCOUNT_ID.to_owned(),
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

/// Just enough of a cache for the sync engine.
#[derive(Default)]
struct FakeStore {
    accounts: Mutex<Vec<AccountRecord>>,
    secrets: Mutex<HashMap<String, Vec<u8>>>,
    calendars: Mutex<Vec<CalendarRecord>>,
    calendar_list_token: Mutex<Option<String>>,
    event_tokens: Mutex<HashMap<String, Option<String>>>,
    full_syncs: Mutex<Vec<String>>,
}

impl FakeStore {
    fn update(&self, account_id: &str, change: impl FnOnce(&mut AccountRecord)) {
        let mut accounts = self.accounts.lock().unwrap();
        change(accounts.iter_mut().find(|a| a.id == account_id).unwrap());
    }

    fn account(&self) -> AccountRecord {
        self.accounts.lock().unwrap()[0].clone()
    }
}

impl CalendarStore for FakeStore {
    fn accounts(&self) -> Result<Vec<AccountRecord>, StoreError> {
        Ok(self.accounts.lock().unwrap().clone())
    }

    fn account_secret(&self, account_id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.secrets.lock().unwrap().get(account_id).cloned())
    }

    fn set_account_state(&self, account_id: &str, state: AccountState) -> Result<(), StoreError> {
        self.update(account_id, |a| a.state = state);
        Ok(())
    }

    fn set_account_synced(&self, account_id: &str, synced: Timestamp) -> Result<(), StoreError> {
        self.update(account_id, |a| a.last_synced_utc = Some(synced));
        Ok(())
    }

    fn calendars(&self, _account_id: Option<&str>) -> Result<Vec<CalendarRecord>, StoreError> {
        Ok(self.calendars.lock().unwrap().clone())
    }

    fn calendar_list_sync_token(&self, _account_id: &str) -> Result<Option<String>, StoreError> {
        Ok(self.calendar_list_token.lock().unwrap().clone())
    }

    fn apply_calendar_changes(
        &self,
        _account_id: &str,
        changes: &CalendarListChanges,
    ) -> Result<(), StoreError> {
        let mut calendars = self.calendars.lock().unwrap();
        if changes.is_full_sync {
            calendars.clear();
        }
        calendars.retain(|c| {
            !changes.changed.iter().any(|n| n.id == c.id) && !changes.removed_ids.contains(&c.id)
        });
        calendars.extend(changes.changed.iter().cloned());
        self.calendar_list_token
            .lock()
            .unwrap()
            .clone_from(&changes.next_sync_token);
        Ok(())
    }

    fn event_sync_token(
        &self,
        _account_id: &str,
        calendar_id: &str,
    ) -> Result<Option<String>, StoreError> {
        Ok(self
            .event_tokens
            .lock()
            .unwrap()
            .get(calendar_id)
            .cloned()
            .flatten())
    }

    fn apply_event_changes(
        &self,
        _account_id: &str,
        calendar_id: &str,
        changes: &EventChangeSet,
    ) -> Result<(), StoreError> {
        if changes.is_full_sync {
            self.full_syncs.lock().unwrap().push(calendar_id.to_owned());
        }
        self.event_tokens
            .lock()
            .unwrap()
            .insert(calendar_id.to_owned(), changes.next_sync_token.clone());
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

struct PlainProtector;

impl SecretProtector for PlainProtector {
    fn protect(&self, _: &str) -> Result<Vec<u8>, SecretError> {
        unreachable!("the sync engine doesn't save sign-ins")
    }

    fn unprotect(&self, protected_secret: &[u8]) -> Result<String, SecretError> {
        Ok(String::from_utf8(protected_secret.to_vec()).unwrap())
    }
}

#[derive(Default)]
struct FakeConnectionState {
    calendars: Vec<CalendarRecord>,
    calendar_list_tokens_seen: Vec<Option<String>>,
    event_tokens_seen: Vec<String>,
    expired_tokens: HashSet<String>,
    failing_calendars: HashSet<String>,
    sign_in_rejected: bool,
    offline: bool,
}

#[derive(Clone, Default)]
struct FakeConnection(Arc<Mutex<FakeConnectionState>>);

impl CalendarConnection for FakeConnection {
    fn calendar_changes(
        &self,
        sync_token: Option<&str>,
        _cancel: &CancellationToken,
    ) -> Result<CalendarListChanges, ProviderError> {
        let mut state = self.0.lock().unwrap();
        if state.sign_in_rejected {
            return Err(ProviderError::SignInRequired("invalid_grant".to_owned()));
        }
        if state.offline {
            return Err(ProviderError::Offline("No route to host".to_owned()));
        }
        state
            .calendar_list_tokens_seen
            .push(sync_token.map(str::to_owned));
        Ok(CalendarListChanges {
            is_full_sync: sync_token.is_none(),
            changed: state.calendars.clone(),
            removed_ids: Vec::new(),
            next_sync_token: Some("list-1".to_owned()),
        })
    }

    fn event_changes(
        &self,
        calendar_id: &str,
        sync_token: Option<&str>,
        _cancel: &CancellationToken,
    ) -> Result<EventChangeSet, ProviderError> {
        let mut state = self.0.lock().unwrap();
        state
            .event_tokens_seen
            .push(format!("{calendar_id}:{}", sync_token.unwrap_or_default()));
        if state.failing_calendars.contains(calendar_id) {
            return Err(ProviderError::Other("Not Found".to_owned()));
        }
        if sync_token.is_some_and(|t| state.expired_tokens.contains(t)) {
            return Err(ProviderError::SyncTokenExpired("410 Gone".to_owned()));
        }
        let epoch = Timestamp::UNIX_EPOCH.to_zoned_datetime(TimeZone::UTC);
        let event = CalendarEvent::new(
            EventKey::new(ACCOUNT_ID, calendar_id, &format!("{calendar_id}-event")),
            EventTime::at(epoch.clone(), None),
            EventTime::at(
                epoch.checked_add(SignedDuration::from_hours(1)).unwrap(),
                None,
            ),
        );
        Ok(EventChangeSet {
            is_full_sync: sync_token.is_none(),
            changes: vec![EventChange {
                event_id: event.key.event_id.clone(),
                update: Some(EventUpdate {
                    event,
                    payload: "{}".to_owned(),
                }),
            }],
            next_sync_token: Some(format!("{calendar_id}-1")),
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

struct FakeProvider(FakeConnection);

impl CalendarProvider for FakeProvider {
    fn id(&self) -> &str {
        "fake"
    }

    fn connect(&self, _account_id: &str, _secret: &str) -> Box<dyn CalendarConnection> {
        Box::new(self.0.clone())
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

/// A clock the test moves by hand.
#[derive(Clone)]
struct ManualTime(Arc<Mutex<Timestamp>>);

impl ManualTime {
    fn advance(&self, by: SignedDuration) {
        let mut now = self.0.lock().unwrap();
        *now = now.checked_add(by).unwrap();
    }
}

struct Fixture {
    store: Arc<FakeStore>,
    connection: FakeConnection,
    time: ManualTime,
}

impl Fixture {
    fn new() -> Self {
        let store = Arc::new(FakeStore::default());
        store.accounts.lock().unwrap().push(AccountRecord {
            id: ACCOUNT_ID.to_owned(),
            provider_id: "fake".to_owned(),
            email: "me@example.com".to_owned(),
            display_name: None,
            sort_order: 0,
            state: AccountState::Ok,
            last_synced_utc: None,
        });
        store
            .secrets
            .lock()
            .unwrap()
            .insert(ACCOUNT_ID.to_owned(), b"refresh-token".to_vec());
        let connection = FakeConnection::default();
        connection.0.lock().unwrap().calendars = vec![calendar("primary"), calendar("team")];
        let now: Timestamp = "2026-11-06T12:00:00Z".parse().unwrap();
        Self {
            store,
            connection,
            time: ManualTime(Arc::new(Mutex::new(now))),
        }
    }

    fn engine(&self) -> SyncEngine {
        let time = self.time.clone();
        SyncEngine::new(
            self.store.clone(),
            vec![Box::new(FakeProvider(self.connection.clone()))],
            Box::new(PlainProtector),
            move || *time.0.lock().unwrap(),
        )
    }

    fn connection(&self) -> std::sync::MutexGuard<'_, FakeConnectionState> {
        self.connection.0.lock().unwrap()
    }
}

fn none() -> CancellationToken {
    CancellationToken::new()
}

#[test]
fn calendar_whose_token_keeps_expiring_is_refreshed_at_most_every_six_hours() {
    let fixture = Fixture::new();
    let mut engine = fixture.engine();
    engine.sync_all(&none()).unwrap();
    fixture
        .connection()
        .expired_tokens
        .insert("team-1".to_owned()); // Google hands out the same useless token every time

    engine.sync_all(&none()).unwrap();
    fixture.time.advance(SignedDuration::from_hours(1));
    fixture.connection().event_tokens_seen.clear();
    let meanwhile = engine.sync_all(&none()).unwrap();
    let skipped = fixture.connection().event_tokens_seen.clone();

    fixture
        .time
        .advance(SyncEngine::EXPIRED_TOKEN_REFRESH_INTERVAL);
    fixture.connection().event_tokens_seen.clear();
    engine.sync_all(&none()).unwrap();

    assert_eq!(meanwhile.accounts[0].outcome, SyncOutcome::Synced);
    assert_eq!(skipped, ["primary:primary-1", "team:team-1"]);
    assert_eq!(
        fixture.connection().event_tokens_seen,
        ["primary:primary-1", "team:team-1", "team:"]
    );
}

#[test]
fn first_sync_downloads_everything_and_saves_the_tokens() {
    let fixture = Fixture::new();

    let report = fixture.engine().sync_all(&none()).unwrap();

    assert_eq!(report.accounts.len(), 1);
    let account = &report.accounts[0];
    assert_eq!(account.outcome, SyncOutcome::Synced);
    assert_eq!(account.calendars_synced, 2);
    assert_eq!(fixture.connection().calendar_list_tokens_seen, [None]);
    assert_eq!(
        fixture.connection().event_tokens_seen,
        ["primary:", "team:"]
    );
    assert_eq!(
        fixture.store.calendar_list_token.lock().unwrap().as_deref(),
        Some("list-1")
    );
    assert_eq!(
        fixture.store.event_tokens.lock().unwrap()["primary"].as_deref(),
        Some("primary-1")
    );
    assert!(fixture.store.account().last_synced_utc.is_some());
}

#[test]
fn next_sync_sends_the_saved_tokens() {
    let fixture = Fixture::new();
    let mut engine = fixture.engine();
    engine.sync_all(&none()).unwrap();
    fixture.connection().calendar_list_tokens_seen.clear();
    fixture.connection().event_tokens_seen.clear();

    engine.sync_all(&none()).unwrap();

    assert_eq!(
        fixture.connection().calendar_list_tokens_seen,
        [Some("list-1".to_owned())]
    );
    assert_eq!(
        fixture.connection().event_tokens_seen,
        ["primary:primary-1", "team:team-1"]
    );
}

#[test]
fn expired_token_triggers_a_full_resync_of_that_calendar() {
    let fixture = Fixture::new();
    let mut engine = fixture.engine();
    engine.sync_all(&none()).unwrap();
    fixture.connection().event_tokens_seen.clear();
    fixture
        .connection()
        .expired_tokens
        .insert("team-1".to_owned());

    let report = engine.sync_all(&none()).unwrap();

    assert_eq!(report.accounts[0].outcome, SyncOutcome::Synced);
    assert_eq!(
        fixture.connection().event_tokens_seen,
        ["primary:primary-1", "team:team-1", "team:"]
    );
    assert!(
        fixture
            .store
            .full_syncs
            .lock()
            .unwrap()
            .contains(&"team".to_owned())
    );
}

#[test]
fn rejected_sign_in_marks_the_account() {
    let fixture = Fixture::new();
    fixture.connection().sign_in_rejected = true;

    let report = fixture.engine().sync_all(&none()).unwrap();

    assert_eq!(report.accounts[0].outcome, SyncOutcome::NeedsSignIn);
    assert_eq!(fixture.store.account().state, AccountState::NeedsSignIn);
}

#[test]
fn accounts_that_need_sign_in_are_skipped() {
    let fixture = Fixture::new();
    fixture
        .store
        .update(ACCOUNT_ID, |a| a.state = AccountState::NeedsSignIn);

    let report = fixture.engine().sync_all(&none()).unwrap();

    assert!(report.accounts.is_empty());
    assert!(fixture.connection().calendar_list_tokens_seen.is_empty());
}

#[test]
fn no_connection_reports_offline_and_keeps_the_cache() {
    let fixture = Fixture::new();
    fixture.connection().offline = true;

    let report = fixture.engine().sync_all(&none()).unwrap();

    assert_eq!(report.accounts[0].outcome, SyncOutcome::Offline);
    assert!(report.is_offline());
    assert!(fixture.store.account().last_synced_utc.is_none());
}

#[test]
fn one_failing_calendar_doesnt_stop_the_others() {
    let fixture = Fixture::new();
    fixture
        .connection()
        .failing_calendars
        .insert("team".to_owned());

    let report = fixture.engine().sync_all(&none()).unwrap();

    let account = &report.accounts[0];
    assert_eq!(account.outcome, SyncOutcome::PartlySynced);
    assert_eq!(account.calendars_synced, 1);
    assert_eq!(account.failed_calendars, ["team"]);
}

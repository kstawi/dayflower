// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Brings the local cache up to date with every signed-in account: calendar lists first, then each calendar's events,
//! using the providers' incremental sync tokens so each run only downloads what changed. Ported from
//! `Dayflower.Core.Sync`.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use jiff::{SignedDuration, Timestamp};
use tracing::{debug, error, info, warn};

use crate::model::{AccountRecord, AccountState};
use crate::providers::{
    CalendarConnection, CalendarProvider, CancellationToken, EventChangeSet, ProviderError,
};
use crate::security::{SecretError, SecretProtector};
use crate::storage::{CalendarStore, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyncOutcome {
    Synced,
    /// Some calendars failed; the others are up to date.
    PartlySynced,
    NeedsSignIn,
    /// No connection to the provider; the cache is unchanged.
    Offline,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSyncResult {
    pub account_id: String,
    pub outcome: SyncOutcome,
    pub calendars_synced: usize,
    pub events_changed: usize,
    pub failed_calendars: Vec<String>,
    /// Why the account didn't sync, for the outcomes other than `Synced` and `PartlySynced`.
    pub error: Option<String>,
}

impl AccountSyncResult {
    fn stopped(account_id: &str, outcome: SyncOutcome, error: String) -> Self {
        Self {
            account_id: account_id.to_owned(),
            outcome,
            calendars_synced: 0,
            events_changed: 0,
            failed_calendars: Vec::new(),
            error: Some(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncReport {
    pub accounts: Vec<AccountSyncResult>,
}

impl SyncReport {
    pub fn events_changed(&self) -> usize {
        self.accounts.iter().map(|a| a.events_changed).sum()
    }

    pub fn is_offline(&self) -> bool {
        !self.accounts.is_empty()
            && self
                .accounts
                .iter()
                .all(|a| a.outcome == SyncOutcome::Offline)
    }
}

/// Why a sync stopped without a report, where C# throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    /// `sync_account` was given an account the cache doesn't have.
    NoAccount(String),
    /// The cache failed while reading the accounts or a saved sign-in, or while marking that one is needed.
    Store(StoreError),
    /// A saved sign-in couldn't be decrypted. As in C#, this stops the sync of every account.
    Secret(SecretError),
    /// The work was cancelled through its [`CancellationToken`].
    Cancelled,
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAccount(id) => write!(f, "No account {id}."),
            Self::Store(error) => error.fmt(f),
            Self::Secret(error) => error.fmt(f),
            Self::Cancelled => f.write_str("The operation was canceled."),
        }
    }
}

impl std::error::Error for SyncError {}

/// Brings the cache up to date with every signed-in account. Its calls wait for their answers, so run it on a
/// background thread (decided 2026-12-08).
pub struct SyncEngine {
    store: Arc<dyn CalendarStore>,
    providers: HashMap<String, Box<dyn CalendarProvider>>,
    protector: Box<dyn SecretProtector>,
    clock: Box<dyn Fn() -> Timestamp + Send + Sync>,
    /// When each calendar whose token expired was last fully re-downloaded, by account and calendar.
    forced_full_syncs: HashMap<(String, String), Timestamp>,
}

impl SyncEngine {
    /// Some calendars (certain Google holiday calendars) expire their sync token on every request. Those are fully
    /// re-downloaded at most this often; in between, their cached events stay as they are.
    pub const EXPIRED_TOKEN_REFRESH_INTERVAL: SignedDuration = SignedDuration::from_hours(6);

    /// # Panics
    ///
    /// When two providers have the same ID, as C# throws: a mistake in the caller.
    pub fn new(
        store: Arc<dyn CalendarStore>,
        providers: Vec<Box<dyn CalendarProvider>>,
        protector: Box<dyn SecretProtector>,
        clock: impl Fn() -> Timestamp + Send + Sync + 'static,
    ) -> Self {
        let mut by_id = HashMap::new();
        for provider in providers {
            let id = provider.id().to_owned();
            assert!(
                by_id.insert(id.clone(), provider).is_none(),
                "two providers have the ID {id:?}"
            );
        }
        Self {
            store,
            providers: by_id,
            protector,
            clock: Box::new(clock),
            forced_full_syncs: HashMap::new(),
        }
    }

    /// Syncs every account that is signed in, in the cache's order.
    ///
    /// # Errors
    ///
    /// [`SyncError::Store`] or [`SyncError::Secret`] where C# throws (see [`SyncError`]), and
    /// [`SyncError::Cancelled`].
    pub fn sync_all(&mut self, cancel: &CancellationToken) -> Result<SyncReport, SyncError> {
        let mut accounts = Vec::new();
        proceed(cancel)?;
        for account in self.store.accounts().map_err(SyncError::Store)? {
            if account.state == AccountState::Ok {
                accounts.push(self.sync_account_record(&account, cancel)?);
            }
        }
        Ok(SyncReport { accounts })
    }

    /// Syncs one account, whether it is signed in or not.
    ///
    /// # Errors
    ///
    /// [`SyncError::NoAccount`] when the cache doesn't have it, and those of [`Self::sync_all`].
    pub fn sync_account(
        &mut self,
        account_id: &str,
        cancel: &CancellationToken,
    ) -> Result<AccountSyncResult, SyncError> {
        proceed(cancel)?;
        let account = self
            .store
            .accounts()
            .map_err(SyncError::Store)?
            .into_iter()
            .find(|a| a.id == account_id)
            .ok_or_else(|| SyncError::NoAccount(account_id.to_owned()))?;
        self.sync_account_record(&account, cancel)
    }

    fn sync_account_record(
        &mut self,
        account: &AccountRecord,
        cancel: &CancellationToken,
    ) -> Result<AccountSyncResult, SyncError> {
        let id = account.id.as_str();
        let Some(provider) = self.providers.get(&account.provider_id) else {
            let error = format!("Unknown provider {}.", account.provider_id);
            return Ok(AccountSyncResult::stopped(id, SyncOutcome::Failed, error));
        };
        proceed(cancel)?;
        let Some(secret) = self.store.account_secret(id).map_err(SyncError::Store)? else {
            proceed(cancel)?;
            self.store
                .set_account_state(id, AccountState::NeedsSignIn)
                .map_err(SyncError::Store)?;
            let error = "No saved sign-in.".to_owned();
            return Ok(AccountSyncResult::stopped(
                id,
                SyncOutcome::NeedsSignIn,
                error,
            ));
        };
        let secret = self
            .protector
            .unprotect(&secret)
            .map_err(SyncError::Secret)?;
        let connection = provider.connect(id, &secret);

        match self.sync_connected(connection.as_ref(), id, cancel) {
            Ok(result) => Ok(result),
            Err(Stop::SignIn(message)) => {
                warn!(account = id, error = %message, "the account needs to sign in again");
                proceed(cancel)?;
                self.store
                    .set_account_state(id, AccountState::NeedsSignIn)
                    .map_err(SyncError::Store)?;
                Ok(AccountSyncResult::stopped(
                    id,
                    SyncOutcome::NeedsSignIn,
                    message,
                ))
            }
            // A request that ended without an answer because the sync was cancelled is the cancel, as in C#.
            Err(Stop::TimedOut(_)) if cancel.is_cancelled() => Err(SyncError::Cancelled),
            Err(Stop::Offline(message) | Stop::TimedOut(message)) => {
                info!(account = id, provider = account.provider_id, error = %message, "can't reach the provider");
                Ok(AccountSyncResult::stopped(
                    id,
                    SyncOutcome::Offline,
                    message,
                ))
            }
            Err(Stop::Failed(message)) => {
                error!(account = id, error = %message, "syncing the account failed");
                Ok(AccountSyncResult::stopped(id, SyncOutcome::Failed, message))
            }
            Err(Stop::Cancelled) => Err(SyncError::Cancelled),
        }
    }

    fn sync_connected(
        &mut self,
        connection: &dyn CalendarConnection,
        account_id: &str,
        cancel: &CancellationToken,
    ) -> Result<AccountSyncResult, Stop> {
        self.sync_calendar_list(connection, account_id, cancel)?;

        let (mut synced, mut changed, mut failed) = (0, 0, Vec::new());
        proceed(cancel)?;
        for calendar in self.store.calendars(Some(account_id))? {
            match self.sync_calendar(connection, account_id, &calendar.id, cancel) {
                Ok(count) => {
                    changed += count;
                    synced += 1;
                }
                // Only this calendar failed; a lost connection, a rejected sign-in or cancelling stops the account.
                Err(Stop::Failed(message)) => {
                    warn!(account = account_id, calendar = calendar.id, error = %message, "syncing a calendar failed");
                    failed.push(calendar.id);
                }
                Err(stop) => return Err(stop),
            }
        }

        // The time is read before the cache refuses a cancelled sync, as C# does.
        let synced_at = (self.clock)();
        proceed(cancel)?;
        self.store.set_account_synced(account_id, synced_at)?;
        info!(
            account = account_id,
            calendars = synced,
            changes = changed,
            failed = failed.len(),
            "synced"
        );
        Ok(AccountSyncResult {
            account_id: account_id.to_owned(),
            outcome: if failed.is_empty() {
                SyncOutcome::Synced
            } else {
                SyncOutcome::PartlySynced
            },
            calendars_synced: synced,
            events_changed: changed,
            failed_calendars: failed,
            error: None,
        })
    }

    fn sync_calendar_list(
        &self,
        connection: &dyn CalendarConnection,
        account_id: &str,
        cancel: &CancellationToken,
    ) -> Result<(), Stop> {
        proceed(cancel)?;
        let token = self.store.calendar_list_sync_token(account_id)?;
        let changes = match connection.calendar_changes(token.as_deref(), cancel) {
            Err(ProviderError::SyncTokenExpired(_)) => {
                info!(
                    account = account_id,
                    "the calendar list's sync token expired; syncing the whole list"
                );
                connection.calendar_changes(None, cancel)?
            }
            changes => changes?,
        };
        proceed(cancel)?;
        self.store.apply_calendar_changes(account_id, &changes)?;
        Ok(())
    }

    /// How many event changes the calendar had.
    fn sync_calendar(
        &mut self,
        connection: &dyn CalendarConnection,
        account_id: &str,
        calendar_id: &str,
        cancel: &CancellationToken,
    ) -> Result<usize, Stop> {
        proceed(cancel)?;
        let token = self.store.event_sync_token(account_id, calendar_id)?;
        let changes: EventChangeSet =
            match connection.event_changes(calendar_id, token.as_deref(), cancel) {
                Err(ProviderError::SyncTokenExpired(_)) => {
                    let key = (account_id.to_owned(), calendar_id.to_owned());
                    let now = (self.clock)();
                    if self.forced_full_syncs.get(&key).is_some_and(|last| {
                        now.duration_since(*last) < Self::EXPIRED_TOKEN_REFRESH_INTERVAL
                    }) {
                        debug!(
                            calendar = calendar_id,
                            "the sync token expired again; keeping the cached events for now"
                        );
                        return Ok(0);
                    }

                    info!(
                        calendar = calendar_id,
                        "the sync token expired; syncing every event again"
                    );
                    let changes = connection.event_changes(calendar_id, None, cancel)?;
                    // Remembered before the cache applies them, as C# does.
                    self.forced_full_syncs.insert(key, now);
                    changes
                }
                changes => changes?,
            };
        proceed(cancel)?;
        self.store
            .apply_event_changes(account_id, calendar_id, &changes)?;
        Ok(changes.changes.len())
    }
}

/// The sync was cancelled: once its token is set, nothing more is read from or saved to the cache, as C#'s cache
/// refuses every command then (decided 2026-12-08), so an answer that arrives after quitting isn't saved.
struct Cancelled;

fn proceed(cancel: &CancellationToken) -> Result<(), Cancelled> {
    if cancel.is_cancelled() {
        Err(Cancelled)
    } else {
        Ok(())
    }
}

impl From<Cancelled> for SyncError {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

impl From<Cancelled> for Stop {
    fn from(_: Cancelled) -> Self {
        Self::Cancelled
    }
}

// The engine runs on a background thread (decided 2026-12-08), so it must be able to move there.
const _: () = {
    const fn sendable<T: Send>() {}
    sendable::<SyncEngine>();
};

/// Why an account's sync stopped part way; `Failed` from a calendar fails only that calendar.
enum Stop {
    SignIn(String),
    Offline(String),
    TimedOut(String),
    Cancelled,
    Failed(String),
}

impl From<ProviderError> for Stop {
    fn from(error: ProviderError) -> Self {
        match error {
            ProviderError::SignInRequired(message) => Self::SignIn(message),
            ProviderError::Offline(message) => Self::Offline(message),
            ProviderError::TimedOut(message) => Self::TimedOut(message),
            ProviderError::Cancelled => Self::Cancelled,
            error @ ProviderError::MissingPermissions(_) => Self::Failed(error.to_string()),
            ProviderError::SyncTokenExpired(message)
            | ProviderError::Refused { message, .. }
            | ProviderError::Other(message) => Self::Failed(message),
        }
    }
}

impl From<StoreError> for Stop {
    fn from(error: StoreError) -> Self {
        Self::Failed(error.message)
    }
}

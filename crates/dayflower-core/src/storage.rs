// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The local cache of accounts, calendars and events. Ported from `Dayflower.Core.Storage`; the cache itself is
//! `dayflower_storage::SqliteCalendarStore`.

use std::fmt;

use jiff::Timestamp;

use crate::model::{AccountRecord, AccountState, CalendarRecord, EventKey};
use crate::providers::{CalendarListChanges, EventChange, EventChangeSet};

/// The local cache. The screens and the background sync share it, so it is `Send + Sync`.
///
/// # Errors
///
/// Every method returns [`StoreError`] when the cache can't be read or written.
pub trait CalendarStore: Send + Sync {
    /// Every account, in the order the user put them in (`sort_order`): accounts are synced and listed in it.
    fn accounts(&self) -> Result<Vec<AccountRecord>, StoreError>;

    /// Adds an account at the end of the list, or updates its email, name, state and saved sign-in if it's already
    /// there.
    fn save_account(
        &self,
        account: &AccountRecord,
        protected_secret: &[u8],
    ) -> Result<(), StoreError>;

    /// An account's saved sign-in, as the secret protector encrypted it.
    fn account_secret(&self, account_id: &str) -> Result<Option<Vec<u8>>, StoreError>;

    fn set_account_state(&self, account_id: &str, state: AccountState) -> Result<(), StoreError>;

    fn set_account_synced(&self, account_id: &str, synced: Timestamp) -> Result<(), StoreError>;

    /// Removes an account with all its calendars and events.
    fn remove_account(&self, account_id: &str) -> Result<(), StoreError>;

    /// One account's calendars, or every account's (`None`), in account order, each account's primary calendar
    /// first, then by name ignoring case: they are synced, and their failures listed, in this order.
    fn calendars(&self, account_id: Option<&str>) -> Result<Vec<CalendarRecord>, StoreError>;

    fn calendar_list_sync_token(&self, account_id: &str) -> Result<Option<String>, StoreError>;

    /// Applies calendar-list changes and saves the next sync token. A full sync removes calendars that are no longer
    /// listed. The user's visibility choice survives updates.
    fn apply_calendar_changes(
        &self,
        account_id: &str,
        changes: &CalendarListChanges,
    ) -> Result<(), StoreError>;

    fn set_calendar_visible(
        &self,
        account_id: &str,
        calendar_id: &str,
        visible: bool,
    ) -> Result<(), StoreError>;

    fn event_sync_token(
        &self,
        account_id: &str,
        calendar_id: &str,
    ) -> Result<Option<String>, StoreError>;

    /// Applies event changes and saves the next sync token in one transaction. A full sync replaces every event of
    /// the calendar.
    fn apply_event_changes(
        &self,
        account_id: &str,
        calendar_id: &str,
        changes: &EventChangeSet,
    ) -> Result<(), StoreError>;

    /// Applies the changes an edit made, so they show before the next sync. The sync token stays as it is, so the
    /// next sync still brings everything that changed since, including these edits.
    fn apply_local_changes(
        &self,
        account_id: &str,
        calendar_id: &str,
        changes: &[EventChange],
    ) -> Result<(), StoreError>;

    /// Events that may appear between `from` and `to`: events overlapping the range, plus every repeating series that
    /// may have occurrences in it. Callers filter precisely.
    fn events(&self, from: Timestamp, to: Timestamp) -> Result<Vec<StoredEvent>, StoreError>;

    /// One cached event, or `None` if it isn't there.
    fn event(&self, key: &EventKey) -> Result<Option<StoredEvent>, StoreError>;

    /// The changed and cancelled occurrences of one series.
    fn occurrence_overrides(&self, series: &EventKey) -> Result<Vec<StoredEvent>, StoreError>;

    fn stats(&self) -> Result<CacheStats, StoreError>;
}

/// An event as cached: its key, provider and the provider's payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredEvent {
    pub key: EventKey,
    pub provider_id: String,
    pub payload: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CacheStats {
    pub accounts: usize,
    pub calendars: usize,
    pub events: usize,
    pub series: usize,
    pub occurrence_overrides: usize,
}

/// The cache couldn't be read or written, with the reason (C#'s store throws, a SQLite error say).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreError {
    pub message: String,
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for StoreError {}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The local cache of accounts, calendars and events. Ported from `Dayflower.Core.Storage`, for now only the parts the
//! sync engine uses; the rest comes with the cache itself (docs/RUST-PORT.md, section 8, 2026-12-08).

use std::fmt;

use jiff::Timestamp;

use crate::model::{AccountRecord, AccountState, CalendarRecord};
use crate::providers::{CalendarListChanges, EventChangeSet};

/// The local cache. The screens and the background sync share it, so it is `Send + Sync`.
///
/// # Errors
///
/// Every method returns [`StoreError`] when the cache can't be read or written.
pub trait CalendarStore: Send + Sync {
    /// Every account, in the order the user put them in (`sort_order`): accounts are synced and listed in it.
    fn accounts(&self) -> Result<Vec<AccountRecord>, StoreError>;

    /// An account's saved sign-in, as the secret protector encrypted it.
    fn account_secret(&self, account_id: &str) -> Result<Option<Vec<u8>>, StoreError>;

    fn set_account_state(&self, account_id: &str, state: AccountState) -> Result<(), StoreError>;

    fn set_account_synced(&self, account_id: &str, synced: Timestamp) -> Result<(), StoreError>;

    /// One account's calendars, its primary calendar first, then by name ignoring case: they are synced, and their
    /// failures listed, in this order.
    fn calendars(&self, account_id: &str) -> Result<Vec<CalendarRecord>, StoreError>;

    fn calendar_list_sync_token(&self, account_id: &str) -> Result<Option<String>, StoreError>;

    /// Applies calendar-list changes and saves the next sync token. A full sync removes calendars that are no longer
    /// listed. The user's visibility choice survives updates.
    fn apply_calendar_changes(
        &self,
        account_id: &str,
        changes: &CalendarListChanges,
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

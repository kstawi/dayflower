// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What Core needs from an online calendar service, such as Google Calendar. Ported from `Dayflower.Core.Providers`.
//!
//! Calls wait for their answer, on a background thread; cancelling is a [`CancellationToken`] the provider checks
//! (docs/RUST-PORT.md, section 8, 2026-12-08).

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::Timestamp;

use crate::editing::{EditScope, EventEdit, EventTarget, Rsvp};
use crate::model::{CalendarEvent, CalendarRecord};

/// Asks running work to stop, as when the app quits. A provider checks it before and while it waits for a request; a
/// request already sent finishes or times out first (decided 2026-12-08). Clones share one flag.
#[derive(Debug, Clone, Default)]
pub struct CancellationToken(Arc<AtomicBool>);

impl CancellationToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        // Relaxed: the flag guards no other data.
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// An online calendar service, such as Google Calendar.
pub trait CalendarProvider: Send + Sync {
    /// Short stable ID used in account IDs and the cache, e.g. "google".
    fn id(&self) -> &str;

    /// Whether this build can sign in (for Google: whether it was built with an OAuth client).
    fn is_configured(&self) -> bool;

    /// Signs in a new account, or an existing one again, in the user's browser. `login_hint` is the address to
    /// suggest, for "sign in again".
    ///
    /// # Errors
    ///
    /// [`ProviderError::Cancelled`] when the user cancelled, in the browser or through `cancel`;
    /// [`ProviderError::MissingPermissions`] when the user unticked permissions the app needs; another
    /// [`ProviderError`] when signing in failed.
    fn sign_in(
        &self,
        login_hint: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<NewAccount, ProviderError>;

    /// Opens an API connection for an account with the secret signing in gave (for Google, the refresh token).
    fn connect(&self, account_id: &str, secret: &str) -> Box<dyn CalendarConnection>;

    /// Turns an event payload stored in the cache back into an event.
    ///
    /// # Errors
    ///
    /// [`ProviderError::Other`] when the payload can't be read.
    fn parse_event(
        &self,
        account_id: &str,
        calendar_id: &str,
        payload: &str,
    ) -> Result<CalendarEvent, ProviderError>;

    /// The colour (#rrggbb) of one of the provider's event colour IDs, or `None` if it's unknown.
    fn event_color(&self, color_id: &str) -> Option<&str>;
}

/// An account that has just signed in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAccount {
    pub account_id: String,
    pub email: String,
    pub display_name: Option<String>,
    /// What the provider needs to reconnect later (for Google, the refresh token).
    pub secret: String,
}

/// API access for one signed-in account. The app keeps one per account and uses it from background threads, so it is
/// `Send + Sync`.
///
/// Which error a call gives, as C#'s Google provider throws them:
/// - [`ProviderError::Cancelled`] when it stopped because `cancel` was set before it had an answer, a retry's wait cut
///   short included;
/// - [`ProviderError::TimedOut`] when no answer came in time; the engine counts it as cancelling when `cancel` is set
///   by then, as C# does;
/// - [`ProviderError::Offline`] for any failure of the HTTP exchange itself (C#'s `HttpRequestException`): no
///   network, a name that doesn't resolve, a refused or dropped connection, a TLS failure, and the same while renewing
///   the sign-in's access token;
/// - [`ProviderError::SignInRequired`] when the provider refuses the saved sign-in, as Google does with `invalid_grant`
///   or with a 401 after the access token was renewed once;
/// - [`ProviderError::SyncTokenExpired`] when the provider says a sync token that was sent is too old (Google's 410);
/// - [`ProviderError::Other`] for anything else it refuses or fails at.
pub trait CalendarConnection: Send + Sync {
    /// Calendar-list changes since `sync_token`, or the whole list when it's `None`.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`]; [`ProviderError::SyncTokenExpired`] when the token is too old.
    fn calendar_changes(
        &self,
        sync_token: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<CalendarListChanges, ProviderError>;

    /// Event changes in one calendar since `sync_token`, or every event when it's `None`. Repeating events come back
    /// as series plus changed or cancelled occurrences, not expanded.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`]; [`ProviderError::SyncTokenExpired`] when the token is too old: sync again without one.
    fn event_changes(
        &self,
        calendar_id: &str,
        sync_token: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<EventChangeSet, ProviderError>;

    /// The provider's own expansion of a repeating event within a time range.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn occurrences(
        &self,
        calendar_id: &str,
        series_id: &str,
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError>;

    /// The provider's own list of what happens in a calendar in a time range, repeating events expanded.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn expanded_events(
        &self,
        calendar_id: &str,
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError>;

    /// Withdraws the app's access to the account at the provider.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn revoke(&self, cancel: &CancellationToken) -> Result<(), ProviderError>;

    /// Creates an event. Returns the cache changes to apply.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn create_event(
        &self,
        calendar_id: &str,
        edit: &EventEdit,
        notify_guests: bool,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError>;

    /// Changes an event, or for a repeating one the occurrences `scope` picks. Returns the cache changes to apply.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn update_event(
        &self,
        target: &EventTarget,
        edit: &EventEdit,
        scope: EditScope,
        notify_guests: bool,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError>;

    /// Deletes an event, or for a repeating one the occurrences `scope` picks. Returns the cache changes to apply.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn delete_event(
        &self,
        target: &EventTarget,
        scope: EditScope,
        notify_guests: bool,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError>;

    /// Answers an invitation (one occurrence, or all of them). Returns the cache changes to apply.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn respond(
        &self,
        target: &EventTarget,
        rsvp: &Rsvp,
        scope: EditScope,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError>;

    /// When people are busy, for the guest availability view, in the order the provider listed them. Addresses are
    /// matched ignoring case, as C#'s dictionary did (.NET's `OrdinalIgnoreCase`): a later entry for the same
    /// address replaces the earlier one's times and keeps its spelling. People whose calendars can't be seen are
    /// marked unknown.
    ///
    /// # Errors
    ///
    /// Any [`ProviderError`].
    fn free_busy(
        &self,
        emails: &[String],
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<(String, FreeBusy)>, ProviderError>;
}

/// Someone's busy times, or `is_unknown` when their calendar isn't visible to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FreeBusy {
    pub busy: Vec<(Timestamp, Timestamp)>,
    pub is_unknown: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarListChanges {
    pub is_full_sync: bool,
    pub changed: Vec<CalendarRecord>,
    pub removed_ids: Vec<String>,
    pub next_sync_token: Option<String>,
}

/// One changed event: its new version, or its removal when `update` is `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventChange {
    pub event_id: String,
    pub update: Option<EventUpdate>,
}

impl EventChange {
    pub fn is_removed(&self) -> bool {
        self.update.is_none()
    }
}

/// A changed event's new version, with the provider's raw payload the cache keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventUpdate {
    pub event: CalendarEvent,
    pub payload: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EventChangeSet {
    pub is_full_sync: bool,
    pub changes: Vec<EventChange>,
    pub next_sync_token: Option<String>,
}

/// Why a provider call failed, each kind with the message the app shows or logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderError {
    /// The provider no longer accepts the account's saved sign-in (C#'s `AccountSignInRequiredException`).
    SignInRequired(String),
    /// No connection to the provider (C#'s `HttpRequestException`).
    Offline(String),
    /// The provider didn't answer in time (C#'s `TaskCanceledException` with nothing cancelled).
    TimedOut(String),
    /// The sync token is too old; the client has to drop its copy and sync everything again (C#'s
    /// `SyncTokenExpiredException`).
    SyncTokenExpired(String),
    /// The work was cancelled through its [`CancellationToken`].
    Cancelled,
    /// The provider refused the request (C#'s `GoogleApiException`): its HTTP status, the reason it gave, and the
    /// whole message, part of which the app shows ("Google Calendar API error 403 (forbidden): ...").
    Refused {
        status: u16,
        reason: Option<String>,
        message: String,
    },
    /// The user didn't grant every permission the app needs when signing in (C#'s `MissingPermissionsException`).
    MissingPermissions(Vec<String>),
    /// Anything else the provider refused or failed at.
    Other(String),
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SignInRequired(message)
            | Self::Offline(message)
            | Self::TimedOut(message)
            | Self::SyncTokenExpired(message)
            | Self::Other(message)
            | Self::Refused { message, .. } => f.write_str(message),
            Self::MissingPermissions(missing) => {
                write!(f, "Missing permissions: {}", missing.join(", "))
            }
            Self::Cancelled => f.write_str("The operation was canceled."),
        }
    }
}

impl std::error::Error for ProviderError {}

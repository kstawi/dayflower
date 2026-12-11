// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Makes changes to events at the provider and shows them at once: the events the provider sends back go straight
//! into the cache, and a sync follows to pick up anything else the change caused. Also the guest suggestions and
//! free/busy the editor asks for. Ported from `EventEditService.cs`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use dayflower_core::editing::{EditScope, EventEdit, EventTarget, Rsvp};
use dayflower_core::model::AccountState;
use dayflower_core::providers::{
    CalendarConnection, CancellationToken, EventChange, FreeBusy, ProviderError,
};
use dayflower_core::security::SecretError;
use dayflower_core::storage::StoreError;
use dayflower_core::text::to_upper_invariant;
use jiff::{SignedDuration, Timestamp};
use tracing::{error, warn};

use crate::AppServices;
use crate::sync::SyncCoordinator;

/// Why a change didn't go through, worded for the user: C#'s `EditFailedException`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFailed {
    pub title: String,
    pub message: String,
}

impl EditFailed {
    fn new(title: &str, message: impl Into<String>) -> Self {
        Self {
            title: title.to_owned(),
            message: message.into(),
        }
    }

    /// The offline check, which comes before anything is asked or sent.
    pub(crate) fn offline() -> Self {
        Self::new(
            "You're offline",
            "Changes need an internet connection. Your calendar is still here to look at.",
        )
    }
}

impl fmt::Display for EditFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.title, self.message)
    }
}

impl std::error::Error for EditFailed {}

/// Someone who has been on the user's events, for guest suggestions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownPerson {
    pub email: String,
    pub name: Option<String>,
}

/// What went wrong under a change, before it's worded for the user.
enum Failure {
    Provider(ProviderError),
    Store(StoreError),
    Secret(SecretError),
    /// The account's provider isn't one this app has (C#'s `KeyNotFoundException`).
    UnknownProvider(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Provider(e) => e.fmt(f),
            Self::Store(e) => e.fmt(f),
            Self::Secret(e) => e.fmt(f),
            Self::UnknownProvider(id) => write!(f, "No provider {id}."),
        }
    }
}

impl From<ProviderError> for Failure {
    fn from(e: ProviderError) -> Self {
        Self::Provider(e)
    }
}

impl From<StoreError> for Failure {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

impl From<SecretError> for Failure {
    fn from(e: SecretError) -> Self {
        Self::Secret(e)
    }
}

type Connections = HashMap<String, (Vec<u8>, Arc<dyn CalendarConnection>)>;

/// C#'s `EventEditService`.
pub struct EventEditService {
    services: Arc<AppServices>,
    sync: Arc<SyncCoordinator>,
    on_changed: Box<dyn Fn() + Send + Sync>,
    /// A connection per account, made again when its saved sign-in changes.
    connections: Mutex<Connections>,
    people: Mutex<Option<Vec<KnownPerson>>>,
}

impl EventEditService {
    /// `on_changed` is told once a change is in the cache (C#'s `Changed`), so the views reload.
    pub fn new(
        services: Arc<AppServices>,
        sync: Arc<SyncCoordinator>,
        on_changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            services,
            sync,
            on_changed: Box::new(on_changed),
            connections: Mutex::new(HashMap::new()),
            people: Mutex::new(None),
        }
    }

    /// # Errors
    ///
    /// [`EditFailed`] with what to tell the user.
    pub fn create(
        &self,
        account_id: &str,
        calendar_id: &str,
        edit: &EventEdit,
        notify_guests: bool,
    ) -> Result<(), EditFailed> {
        self.run(account_id, calendar_id, "create", |c, cancel| {
            c.create_event(calendar_id, edit, notify_guests, cancel)
        })
    }

    /// # Errors
    ///
    /// [`EditFailed`] with what to tell the user.
    pub fn update(
        &self,
        target: &EventTarget,
        edit: &EventEdit,
        scope: EditScope,
        notify_guests: bool,
    ) -> Result<(), EditFailed> {
        self.run(
            &target.event.key.account_id,
            target.calendar_id(),
            "update",
            |c, cancel| c.update_event(target, edit, scope, notify_guests, cancel),
        )
    }

    /// # Errors
    ///
    /// [`EditFailed`] with what to tell the user.
    pub fn delete(
        &self,
        target: &EventTarget,
        scope: EditScope,
        notify_guests: bool,
    ) -> Result<(), EditFailed> {
        self.run(
            &target.event.key.account_id,
            target.calendar_id(),
            "delete",
            |c, cancel| c.delete_event(target, scope, notify_guests, cancel),
        )
    }

    /// # Errors
    ///
    /// [`EditFailed`] with what to tell the user.
    pub fn respond(
        &self,
        target: &EventTarget,
        rsvp: &Rsvp,
        scope: EditScope,
    ) -> Result<(), EditFailed> {
        self.run(
            &target.event.key.account_id,
            target.calendar_id(),
            "respond",
            |c, cancel| c.respond(target, rsvp, scope, cancel),
        )
    }

    /// When the given people are busy, seen from `account_id`; `None` when it can't be found out (offline, or a
    /// failure, which is logged), or when `cancel` stopped it.
    pub fn free_busy(
        &self,
        account_id: &str,
        emails: &[String],
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Option<Vec<(String, FreeBusy)>> {
        if emails.is_empty() || !self.services.platform.is_online() {
            return None;
        }
        let found = self
            .connect(account_id)
            .and_then(|c| Ok(c.free_busy(emails, from, to, cancel)?));
        match found {
            Ok(found) => Some(found),
            // C# lets the cancelling through to the editor, which drops the lookup.
            Err(Failure::Provider(ProviderError::Cancelled)) => None,
            Err(e) => {
                warn!(error = %e, "Free/busy lookup failed");
                None
            }
        }
    }

    /// People from the user's events over the past and coming 180 days, most frequent first, the user's own
    /// accounts left out; addresses are matched ignoring case, keeping the first spelling and the latest name.
    /// Kept until the next change.
    ///
    /// # Errors
    ///
    /// The cache failing, as C# throws.
    pub fn known_people(&self) -> Result<Vec<KnownPerson>, StoreError> {
        if let Some(people) = &*self.people.lock().unwrap_or_else(PoisonError::into_inner) {
            return Ok(people.clone());
        }

        let store = &self.services.store;
        let now = self.services.platform.now();
        let days = SignedDuration::from_hours(180 * 24);
        let own: Vec<String> = store
            .accounts()?
            .iter()
            .map(|a| to_upper_invariant(&a.email))
            .collect();
        let mut seen: Vec<(KnownPerson, usize)> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        let from = now.checked_sub(days).unwrap_or(Timestamp::MIN);
        let to = now.checked_add(days).unwrap_or(Timestamp::MAX);
        for stored in store.events(from, to)? {
            let Some(provider) = self.services.provider(&stored.provider_id) else {
                continue;
            };
            let Ok(event) = provider.parse_event(
                &stored.key.account_id,
                &stored.key.calendar_id,
                &stored.payload,
            ) else {
                continue;
            };
            for a in &event.attendees {
                let Some(email) = a.email.as_deref().filter(|e| !e.is_empty()) else {
                    continue;
                };
                let key = to_upper_invariant(email);
                if a.is_resource || own.contains(&key) {
                    continue;
                }
                match index.get(&key) {
                    Some(&i) => {
                        let (person, count) = &mut seen[i];
                        if a.display_name.is_some() {
                            person.name.clone_from(&a.display_name);
                        }
                        *count += 1;
                    }
                    None => {
                        index.insert(key, seen.len());
                        seen.push((
                            KnownPerson {
                                email: email.to_owned(),
                                name: a.display_name.clone(),
                            },
                            1,
                        ));
                    }
                }
            }
        }

        // Stable, as LINQ's OrderByDescending is.
        seen.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        let people: Vec<KnownPerson> = seen.into_iter().map(|(p, _)| p).collect();
        *self.people.lock().unwrap_or_else(PoisonError::into_inner) = Some(people.clone());
        Ok(people)
    }

    fn run(
        &self,
        account_id: &str,
        calendar_id: &str,
        what: &str,
        action: impl FnOnce(
            &dyn CalendarConnection,
            &CancellationToken,
        ) -> Result<Vec<EventChange>, ProviderError>,
    ) -> Result<(), EditFailed> {
        if !self.services.platform.is_online() {
            return Err(EditFailed::offline());
        }

        let result = self.connect(account_id).and_then(|connection| {
            // Writes aren't cancelled, as C# passes CancellationToken.None.
            let changes = action(&*connection, &CancellationToken::new())?;
            self.services
                .store
                .apply_local_changes(account_id, calendar_id, &changes)?;
            Ok(())
        });
        let result = result.map_err(|failure| self.worded(account_id, what, failure));
        // Whatever happened, the next sync brings the cache in line with the provider.
        self.sync.request();
        result?;

        *self.people.lock().unwrap_or_else(PoisonError::into_inner) = None;
        (self.on_changed)();
        Ok(())
    }

    /// The failure worded for the user, as C#'s catch blocks word it.
    fn worded(&self, account_id: &str, what: &str, failure: Failure) -> EditFailed {
        match failure {
            Failure::Provider(ProviderError::SignInRequired(reason)) => {
                warn!(what, %reason, "Can't change the event: the account needs signing in again");
                if let Err(error) = self
                    .services
                    .store
                    .set_account_state(account_id, AccountState::NeedsSignIn)
                {
                    // C# lets this error through in place of the message below; logged instead (an accepted
                    // difference, 2026-12-11).
                    error!(%error, "Couldn't mark the account as needing sign-in");
                }
                EditFailed::new(
                    "Sign in again",
                    "Google stopped accepting this account's saved sign-in. Sign in again from the side pane, then try once more.",
                )
            }
            Failure::Provider(ProviderError::Refused {
                status, message, ..
            }) => {
                warn!(what, status, %message, "Google refused the change");
                match status {
                    403 => EditFailed::new(
                        "Google didn't allow that",
                        explain(
                            &message,
                            "You may not have permission to change this event.",
                        ),
                    ),
                    404 | 410 => EditFailed::new(
                        "The event is gone",
                        "It was deleted or moved elsewhere. Dayflower is syncing to catch up.",
                    ),
                    _ => EditFailed::new(
                        "Google couldn't save that",
                        explain(&message, "Try again in a moment."),
                    ),
                }
            }
            Failure::Provider(ProviderError::Offline(reason)) => {
                warn!(what, %reason, "Couldn't reach Google");
                EditFailed::new(
                    "Couldn't reach Google",
                    "Check your internet connection and try again.",
                )
            }
            other => {
                error!(what, error = %other, "Couldn't change the event");
                // The error's own wording, where C# shows .NET's (an accepted difference, 2026-12-11).
                EditFailed::new("Something went wrong", other.to_string())
            }
        }
    }

    /// A connection per account, made again when its saved sign-in changes.
    fn connect(&self, account_id: &str) -> Result<Arc<dyn CalendarConnection>, Failure> {
        let secret = self
            .services
            .store
            .account_secret(account_id)?
            .ok_or_else(|| {
                ProviderError::SignInRequired("The account has no saved sign-in.".to_owned())
            })?;
        let mut connections = self
            .connections
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((known, connection)) = connections.get(account_id)
            && *known == secret
        {
            return Ok(connection.clone());
        }
        let provider_id = account_id.split(':').next().unwrap_or_default();
        let provider = self
            .services
            .provider(provider_id)
            .ok_or_else(|| Failure::UnknownProvider(provider_id.to_owned()))?;
        let plain = self.services.protector.unprotect(&secret)?;
        let connection: Arc<dyn CalendarConnection> =
            Arc::from(provider.connect(account_id, &plain));
        connections.insert(account_id.to_owned(), (secret, connection.clone()));
        Ok(connection)
    }
}

/// "Google says: …" with what Google said after the first ": " of its message, or `fallback`.
fn explain(message: &str, fallback: &str) -> String {
    match message.split_once(": ") {
        Some((_, detail)) if !detail.is_empty() => format!("Google says: {detail}"),
        _ => fallback.to_owned(),
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The accounts and calendars in the side pane, adding and removing accounts, showing and hiding calendars, the sync
//! status line and the message bar. Ported from `AccountsViewModel.cs`; the window draws [`AccountsView`] and calls
//! back in.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use dayflower_core::model::{AccountRecord, AccountState};
use dayflower_core::providers::{CalendarProvider, CancellationToken, NewAccount, ProviderError};
use dayflower_core::storage::StoreError;
use dayflower_core::sync::SyncOutcome;
use tracing::{error, info, warn};

use crate::actions::Dialogs;
use crate::sync::{SyncCoordinator, SyncResult};
use crate::{AppServices, Culture, Rgb, parse_color};

/// The only provider there is; C# signs in with Google by name too.
const GOOGLE: &str = "google";

/// A sign-in in the browser is given up after this long.
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// Removing an account waits this long for the provider to withdraw Dayflower's access, then goes on.
const REVOKE_TIMEOUT: Duration = Duration::from_secs(10);

/// How a message reads: good news and information hide on their own, warnings and errors stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    Informational,
    Success,
    Warning,
    Error,
}

/// The message bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Message {
    pub severity: Severity,
    pub title: String,
    pub text: String,
    /// Counts up with each message: [`Accounts::hide_message`] hides only the one it was given.
    pub number: u64,
    /// Whether it hides on its own after six seconds: the window's timer then calls [`Accounts::hide_message`].
    pub hides_by_itself: bool,
}

/// One account in the side pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountView {
    pub id: String,
    pub email: String,
    pub needs_sign_in: bool,
    pub calendars: Vec<CalendarView>,
}

impl AccountView {
    /// The warning under an account that needs signing in again.
    pub fn sign_in_message(&self) -> String {
        format!(
            "Google stopped accepting the saved sign-in for {}.",
            self.email
        )
    }
}

/// One calendar in the side pane, with its colour and show/hide checkbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarView {
    pub account_id: String,
    pub id: String,
    pub name: String,
    pub color: Rgb,
    pub is_visible: bool,
}

/// What the side pane shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AccountsView {
    pub accounts: Vec<AccountView>,
    pub is_signing_in: bool,
    /// The message bar, while it's open.
    pub message: Option<Message>,
    pub sync_status: String,
}

impl AccountsView {
    pub fn has_accounts(&self) -> bool {
        !self.accounts.is_empty()
    }
}

#[derive(Default)]
struct State {
    view: AccountsView,
    /// What the list was built from, so a sync every two minutes doesn't rebuild it under the pointer.
    signature: Option<String>,
    messages: u64,
    /// The sign-in running, to cancel.
    sign_in: Option<CancellationToken>,
}

/// C#'s `AccountsViewModel`.
pub struct Accounts {
    services: Arc<AppServices>,
    sync: Arc<SyncCoordinator>,
    dialogs: Arc<dyn Dialogs>,
    culture: Arc<dyn Culture>,
    on_changed: Box<dyn Fn() + Send + Sync>,
    on_calendars_changed: Box<dyn Fn() + Send + Sync>,
    state: Mutex<State>,
    /// The sign-in and revoke limits; tests shorten them.
    limits: Mutex<(Duration, Duration)>,
}

impl Accounts {
    /// `on_changed` is told when [`Self::view`] changed; `on_calendars_changed` when accounts or calendars changed,
    /// or a calendar was shown or hidden (C#'s `CalendarsChanged`: the reminders replan and the views reload).
    pub fn new(
        services: Arc<AppServices>,
        sync: Arc<SyncCoordinator>,
        dialogs: Arc<dyn Dialogs>,
        culture: Arc<dyn Culture>,
        on_changed: impl Fn() + Send + Sync + 'static,
        on_calendars_changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            services,
            sync,
            dialogs,
            culture,
            on_changed: Box::new(on_changed),
            on_calendars_changed: Box::new(on_calendars_changed),
            state: Mutex::new(State::default()),
            limits: Mutex::new((SIGN_IN_TIMEOUT, REVOKE_TIMEOUT)),
        }
    }

    /// Shortens the sign-in and revoke limits, for tests of what happens when they run out.
    #[cfg(test)]
    pub(crate) fn set_limits(&self, sign_in: Duration, revoke: Duration) {
        *self.limits.lock().unwrap_or_else(PoisonError::into_inner) = (sign_in, revoke);
    }

    fn limits(&self) -> (Duration, Duration) {
        *self.limits.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the side pane shows now.
    pub fn view(&self) -> AccountsView {
        self.state().view.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state());
        (self.on_changed)();
    }

    /// Reads the accounts and calendars, rebuilding the list only when something it shows changed (not a calendar's
    /// visibility, which its checkbox already shows).
    ///
    /// # Errors
    ///
    /// The cache failing, as C# throws.
    pub fn load(&self) -> Result<(), StoreError> {
        let accounts = self.services.store.accounts()?;
        let calendars = self.services.store.calendars(None)?;
        let signature = accounts
            .iter()
            .map(|a| format!("{}:{:?}", a.id, a.state))
            .chain(calendars.iter().map(|c| {
                format!(
                    "{}/{}/{}/{}",
                    c.account_id,
                    c.id,
                    c.name,
                    c.background_color.as_deref().unwrap_or_default()
                )
            }))
            .collect::<Vec<_>>()
            .join("|");
        let mut state = self.state();
        if state.signature.as_ref() == Some(&signature) {
            return Ok(());
        }
        state.signature = Some(signature);
        state.view.accounts = accounts
            .iter()
            .map(|a| AccountView {
                id: a.id.clone(),
                email: a.email.clone(),
                needs_sign_in: a.state == AccountState::NeedsSignIn,
                calendars: calendars
                    .iter()
                    .filter(|c| c.account_id == a.id)
                    .map(|c| CalendarView {
                        account_id: c.account_id.clone(),
                        id: c.id.clone(),
                        name: c.name.clone(),
                        color: parse_color(c.background_color.as_deref()),
                        is_visible: c.is_visible,
                    })
                    .collect(),
            })
            .collect();
        drop(state);
        (self.on_changed)();
        (self.on_calendars_changed)();
        Ok(())
    }

    /// Adds an account: signs in through the browser.
    pub fn add_account(&self) {
        self.sign_in(None);
    }

    /// Signs an account in again, suggesting its address to the browser.
    pub fn sign_in_again(&self, account_id: &str) {
        let email = self
            .state()
            .view
            .accounts
            .iter()
            .find(|a| a.id == account_id)
            .map(|a| a.email.clone());
        if let Some(email) = email {
            self.sign_in(Some(&email));
        }
    }

    /// Stops the sign-in running.
    pub fn cancel_sign_in(&self) {
        if let Some(token) = &self.state().sign_in {
            token.cancel();
        }
    }

    /// Signs in through the browser and saves the account, then waits for the sync that downloads its calendars; the
    /// "signing in" bar stays up until that sync finishes, as in C# (kept for parity, docs/RUST-PORT.md section 7).
    fn sign_in(&self, login_hint: Option<&str>) {
        let Some(provider) = self
            .services
            .provider(GOOGLE)
            .filter(|p| p.is_configured())
            .cloned()
        else {
            self.show_message(
                Severity::Error,
                "Can't sign in",
                "This build of Dayflower has no Google sign-in client. See docs/google-cloud-setup.md.",
                false,
            );
            return;
        };

        let token = CancellationToken::new();
        {
            let mut state = self.state();
            // Fixed by decision: one sign-in at a time; C#'s second sign-in shared the first's cancellation and
            // failed in its clean-up. While one waits in the browser the window disables Add account and Sign in
            // (`AccountsView::is_signing_in`; decided 2026-12-11); one asked for anyway is ignored.
            if state.sign_in.is_some() {
                return;
            }
            state.sign_in = Some(token.clone());
            state.view.message = None;
            state.view.is_signing_in = true;
        }
        // Ends the sign-in however this ends, a panic included, as C# does in `finally`; otherwise Add account and
        // Sign in would stay disabled.
        let _ended = SignInEnded(self);
        (self.on_changed)();

        match self.signed_in(&provider, login_hint, &token) {
            Ok(()) => {}
            Err(ProviderError::Cancelled | ProviderError::TimedOut(_)) => self.show_message(
                Severity::Informational,
                "Sign-in cancelled",
                "Nothing was changed.",
                false,
            ),
            Err(ProviderError::MissingPermissions(_)) => self.show_message(
                Severity::Warning,
                "Calendar access is needed",
                "Dayflower needs to see your calendar list and events. Sign in again and leave those boxes ticked.",
                false,
            ),
            Err(other) => {
                error!(error = %other, "Sign-in failed");
                // The error's own wording, where C# shows .NET's (an accepted difference, 2026-12-11).
                self.show_message(Severity::Error, "Couldn't sign in", &other.to_string(), false);
            }
        }
    }

    fn signed_in(
        &self,
        provider: &Arc<dyn CalendarProvider>,
        login_hint: Option<&str>,
        token: &CancellationToken,
    ) -> Result<(), ProviderError> {
        let account = with_timeout(self.limits().0, Some(token), {
            let provider = provider.clone();
            let hint = login_hint.map(str::to_owned);
            let token = token.clone();
            move || provider.sign_in(hint.as_deref(), &token)
        })
        .unwrap_or(Err(ProviderError::Cancelled))?;

        let existing = self
            .state()
            .view
            .accounts
            .iter()
            .any(|a| a.id == account.account_id);
        self.save(provider.id(), &account)
            .map_err(ProviderError::Other)?;
        info!(account = %account.account_id, "Signed in");
        self.load()
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        self.show_message(
            Severity::Success,
            if existing {
                "Signed in again"
            } else {
                "Account added"
            },
            &format!("{}: downloading calendars…", account.email),
            true,
        );
        self.sync.sync_now().wait();
        Ok(())
    }

    fn save(&self, provider_id: &str, account: &NewAccount) -> Result<(), String> {
        let secret = self
            .services
            .protector
            .protect(&account.secret)
            .map_err(|e| e.to_string())?;
        self.services
            .store
            .save_account(
                &AccountRecord {
                    id: account.account_id.clone(),
                    provider_id: provider_id.to_owned(),
                    email: account.email.clone(),
                    display_name: account.display_name.clone(),
                    sort_order: 0,
                    state: AccountState::Ok,
                    last_synced_utc: None,
                },
                &secret,
            )
            .map_err(|e| e.to_string())
    }

    /// Removes an account once the user confirms: withdraws Dayflower's access at the provider (giving up after ten
    /// seconds, and going on whatever happened), then forgets the account and its events.
    pub fn remove(&self, account_id: &str) {
        let Some(email) = self
            .state()
            .view
            .accounts
            .iter()
            .find(|a| a.id == account_id)
            .map(|a| a.email.clone())
        else {
            return;
        };
        if !self.dialogs.confirm(
            &format!("Remove {email}?"),
            "Dayflower forgets this account and the events it saved on this PC. Nothing changes in your Google calendar.",
            "Remove",
        ) {
            return;
        }

        // Withdraw Dayflower's access at Google too, but don't let a network problem keep the account here.
        if let Err(error) = self.revoke(account_id) {
            warn!(account = account_id, %error, "Couldn't revoke access");
        }
        if let Err(error) = self.services.store.remove_account(account_id) {
            // C# lets this error through; logged instead (an accepted difference, 2026-12-11).
            error!(account = account_id, %error, "Couldn't remove the account");
            return;
        }
        info!(account = account_id, "Removed");
        if let Err(error) = self.load() {
            error!(%error, "Couldn't read the accounts");
        }
    }

    fn revoke(&self, account_id: &str) -> Result<(), String> {
        let Some(secret) = self
            .services
            .store
            .account_secret(account_id)
            .map_err(|e| e.to_string())?
        else {
            return Ok(());
        };
        let provider = self
            .services
            .provider(GOOGLE)
            .cloned()
            .ok_or("No Google provider.")?;
        let secret = self
            .services
            .protector
            .unprotect(&secret)
            .map_err(|e| e.to_string())?;
        let account_id = account_id.to_owned();
        // The request already sent goes on in the background after the ten seconds, until it's answered or times
        // out (decided 2026-12-08); C# dropped it at once.
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        with_timeout(self.limits().1, Some(&stop), move || {
            provider.connect(&account_id, &secret).revoke(&cancel)
        })
        .ok_or("Timed out.")?
        .map_err(|e| e.to_string())
    }

    /// Shows or hides a calendar.
    pub fn set_calendar_visible(&self, account_id: &str, calendar_id: &str, visible: bool) {
        self.change(|state| {
            for calendar in state
                .view
                .accounts
                .iter_mut()
                .flat_map(|a| &mut a.calendars)
            {
                if calendar.account_id == account_id && calendar.id == calendar_id {
                    calendar.is_visible = visible;
                }
            }
        });
        match self
            .services
            .store
            .set_calendar_visible(account_id, calendar_id, visible)
        {
            Ok(()) => (self.on_calendars_changed)(),
            // C# loses this error, as nothing waits for it; logged here.
            Err(error) => error!(%error, "Couldn't show or hide the calendar"),
        }
    }

    /// A sync started.
    pub fn sync_started(&self) {
        self.change(|state| state.view.sync_status = "Syncing…".to_owned());
    }

    /// A sync pass finished: reads the accounts again and says how it went.
    pub fn sync_completed(&self, result: &SyncResult) {
        if let Err(error) = self.load() {
            error!(%error, "Couldn't read the accounts");
        }
        let time = self
            .culture
            .short_time(crate::clock(&*self.services.platform));
        let status = match result {
            Ok(report) if report.accounts.is_empty() => String::new(),
            Ok(report) if report.is_offline() => {
                "Offline. Showing events saved on this PC.".to_owned()
            }
            Ok(report)
                if report.accounts.iter().any(|a| {
                    matches!(a.outcome, SyncOutcome::Failed | SyncOutcome::PartlySynced)
                }) =>
            {
                format!("Synced at {time}, with problems. See the log.")
            }
            Ok(_) => format!("Synced at {time}"),
            // Fixed by decision: C# never reported a pass that failed, so this stayed on "Syncing…"; the wording
            // decided 2026-12-11.
            Err(_) => format!("Couldn't sync at {time}. See the log."),
        };
        self.change(|state| {
            state.view.sync_status = status;
            let downloading = state
                .view
                .message
                .as_ref()
                .is_some_and(|m| m.text.ends_with("downloading calendars…"));
            if !state.view.is_signing_in && downloading {
                state.view.message = None;
            }
        });
    }

    /// Hides message `number`, if it's still the one showing (the window's six-second timer).
    pub fn hide_message(&self, number: u64) {
        self.change(|state| {
            if state
                .view
                .message
                .as_ref()
                .is_some_and(|m| m.number == number)
            {
                state.view.message = None;
            }
        });
    }

    /// Shows a message. Good news and information close on their own after a few seconds, unless `stays` (closed by
    /// whoever shows it); warnings and errors stay until the user closes them.
    fn show_message(&self, severity: Severity, title: &str, text: &str, stays: bool) {
        self.change(|state| {
            state.messages += 1;
            state.view.message = Some(Message {
                severity,
                title: title.to_owned(),
                text: text.to_owned(),
                number: state.messages,
                hides_by_itself: !stays
                    && matches!(severity, Severity::Success | Severity::Informational),
            });
        });
    }
}

/// Ends a sign-in when dropped. A panic in `on_changed` is logged here, not let through (it could be one during an
/// unwind, which would end the app).
struct SignInEnded<'a>(&'a Accounts);

impl Drop for SignInEnded<'_> {
    fn drop(&mut self) {
        let ended = catch_unwind(AssertUnwindSafe(|| {
            self.0.change(|state| {
                state.view.is_signing_in = false;
                state.sign_in = None;
            });
        }));
        if let Err(panic) = ended {
            error!(
                panic = crate::sync::message(panic.as_ref()),
                "The side pane's callback panicked"
            );
        }
    }
}

/// Runs `work` on a thread of its own and waits for it at most `limit`; past that, sets `cancel` (if given) and
/// returns `None` while the work finishes in the background.
fn with_timeout<T: Send + 'static>(
    limit: Duration,
    cancel: Option<&CancellationToken>,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (done, result) = mpsc::channel();
    thread::spawn(move || {
        let _ = done.send(work());
    });
    match result.recv_timeout(limit) {
        Ok(value) => Some(value),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
            if let Some(cancel) = cancel {
                cancel.cancel();
            }
            None
        }
    }
}

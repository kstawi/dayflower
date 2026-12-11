// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `AccountsViewModel.cs`: the side pane's list, signing in and removing accounts, showing and hiding calendars, the
//! sync status line and the message bar.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dayflower_core::model::AccountState;
use dayflower_core::providers::{NewAccount, ProviderError};
use dayflower_core::storage::{CalendarStore, StoreError};
use dayflower_core::sync::{AccountSyncResult, SyncError, SyncOutcome, SyncReport};

use super::common::*;
use crate::accounts::{Accounts, Message, Severity};
use crate::sync::{SyncCoordinator, SyncFailure, SyncListener, SyncResult};

struct Pane {
    world: World,
    dialogs: Arc<TestDialogs>,
    accounts: Arc<Accounts>,
    calendars_changed: Arc<AtomicUsize>,
    /// Lets each sync pass finish.
    passes: Sender<()>,
}

/// Tells the side pane about syncs, as the app does.
struct ToPane(Arc<Mutex<Option<Arc<Accounts>>>>);

impl SyncListener for ToPane {
    fn started(&self) {
        if let Some(pane) = &*self.0.lock().unwrap() {
            pane.sync_started();
        }
    }

    fn completed(&self, result: &SyncResult) {
        let pane = self.0.lock().unwrap().clone();
        if let Some(pane) = pane {
            pane.sync_completed(result);
        }
    }
}

fn pane() -> Pane {
    let world = World::new("2026-11-06T09:00:00+01:00");
    let dialogs = Arc::new(TestDialogs::default());
    let (passes, next): (Sender<()>, Receiver<()>) = mpsc::channel();
    let next = Mutex::new(next);
    let target = Arc::new(Mutex::new(None));
    let sync = Arc::new(SyncCoordinator::new(
        Box::new(move |_| {
            next.lock().unwrap().recv().unwrap();
            Ok(SyncReport {
                accounts: Vec::new(),
            })
        }),
        world.platform.clone(),
        ToPane(target.clone()),
    ));
    let calendars_changed = Arc::new(AtomicUsize::new(0));
    let counted = calendars_changed.clone();
    let accounts = Arc::new(Accounts::new(
        world.services.clone(),
        sync,
        dialogs.clone(),
        Arc::new(TestCulture),
        || {},
        move || {
            counted.fetch_add(1, Ordering::SeqCst);
        },
    ));
    *target.lock().unwrap() = Some(accounts.clone());
    Pane {
        world,
        dialogs,
        accounts,
        calendars_changed,
        passes,
    }
}

impl Pane {
    fn message(&self) -> Option<Message> {
        self.accounts.view().message
    }

    fn says(&self) -> Option<(Severity, String, String, bool)> {
        self.message()
            .map(|m| (m.severity, m.title, m.text, m.hides_by_itself))
    }

    fn sign_ins(&self) -> usize {
        self.world
            .provider
            .calls()
            .iter()
            .filter(|c| matches!(c, Call::SignIn(_)))
            .count()
    }
}

fn says(
    severity: Severity,
    title: &str,
    text: &str,
    hides: bool,
) -> Option<(Severity, String, String, bool)> {
    Some((severity, title.to_owned(), text.to_owned(), hides))
}

fn new_account() -> NewAccount {
    NewAccount {
        account_id: "google:9".to_owned(),
        email: "new@example.com".to_owned(),
        display_name: Some("New".to_owned()),
        secret: "refresh".to_owned(),
    }
}

#[test]
fn the_list_is_rebuilt_only_when_what_it_shows_changed() {
    let p = pane();
    p.world.account(ME, "me@example.com");
    p.world.calendar(ME, "primary", true);
    p.accounts.load().unwrap();
    let view = p.accounts.view();
    assert!(view.has_accounts());
    assert_eq!(view.accounts[0].calendars[0].name, "Me");
    assert_eq!(p.calendars_changed.load(Ordering::SeqCst), 1);
    p.accounts.load().unwrap();
    assert_eq!(p.calendars_changed.load(Ordering::SeqCst), 1);

    p.accounts.set_calendar_visible(ME, "primary", false);
    assert!(!p.world.store.calendars(None).unwrap()[0].is_visible);
    assert!(!p.accounts.view().accounts[0].calendars[0].is_visible);
    assert_eq!(p.calendars_changed.load(Ordering::SeqCst), 2);
    p.accounts.load().unwrap();
    assert_eq!(p.calendars_changed.load(Ordering::SeqCst), 2);

    p.world
        .store
        .set_account_state(ME, AccountState::NeedsSignIn)
        .unwrap();
    p.accounts.load().unwrap();
    let account = &p.accounts.view().accounts[0];
    assert!(account.needs_sign_in);
    assert_eq!(
        account.sign_in_message(),
        "Google stopped accepting the saved sign-in for me@example.com."
    );
    assert_eq!(p.calendars_changed.load(Ordering::SeqCst), 3);
}

/// The signing-in bar stays up until the first sync finishes, as in C# (kept for parity, docs/RUST-PORT.md
/// section 7, AccountsViewModel.cs:140 and :158).
#[test]
fn an_added_account_is_saved_and_the_bar_stays_up_through_its_first_sync() {
    let p = pane();
    p.world
        .provider
        .sign_ins
        .lock()
        .unwrap()
        .push_back(Ok(new_account()));
    std::thread::scope(|scope| {
        let adding = scope.spawn(|| p.accounts.add_account());
        eventually(|| p.message().is_some());
        assert!(p.accounts.view().is_signing_in);
        assert_eq!(
            p.says(),
            says(
                Severity::Success,
                "Account added",
                "new@example.com: downloading calendars…",
                false
            )
        );
        p.passes.send(()).unwrap();
        adding.join().unwrap();
    });
    let view = p.accounts.view();
    assert!(!view.is_signing_in);
    // The sync finished while still signing in, so "downloading calendars…" stays until the next one.
    assert!(view.message.is_some());
    // The stand-in sync reports no accounts.
    assert_eq!(view.sync_status, "");
    let account = &p.world.store.accounts().unwrap()[0];
    assert_eq!(
        (account.id.as_str(), account.provider_id.as_str()),
        ("google:9", "google")
    );
    assert_eq!(
        p.world.store.account_secret("google:9").unwrap().unwrap(),
        b"refresh"
    );
    assert_eq!(p.world.provider.calls()[0], Call::SignIn(None));

    // Signing in again suggests the address, and says so.
    p.world
        .provider
        .sign_ins
        .lock()
        .unwrap()
        .push_back(Ok(new_account()));
    p.passes.send(()).unwrap();
    p.accounts.sign_in_again("google:9");
    assert_eq!(
        p.says(),
        says(
            Severity::Success,
            "Signed in again",
            "new@example.com: downloading calendars…",
            false
        )
    );
    assert!(
        p.world
            .provider
            .calls()
            .contains(&Call::SignIn(Some("new@example.com".to_owned())))
    );

    // The next sync hides it, once no sign-in runs.
    p.world.platform.set("2026-11-06T09:05:00+01:00");
    p.accounts.sync_completed(&Ok(SyncReport {
        accounts: Vec::new(),
    }));
    assert!(p.message().is_none());
}

#[test]
fn a_sign_in_that_doesnt_finish_says_why() {
    let p = pane();
    let tried = |answer: Result<NewAccount, ProviderError>| {
        p.world.provider.sign_ins.lock().unwrap().push_back(answer);
        p.accounts.add_account();
        assert!(!p.accounts.view().is_signing_in);
        p.says()
    };
    let cancelled = says(
        Severity::Informational,
        "Sign-in cancelled",
        "Nothing was changed.",
        true,
    );
    assert_eq!(tried(Err(ProviderError::Cancelled)), cancelled);
    assert_eq!(
        tried(Err(ProviderError::TimedOut(
            "The request timed out.".to_owned()
        ))),
        cancelled
    );
    assert_eq!(
        tried(Err(ProviderError::MissingPermissions(vec![
            "calendar".to_owned()
        ]))),
        says(
            Severity::Warning,
            "Calendar access is needed",
            "Dayflower needs to see your calendar list and events. Sign in again and leave those boxes ticked.",
            false
        )
    );
    // The error's own wording, where C# shows .NET's (an accepted difference, 2026-12-11).
    assert_eq!(
        tried(Err(ProviderError::Offline(
            "No such host is known.".to_owned()
        ))),
        says(
            Severity::Error,
            "Couldn't sign in",
            "No such host is known.",
            false
        )
    );
    assert!(p.world.store.accounts().unwrap().is_empty());

    p.world.provider.configured.store(false, Ordering::Relaxed);
    p.accounts.add_account();
    assert_eq!(
        p.says(),
        says(
            Severity::Error,
            "Can't sign in",
            "This build of Dayflower has no Google sign-in client. See docs/google-cloud-setup.md.",
            false
        )
    );
}

/// Runs `add_account` on its own thread and `while_running` beside it, failing if it takes over `limit`. How long it
/// took from its start (at least as long as its time limit ran), and from the end of `while_running` (no longer than
/// it took to stop after a Cancel).
fn add_account_within(
    p: &Pane,
    limit: Duration,
    while_running: impl FnOnce(),
) -> (Duration, Duration) {
    let accounts = p.accounts.clone();
    let spawned = Instant::now();
    let adding = std::thread::spawn(move || accounts.add_account());
    while_running();
    let after = Instant::now();
    while !adding.is_finished() {
        assert!(spawned.elapsed() < limit, "the sign-in didn't stop");
        std::thread::sleep(Duration::from_millis(5));
    }
    (spawned.elapsed(), after.elapsed())
}

#[test]
fn a_sign_in_waiting_in_the_browser_can_be_cancelled_and_gives_up_by_itself() {
    let p = pane();
    let (_release, hold) = mpsc::channel::<()>();
    *p.world.provider.hold.lock().unwrap() = Some(hold);
    let (_, took) = add_account_within(&p, Duration::from_secs(30), || {
        eventually(|| p.sign_ins() == 1);
        p.accounts.cancel_sign_in();
    });
    // Ended soon after Cancel, long before the time limit (five minutes).
    assert!(took < Duration::from_secs(10), "{took:?}");
    assert_eq!(p.message().unwrap().title, "Sign-in cancelled");

    // Given up after the limit, shortened here to two seconds.
    p.accounts
        .set_limits(Duration::from_secs(2), Duration::from_secs(2));
    let (_release, hold) = mpsc::channel::<()>();
    *p.world.provider.hold.lock().unwrap() = Some(hold);
    let (took, _) = add_account_within(&p, Duration::from_secs(30), || {});
    assert!(took >= Duration::from_secs(2), "{took:?}");
    assert_eq!(p.message().unwrap().title, "Sign-in cancelled");
}

/// Fixed by decision (docs/RUST-PORT.md, section 7, bug 6): two sign-ins at once shared one cancellation and the
/// second's clean-up threw. While one waits in the browser, Add account and Sign in are disabled (decided
/// 2026-12-11): the view says so, and one asked for anyway is ignored.
#[test]
fn a_second_sign_in_while_one_waits_is_ignored() {
    let p = pane();
    let (release, hold) = mpsc::channel::<()>();
    *p.world.provider.hold.lock().unwrap() = Some(hold);
    // What's seen while the first waits, asserted after letting it go, so a failure doesn't leave it waiting.
    let (sign_ins, still_signing_in) = std::thread::scope(|scope| {
        let adding = scope.spawn(|| p.accounts.add_account());
        eventually(|| p.accounts.view().is_signing_in && p.sign_ins() == 1);
        p.accounts.add_account();
        p.accounts.sign_in_again(ME);
        let seen = (p.sign_ins(), p.accounts.view().is_signing_in);
        let _ = release.send(());
        adding.join().unwrap();
        seen
    });
    assert_eq!(sign_ins, 1);
    assert!(still_signing_in);
    assert!(!p.accounts.view().is_signing_in);
    assert_eq!(p.message().unwrap().title, "Sign-in cancelled");
}

#[test]
fn removing_an_account_asks_then_revokes_and_forgets_it_whatever_the_provider_says() {
    let p = pane();
    p.world.account(ME, "me@example.com");
    p.world.calendar(ME, "primary", true);
    p.accounts.load().unwrap();
    p.dialogs.confirm.lock().unwrap().extend([false, true]);
    p.accounts.remove(ME);
    assert_eq!(p.world.store.accounts().unwrap().len(), 1);
    // The revoke is held past its time (ten seconds; shortened here to two): the account goes anyway.
    p.accounts
        .set_limits(Duration::from_secs(2), Duration::from_secs(2));
    let (_release, hold) = mpsc::channel::<()>();
    *p.world.provider.hold.lock().unwrap() = Some(hold);
    p.accounts.remove(ME);
    assert_eq!(
        p.dialogs.asked(),
        ["confirm: Remove me@example.com? / Dayflower forgets this account and the events it saved on this PC. Nothing changes in your Google calendar. / Remove";
            2]
    );
    assert!(p.world.store.accounts().unwrap().is_empty());
    assert!(!p.accounts.view().has_accounts());
    eventually(|| p.world.provider.calls().contains(&Call::Revoke));
    assert_eq!(
        p.world.provider.calls()[0],
        Call::Connect(ME.to_owned(), "secret".to_owned())
    );
}

fn report(outcomes: &[SyncOutcome]) -> SyncResult {
    Ok(SyncReport {
        accounts: outcomes
            .iter()
            .map(|&outcome| AccountSyncResult {
                account_id: ME.to_owned(),
                outcome,
                calendars_synced: 0,
                events_changed: 0,
                failed_calendars: Vec::new(),
                error: None,
            })
            .collect(),
    })
}

#[test]
fn the_status_line_says_how_the_sync_went() {
    let p = pane();
    let status = |result: SyncResult| {
        p.accounts.sync_started();
        assert_eq!(p.accounts.view().sync_status, "Syncing…");
        p.accounts.sync_completed(&result);
        p.accounts.view().sync_status
    };
    assert_eq!(status(report(&[])), "");
    assert_eq!(
        status(report(&[SyncOutcome::Offline, SyncOutcome::Offline])),
        "Offline. Showing events saved on this PC."
    );
    assert_eq!(
        status(report(&[SyncOutcome::Offline, SyncOutcome::Synced])),
        "Synced at 09:00"
    );
    assert_eq!(
        status(report(&[SyncOutcome::NeedsSignIn])),
        "Synced at 09:00"
    );
    assert_eq!(
        status(report(&[SyncOutcome::Synced, SyncOutcome::PartlySynced])),
        "Synced at 09:00, with problems. See the log."
    );
    assert_eq!(
        status(report(&[SyncOutcome::Failed])),
        "Synced at 09:00, with problems. See the log."
    );
    // Fixed by decision (docs/RUST-PORT.md, section 7, bug 4), worded as decided on 2026-12-11.
    assert_eq!(
        status(Err(SyncFailure::Engine(SyncError::Store(StoreError {
            message: "disk I/O error".to_owned()
        })))),
        "Couldn't sync at 09:00. See the log."
    );
    // A pass that panicked reads the same (review 1, finding 1).
    assert_eq!(
        status(Err(SyncFailure::Panicked("boom".to_owned()))),
        "Couldn't sync at 09:00. See the log."
    );
}

#[test]
fn a_message_hides_only_if_it_is_still_the_one_showing() {
    let p = pane();
    p.world
        .provider
        .sign_ins
        .lock()
        .unwrap()
        .push_back(Err(ProviderError::Cancelled));
    p.accounts.add_account();
    let first = p.message().unwrap().number;
    p.world
        .provider
        .sign_ins
        .lock()
        .unwrap()
        .push_back(Err(ProviderError::Cancelled));
    p.accounts.add_account();
    let second = p.message().unwrap().number;
    p.accounts.hide_message(first);
    assert!(p.message().is_some());
    p.accounts.hide_message(second);
    assert!(p.message().is_none());
}

/// Review 2, finding 3: a panic during a sign-in doesn't leave Add account and Sign in disabled (C# resets in
/// `finally`). The calendars-changed callback panics once, while the new account is read in.
#[test]
fn a_panic_during_a_sign_in_ends_it() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    let (sync, _) = quick_sync(world.platform.clone());
    let panicked = std::sync::atomic::AtomicBool::new(false);
    let accounts = Accounts::new(
        world.services.clone(),
        sync,
        Arc::new(TestDialogs::default()),
        Arc::new(TestCulture),
        || {},
        move || {
            if !panicked.swap(true, Ordering::SeqCst) {
                panic!("the reminders' replan failed");
            }
        },
    );
    world
        .provider
        .sign_ins
        .lock()
        .unwrap()
        .push_back(Ok(new_account()));
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| accounts.add_account()));
    assert!(first.is_err());
    assert!(!accounts.view().is_signing_in);

    // A later sign-in isn't ignored.
    accounts.add_account();
    let sign_ins = world
        .provider
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::SignIn(_)))
        .count();
    assert_eq!(sign_ins, 2);
}

/// Review 3, finding 2: a sign-in whose first callback panics still ends, as the guard starts before that callback.
#[test]
fn a_sign_in_whose_first_callback_panics_ends() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    let (sync, _) = quick_sync(world.platform.clone());
    let panicked = std::sync::atomic::AtomicBool::new(false);
    let accounts = Accounts::new(
        world.services.clone(),
        sync,
        Arc::new(TestDialogs::default()),
        Arc::new(TestCulture),
        move || {
            if !panicked.swap(true, Ordering::SeqCst) {
                panic!("the side pane failed");
            }
        },
        || {},
    );
    world
        .provider
        .sign_ins
        .lock()
        .unwrap()
        .push_back(Ok(new_account()));
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| accounts.add_account()));
    assert!(first.is_err());
    assert!(!accounts.view().is_signing_in);

    // The panic came before the browser opened; a later sign-in isn't ignored.
    accounts.add_account();
    let sign_ins = world
        .provider
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::SignIn(_)))
        .count();
    assert_eq!(sign_ins, 1);
}

/// Review 3, finding 2: a panic from ending a sign-in while another panic unwinds doesn't end the app (a panic in a
/// `Drop` during an unwind aborts the process). The caller gets the first panic, and the next sign-in runs.
#[test]
fn a_panic_ending_a_sign_in_during_another_doesnt_end_the_app() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    let (sync, _) = quick_sync(world.platform.clone());
    let armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let arm = armed.clone();
    let replanned = std::sync::atomic::AtomicBool::new(false);
    let accounts = Accounts::new(
        world.services.clone(),
        sync,
        Arc::new(TestDialogs::default()),
        Arc::new(TestCulture),
        move || {
            if armed.swap(false, Ordering::SeqCst) {
                panic!("the side pane failed");
            }
        },
        move || {
            if !replanned.swap(true, Ordering::SeqCst) {
                arm.store(true, Ordering::SeqCst);
                panic!("the reminders' replan failed");
            }
        },
    );
    world
        .provider
        .sign_ins
        .lock()
        .unwrap()
        .push_back(Ok(new_account()));
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| accounts.add_account()));
    let panic = first.expect_err("the sign-in panics");
    assert_eq!(
        panic.downcast_ref::<&str>(),
        Some(&"the reminders' replan failed")
    );
    assert!(!accounts.view().is_signing_in);
    accounts.add_account();
    let sign_ins = world
        .provider
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::SignIn(_)))
        .count();
    assert_eq!(sign_ins, 2);
}

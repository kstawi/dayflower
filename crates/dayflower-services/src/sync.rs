// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! When to sync: at start-up, every two minutes, when the window comes back to the front, when the network returns,
//! and on request (right after an account is added, after an edit). One sync at a time, in the background; requests
//! that arrive meanwhile are folded into one more pass. Ported from `SyncCoordinator.cs`; the app's own timer and
//! Windows' network events call in here.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use dayflower_core::providers::CancellationToken;
use dayflower_core::sync::{SyncError, SyncReport};
use jiff::{SignedDuration, Timestamp};
use tracing::error;

use crate::platform::Platform;

/// What one sync pass gives: the engine's report, or why it stopped.
pub type SyncResult = Result<SyncReport, SyncError>;

/// One sync pass, such as `SyncEngine::sync_all`: it stops early once the token is cancelled.
pub type SyncPass = Box<dyn FnMut(&CancellationToken) -> SyncResult + Send>;

/// Told when a sync starts and when each pass ends, on the sync's own thread (C#'s `Started` and `Completed`, which
/// it raised on the window's thread).
pub trait SyncListener: Send + Sync {
    fn started(&self);

    /// A pass ended. It failed with `Err` (not when quitting): C# only logged that, so `Completed` never came and
    /// the side pane stayed on "Syncing…"; the Rust app reports it (a C# bug fixed by decision, 2026-12-11).
    fn completed(&self, result: &SyncResult);
}

/// Waits for the run a sync request joined: [`SyncCoordinator::sync_now`]'s answer.
#[must_use = "a request already started the sync; wait() waits for it to finish"]
pub struct SyncWait {
    inner: Arc<Inner>,
    run: u64,
}

impl SyncWait {
    /// Returns once the run that took the request has finished, its extra pass included.
    pub fn wait(&self) {
        let mut state = self.inner.state();
        while state.runs_ended < self.run {
            state = self
                .inner
                .finished
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// Decides when to sync, and runs the syncs one at a time on a thread of its own.
pub struct SyncCoordinator {
    inner: Arc<Inner>,
}

struct Inner {
    pass: Mutex<SyncPass>,
    platform: Arc<dyn Platform>,
    listener: Box<dyn SyncListener>,
    shutdown: CancellationToken,
    state: Mutex<State>,
    finished: Condvar,
}

#[derive(Default)]
struct State {
    syncing: bool,
    pending: bool,
    /// When the last good pass finished.
    last_completed: Option<Timestamp>,
    /// Runs finished so far, each with any extra passes.
    runs_ended: u64,
}

impl Inner {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Window activation syncs only once this long has passed since the last sync finished.
const ACTIVATION_THROTTLE: SignedDuration = SignedDuration::from_secs(30);

impl SyncCoordinator {
    pub fn new(
        pass: SyncPass,
        platform: Arc<dyn Platform>,
        listener: impl SyncListener + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                pass: Mutex::new(pass),
                platform,
                listener: Box::new(listener),
                shutdown: CancellationToken::new(),
                state: Mutex::new(State::default()),
                finished: Condvar::new(),
            }),
        }
    }

    /// Syncs now; at start-up. The app also starts its two-minute timer, which calls [`Self::request`], and listens
    /// for the network, which calls [`Self::on_network_changed`].
    pub fn start(&self) {
        self.request();
    }

    /// Asks for a sync soon: now, or after the one running.
    pub fn request(&self) {
        let _ = self.sync_now();
    }

    /// Asks for a sync soon; [`SyncWait::wait`] returns once it (or the run it was folded into) has finished.
    pub fn sync_now(&self) -> SyncWait {
        let inner = &self.inner;
        let mut state = inner.state();
        let run = state.runs_ended + 1;
        if state.syncing {
            state.pending = true;
        } else {
            state.syncing = true;
            drop(state);
            let inner = inner.clone();
            thread::spawn(move || run_syncs(&inner));
        }
        SyncWait {
            inner: self.inner.clone(),
            run,
        }
    }

    /// The window came to the front: sync, unless one is running or the last finished under 30 seconds ago. Not
    /// before the first one has finished: start-up already syncs.
    // A failed pass doesn't count as finished here, as in C#.
    pub fn on_window_activated(&self) {
        let state = self.inner.state();
        let now = self.inner.platform.now();
        let due = !state.syncing
            && state
                .last_completed
                .is_some_and(|last| now.duration_since(last) > ACTIVATION_THROTTLE);
        drop(state);
        if due {
            self.request();
        }
    }

    /// Windows says the network changed: sync if it's back.
    pub fn on_network_changed(&self) {
        if self.inner.platform.is_online() {
            self.request();
        }
    }

    /// Stops: a sync running stops at its next check and reports nothing (the app is quitting).
    pub fn shutdown(&self) {
        self.inner.shutdown.cancel();
    }
}

fn run_syncs(inner: &Inner) {
    inner.listener.started();
    loop {
        // As C#'s TimeZoneInfo.ClearCachedData: Windows' zone data is read again. A change of the PC's zone itself
        // shows at once, as `local_zone` is asked each time, where C# waits for this (an accepted difference,
        // 2026-12-11).
        inner.platform.forget_zone();
        let result = {
            let mut pass = inner.pass.lock().unwrap_or_else(PoisonError::into_inner);
            catch_unwind(AssertUnwindSafe(|| pass(&inner.shutdown)))
        };
        match result {
            Ok(Err(SyncError::Cancelled)) if inner.shutdown.is_cancelled() => {}
            Ok(result) => {
                match &result {
                    Ok(_) => inner.state().last_completed = Some(inner.platform.now()),
                    Err(e) => error!(error = %e, "Sync run failed"),
                }
                inner.listener.completed(&result);
            }
            // A bug in the pass: logged, as C# logs whatever a pass throws, and the run ends normally.
            Err(_) => error!("Sync run failed: the pass panicked"),
        }

        // A request since this pass started asks for one more. C# clears the flag as a pass starts, before
        // anything can ask again; here it's cleared where it's read, which is the same.
        let mut state = inner.state();
        if !state.pending || inner.shutdown.is_cancelled() {
            state.syncing = false;
            state.runs_ended += 1;
            inner.finished.notify_all();
            return;
        }
        state.pending = false;
    }
}

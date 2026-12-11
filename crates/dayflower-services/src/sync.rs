// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! When to sync: at start-up, every two minutes, when the window comes back to the front, when the network returns,
//! and on request (right after an account is added, after an edit). One sync at a time, in the background; requests
//! that arrive meanwhile are folded into one more pass. Ported from `SyncCoordinator.cs`; the app's own timer and
//! Windows' network events call in here.

use std::any::Any;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

use dayflower_core::providers::CancellationToken;
use dayflower_core::sync::{SyncError, SyncReport};
use jiff::{SignedDuration, Timestamp};
use tracing::error;

use crate::platform::Platform;

/// What one sync pass gives, as the engine's `sync_all` does: its report, or why it stopped.
pub type PassResult = Result<SyncReport, SyncError>;

/// One sync pass, such as `SyncEngine::sync_all`: it stops early once the token is cancelled.
pub type SyncPass = Box<dyn FnMut(&CancellationToken) -> PassResult + Send>;

/// How a pass ended, as the listener hears it.
pub type SyncResult = Result<SyncReport, SyncFailure>;

/// Why a pass failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncFailure {
    /// The engine stopped, where C# throws.
    Engine(SyncError),
    /// The pass panicked (a bug), with its message: reported like a failure, so the status line doesn't stay on
    /// "Syncing…" (C# logs whatever a pass throws).
    Panicked(String),
}

impl fmt::Display for SyncFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engine(e) => e.fmt(f),
            Self::Panicked(message) => write!(f, "The sync panicked: {message}"),
        }
    }
}

impl std::error::Error for SyncFailure {}

/// Told when a sync starts and when each pass ends, on the sync's own thread (C#'s `Started` and `Completed`, which
/// it raised on the window's thread). A panic in either is logged and the sync goes on, as C# logs an exception in
/// a handler.
pub trait SyncListener: Send + Sync {
    fn started(&self);

    /// A pass ended. It failed with `Err`, which the Rust app reports where C# only logged it, so `Completed` never came
    /// and the side pane stayed on "Syncing…" (a C# bug fixed by decision, 2026-12-11). A pass cancelled because the
    /// app is quitting isn't reported; any other error or panic is, while quitting too.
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
        let now = self.inner.platform.now();
        let state = self.inner.state();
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
    // Ends the run however the thread leaves, a panic included, so a later request syncs and waits return (C#
    // resets its flag in `finally`).
    let mut run = EndOfRun {
        inner,
        ended: false,
    };
    tell(|| inner.listener.started());
    loop {
        // As C#'s TimeZoneInfo.ClearCachedData: Windows' zone data is read again. A change of the PC's zone itself
        // shows at once, as `local_zone` is asked each time, where C# waits for this (an accepted difference,
        // 2026-12-11).
        inner.platform.forget_zone();
        let result = {
            let mut pass = inner.pass.lock().unwrap_or_else(PoisonError::into_inner);
            catch_unwind(AssertUnwindSafe(|| pass(&inner.shutdown)))
        };
        let result = match result {
            Ok(Err(SyncError::Cancelled)) if inner.shutdown.is_cancelled() => None,
            Ok(Ok(report)) => {
                inner.state().last_completed = Some(inner.platform.now());
                Some(Ok(report))
            }
            Ok(Err(e)) => Some(Err(SyncFailure::Engine(e))),
            Err(panic) => Some(Err(SyncFailure::Panicked(message(panic.as_ref())))),
        };
        if let Some(result) = result {
            if let Err(e) = &result {
                error!(error = %e, "Sync run failed");
            }
            tell(|| inner.listener.completed(&result));
        }

        // A request since this pass started asks for one more. C# clears the flag as a pass starts, before
        // anything can ask again; here it's cleared where it's read, which is the same.
        let mut state = inner.state();
        if !state.pending || inner.shutdown.is_cancelled() {
            end_run(inner, &mut state);
            run.ended = true;
            return;
        }
        state.pending = false;
    }
}

/// Calls the listener; a panic in it is logged and the sync goes on.
fn tell(call: impl FnOnce()) {
    if let Err(panic) = catch_unwind(AssertUnwindSafe(call)) {
        error!(panic = message(panic.as_ref()), "A sync listener panicked");
    }
}

/// A panic's message, for the log.
pub(crate) fn message(panic: &(dyn Any + Send)) -> String {
    panic
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_default()
}

fn end_run(inner: &Inner, state: &mut State) {
    state.syncing = false;
    state.runs_ended += 1;
    inner.finished.notify_all();
}

/// Ends a run left by a panic; a run that ends normally does so under the lock where it decides to stop.
struct EndOfRun<'a> {
    inner: &'a Inner,
    ended: bool,
}

impl Drop for EndOfRun<'_> {
    fn drop(&mut self) {
        if !self.ended {
            end_run(self.inner, &mut self.inner.state());
        }
    }
}

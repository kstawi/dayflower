// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `SyncCoordinator.cs`: one sync at a time, requests folded into one more pass, and its triggers.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dayflower_core::storage::StoreError;
use dayflower_core::sync::{SyncError, SyncReport};
use jiff::SignedDuration;

use super::common::{TestPlatform, lock};
use crate::sync::{SyncCoordinator, SyncListener, SyncResult};

struct Recorder(Arc<Mutex<Vec<String>>>);

impl SyncListener for Recorder {
    fn started(&self) {
        lock(&self.0).push("started".to_owned());
    }

    fn completed(&self, result: &SyncResult) {
        lock(&self.0).push(match result {
            Ok(_) => "completed".to_owned(),
            Err(e) => format!("failed: {e}"),
        });
    }
}

/// A coordinator whose passes each wait for the result the test sends.
struct Harness {
    sync: SyncCoordinator,
    results: Sender<SyncResult>,
    events: Arc<Mutex<Vec<String>>>,
    passes: Arc<AtomicUsize>,
    platform: Arc<TestPlatform>,
}

impl Harness {
    fn new() -> Self {
        let (results, next) = mpsc::channel::<SyncResult>();
        let passes = Arc::new(AtomicUsize::new(0));
        let counted = passes.clone();
        let events = Arc::new(Mutex::new(Vec::new()));
        let platform = TestPlatform::new("Europe/Warsaw", "2026-11-06T09:00:00+01:00");
        let sync = SyncCoordinator::new(
            Box::new(move |cancel| {
                counted.fetch_add(1, Ordering::SeqCst);
                loop {
                    match next.recv_timeout(Duration::from_millis(5)) {
                        Ok(result) => return result,
                        Err(RecvTimeoutError::Timeout) if !cancel.is_cancelled() => {}
                        Err(_) => return Err(SyncError::Cancelled),
                    }
                }
            }),
            platform.clone(),
            Recorder(events.clone()),
        );
        Self {
            sync,
            results,
            events,
            passes,
            platform,
        }
    }

    fn good(&self) {
        self.results
            .send(Ok(SyncReport {
                accounts: Vec::new(),
            }))
            .unwrap();
    }

    fn passes(&self) -> usize {
        self.passes.load(Ordering::SeqCst)
    }

    fn events(&self) -> Vec<String> {
        lock(&self.events).clone()
    }

    /// Waits until `count` events were reported.
    fn until_events(&self, count: usize) {
        for _ in 0..1000 {
            if lock(&self.events).len() >= count {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("only {:?}", self.events());
    }
}

#[test]
fn requests_while_syncing_fold_into_one_more_pass() {
    let h = Harness::new();
    h.sync.start();
    // SyncCoordinator.cs:82-91: a request mid-run only sets the pending flag.
    h.sync.request();
    h.sync.request();
    let wait = h.sync.sync_now();
    h.good();
    h.good();
    wait.wait();
    assert_eq!(h.passes(), 2);
    assert_eq!(h.events(), ["started", "completed", "completed"]);
    // Windows' zone data is read again before each pass (SyncCoordinator.cs:106).
    assert_eq!(h.platform.forgotten.load(Ordering::SeqCst), 2);
}

#[test]
fn sync_now_starts_a_run_when_none_is_running_and_waits_for_it() {
    let h = Harness::new();
    let wait = h.sync.sync_now();
    h.good();
    wait.wait();
    assert_eq!(h.passes(), 1);
    let again = h.sync.sync_now();
    h.good();
    again.wait();
    assert_eq!(h.passes(), 2);
    assert_eq!(h.events(), ["started", "completed", "started", "completed"]);
}

#[test]
fn window_activation_syncs_only_30_seconds_after_the_last_finished() {
    let h = Harness::new();
    // Not before the first sync has finished (SyncCoordinator.cs:68-69).
    h.sync.on_window_activated();
    assert_eq!(h.passes(), 0);

    let first = h.sync.sync_now();
    // Not while one runs.
    h.sync.on_window_activated();
    h.good();
    first.wait();
    assert_eq!(h.passes(), 1);

    h.platform.advance(SignedDuration::from_secs(30));
    h.sync.on_window_activated();
    // A pass would start on its own thread; give it the time to.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(h.passes(), 1);
    h.platform.advance(SignedDuration::from_millis(1));
    h.sync.on_window_activated();
    h.good();
    h.until_events(4);
    assert_eq!(h.passes(), 2);
    assert_eq!(h.events(), ["started", "completed", "started", "completed"]);
}

#[test]
fn the_network_coming_back_syncs() {
    let h = Harness::new();
    h.platform.online.store(false, Ordering::Relaxed);
    h.sync.on_network_changed();
    assert_eq!(h.passes(), 0);
    h.platform.online.store(true, Ordering::Relaxed);
    h.sync.on_network_changed();
    h.good();
    h.until_events(2);
    assert_eq!(h.passes(), 1);
}

/// Fixed by decision (docs/RUST-PORT.md, section 7, bug 4): C# only logged a pass that failed, so `Completed` never
/// came and the side pane stayed on "Syncing…".
#[test]
fn a_failed_pass_is_reported() {
    let h = Harness::new();
    let wait = h.sync.sync_now();
    h.results
        .send(Err(SyncError::Store(StoreError {
            message: "disk I/O error".to_owned(),
        })))
        .unwrap();
    wait.wait();
    assert_eq!(h.events(), ["started", "failed: disk I/O error"]);

    // A failed pass isn't "finished" for window activation, as in C#.
    h.platform.advance(SignedDuration::from_mins(5));
    h.sync.on_window_activated();
    assert_eq!(h.passes(), 1);
}

#[test]
fn quitting_stops_the_sync_without_reporting_it() {
    let h = Harness::new();
    let wait = h.sync.sync_now();
    h.sync.request();
    h.sync.shutdown();
    wait.wait();
    assert_eq!(h.passes(), 1);
    assert_eq!(h.events(), ["started"]);
}

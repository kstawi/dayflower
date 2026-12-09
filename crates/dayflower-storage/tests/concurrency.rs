// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The cache shared between threads, as the screens and the background sync share it. Microsoft.Data.Sqlite, which the
//! C# app uses, waits up to 30 seconds for a locked file and starts each write with `BEGIN IMMEDIATE`; these check the
//! Rust cache does too. Rust only: the C# tests have no such cases.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

use dayflower_core::model::{AccountRecord, AccountState, CalendarAccess, CalendarRecord};
use dayflower_core::providers::CalendarListChanges;
use dayflower_core::storage::CalendarStore;
use dayflower_storage::SqliteCalendarStore;

static FILES: AtomicUsize = AtomicUsize::new(0);

/// A new cache file's path, removed with its WAL files when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new() -> Self {
        let n = FILES.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("dayflower-threads-{}-{n}.db", std::process::id())))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

fn account(id: &str) -> AccountRecord {
    AccountRecord {
        id: id.to_owned(),
        provider_id: "google".to_owned(),
        email: format!("{id}@example.com"),
        display_name: None,
        sort_order: 0,
        state: AccountState::Ok,
        last_synced_utc: None,
    }
}

fn calendars(account_id: &str, round: usize) -> CalendarListChanges {
    CalendarListChanges {
        is_full_sync: true,
        changed: (0..3)
            .map(|n| CalendarRecord {
                account_id: account_id.to_owned(),
                id: format!("c{n}"),
                name: format!("Calendar {n} ({round})"),
                time_zone: None,
                background_color: None,
                foreground_color: None,
                access: CalendarAccess::Owner,
                is_primary: n == 0,
                is_visible: true,
                default_reminders: Vec::new(),
            })
            .collect(),
        removed_ids: Vec::new(),
        next_sync_token: Some(format!("list-{round}")),
    }
}

#[test]
fn a_write_waits_for_another_connections_write() {
    let file = TempFile::new();
    let store = SqliteCalendarStore::open(&file.0).unwrap();
    store.save_account(&account("google:1"), &[1]).unwrap();

    // Another connection holds the write lock for 6 seconds: longer than rusqlite's own 5-second default, well within
    // the 30 seconds C# waits.
    let other = rusqlite::Connection::open(&file.0).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let writer = thread::spawn(move || {
        let started = Instant::now();
        let written = store.set_account_state("google:1", AccountState::NeedsSignIn);
        (written, started.elapsed())
    });
    thread::sleep(Duration::from_secs(6));
    other.execute_batch("COMMIT").unwrap();

    let (written, waited) = writer.join().unwrap();
    written.unwrap();
    assert!(
        waited >= Duration::from_millis(5900),
        "the write didn't wait for the lock: {waited:?}"
    );
}

#[test]
fn copies_opening_a_new_cache_at_once_all_succeed() {
    for _ in 0..5 {
        let file = TempFile::new();
        let path = Arc::new(file.0.clone());
        let start = Arc::new(Barrier::new(8));
        let openers: Vec<_> = (0..8)
            .map(|_| {
                let (path, start) = (Arc::clone(&path), Arc::clone(&start));
                thread::spawn(move || {
                    start.wait();
                    SqliteCalendarStore::open(path.as_path()).map(|_| ())
                })
            })
            .collect();
        for opener in openers {
            opener.join().unwrap().unwrap();
        }
    }
}

#[test]
fn writers_on_two_threads_never_fail() {
    let file = TempFile::new();
    let store = Arc::new(SqliteCalendarStore::open(&file.0).unwrap());
    for id in ["google:1", "google:2"] {
        store.save_account(&account(id), &[1]).unwrap();
    }
    let writers: Vec<_> = ["google:1", "google:2"]
        .into_iter()
        .map(|id| {
            let store = Arc::clone(&store);
            thread::spawn(move || {
                // A full calendar sync reads the account's calendars before it writes.
                for round in 0..150 {
                    store.apply_calendar_changes(id, &calendars(id, round))?;
                    store.calendars(None)?;
                }
                Ok::<_, dayflower_core::storage::StoreError>(())
            })
        })
        .collect();
    for writer in writers {
        writer.join().unwrap().unwrap();
    }
}

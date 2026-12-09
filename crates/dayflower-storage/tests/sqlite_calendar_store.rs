// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `SqliteCalendarStoreTests`, ported one to one.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use dayflower_core::model::{
    AccountRecord, AccountState, CalendarAccess, CalendarEvent, CalendarRecord, EventKey,
    EventTime, Reminder, ReminderMethod,
};
use dayflower_core::providers::{CalendarListChanges, EventChange, EventChangeSet, EventUpdate};
use dayflower_core::storage::{CacheStats, CalendarStore};
use dayflower_storage::SqliteCalendarStore;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, ToSpan};

const ME: &str = "google:1";

static FILES: AtomicUsize = AtomicUsize::new(0);

/// A new cache in the temp folder, removed with its WAL files when the test ends.
struct Fixture {
    path: PathBuf,
    store: SqliteCalendarStore,
}

impl Fixture {
    fn new() -> Self {
        let n = FILES.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("dayflower-test-{}-{n}.db", std::process::id()));
        let store = SqliteCalendarStore::open(&path).unwrap();
        Self { path, store }
    }

    fn with_calendars(&self, calendars: Vec<CalendarRecord>) {
        self.store
            .save_account(&account(ME, "me@example.com"), &[1, 2, 3])
            .unwrap();
        self.store
            .apply_calendar_changes(ME, &list(true, calendars, &[], "list-1"))
            .unwrap();
    }

    fn event_ids(&self, from: Timestamp, to: Timestamp) -> Vec<String> {
        let mut ids: Vec<String> = self
            .store
            .events(from, to)
            .unwrap()
            .into_iter()
            .map(|e| e.key.event_id)
            .collect();
        ids.sort();
        ids
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.path.display()));
        }
    }
}

fn nov6() -> Timestamp {
    "2026-11-06T00:00:00Z".parse().unwrap()
}

fn hours(n: i64) -> SignedDuration {
    SignedDuration::from_hours(n)
}

fn account(id: &str, email: &str) -> AccountRecord {
    AccountRecord {
        id: id.to_owned(),
        provider_id: "google".to_owned(),
        email: email.to_owned(),
        display_name: None,
        sort_order: 0,
        state: AccountState::Ok,
        last_synced_utc: None,
    }
}

fn calendar(id: &str, visible: bool, name: &str) -> CalendarRecord {
    CalendarRecord {
        account_id: ME.to_owned(),
        id: id.to_owned(),
        name: name.to_owned(),
        time_zone: Some("Europe/Warsaw".to_owned()),
        background_color: Some("#039be5".to_owned()),
        foreground_color: Some("#ffffff".to_owned()),
        access: CalendarAccess::Owner,
        is_primary: id == "primary",
        is_visible: visible,
        default_reminders: vec![Reminder {
            method: ReminderMethod::Popup,
            minutes_before: 10,
        }],
    }
}

fn work(id: &str) -> CalendarRecord {
    calendar(id, true, "Work")
}

fn list(
    full: bool,
    changed: Vec<CalendarRecord>,
    removed: &[&str],
    next: &str,
) -> CalendarListChanges {
    CalendarListChanges {
        is_full_sync: full,
        changed,
        removed_ids: removed.iter().map(|r| (*r).to_owned()).collect(),
        next_sync_token: Some(next.to_owned()),
    }
}

fn set(full: bool, changes: Vec<EventChange>, next: &str) -> EventChangeSet {
    EventChangeSet {
        is_full_sync: full,
        changes,
        next_sync_token: Some(next.to_owned()),
    }
}

fn removed(id: &str) -> EventChange {
    EventChange {
        event_id: id.to_owned(),
        update: None,
    }
}

fn timed(
    id: &str,
    start: Timestamp,
    length: SignedDuration,
    series_id: Option<&str>,
    original_start: Option<Timestamp>,
    recurrence: &[&str],
) -> EventChange {
    let warsaw =
        |t: Timestamp| EventTime::at(t.to_zoned_datetime(TimeZone::UTC), Some("Europe/Warsaw"));
    let mut event = CalendarEvent::new(
        EventKey::new(ME, "primary", id),
        warsaw(start),
        warsaw(start.checked_add(length).unwrap()),
    );
    event.ical_uid = Some(format!("{id}@google.com"));
    event.recurrence = recurrence.iter().map(|r| (*r).to_owned()).collect();
    event.recurring_event_id = series_id.map(str::to_owned);
    event.original_start =
        original_start.map(|o| EventTime::at(o.to_zoned_datetime(TimeZone::UTC), None));
    EventChange {
        event_id: id.to_owned(),
        update: Some(EventUpdate {
            event,
            payload: format!(r#"{{"id":"{id}"}}"#),
        }),
    }
}

fn simple(id: &str, start: Timestamp, length: SignedDuration) -> EventChange {
    timed(id, start, length, None, None, &[])
}

#[test]
fn accounts_keep_the_order_they_were_added_in() {
    let f = Fixture::new();
    f.store
        .save_account(&account("google:b", "b@example.com"), &[1])
        .unwrap();
    f.store
        .save_account(&account("google:a", "a@example.com"), &[2])
        .unwrap();
    let renamed = AccountRecord {
        state: AccountState::NeedsSignIn,
        ..account("google:b", "b-renamed@example.com")
    };
    f.store.save_account(&renamed, &[3]).unwrap();

    let accounts = f.store.accounts().unwrap();

    assert_eq!(
        accounts.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
        ["google:b", "google:a"]
    );
    assert_eq!(accounts[0].email, "b-renamed@example.com");
    assert_eq!(accounts[0].state, AccountState::NeedsSignIn);
    assert_eq!(f.store.account_secret("google:b").unwrap(), Some(vec![3]));
}

#[test]
fn account_state_and_last_sync_are_saved() {
    let f = Fixture::new();
    f.store
        .save_account(&account(ME, "me@example.com"), &[1])
        .unwrap();

    f.store
        .set_account_state(ME, AccountState::NeedsSignIn)
        .unwrap();
    f.store.set_account_synced(ME, nov6()).unwrap();

    let accounts = f.store.accounts().unwrap();
    assert_eq!(accounts.len(), 1);
    assert_eq!(accounts[0].state, AccountState::NeedsSignIn);
    assert_eq!(accounts[0].last_synced_utc, Some(nov6()));
}

#[test]
fn calendars_are_saved_with_their_details() {
    let f = Fixture::new();
    f.with_calendars(vec![
        work("primary"),
        calendar("holidays", false, "Holidays"),
    ]);

    let calendars = f.store.calendars(Some(ME)).unwrap();

    assert_eq!(
        calendars.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["primary", "holidays"]
    );
    assert!(calendars[0].is_primary);
    assert!(!calendars[1].is_visible);
    assert_eq!(
        calendars[0].default_reminders,
        [Reminder {
            method: ReminderMethod::Popup,
            minutes_before: 10
        }]
    );
    assert_eq!(
        f.store.calendar_list_sync_token(ME).unwrap().as_deref(),
        Some("list-1")
    );
}

#[test]
fn hiding_a_calendar_survives_later_syncs() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);
    f.store.set_calendar_visible(ME, "primary", false).unwrap();

    f.store
        .apply_calendar_changes(
            ME,
            &list(
                false,
                vec![calendar("primary", true, "Renamed")],
                &[],
                "list-2",
            ),
        )
        .unwrap();

    let calendars = f.store.calendars(Some(ME)).unwrap();
    assert_eq!(calendars.len(), 1);
    assert!(!calendars[0].is_visible);
    assert_eq!(calendars[0].name, "Renamed");
}

#[test]
fn full_calendar_sync_drops_calendars_no_longer_listed_with_their_events() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary"), work("old")]);
    f.store
        .apply_event_changes(
            ME,
            "old",
            &set(true, vec![simple("e1", nov6(), hours(1))], "t"),
        )
        .unwrap();

    f.store
        .apply_calendar_changes(ME, &list(true, vec![work("primary")], &[], "list-2"))
        .unwrap();

    let ids: Vec<String> = f
        .store
        .calendars(Some(ME))
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(ids, ["primary"]);
    assert_eq!(f.store.stats().unwrap().events, 0);
}

#[test]
fn event_sync_saves_events_and_the_token() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);

    let events = vec![
        simple("a", nov6().checked_add(hours(9)).unwrap(), hours(1)),
        simple("b", nov6().checked_add(hours(13)).unwrap(), hours(1)),
    ];
    f.store
        .apply_event_changes(ME, "primary", &set(true, events, "sync-1"))
        .unwrap();

    assert_eq!(
        f.store.event_sync_token(ME, "primary").unwrap().as_deref(),
        Some("sync-1")
    );
    assert_eq!(f.store.stats().unwrap().events, 2);
}

#[test]
fn full_event_sync_replaces_everything_and_incremental_sync_patches() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);
    let (from, to) = (
        nov6().checked_sub(24.hours()).unwrap(),
        nov6().checked_add(24.hours()).unwrap(),
    );
    f.store
        .apply_event_changes(
            ME,
            "primary",
            &set(
                true,
                vec![simple("a", nov6(), hours(1)), simple("b", nov6(), hours(1))],
                "t1",
            ),
        )
        .unwrap();

    f.store
        .apply_event_changes(
            ME,
            "primary",
            &set(
                false,
                vec![removed("a"), simple("c", nov6(), hours(1))],
                "t2",
            ),
        )
        .unwrap();
    let after_incremental = f.event_ids(from, to);

    f.store
        .apply_event_changes(
            ME,
            "primary",
            &set(true, vec![simple("d", nov6(), hours(1))], "t3"),
        )
        .unwrap();
    let after_full = f.event_ids(from, to);

    assert_eq!(after_incremental, ["b", "c"]);
    assert_eq!(after_full, ["d"]);
}

#[test]
fn local_changes_show_at_once_and_leave_the_sync_token() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);
    f.store
        .apply_event_changes(
            ME,
            "primary",
            &set(
                true,
                vec![simple("a", nov6(), hours(1)), simple("b", nov6(), hours(1))],
                "t1",
            ),
        )
        .unwrap();

    f.store
        .apply_local_changes(
            ME,
            "primary",
            &[
                removed("a"),
                simple("b", nov6().checked_add(hours(5)).unwrap(), hours(1)),
                simple("new", nov6(), hours(1)),
            ],
        )
        .unwrap();

    let (from, to) = (
        nov6().checked_sub(24.hours()).unwrap(),
        nov6().checked_add(24.hours()).unwrap(),
    );
    assert_eq!(f.event_ids(from, to), ["b", "new"]);
    assert_eq!(
        f.store.event_sync_token(ME, "primary").unwrap().as_deref(),
        Some("t1")
    );
    assert_eq!(
        f.store
            .event(&EventKey::new(ME, "primary", "new"))
            .unwrap()
            .unwrap()
            .payload,
        r#"{"id":"new"}"#
    );
    assert_eq!(
        f.store.event(&EventKey::new(ME, "primary", "a")).unwrap(),
        None
    );
}

#[test]
fn removing_a_series_removes_its_changed_occurrences() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);
    let events = vec![
        timed(
            "series",
            nov6().checked_sub(hours(30 * 24)).unwrap(),
            SignedDuration::from_mins(15),
            None,
            None,
            &["RRULE:FREQ=DAILY"],
        ),
        timed(
            "series_1",
            nov6().checked_add(hours(11)).unwrap(),
            SignedDuration::from_mins(15),
            Some("series"),
            Some(nov6().checked_add(hours(8)).unwrap()),
            &[],
        ),
    ];
    f.store
        .apply_event_changes(ME, "primary", &set(true, events, "t1"))
        .unwrap();

    f.store
        .apply_event_changes(ME, "primary", &set(false, vec![removed("series")], "t2"))
        .unwrap();

    assert_eq!(f.store.stats().unwrap().events, 0);
}

#[test]
fn range_query_finds_overlapping_events_series_and_moved_occurrences() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);
    let at = |h: i64| nov6().checked_add(hours(h)).unwrap();
    let quarter = SignedDuration::from_mins(15);
    let year_before: Timestamp = "2025-11-06T00:00:00Z".parse().unwrap();
    let mut all_day = CalendarEvent::new(
        EventKey::new(ME, "primary", "all-day"),
        EventTime::Day(jiff::civil::date(2026, 11, 6)),
        EventTime::Day(jiff::civil::date(2026, 11, 7)),
    );
    all_day.ical_uid = None;
    let events = vec![
        simple("inside", at(9), hours(1)),
        simple("overnight", at(-1), hours(2)),
        simple("later", at(10 * 24), hours(1)),
        timed(
            "old-series",
            year_before,
            quarter,
            None,
            None,
            &["RRULE:FREQ=WEEKLY"],
        ),
        timed(
            "future-series",
            at(30 * 24),
            quarter,
            None,
            None,
            &["RRULE:FREQ=WEEKLY"],
        ),
        timed(
            "moved-away",
            at(20 * 24),
            quarter,
            Some("old-series"),
            Some(at(9)),
            &[],
        ),
        EventChange {
            event_id: "all-day".to_owned(),
            update: Some(EventUpdate {
                event: all_day,
                payload: "{}".to_owned(),
            }),
        },
    ];
    f.store
        .apply_event_changes(ME, "primary", &set(true, events, "t1"))
        .unwrap();

    let found = f.event_ids(nov6(), at(24));

    assert_eq!(
        found,
        ["all-day", "inside", "moved-away", "old-series", "overnight"]
    );
}

#[test]
fn changed_occurrences_of_a_series_can_be_listed() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);
    let day = |n: i64| nov6().checked_add(hours(24 * n)).unwrap();
    let quarter = SignedDuration::from_mins(15);
    let events = vec![
        timed("series", nov6(), quarter, None, None, &["RRULE:FREQ=DAILY"]),
        timed(
            "series_1",
            day(1),
            quarter,
            Some("series"),
            Some(day(1)),
            &[],
        ),
        timed(
            "series_2",
            day(2),
            quarter,
            Some("series"),
            Some(day(2)),
            &[],
        ),
        simple("other", nov6(), quarter),
    ];
    f.store
        .apply_event_changes(ME, "primary", &set(true, events, "t1"))
        .unwrap();

    let overrides = f
        .store
        .occurrence_overrides(&EventKey::new(ME, "primary", "series"))
        .unwrap();

    let mut ids: Vec<&str> = overrides.iter().map(|o| o.key.event_id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["series_1", "series_2"]);
    let first = overrides
        .iter()
        .find(|o| o.key.event_id == "series_1")
        .unwrap();
    assert_eq!(first.payload, r#"{"id":"series_1"}"#);
}

#[test]
fn removing_an_account_removes_its_calendars_and_events() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);
    f.store
        .apply_event_changes(
            ME,
            "primary",
            &set(true, vec![simple("a", nov6(), hours(1))], "t"),
        )
        .unwrap();

    f.store.remove_account(ME).unwrap();

    assert_eq!(f.store.stats().unwrap(), CacheStats::default());
}

#[test]
fn reopening_keeps_the_data() {
    let f = Fixture::new();
    f.with_calendars(vec![work("primary")]);

    let reopened = SqliteCalendarStore::open(&f.path).unwrap();

    assert_eq!(reopened.calendars(None).unwrap().len(), 1);
}

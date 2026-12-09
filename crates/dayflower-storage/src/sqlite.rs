// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The cache in a SQLite file, ported from `SqliteCalendarStore`: the same schema, statements and value formats, so a
//! cache the C# app wrote reads the same (docs/RUST-PORT.md, section 2). Events are kept as the provider's payload
//! plus a few indexed columns (time range, series, iCalendar UID); the model is rebuilt from the payload when read, so
//! mapping improvements apply to cached events without a resync.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use dayflower_core::model::{
    AccountRecord, AccountState, CalendarAccess, CalendarRecord, EventKey, EventStatus, EventTime,
    Reminder, ReminderMethod,
};
use dayflower_core::providers::{CalendarListChanges, EventChange, EventChangeSet};
use dayflower_core::storage::{CacheStats, CalendarStore, StoreError, StoredEvent};
use jiff::Timestamp;
use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use rusqlite::{
    Connection, OptionalExtension, Row, Transaction, TransactionBehavior, named_params,
};
use serde_json::Value;

const SCHEMA_VERSION: i64 = 1;

/// How long a locked file is waited for: Microsoft.Data.Sqlite's default command timeout.
const BUSY_WAIT: Duration = Duration::from_secs(30);

/// The tables as the C# app creates them, word for word: SQLite keeps each CREATE statement's text in the file. The
/// C# release builds ran it from a source file with Windows line endings, which SQLite kept too, so `migrate` does
/// the same.
const SCHEMA: &str = "CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    provider TEXT NOT NULL,
    email TEXT NOT NULL,
    display_name TEXT,
    sort_order INTEGER NOT NULL,
    state INTEGER NOT NULL,
    secret BLOB NOT NULL,
    calendar_list_sync_token TEXT,
    last_synced_utc TEXT
);

CREATE TABLE IF NOT EXISTS calendars (
    account_id TEXT NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    time_zone TEXT,
    background_color TEXT,
    foreground_color TEXT,
    access INTEGER NOT NULL,
    is_primary INTEGER NOT NULL,
    is_visible INTEGER NOT NULL,
    default_reminders TEXT NOT NULL,
    sync_token TEXT,
    PRIMARY KEY (account_id, id)
);

-- range_start/range_end/original_start are Unix seconds, widened by 14 hours for all-day events.
-- range_end is NULL for a series: it may repeat forever.
CREATE TABLE IF NOT EXISTS events (
    account_id TEXT NOT NULL,
    calendar_id TEXT NOT NULL,
    id TEXT NOT NULL,
    provider TEXT NOT NULL,
    status INTEGER NOT NULL,
    ical_uid TEXT,
    series_id TEXT,
    is_series INTEGER NOT NULL,
    range_start INTEGER NOT NULL,
    range_end INTEGER,
    original_start INTEGER,
    payload TEXT NOT NULL,
    PRIMARY KEY (account_id, calendar_id, id),
    FOREIGN KEY (account_id, calendar_id) REFERENCES calendars (account_id, id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS events_by_range ON events (range_start, range_end);
CREATE INDEX IF NOT EXISTS events_by_series ON events (account_id, calendar_id, series_id);
CREATE INDEX IF NOT EXISTS events_by_original_start ON events (original_start);
CREATE INDEX IF NOT EXISTS events_by_uid ON events (ical_uid);

PRAGMA user_version = 1;
";

/// The cache in one SQLite file. Each call opens its own connection, as the C# app's do, so the screens can read while
/// a sync writes.
#[derive(Debug, Clone)]
pub struct SqliteCalendarStore {
    path: PathBuf,
}

impl SqliteCalendarStore {
    /// Opens, and if needed creates, the cache at `path`. A cache from a later version (a higher `user_version`) is
    /// opened as it is, as C# does.
    ///
    /// # Errors
    ///
    /// [`StoreError`] when the file can't be opened or created.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StoreError> {
        let store = Self {
            path: path.as_ref().to_owned(),
        };
        store.migrate()?;
        Ok(store)
    }

    /// Creates the tables in a new file. Microsoft.Data.Sqlite retries any "busy" answer for its 30-second command
    /// timeout, and SQLite's own wait doesn't cover every step of setting up a new file (switching it to WAL, say), so
    /// copies of the app opening a new cache at once retry here too.
    fn migrate(&self) -> Result<(), StoreError> {
        let started = Instant::now();
        loop {
            match self.try_migrate() {
                Err(e) if is_busy(&e) && started.elapsed() < BUSY_WAIT => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                done => return done.map_err(error),
            }
        }
    }

    fn try_migrate(&self) -> rusqlite::Result<()> {
        let db = self.open_connection()?;
        let current: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if current >= SCHEMA_VERSION {
            return Ok(());
        }
        // PRAGMA journal_mode answers with a row, which a batch doesn't take.
        db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        db.execute_batch(&SCHEMA.replace('\n', "\r\n"))
    }

    /// A connection set up as Microsoft.Data.Sqlite sets up the C# app's: foreign keys enforced, and a locked file
    /// waited for during its 30-second command timeout.
    fn connect(&self) -> Result<Connection, StoreError> {
        self.open_connection().map_err(error)
    }

    fn open_connection(&self) -> rusqlite::Result<Connection> {
        let db = Connection::open(&self.path)?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.busy_timeout(BUSY_WAIT)?;
        Ok(db)
    }

    /// Runs `write` in a transaction that takes the write lock at once (`BEGIN IMMEDIATE`, as C#'s transactions do)
    /// and commits it.
    fn write<T>(
        &self,
        write: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let mut db = self.connect()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(error)?;
        let result = write(&tx)?;
        tx.commit().map_err(error)?;
        Ok(result)
    }

    fn stored_events(
        &self,
        sql: &str,
        params: &[(&str, &dyn rusqlite::ToSql)],
    ) -> Result<Vec<StoredEvent>, StoreError> {
        let db = self.connect()?;
        let mut cmd = db.prepare(sql).map_err(error)?;
        let rows = cmd
            .query_map(params, |r| {
                Ok(StoredEvent {
                    key: EventKey::new(
                        &r.get::<_, String>(0)?,
                        &r.get::<_, String>(1)?,
                        &r.get::<_, String>(2)?,
                    ),
                    provider_id: r.get(3)?,
                    payload: r.get(4)?,
                })
            })
            .map_err(error)?;
        rows.collect::<Result<_, _>>().map_err(error)
    }
}

impl CalendarStore for SqliteCalendarStore {
    fn accounts(&self) -> Result<Vec<AccountRecord>, StoreError> {
        let db = self.connect()?;
        let mut cmd = db
            .prepare("SELECT id, provider, email, display_name, sort_order, state, last_synced_utc FROM accounts ORDER BY sort_order")
            .map_err(error)?;
        let rows = cmd
            .query_map([], |r| {
                Ok((
                    AccountRecord {
                        id: r.get(0)?,
                        provider_id: r.get(1)?,
                        email: r.get(2)?,
                        display_name: r.get(3)?,
                        sort_order: r.get(4)?,
                        state: AccountState::Ok,
                        last_synced_utc: None,
                    },
                    r.get::<_, i64>(5)?,
                    r.get::<_, Option<String>>(6)?,
                ))
            })
            .map_err(error)?;
        rows.map(|row| {
            let (mut account, state, synced) = row.map_err(error)?;
            account.state = account_state(state)?;
            account.last_synced_utc = synced
                .map(|text| {
                    text.parse::<Timestamp>().map_err(|e| StoreError {
                        message: format!("the sync time {text:?} can't be read: {e}"),
                    })
                })
                .transpose()?;
            Ok(account)
        })
        .collect()
    }

    fn save_account(
        &self,
        account: &AccountRecord,
        protected_secret: &[u8],
    ) -> Result<(), StoreError> {
        let db = self.connect()?;
        db.execute(
            "INSERT INTO accounts (id, provider, email, display_name, sort_order, state, secret)
VALUES ($id, $provider, $email, $name, (SELECT COALESCE(MAX(sort_order) + 1, 0) FROM accounts), $state, $secret)
ON CONFLICT (id) DO UPDATE SET email = $email, display_name = $name, state = $state, secret = $secret",
            named_params! {
                "$id": account.id,
                "$provider": account.provider_id,
                "$email": account.email,
                "$name": account.display_name,
                "$state": account_state_number(account.state),
                "$secret": protected_secret,
            },
        )
        .map_err(error)?;
        Ok(())
    }

    fn account_secret(&self, account_id: &str) -> Result<Option<Vec<u8>>, StoreError> {
        let db = self.connect()?;
        db.query_row(
            "SELECT secret FROM accounts WHERE id = $id",
            named_params! { "$id": account_id },
            |r| r.get::<_, Option<Vec<u8>>>(0),
        )
        .optional()
        .map(Option::flatten)
        .map_err(error)
    }

    fn set_account_state(&self, account_id: &str, state: AccountState) -> Result<(), StoreError> {
        let db = self.connect()?;
        db.execute(
            "UPDATE accounts SET state = $state WHERE id = $id",
            named_params! { "$state": account_state_number(state), "$id": account_id },
        )
        .map_err(error)?;
        Ok(())
    }

    fn set_account_synced(&self, account_id: &str, synced: Timestamp) -> Result<(), StoreError> {
        let db = self.connect()?;
        db.execute(
            "UPDATE accounts SET last_synced_utc = $at WHERE id = $id",
            named_params! { "$at": round_trip_text(synced), "$id": account_id },
        )
        .map_err(error)?;
        Ok(())
    }

    fn remove_account(&self, account_id: &str) -> Result<(), StoreError> {
        self.write(|tx| {
            for sql in [
                "DELETE FROM events WHERE account_id = $id",
                "DELETE FROM calendars WHERE account_id = $id",
                "DELETE FROM accounts WHERE id = $id",
            ] {
                tx.execute(sql, named_params! { "$id": account_id })
                    .map_err(error)?;
            }
            Ok(())
        })
    }

    fn calendars(&self, account_id: Option<&str>) -> Result<Vec<CalendarRecord>, StoreError> {
        let db = self.connect()?;
        let mut cmd = db
            .prepare(
                "SELECT c.account_id, c.id, c.name, c.time_zone, c.background_color, c.foreground_color, c.access,
       c.is_primary, c.is_visible, c.default_reminders
FROM calendars c JOIN accounts a ON a.id = c.account_id
WHERE $account IS NULL OR c.account_id = $account
ORDER BY a.sort_order, c.is_primary DESC, c.name COLLATE NOCASE",
            )
            .map_err(error)?;
        let rows = cmd
            .query_map(named_params! { "$account": account_id }, |r| {
                Ok((
                    calendar_without_numbers(r)?,
                    r.get::<_, i64>(6)?,
                    r.get::<_, String>(9)?,
                ))
            })
            .map_err(error)?;
        rows.map(|row| {
            let (mut calendar, access, reminders) = row.map_err(error)?;
            calendar.access = calendar_access(access)?;
            calendar.default_reminders = read_reminders(&reminders)?;
            Ok(calendar)
        })
        .collect()
    }

    fn calendar_list_sync_token(&self, account_id: &str) -> Result<Option<String>, StoreError> {
        let db = self.connect()?;
        text_scalar(
            &db,
            "SELECT calendar_list_sync_token FROM accounts WHERE id = $id",
            named_params! { "$id": account_id },
        )
    }

    fn apply_calendar_changes(
        &self,
        account_id: &str,
        changes: &CalendarListChanges,
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            let mut removed: Vec<String> = Vec::new();
            let mut seen = HashSet::new();
            for id in &changes.removed_ids {
                if seen.insert(id.clone()) {
                    removed.push(id.clone());
                }
            }
            if changes.is_full_sync {
                let listed: HashSet<&str> = changes.changed.iter().map(|c| c.id.as_str()).collect();
                let mut cmd = tx
                    .prepare("SELECT id FROM calendars WHERE account_id = $a")
                    .map_err(error)?;
                let ids = cmd
                    .query_map(named_params! { "$a": account_id }, |r| r.get::<_, String>(0))
                    .map_err(error)?;
                for id in ids {
                    let id = id.map_err(error)?;
                    if !listed.contains(id.as_str()) && seen.insert(id.clone()) {
                        removed.push(id);
                    }
                }
            }

            for id in &removed {
                for sql in [
                    "DELETE FROM events WHERE account_id = $a AND calendar_id = $c",
                    "DELETE FROM calendars WHERE account_id = $a AND id = $c",
                ] {
                    tx.execute(sql, named_params! { "$a": account_id, "$c": id })
                        .map_err(error)?;
                }
            }

            for c in &changes.changed {
                // The user's show/hide choice (is_visible) and the event sync token survive updates.
                tx.execute(
                    "INSERT INTO calendars (account_id, id, name, time_zone, background_color, foreground_color, access,
                       is_primary, is_visible, default_reminders)
VALUES ($a, $id, $name, $tz, $bg, $fg, $access, $primary, $visible, $reminders)
ON CONFLICT (account_id, id) DO UPDATE SET
    name = $name, time_zone = $tz, background_color = $bg, foreground_color = $fg, access = $access,
    is_primary = $primary, default_reminders = $reminders",
                    named_params! {
                        "$a": account_id,
                        "$id": c.id,
                        "$name": c.name,
                        "$tz": c.time_zone,
                        "$bg": c.background_color,
                        "$fg": c.foreground_color,
                        "$access": calendar_access_number(c.access),
                        "$primary": c.is_primary,
                        "$visible": c.is_visible,
                        "$reminders": write_reminders(&c.default_reminders),
                    },
                )
                .map_err(error)?;
            }

            tx.execute(
                "UPDATE accounts SET calendar_list_sync_token = $t WHERE id = $a",
                named_params! { "$t": changes.next_sync_token, "$a": account_id },
            )
            .map_err(error)?;
            Ok(())
        })
    }

    fn set_calendar_visible(
        &self,
        account_id: &str,
        calendar_id: &str,
        visible: bool,
    ) -> Result<(), StoreError> {
        let db = self.connect()?;
        db.execute(
            "UPDATE calendars SET is_visible = $v WHERE account_id = $a AND id = $c",
            named_params! { "$v": visible, "$a": account_id, "$c": calendar_id },
        )
        .map_err(error)?;
        Ok(())
    }

    fn event_sync_token(
        &self,
        account_id: &str,
        calendar_id: &str,
    ) -> Result<Option<String>, StoreError> {
        let db = self.connect()?;
        text_scalar(
            &db,
            "SELECT sync_token FROM calendars WHERE account_id = $a AND id = $c",
            named_params! { "$a": account_id, "$c": calendar_id },
        )
    }

    fn apply_event_changes(
        &self,
        account_id: &str,
        calendar_id: &str,
        changes: &EventChangeSet,
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            if changes.is_full_sync {
                tx.execute(
                    "DELETE FROM events WHERE account_id = $a AND calendar_id = $c",
                    named_params! { "$a": account_id, "$c": calendar_id },
                )
                .map_err(error)?;
            }
            write_events(tx, account_id, calendar_id, &changes.changes)?;
            tx.execute(
                "UPDATE calendars SET sync_token = $t WHERE account_id = $a AND id = $c",
                named_params! { "$t": changes.next_sync_token, "$a": account_id, "$c": calendar_id },
            )
            .map_err(error)?;
            Ok(())
        })
    }

    fn apply_local_changes(
        &self,
        account_id: &str,
        calendar_id: &str,
        changes: &[EventChange],
    ) -> Result<(), StoreError> {
        self.write(|tx| write_events(tx, account_id, calendar_id, changes))
    }

    fn events(&self, from: Timestamp, to: Timestamp) -> Result<Vec<StoredEvent>, StoreError> {
        if to > LAST_RANGE_END {
            return Err(StoreError {
                message: format!("{to} plus 28 hours is past the last date the cache can hold"),
            });
        }
        let (from, to) = (unix_seconds(from), unix_seconds(to));
        let wide = 28 * 3600;
        // One-off events overlapping the range, every series that started before its end, and changed or cancelled
        // occurrences originally scheduled in it (they hide the series' occurrence even if moved elsewhere).
        self.stored_events(
            "SELECT account_id, calendar_id, id, provider, payload FROM events
WHERE (is_series = 0 AND range_start < $to AND range_end >= $from)
   OR (is_series = 1 AND range_start < $to)
   OR (original_start IS NOT NULL AND original_start >= $fromWide AND original_start < $toWide)",
            named_params! { "$from": from, "$to": to, "$fromWide": from - wide, "$toWide": to + wide },
        )
    }

    fn event(&self, key: &EventKey) -> Result<Option<StoredEvent>, StoreError> {
        Ok(self
            .stored_events(
                "SELECT account_id, calendar_id, id, provider, payload FROM events
WHERE account_id = $a AND calendar_id = $c AND id = $id",
                named_params! { "$a": key.account_id, "$c": key.calendar_id, "$id": key.event_id },
            )?
            .into_iter()
            .next())
    }

    fn occurrence_overrides(&self, series: &EventKey) -> Result<Vec<StoredEvent>, StoreError> {
        self.stored_events(
            "SELECT account_id, calendar_id, id, provider, payload FROM events
WHERE account_id = $a AND calendar_id = $c AND series_id = $s",
            named_params! { "$a": series.account_id, "$c": series.calendar_id, "$s": series.event_id },
        )
    }

    fn stats(&self) -> Result<CacheStats, StoreError> {
        let db = self.connect()?;
        db.query_row(
            "SELECT (SELECT COUNT(*) FROM accounts), (SELECT COUNT(*) FROM calendars), (SELECT COUNT(*) FROM events),
       (SELECT COUNT(*) FROM events WHERE is_series = 1), (SELECT COUNT(*) FROM events WHERE series_id IS NOT NULL)",
            [],
            |r| {
                // COUNT(*) is never negative.
                let count = |i| r.get::<_, i64>(i).map(|n| usize::try_from(n).unwrap_or_default());
                Ok(CacheStats {
                    accounts: count(0)?,
                    calendars: count(1)?,
                    events: count(2)?,
                    series: count(3)?,
                    occurrence_overrides: count(4)?,
                })
            },
        )
        .map_err(error)
    }
}

fn write_events(
    tx: &Transaction<'_>,
    account_id: &str,
    calendar_id: &str,
    changes: &[EventChange],
) -> Result<(), StoreError> {
    let provider = account_id.split(':').next().unwrap_or(account_id);
    let mut upsert = tx
        .prepare(
            "INSERT OR REPLACE INTO events (account_id, calendar_id, id, provider, status, ical_uid, series_id, is_series,
                               range_start, range_end, original_start, payload)
VALUES ($a, $c, $id, $provider, $status, $uid, $series, $isSeries, $start, $end, $original, $payload)",
        )
        .map_err(error)?;
    let mut remove = tx
        .prepare("DELETE FROM events WHERE account_id = $a AND calendar_id = $c AND (id = $id OR series_id = $id)")
        .map_err(error)?;

    for change in changes {
        let Some(update) = &change.update else {
            // A removed series takes its changed and cancelled occurrences with it.
            remove
                .execute(
                    named_params! { "$a": account_id, "$c": calendar_id, "$id": change.event_id },
                )
                .map_err(error)?;
            continue;
        };
        let e = &update.event;
        upsert
            .execute(named_params! {
                "$a": account_id,
                "$c": calendar_id,
                "$id": change.event_id,
                "$provider": provider,
                "$status": status_number(e.status),
                "$uid": e.ical_uid,
                "$series": e.recurring_event_id,
                "$isSeries": e.is_series(),
                "$start": earliest_seconds(&e.start),
                "$end": (!e.is_series()).then(|| latest_seconds(&e.end)),
                "$original": e.original_start.as_ref().map(earliest_seconds),
                "$payload": update.payload,
            })
            .map_err(error)?;
    }
    Ok(())
}

/// C#'s `EarliestUtc` in Unix seconds: the moment, or for a whole day 14 hours before its midnight in UTC. Worked out
/// on the calendar, so a day at either end of the years 1 to 9999 gets its true number (C# throws before the year 1,
/// where Rust gives its normal results; docs/RUST-PORT.md, section 8, 2026-12-08).
fn earliest_seconds(time: &EventTime) -> i64 {
    moment_seconds(time, -14)
}

/// C#'s `LatestUtc` in Unix seconds: the moment, or for a whole day 14 hours after its midnight in UTC.
fn latest_seconds(time: &EventTime) -> i64 {
    moment_seconds(time, 14)
}

fn moment_seconds(time: &EventTime, day_hours: i64) -> i64 {
    match time {
        EventTime::Day(day) => {
            let midnight = day.to_datetime(Time::midnight());
            midnight.duration_since(UNIX_EPOCH).as_secs() + day_hours * 3600
        }
        EventTime::At { moment, .. } => unix_seconds(moment.timestamp()),
    }
}

/// The latest range end C# can move 28 hours on: 28 hours before .NET's last moment (9999-12-31T23:59:59.9999999Z).
/// Past it, C#'s dates can't hold the widened range, and it throws.
const LAST_RANGE_END: Timestamp = Timestamp::constant(253_402_199_999, 999_999_900);

const UNIX_EPOCH: DateTime = DateTime::constant(1970, 1, 1, 0, 0, 0, 0);

/// Whole seconds since the Unix epoch, rounded down as .NET's `ToUnixTimeSeconds` does (jiff's `as_second` rounds
/// toward zero, which differs before 1970).
fn unix_seconds(moment: Timestamp) -> i64 {
    moment.as_second() - i64::from(moment.subsec_nanosecond() < 0)
}

/// A moment as .NET's round-trip format ("O") writes it in UTC: "2026-11-06T07:30:00.1234567+00:00".
fn round_trip_text(moment: Timestamp) -> String {
    let utc = moment.to_zoned_datetime(TimeZone::UTC).datetime();
    format!(
        "{}.{:07}+00:00",
        utc.strftime("%Y-%m-%dT%H:%M:%S"),
        utc.subsec_nanosecond() / 100
    )
}

/// A calendar row with its access and reminders still to be read, which may fail.
fn calendar_without_numbers(r: &Row<'_>) -> rusqlite::Result<CalendarRecord> {
    Ok(CalendarRecord {
        account_id: r.get(0)?,
        id: r.get(1)?,
        name: r.get(2)?,
        time_zone: r.get(3)?,
        background_color: r.get(4)?,
        foreground_color: r.get(5)?,
        access: CalendarAccess::FreeBusyReader,
        is_primary: r.get(7)?,
        is_visible: r.get(8)?,
        default_reminders: Vec::new(),
    })
}

/// The calendars' default reminders, as C#'s System.Text.Json writes a `List<Reminder>`.
fn write_reminders(reminders: &[Reminder]) -> String {
    let items: Vec<String> = reminders
        .iter()
        .map(|r| {
            format!(
                "{{\"Method\":{},\"MinutesBefore\":{}}}",
                reminder_method_number(r.method),
                r.minutes_before
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn read_reminders(text: &str) -> Result<Vec<Reminder>, StoreError> {
    let unreadable = || StoreError {
        message: format!("the default reminders {text:?} can't be read"),
    };
    let json: Value = serde_json::from_str(text).map_err(|_| unreadable())?;
    let Some(items) = json.as_array() else {
        // C# reads JSON null as no reminders.
        return if json.is_null() {
            Ok(Vec::new())
        } else {
            Err(unreadable())
        };
    };
    items
        .iter()
        .map(|item| {
            // An empty entry C# keeps (and would fail on later): reading fails, as for unknown values (decided
            // 2026-12-09).
            if item.is_null() {
                return Err(StoreError {
                    message: "the cache holds an empty reminder, which this version doesn't know"
                        .to_owned(),
                });
            }
            if !item.is_object() {
                return Err(unreadable());
            }
            // As System.Text.Json: names match exactly, others are ignored, and a missing number is 0.
            let number = |name: &str| match item.get(name) {
                None => Ok(0),
                Some(value) => value.as_i64().ok_or_else(unreadable),
            };
            Ok(Reminder {
                method: reminder_method(number("Method")?)?,
                minutes_before: i32::try_from(number("MinutesBefore")?)
                    .map_err(|_| unreadable())?,
            })
        })
        .collect()
}

/// A text column's value, or `None` when the row or the value isn't there (C#'s `as string`).
fn text_scalar(
    db: &Connection,
    sql: &str,
    params: &[(&str, &dyn rusqlite::ToSql)],
) -> Result<Option<String>, StoreError> {
    db.query_row(sql, params, |r| r.get::<_, Option<String>>(0))
        .optional()
        .map(Option::flatten)
        .map_err(error)
}

fn is_busy(e: &rusqlite::Error) -> bool {
    matches!(
        e.sqlite_error_code(),
        Some(rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked)
    )
}

fn error(e: rusqlite::Error) -> StoreError {
    StoreError {
        message: e.to_string(),
    }
}

/// A number the C# app never writes, which only a later version could: reading fails (decided 2026-12-09).
fn unknown(what: &str, number: i64) -> StoreError {
    StoreError {
        message: format!("the cache holds a {what} this version doesn't know: {number}"),
    }
}

// The enums as the C# app numbers them in the cache: their declaration order.

fn account_state(number: i64) -> Result<AccountState, StoreError> {
    match number {
        0 => Ok(AccountState::Ok),
        1 => Ok(AccountState::NeedsSignIn),
        _ => Err(unknown("account state", number)),
    }
}

fn account_state_number(state: AccountState) -> i64 {
    match state {
        AccountState::Ok => 0,
        AccountState::NeedsSignIn => 1,
    }
}

fn calendar_access(number: i64) -> Result<CalendarAccess, StoreError> {
    match number {
        0 => Ok(CalendarAccess::FreeBusyReader),
        1 => Ok(CalendarAccess::Reader),
        2 => Ok(CalendarAccess::Writer),
        3 => Ok(CalendarAccess::Owner),
        _ => Err(unknown("calendar access", number)),
    }
}

fn calendar_access_number(access: CalendarAccess) -> i64 {
    match access {
        CalendarAccess::FreeBusyReader => 0,
        CalendarAccess::Reader => 1,
        CalendarAccess::Writer => 2,
        CalendarAccess::Owner => 3,
    }
}

fn reminder_method(number: i64) -> Result<ReminderMethod, StoreError> {
    match number {
        0 => Ok(ReminderMethod::Popup),
        1 => Ok(ReminderMethod::Email),
        _ => Err(unknown("reminder method", number)),
    }
}

fn reminder_method_number(method: ReminderMethod) -> i64 {
    match method {
        ReminderMethod::Popup => 0,
        ReminderMethod::Email => 1,
    }
}

fn status_number(status: EventStatus) -> i64 {
    match status {
        EventStatus::Confirmed => 0,
        EventStatus::Tentative => 1,
        EventStatus::Cancelled => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seconds_round_down_before_1970_as_dotnet_does() {
        let at = |text: &str| unix_seconds(text.parse().unwrap());
        assert_eq!(at("1969-12-31T23:59:59.5Z"), -1);
        assert_eq!(at("1970-01-01T00:00:00.5Z"), 0);
        assert_eq!(at("1969-12-31T23:59:59Z"), -1);
    }

    #[test]
    fn times_are_written_as_dotnets_round_trip_format() {
        let at: Timestamp = "2026-11-06T09:30:00.123456789+02:00".parse().unwrap();
        assert_eq!(round_trip_text(at), "2026-11-06T07:30:00.1234567+00:00");
    }

    #[test]
    fn reminders_are_written_and_read_in_the_csharp_shape() {
        let reminders = [
            Reminder {
                method: ReminderMethod::Email,
                minutes_before: 1440,
            },
            Reminder {
                method: ReminderMethod::Popup,
                minutes_before: 0,
            },
        ];
        let text = write_reminders(&reminders);
        assert_eq!(
            text,
            r#"[{"Method":1,"MinutesBefore":1440},{"Method":0,"MinutesBefore":0}]"#
        );
        assert_eq!(read_reminders(&text).unwrap(), reminders);
        assert_eq!(read_reminders("[]").unwrap(), []);
        assert_eq!(read_reminders("null").unwrap(), []);
        assert!(read_reminders(r#"[{"Method":5,"MinutesBefore":1}]"#).is_err());
        assert_eq!(
            read_reminders(r#"[{"MinutesBefore":5},{"method":1,"Extra":2}]"#).unwrap(),
            [
                Reminder {
                    method: ReminderMethod::Popup,
                    minutes_before: 5
                },
                Reminder {
                    method: ReminderMethod::Popup,
                    minutes_before: 0
                },
            ]
        );
        assert!(read_reminders("[null]").is_err());
        assert!(read_reminders(r#"[{"Method":"1"}]"#).is_err());
    }
}

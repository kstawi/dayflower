// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Golden test for the cache: `tests/corpus/storage.json`, recorded from the C# `SqliteCalendarStore`
//! (`tools/Dayflower.DevTool/CorpusStorage.cs`). Each case's operations run on a new Rust cache; every result must be
//! C#'s, and after each change every row of every table, with its SQLite type, must be C#'s too, with the same schema,
//! `user_version` and journal mode. Then the file C# left is rebuilt from its last dump and must read the same in Rust
//! (docs/RUST-PORT.md, section 2: a C#-written cache).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use dayflower_core::model::{
    AccountRecord, AccountState, CalendarAccess, CalendarEvent, CalendarRecord, EventKey,
    EventStatus, EventTime, Reminder, ReminderMethod,
};
use dayflower_core::providers::{CalendarListChanges, EventChange, EventChangeSet, EventUpdate};
use dayflower_core::storage::{CalendarStore, StoredEvent};
use dayflower_storage::SqliteCalendarStore;
use jiff::Timestamp;
use jiff::civil::Date;
use jiff::fmt::temporal::Pieces;
use jiff::tz::TimeZone;
use rusqlite::Connection;
use rusqlite::types::Value as Sql;
use serde_json::{Value, json};

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/storage.json"
);

/// 400 years, one Gregorian cycle, in seconds: a twin moved by it has the same weekdays.
const FOUR_HUNDRED_YEARS: i64 = 146_097 * 86_400;

/// A case the project owner decided should differ from C# (docs/RUST-PORT.md, section 8).
struct Decided {
    case: &'static str,
    why: Why,
}

enum Why {
    /// 2026-12-08: where C# throws only because a time falls before .NET's first moment, Rust gives its normal
    /// results. Checked against `twin`, the same case 400 years later, moved back.
    BeforeYear1 { twin: &'static str },
    /// 2026-12-09: the event query takes moments; C# adds its 28 hours on the clock it was asked in and throws ahead
    /// of UTC in the last hours of 9999. Checked against `twin`, the same moments asked in UTC.
    LocalClockAt9999 { twin: &'static str },
    /// 2026-12-09: a number only a later version could write, or an empty reminder entry, makes reading the accounts or
    /// calendars fail, where C# keeps it. Rust may fail only where C#'s answer holds such a value, with an error that
    /// names its kind.
    UnknownValue,
}

const DECIDED: &[Decided] = &[
    Decided {
        case: "time: a whole day on 1 January of the year 1",
        why: Why::BeforeYear1 {
            twin: "twin: a whole day on 1 January of the year 401",
        },
    },
    Decided {
        case: "query: a range starting at the year 1",
        why: Why::BeforeYear1 {
            twin: "twin: a range starting at the year 401",
        },
    },
    Decided {
        case: "query: a range in the last hours of 9999, asked ahead of UTC",
        why: Why::LocalClockAt9999 {
            twin: "twin: the same range asked in UTC",
        },
    },
    Decided {
        case: "cache: an empty entry in the reminders",
        why: Why::UnknownValue,
    },
    Decided {
        case: "cache: a reminder method it doesn't know",
        why: Why::UnknownValue,
    },
    Decided {
        case: "cache: an account state it doesn't know",
        why: Why::UnknownValue,
    },
    Decided {
        case: "cache: a calendar access it doesn't know",
        why: Why::UnknownValue,
    },
];

static FILES: AtomicUsize = AtomicUsize::new(0);

/// A new cache file's path in the temp folder, and its removal (with its WAL files) when dropped.
struct TempFile(PathBuf);

impl TempFile {
    fn new() -> Self {
        let n = FILES.fetch_add(1, Ordering::Relaxed);
        Self(std::env::temp_dir().join(format!("dayflower-rust-{}-{n}.db", std::process::id())))
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", self.0.display()));
        }
    }
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("a string: {v}"))
}

fn opt(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn hex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A time as the golden files write it: a moment in its own offset, or a whole day.
fn time(text: &str, zone: Option<&str>) -> EventTime {
    if text.len() == 10 {
        return EventTime::Day(text.parse::<Date>().unwrap());
    }
    let pieces = Pieces::parse(text).unwrap_or_else(|e| panic!("{text:?}: {e}"));
    let offset = pieces
        .to_numeric_offset()
        .unwrap_or_else(|| panic!("{text:?} has an offset"));
    let wall = pieces.date().to_datetime(pieces.time().unwrap());
    let moment = offset
        .to_timestamp(wall)
        .unwrap()
        .to_zoned_datetime(TimeZone::fixed(offset));
    EventTime::at(moment, zone)
}

fn account(v: &Value) -> AccountRecord {
    AccountRecord {
        id: s(&v["id"]).to_owned(),
        provider_id: s(&v["provider_id"]).to_owned(),
        email: s(&v["email"]).to_owned(),
        display_name: opt(&v["display_name"]),
        sort_order: 0,
        state: match s(&v["state"]) {
            "Ok" => AccountState::Ok,
            "NeedsSignIn" => AccountState::NeedsSignIn,
            other => panic!("state {other}"),
        },
        last_synced_utc: None,
    }
}

fn calendar(v: &Value) -> CalendarRecord {
    CalendarRecord {
        account_id: s(&v["account_id"]).to_owned(),
        id: s(&v["id"]).to_owned(),
        name: s(&v["name"]).to_owned(),
        time_zone: opt(&v["time_zone"]),
        background_color: opt(&v["background_color"]),
        foreground_color: opt(&v["foreground_color"]),
        access: match s(&v["access"]) {
            "FreeBusyReader" => CalendarAccess::FreeBusyReader,
            "Reader" => CalendarAccess::Reader,
            "Writer" => CalendarAccess::Writer,
            "Owner" => CalendarAccess::Owner,
            other => panic!("access {other}"),
        },
        is_primary: v["is_primary"].as_bool().unwrap(),
        is_visible: v["is_visible"].as_bool().unwrap(),
        default_reminders: v["default_reminders"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| Reminder {
                method: match s(&r["method"]) {
                    "Popup" => ReminderMethod::Popup,
                    "Email" => ReminderMethod::Email,
                    other => panic!("method {other}"),
                },
                minutes_before: i32::try_from(r["minutes_before"].as_i64().unwrap()).unwrap(),
            })
            .collect(),
    }
}

fn changes(account: &str, calendar: &str, v: &Value) -> Vec<EventChange> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let id = s(&c["id"]).to_owned();
            let Some(e) = c["event"].as_object() else {
                return EventChange {
                    event_id: id,
                    update: None,
                };
            };
            let zone = e["zone"].as_str();
            let mut event = CalendarEvent::new(
                EventKey::new(account, calendar, &id),
                time(s(&e["start"]), zone),
                time(s(&e["end"]), zone),
            );
            event.ical_uid = opt(&e["uid"]);
            event.status = match s(&e["status"]) {
                "Confirmed" => EventStatus::Confirmed,
                "Tentative" => EventStatus::Tentative,
                "Cancelled" => EventStatus::Cancelled,
                other => panic!("status {other}"),
            };
            event.recurrence = e["recurrence"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| s(r).to_owned())
                .collect();
            event.recurring_event_id = opt(&e["series_id"]);
            event.original_start = e["original_start"].as_str().map(|o| time(o, None));
            EventChange {
                event_id: id,
                update: Some(EventUpdate {
                    event,
                    payload: s(&c["payload"]).to_owned(),
                }),
            }
        })
        .collect()
}

fn show_account(a: &AccountRecord) -> Value {
    json!({
        "id": a.id,
        "provider_id": a.provider_id,
        "email": a.email,
        "display_name": a.display_name,
        "sort_order": a.sort_order,
        "state": format!("{:?}", a.state),
        "last_synced_utc": a.last_synced_utc.map(|t| {
            let utc = t.to_zoned_datetime(TimeZone::UTC).datetime();
            format!("{}.{:07}Z", utc.strftime("%Y-%m-%dT%H:%M:%S"), utc.subsec_nanosecond() / 100)
        }),
    })
}

fn show_calendar(c: &CalendarRecord) -> Value {
    json!({
        "account_id": c.account_id,
        "id": c.id,
        "name": c.name,
        "time_zone": c.time_zone,
        "background_color": c.background_color,
        "foreground_color": c.foreground_color,
        "access": format!("{:?}", c.access),
        "is_primary": c.is_primary,
        "is_visible": c.is_visible,
        "default_reminders": c.default_reminders.iter()
            .map(|r| json!({"method": format!("{:?}", r.method), "minutes_before": r.minutes_before}))
            .collect::<Vec<_>>(),
    })
}

fn show_stored(events: &[StoredEvent]) -> Value {
    events
        .iter()
        .map(|e| {
            json!({
                "account_id": e.key.account_id,
                "calendar_id": e.key.calendar_id,
                "id": e.key.event_id,
                "provider": e.provider_id,
                "payload": e.payload,
            })
        })
        .collect()
}

/// Runs one operation as `RunStorageOp` does in C#: a query's answer, or null for a change; an error as its text.
fn run(store: &mut SqliteCalendarStore, path: &Path, op: &Value) -> Result<Value, String> {
    let text = |f: &str| s(&op[f]).to_owned();
    let err = |e: dayflower_core::storage::StoreError| e.message;
    let at = |f: &str| text(f).parse::<Timestamp>().unwrap();
    let key = |id: &str| EventKey::new(&text("account"), &text("calendar"), &text(id));
    Ok(match s(&op["op"]) {
        "reopen" => {
            *store = SqliteCalendarStore::open(path).map_err(err)?;
            Value::Null
        }
        "sql" => {
            Connection::open(path)
                .and_then(|db| db.execute_batch(&text("sql")))
                .map_err(|e| e.to_string())?;
            Value::Null
        }
        "save_account" => {
            store
                .save_account(&account(&op["account"]), &hex(&text("secret")))
                .map_err(err)?;
            Value::Null
        }
        "set_account_state" => {
            let state = if text("state") == "Ok" {
                AccountState::Ok
            } else {
                AccountState::NeedsSignIn
            };
            store
                .set_account_state(&text("account"), state)
                .map_err(err)?;
            Value::Null
        }
        "set_account_synced" => {
            store
                .set_account_synced(&text("account"), at("at"))
                .map_err(err)?;
            Value::Null
        }
        "remove_account" => {
            store.remove_account(&text("account")).map_err(err)?;
            Value::Null
        }
        "apply_calendar_changes" => {
            let changes = CalendarListChanges {
                is_full_sync: op["full"].as_bool().unwrap(),
                changed: op["changed"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(calendar)
                    .collect(),
                removed_ids: op["removed"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| s(r).to_owned())
                    .collect(),
                next_sync_token: opt(&op["next"]),
            };
            store
                .apply_calendar_changes(&text("account"), &changes)
                .map_err(err)?;
            Value::Null
        }
        "set_calendar_visible" => {
            let visible = op["visible"].as_bool().unwrap();
            store
                .set_calendar_visible(&text("account"), &text("calendar"), visible)
                .map_err(err)?;
            Value::Null
        }
        "apply_event_changes" => {
            let set = EventChangeSet {
                is_full_sync: op["full"].as_bool().unwrap(),
                changes: changes(&text("account"), &text("calendar"), &op["changes"]),
                next_sync_token: opt(&op["next"]),
            };
            store
                .apply_event_changes(&text("account"), &text("calendar"), &set)
                .map_err(err)?;
            Value::Null
        }
        "apply_local_changes" => {
            let list = changes(&text("account"), &text("calendar"), &op["changes"]);
            store
                .apply_local_changes(&text("account"), &text("calendar"), &list)
                .map_err(err)?;
            Value::Null
        }
        "accounts" => store
            .accounts()
            .map_err(err)?
            .iter()
            .map(show_account)
            .collect(),
        "account_secret" => json!(
            store
                .account_secret(&text("account"))
                .map_err(err)?
                .map(|b| to_hex(&b))
        ),
        "calendars" => store
            .calendars(op["account"].as_str())
            .map_err(err)?
            .iter()
            .map(show_calendar)
            .collect(),
        "calendar_list_sync_token" => json!(
            store
                .calendar_list_sync_token(&text("account"))
                .map_err(err)?
        ),
        "event_sync_token" => json!(
            store
                .event_sync_token(&text("account"), &text("calendar"))
                .map_err(err)?
        ),
        "events" => show_stored(&store.events(at("from"), at("to")).map_err(err)?),
        "event" => store
            .event(&key("id"))
            .map_err(err)?
            .map_or(Value::Null, |e| show_stored(&[e])[0].clone()),
        "overrides" => show_stored(&store.occurrence_overrides(&key("series")).map_err(err)?),
        "stats" => {
            let st = store.stats().map_err(err)?;
            json!({
                "accounts": st.accounts,
                "calendars": st.calendars,
                "events": st.events,
                "series": st.series,
                "occurrence_overrides": st.occurrence_overrides,
            })
        }
        other => panic!("operation {other}"),
    })
}

/// What the app reads from a cache, as `ReadBack` in C#; an error as {"throws": ...}.
fn reads(store: &SqliteCalendarStore) -> Value {
    let read = || -> Result<Value, String> {
        let err = |e: dayflower_core::storage::StoreError| e.message;
        let accounts = store.accounts().map_err(err)?;
        let calendars = store.calendars(None).map_err(err)?;
        let mut secrets = Vec::new();
        let mut list_tokens = Vec::new();
        for a in &accounts {
            secrets.push(to_hex(
                &store
                    .account_secret(&a.id)
                    .map_err(err)?
                    .unwrap_or_default(),
            ));
            list_tokens.push(store.calendar_list_sync_token(&a.id).map_err(err)?);
        }
        let mut event_tokens = Vec::new();
        for c in &calendars {
            event_tokens.push(store.event_sync_token(&c.account_id, &c.id).map_err(err)?);
        }
        let events = store
            .events(
                "1900-01-01T00:00:00Z".parse().unwrap(),
                "2200-01-01T00:00:00Z".parse().unwrap(),
            )
            .map_err(err)?;
        let st = store.stats().map_err(err)?;
        Ok(json!({
            "accounts": accounts.iter().map(show_account).collect::<Vec<_>>(),
            "secrets": secrets,
            "list_tokens": list_tokens,
            "calendars": calendars.iter().map(show_calendar).collect::<Vec<_>>(),
            "event_tokens": event_tokens,
            "events": show_stored(&events),
            "stats": [st.accounts, st.calendars, st.events, st.series, st.occurrence_overrides],
        }))
    };
    read().unwrap_or_else(|message| json!({"throws": "error", "message": message}))
}

/// Every row of every table in primary-key order, each value as [its SQLite type, the value] starting with its
/// `rowid` (which decides the order of a query without ORDER BY), the schema, `user_version` and the journal mode, as
/// `DumpCache` in C#.
fn dump(path: &Path) -> Value {
    let db = Connection::open(path).unwrap();
    let schema: Vec<Value> = {
        let mut cmd = db
            .prepare("SELECT type, name, tbl_name, sql FROM sqlite_master ORDER BY name")
            .unwrap();
        cmd.query_map([], |r| {
            Ok(json!([
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?
            ]))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect()
    };
    let mut tables = serde_json::Map::new();
    for (table, key) in [
        ("accounts", "id"),
        ("calendars", "account_id, id"),
        ("events", "account_id, calendar_id, id"),
    ] {
        let columns: Vec<String> = {
            let mut cmd = db.prepare(&format!("PRAGMA table_info({table})")).unwrap();
            let names = cmd
                .query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .map(Result::unwrap);
            std::iter::once("rowid".to_owned()).chain(names).collect()
        };
        let mut rows = Vec::new();
        if columns.len() > 1 {
            let select: Vec<String> = columns
                .iter()
                .map(|c| format!("typeof({c}), {c}"))
                .collect();
            let mut cmd = db
                .prepare(&format!(
                    "SELECT {} FROM {table} ORDER BY {key}",
                    select.join(", ")
                ))
                .unwrap();
            let mut result = cmd.query([]).unwrap();
            while let Some(r) = result.next().unwrap() {
                let row: Vec<Value> = (0..columns.len())
                    .map(|i| {
                        let kind: String = r.get(2 * i).unwrap();
                        let value = match r.get::<_, Sql>(2 * i + 1).unwrap() {
                            Sql::Integer(n) => json!(n),
                            Sql::Real(x) => json!(x),
                            Sql::Text(t) => json!(t),
                            Sql::Blob(b) => json!(to_hex(&b)),
                            Sql::Null => Value::Null,
                        };
                        json!([kind, value])
                    })
                    .collect();
                rows.push(Value::Array(row));
            }
        }
        tables.insert(table.to_owned(), json!({"columns": columns, "rows": rows}));
    }
    let user_version: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    let journal_mode: String = db
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    json!({"user_version": user_version, "journal_mode": journal_mode, "schema": schema, "tables": tables})
}

/// The file C# left, rebuilt from its dump: the schema as SQLite stored it, the rows with their types, then the
/// journal mode and `user_version`.
fn rebuild(path: &Path, dump: &Value) {
    let db = Connection::open(path).unwrap();
    for entry in dump["schema"].as_array().unwrap() {
        if let Some(sql) = entry[3].as_str() {
            db.execute_batch(sql).unwrap();
        }
    }
    for (table, data) in dump["tables"].as_object().unwrap() {
        let columns: Vec<&str> = data["columns"].as_array().unwrap().iter().map(s).collect();
        let marks = vec!["?"; columns.len()].join(", ");
        let sql = format!(
            "INSERT INTO {table} ({}) VALUES ({marks})",
            columns.join(", ")
        );
        for row in data["rows"].as_array().unwrap() {
            let values: Vec<Sql> = row
                .as_array()
                .unwrap()
                .iter()
                .map(|cell| match (s(&cell[0]), &cell[1]) {
                    ("integer", v) => Sql::Integer(v.as_i64().unwrap()),
                    ("real", v) => Sql::Real(v.as_f64().unwrap()),
                    ("text", v) => Sql::Text(s(v).to_owned()),
                    ("blob", v) => Sql::Blob(hex(s(v))),
                    _ => Sql::Null,
                })
                .collect();
            db.execute(&sql, rusqlite::params_from_iter(values))
                .unwrap();
        }
    }
    db.query_row(
        &format!("PRAGMA journal_mode = {}", s(&dump["journal_mode"])),
        [],
        |_| Ok(()),
    )
    .unwrap();
    db.execute_batch(&format!("PRAGMA user_version = {}", dump["user_version"]))
        .unwrap();
}

/// A twin's dump moved back by `seconds`: its events' Unix-second columns.
fn moved_back(dump: &Value, seconds: i64) -> Value {
    let mut dump = dump.clone();
    let columns: Vec<String> = dump["tables"]["events"]["columns"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| s(c).to_owned())
        .collect();
    for row in dump["tables"]["events"]["rows"].as_array_mut().unwrap() {
        for (i, cell) in row.as_array_mut().unwrap().iter_mut().enumerate() {
            if ["range_start", "range_end", "original_start"].contains(&columns[i].as_str())
                && let Some(n) = cell[1].as_i64()
            {
                cell[1] = json!(n - seconds);
            }
        }
    }
    dump
}

/// The kinds of value C# kept in an answer that a later version could write ("7" for a state, "9" for an access, "2"
/// for a reminder method) or that it never writes (an empty reminder entry), as the Rust error names them.
fn unknown_kinds(v: &Value) -> Vec<&'static str> {
    let mut kinds = Vec::new();
    match v {
        Value::Object(map) => {
            for (key, value) in map {
                let number = value.as_str().is_some_and(|t| t.parse::<i64>().is_ok());
                match key.as_str() {
                    "state" if number => kinds.push("account state"),
                    "access" if number => kinds.push("calendar access"),
                    "method" if number => kinds.push("reminder method"),
                    "default_reminders"
                        if value.as_array().is_some_and(|r| r.contains(&Value::Null)) =>
                    {
                        kinds.push("empty reminder");
                    }
                    _ => kinds.extend(unknown_kinds(value)),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|i| kinds.extend(unknown_kinds(i))),
        _ => {}
    }
    kinds
}

/// Whether a Rust error is the one the 2026-12-09 decision gives for a value of one of `kinds`.
fn names_unknown(message: &str, kinds: &[&str]) -> bool {
    message.contains(UNKNOWN) && kinds.iter().any(|kind| message.contains(kind))
}

/// A golden-file value with every date in it moved by `years` ("2026-11-06…" to "2426-11-06…").
fn moved_years(v: &Value, years: i64) -> Value {
    match v {
        Value::String(t)
            if t.len() >= 10
                && t[..4].bytes().all(|b| b.is_ascii_digit())
                && t.as_bytes()[4] == b'-' =>
        {
            json!(format!(
                "{:04}{}",
                t[..4].parse::<i64>().unwrap() + years,
                &t[4..]
            ))
        }
        Value::Array(items) => Value::Array(items.iter().map(|i| moved_years(i, years)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), moved_years(v, years)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// Whether `twin` is the case's operation as its ruling says: every date 400 years later, or the same moments.
fn is_twin_of(op: &Value, twin: &Value, years: i64) -> bool {
    if years != 0 {
        return moved_years(op, years) == *twin;
    }
    let at = |v: &Value, f: &str| v[f].as_str().and_then(|t| t.parse::<Timestamp>().ok());
    let mut rest = (op.clone(), twin.clone());
    for f in ["from", "to"] {
        if at(op, f).is_none() || at(op, f) != at(twin, f) {
            return false;
        }
        rest.0[f] = Value::Null;
        rest.1[f] = Value::Null;
    }
    rest.0 == rest.1
}

/// The step's outcome as C# recorded it: its answer, or what it threw.
fn csharp(step: &Value) -> Result<Value, (String, String)> {
    match step.get("throws") {
        Some(kind) => Err((s(kind).to_owned(), s(&step["message"]).to_owned())),
        None => Ok(step.get("result").cloned().unwrap_or(Value::Null)),
    }
}

/// Whether Rust's outcome is C#'s: the same answer, or both failing (an SQLite error with SQLite's own words).
fn same(want: &Result<Value, (String, String)>, got: &Result<Value, String>) -> bool {
    match (want, got) {
        (Ok(want), Ok(got)) => want == got,
        (Err((kind, message)), Err(got)) => match kind.as_str() {
            // SQLite's own words, which C# quotes.
            "SqliteException" => message.contains(got.as_str()),
            // C#'s dates can't hold the event query's window.
            "ArgumentOutOfRangeException" => got.contains("past the last date the cache can hold"),
            _ => false,
        },
        _ => false,
    }
}

/// The words a Rust error has when it read a number only a later version could write.
const UNKNOWN: &str = "this version doesn't know";

#[test]
fn every_recorded_cache_operation_leaves_the_same_rows_as_in_csharp() {
    let corpus: Value = serde_json::from_str(&std::fs::read_to_string(CORPUS).unwrap()).unwrap();
    let cases = corpus["cases"].as_array().unwrap();
    assert!(
        cases.len() >= 47,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );
    let by_name = |name: &str| {
        cases
            .iter()
            .find(|c| c["name"] == name)
            .unwrap_or_else(|| panic!("{name} is recorded"))
    };

    let (mut compared, mut decided, mut differences) = (0, 0, Vec::new());
    for case in cases {
        let name = s(&case["name"]);
        let decision = DECIDED.iter().find(|d| d.case == name);
        let file = TempFile::new();
        let mut store = SqliteCalendarStore::open(&file.0).unwrap();
        let steps = case["steps"].as_array().unwrap();
        for (index, step) in steps.iter().enumerate() {
            compared += 1;
            let got = run(&mut store, &file.0, &step["op"]);
            let mut want = csharp(step);
            let mut want_dump = step.get("dump").cloned();
            match decision.map(|d| &d.why) {
                // Only where C#'s dates couldn't hold a time, and only against a twin of the same operation.
                Some(why @ (Why::BeforeYear1 { twin } | Why::LocalClockAt9999 { twin }))
                    if want
                        .as_ref()
                        .is_err_and(|(kind, _)| kind == "ArgumentOutOfRangeException") =>
                {
                    let years = if matches!(why, Why::BeforeYear1 { .. }) {
                        400
                    } else {
                        0
                    };
                    let twin_step = &by_name(twin)["steps"][index];
                    if !is_twin_of(&step["op"], &twin_step["op"], years) {
                        differences.push(format!(
                            "{name}, step {index}: its twin's operation isn't this one's"
                        ));
                        continue;
                    }
                    want = csharp(twin_step);
                    let shift = if years == 400 { FOUR_HUNDRED_YEARS } else { 0 };
                    want_dump = twin_step.get("dump").map(|d| moved_back(d, shift));
                    decided += 1;
                }
                Some(Why::UnknownValue)
                    if want.as_ref().is_ok_and(|w| !unknown_kinds(w).is_empty())
                        && got.as_ref().is_err_and(|e| {
                            names_unknown(e, &unknown_kinds(want.as_ref().unwrap()))
                        }) =>
                {
                    decided += 1;
                    continue;
                }
                _ => {}
            }
            if !same(&want, &got) {
                differences.push(format!(
                    "{name}, step {index} ({})\n  C#:   {want:?}\n  Rust: {got:?}",
                    step["op"]["op"]
                ));
            }
            if let Some(want_dump) = want_dump {
                let got_dump = dump(&file.0);
                if got_dump != want_dump {
                    differences.push(format!("{name}, step {index}: the rows differ\n  C#:   {want_dump}\n  Rust: {got_dump}"));
                }
            }
        }

        // What the app reads back from this cache, then from the file C# left.
        let mut want_reads = case["reads"].clone();
        match decision.map(|d| &d.why) {
            Some(Why::BeforeYear1 { twin }) => want_reads = by_name(twin)["reads"].clone(),
            Some(Why::LocalClockAt9999 { .. }) => {}
            Some(Why::UnknownValue) => assert!(
                !unknown_kinds(&want_reads).is_empty(),
                "{name}: nothing unknown in C#'s reads"
            ),
            None => {}
        }
        let unknown_ok = |got: &Value| {
            matches!(decision.map(|d| &d.why), Some(Why::UnknownValue))
                && got["message"]
                    .as_str()
                    .is_some_and(|m| names_unknown(m, &unknown_kinds(&case["reads"])))
        };
        let got_reads = reads(&store);
        if got_reads != want_reads && !unknown_ok(&got_reads) {
            differences.push(format!(
                "{name}: reads differ\n  C#:   {want_reads}\n  Rust: {got_reads}"
            ));
        }
        if let Some(last) = steps.iter().rev().find_map(|st| st.get("dump")) {
            let csharp_file = TempFile::new();
            rebuild(&csharp_file.0, last);
            let got = reads(&SqliteCalendarStore::open(&csharp_file.0).unwrap());
            if got != case["reads"] && !unknown_ok(&got) {
                differences.push(format!(
                    "{name}: C#'s file reads differently\n  C#:   {}\n  Rust: {got}",
                    case["reads"]
                ));
            }
        }
    }

    eprintln!(
        "storage: {} cases ({compared} steps) compared, {} different, {decided} decided",
        cases.len(),
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

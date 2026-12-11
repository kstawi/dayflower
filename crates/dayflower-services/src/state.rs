// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! reminders.json and invitations.json: what the reminder scheduler and the invitation watcher remember between runs.
//! Ported from the private `ReminderScheduler.ReminderState` and `InvitationWatcher.State`; both files are written and
//! read as System.Text.Json does it there (`tests/corpus/app-state.json`).

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use jiff::ZonedDateTime;
use serde_json::{Map, Value};
use tracing::warn;

use crate::json::{self, Unreadable};

pub(crate) const REMINDERS_FILE: &str = "reminders.json";
pub(crate) const INVITATIONS_FILE: &str = "invitations.json";

/// Which reminders were shown and when they fired (by `PlannedReminder::key`), and snoozes (by notification ID),
/// each moment in the offset it was saved with. Kept in key order: the file's key order may differ from C#'s
/// (docs/RUST-PORT.md, section 2, "Differences that are fine").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ReminderState {
    pub shown: BTreeMap<String, ZonedDateTime>,
    pub snoozed: BTreeMap<String, ZonedDateTime>,
}

impl ReminderState {
    /// The file's text, as C# writes it: `{"Shown":{...},"Snoozed":{...}}`.
    pub fn to_json(&self) -> String {
        let map = |values: &BTreeMap<String, ZonedDateTime>| {
            let entries: Vec<String> = values
                .iter()
                // .NET writes a DateTimeOffset's text as it is, unescaped (its "+" included).
                .map(|(key, at)| format!("{}:\"{}\"", json::string(key), json::moment(at)))
                .collect();
            format!("{{{}}}", entries.join(","))
        };
        format!(
            "{{\"Shown\":{},\"Snoozed\":{}}}",
            map(&self.shown),
            map(&self.snoozed)
        )
    }

    /// # Errors
    ///
    /// [`Unreadable`] where .NET throws `JsonException`.
    pub fn from_json(text: &str) -> Result<Self, Unreadable> {
        let mut state = Self::default();
        let fields = match json::parse(text)? {
            Value::Null => return Ok(state),
            Value::Object(fields) => fields,
            _ => return Err(Unreadable),
        };
        for (name, value) in &fields {
            match name.as_str() {
                "Shown" => state.shown = moments(value)?,
                "Snoozed" => state.snoozed = moments(value)?,
                _ => {}
            }
        }
        Ok(state)
    }

    /// The state in `folder`, or none when there's no file or it can't be read, as `ReminderState.Load`.
    pub fn load(folder: &Path) -> Self {
        load(folder, REMINDERS_FILE, Self::from_json)
    }

    /// Writes the file. As in C#, a failure isn't fatal: at worst a reminder is repeated after a restart.
    pub fn save(&self, folder: &Path) {
        save(folder, REMINDERS_FILE, &self.to_json());
    }
}

// C# keeps a `null` dictionary, which it never writes, and fails at the next check; it reads as empty here, as a
// hand-edited setting reads as its default (accepted differences, 2026-12-11).
fn moments(value: &Value) -> Result<BTreeMap<String, ZonedDateTime>, Unreadable> {
    let entries: &Map<String, Value> = match value {
        Value::Null => return Ok(BTreeMap::new()),
        Value::Object(entries) => entries,
        _ => return Err(Unreadable),
    };
    entries
        .iter()
        .map(|(key, at)| {
            let at = at.as_str().and_then(json::parse_moment).ok_or(Unreadable)?;
            Ok((key.clone(), at))
        })
        .collect()
}

/// The invitations already seen ("account|calendar|eventId") and the accounts looked at, in the order C#'s sets
/// enumerate them: the order they were added in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct InvitationState {
    pub known: Vec<String>,
    pub seeded: Vec<String>,
}

impl InvitationState {
    pub fn to_json(&self) -> String {
        let list = |values: &[String]| {
            let entries: Vec<String> = values.iter().map(|v| json::string(v)).collect();
            format!("[{}]", entries.join(","))
        };
        format!(
            "{{\"Known\":{},\"Seeded\":{}}}",
            list(&self.known),
            list(&self.seeded)
        )
    }

    /// # Errors
    ///
    /// [`Unreadable`] where .NET throws `JsonException`.
    pub fn from_json(text: &str) -> Result<Self, Unreadable> {
        let mut state = Self::default();
        let fields = match json::parse(text)? {
            Value::Null => return Ok(state),
            Value::Object(fields) => fields,
            _ => return Err(Unreadable),
        };
        for (name, value) in &fields {
            match name.as_str() {
                "Known" => state.known = set(value)?,
                "Seeded" => state.seeded = set(value)?,
                _ => {}
            }
        }
        Ok(state)
    }

    pub fn load(folder: &Path) -> Self {
        load(folder, INVITATIONS_FILE, Self::from_json)
    }

    /// Writes the file. As in C#, a failure isn't fatal: at worst an invitation is announced again.
    pub fn save(&self, folder: &Path) {
        save(folder, INVITATIONS_FILE, &self.to_json());
    }
}

/// A `HashSet<string>` as .NET reads it: each entry once, in the order first met.
// C# keeps a `null` set (and fails when it's used) and a `null` entry, neither of which it writes; here a `null` set
// reads as empty and a `null` entry is left out, as a hand-edited setting reads as its default (accepted differences,
// 2026-12-11).
fn set(value: &Value) -> Result<Vec<String>, Unreadable> {
    let entries = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(entries) => entries,
        _ => return Err(Unreadable),
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for entry in entries {
        if let Some(text) = json::text(entry)?
            && seen.insert(text.clone())
        {
            result.push(text);
        }
    }
    Ok(result)
}

fn load<T: Default>(folder: &Path, name: &str, read: fn(&str) -> Result<T, Unreadable>) -> T {
    let path = folder.join(name);
    match json::read_file(&path) {
        Ok(None) => T::default(),
        // C# starts afresh without a log line.
        Ok(Some(text)) => read(&text).unwrap_or_default(),
        // C# lets an error other than an IOException (no permission, say) through, ending the app; logged instead
        // (an accepted difference, 2026-12-11).
        Err(error) => {
            warn!(path = %path.display(), %error, "Couldn't read the saved state; starting afresh");
            T::default()
        }
    }
}

// C# catches only IOException here, and another error (no permission, say) ends the app; logged instead (an
// accepted difference, 2026-12-11).
fn save(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    if let Err(error) = std::fs::write(&path, text) {
        warn!(path = %path.display(), %error, "Couldn't save the state");
    }
}

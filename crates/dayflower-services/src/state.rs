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
}

// A `null` dictionary, which C# never writes (it keeps it and fails at the next check), makes the file unreadable, so
// it reads as empty: "reminders.json or invitations.json holding values the C# app never writes ... reads as empty"
// (decided 2026-12-11, hand-edited files).
fn moments(value: &Value) -> Result<BTreeMap<String, ZonedDateTime>, Unreadable> {
    let entries: &Map<String, Value> = match value {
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
// A `null` set or entry, which C# never writes (it keeps them and fails when they're used), makes the file
// unreadable, so it reads as empty (decided 2026-12-11, hand-edited files).
fn set(value: &Value) -> Result<Vec<String>, Unreadable> {
    let Value::Array(entries) = value else {
        return Err(Unreadable);
    };
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for entry in entries {
        let text = entry.as_str().ok_or(Unreadable)?;
        if seen.insert(text) {
            result.push(text.to_owned());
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
pub(crate) fn save(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    if let Err(error) = std::fs::write(&path, text) {
        warn!(path = %path.display(), %error, "Couldn't save the state");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder_with(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!(
            "dayflower-services-state-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(name), bytes).unwrap();
        folder
    }

    /// Decided 2026-12-11 (hand-edited files): "a time without its offset" makes reminders.json read as empty; .NET
    /// reads it on the PC's clock.
    #[test]
    fn a_time_without_its_offset_reads_as_empty() {
        let text = r#"{"Shown":{"a@10":"2026-11-06T08:50:00+01:00","b@10":"2026-11-06T08:50:00"},"Snoozed":{}}"#;
        let folder = folder_with(REMINDERS_FILE, text.as_bytes());
        assert_eq!(ReminderState::load(&folder), ReminderState::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Decided 2026-12-11 (hand-edited files): "another text encoding" makes the file read as empty; .NET reads
    /// UTF-32 by its mark.
    #[test]
    fn a_utf32_state_file_reads_as_empty() {
        for little in [true, false] {
            let mut bytes: Vec<u8> = if little {
                vec![0xFF, 0xFE, 0, 0]
            } else {
                vec![0, 0, 0xFE, 0xFF]
            };
            for c in r#"{"Known":["a"],"Seeded":["google:1"]}"#.chars() {
                let unit = u32::from(c);
                bytes.extend(if little {
                    unit.to_le_bytes()
                } else {
                    unit.to_be_bytes()
                });
            }
            let folder = folder_with(INVITATIONS_FILE, &bytes);
            assert_eq!(
                InvitationState::load(&folder),
                InvitationState::default(),
                "little-endian: {little}"
            );
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}

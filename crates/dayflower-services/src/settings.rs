// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The user's preferences, kept in settings.json next to the cache. Ported from `AppSettings.cs`; the file is
//! written and read as System.Text.Json does it there (`tests/corpus/app-settings.json`).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{PoisonError, RwLock};

use serde_json::{Map, Value};
use tracing::warn;

use crate::json::{self, Unreadable};

/// The app's colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// User preferences. The Settings page edits them (step 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSettings {
    pub theme: Theme,
    /// Hours the day and week views start and end shading as outside working time.
    pub workday_start_hour: i32,
    pub workday_end_hour: i32,
    /// How many minutes before a meeting starts its Join button appears on the event in the grid.
    pub join_lead_minutes: i32,
    /// A second notification, with Join, when a meeting starts.
    pub starting_now_alert: bool,
    /// Reminders stay on screen until dealt with (Windows' reminder style), rather than fading away.
    pub keep_reminders_on_screen: bool,
    /// The calendar the last new event went to ("accountId|calendarId"), to suggest for the next one.
    pub last_calendar: Option<String>,
    /// The calendar new events go to ("accountId|calendarId"); `None` means the last one used.
    pub default_calendar: Option<String>,
    /// Show invitations the user declined (struck through), as Google Calendar's "Show declined events".
    pub show_declined_events: bool,
    /// A notification with Accept / Maybe / Decline when a new invitation arrives.
    pub invitation_notifications: bool,
    /// The world clock's time zones, in the order shown.
    pub world_clocks: Vec<WorldClockEntry>,
    /// Closing the window keeps Dayflower running, so reminders and invitations still arrive. When off, closing the
    /// window quits it, and starting with Windows opens the window rather than starting hidden.
    pub run_in_background: bool,
    /// Whether the "still running in the background" notice has been shown once.
    pub background_notice_shown: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            workday_start_hour: 8,
            workday_end_hour: 18,
            join_lead_minutes: 10,
            starting_now_alert: true,
            keep_reminders_on_screen: true,
            last_calendar: None,
            default_calendar: None,
            show_declined_events: false,
            invitation_notifications: true,
            world_clocks: Vec::new(),
            run_in_background: true,
            background_notice_shown: false,
        }
    }
}

/// One world clock row: an IANA time zone and the user's name for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldClockEntry {
    pub zone_id: String,
    pub label: String,
}

impl Default for WorldClockEntry {
    fn default() -> Self {
        Self {
            zone_id: "Etc/UTC".to_owned(),
            label: String::new(),
        }
    }
}

const FILE: &str = "settings.json";

impl AppSettings {
    /// settings.json's text as C# writes it: indented with Windows' line ends, names in camelCase, the theme by name,
    /// `null`s written out, text escaped as System.Text.Json escapes it.
    pub fn to_json(&self) -> String {
        let clocks = if self.world_clocks.is_empty() {
            "[]".to_owned()
        } else {
            let entries: Vec<String> = self
                .world_clocks
                .iter()
                .map(|c| {
                    format!(
                        "    {{\r\n      \"zoneId\": {},\r\n      \"label\": {}\r\n    }}",
                        json::string(&c.zone_id),
                        json::string(&c.label)
                    )
                })
                .collect();
            format!("[\r\n{}\r\n  ]", entries.join(",\r\n"))
        };
        let text = |t: &Option<String>| t.as_deref().map_or("null".to_owned(), json::string);
        let theme = match self.theme {
            Theme::System => "\"system\"",
            Theme::Light => "\"light\"",
            Theme::Dark => "\"dark\"",
        };
        let body = [
            format!("\"theme\": {theme}"),
            format!("\"workdayStartHour\": {}", self.workday_start_hour),
            format!("\"workdayEndHour\": {}", self.workday_end_hour),
            format!("\"joinLeadMinutes\": {}", self.join_lead_minutes),
            format!("\"startingNowAlert\": {}", self.starting_now_alert),
            format!(
                "\"keepRemindersOnScreen\": {}",
                self.keep_reminders_on_screen
            ),
            format!("\"lastCalendar\": {}", text(&self.last_calendar)),
            format!("\"defaultCalendar\": {}", text(&self.default_calendar)),
            format!("\"showDeclinedEvents\": {}", self.show_declined_events),
            format!(
                "\"invitationNotifications\": {}",
                self.invitation_notifications
            ),
            format!("\"worldClocks\": {clocks}"),
            format!("\"runInBackground\": {}", self.run_in_background),
            format!(
                "\"backgroundNoticeShown\": {}",
                self.background_notice_shown
            ),
        ]
        .map(|line| format!("  {line}"))
        .join(",\r\n");
        format!("{{\r\n{body}\r\n}}")
    }

    /// Settings from settings.json's text, as `JsonSerializer.Deserialize` reads it there: names exactly as written
    /// (another case is an unknown name), unknown names ignored, the last of a name twice winning, the theme by name
    /// in any case or by number; `null` gives the defaults.
    ///
    /// # Errors
    ///
    /// [`Unreadable`] where .NET throws `JsonException`: broken JSON, or a value of the wrong kind.
    pub(crate) fn from_json(text: &str) -> Result<Self, Unreadable> {
        let mut settings = Self::default();
        let fields = match json::parse(text)? {
            Value::Null => return Ok(settings),
            Value::Object(fields) => fields,
            _ => return Err(Unreadable),
        };
        for (name, value) in &fields {
            match name.as_str() {
                "theme" => settings.theme = theme(value)?,
                "workdayStartHour" => set_int(&mut settings.workday_start_hour, value)?,
                "workdayEndHour" => set_int(&mut settings.workday_end_hour, value)?,
                "joinLeadMinutes" => set_int(&mut settings.join_lead_minutes, value)?,
                "startingNowAlert" => settings.starting_now_alert = json::boolean(value)?,
                "keepRemindersOnScreen" => {
                    settings.keep_reminders_on_screen = json::boolean(value)?
                }
                "lastCalendar" => settings.last_calendar = json::text(value)?,
                "defaultCalendar" => settings.default_calendar = json::text(value)?,
                "showDeclinedEvents" => settings.show_declined_events = json::boolean(value)?,
                "invitationNotifications" => {
                    settings.invitation_notifications = json::boolean(value)?
                }
                "worldClocks" => settings.world_clocks = world_clocks(value)?,
                "runInBackground" => settings.run_in_background = json::boolean(value)?,
                "backgroundNoticeShown" => settings.background_notice_shown = json::boolean(value)?,
                _ => {}
            }
        }
        Ok(settings)
    }

    /// The settings in `folder`, as `AppSettings.Load`: the defaults when there's no file or it can't be read.
    pub fn load(folder: &Path) -> Self {
        let path = folder.join(FILE);
        match json::read_file(&path) {
            Ok(None) => Self::default(),
            Ok(Some(text)) => Self::from_json(&text).unwrap_or_else(|Unreadable| {
                warn!(path = %path.display(), "settings.json can't be read; using the defaults");
                Self::default()
            }),
            // C# lets an error other than an IOException (no permission, say) through, ending the app; logged
            // instead (an accepted difference, 2026-12-11).
            Err(error) => {
                warn!(path = %path.display(), %error, "settings.json can't be read; using the defaults");
                Self::default()
            }
        }
    }

    /// Writes settings.json in `folder`, as `AppSettings.Save`.
    ///
    /// # Errors
    ///
    /// The file couldn't be written.
    pub fn save(&self, folder: &Path) -> io::Result<()> {
        std::fs::write(folder.join(FILE), self.to_json())
    }
}

/// .NET's `JsonStringEnumConverter` reading the theme: a name in any case, a number, or text holding numbers or names
/// joined by commas (combined, as `Enum.Parse` combines them), white space around each part ignored.
// A number other than 0 to 2, which C# keeps (and writes back as a number), reads as System: a value C# never writes,
// put in by hand, reads as the setting's default (an accepted difference, 2026-12-11).
fn theme(value: &Value) -> Result<Theme, Unreadable> {
    let number = match value {
        Value::Number(_) => match json::int32(value)? {
            Some(number) => number,
            None => return Ok(Theme::System),
        },
        Value::String(text) => {
            let mut combined = 0;
            for part in text.split(',') {
                let part = part.trim();
                combined |=
                    if part.starts_with(|c: char| c.is_ascii_digit() || c == '+' || c == '-') {
                        part.parse::<i32>().map_err(|_| Unreadable)?
                    } else if part.eq_ignore_ascii_case("system") {
                        0
                    } else if part.eq_ignore_ascii_case("light") {
                        1
                    } else if part.eq_ignore_ascii_case("dark") {
                        2
                    } else {
                        return Err(Unreadable);
                    };
            }
            combined
        }
        _ => return Err(Unreadable),
    };
    Ok(match number {
        1 => Theme::Light,
        2 => Theme::Dark,
        _ => Theme::System,
    })
}

/// A whole-number setting, left at its default for a form C# never writes (`json::int32`).
fn set_int(setting: &mut i32, value: &Value) -> Result<(), Unreadable> {
    if let Some(number) = json::int32(value)? {
        *setting = number;
    }
    Ok(())
}

/// The world clocks. C# keeps a `null` list, a `null` entry, and a `null` zone or label, none of which it writes (and
/// fails later where they're used); any of them makes the whole list read as empty: "a world-clock list in
/// settings.json with a broken entry (an empty entry, zone or label) reads as an empty list" (decided 2026-12-11,
/// hand-edited files). A value of the wrong kind still makes the file unreadable, as in C#.
fn world_clocks(value: &Value) -> Result<Vec<WorldClockEntry>, Unreadable> {
    let entries = match value {
        Value::Null => return Ok(Vec::new()),
        Value::Array(entries) => entries,
        _ => return Err(Unreadable),
    };
    let mut clocks = Vec::new();
    let mut by_hand = false;
    for entry in entries {
        let fields: &Map<String, Value> = match entry {
            Value::Null => {
                by_hand = true;
                continue;
            }
            Value::Object(fields) => fields,
            _ => return Err(Unreadable),
        };
        let mut clock = WorldClockEntry::default();
        for (name, value) in fields {
            let field = match name.as_str() {
                "zoneId" => &mut clock.zone_id,
                "label" => &mut clock.label,
                _ => continue,
            };
            match json::text(value)? {
                Some(text) => *field = text,
                None => by_hand = true,
            }
        }
        clocks.push(clock);
    }
    Ok(if by_hand { Vec::new() } else { clocks })
}

/// The settings the whole app shares, read once at start-up and saved on every change.
#[derive(Debug)]
pub struct Settings {
    folder: PathBuf,
    values: RwLock<AppSettings>,
}

impl Settings {
    /// Reads settings.json in the data folder `folder`.
    pub fn load(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            values: RwLock::new(AppSettings::load(folder)),
        }
    }

    /// A copy of the current settings.
    pub fn get(&self) -> AppSettings {
        self.values
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Changes the settings and saves them, as setting a property and calling C#'s `Save` does. The change stays
    /// even when saving fails. C#'s `SaveAndApply` also raises `Changed`; the app does what that did after this.
    ///
    /// # Errors
    ///
    /// The file couldn't be written.
    pub fn change(&self, change: impl FnOnce(&mut AppSettings)) -> io::Result<()> {
        let mut values = self.values.write().unwrap_or_else(PoisonError::into_inner);
        change(&mut values);
        values.save(&self.folder)
    }
}

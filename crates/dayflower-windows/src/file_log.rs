// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The app's log file, in the data folder's `logs`, as the C# app's Serilog file (AppServices.cs:51-57): information,
//! warnings and errors, one file a day named `dayflower-YYYYMMDD.log`, the newest 7 kept. The wording and layout of a
//! line may differ from the C# app's (docs/RUST-PORT.md, section 2). It collects the `tracing` events the app's crates
//! write.

use std::fmt::{self, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Serilog's `retainedFileCountLimit`: today's file and the 6 newest before it.
const KEPT: usize = 7;

/// Sends the app's log events to `logs` from now on, with times in `zone`, read once as .NET reads the PC's zone
/// once (the offset is written on each line, so a later zone change leaves no time ambiguous).
///
/// # Errors
///
/// When the app's events already go somewhere.
pub fn start(logs: &Path, zone: TimeZone) -> Result<(), String> {
    tracing::subscriber::set_global_default(FileLog::new(logs, zone)).map_err(|e| e.to_string())
}

struct FileLog {
    folder: PathBuf,
    zone: TimeZone,
    /// The open file and the day it's for.
    file: Mutex<Option<(Date, File)>>,
}

impl FileLog {
    fn new(folder: &Path, zone: TimeZone) -> Self {
        Self {
            folder: folder.to_owned(),
            zone,
            file: Mutex::new(None),
        }
    }

    /// Writes one line to the file of `now`'s day, opening it (and removing old ones) when the day changes. As Serilog
    /// does, a line that can't be written is dropped.
    fn write(&self, now: &ZonedDateTime, line: &str) {
        let Ok(mut current) = self.file.lock() else {
            return;
        };
        let today = now.date();
        if current.as_ref().is_none_or(|(day, _)| *day != today) {
            // shortcut: Serilog tries `_001`, `_002` and so on when another process holds the day's file; here the
            // lines are dropped until the next day. Only one copy of the app runs at a time.
            *current = self.open(today).map(|file| (today, file));
        }
        if let Some((_, file)) = current.as_mut() {
            let _ = file.write_all(line.as_bytes());
        }
    }

    fn open(&self, day: Date) -> Option<File> {
        fs::create_dir_all(&self.folder).ok()?;
        let name = format!("dayflower-{}.log", day.strftime("%Y%m%d"));
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.folder.join(&name))
            .ok()?;
        self.remove_old(&name);
        Some(file)
    }

    /// Serilog's retention, run when a file is opened: the newest 6 logs of the series stay besides `current`, newest
    /// by the date and number in the name. The C# app's logs are the same series, so they count too.
    fn remove_old(&self, current: &str) {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        let mut logs: Vec<String> = entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name != current && is_log(name))
            .collect();
        // "dayflower-20261211.log" sorts before "dayflower-20261211_001.log", as Serilog orders them.
        logs.sort_unstable_by(|a, b| b.cmp(a));
        for old in logs.iter().skip(KEPT - 1) {
            let _ = fs::remove_file(self.folder.join(old));
        }
    }
}

/// A name of the series: `dayflower-` and a date as `yyyyMMdd`, then `_` and a number when Serilog added one.
fn is_log(name: &str) -> bool {
    let Some(rest) = name
        .strip_prefix("dayflower-")
        .and_then(|n| n.strip_suffix(".log"))
    else {
        return false;
    };
    let (date, number) = rest.split_once('_').unwrap_or((rest, "1"));
    date.len() == 8
        && date.bytes().all(|b| b.is_ascii_digit())
        && Date::strptime("%Y%m%d", date).is_ok()
        && !number.is_empty()
        && number.bytes().all(|b| b.is_ascii_digit())
}

/// Serilog's `{Level:u3}`.
fn level(level: &Level) -> &'static str {
    match *level {
        Level::ERROR => "ERR",
        Level::WARN => "WRN",
        Level::INFO => "INF",
        Level::DEBUG => "DBG",
        Level::TRACE => "VRB",
    }
}

/// One line, after the C# app's template `{Timestamp:yyyy-MM-dd HH:mm:ss.fff zzz} [{Level:u3}] {SourceContext}:
/// {Message:lj}{NewLine}{Exception}`: the message, then the event's other fields as `name=value`.
fn line(now: &ZonedDateTime, event: &Event<'_>) -> String {
    struct Fields(String, String);
    impl Visit for Fields {
        // Text unquoted, as Serilog's `:l` writes it.
        fn record_str(&mut self, field: &Field, value: &str) {
            self.record_debug(field, &format_args!("{value}"));
        }
        fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
            if field.name() == "message" {
                let _ = write!(self.0, "{value:?}");
            } else {
                let _ = write!(self.1, " {}={value:?}", field.name());
            }
        }
    }
    let mut fields = Fields(String::new(), String::new());
    event.record(&mut fields);
    let metadata = event.metadata();
    format!(
        "{} [{}] {}: {}{}\r\n",
        now.strftime("%Y-%m-%d %H:%M:%S%.3f %:z"),
        level(metadata.level()),
        metadata.target(),
        fields.0,
        fields.1
    )
}

impl Subscriber for FileLog {
    /// Serilog's `MinimumLevel.Information`.
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= Level::INFO
    }

    // shortcut: spans aren't written (none of the app's crates makes one); write their fields if one comes.
    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let now = Timestamp::now().to_zoned_datetime(self.zone.clone());
        self.write(&now, &line(&now, event));
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up folder under the temp folder, removed when dropped.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("dayflower-log-test-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        fn files(&self) -> Vec<String> {
            let mut names: Vec<String> = fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn information_and_worse_are_written_with_level_source_and_fields() {
        let folder = Folder::new("lines");
        let zone = TimeZone::fixed(jiff::tz::offset(2));
        tracing::subscriber::with_default(FileLog::new(&folder.0, zone), || {
            tracing::trace!("not written");
            tracing::debug!(count = 1, "not written");
            tracing::info!(count = 3, account = "a@example.com", "Planned reminders");
            tracing::warn!("Sync slow");
            tracing::error!(error = "timed out", "Sync run failed");
        });
        let files = folder.files();
        assert_eq!(files.len(), 1, "{files:?}");
        assert!(is_log(&files[0]), "{files:?}");
        let text = fs::read_to_string(folder.0.join(&files[0])).unwrap();
        let lines: Vec<&str> = text.split_terminator("\r\n").collect();
        assert_eq!(lines.len(), 3, "{text}");
        let target = module_path!();
        let rest = |line: &str| line.split_once(" +02:00 ").unwrap().1.to_owned();
        assert_eq!(
            rest(lines[0]),
            format!("[INF] {target}: Planned reminders count=3 account=a@example.com")
        );
        assert_eq!(rest(lines[1]), format!("[WRN] {target}: Sync slow"));
        assert_eq!(
            rest(lines[2]),
            format!("[ERR] {target}: Sync run failed error=timed out")
        );
        // "2026-12-11 13:05:00.123": the date and time before the offset.
        let time = lines[0].split_once(" +02:00").unwrap().0;
        assert!(
            jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S%.f", time).is_ok(),
            "{time}"
        );
        assert_eq!(time.len(), 23, "{time}");
    }

    #[test]
    fn a_new_day_gets_its_own_file_and_the_newest_seven_stay() {
        let folder = Folder::new("days");
        fs::create_dir_all(&folder.0).unwrap();
        // Older logs, the C# app's among them, and files that aren't part of the series.
        for name in [
            "dayflower-20261201.log",
            "dayflower-20261202.log",
            "dayflower-20261203.log",
            "dayflower-20261203_001.log",
            "dayflower-20261204.log",
            "dayflower-20261205.log",
            "dayflower-20261206.log",
            "dayflower-20261207.log",
            "dayflower-20261299.log",
            "dayflower-notes.log",
            "other.log",
        ] {
            fs::write(folder.0.join(name), "old\r\n").unwrap();
        }
        let log = FileLog::new(&folder.0, TimeZone::UTC);
        let at = |s: &str| {
            s.parse::<Timestamp>()
                .unwrap()
                .to_zoned_datetime(TimeZone::UTC)
        };
        log.write(&at("2026-12-10T23:59:59Z"), "first\r\n");
        log.write(&at("2026-12-10T23:59:59.5Z"), "second\r\n");
        log.write(&at("2026-12-11T00:00:00Z"), "third\r\n");
        assert_eq!(
            folder.files(),
            [
                "dayflower-20261203_001.log",
                "dayflower-20261204.log",
                "dayflower-20261205.log",
                "dayflower-20261206.log",
                "dayflower-20261207.log",
                "dayflower-20261210.log",
                "dayflower-20261211.log",
                "dayflower-20261299.log",
                "dayflower-notes.log",
                "other.log",
            ]
        );
        assert_eq!(
            fs::read_to_string(folder.0.join("dayflower-20261210.log")).unwrap(),
            "first\r\nsecond\r\n"
        );
        assert_eq!(
            fs::read_to_string(folder.0.join("dayflower-20261211.log")).unwrap(),
            "third\r\n"
        );
    }
}

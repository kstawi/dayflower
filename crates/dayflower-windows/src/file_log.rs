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
use std::sync::{Arc, Mutex};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};

/// Serilog's `retainedFileCountLimit`: today's file and the 6 newest before it.
const KEPT: usize = 7;

/// The PC's zone as it is now (the app passes its `Platform`'s `local_zone`).
pub type Zone = Arc<dyn Fn() -> TimeZone + Send + Sync>;

/// Sends the app's log events to `logs` from now on, with each line's time in the zone `zone` gives at that line, and a
/// new day's file when that time reaches a later day. So they follow a change of the PC's zone, as the C# app's do:
/// Serilog takes `DateTime.Now`, which follows .NET's zone once a sync has dropped it, and only rolls forward.
///
/// # Errors
///
/// When the app's events already go somewhere.
pub fn start(logs: &Path, zone: Zone) -> Result<(), String> {
    tracing::subscriber::set_global_default(FileLog::new(logs, zone)).map_err(|e| e.to_string())
}

struct FileLog {
    folder: PathBuf,
    zone: Zone,
    /// The open file and the day it's for.
    file: Mutex<Option<(Date, File)>>,
}

impl FileLog {
    fn new(folder: &Path, zone: Zone) -> Self {
        Self {
            folder: folder.to_owned(),
            zone,
            file: Mutex::new(None),
        }
    }

    /// Writes one line to the file of `now`'s day, opening it (and removing old ones) when a later day starts. As
    /// Serilog does, it only moves forward: a line dated earlier than the open file (the zone moved west across
    /// midnight, or the clock went back at midnight) goes on into that file. A line that can't be written is dropped.
    fn write(&self, now: &ZonedDateTime, line: &str) {
        let Ok(mut current) = self.file.lock() else {
            return;
        };
        let today = now.date();
        if current.as_ref().is_none_or(|(day, _)| today > *day) {
            // shortcut: Serilog tries `_001`, `_002` and so on when another process holds the day's file; here a line
            // that can't open it is dropped, and the next line tries again. Only one copy of the app runs at a time.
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

    /// Serilog's retention (RollingFileSink.ApplyRetentionPolicy), run when a file is opened: besides `current`, the
    /// newest 6 logs of the series stay, newest by the date and then the number in the name; a date that isn't one
    /// counts as the oldest. The C# app's logs are the same series, so they count too.
    fn remove_old(&self, current: &str) {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        let mut logs: Vec<(Option<Date>, Option<u64>, String)> = entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name != current)
            .filter_map(|name| series(&name).map(|(date, number)| (date, number, name)))
            .collect();
        // Newest first; on a tie, in the folder's order (Serilog's sort keeps it).
        logs.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then_with(|| a.2.cmp(&b.2)));
        for (_, _, old) in logs.iter().skip(KEPT - 1) {
            let _ = fs::remove_file(self.folder.join(old));
        }
    }
}

/// A name of the series, as Serilog's `PathRoller` matches it (`^dayflower-(\d{8})(_[0-9]{3,})?\.log$`, letter case
/// as written): the day, when its 8 digits are a date, and the number after `_`, when there is one.
fn series(name: &str) -> Option<(Option<Date>, Option<u64>)> {
    let rest = name.strip_prefix("dayflower-")?.strip_suffix(".log")?;
    // shortcut: .NET's `\d` also takes other scripts' digits, whose dates never parse; nothing writes such names.
    let (day, number) = (rest.get(..8)?, rest.get(8..)?);
    if !day.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = match number.strip_prefix('_') {
        None if number.is_empty() => None,
        Some(digits) if digits.len() >= 3 && digits.bytes().all(|b| b.is_ascii_digit()) => {
            // shortcut: Serilog's int.Parse throws past int's range; such a number counts as the largest here.
            Some(digits.parse().unwrap_or(u64::MAX))
        }
        _ => return None,
    };
    Some((Date::strptime("%Y%m%d", day).ok(), number))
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
        let now = Timestamp::now().to_zoned_datetime((self.zone)());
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
        let zone: Zone = Arc::new(|| TimeZone::fixed(jiff::tz::offset(2)));
        tracing::subscriber::with_default(FileLog::new(&folder.0, zone), || {
            tracing::trace!("not written");
            tracing::debug!(count = 1, "not written");
            tracing::info!(count = 3, account = "a@example.com", "Planned reminders");
            tracing::warn!("Sync slow");
            tracing::error!(error = "timed out", "Sync run failed");
        });
        let files = folder.files();
        assert_eq!(files.len(), 1, "{files:?}");
        assert!(
            series(&files[0]).is_some_and(|(day, _)| day.is_some()),
            "{files:?}"
        );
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

    /// Each line takes the zone as it is then, so a change of the PC's zone shows from the next line.
    #[test]
    fn lines_follow_a_change_of_zone() {
        let folder = Folder::new("zone");
        let west = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let west_now = Arc::clone(&west);
        let zone: Zone = Arc::new(move || {
            let hours = if west_now.load(std::sync::atomic::Ordering::Relaxed) {
                -5
            } else {
                2
            };
            TimeZone::fixed(jiff::tz::offset(hours))
        });
        tracing::subscriber::with_default(FileLog::new(&folder.0, zone), || {
            tracing::info!("before");
            west.store(true, std::sync::atomic::Ordering::Relaxed);
            tracing::info!("after");
        });
        // Each line by its message, whichever file it's in: the log only rolls forward, so today both go into the
        // first line's file, but the check doesn't rest on that.
        let text: String = folder
            .files()
            .iter()
            .map(|f| fs::read_to_string(folder.0.join(f)).unwrap())
            .collect();
        let offset = |message: &str| {
            let line = text
                .lines()
                .find(|l| l.ends_with(message))
                .unwrap_or_else(|| panic!("{text}"));
            line[24..30].to_owned()
        };
        assert_eq!(
            (offset(": before"), offset(": after")),
            ("+02:00".to_owned(), "-05:00".to_owned()),
            "{text}"
        );
    }

    /// As Serilog: a line dated before the open file's day goes on into that file; a later day opens its own.
    #[test]
    fn the_log_only_moves_forward_a_day() {
        let folder = Folder::new("forward");
        let log = FileLog::new(&folder.0, Arc::new(|| TimeZone::UTC));
        let at = |s: &str| {
            s.parse::<Timestamp>()
                .unwrap()
                .to_zoned_datetime(TimeZone::UTC)
        };
        log.write(&at("2026-12-11T00:10:00Z"), "first\r\n");
        log.write(&at("2026-12-10T23:50:00Z"), "earlier\r\n");
        log.write(&at("2026-12-12T00:00:00Z"), "next\r\n");
        assert_eq!(
            folder.files(),
            ["dayflower-20261211.log", "dayflower-20261212.log"]
        );
        assert_eq!(
            fs::read_to_string(folder.0.join("dayflower-20261211.log")).unwrap(),
            "first\r\nearlier\r\n"
        );
    }

    #[test]
    fn a_new_day_gets_its_own_file_and_the_newest_seven_stay() {
        let folder = Folder::new("days");
        fs::create_dir_all(&folder.0).unwrap();
        // Older logs, the C# app's among them, and a day that isn't a date, which Serilog counts as the oldest log;
        // then names outside the series: a number of fewer than 3 digits, and others.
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
            "dayflower-20261201_1.log",
            "dayflower-notes.log",
            "other.log",
        ] {
            fs::write(folder.0.join(name), "old\r\n").unwrap();
        }
        let log = FileLog::new(&folder.0, Arc::new(|| TimeZone::UTC));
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
                "dayflower-20261201_1.log",
                "dayflower-20261203_001.log",
                "dayflower-20261204.log",
                "dayflower-20261205.log",
                "dayflower-20261206.log",
                "dayflower-20261207.log",
                "dayflower-20261210.log",
                "dayflower-20261211.log",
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

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The commands but `edit-test`, each as `Program.cs` has it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use dayflower_core::model::{
    AccountRecord, AccountState, CalendarAccess, CalendarEvent, EventStatus,
};
use dayflower_core::providers::{
    CalendarConnection, CalendarProvider, CancellationToken, ProviderError,
};
use dayflower_core::recurrence::{EventOccurrence, resolve};
use dayflower_core::security::{SecretError, SecretProtector};
use dayflower_core::storage::{CalendarStore, StoreError};
use dayflower_core::sync::{SyncEngine, SyncError, SyncOutcome};
use dayflower_google::{
    Environment, GoogleCalendarProvider, GoogleOAuthSettings, HttpError, WinHttp,
};
use dayflower_storage::{DpapiSecretProtector, SqliteCalendarStore};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::check::{
    Window, dotnet_order, instance_id, link_hosts, mentions_meeting, pad, same, utc_day,
};
use crate::edit_test;

/// The exit code of a .NET program stopped by an exception it didn't catch (0xE0434352).
const UNHANDLED: i32 = 0xE043_4352_u32.cast_signed();

/// A failure the C# tool doesn't catch, named after the exception C# throws there: the tool stops with it.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) kind: &'static str,
    pub(crate) message: String,
}

impl Failure {
    pub(crate) fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// LINQ's `First`, `Single` and the like on a sequence without what they need.
    pub(crate) fn sequence(message: &str) -> Self {
        Self::new("InvalidOperationException", message)
    }
}

impl From<ProviderError> for Failure {
    fn from(error: ProviderError) -> Self {
        let kind = match &error {
            ProviderError::SignInRequired(_) => "AccountSignInRequiredException",
            ProviderError::Offline(_) => "HttpRequestException",
            ProviderError::TimedOut(_) => "TaskCanceledException",
            ProviderError::SyncTokenExpired(_) => "SyncTokenExpiredException",
            ProviderError::Cancelled => "OperationCanceledException",
            ProviderError::Refused { .. } => "GoogleApiException",
            ProviderError::MissingPermissions(_) => "MissingPermissionsException",
            // C# throws one of several kinds for an answer it can't read.
            ProviderError::Other(_) => "InvalidOperationException",
        };
        Self::new(kind, error.to_string())
    }
}

impl From<StoreError> for Failure {
    fn from(error: StoreError) -> Self {
        Self::new("SqliteException", error.message)
    }
}

impl From<SecretError> for Failure {
    fn from(error: SecretError) -> Self {
        Self::new("CryptographicException", error.to_string())
    }
}

impl From<HttpError> for Failure {
    fn from(error: HttpError) -> Self {
        ProviderError::from(error).into()
    }
}

impl From<rusqlite::Error> for Failure {
    fn from(error: rusqlite::Error) -> Self {
        match error {
            // Microsoft.Data.Sqlite's `GetInt32` and the like on a NULL.
            rusqlite::Error::InvalidColumnType(..) => Self::new(
                "InvalidOperationException",
                "The data is NULL. This method can't be called on NULL values.",
            ),
            other => Self::new("SqliteException", other.to_string()),
        }
    }
}

impl From<SyncError> for Failure {
    fn from(error: SyncError) -> Self {
        match error {
            SyncError::Store(error) => error.into(),
            SyncError::Secret(error) => error.into(),
            other => Self::new("InvalidOperationException", format!("{other:?}")),
        }
    }
}

/// What every command works with: the cache, its saved sign-ins, Google, and the PC's own time zone.
pub(crate) struct Tool {
    pub(crate) args: Vec<String>,
    db_path: PathBuf,
    pub(crate) store: Arc<SqliteCalendarStore>,
    env: Environment,
    pub(crate) google: GoogleCalendarProvider,
    /// The PC's time zone, for times shown in local time (C#'s `ToLocalTime`).
    pub(crate) local: TimeZone,
}

pub(crate) fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(args) {
        Ok(code) => ExitCode::from(code),
        Err(failure) => {
            say_error!("Unhandled exception. {}: {}", failure.kind, failure.message);
            std::process::exit(UNHANDLED)
        }
    }
}

fn run(args: Vec<String>) -> Result<u8, Failure> {
    let command = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map_or("stats", String::as_str)
        .to_owned();
    if command == "record-corpus" {
        say_error!("record-corpus records what the C# code does: run it with the C# dev tool.");
        return Ok(1);
    }

    let data = option(&args, "--data")
        .map(PathBuf::from)
        .or_else(find_app_data_folder);
    let Some(data) = data.filter(|folder| folder.join("dayflower.db").is_file()) else {
        say_error!("No Dayflower cache found. Run the app first, or pass --data <folder>.");
        return Ok(1);
    };

    let db_path = data.join("dayflower.db");
    let store = Arc::new(SqliteCalendarStore::open(&db_path)?);
    // C#'s `new HttpClient()`: 100 seconds a request. Signing in is for the app.
    let http = WinHttp::new("dayflower-dev", Duration::from_secs(100))?;
    let env = Environment::new(
        Arc::new(http),
        Arc::new(|_: &str| Err("Sign in from the app.".to_owned())),
    );
    let google = GoogleCalendarProvider::new(GoogleOAuthSettings::from_build(), env.clone());
    let tool = Tool {
        db_path,
        store,
        env,
        google,
        local: TimeZone::system(),
        args,
    };

    say!("Cache: {}", tool.db_path.display());
    match command.as_str() {
        "stats" => tool.stats(),
        "sync" => tool.sync(),
        "audit" => tool.audit(tool.number("--days", "120")?),
        "recent" => tool.recent(tool.number("--count", "5")?),
        "compare" => tool.compare(tool.number("--days", "42")?),
        "meetings" => tool.meetings(tool.number("--days", "60")?),
        "edit-test" => edit_test::run(&tool),
        other => {
            say_error!(
                "Unknown command {other}. Use stats, sync, audit, recent, compare, meetings, edit-test or record-corpus."
            );
            Ok(1)
        }
    }
}

/// The value after `name`, as C#'s `Option` finds it: the first `name` in the arguments.
pub(crate) fn option<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1).map(String::as_str)
}

/// The plain program's data folder (`%AppData%\Dayflower`), else the MSIX package's.
fn find_app_data_folder() -> Option<PathBuf> {
    let plain = PathBuf::from(std::env::var_os("APPDATA")?).join("Dayflower");
    if plain.join("dayflower.db").is_file() {
        return Some(plain);
    }
    let packages = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Packages");
    let packaged = std::fs::read_dir(&packages).ok().and_then(|entries| {
        entries
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .starts_with("kstawi.dayflower_")
            })
            .map(|entry| entry.path().join("LocalState"))
            .find(|folder| folder.is_dir())
    });
    Some(packaged.unwrap_or(plain))
}

impl Tool {
    /// A whole number option, read as C#'s `int.Parse` reads one.
    fn number(&self, name: &str, default: &str) -> Result<i32, Failure> {
        let text = option(&self.args, name).unwrap_or(default);
        text.trim().parse().map_err(|_| {
            Failure::new(
                "FormatException",
                format!("The input string '{text}' was not in a correct format."),
            )
        })
    }

    /// `--from` and `days`, as the checks take them.
    fn window(&self, days: i32) -> Result<Window, Failure> {
        Window::new(option(&self.args, "--from"), days, Timestamp::now())
            .map_err(|message| Failure::new("FormatException", message))
    }

    /// A moment in the PC's own time, as C#'s `ToLocalTime()` with `yyyy-MM-dd HH:mm:ss`.
    pub(crate) fn local_time(&self, moment: Timestamp) -> String {
        moment
            .to_zoned_datetime(self.local.clone())
            .strftime("%Y-%m-%d %H:%M:%S")
            .to_string()
    }

    /// The account's connection, from its saved sign-in.
    pub(crate) fn connect(
        &self,
        account: &AccountRecord,
    ) -> Result<Box<dyn CalendarConnection>, Failure> {
        let secret = self
            .store
            .account_secret(&account.id)?
            .ok_or_else(|| Failure::new("ArgumentNullException", "Value cannot be null."))?;
        let secret = DpapiSecretProtector.unprotect(&secret)?;
        Ok(self.google.connect(&account.id, &secret))
    }

    /// The cached events from `from` to `to`, read as Google has them.
    fn cached_events(
        &self,
        window: &Window,
        account: Option<&str>,
    ) -> Result<Vec<CalendarEvent>, Failure> {
        self.store
            .events(window.from, window.to)?
            .into_iter()
            .filter(|stored| account.is_none_or(|id| stored.key.account_id == id))
            .map(|stored| {
                self.google
                    .parse_event(
                        &stored.key.account_id,
                        &stored.key.calendar_id,
                        &stored.payload,
                    )
                    .map_err(Failure::from)
            })
            .collect()
    }

    fn signed_in(&self) -> Result<Vec<AccountRecord>, Failure> {
        Ok(self
            .store
            .accounts()?
            .into_iter()
            .filter(|a| a.state == AccountState::Ok)
            .collect())
    }

    fn stats(&self) -> Result<u8, Failure> {
        let stats = self.store.stats()?;
        say!(
            "{} accounts, {} calendars, {} events ({} series, {} changed/cancelled occurrences)",
            stats.accounts,
            stats.calendars,
            stats.events,
            stats.series,
            stats.occurrence_overrides
        );

        for account in self.store.accounts()? {
            say!();
            say!(
                "{}  [{:?}]  last synced {}",
                account.email,
                account.state,
                account
                    .last_synced_utc
                    .map(|t| self.local_time(t))
                    .unwrap_or_default()
            );
            let db = rusqlite::Connection::open(&self.db_path)?;
            let mut query = db.prepare(
                "SELECT c.name, c.is_visible, c.access, c.sync_token IS NOT NULL,
                        COUNT(e.id), SUM(e.is_series), SUM(e.series_id IS NOT NULL),
                        MIN(e.range_start), MAX(COALESCE(e.range_end, e.range_start))
                 FROM calendars c LEFT JOIN events e ON e.account_id = c.account_id AND e.calendar_id = c.id
                 WHERE c.account_id = ?1
                 GROUP BY c.account_id, c.id ORDER BY c.is_primary DESC, c.name",
            )?;
            let mut rows = query.query([&account.id])?;
            while let Some(r) = rows.next()? {
                let range = match r.get::<_, Option<i64>>(7)? {
                    None => "-".to_owned(),
                    Some(first) => {
                        format!("{} .. {}", unix_day(first)?, unix_day(r.get::<_, i64>(8)?)?)
                    }
                };
                let access: i32 = r.get(2)?;
                say!(
                    "  {} {} {} {:>6} events {:>4} series {:>4} changed  {}  {range}",
                    if r.get::<_, bool>(1)? { "[x]" } else { "[ ]" },
                    pad(&r.get::<_, String>(0)?, 40),
                    pad(&access_name(access), 14),
                    r.get::<_, i32>(4)?,
                    r.get::<_, i32>(5)?,
                    r.get::<_, i32>(6)?,
                    if r.get::<_, bool>(3)? {
                        "token"
                    } else {
                        "NO TOKEN"
                    },
                );
            }
        }

        Ok(0)
    }

    fn sync(&self) -> Result<u8, Failure> {
        let provider =
            GoogleCalendarProvider::new(GoogleOAuthSettings::from_build(), self.env.clone());
        let mut engine = SyncEngine::new(
            self.store.clone(),
            vec![Box::new(provider) as Box<dyn CalendarProvider>],
            Box::new(DpapiSecretProtector),
            Timestamp::now,
        );
        let started = Instant::now();
        let report = engine.sync_all(&CancellationToken::new())?;
        for a in &report.accounts {
            let failed = if a.failed_calendars.is_empty() {
                String::new()
            } else {
                format!(", failed: {}", a.failed_calendars.join(", "))
            };
            let error = a
                .error
                .as_ref()
                .map(|e| format!(" ({e})"))
                .unwrap_or_default();
            say!(
                "{}: {:?}, {} calendars, {} changes{failed}{error}",
                a.account_id,
                a.outcome,
                a.calendars_synced,
                a.events_changed
            );
        }

        say!("Took {:.1} s", started.elapsed().as_secs_f64());
        Ok(
            if report
                .accounts
                .iter()
                .all(|a| a.outcome == SyncOutcome::Synced)
            {
                0
            } else {
                2
            },
        )
    }

    fn audit(&self, days: i32) -> Result<u8, Failure> {
        let window = self.window(days)?;
        let cancel = CancellationToken::new();
        let (mut series, mut matched, mut problems, mut skipped) = (0, 0, 0, 0);
        for account in self.signed_in()? {
            let connection = self.connect(&account)?;
            let parsed = self.cached_events(&window, Some(&account.id))?;

            for s in parsed
                .iter()
                .filter(|e| e.is_series() && e.status != EventStatus::Cancelled)
            {
                let mut group = vec![s.clone()];
                group.extend(
                    parsed
                        .iter()
                        .filter(|e| {
                            e.key.calendar_id == s.key.calendar_id
                                && e.recurring_event_id.as_deref() == Some(s.key.event_id.as_str())
                        })
                        .cloned(),
                );
                let mut local = HashMap::new();
                for o in resolve(&group, window.from, window.to, |_, _| {}) {
                    let Some(original) = o.original_start.as_ref().filter(|t| window.inside(t))
                    else {
                        continue;
                    };
                    let key = original.occurrence_key();
                    if local.contains_key(&key) {
                        return Err(duplicate(&key));
                    }
                    local.insert(key, o);
                }

                let remote = match connection.occurrences(
                    &s.key.calendar_id,
                    &s.key.event_id,
                    window.from,
                    window.to,
                    &cancel,
                ) {
                    Ok(remote) => remote,
                    Err(error) => {
                        skipped += 1;
                        say!("  skip {}: {error}", s.key.event_id);
                        continue;
                    }
                };
                let mut remote_by_key: HashMap<String, &CalendarEvent> = HashMap::new();
                for r in &remote {
                    if let Some(original) = r.original_start.as_ref().filter(|t| window.inside(t)) {
                        remote_by_key.entry(original.occurrence_key()).or_insert(r);
                    }
                }

                series += 1;
                let mut issues = Vec::new();
                let mut keys: Vec<&String> = remote_by_key.keys().chain(local.keys()).collect();
                keys.sort_by(|a, b| dotnet_order(a, b));
                keys.dedup();
                for key in keys {
                    match (remote_by_key.get(key), local.get(key)) {
                        (Some(r), Some(l)) if same(&r.start, &l.start) && same(&r.end, &l.end) => {
                            matched += 1;
                        }
                        (Some(r), Some(l)) => issues.push(format!(
                            "    {key}: Google {} - {}, Dayflower {} - {}",
                            r.start, r.end, l.start, l.end
                        )),
                        (r, _) => issues.push(format!(
                            "    {key}: only in {}",
                            if r.is_some() { "Google" } else { "Dayflower" }
                        )),
                    }
                }

                if !issues.is_empty() {
                    problems += issues.len();
                    say!(
                        "  {} / series {} starting {}",
                        account.email,
                        s.key.event_id,
                        s.start
                    );
                    for line in &s.recurrence {
                        say!("    {line}");
                    }
                    for issue in &issues {
                        say!("{issue}");
                    }
                }
            }
        }

        say!(
            "Audited {series} repeating events from {} to {}: {matched} occurrences match, {problems} differ{}.",
            utc_day(window.from),
            utc_day(window.to),
            if skipped > 0 {
                format!(", {skipped} skipped")
            } else {
                String::new()
            }
        );
        Ok(if problems == 0 { 0 } else { 3 })
    }

    /// Everything the calendar views would show for a range (cache, repeats expanded, overrides applied) compared
    /// with Google's own expanded list of the same range, event by event.
    fn compare(&self, days: i32) -> Result<u8, Failure> {
        let window = self.window(days)?;
        let cancel = CancellationToken::new();
        let (mut calendars, mut matched, mut problems) = (0, 0, 0);
        for account in self.signed_in()? {
            let connection = self.connect(&account)?;
            let cached = self.cached_events(&window, Some(&account.id))?;

            for calendar in self.store.calendars(Some(&account.id))? {
                calendars += 1;
                let in_calendar: Vec<CalendarEvent> = cached
                    .iter()
                    .filter(|e| e.key.calendar_id == calendar.id)
                    .cloned()
                    .collect();
                let mut local: HashMap<String, EventOccurrence<'_>> = HashMap::new();
                for o in resolve(&in_calendar, window.from, window.to, |_, _| {}) {
                    if window.inside(&o.start) {
                        local.entry(instance_id(&o)).or_insert(o);
                    }
                }
                let expanded =
                    connection.expanded_events(&calendar.id, window.from, window.to, &cancel)?;
                let mut remote: HashMap<&str, &CalendarEvent> = HashMap::new();
                for e in expanded.iter().filter(|e| window.inside(&e.start)) {
                    remote.entry(e.key.event_id.as_str()).or_insert(e);
                }

                let mut issues = Vec::new();
                let mut ids: Vec<&str> = remote
                    .keys()
                    .copied()
                    .chain(local.keys().map(String::as_str))
                    .collect();
                ids.sort_by(|a, b| dotnet_order(a, b));
                ids.dedup();
                for id in ids {
                    match (remote.get(id), local.get(id)) {
                        (Some(r), Some(l))
                            if r.start.occurrence_key() == l.start.occurrence_key()
                                && r.end.occurrence_key() == l.end.occurrence_key() =>
                        {
                            matched += 1;
                        }
                        (Some(r), Some(l)) => issues.push(format!(
                            "    {id}: Google {} - {}, Dayflower {} - {}",
                            r.start, r.end, l.start, l.end
                        )),
                        (Some(r), None) => {
                            issues.push(format!("    {id} ({}): only in Google", r.start))
                        }
                        (None, Some(l)) => {
                            issues.push(format!("    {id} ({}): only in Dayflower", l.start))
                        }
                        (None, None) => {}
                    }
                }

                say!(
                    "  {} / {}: {} at Google, {} in Dayflower",
                    account.email,
                    calendar.name,
                    remote.len(),
                    local.len()
                );
                for issue in &issues {
                    say!("{issue}");
                }
                problems += issues.len();
            }
        }

        say!(
            "Compared {calendars} calendars from {} to {}: {matched} events match, {problems} differ.",
            utc_day(window.from),
            utc_day(window.to)
        );
        Ok(if problems == 0 { 0 } else { 3 })
    }

    /// Which events in a range get a Join button, by service, and which might be missing one: no link found, but
    /// the location or description mentions a meeting service. Prints event IDs and link hosts only.
    fn meetings(&self, days: i32) -> Result<u8, Failure> {
        let window = self.window(days)?;
        let events = self.cached_events(&window, None)?;
        let occurrences = resolve(&events, window.from, window.to, |_, _| {});

        let mut by_provider: Vec<(&'static str, usize)> = Vec::new();
        let mut misses: Vec<(String, String)> = Vec::new();
        let mut without = 0;
        for o in &occurrences {
            if let Some(link) = dayflower_core::meetings::find(o.event) {
                let name = link.provider_name();
                match by_provider.iter_mut().find(|(n, _)| *n == name) {
                    Some((_, count)) => *count += 1,
                    None => by_provider.push((name, 1)),
                }
                continue;
            }

            without += 1;
            let text = format!(
                "{} {}",
                o.event.location.as_deref().unwrap_or_default(),
                o.event.description.as_deref().unwrap_or_default()
            );
            if mentions_meeting(&text) {
                let id = o
                    .event
                    .recurring_event_id
                    .as_ref()
                    .unwrap_or(&o.event.key.event_id)
                    .clone();
                let hosts = link_hosts(&text).join(", ");
                match misses.iter_mut().find(|(known, _)| *known == id) {
                    Some((_, value)) => *value = hosts,
                    None => misses.push((id, hosts)),
                }
            }
        }

        say!(
            "{} events from {} to {}; {} with a Join link:",
            occurrences.len(),
            utc_day(window.from),
            utc_day(window.to),
            occurrences.len() - without
        );
        // A stable sort, as LINQ's `OrderByDescending`: services with as many keep the order they were met in.
        by_provider.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        for (provider, count) in &by_provider {
            say!("  {} {count}", pad(provider, 16));
        }

        say!(
            "{without} without a link; {} of those mention a meeting service:",
            misses.len()
        );
        for (id, hosts) in &misses {
            say!(
                "  {id}: {}",
                if hosts.is_empty() {
                    "(no links)"
                } else {
                    hosts
                }
            );
        }

        Ok(if misses.is_empty() { 0 } else { 3 })
    }

    /// The most recently changed events according to Google's "updated" time, to confirm a change arrived.
    fn recent(&self, count: i32) -> Result<u8, Failure> {
        let db = rusqlite::Connection::open(&self.db_path)?;
        let mut query = db.prepare(
            "SELECT account_id, calendar_id, id, provider, payload FROM events
             ORDER BY json_extract(payload, '$.updated') DESC LIMIT ?1",
        )?;
        let mut rows = query.query([count])?;
        while let Some(r) = rows.next()? {
            let e = self.google.parse_event(
                &r.get::<_, String>(0)?,
                &r.get::<_, String>(1)?,
                &r.get::<_, String>(4)?,
            )?;
            say!(
                "updated {}  {}  starts {}  {}{}",
                e.updated.map(|t| self.local_time(t)).unwrap_or_default(),
                pad(&format!("{:?}", e.status), 9),
                e.start,
                if e.is_series() {
                    "series "
                } else if e.is_occurrence_override() {
                    "occurrence "
                } else {
                    ""
                },
                e.key.event_id
            );
        }

        Ok(0)
    }
}

/// .NET's `ToDictionary` given a key twice.
fn duplicate(key: &str) -> Failure {
    Failure::new(
        "ArgumentException",
        format!("An item with the same key has already been added. Key: {key}"),
    )
}

/// The UTC day of a cached Unix time, as C#'s `DateTimeOffset.FromUnixTimeSeconds` with `yyyy-MM-dd`.
fn unix_day(seconds: i64) -> Result<String, Failure> {
    Timestamp::from_second(seconds)
        .map(utc_day)
        .map_err(|e| Failure::new("ArgumentOutOfRangeException", e.to_string()))
}

/// A cached access level by its C# name, or its number when this version doesn't know it, as .NET prints an enum.
fn access_name(value: i32) -> String {
    match value {
        0 => format!("{:?}", CalendarAccess::FreeBusyReader),
        1 => format!("{:?}", CalendarAccess::Reader),
        2 => format!("{:?}", CalendarAccess::Writer),
        3 => format!("{:?}", CalendarAccess::Owner),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_found_as_csharp_finds_them() {
        let args: Vec<String> = ["audit", "--days", "7", "--days", "9", "--from"]
            .map(str::to_owned)
            .to_vec();
        assert_eq!(option(&args, "--days"), Some("7"));
        assert_eq!(option(&args, "--from"), None);
        assert_eq!(option(&args, "--data"), None);
    }

    #[test]
    fn access_levels_print_as_csharp_names_them() {
        assert_eq!(access_name(0), "FreeBusyReader");
        assert_eq!(access_name(1), "Reader");
        assert_eq!(access_name(2), "Writer");
        assert_eq!(access_name(3), "Owner");
        assert_eq!(access_name(7), "7");
    }

    #[test]
    fn unhandled_failures_exit_as_dotnet_does() {
        assert_eq!(UNHANDLED, -532_462_766);
    }

    #[test]
    fn cached_days_are_utc() {
        assert_eq!(unix_day(1_793_750_400).unwrap(), "2026-11-04");
        assert_eq!(unix_day(1_793_750_399).unwrap(), "2026-11-03");
    }

    #[test]
    fn a_cache_path_prints_as_csharp_combines_it() {
        assert_eq!(
            std::path::Path::new("C:/data")
                .join("dayflower.db")
                .display()
                .to_string(),
            "C:/data\\dayflower.db"
        );
    }
}

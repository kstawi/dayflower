// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Stand-ins for Windows, the provider, the secret protector and the window, and a cache in a temporary folder.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::sync::{Arc, Mutex};

use dayflower_core::editing::{EditScope, EventEdit, EventTarget, Rsvp};
use dayflower_core::model::{
    AccountRecord, AccountState, Attendee, AttendeeResponse, CalendarAccess, CalendarEvent,
    CalendarRecord, EventKey, EventTime, Reminder, ReminderMethod, ReminderSettings,
};
use dayflower_core::providers::{
    CalendarConnection, CalendarListChanges, CalendarProvider, CancellationToken, EventChange,
    EventChangeSet, EventUpdate, FreeBusy, NewAccount, ProviderError,
};
use dayflower_core::security::{SecretError, SecretProtector};
use dayflower_core::storage::CalendarStore;
use dayflower_storage::SqliteCalendarStore;
use jiff::civil::{Date, DateTime};
use jiff::tz::{AmbiguousOffset, TimeZone};
use jiff::{SignedDuration, Timestamp, ZonedDateTime};

use crate::actions::{Dialogs, EditorResult, EditorSession, EditorSetup, GuestNotice};
use crate::platform::{InvitationToast, Notifier, NotifyError, Platform, ReminderToast};
use crate::{AppServices, Culture};

pub const ME: &str = "google:1";
pub const OTHER: &str = "google:2";

/// Locks a stand-in's mutex.
pub fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap()
}

/// "2026-11-06T09:00:00+01:00" as a moment in that fixed offset.
pub fn at(iso: &str) -> ZonedDateTime {
    moment(iso).unwrap_or_else(|| panic!("{iso:?} is a moment"))
}

/// A moment with its offset, read by jiff's own parser so test inputs don't depend on the code under test; `None`
/// past jiff's last moment.
pub fn moment(iso: &str) -> Option<ZonedDateTime> {
    let pieces = jiff::fmt::temporal::Pieces::parse(iso).ok()?;
    let offset = pieces.to_numeric_offset()?;
    let clock = pieces.date().to_datetime(pieces.time()?);
    let at = offset.to_timestamp(clock).ok()?;
    Some(at.to_zoned_datetime(TimeZone::fixed(offset)))
}

/// "2026-11-06T09:00" as a clock time.
pub fn clock(text: &str) -> DateTime {
    text.parse()
        .unwrap_or_else(|e| panic!("{text:?} is a clock time: {e}"))
}

pub fn day(text: &str) -> Date {
    text.parse().unwrap()
}

/// The PC: a clock the test sets, a zone from IANA's data, the network and the browser.
pub struct TestPlatform {
    pub now: Mutex<Timestamp>,
    pub zone: Mutex<TimeZone>,
    pub online: AtomicBool,
    pub opened: Mutex<Vec<String>>,
    pub browser_fails: AtomicBool,
    /// How often the zone was forgotten (each sync pass).
    pub forgotten: AtomicUsize,
}

impl TestPlatform {
    pub fn new(zone: &str, now: &str) -> Arc<Self> {
        Arc::new(Self {
            now: Mutex::new(at(now).timestamp()),
            zone: Mutex::new(TimeZone::get(zone).unwrap()),
            online: AtomicBool::new(true),
            opened: Mutex::new(Vec::new()),
            browser_fails: AtomicBool::new(false),
            forgotten: AtomicUsize::new(0),
        })
    }

    pub fn set(&self, now: &str) {
        *lock(&self.now) = at(now).timestamp();
    }

    pub fn advance(&self, by: SignedDuration) {
        let mut now = lock(&self.now);
        *now += by;
    }
}

impl Platform for TestPlatform {
    fn now(&self) -> Timestamp {
        *lock(&self.now)
    }

    fn local_zone(&self) -> TimeZone {
        lock(&self.zone).clone()
    }

    fn local_zone_id(&self) -> String {
        lock(&self.zone).iana_name().unwrap_or("UTC").to_owned()
    }

    /// .NET's `TimeZones.At(clock, null)`: a skipped time an hour later, a repeated one the later (standard) pass.
    fn local_moment(&self, clock: DateTime) -> Option<ZonedDateTime> {
        let zone = self.local_zone();
        let offset = |clock: DateTime| match zone.to_ambiguous_timestamp(clock).offset() {
            AmbiguousOffset::Unambiguous { offset } => Some(offset),
            AmbiguousOffset::Fold { after, .. } => Some(after),
            AmbiguousOffset::Gap { .. } => None,
        };
        let (clock, offset) = match offset(clock) {
            Some(offset) => (clock, offset),
            None => {
                let later = clock + SignedDuration::from_hours(1);
                (later, offset(later).unwrap())
            }
        };
        let moment = offset.to_timestamp(clock).ok()?;
        Some(moment.to_zoned_datetime(TimeZone::fixed(offset)))
    }

    fn forget_zone(&self) {
        self.forgotten
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }

    fn is_online(&self) -> bool {
        self.online.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn open_in_browser(&self, url: &str) -> Result<(), String> {
        if self
            .browser_fails
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            return Err("Windows couldn't open the browser.".to_owned());
        }
        lock(&self.opened).push(url.to_owned());
        Ok(())
    }
}

/// Notifications, recorded; reminders can be made to fail.
#[derive(Default)]
pub struct TestNotifier {
    pub reminders: Mutex<Vec<ReminderToast>>,
    pub invitations: Mutex<Vec<InvitationToast>>,
    pub notices: Mutex<Vec<(String, String)>>,
    /// How many reminders still fail before one is shown.
    pub failures: AtomicUsize,
    /// Whether the failures are ones that will never show.
    pub never: AtomicBool,
}

impl Notifier for TestNotifier {
    fn show_reminder(&self, toast: &ReminderToast) -> Result<(), NotifyError> {
        let failing = self.failures.load(std::sync::atomic::Ordering::Relaxed);
        if failing > 0 {
            self.failures
                .store(failing - 1, std::sync::atomic::Ordering::Relaxed);
            return Err(if self.never.load(std::sync::atomic::Ordering::Relaxed) {
                NotifyError::Never("The text is too long.".to_owned())
            } else {
                NotifyError::Retry("Notifications aren't registered.".to_owned())
            });
        }
        lock(&self.reminders).push(toast.clone());
        Ok(())
    }

    fn show_invitation(&self, toast: &InvitationToast) -> Result<(), NotifyError> {
        lock(&self.invitations).push(toast.clone());
        Ok(())
    }

    fn show_notice(&self, title: &str, text: &str) -> Result<(), NotifyError> {
        lock(&self.notices).push((title.to_owned(), text.to_owned()));
        Ok(())
    }
}

/// Dates and times as markers, the ones the golden file of `When` uses: "LongDate(2026-11-06)",
/// "TimeRange(2026-11-06T09:00:00|2026-11-06T10:00:00)".
pub struct TestCulture;

impl Culture for TestCulture {
    fn long_date(&self, day: Date, _today: Date) -> String {
        format!("LongDate({day})")
    }

    fn time_range(&self, start: DateTime, end: DateTime) -> String {
        format!("TimeRange({}|{})", wall(start), wall(end))
    }

    fn short_time(&self, time: DateTime) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }
}

/// A clock time as C#'s "yyyy-MM-ddTHH:mm:ss.FFFFFFF" writes it.
pub fn wall(time: DateTime) -> String {
    let text = time.strftime("%Y-%m-%dT%H:%M:%S").to_string();
    match time.subsec_nanosecond() / 100 {
        0 => text,
        ticks => format!("{text}.{}", format!("{ticks:07}").trim_end_matches('0')),
    }
}

/// What the provider's API was asked, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // a test's record of calls
pub enum Call {
    Connect(String, String),
    Create(String, EventEdit, bool),
    Update(EventTarget, EventEdit, EditScope, bool),
    Delete(EventTarget, EditScope, bool),
    Respond(EventTarget, Rsvp, EditScope),
    FreeBusy(Vec<String>),
    Revoke,
    SignIn(Option<String>),
}

/// The provider: events parse from payloads registered with [`TestProvider::payload`], and its connections answer
/// with what the test queued.
pub struct TestProvider {
    pub configured: AtomicBool,
    pub events: Mutex<HashMap<String, Result<CalendarEvent, String>>>,
    pub calls: Mutex<Vec<Call>>,
    /// Answers for writes, in order; an empty queue answers with no changes.
    pub answers: Mutex<VecDeque<Result<Vec<EventChange>, ProviderError>>>,
    pub sign_ins: Mutex<VecDeque<Result<NewAccount, ProviderError>>>,
    /// Holds sign-in and revoke until the test lets go, or until cancelled.
    pub hold: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    /// The next parse says it started, then waits until the test lets go.
    pub parse_gate: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    /// Parsing panics while this is set (a bug in the provider).
    pub parse_panics: AtomicBool,
}

impl TestProvider {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            configured: AtomicBool::new(true),
            events: Mutex::new(HashMap::new()),
            calls: Mutex::new(Vec::new()),
            answers: Mutex::new(VecDeque::new()),
            sign_ins: Mutex::new(VecDeque::new()),
            hold: Mutex::new(None),
            parse_gate: Mutex::new(None),
            parse_panics: AtomicBool::new(false),
        })
    }

    /// The payload the cache keeps for `event`, which parses back to it.
    pub fn payload(&self, event: &CalendarEvent) -> String {
        let key = &event.key;
        let payload = format!("{}|{}|{}", key.account_id, key.calendar_id, key.event_id);
        lock(&self.events).insert(payload.clone(), Ok(event.clone()));
        payload
    }

    pub fn calls(&self) -> Vec<Call> {
        lock(&self.calls).clone()
    }

    pub fn answer(&self, answer: Result<Vec<EventChange>, ProviderError>) {
        lock(&self.answers).push_back(answer);
    }

    fn write(&self, call: Call) -> Result<Vec<EventChange>, ProviderError> {
        lock(&self.calls).push(call);
        lock(&self.answers).pop_front().unwrap_or(Ok(Vec::new()))
    }

    fn held(&self, cancel: &CancellationToken) -> Result<(), ProviderError> {
        let hold = lock(&self.hold).take();
        if let Some(hold) = hold {
            loop {
                if cancel.is_cancelled() {
                    return Err(ProviderError::Cancelled);
                }
                match hold.recv_timeout(std::time::Duration::from_millis(10)) {
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    _ => break,
                }
            }
        }
        Ok(())
    }
}

/// Shares the provider with the services, which hold it as `Arc<dyn CalendarProvider>`.
pub struct SharedProvider(pub Arc<TestProvider>);

impl CalendarProvider for SharedProvider {
    fn id(&self) -> &str {
        "google"
    }

    fn is_configured(&self) -> bool {
        self.0.configured.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn sign_in(
        &self,
        login_hint: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<NewAccount, ProviderError> {
        lock(&self.0.calls).push(Call::SignIn(login_hint.map(str::to_owned)));
        self.0.held(cancel)?;
        lock(&self.0.sign_ins)
            .pop_front()
            .unwrap_or(Err(ProviderError::Cancelled))
    }

    fn connect(&self, account_id: &str, secret: &str) -> Box<dyn CalendarConnection> {
        lock(&self.0.calls).push(Call::Connect(account_id.to_owned(), secret.to_owned()));
        Box::new(TestConnection(self.0.clone()))
    }

    fn parse_event(
        &self,
        _account_id: &str,
        _calendar_id: &str,
        payload: &str,
    ) -> Result<CalendarEvent, ProviderError> {
        assert!(
            !self
                .0
                .parse_panics
                .load(std::sync::atomic::Ordering::Relaxed),
            "the provider failed to parse"
        );
        let gate = lock(&self.0.parse_gate).take();
        if let Some((started, release)) = gate {
            let _ = started.send(());
            let _ = release.recv();
        }
        match lock(&self.0.events).get(payload) {
            Some(Ok(event)) => Ok(event.clone()),
            Some(Err(why)) => Err(ProviderError::Other(why.clone())),
            None => Err(ProviderError::Other(format!("No payload {payload}"))),
        }
    }

    fn event_color(&self, color_id: &str) -> Option<&str> {
        (color_id == "11").then_some("#dc2127")
    }
}

pub struct TestConnection(Arc<TestProvider>);

impl CalendarConnection for TestConnection {
    fn calendar_changes(
        &self,
        _: Option<&str>,
        _: &CancellationToken,
    ) -> Result<CalendarListChanges, ProviderError> {
        unreachable!("the services don't sync")
    }

    fn event_changes(
        &self,
        _: &str,
        _: Option<&str>,
        _: &CancellationToken,
    ) -> Result<EventChangeSet, ProviderError> {
        unreachable!("the services don't sync")
    }

    fn occurrences(
        &self,
        _: &str,
        _: &str,
        _: Timestamp,
        _: Timestamp,
        _: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        unreachable!("the services don't audit")
    }

    fn expanded_events(
        &self,
        _: &str,
        _: Timestamp,
        _: Timestamp,
        _: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        unreachable!("the services don't audit")
    }

    fn revoke(&self, cancel: &CancellationToken) -> Result<(), ProviderError> {
        lock(&self.0.calls).push(Call::Revoke);
        self.0.held(cancel)
    }

    fn create_event(
        &self,
        calendar_id: &str,
        edit: &EventEdit,
        notify_guests: bool,
        _: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        self.0.write(Call::Create(
            calendar_id.to_owned(),
            edit.clone(),
            notify_guests,
        ))
    }

    fn update_event(
        &self,
        target: &EventTarget,
        edit: &EventEdit,
        scope: EditScope,
        notify_guests: bool,
        _: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        self.0.write(Call::Update(
            target.clone(),
            edit.clone(),
            scope,
            notify_guests,
        ))
    }

    fn delete_event(
        &self,
        target: &EventTarget,
        scope: EditScope,
        notify_guests: bool,
        _: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        self.0
            .write(Call::Delete(target.clone(), scope, notify_guests))
    }

    fn respond(
        &self,
        target: &EventTarget,
        rsvp: &Rsvp,
        scope: EditScope,
        _: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        self.0
            .write(Call::Respond(target.clone(), rsvp.clone(), scope))
    }

    fn free_busy(
        &self,
        emails: &[String],
        _: Timestamp,
        _: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<(String, FreeBusy)>, ProviderError> {
        lock(&self.0.calls).push(Call::FreeBusy(emails.to_vec()));
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        match lock(&self.0.answers).pop_front() {
            Some(Err(e)) => Err(e),
            _ => Ok(emails
                .iter()
                .map(|e| {
                    (
                        e.clone(),
                        FreeBusy {
                            busy: Vec::new(),
                            is_unknown: false,
                        },
                    )
                })
                .collect()),
        }
    }
}

/// Secrets kept as their bytes; "broken" bytes can't be read.
pub struct TestProtector;

impl SecretProtector for TestProtector {
    fn protect(&self, secret: &str) -> Result<Vec<u8>, SecretError> {
        Ok(secret.as_bytes().to_vec())
    }

    fn unprotect(&self, protected_secret: &[u8]) -> Result<String, SecretError> {
        match protected_secret {
            b"broken" => Err(SecretError {
                message: "The data is invalid.".to_owned(),
            }),
            bytes => Ok(String::from_utf8(bytes.to_vec()).unwrap()),
        }
    }
}

/// What the window was asked, and the answers it gives, in order.
#[derive(Default)]
pub struct TestDialogs {
    pub asked: Mutex<Vec<String>>,
    pub scopes: Mutex<VecDeque<Option<EditScope>>>,
    pub notify: Mutex<VecDeque<Option<bool>>>,
    pub confirm: Mutex<VecDeque<bool>>,
    pub rsvp: Mutex<VecDeque<Option<Rsvp>>>,
    pub errors: Mutex<Vec<(String, String)>>,
    pub editors: Mutex<Vec<EditorSetup>>,
    /// What the editor gives each time it's shown; `None` closes it.
    pub editor_results: Arc<Mutex<VecDeque<Option<EditorResult>>>>,
}

impl TestDialogs {
    pub fn asked(&self) -> Vec<String> {
        lock(&self.asked).clone()
    }
}

impl Dialogs for TestDialogs {
    fn ask_scope(&self, title: &str, allow_this: bool, allow_following: bool) -> Option<EditScope> {
        lock(&self.asked).push(format!("scope: {title} ({allow_this}, {allow_following})"));
        lock(&self.scopes).pop_front().expect("a scope answer")
    }

    fn ask_notify(&self, notice: GuestNotice) -> Option<bool> {
        lock(&self.asked).push(format!("notify: {notice:?}"));
        lock(&self.notify).pop_front().expect("a notify answer")
    }

    fn confirm(&self, title: &str, text: &str, confirm: &str) -> bool {
        lock(&self.asked).push(format!("confirm: {title} / {text} / {confirm}"));
        lock(&self.confirm).pop_front().expect("a confirm answer")
    }

    fn ask_rsvp_with_note(
        &self,
        current: Option<AttendeeResponse>,
        comment: Option<&str>,
    ) -> Option<Rsvp> {
        lock(&self.asked).push(format!("rsvp: {current:?} {comment:?}"));
        lock(&self.rsvp).pop_front().expect("an rsvp answer")
    }

    fn show_error(&self, title: &str, text: &str) {
        lock(&self.errors).push((title.to_owned(), text.to_owned()));
    }

    fn open_editor(&self, setup: EditorSetup) -> Box<dyn EditorSession> {
        lock(&self.editors).push(setup);
        Box::new(TestEditor(self.editor_results.clone()))
    }
}

struct TestEditor(Arc<Mutex<VecDeque<Option<EditorResult>>>>);

impl EditorSession for TestEditor {
    fn show(&mut self) -> Option<EditorResult> {
        lock(&self.0).pop_front().flatten()
    }
}

/// A cache, the provider and the PC for one test.
pub struct World {
    pub folder: PathBuf,
    pub store: Arc<SqliteCalendarStore>,
    pub provider: Arc<TestProvider>,
    pub platform: Arc<TestPlatform>,
    pub services: Arc<AppServices>,
}

impl World {
    /// In Warsaw, at `now`.
    pub fn new(now: &str) -> Self {
        Self::in_zone("Europe/Warsaw", now)
    }

    pub fn in_zone(zone: &str, now: &str) -> Self {
        use std::sync::atomic::Ordering::Relaxed;
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!(
            "dayflower-services-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let store = Arc::new(SqliteCalendarStore::open(folder.join("dayflower.db")).unwrap());
        let provider = TestProvider::new();
        let platform = TestPlatform::new(zone, now);
        let services = Arc::new(AppServices {
            store: store.clone(),
            providers: vec![Arc::new(SharedProvider(provider.clone()))],
            protector: Arc::new(TestProtector),
            platform: platform.clone(),
        });
        Self {
            folder,
            store,
            provider,
            platform,
            services,
        }
    }

    /// An account, signed in and synced once, with `email`.
    pub fn account(&self, id: &str, email: &str) {
        self.store
            .save_account(
                &AccountRecord {
                    id: id.to_owned(),
                    provider_id: "google".to_owned(),
                    email: email.to_owned(),
                    display_name: None,
                    sort_order: 0,
                    state: AccountState::Ok,
                    last_synced_utc: None,
                },
                b"secret",
            )
            .unwrap();
        self.store
            .set_account_synced(id, at("2026-11-01T00:00:00+00:00").timestamp())
            .unwrap();
    }

    /// A calendar the user owns.
    pub fn calendar(&self, account: &str, id: &str, primary: bool) -> CalendarRecord {
        let calendar = CalendarRecord {
            account_id: account.to_owned(),
            id: id.to_owned(),
            name: if primary {
                "Me".to_owned()
            } else {
                format!("Calendar {id}")
            },
            time_zone: Some("Europe/Warsaw".to_owned()),
            background_color: Some("#039be5".to_owned()),
            foreground_color: None,
            access: CalendarAccess::Owner,
            is_primary: primary,
            is_visible: true,
            default_reminders: vec![popup(10)],
        };
        self.save_calendar(&calendar);
        calendar
    }

    pub fn save_calendar(&self, calendar: &CalendarRecord) {
        self.store
            .apply_calendar_changes(
                &calendar.account_id,
                &CalendarListChanges {
                    is_full_sync: false,
                    changed: vec![calendar.clone()],
                    removed_ids: Vec::new(),
                    next_sync_token: None,
                },
            )
            .unwrap();
    }

    /// Puts `event` in the cache.
    pub fn event(&self, event: &CalendarEvent) {
        let payload = self.provider.payload(event);
        self.store
            .apply_event_changes(
                &event.key.account_id,
                &event.key.calendar_id,
                &EventChangeSet {
                    is_full_sync: false,
                    changes: vec![EventChange {
                        event_id: event.key.event_id.clone(),
                        update: Some(EventUpdate {
                            event: event.clone(),
                            payload,
                        }),
                    }],
                    next_sync_token: None,
                },
            )
            .unwrap();
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// A timed event of the user's from `start` to `end` ("2026-11-06T09:00:00+01:00"), in Warsaw's zone.
pub fn timed(account: &str, calendar: &str, id: &str, start: &str, end: &str) -> CalendarEvent {
    let mut event = CalendarEvent::new(
        EventKey::new(account, calendar, id),
        EventTime::at(at(start), Some("Europe/Warsaw")),
        EventTime::at(at(end), Some("Europe/Warsaw")),
    );
    event.summary = Some(format!("Event {id}"));
    event.ical_uid = Some(format!("{id}@example.com"));
    event
}

/// An all-day event from `first` up to (not including) `after_last`.
pub fn all_day(
    account: &str,
    calendar: &str,
    id: &str,
    first: &str,
    after_last: &str,
) -> CalendarEvent {
    let mut event = CalendarEvent::new(
        EventKey::new(account, calendar, id),
        EventTime::all_day(day(first)),
        EventTime::all_day(day(after_last)),
    );
    event.summary = Some(format!("Event {id}"));
    event
}

pub fn popup(minutes: i32) -> Reminder {
    Reminder {
        method: ReminderMethod::Popup,
        minutes_before: minutes,
    }
}

/// The event's own pop-up reminders.
pub fn reminding(mut event: CalendarEvent, minutes: &[i32]) -> CalendarEvent {
    event.reminders = ReminderSettings {
        use_default: false,
        overrides: minutes.iter().map(|&m| popup(m)).collect(),
    };
    event
}

/// An invitation from someone else, waiting for the user's answer.
pub fn invitation(mut event: CalendarEvent, me: &str) -> CalendarEvent {
    event.organizer = Some(dayflower_core::model::EventPerson {
        email: Some("organizer@other.com".to_owned()),
        display_name: Some("Olivia Organizer".to_owned()),
        is_self: false,
    });
    event.attendees = vec![
        Attendee {
            email: Some(me.to_owned()),
            response: AttendeeResponse::NeedsAction,
            is_self: true,
            ..Attendee::default()
        },
        Attendee {
            email: Some("organizer@other.com".to_owned()),
            response: AttendeeResponse::Accepted,
            is_organizer: true,
            ..Attendee::default()
        },
    ];
    event
}

/// A Google Meet link on the event.
pub fn meeting(mut event: CalendarEvent) -> CalendarEvent {
    event.hangout_link = Some("https://meet.google.com/abc-defg-hij".to_owned());
    event
}

/// A sync whose passes succeed at once, counting them.
pub fn quick_sync(
    platform: Arc<TestPlatform>,
) -> (Arc<crate::sync::SyncCoordinator>, Arc<AtomicUsize>) {
    struct Silent;
    impl crate::sync::SyncListener for Silent {
        fn started(&self) {}
        fn completed(&self, _: &crate::sync::SyncResult) {}
    }
    let passes = Arc::new(AtomicUsize::new(0));
    let counted = passes.clone();
    let sync = crate::sync::SyncCoordinator::new(
        Box::new(move |_| {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(dayflower_core::sync::SyncReport {
                accounts: Vec::new(),
            })
        }),
        platform,
        Silent,
    );
    (Arc::new(sync), passes)
}

/// Waits up to ten seconds for `done`; a slow runner only costs the time it needs.
pub fn eventually(done: impl Fn() -> bool) {
    for _ in 0..5000 {
        if done() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("it didn't happen");
}

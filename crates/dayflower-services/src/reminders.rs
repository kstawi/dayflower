// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Reminder notifications. Plans the coming weeks from the cache after every sync, then checks every ten seconds
//! what's due, which also catches up after sleep: a reminder missed while the PC was off or asleep is shown if its
//! event hasn't ended. What has been shown, and snoozes, are remembered across restarts in reminders.json. Ported
//! from `ReminderScheduler.cs`; the app's own ten-second timer calls [`ReminderScheduler::check_due`].
//!
//! Three C# bugs are fixed by decision (docs/RUST-PORT.md, section 7, "C# bugs in the app services", 2026-12-11):
//! a shown reminder is remembered until the plan can no longer reach it, where C# forgot it after three days and
//! showed it every ten seconds; the plan reaches 30 days ahead, so every reminder up to Google's four weeks before its
//! event is planned on the day it fires, where C#'s three days made one set earlier fire two days before its event;
//! and a reminder is remembered only once its notification was shown, so one that failed is tried again at the next
//! check.
//!
//! The plan and state locks aren't held while the notifier shows a notification or the file is written: what's due is
//! worked out under them, shown after letting go, and what was shown remembered under them again. The file is written
//! under a lock of its own that only puts the writes in order, and one check runs at a time: a check that finds
//! another running returns, and the next tick catches up (C#'s ran on the window's thread, one after another).

use std::collections::{HashMap, HashSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};

use dayflower_core::display::LocalSpan;
use dayflower_core::model::Reminder;
use dayflower_core::reminders::reminder_planner::{self, PlannedReminder, ReminderKind};
use jiff::civil::DateTime;
use jiff::{SignedDuration, Timestamp, ToSpan, ZonedDateTime};
use sha2::{Digest, Sha256};
use tracing::{error, info, warn};

use crate::calendar_data::{CalendarData, CalendarItem, DataError};
use crate::platform::{NotificationAction, Notifier, NotifyError, Platform, ReminderToast};
use crate::settings::Settings;
use crate::state::{self, ReminderState};
use crate::{AppServices, Culture};

/// Google's longest pop-up reminder: 40,320 minutes (four weeks) before an event (its API reference; the C# editor's
/// limit too, `EventEditor.cs:1288`).
const LONGEST_REMINDER: SignedDuration = SignedDuration::from_mins(40_320);

/// Days planned after today (the plan runs from yesterday up to, not including, today plus this many): an event 29
/// days ahead is planned on the day its four-week reminder fires, even where a spring clock change makes that the day
/// 29 days before. C# planned three (fixed by decision, 2026-12-11).
const DAYS_AHEAD: i64 = 30;

/// What one replan found: the reminders by the time they fire, and the items behind them by notification ID.
#[derive(Default)]
struct Plan {
    reminders: Vec<PlannedReminder>,
    items: HashMap<String, CalendarItem>,
}

/// C#'s `ReminderScheduler`.
pub struct ReminderScheduler {
    services: Arc<AppServices>,
    settings: Arc<Settings>,
    notifier: Arc<dyn Notifier>,
    culture: Arc<dyn Culture>,
    folder: PathBuf,
    data: CalendarData,
    state: Mutex<ReminderState>,
    plan: Mutex<Plan>,
    replanning: AtomicBool,
    /// Occurrences whose notification failed, so the failure is logged once, not every ten seconds.
    failing: Mutex<HashSet<String>>,
    /// Saves are numbered under the state lock and written after it's released; `written` is the last one written,
    /// so an older save never overwrites a newer one.
    saves: AtomicU64,
    written: Mutex<u64>,
    /// Held while a check runs, so two checks at once can't show one reminder twice. `find` and `handle` never take
    /// it, so a click isn't held up by a check.
    checking: Mutex<()>,
    /// Runs between a check's save and its write, for the test that the numbered saves keep the newest.
    #[cfg(test)]
    pub(crate) between_save_and_write: Mutex<Option<BetweenSaveAndWrite>>,
}

/// A test's step between a check's save and its write.
#[cfg(test)]
pub(crate) type BetweenSaveAndWrite = Box<dyn FnOnce(&ReminderScheduler) + Send>;

/// A notification to show, worked out under the locks.
struct Due {
    id: String,
    toast: ReminderToast,
    /// For a due reminder, the reminders of its occurrence to remember as shown, with when they fired; `None` for a
    /// snooze that ran out.
    shown: Option<Vec<(String, ZonedDateTime)>>,
    /// Its snooze when the check started, the one its notification replaces; a snooze made while the check shows is
    /// kept.
    snoozed: Option<ZonedDateTime>,
}

/// The state's text to write, numbered in the order the state changed.
struct Save {
    number: u64,
    text: String,
}

impl ReminderScheduler {
    /// Reads reminders.json from the data folder `folder`.
    pub fn new(
        services: Arc<AppServices>,
        settings: Arc<Settings>,
        notifier: Arc<dyn Notifier>,
        culture: Arc<dyn Culture>,
        folder: PathBuf,
    ) -> Self {
        Self {
            data: CalendarData::new(services.clone(), || false),
            state: Mutex::new(ReminderState::load(&folder)),
            services,
            settings,
            notifier,
            culture,
            folder,
            plan: Mutex::new(Plan::default()),
            replanning: AtomicBool::new(false),
            failing: Mutex::new(HashSet::new()),
            saves: AtomicU64::new(0),
            written: Mutex::new(0),
            checking: Mutex::new(()),
            #[cfg(test)]
            between_save_and_write: Mutex::new(None),
        }
    }

    /// Plans, then shows what's due. The app then starts its ten-second timer.
    pub fn start(&self) {
        self.replan();
        self.check_due();
    }

    /// Plans the reminders of yesterday to four weeks ahead from the cache. A replan asked for while one runs is
    /// dropped, as in C# (kept for parity, docs/RUST-PORT.md section 7).
    pub fn replan(&self) {
        if self.replanning.swap(true, Ordering::AcqRel) {
            return;
        }
        // Lets go however this ends, a panic included, as C# does in `finally`; the plan is stored before that, as
        // C# stores it inside its try.
        let _release = Release(&self.replanning);
        let planned = catch_unwind(AssertUnwindSafe(|| self.plan_now())).unwrap_or_else(|_| {
            Err(DataError::OutOfRange(
                "planning panicked (a bug)".to_owned(),
            ))
        });
        match planned {
            Ok(plan) => {
                let now = self.services.platform.now();
                let next = plan.reminders.iter().find(|r| r.fire_at.timestamp() > now);
                info!(
                    count = plan.reminders.len(),
                    next = next.map(|r| r.fire_at.to_string()),
                    "Planned reminders"
                );
                *self.plan.lock().unwrap_or_else(PoisonError::into_inner) = plan;
            }
            Err(error) => error!(%error, "Planning reminders failed"),
        }
    }

    fn plan_now(&self) -> Result<Plan, DataError> {
        let platform = &*self.services.platform;
        let today = crate::clock(platform).date();
        let loaded = self.data.read(
            today.yesterday().unwrap_or(today),
            today.saturating_add(DAYS_AHEAD.days()),
        )?;
        let (merged, spans): (Vec<_>, Vec<_>) = loaded.merged(false)?.into_iter().unzip();
        let items: Vec<CalendarItem> = merged
            .iter()
            .zip(spans)
            .map(|(m, span)| loaded.item(m, span))
            .collect();
        let mut by_occurrence: HashMap<String, usize> = HashMap::new();
        for (i, m) in merged.iter().enumerate() {
            by_occurrence
                .entry(reminder_planner::occurrence_key(m))
                .or_insert(i);
        }

        let defaults: HashMap<(String, String), Vec<Reminder>> = self
            .services
            .store
            .calendars(None)?
            .into_iter()
            .map(|c| ((c.account_id, c.id), c.default_reminders))
            .collect();
        let reminders = reminder_planner::plan(
            &merged,
            |account, calendar| {
                defaults
                    .get(&(account.to_owned(), calendar.to_owned()))
                    .map_or(&[][..], Vec::as_slice)
            },
            |m| {
                by_occurrence
                    .get(&reminder_planner::occurrence_key(m))
                    .is_some_and(|&i| items[i].meeting.is_some())
            },
            self.settings.get().starting_now_alert,
            // Core places whole days in a zone (Windows' rules here); C# read local midnight as .NET reads it, which
            // differs only in moments of 2025 and before, which the plan never reaches.
            &platform.local_zone(),
        )
        .map_err(|e| DataError::OutOfRange(e.to_string()))?;
        let items = by_occurrence
            .into_iter()
            .map(|(key, i)| (id_of(&key), items[i].clone()))
            .collect();
        Ok(Plan { reminders, items })
    }

    /// What the user did with a reminder: Join, or Snooze with the time they chose. Other actions are the app's.
    pub fn handle(&self, action: &NotificationAction) {
        let Some(id) = action.id.as_deref() else {
            return;
        };
        let Some(item) = self.find(Some(id)) else {
            return;
        };
        match action.action.as_str() {
            "join" => item.join(&*self.services.platform, None),
            "snooze" => {
                let Some(until) = snooze_until(
                    &*self.services.platform,
                    item.span.start,
                    action.snooze_choice.as_deref(),
                ) else {
                    // C# throws here, in a call nobody waits for; logged instead (an accepted difference, 2026-12-11).
                    error!(id, "The snooze time is past the last date there is");
                    return;
                };
                let reach = self.reach();
                let save = {
                    let plan = self.plan.lock().unwrap_or_else(PoisonError::into_inner);
                    let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
                    state.snoozed.insert(id.to_owned(), until.clone());
                    self.save(&mut state, &plan, reach)
                };
                self.write(save);
                info!(id, until = %until, "Snoozed");
            }
            _ => {}
        }
    }

    /// The event behind a notification, to show its day when the notification itself is clicked.
    pub fn find(&self, id: Option<&str>) -> Option<CalendarItem> {
        let plan = self.plan.lock().unwrap_or_else(PoisonError::into_inner);
        id.and_then(|id| plan.items.get(id)).cloned()
    }

    /// Shows what's due: the latest due reminder of each occurrence, then snoozes that ran out (if their event hasn't
    /// ended). The app calls it every ten seconds.
    pub fn check_due(&self) {
        let _one_at_a_time = match self.checking.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        let platform = &*self.services.platform;
        let now = platform.now();
        let clock = crate::clock(platform);
        // Read before the plan and state locks: changing the settings writes settings.json under the settings' own
        // lock, and the reach asks the platform.
        let keep_on_screen = self.settings.get().keep_reminders_on_screen;
        let reach = self.reach();

        // What's due, under the locks.
        let (due, mut changed) = {
            let plan = self.plan.lock().unwrap_or_else(PoisonError::into_inner);
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            let mut changed = false;
            let mut due = Vec::new();
            let shown: HashSet<String> = state.shown.keys().cloned().collect();
            for reminder in reminder_planner::due(&plan.reminders, &shown, now) {
                let id = id_of(&reminder.occurrence_key);
                // Everything due for this occurrence counts as shown; only the latest becomes a notification.
                let all: Vec<(String, ZonedDateTime)> = plan
                    .reminders
                    .iter()
                    .filter(|r| {
                        r.occurrence_key == reminder.occurrence_key && r.fire_at.timestamp() <= now
                    })
                    .map(|r| (r.key.clone(), r.fire_at.clone()))
                    .collect();
                if let Some(item) = plan.items.get(&id) {
                    let starting_now = reminder.kind == ReminderKind::StartingNow;
                    due.push(Due {
                        toast: self.toast(&id, item, starting_now, clock, keep_on_screen),
                        snoozed: state.snoozed.get(&id).cloned(),
                        id,
                        shown: Some(all),
                    });
                } else {
                    state.shown.extend(all);
                    state.snoozed.remove(&id);
                    changed = true;
                }
            }

            let ended: Vec<String> = state
                .snoozed
                .iter()
                .filter(|(_, until)| until.timestamp() <= now)
                .map(|(id, _)| id.clone())
                .collect();
            for id in ended {
                if due.iter().any(|d| d.id == id) {
                    // The new reminder replaces it once it's shown.
                    continue;
                }
                match plan.items.get(&id).filter(|i| i.span.end > clock) {
                    Some(item) => due.push(Due {
                        toast: self.toast(&id, item, false, clock, keep_on_screen),
                        snoozed: state.snoozed.get(&id).cloned(),
                        id,
                        shown: None,
                    }),
                    None => {
                        state.snoozed.remove(&id);
                        changed = true;
                    }
                }
            }
            (due, changed)
        };

        // Shown with no lock held.
        let done: Vec<(Due, bool)> = due
            .into_iter()
            .map(|d| {
                let shown = self.show(&d.id, &d.toast);
                (d, shown)
            })
            .collect();

        // Remembered under the locks again. One not shown leaves everything as it was, so the next check tries
        // again (fixed by decision, 2026-12-11).
        let save = {
            let plan = self.plan.lock().unwrap_or_else(PoisonError::into_inner);
            let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
            for (d, _) in done.into_iter().filter(|(_, shown)| *shown) {
                if let Some(all) = d.shown {
                    state.shown.extend(all);
                }
                // A new reminder replaces a snoozed one for the same event, but not a snooze clicked while it showed:
                // C# runs clicks and checks one after another on the window's thread (review 3, finding 1).
                if state.snoozed.get(&d.id) == d.snoozed.as_ref() {
                    state.snoozed.remove(&d.id);
                }
                changed = true;
            }
            changed.then(|| self.save(&mut state, &plan, reach))
        };
        if let Some(save) = save {
            #[cfg(test)]
            if let Some(between) = self
                .between_save_and_write
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
            {
                between(self);
            }
            self.write(save);
        }
    }

    /// The notification of a reminder.
    fn toast(
        &self,
        id: &str,
        item: &CalendarItem,
        starting_now: bool,
        clock: DateTime,
        keep_on_screen: bool,
    ) -> ReminderToast {
        let location = item.event().location.as_deref().filter(|l| {
            !l.trim().is_empty()
                && !l
                    .as_bytes()
                    .get(..4)
                    .is_some_and(|start| start.eq_ignore_ascii_case(b"http"))
        });
        ReminderToast {
            id: id.to_owned(),
            title: item.title(),
            when: when(&item.span, starting_now, clock, &*self.culture),
            detail: location
                .map(|l| l.trim().to_owned())
                .or_else(|| item.meeting.as_ref().map(|m| m.provider_name().to_owned())),
            join_label: item.meeting.as_ref().map(|m| m.join_label()),
            keep_on_screen,
            offer_snooze: clock
                .checked_add(SignedDuration::from_mins(1))
                .is_ok_and(|later| item.span.end > later),
        }
    }

    /// Shows a reminder's notification; whether it's done with: shown, or never going to show as it is (dropped, as C#
    /// drops any that fails). One that may show later isn't, so it's tried again at the next check.
    fn show(&self, id: &str, toast: &ReminderToast) -> bool {
        let result = self.notifier.show_reminder(toast);
        let mut failing = self.failing.lock().unwrap_or_else(PoisonError::into_inner);
        match result {
            Ok(()) => {
                failing.remove(id);
                true
            }
            Err(NotifyError::Retry(reason)) => {
                if failing.insert(id.to_owned()) {
                    warn!(id, %reason, "Showing a reminder failed; trying again at each check");
                }
                false
            }
            Err(NotifyError::Never(reason)) => {
                failing.remove(id);
                error!(id, %reason, "A reminder can't be shown; dropping it");
                true
            }
        }
    }

    /// The plan's earliest reach: yesterday's start less Google's longest reminder.
    fn reach(&self) -> Timestamp {
        let platform = &*self.services.platform;
        crate::clock(platform)
            .date()
            .yesterday()
            .map_or(Timestamp::MIN, |day| {
                crate::day_start(platform, day)
                    .checked_sub(LONGEST_REMINDER)
                    .unwrap_or(Timestamp::MIN)
            })
    }

    /// The state to write, numbered, after forgetting shown reminders that fired before the plan's earliest reach and
    /// aren't planned now. C# forgot them after three days, and one still due came back every ten seconds until its
    /// event ended (fixed by decision, 2026-12-11). Both conditions are needed: the reach keeps one whose event is
    /// briefly unplanned (its calendar hidden), the plan keeps one whose event is still under way.
    ///
    /// Left, as decided (review 2, finding 4): a reminder that fired more than four weeks before yesterday, whose event
    /// is still under way, is forgotten by a save made while its event isn't planned, and shows once more when it's
    /// planned again: after its calendar is hidden across a save and shown again (with a four-week reminder, that's any
    /// event that started before yesterday), or after a save while the plan is still empty (an expired snooze before
    /// the first replan has planned anything). PORTING.md, fix 1.
    fn save(&self, state: &mut ReminderState, plan: &Plan, reach: Timestamp) -> Save {
        let planned: HashSet<&str> = plan.reminders.iter().map(|r| r.key.as_str()).collect();
        state
            .shown
            .retain(|key, at| at.timestamp() >= reach || planned.contains(key.as_str()));
        Save {
            number: self.saves.fetch_add(1, Ordering::AcqRel) + 1,
            text: state.to_json(),
        }
    }

    /// Writes a save unless a newer one was written already. As in C#, a failure isn't fatal: at worst a reminder is
    /// repeated after a restart.
    fn write(&self, save: Save) {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if save.number > *written {
            state::save(&self.folder, state::REMINDERS_FILE, &save.text);
            *written = save.number;
        }
    }
}

/// Lets a flag go when dropped, a panic included.
struct Release<'a>(&'a AtomicBool);

impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// When a snooze ends, as C#'s `HandleAsync` works it out: "start" snoozes until the event starts if that's more
/// than a minute away (its clock time read as C#'s `new DateTimeOffset(DateTime)` reads it); otherwise the minutes
/// chosen, or five, from now in the PC's offset. `None` past the last date there is.
pub(crate) fn snooze_until(
    platform: &dyn Platform,
    start: DateTime,
    choice: Option<&str>,
) -> Option<ZonedDateTime> {
    let clock = crate::clock(platform);
    if choice == Some("start")
        && clock
            .checked_add(SignedDuration::from_mins(1))
            .is_ok_and(|later| start > later)
    {
        return crate::local_reading(platform, start);
    }
    let minutes = choice.and_then(parse_int).unwrap_or(5);
    crate::now(platform)
        .checked_add(SignedDuration::from_mins(i64::from(minutes)))
        .ok()
}

/// .NET's `int.TryParse(text)`: white space either side, one sign, ASCII digits, within `i32`.
fn parse_int(text: &str) -> Option<i32> {
    const WHITE: [char; 6] = ['\t', '\n', '\u{b}', '\u{c}', '\r', ' '];
    let text = text.trim_matches(WHITE);
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

/// A reminder's notification text, as C#'s `When`: "In 5 minutes · 09:00 – 10:00", "Starting now · …", "Started 3
/// minutes ago · …", "Later today", "Tomorrow" or the date; "Today · All day" for an all-day event. Minutes are
/// counted on the PC's clock and rounded half to even, as .NET's `Math.Round`.
pub(crate) fn when(
    span: &LocalSpan,
    starting_now: bool,
    now: DateTime,
    culture: &dyn Culture,
) -> String {
    let today = now.date();
    let tomorrow = today.tomorrow().ok();
    if span.is_all_day_like() {
        let day = span.first_day();
        let which = if day == today {
            "Today".to_owned()
        } else if Some(day) == tomorrow {
            "Tomorrow".to_owned()
        } else {
            culture.long_date(day, today)
        };
        return format!("{which} · All day");
    }

    let range = culture.time_range(span.start, span.end);
    // TimeSpan.TotalMinutes: whole ticks (100 ns) over the ticks in a minute.
    let ticks = span.start.duration_since(now).as_nanos() / 100;
    let minutes = ticks as f64 / 600_000_000.0;
    if starting_now || minutes.abs() < 1.0 {
        return format!("Starting now · {range}");
    }

    let plural = |m: i64| if m == 1 { "minute" } else { "minutes" };
    if minutes > 0.0 {
        let m = minutes.round_ties_even() as i64;
        let day = span.start.date();
        let in_text = if m < 60 {
            format!("In {m} {}", plural(m))
        } else if day == today {
            "Later today".to_owned()
        } else if Some(day) == tomorrow {
            "Tomorrow".to_owned()
        } else {
            culture.long_date(day, today)
        };
        return format!("{in_text} · {range}");
    }

    let ago = (-minutes).round_ties_even() as i64;
    format!("Started {ago} {} ago · {range}", plural(ago))
}

/// A short, stable ID for an occurrence, for notification tags and arguments: the first 16 upper-case hex digits of
/// the SHA-256 of its key, as C#'s `IdOf`.
pub fn id_of(occurrence_key: &str) -> String {
    Sha256::digest(occurrence_key.as_bytes())[..8]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect()
}

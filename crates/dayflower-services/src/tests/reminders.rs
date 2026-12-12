// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `ReminderScheduler.cs`: planning, what's due, the notification's content, snoozing, Join, the state across
//! restarts, and the three bugs fixed by decision.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc;

use dayflower_core::model::AttendeeResponse;
use dayflower_core::storage::CalendarStore;
use jiff::SignedDuration;

use super::common::*;
use crate::platform::{NotificationAction, ReminderToast};
use crate::reminders::{ReminderScheduler, id_of};
use crate::settings::Settings;

struct Reminders {
    world: World,
    notifier: Arc<TestNotifier>,
    settings: Arc<Settings>,
    scheduler: ReminderScheduler,
}

impl Reminders {
    fn new(now: &str) -> Self {
        let world = World::new(now);
        world.account(ME, "me@example.com");
        world.calendar(ME, "primary", true);
        Self::with(world)
    }

    fn with(world: World) -> Self {
        let notifier = Arc::new(TestNotifier::default());
        let settings = Arc::new(Settings::load(&world.folder));
        let scheduler = Self::scheduler(&world, &notifier, &settings);
        Self {
            world,
            notifier,
            settings,
            scheduler,
        }
    }

    fn scheduler(
        world: &World,
        notifier: &Arc<TestNotifier>,
        settings: &Arc<Settings>,
    ) -> ReminderScheduler {
        ReminderScheduler::new(
            world.services.clone(),
            settings.clone(),
            notifier.clone(),
            Arc::new(TestCulture),
            world.folder.clone(),
        )
    }

    /// Makes a new scheduler over the same folder, as a restart does.
    fn restart(&mut self) {
        self.scheduler = Self::scheduler(&self.world, &self.notifier, &self.settings);
    }

    /// Sets the clock and checks what's due; the toasts shown by that check.
    fn at(&self, now: &str) -> Vec<ReminderToast> {
        self.world.platform.set(now);
        self.check()
    }

    fn check(&self) -> Vec<ReminderToast> {
        let before = self.notifier.reminders.lock().unwrap().len();
        self.scheduler.check_due();
        self.notifier.reminders.lock().unwrap()[before..].to_vec()
    }

    fn file(&self) -> String {
        std::fs::read_to_string(self.world.folder.join("reminders.json")).unwrap_or_default()
    }
}

fn whens(toasts: &[ReminderToast]) -> Vec<&str> {
    toasts.iter().map(|t| t.when.as_str()).collect()
}

const RANGE: &str = "TimeRange(2026-11-06T10:00:00|2026-11-06T11:00:00)";

/// 10:00 to 11:00 in Warsaw on 6 November, a Meet call in Room 1, with the calendar's 10-minute default.
fn standup() -> dayflower_core::model::CalendarEvent {
    let mut event = meeting(timed(
        ME,
        "primary",
        "e",
        "2026-11-06T10:00:00+01:00",
        "2026-11-06T11:00:00+01:00",
    ));
    event.location = Some(" Room 1 ".to_owned());
    event
}

#[test]
fn a_reminder_shows_once_when_due_and_a_meeting_again_when_it_starts() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    assert!(r.check().is_empty());

    let id = id_of("google:1|primary|e|2026-11-06T09:00:00Z");
    assert_eq!(
        r.at("2026-11-06T09:50:00+01:00"),
        [ReminderToast {
            id: id.clone(),
            title: "Event e".to_owned(),
            when: format!("In 10 minutes · {RANGE}"),
            detail: Some("Room 1".to_owned()),
            join_label: Some("Join Google Meet".to_owned()),
            keep_on_screen: true,
            offer_snooze: true,
        }]
    );
    assert!(r.at("2026-11-06T09:50:10+01:00").is_empty());
    assert_eq!(
        r.file(),
        r#"{"Shown":{"google:1|primary|e|2026-11-06T09:00:00Z@10":"2026-11-06T09:50:00+01:00"},"Snoozed":{}}"#
    );

    // The "starting now" alert, for a meeting (StartingNowAlert, ReminderScheduler.cs:76).
    let starting = r.at("2026-11-06T10:00:00+01:00");
    assert_eq!(whens(&starting), [format!("Starting now · {RANGE}")]);
    assert_eq!(starting[0].id, id);
    assert!(r.scheduler.find(Some(&id)).is_some());
    assert!(r.scheduler.find(Some("0000000000000000")).is_none());
}

#[test]
fn the_settings_shape_the_notifications() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.settings
        .change(|s| {
            s.keep_reminders_on_screen = false;
            s.starting_now_alert = false;
        })
        .unwrap();
    let mut event = standup();
    event.location = Some("https://example.com/room".to_owned());
    r.world.event(&event);
    r.scheduler.start();
    let shown = r.at("2026-11-06T10:59:30+01:00");
    assert_eq!(shown.len(), 1);
    assert!(!shown[0].keep_on_screen);
    // A web address isn't a place: the meeting's service is shown instead; and no snooze in the event's last minute.
    assert_eq!(shown[0].detail.as_deref(), Some("Google Meet"));
    assert!(!shown[0].offer_snooze);
    // 59.5 minutes, rounded half to even as .NET's Math.Round.
    assert_eq!(shown[0].when, format!("Started 60 minutes ago · {RANGE}"));
}

#[test]
fn missed_reminders_are_caught_up_once_with_the_latest() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&reminding(standup(), &[30, 10]));
    r.scheduler.start();
    assert_eq!(
        whens(&r.at("2026-11-06T09:55:00+01:00")),
        [format!("In 5 minutes · {RANGE}")]
    );
    assert!(r.file().contains("@30") && r.file().contains("@10"));
    assert!(r.check().is_empty());
}

#[test]
fn shown_reminders_are_remembered_across_restarts() {
    let mut r = Reminders::new("2026-11-06T09:50:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    assert_eq!(r.notifier.reminders.lock().unwrap().len(), 1);
    r.restart();
    r.scheduler.start();
    assert_eq!(r.notifier.reminders.lock().unwrap().len(), 1);
}

#[test]
fn declined_events_never_remind() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.settings
        .change(|s| s.show_declined_events = true)
        .unwrap();
    let mut event = invitation(standup(), "me@example.com");
    event.attendees[0].response = AttendeeResponse::Declined;
    r.world.event(&event);
    r.scheduler.start();
    assert!(r.at("2026-11-06T09:50:00+01:00").is_empty());
}

fn snooze(r: &Reminders, id: &str, choice: Option<&str>) {
    r.scheduler.handle(&NotificationAction {
        action: "snooze".to_owned(),
        id: Some(id.to_owned()),
        snooze_choice: choice.map(str::to_owned),
        response: None,
    });
}

#[test]
fn a_snooze_shows_the_reminder_again_unless_the_event_ended() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    let id = r.at("2026-11-06T09:50:00.5+01:00")[0].id.clone();

    snooze(&r, &id, Some("1"));
    assert!(
        r.file()
            .contains(&format!(r#""{id}":"2026-11-06T09:51:00.5+01:00""#))
    );
    assert!(r.at("2026-11-06T09:51:00+01:00").is_empty());
    assert_eq!(
        whens(&r.at("2026-11-06T09:51:00.5+01:00")),
        [format!("In 9 minutes · {RANGE}")]
    );
    assert!(r.file().ends_with(r#""Snoozed":{}}"#));

    // "Until it starts" snoozes until the start, in the PC's offset (ReminderScheduler.cs:106-108).
    snooze(&r, &id, Some("start"));
    assert!(
        r.file()
            .contains(&format!(r#""{id}":"2026-11-06T10:00:00+01:00""#))
    );

    // Snoozed past the end: dropped without a notification.
    snooze(&r, &id, Some("15"));
    r.world.platform.set("2026-11-06T09:51:01+01:00");
    snooze(&r, &id, None);
    assert!(
        r.file()
            .contains(&format!(r#""{id}":"2026-11-06T09:56:01+01:00""#))
    );
    snooze(&r, &id, Some("90"));
    let shown = r.notifier.reminders.lock().unwrap().len();
    r.world.platform.set("2026-11-06T11:30:00+01:00");
    r.scheduler.check_due();
    assert_eq!(r.notifier.reminders.lock().unwrap().len(), shown);
    assert!(r.file().ends_with(r#""Snoozed":{}}"#));
}

#[test]
fn a_new_reminder_replaces_a_snooze() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "e",
            "2026-11-06T10:00:00+01:00",
            "2026-11-06T11:00:00+01:00",
        ),
        &[30, 10],
    ));
    r.scheduler.start();
    let id = r.at("2026-11-06T09:30:00+01:00")[0].id.clone();
    snooze(&r, &id, Some("start"));
    assert_eq!(r.at("2026-11-06T09:50:00+01:00").len(), 1);
    assert!(r.file().ends_with(r#""Snoozed":{}}"#));
    assert!(r.at("2026-11-06T10:00:00+01:00").is_empty());
}

#[test]
fn join_from_a_reminder_opens_the_meeting() {
    let r = Reminders::new("2026-11-06T09:50:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    let id = r.notifier.reminders.lock().unwrap()[0].id.clone();
    r.scheduler.handle(&NotificationAction {
        action: "join".to_owned(),
        id: Some(id),
        snooze_choice: None,
        response: None,
    });
    assert_eq!(
        *r.world.platform.opened.lock().unwrap(),
        ["https://meet.google.com:443/abc-defg-hij?authuser=me%40example.com"]
    );
}

/// Fixed by decision (docs/RUST-PORT.md, section 7, bug 1): C# forgot a shown reminder that fired over three days
/// ago at the same save that remembered it, so it was due again at every check until the event ended.
#[test]
fn a_reminder_that_fired_days_ago_shows_once() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "long",
            "2026-11-02T09:00:00+01:00",
            "2026-11-08T09:00:00+01:00",
        ),
        &[10],
    ));
    r.scheduler.start();
    assert_eq!(
        whens(&r.notifier.reminders.lock().unwrap()),
        ["LongDate(2026-11-02) · All day"]
    );
    r.world.platform.advance(SignedDuration::from_secs(10));
    assert!(r.check().is_empty());
    r.world.platform.advance(SignedDuration::from_hours(24));
    assert!(r.check().is_empty());
    assert!(r.file().contains("@10"));
}

/// A shown reminder is forgotten only once no plan can reach it: it fired before yesterday's start less four weeks
/// (Google's longest reminder) and isn't planned now. Here yesterday starts at 2026-11-04T23:00Z, so the reach is
/// 2026-10-07T23:00Z.
#[test]
fn shown_reminders_are_forgotten_once_no_plan_can_reach_them() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    std::fs::write(
        world.folder.join("reminders.json"),
        r#"{"Shown":{"gone@10":"2026-10-08T00:59:59+02:00","edge@10":"2026-10-08T01:00:00+02:00","recent@10":"2026-11-02T08:50:00+01:00"},"Snoozed":{}}"#,
    )
    .unwrap();
    let r = Reminders::with(world);
    r.world.event(&standup());
    r.scheduler.start();
    r.at("2026-11-06T09:50:00+01:00");
    let file = r.file();
    assert!(!file.contains("gone"), "{file}");
    assert!(
        file.contains("edge@10") && file.contains("recent@10"),
        "{file}"
    );
}

/// Review 1, finding 3: a reminder that fired days ago isn't forgotten while its calendar is hidden, so showing the
/// calendar again doesn't show it again.
#[test]
fn a_reminder_isnt_shown_again_after_its_calendar_is_hidden_and_shown() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.calendar(ME, "other", false);
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "long",
            "2026-11-02T09:00:00+01:00",
            "2026-11-08T09:00:00+01:00",
        ),
        &[10],
    ));
    r.world.event(&reminding(
        timed(
            ME,
            "other",
            "o",
            "2026-11-06T10:00:00+01:00",
            "2026-11-06T11:00:00+01:00",
        ),
        &[10],
    ));
    r.scheduler.start();
    r.world
        .store
        .set_calendar_visible(ME, "primary", false)
        .unwrap();
    r.scheduler.replan();
    // Another reminder saves the state while the long event isn't planned.
    assert_eq!(r.at("2026-11-06T09:50:00+01:00").len(), 1);
    r.world
        .store
        .set_calendar_visible(ME, "primary", true)
        .unwrap();
    r.scheduler.replan();
    assert!(r.at("2026-11-06T09:50:10+01:00").is_empty());
    let long: Vec<String> = r
        .notifier
        .reminders
        .lock()
        .unwrap()
        .iter()
        .map(|t| t.when.clone())
        .filter(|w| w.starts_with("LongDate(2026-11-02)"))
        .collect();
    assert_eq!(long.len(), 1);
}

/// An event under way for longer than the plan reaches back stays planned, so its reminder, fired before the reach,
/// isn't forgotten and shown again every ten seconds (bug 1 for long events).
#[test]
fn a_reminder_of_an_event_running_for_months_shows_once() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "months",
            "2026-09-01T09:00:00+02:00",
            "2026-12-01T09:00:00+01:00",
        ),
        &[10],
    ));
    r.scheduler.start();
    assert_eq!(r.notifier.reminders.lock().unwrap().len(), 1);
    r.world.platform.advance(SignedDuration::from_secs(10));
    assert!(r.check().is_empty());
    assert!(r.file().contains("@10"));
}

/// Review 1, finding 4: a four-week reminder (Google's longest) fires on time even where the spring clock change makes
/// its day 29 days before the event's. The event at 00:30 on 26 April is due at 23:30 on 28 March.
#[test]
fn a_four_week_reminder_fires_on_time_across_the_spring_change() {
    let r = Reminders::new("2026-03-28T23:00:00+01:00");
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "far",
            "2026-04-26T00:30:00+02:00",
            "2026-04-26T01:30:00+02:00",
        ),
        &[40_320],
    ));
    r.scheduler.start();
    assert!(r.check().is_empty());
    assert_eq!(r.at("2026-03-28T23:31:00+01:00").len(), 1);
}

/// Fixed by decision (docs/RUST-PORT.md, section 7, bug 2): C# planned only to three days ahead, so a reminder set
/// further ahead fired when its event entered the plan, two days before it.
#[test]
fn a_reminder_a_week_ahead_fires_a_week_ahead() {
    let r = Reminders::new("2026-11-09T10:00:00+01:00");
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "w",
            "2026-11-16T10:00:00+01:00",
            "2026-11-16T11:00:00+01:00",
        ),
        &[7 * 24 * 60],
    ));
    r.scheduler.start();
    assert_eq!(
        whens(&r.notifier.reminders.lock().unwrap()),
        ["LongDate(2026-11-16) · TimeRange(2026-11-16T10:00:00|2026-11-16T11:00:00)"]
    );
}

/// The wider plan's consequence (docs/RUST-PORT.md, section 7, bug 2): at the first start, a reminder C# never
/// showed (its event was more than two days away when it fired) is caught up at once, as a missed one is.
#[test]
fn the_first_start_catches_up_reminders_csharp_never_planned() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "far",
            "2026-11-16T10:00:00+01:00",
            "2026-11-16T11:00:00+01:00",
        ),
        &[14 * 24 * 60],
    ));
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "beyond",
            "2026-12-07T10:00:00+01:00",
            "2026-12-07T11:00:00+01:00",
        ),
        &[14 * 24 * 60],
    ));
    r.scheduler.start();
    assert_eq!(
        whens(&r.notifier.reminders.lock().unwrap()),
        ["LongDate(2026-11-16) · TimeRange(2026-11-16T10:00:00|2026-11-16T11:00:00)"]
    );
}

/// Fixed by decision (docs/RUST-PORT.md, section 7, bug 3): C# remembered a reminder as shown before trying its
/// notification, so one that failed was never tried again.
#[test]
fn a_reminder_that_wasnt_shown_is_tried_again() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    r.notifier.failures.store(2, Ordering::Relaxed);
    assert!(r.at("2026-11-06T09:50:00+01:00").is_empty());
    assert!(r.check().is_empty());
    assert!(!r.file().contains("@10"));
    assert_eq!(r.check().len(), 1);
    assert!(r.file().contains("@10"));
    assert!(r.check().is_empty());
}

/// Decided 2026-12-11 with fix 3: a snooze whose notification fails is kept and tried again.
#[test]
fn a_snoozed_reminder_that_wasnt_shown_is_tried_again() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    let id = r.at("2026-11-06T09:50:00+01:00")[0].id.clone();
    snooze(&r, &id, Some("1"));
    r.notifier.failures.store(1, Ordering::Relaxed);
    assert!(r.at("2026-11-06T09:51:00+01:00").is_empty());
    assert!(r.file().contains(&id));
    assert_eq!(r.check().len(), 1);
    assert!(r.file().ends_with(r#""Snoozed":{}}"#));
}

/// Kept for parity (docs/RUST-PORT.md, section 7): a replan asked for while one runs is dropped, not queued
/// (ReminderScheduler.cs:60-63).
#[test]
fn a_replan_asked_for_while_one_runs_is_dropped() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    let (started, entered) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    *r.world.provider.parse_gate.lock().unwrap() = Some((started, wait));
    let late = id_of("google:1|primary|late|2026-11-06T11:00:00Z");
    let planned_meanwhile = std::thread::scope(|scope| {
        scope.spawn(|| r.scheduler.replan());
        entered.recv().unwrap();
        r.world.event(&reminding(
            timed(
                ME,
                "primary",
                "late",
                "2026-11-06T12:00:00+01:00",
                "2026-11-06T13:00:00+01:00",
            ),
            &[10],
        ));
        r.scheduler.replan();
        let planned = r.scheduler.find(Some(&late)).is_some();
        release.send(()).unwrap();
        planned
    });
    // Dropped: it planned nothing, and the replan running kept what it read before.
    assert!(!planned_meanwhile);
    assert!(
        r.scheduler
            .find(Some(&id_of("google:1|primary|e|2026-11-06T09:00:00Z")))
            .is_some()
    );
    assert!(r.scheduler.find(Some(&late)).is_none());
    r.scheduler.replan();
    assert!(r.scheduler.find(Some(&late)).is_some());
}

/// A notification that will never show as it is (the seam's `NotifyError::Never`) is dropped as C# drops any that
/// fails: remembered as shown, not tried again.
#[test]
fn a_reminder_that_will_never_show_is_dropped() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    r.notifier.never.store(true, Ordering::Relaxed);
    r.notifier.failures.store(1, Ordering::Relaxed);
    assert!(r.at("2026-11-06T09:50:00+01:00").is_empty());
    assert!(r.file().contains("@10"));
    assert!(r.check().is_empty());
}

/// Snooze is offered while the event has more than a minute left (ReminderScheduler.cs:177).
#[test]
fn snooze_is_offered_until_the_events_last_minute() {
    let offered = |now: &str| {
        let r = Reminders::new(now);
        r.world.event(&standup());
        r.scheduler.start();
        let toasts = r.notifier.reminders.lock().unwrap().clone();
        toasts[0].offer_snooze
    };
    assert!(offered("2026-11-06T10:58:59.9+01:00"));
    assert!(!offered("2026-11-06T10:59:00+01:00"));
}

/// Minutes in the notification are counted on the PC's clock (ReminderScheduler.cs:197-213, `DateTime` arithmetic),
/// not between moments: in Warsaw's repeated autumn hour, an event at 02:30 on the second pass is 40 real minutes
/// away at 02:50 on the first, but 20 minutes past on the clock.
#[test]
fn minutes_are_counted_on_the_pcs_clock_across_a_clock_change() {
    let r = Reminders::new("2026-10-25T02:00:00+02:00");
    r.world.event(&reminding(
        timed(
            ME,
            "primary",
            "dst",
            "2026-10-25T02:30:00+01:00",
            "2026-10-25T03:00:00+01:00",
        ),
        &[60],
    ));
    r.scheduler.start();
    assert_eq!(
        whens(&r.at("2026-10-25T02:50:00+02:00")),
        ["Started 20 minutes ago · TimeRange(2026-10-25T02:30:00|2026-10-25T03:00:00)"]
    );
}

/// Review 1, finding 1: a replan that panics is logged, as C# logs what a replan throws, and the next replan runs
/// (C# lets go of its flag in `finally`).
#[test]
fn a_replan_that_panics_doesnt_stop_later_ones() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    r.world.provider.parse_panics.store(true, Ordering::Relaxed);
    r.scheduler.replan();
    let id = id_of("google:1|primary|e|2026-11-06T09:00:00Z");
    assert!(r.scheduler.find(Some(&id)).is_none());
    r.world
        .provider
        .parse_panics
        .store(false, Ordering::Relaxed);
    r.scheduler.replan();
    assert!(r.scheduler.find(Some(&id)).is_some());
}

/// Asks the scheduler for the reminder's item from another thread while showing it, as a click on an earlier
/// notification would, and records whether the answer came within five seconds.
struct ClickWhileShowing {
    scheduler: std::sync::OnceLock<Arc<ReminderScheduler>>,
    answered: std::sync::Mutex<Vec<bool>>,
}

impl crate::platform::Notifier for ClickWhileShowing {
    fn show_reminder(&self, toast: &ReminderToast) -> Result<(), crate::platform::NotifyError> {
        let scheduler = self.scheduler.get().unwrap().clone();
        let id = toast.id.clone();
        let (found, answer) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = found.send(scheduler.find(Some(&id)).is_some());
        });
        let answered = answer
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap_or(false);
        self.answered.lock().unwrap().push(answered);
        Ok(())
    }

    fn show_invitation(
        &self,
        _: &crate::platform::InvitationToast,
    ) -> Result<(), crate::platform::NotifyError> {
        Ok(())
    }

    fn show_notice(&self, _: &str, _: &str) -> Result<(), crate::platform::NotifyError> {
        Ok(())
    }
}

/// Review 1, finding 8: no scheduler lock is held while a notification shows, so a click handled meanwhile isn't
/// blocked.
#[test]
fn a_click_while_a_reminder_shows_isnt_blocked() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    world.event(&standup());
    let notifier = Arc::new(ClickWhileShowing {
        scheduler: std::sync::OnceLock::new(),
        answered: std::sync::Mutex::new(Vec::new()),
    });
    let scheduler = Arc::new(ReminderScheduler::new(
        world.services.clone(),
        Arc::new(Settings::load(&world.folder)),
        notifier.clone(),
        Arc::new(TestCulture),
        world.folder.clone(),
    ));
    let _ = notifier.scheduler.set(scheduler.clone());
    scheduler.start();
    world.platform.set("2026-11-06T09:50:00+01:00");
    scheduler.check_due();
    assert_eq!(*notifier.answered.lock().unwrap(), [true]);
}

/// While showing its first reminder, runs a second check on another thread and waits for it, as a timer whose tick
/// comes during a slow show would; records every reminder shown.
struct CheckWhileShowing {
    scheduler: std::sync::OnceLock<Arc<ReminderScheduler>>,
    shown: std::sync::Mutex<Vec<String>>,
}

impl crate::platform::Notifier for CheckWhileShowing {
    fn show_reminder(&self, toast: &ReminderToast) -> Result<(), crate::platform::NotifyError> {
        let first = {
            let mut shown = self.shown.lock().unwrap();
            shown.push(toast.id.clone());
            shown.len() == 1
        };
        if first {
            let scheduler = self.scheduler.get().unwrap().clone();
            std::thread::spawn(move || scheduler.check_due())
                .join()
                .unwrap();
        }
        Ok(())
    }

    fn show_invitation(
        &self,
        _: &crate::platform::InvitationToast,
    ) -> Result<(), crate::platform::NotifyError> {
        Ok(())
    }

    fn show_notice(&self, _: &str, _: &str) -> Result<(), crate::platform::NotifyError> {
        Ok(())
    }
}

/// Review 2, finding 1: two checks at once show a reminder once; the second returns, and the next tick catches up.
#[test]
fn two_checks_at_once_show_a_reminder_once() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    world.event(&standup());
    let notifier = Arc::new(CheckWhileShowing {
        scheduler: std::sync::OnceLock::new(),
        shown: std::sync::Mutex::new(Vec::new()),
    });
    let scheduler = Arc::new(ReminderScheduler::new(
        world.services.clone(),
        Arc::new(Settings::load(&world.folder)),
        notifier.clone(),
        Arc::new(TestCulture),
        world.folder.clone(),
    ));
    let _ = notifier.scheduler.set(scheduler.clone());
    scheduler.start();
    world.platform.set("2026-11-06T09:50:00+01:00");
    scheduler.check_due();
    scheduler.check_due();
    assert_eq!(notifier.shown.lock().unwrap().len(), 1);
}

/// Review 2, finding 5: a save made between another's save and its write (a snooze during a check) isn't overwritten
/// by the older one.
#[test]
fn an_older_save_doesnt_overwrite_a_newer_one() {
    let r = Reminders::new("2026-11-06T09:00:00+01:00");
    r.world.event(&standup());
    r.scheduler.start();
    let id = id_of("google:1|primary|e|2026-11-06T09:00:00Z");
    let snoozed = id.clone();
    *r.scheduler.between_save_and_write.lock().unwrap() =
        Some(Box::new(move |scheduler: &ReminderScheduler| {
            scheduler.handle(&NotificationAction {
                action: "snooze".to_owned(),
                id: Some(snoozed),
                snooze_choice: Some("5".to_owned()),
                response: None,
            });
        }));
    assert_eq!(r.at("2026-11-06T09:50:00+01:00").len(), 1);
    let file = r.file();
    assert!(
        file.contains(&format!(r#""{id}":"2026-11-06T09:55:00+01:00""#)),
        "{file}"
    );
    assert!(file.contains("@10"), "{file}");
}

/// Records every reminder shown, then runs `on_show` with the scheduler and the list so far, with no lock of its own
/// held.
struct OnShow {
    scheduler: std::sync::OnceLock<std::sync::Weak<ReminderScheduler>>,
    shown: std::sync::Mutex<Vec<String>>,
    on_show: Box<ShowStep>,
}

/// What an `OnShow` notifier does after recording a reminder.
type ShowStep = dyn Fn(&Arc<ReminderScheduler>, &[String]) + Send + Sync;

impl OnShow {
    /// A scheduler over `world` whose notifier is an `OnShow`.
    fn scheduler(
        world: &World,
        on_show: impl Fn(&Arc<ReminderScheduler>, &[String]) + Send + Sync + 'static,
    ) -> (Arc<ReminderScheduler>, Arc<Self>) {
        let notifier = Arc::new(Self {
            scheduler: std::sync::OnceLock::new(),
            shown: std::sync::Mutex::new(Vec::new()),
            on_show: Box::new(on_show),
        });
        let scheduler = Arc::new(ReminderScheduler::new(
            world.services.clone(),
            Arc::new(Settings::load(&world.folder)),
            notifier.clone(),
            Arc::new(TestCulture),
            world.folder.clone(),
        ));
        let _ = notifier.scheduler.set(Arc::downgrade(&scheduler));
        (scheduler, notifier)
    }
}

impl crate::platform::Notifier for OnShow {
    fn show_reminder(&self, toast: &ReminderToast) -> Result<(), crate::platform::NotifyError> {
        let shown = {
            let mut shown = self.shown.lock().unwrap();
            shown.push(toast.id.clone());
            shown.clone()
        };
        if let Some(scheduler) = self.scheduler.get().and_then(std::sync::Weak::upgrade) {
            (self.on_show)(&scheduler, &shown);
        }
        Ok(())
    }

    fn show_invitation(
        &self,
        _: &crate::platform::InvitationToast,
    ) -> Result<(), crate::platform::NotifyError> {
        Ok(())
    }

    fn show_notice(&self, _: &str, _: &str) -> Result<(), crate::platform::NotifyError> {
        Ok(())
    }
}

/// Review 3, finding 1: a snooze clicked while a check is still showing is kept. C# queues clicks to the window's
/// thread, where checks run too, so a snooze never lands inside a check. Two reminders are due at once; while the
/// second shows, the user snoozes the first.
#[test]
fn a_snooze_clicked_while_a_check_shows_is_kept() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    world.event(&standup());
    let mut other = standup();
    other.key = dayflower_core::model::EventKey::new(ME, "primary", "f");
    other.ical_uid = Some("f@example.com".to_owned());
    world.event(&other);
    let (scheduler, notifier) = OnShow::scheduler(&world, |scheduler, shown| {
        if shown.len() == 2 {
            let scheduler = scheduler.clone();
            let first = shown[0].clone();
            std::thread::spawn(move || {
                scheduler.handle(&NotificationAction {
                    action: "snooze".to_owned(),
                    id: Some(first),
                    snooze_choice: Some("5".to_owned()),
                    response: None,
                });
            })
            .join()
            .unwrap();
        }
    });
    scheduler.start();
    world.platform.set("2026-11-06T09:50:00+01:00");
    scheduler.check_due();
    let first = notifier.shown.lock().unwrap()[0].clone();
    let file = std::fs::read_to_string(world.folder.join("reminders.json")).unwrap();
    assert!(
        file.contains(&format!(r#""{first}":"2026-11-06T09:55:00+01:00""#)),
        "{file}"
    );

    world.platform.set("2026-11-06T09:55:30+01:00");
    scheduler.check_due();
    assert_eq!(notifier.shown.lock().unwrap()[2..], [first]);
}

/// Review 3, finding 2: a check that panicked doesn't stop later ones. The panic poisons the one-check-at-a-time lock;
/// the next check takes it over, and shows the reminder the panic kept from being remembered.
#[test]
fn a_check_after_one_that_panicked_still_runs() {
    let world = World::new("2026-11-06T09:00:00+01:00");
    world.account(ME, "me@example.com");
    world.calendar(ME, "primary", true);
    world.event(&standup());
    let (scheduler, notifier) = OnShow::scheduler(&world, |_, shown| {
        if shown.len() == 1 {
            panic!("the notifier failed");
        }
    });
    scheduler.start();
    world.platform.set("2026-11-06T09:50:00+01:00");
    let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| scheduler.check_due()));
    assert!(first.is_err());
    scheduler.check_due();
    scheduler.check_due();
    let shown = notifier.shown.lock().unwrap();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert_eq!(shown[0], shown[1]);
}

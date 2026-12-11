// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! After each sync, announces invitations that arrived since the last one, with Accept / Maybe / Decline. What's
//! been seen is kept in invitations.json; invitations already there when an account is added aren't announced.
//! Ported from `InvitationWatcher.cs`.
//!
//! Two C# bugs are fixed by decision (docs/RUST-PORT.md, section 7, 2026-12-11): hiding the main calendar no longer
//! forgets its invitations, so showing it again doesn't announce them again; and an invitation whose event can't be
//! read is treated as not found rather than failing.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use dayflower_core::editing::{EditScope, EventTarget, Rsvp};
use dayflower_core::model::{AccountState, AttendeeResponse, CalendarEvent, EventKey, EventTime};
use dayflower_core::recurrence::expand;
use dayflower_core::reminders::invitation_watch;
use jiff::civil::Date;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use tracing::{error, info, warn};

use crate::calendar_data::title;
use crate::edits::EventEditService;
use crate::platform::{InvitationToast, Notifier};
use crate::settings::Settings;
use crate::state::InvitationState;
use crate::{AppServices, Culture};

/// At most this many invitations are announced at once; a notice says how many more there are.
const MAX_NOTIFICATIONS: usize = 5;

/// C#'s `InvitationWatcher`.
pub struct InvitationWatcher {
    services: Arc<AppServices>,
    settings: Arc<Settings>,
    notifier: Arc<dyn Notifier>,
    culture: Arc<dyn Culture>,
    edits: Arc<EventEditService>,
    folder: PathBuf,
    checking: Mutex<()>,
}

/// What a check reads from the cache.
struct Loaded {
    /// Events of the user's own visible main calendars that may still happen.
    events: Vec<CalendarEvent>,
    /// Accounts synced at least once and signed in.
    synced: Vec<String>,
    /// "account|calendar|" of each main calendar that's hidden.
    hidden: Vec<String>,
}

impl InvitationWatcher {
    /// `folder` is the data folder, where invitations.json is.
    pub fn new(
        services: Arc<AppServices>,
        settings: Arc<Settings>,
        notifier: Arc<dyn Notifier>,
        culture: Arc<dyn Culture>,
        edits: Arc<EventEditService>,
        folder: PathBuf,
    ) -> Self {
        Self {
            services,
            settings,
            notifier,
            culture,
            edits,
            folder,
            checking: Mutex::new(()),
        }
    }

    /// Announces the invitations that are new since the last check. The app calls it after each sync. Failures are
    /// logged.
    pub fn check(&self) {
        let _one_at_a_time = self.checking.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(error) = self.check_now() {
            error!(%error, "Checking for new invitations failed");
        }
    }

    fn check_now(&self) -> Result<(), String> {
        let now = crate::now(&*self.services.platform);
        let loaded = self.load(&now)?;
        let mut state = InvitationState::load(&self.folder);
        // Fixed by decision: what was known on a hidden main calendar stays known, so showing it again doesn't
        // announce it again; invitations that arrived while it was hidden are announced then (decided 2026-12-11).
        let kept: Vec<String> = state
            .known
            .iter()
            .filter(|key| loaded.hidden.iter().any(|prefix| key.starts_with(prefix)))
            .cloned()
            .collect();
        let mut known: HashSet<String> = state.known.drain(..).collect();
        let mut seeded: HashSet<String> = state.seeded.drain(..).collect();
        let announce = invitation_watch::find_new(
            &loaded.events,
            &now,
            &mut known,
            &mut seeded,
            &loaded.synced,
        )
        .map_err(|e| e.to_string())?;

        // Written in the order C#'s sets enumerate after FindNew refills them: the order they were added in.
        for key in loaded.events.iter().map(invitation_watch::key) {
            if known.remove(&key) {
                state.known.push(key);
            }
        }
        for key in kept {
            if !state.known.contains(&key) {
                state.known.push(key);
            }
        }
        for account in &loaded.synced {
            if seeded.remove(account) {
                state.seeded.push(account.clone());
            }
        }
        state.save(&self.folder);

        if !self.settings.get().invitation_notifications || announce.is_empty() {
            return Ok(());
        }
        for e in announce.iter().take(MAX_NOTIFICATIONS) {
            let toast = InvitationToast {
                key: invitation_watch::key(e),
                title: title(e.summary.as_deref()),
                when: self.when(e, &now)?,
                from: e
                    .organizer
                    .as_ref()
                    .and_then(|o| o.display_name.clone().or_else(|| o.email.clone())),
            };
            if let Err(reason) = self.notifier.show_invitation(&toast) {
                // Not tried again: C# saved the state first too.
                warn!(key = toast.key, %reason, "Showing an invitation failed");
            }
        }
        if announce.len() > MAX_NOTIFICATIONS {
            let more = announce.len() - MAX_NOTIFICATIONS;
            if let Err(reason) = self.notifier.show_notice(
                "More invitations",
                &format!("{more} more invitations are waiting in Dayflower."),
            ) {
                warn!(%reason, "Showing a notice failed");
            }
        }
        Ok(())
    }

    /// Answers an invitation from its notification (`key` is "account|calendar|eventId", `response` "accepted",
    /// "tentative" or "declined"); a series is answered for all its occurrences.
    pub fn respond(&self, key: Option<&str>, response: Option<&str>) {
        let answer = match response {
            Some("accepted") => AttendeeResponse::Accepted,
            Some("tentative") => AttendeeResponse::Tentative,
            Some("declined") => AttendeeResponse::Declined,
            _ => return,
        };
        let Some(key) = key.and_then(event_key) else {
            return;
        };
        let Ok(Some(e)) = self.load_event(&key) else {
            // Also for an invitation that can't be read (decided 2026-12-11).
            self.not_found();
            return;
        };

        let target = EventTarget {
            original_start: None,
            occurrence_start: e.start.clone(),
            occurrence_end: e.end.clone(),
            event: e.clone(),
        };
        let rsvp = Rsvp {
            response: answer,
            comment: e.self_attendee().and_then(|a| a.comment.clone()),
        };
        let scope = if e.is_series() {
            EditScope::AllEvents
        } else {
            EditScope::ThisEvent
        };
        match self.edits.respond(&target, &rsvp, scope) {
            Ok(()) => info!(key = ?key, response, "Answered from a notification"),
            Err(failed) => self.notice(
                &format!(
                    "Couldn't answer “{}”",
                    e.summary.as_deref().unwrap_or_default()
                ),
                &format!("{}. {}", failed.title, failed.message),
            ),
        }
    }

    /// The day an invitation is on (its next occurrence's, for a series), to open the calendar there; `None` when it
    /// can't be found.
    // An invitation that can't be read opens the window without moving to a day (decided 2026-12-11).
    pub fn find_day(&self, key: Option<&str>) -> Option<Date> {
        // One that isn't there opens the window quietly, as in C#; one that can't be read says so (decided
        // 2026-12-11: "an invitation whose event can't be read shows the existing "Invitation not found" notice and
        // opens the window without moving to a day").
        let e = match self.load_event(&key.and_then(event_key)?) {
            Ok(e) => e?,
            Err(Unreadable) => {
                self.not_found();
                return None;
            }
        };
        let now = crate::now(&*self.services.platform);
        let start = match self.first_ahead(&e, &now) {
            Ok(first) => first.map_or(e.start, |(start, _)| start),
            Err(error) => {
                warn!(%error, "Couldn't read the invitation's repeat rule");
                self.not_found();
                return None;
            }
        };
        Some(match &start {
            EventTime::Day(day) => *day,
            EventTime::At { moment, .. } => self
                .services
                .platform
                .local_zone()
                .to_datetime(moment.timestamp())
                .date(),
        })
    }

    fn load(&self, now: &ZonedDateTime) -> Result<Loaded, String> {
        let store = &self.services.store;
        let accounts = store.accounts().map_err(|e| e.to_string())?;
        let synced = accounts
            .iter()
            .filter(|a| a.last_synced_utc.is_some() && a.state == AccountState::Ok)
            .map(|a| a.id.clone())
            .collect();
        let calendars = store.calendars(None).map_err(|e| e.to_string())?;
        let own: HashSet<(&str, &str)> = calendars
            .iter()
            .filter(|c| c.is_primary && c.is_visible)
            .map(|c| (c.account_id.as_str(), c.id.as_str()))
            .collect();
        let hidden = calendars
            .iter()
            .filter(|c| c.is_primary && !c.is_visible)
            .map(|c| format!("{}|{}|", c.account_id, c.id))
            .collect();

        let mut events = Vec::new();
        for stored in store
            .events(now.timestamp(), year_later(now))
            .map_err(|e| e.to_string())?
        {
            let key = &stored.key;
            let Some(provider) = self.services.provider(&stored.provider_id) else {
                continue;
            };
            if !own.contains(&(key.account_id.as_str(), key.calendar_id.as_str())) {
                continue;
            }
            match provider.parse_event(&key.account_id, &key.calendar_id, &stored.payload) {
                Ok(event) => events.push(event),
                Err(error) => {
                    warn!(event = %key.event_id, %error, "Skipping unreadable cached event")
                }
            }
        }
        Ok(Loaded {
            events,
            synced,
            hidden,
        })
    }

    /// One cached event; `None` when it isn't there or its provider isn't known; [`Unreadable`] when the cache or the
    /// event can't be read (where C# throws: fixed by decision).
    fn load_event(&self, key: &EventKey) -> Result<Option<CalendarEvent>, Unreadable> {
        let stored = match self.services.store.event(key) {
            Ok(Some(stored)) => stored,
            Ok(None) => return Ok(None),
            Err(error) => {
                warn!(%error, "Couldn't read the invitation from the cache");
                return Err(Unreadable);
            }
        };
        let Some(provider) = self.services.provider(&stored.provider_id) else {
            return Ok(None);
        };
        match provider.parse_event(&key.account_id, &key.calendar_id, &stored.payload) {
            Ok(event) => Ok(Some(event)),
            Err(error) => {
                warn!(event = %key.event_id, %error, "The invitation can't be read");
                Err(Unreadable)
            }
        }
    }

    fn not_found(&self) {
        self.notice(
            "Invitation not found",
            "It may have been cancelled or moved. Open Dayflower to see your calendar.",
        );
    }

    /// "Friday, 13 November · 10:00 – 11:00", with " (repeats)" for a series at its next occurrence.
    fn when(&self, e: &CalendarEvent, now: &ZonedDateTime) -> Result<String, String> {
        let (start, end) = self
            .first_ahead(e, now)
            .map_err(|e| e.to_string())?
            .unwrap_or_else(|| (e.start.clone(), e.end.clone()));
        let zone = self.services.platform.local_zone();
        let today = crate::clock(&*self.services.platform).date();
        let text = match (&start, &end) {
            (EventTime::Day(day), _) => {
                format!("{} · All day", self.culture.long_date(*day, today))
            }
            (EventTime::At { moment, .. }, _) => {
                let local = zone.to_datetime(moment.timestamp());
                let end_local = end
                    .moment()
                    .map_or(local, |m| zone.to_datetime(m.timestamp()));
                format!(
                    "{} · {}",
                    self.culture.long_date(local.date(), today),
                    self.culture.time_range(local, end_local)
                )
            }
        };
        Ok(if e.is_series() {
            format!("{text} (repeats)")
        } else {
            text
        })
    }

    /// For a series, its first occurrence in the year from `now`, if any.
    fn first_ahead(
        &self,
        e: &CalendarEvent,
        now: &ZonedDateTime,
    ) -> Result<Option<(EventTime, EventTime)>, dayflower_core::recurrence::RecurrenceError> {
        if !e.is_series() {
            return Ok(None);
        }
        Ok(expand(e, now.timestamp(), year_later(now))?
            .into_iter()
            .next()
            .map(|o| (o.start, o.end)))
    }

    fn notice(&self, title: &str, text: &str) {
        if let Err(reason) = self.notifier.show_notice(title, text) {
            warn!(%reason, "Showing a notice failed");
        }
    }
}

/// The cache or a cached invitation that can't be read, where C# throws.
struct Unreadable;

/// "account|calendar|id" split as C#'s `Split('|', 3)` with exactly three parts.
fn event_key(key: &str) -> Option<EventKey> {
    let mut parts = key.splitn(3, '|');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(account), Some(calendar), Some(id)) => Some(EventKey::new(account, calendar, id)),
        _ => None,
    }
}

/// A year after `now`, as C#'s `DateTimeOffset.AddYears(1)`: on its clock in its own offset; jiff's last moment past
/// that (decided 2026-12-07).
fn year_later(now: &ZonedDateTime) -> Timestamp {
    now.datetime()
        .checked_add(1.year())
        .ok()
        .and_then(|clock| now.offset().to_timestamp(clock).ok())
        .unwrap_or(Timestamp::MAX)
}

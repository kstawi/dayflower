// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What the user can do to events, from start to finish: the questions to ask (which occurrences, whether to email
//! guests, a confirmation), the editor, the change itself, and telling the user if it didn't work. Ported from
//! `EventActions.cs`; the window shows the questions and the editor through [`Dialogs`].

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};

use dayflower_core::display::cities::invariant_order;
use dayflower_core::editing::{EditScope, EventEdit, Rsvp};
use dayflower_core::model::{
    AccountState, AttendeeResponse, CalendarAccess, CalendarEvent, CalendarRecord, EventKey,
    EventTime,
};
use dayflower_core::storage::StoreError;
use jiff::SignedDuration;
use jiff::civil::DateTime;
use tracing::{error, warn};

use crate::calendar_data::{CalendarItem, ItemCopy, Occurrence};
use crate::edits::{EditFailed, EventEditService};
use crate::settings::Settings;
use crate::{AppServices, Rgb, parse_color};

/// What a guest email is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GuestNotice {
    Invitation,
    Update,
    Cancellation,
}

/// The questions and messages of an edit, and the editor, as the window shows them (C#'s `EditPrompts` and
/// `EventEditor`). Each waits for the user's answer.
pub trait Dialogs: Send + Sync {
    /// Which occurrences of a repeating event a change is for ("This event", "This and following events", "All
    /// events", the first allowed one chosen to begin with); `None` when the user backs out.
    fn ask_scope(&self, title: &str, allow_this: bool, allow_following: bool) -> Option<EditScope>;

    /// Whether to email the guests; `None` when the user goes back.
    fn ask_notify(&self, notice: GuestNotice) -> Option<bool>;

    /// Whether the user confirms, with `confirm` on the button that does it (Cancel the default).
    fn confirm(&self, title: &str, text: &str, confirm: &str) -> bool;

    /// An answer to an invitation with a note for the organiser, starting from the current ones; `None` when
    /// cancelled. The note comes back trimmed.
    fn ask_rsvp_with_note(
        &self,
        current: Option<AttendeeResponse>,
        comment: Option<&str>,
    ) -> Option<Rsvp>;

    /// An error, with OK.
    fn show_error(&self, title: &str, text: &str);

    /// The event editor (step 7), set up for a new event or an existing one.
    fn open_editor(&self, setup: EditorSetup) -> Box<dyn EditorSession>;
}

/// The editor, open: shown again after a save failed, with what the user typed.
pub trait EditorSession {
    /// Shows the editor; what the user saved, or `None` when they closed it.
    fn show(&mut self) -> Option<EditorResult>;
}

/// A calendar events can be added to, with the account it belongs to (C#'s `EditorCalendar`; the editor's own
/// members come with the editor in step 7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorCalendar {
    pub calendar: CalendarRecord,
    pub account_email: String,
    pub color: Rgb,
}

impl EditorCalendar {
    /// "accountId|calendarId", as the settings name a calendar.
    fn setting(&self) -> String {
        format!("{}|{}", self.calendar.account_id, self.calendar.id)
    }
}

/// Where a new event starts out: its time on the PC's clock, and optionally a title and calendar from quick create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEventDraft {
    pub start: DateTime,
    pub end: DateTime,
    pub all_day: bool,
    pub title: Option<String>,
    pub calendar: Option<EditorCalendar>,
}

/// What the editor produced: the calendar, and the change (for a new event, everything set).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorResult {
    pub calendar: EditorCalendar,
    pub edit: EventEdit,
}

/// How the editor opens: for a new event, the calendars to choose from and the draft; for an existing one, its
/// calendar, the occurrence and, for a changed occurrence, its series' repeat rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorSetup {
    pub calendars: Vec<EditorCalendar>,
    pub existing: Option<Occurrence>,
    pub calendar: Option<EditorCalendar>,
    pub draft: Option<NewEventDraft>,
    pub series_recurrence: Option<Vec<String>>,
}

/// Counts a change as ended when dropped. A panic in `on_working` is logged here, not let through (it could be one
/// during an unwind, which would end the app).
struct Saved<'a>(&'a EventActions);

impl Drop for Saved<'_> {
    fn drop(&mut self) {
        if let Err(panic) = catch_unwind(AssertUnwindSafe(|| self.0.working(false))) {
            error!(
                panic = crate::sync::message(panic.as_ref()),
                "The saving bar's callback panicked"
            );
        }
    }
}

/// C#'s `EventActions`.
pub struct EventActions {
    services: Arc<AppServices>,
    edits: Arc<EventEditService>,
    settings: Arc<Settings>,
    dialogs: Arc<dyn Dialogs>,
    on_working: Box<dyn Fn(bool) + Send + Sync>,
    /// Changes going to the provider. Its lock is held while `on_working` is told, so the bar can't go out while
    /// another change starts.
    working: Mutex<usize>,
}

impl EventActions {
    /// `on_working` is told when a change starts going to the provider and when the last one finishes (C#'s
    /// `WorkingChanged`, the saving bar). It's called under a lock, so it must not call back into these actions.
    pub fn new(
        services: Arc<AppServices>,
        edits: Arc<EventEditService>,
        settings: Arc<Settings>,
        dialogs: Arc<dyn Dialogs>,
        on_working: impl Fn(bool) + Send + Sync + 'static,
    ) -> Self {
        Self {
            services,
            edits,
            settings,
            dialogs,
            on_working: Box::new(on_working),
            working: Mutex::new(0),
        }
    }

    /// Whether changes can be made: the details grey out Edit, Delete and Reply when not.
    pub fn is_online(&self) -> bool {
        self.services.platform.is_online()
    }

    /// Calendars new events can go to: visible ones the user can write to, in side-pane order.
    ///
    /// # Errors
    ///
    /// The cache failing, as C# throws.
    pub fn writable_calendars(&self) -> Result<Vec<EditorCalendar>, StoreError> {
        Ok(self
            .calendars()?
            .into_iter()
            .filter(|c| c.calendar.access >= CalendarAccess::Writer && c.calendar.is_visible)
            .collect())
    }

    /// The calendar to suggest for a new event: the one chosen in Settings, else the last one used, else the first
    /// account's main calendar, else the first.
    pub fn default_calendar(&self, calendars: &[EditorCalendar]) -> Option<EditorCalendar> {
        let settings = self.settings.get();
        let named = |name: &Option<String>| calendars.iter().find(|c| Some(c.setting()) == *name);
        named(&settings.default_calendar)
            .or_else(|| named(&settings.last_calendar))
            .or_else(|| calendars.iter().find(|c| c.calendar.is_primary))
            .or_else(|| calendars.first())
            .cloned()
    }

    /// Opens the editor for a new event, starting from `draft` or the next whole hour; saves it if the user does.
    ///
    /// # Errors
    ///
    /// The cache failing, as C# throws.
    pub fn new_event(&self, draft: Option<NewEventDraft>) -> Result<(), StoreError> {
        if !self.ensure_online() {
            return Ok(());
        }
        let calendars = self.writable_calendars()?;
        if calendars.is_empty() {
            self.dialogs.show_error(
                "No calendar to add to",
                "None of your visible calendars lets you add events.",
            );
            return Ok(());
        }

        let mut draft = draft.unwrap_or_else(|| {
            let now = crate::clock(&*self.services.platform);
            let hour = now.date().to_datetime(jiff::civil::Time::midnight());
            let at = |hours: i8| {
                hour.saturating_add(SignedDuration::from_hours(i64::from(now.hour() + hours)))
            };
            NewEventDraft {
                start: at(1),
                end: at(2),
                all_day: false,
                title: None,
                calendar: None,
            }
        });
        if draft.calendar.is_none() {
            draft.calendar = self.default_calendar(&calendars);
        }
        let mut editor = self.dialogs.open_editor(EditorSetup {
            calendars,
            existing: None,
            calendar: None,
            draft: Some(draft),
            series_recurrence: None,
        });
        while let Some(result) = editor.show() {
            if self.create(&result.calendar, &result.edit) {
                break;
            }
        }
        Ok(())
    }

    /// Saves a new event as it is (from quick create); whether it was saved. The calendar is remembered as the last
    /// one used before the provider has the event, as in C# (kept for parity, docs/RUST-PORT.md section 7).
    pub fn create(&self, calendar: &EditorCalendar, edit: &EventEdit) -> bool {
        let mut notify = false;
        if edit.guests.as_ref().is_some_and(|g| !g.is_empty()) {
            match self.dialogs.ask_notify(GuestNotice::Invitation) {
                Some(send) => notify = send,
                None => return false,
            }
        }

        if let Err(error) = self
            .settings
            .change(|s| s.last_calendar = Some(calendar.setting()))
        {
            // C# lets this error through, and nothing is created; logged instead (an accepted difference,
            // 2026-12-11).
            warn!(%error, "Couldn't save the settings");
        }
        self.run(|| {
            self.edits.create(
                &calendar.calendar.account_id,
                &calendar.calendar.id,
                edit,
                notify,
            )
        })
    }

    /// Opens the editor for an event; saves what changed.
    ///
    /// # Errors
    ///
    /// The cache failing, as C# throws.
    pub fn edit(&self, item: &CalendarItem) -> Result<(), StoreError> {
        let Some(copy) = item.editable_copy() else {
            return Ok(());
        };
        if !self.ensure_online() {
            return Ok(());
        }
        let key = &copy.occurrence.event.key;
        let Some(calendar) = self
            .calendars()?
            .into_iter()
            .find(|c| c.calendar.account_id == key.account_id && c.calendar.id == key.calendar_id)
        else {
            return Ok(());
        };

        let event = &copy.occurrence.event;
        let series_recurrence = match (&event.recurring_event_id, event.is_occurrence_override()) {
            (Some(series), true) => self
                .load_event(&EventKey::new(&key.account_id, &key.calendar_id, series))
                .map(|e| e.recurrence),
            _ => None,
        };
        let mut editor = self.dialogs.open_editor(EditorSetup {
            calendars: vec![calendar.clone()],
            existing: Some(copy.occurrence.clone()),
            calendar: Some(calendar),
            draft: None,
            series_recurrence,
        });
        while let Some(result) = editor.show() {
            if result.edit.is_empty() || self.update(copy, &result.edit) {
                break;
            }
        }
        Ok(())
    }

    /// Moves or resizes an event to new times on the PC's clock (dragging); whether it was saved, so a failed drag
    /// snaps back. A timed event keeps its own time zone, or gets the PC's.
    pub fn move_event(&self, item: &CalendarItem, start: DateTime, end: DateTime) -> bool {
        let Some(copy) = item.editable_copy() else {
            return false;
        };
        if !self.ensure_online() {
            return false;
        }

        let edit = if copy.occurrence.start.is_all_day() {
            EventEdit {
                start: Some(EventTime::all_day(start.date())),
                end: Some(EventTime::all_day(end.date())),
                ..EventEdit::default()
            }
        } else {
            let platform = &*self.services.platform;
            let zone = copy
                .occurrence
                .event
                .start
                .zone()
                .map_or_else(|| platform.local_zone_id(), str::to_owned);
            let (Some(start), Some(end)) =
                (platform.local_moment(start), platform.local_moment(end))
            else {
                // Past jiff's last moment, where the Rust app's dates end (decided 2026-12-07); C# saves it there.
                warn!("A time past the last date there is; the event stays where it was");
                return false;
            };
            EventEdit {
                start: Some(EventTime::at(start, Some(&zone))),
                end: Some(EventTime::at(end, Some(&zone))),
                ..EventEdit::default()
            }
        };
        self.update(copy, &edit)
    }

    /// Deletes the event, or for someone else's invitation declines it (which hides it).
    pub fn delete(&self, item: &CalendarItem) {
        if !self.ensure_online() {
            return;
        }

        if let Some(copy) = item.deletable_copy() {
            let target = copy.occurrence.target();
            let mut scope = EditScope::ThisEvent;
            let mut asked = false;
            if target.is_repeating() {
                match self.dialogs.ask_scope("Delete repeating event", true, true) {
                    Some(chosen) => scope = chosen,
                    None => return,
                }
                asked = true;
            }

            let mut notify = false;
            if copy.occurrence.event.other_guests().next().is_some() {
                match self.dialogs.ask_notify(GuestNotice::Cancellation) {
                    Some(send) => notify = send,
                    None => return,
                }
                asked = true;
            }

            if !asked
                && !self.dialogs.confirm(
                    "Delete event?",
                    &format!(
                        "“{}” will be deleted from {}.",
                        item.title(),
                        item.copies()[0].calendar_name
                    ),
                    "Delete",
                )
            {
                return;
            }
            self.run(|| self.edits.delete(&target, scope, notify));
        } else if item.respondable_copy().is_some() {
            self.respond(item, AttendeeResponse::Declined, None);
        }
    }

    /// Answers an invitation, asking first which occurrences for a repeating one. An existing note is kept unless
    /// `comment` gives a new one.
    pub fn respond(
        &self,
        item: &CalendarItem,
        response: AttendeeResponse,
        comment: Option<String>,
    ) {
        let Some(copy) = item.respondable_copy() else {
            return;
        };
        if !self.ensure_online() {
            return;
        }

        let target = copy.occurrence.target();
        let mut scope = EditScope::ThisEvent;
        if target.is_repeating() {
            match self
                .dialogs
                .ask_scope("Reply to repeating event", true, false)
            {
                Some(chosen) => scope = chosen,
                None => return,
            }
        }
        let rsvp = Rsvp {
            response,
            comment: comment.or_else(|| {
                copy.occurrence
                    .event
                    .self_attendee()
                    .and_then(|a| a.comment.clone())
            }),
        };
        self.run(|| self.edits.respond(&target, &rsvp, scope));
    }

    /// Answers an invitation with a note for the organiser.
    pub fn respond_with_note(&self, item: &CalendarItem) {
        let Some(copy) = item.respondable_copy() else {
            return;
        };
        if !self.ensure_online() {
            return;
        }
        let me = copy.occurrence.event.self_attendee();
        if let Some(rsvp) = self.dialogs.ask_rsvp_with_note(
            me.map(|a| a.response),
            me.and_then(|a| a.comment.as_deref()),
        ) {
            self.respond(item, rsvp.response, Some(rsvp.comment.unwrap_or_default()));
        }
    }

    fn update(&self, copy: &ItemCopy, edit: &EventEdit) -> bool {
        let target = copy.occurrence.target();
        let mut scope = EditScope::ThisEvent;
        if target.is_repeating() {
            // A new repeat rule can't apply to one occurrence alone.
            match self
                .dialogs
                .ask_scope("Edit repeating event", edit.recurrence.is_none(), true)
            {
                Some(chosen) => scope = chosen,
                None => return false,
            }
        }

        let mut notify = false;
        let had_guests = copy.occurrence.event.other_guests().next().is_some();
        let has_guests = edit.guests.as_ref().map_or(had_guests, |g| !g.is_empty());
        if (had_guests || has_guests) && edit.affects_guests() {
            let notice = if had_guests {
                GuestNotice::Update
            } else {
                GuestNotice::Invitation
            };
            match self.dialogs.ask_notify(notice) {
                Some(send) => notify = send,
                None => return false,
            }
        }
        self.run(|| self.edits.update(&target, edit, scope, notify))
    }

    /// Runs a change, with the saving bar up meanwhile; shows the error if it fails. The bar comes down however the
    /// change ends, a panic included, as C# counts down in `finally`.
    fn run(&self, change: impl FnOnce() -> Result<(), EditFailed>) -> bool {
        self.working(true);
        let _saved = Saved(self);
        let result = change();
        if let Err(failed) = &result {
            self.dialogs.show_error(&failed.title, &failed.message);
        }
        result.is_ok()
    }

    /// Counts a change starting or ending, telling `on_working` when the first starts and the last ends.
    fn working(&self, starting: bool) {
        let mut working = self.working.lock().unwrap_or_else(PoisonError::into_inner);
        if starting {
            *working += 1;
            if *working == 1 {
                (self.on_working)(true);
            }
        } else {
            *working -= 1;
            if *working == 0 {
                (self.on_working)(false);
            }
        }
    }

    fn ensure_online(&self) -> bool {
        if self.is_online() {
            return true;
        }
        let offline = EditFailed::offline();
        self.dialogs.show_error(&offline.title, &offline.message);
        false
    }

    /// The calendars of signed-in accounts, in account order, each account's main calendar first, then by name.
    fn calendars(&self) -> Result<Vec<EditorCalendar>, StoreError> {
        let store = &self.services.store;
        let accounts = store.accounts()?;
        let calendars = store.calendars(None)?;
        let mut result = Vec::new();
        for account in accounts.iter().filter(|a| a.state == AccountState::Ok) {
            let mut own: Vec<&CalendarRecord> = calendars
                .iter()
                .filter(|c| c.account_id == account.id)
                .collect();
            // Stable, as LINQ's OrderByDescending().ThenBy() is. Names in the fixed order decided for city search on
            // 2026-12-07, where C# compares them in the user's culture (an accepted difference, 2026-12-11).
            own.sort_by(|a, b| {
                b.is_primary
                    .cmp(&a.is_primary)
                    .then_with(|| invariant_order(&a.name, &b.name))
            });
            result.extend(own.into_iter().map(|c| EditorCalendar {
                calendar: c.clone(),
                account_email: account.email.clone(),
                color: parse_color(c.background_color.as_deref()),
            }));
        }
        Ok(result)
    }

    fn load_event(&self, key: &EventKey) -> Option<CalendarEvent> {
        let parsed = self
            .services
            .store
            .event(key)
            .map_err(|e| e.to_string())
            .and_then(|stored| {
                let Some(stored) = stored else {
                    return Ok(None);
                };
                let Some(provider) = self.services.provider(&stored.provider_id) else {
                    return Ok(None);
                };
                provider
                    .parse_event(&key.account_id, &key.calendar_id, &stored.payload)
                    .map(Some)
                    .map_err(|e| e.to_string())
            });
        parsed.unwrap_or_else(|error| {
            warn!(series = %key.event_id, %error, "Couldn't read the series");
            None
        })
    }
}

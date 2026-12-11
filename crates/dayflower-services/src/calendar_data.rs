// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What the calendar views show, read from the cache: visible calendars only, repeating events expanded, declined
//! invitations hidden (unless shown on purpose), and copies of one meeting on several accounts merged. Also searches
//! the whole cache. Ported from `CalendarDataService.cs`, `CalendarItem.cs` and `JoinService.cs`.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};

use dayflower_core::display::duplicate_merger::{self, MergedOccurrence};
use dayflower_core::display::{DayOutOfRange, LocalSpan};
use dayflower_core::editing::EventTarget;
use dayflower_core::meetings::{self, MeetingLink, MeetingProvider};
use dayflower_core::model::{
    AttendeeResponse, CalendarAccess, CalendarEvent, CalendarRecord, EventTime,
};
use dayflower_core::recurrence::{EventOccurrence, resolve};
use dayflower_core::search::{self, EventSearchIndex, FindError, InvalidUnicode};
use dayflower_core::storage::{StoreError, StoredEvent};
use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};
use tracing::{error, info, warn};

use crate::platform::Platform;
use crate::{AppServices, Rgb, parse_color};

/// One occurrence of an event, owned, so it outlives the load it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Occurrence {
    /// The event the details come from: the one-off event, the series, or the changed occurrence.
    pub event: CalendarEvent,
    pub start: EventTime,
    pub end: EventTime,
    /// For occurrences of a series, when the occurrence was scheduled by the rule.
    pub original_start: Option<EventTime>,
}

impl Occurrence {
    fn of(o: &EventOccurrence<'_>) -> Self {
        Self {
            event: o.event.clone(),
            start: o.start.clone(),
            end: o.end.clone(),
            original_start: o.original_start.clone(),
        }
    }

    /// What a change to this occurrence is aimed at, as C#'s `EventActions.Target`.
    pub fn target(&self) -> EventTarget {
        EventTarget {
            event: self.event.clone(),
            original_start: self.original_start.clone(),
            occurrence_start: self.start.clone(),
            occurrence_end: self.end.clone(),
        }
    }
}

/// One copy of a meeting: the occurrence, which calendar of which account it's on, and how the user answered there
/// (C#'s `CalendarCopy` with its occurrence).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemCopy {
    pub occurrence: Occurrence,
    pub calendar_name: String,
    /// The account's address, or empty when the account isn't known.
    pub account_email: String,
    pub color: Rgb,
    pub response: Option<AttendeeResponse>,
    pub access: CalendarAccess,
    pub is_primary: bool,
}

/// Something to draw in a calendar view: one (possibly merged) occurrence, in the viewer's local time. C#'s
/// `CalendarItem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarItem {
    /// Every copy, the one the details come from first. Never empty, so only the services make items.
    copies: Vec<ItemCopy>,
    pub span: LocalSpan,
    /// The first copy's colour.
    pub color: Rgb,
    /// The video meeting to join, from whichever copy has one (normally all of them).
    pub meeting: Option<MeetingLink>,
}

impl CalendarItem {
    /// Every copy, the one the details come from first.
    pub fn copies(&self) -> &[ItemCopy] {
        &self.copies
    }

    /// The event the details come from.
    pub fn event(&self) -> &CalendarEvent {
        &self.copies[0].occurrence.event
    }

    pub fn title(&self) -> String {
        title(self.event().summary.as_deref())
    }

    pub fn my_response(&self) -> Option<AttendeeResponse> {
        self.event().self_attendee().map(|a| a.response)
    }

    /// An occurrence of a repeating event (unchanged or changed).
    pub fn is_repeating(&self) -> bool {
        self.event().is_series() || self.event().is_occurrence_override()
    }

    /// The user's accounts this meeting is on, the primary copy's first; each can join as itself.
    pub fn accounts(&self) -> Vec<&str> {
        let mut accounts: Vec<&str> = Vec::new();
        for copy in &self.copies {
            let email = copy.account_email.as_str();
            if !email.is_empty() && !accounts.contains(&email) {
                accounts.push(email);
            }
        }
        accounts
    }

    /// The copy changes go to: the first the user may edit (normally the organiser's), or `None` if none.
    pub fn editable_copy(&self) -> Option<&ItemCopy> {
        self.copies
            .iter()
            .find(|c| c.occurrence.event.can_edit(c.access))
    }

    /// The copy the user may delete outright, or `None` (an invitation is declined instead).
    pub fn deletable_copy(&self) -> Option<&ItemCopy> {
        self.copies
            .iter()
            .find(|c| c.occurrence.event.can_delete(c.access))
    }

    /// The copy whose invitation the user can answer, or `None`. Only the main calendar of an account is the user's
    /// own: on a colleague's shared calendar Google marks the colleague as "self".
    pub fn respondable_copy(&self) -> Option<&ItemCopy> {
        self.copies
            .iter()
            .find(|c| c.is_primary && c.occurrence.event.can_respond())
    }

    /// Whether Join shows on the event in the time grid: from `lead` before the start until the end, on the PC's
    /// clock.
    pub fn is_joinable(&self, now: DateTime, lead: SignedDuration) -> bool {
        self.meeting.is_some() && now >= self.span.start.saturating_sub(lead) && now < self.span.end
    }

    /// Opens the meeting in the browser, as `account_email` for Google Meet (the primary copy's account when `None`).
    /// Failures are only logged, as C#'s `JoinService` does.
    pub fn join(&self, platform: &dyn Platform, account_email: Option<&str>) {
        let Some(meeting) = &self.meeting else {
            return;
        };
        let account = account_email.or_else(|| self.accounts().first().copied());
        info!(
            provider = ?meeting.provider,
            event = %self.event().key.event_id,
            account = account.filter(|_| meeting.provider == MeetingProvider::GoogleMeet),
            "Joining"
        );
        let opened = meeting
            .for_account(account)
            .map_err(|e| e.to_string())
            .and_then(|uri| platform.open_in_browser(uri.as_str()));
        if let Err(error) = opened {
            error!(%error, "Couldn't open the meeting link");
        }
    }
}

/// An event's title as C# shows it: trimmed, or "(No title)".
pub(crate) fn title(summary: Option<&str>) -> String {
    match summary.map(str::trim) {
        Some(text) if !text.is_empty() => text.to_owned(),
        _ => "(No title)".to_owned(),
    }
}

/// Why loading or searching failed, where C# throws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataError {
    Store(StoreError),
    /// An all-day event on 31 December 9999, which has no day after it.
    Span(DayOutOfRange),
    /// The search text or an event's text holds U+FFFE.
    Search(InvalidUnicode),
    /// A search found an event of a calendar that isn't in the cache any more (C#'s `KeyNotFoundException`): the
    /// index is older than the calendars.
    MissingCalendar(String),
    /// A search past the last moment Dayflower handles.
    OutOfRange(String),
}

impl fmt::Display for DataError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(e) => e.fmt(f),
            Self::Span(e) => e.fmt(f),
            Self::Search(e) => e.fmt(f),
            Self::MissingCalendar(id) => write!(f, "The calendar {id} isn't in the cache."),
            Self::OutOfRange(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for DataError {}

impl From<StoreError> for DataError {
    fn from(e: StoreError) -> Self {
        Self::Store(e)
    }
}

/// The accounts' order and addresses, and the calendars, read once per load.
pub(crate) struct Context {
    account_order: HashMap<String, i32>,
    emails: HashMap<String, String>,
    calendars: HashMap<(String, String), CalendarRecord>,
}

/// The events of one load, parsed, and what's needed to turn them into items.
pub(crate) struct Loaded {
    services: Arc<AppServices>,
    events: Vec<CalendarEvent>,
    context: Context,
    from: Timestamp,
    to: Timestamp,
    first: Date,
    after_last: Date,
    zone: TimeZone,
}

/// Reads the calendar views' items from the cache, and searches it. C#'s `CalendarDataService`.
pub struct CalendarData {
    services: Arc<AppServices>,
    show_declined: Box<dyn Fn() -> bool + Send + Sync>,
    index: Mutex<Option<Arc<EventSearchIndex>>>,
}

impl CalendarData {
    /// `show_declined` says whether declined invitations are shown (struck through) rather than hidden; the main
    /// window passes the setting, the reminders never show them.
    pub fn new(
        services: Arc<AppServices>,
        show_declined: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        Self {
            services,
            show_declined: Box::new(show_declined),
            index: Mutex::new(None),
        }
    }

    /// Items from `first` up to `after_last`, on the PC's clock.
    ///
    /// # Errors
    ///
    /// [`DataError`] where C# throws: the cache failing, or an all-day event on 31 December 9999.
    pub fn load(&self, first: Date, after_last: Date) -> Result<Vec<CalendarItem>, DataError> {
        let loaded = self.read(first, after_last)?;
        Ok(loaded
            .merged((self.show_declined)())?
            .iter()
            .map(|(m, span)| loaded.item(m, *span))
            .collect())
    }

    /// Reads and parses the cached events for `first` up to `after_last`.
    pub(crate) fn read(&self, first: Date, after_last: Date) -> Result<Loaded, DataError> {
        let zone = self.services.platform.local_zone();
        let platform = &*self.services.platform;
        let from = crate::day_start(platform, first);
        let to = crate::day_start(platform, after_last);
        let context = self.context()?;
        let events = self.parse(self.services.store.events(from, to)?, &context);
        Ok(Loaded {
            services: self.services.clone(),
            events,
            context,
            from,
            to,
            first,
            after_last,
            zone,
        })
    }

    /// Events matching `query` across all visible calendars, upcoming first (soonest first), then past ones (latest
    /// first). The first search reads the whole cache; later ones reuse it until [`Self::invalidate_search`].
    ///
    /// # Errors
    ///
    /// [`DataError`] where C# throws.
    pub fn search(&self, query: &str) -> Result<Vec<CalendarItem>, DataError> {
        let context = self.context()?;
        let index = {
            let mut index = self.index.lock().unwrap_or_else(PoisonError::into_inner);
            match &*index {
                Some(built) => built.clone(),
                None => {
                    let to = jiff::civil::date(2200, 1, 1)
                        .at(0, 0, 0, 0)
                        .to_zoned_datetime(TimeZone::UTC)
                        .map_err(|e| DataError::OutOfRange(e.to_string()))?
                        .timestamp();
                    let all = self.services.store.events(Timestamp::UNIX_EPOCH, to)?;
                    let built = Arc::new(
                        EventSearchIndex::new(&self.parse(all, &context))
                            .map_err(DataError::Search)?,
                    );
                    *index = Some(built.clone());
                    built
                }
            }
        };

        let now = crate::now(&*self.services.platform);
        let found = index
            .find(query, &now, search::DEFAULT_LIMIT)
            .map_err(|e| match e {
                FindError::InvalidUnicode => DataError::Search(InvalidUnicode),
                other => DataError::OutOfRange(other.to_string()),
            })?;
        let zone = self.services.platform.local_zone();
        let mut items = Vec::new();
        for (merged, span) in merge(found, &context, &zone, (self.show_declined)())? {
            items.push(checked_item(&merged, span, &context, &self.services)?);
        }

        // Merging duplicates loses the order, so it's put back: upcoming soonest first, then past latest first.
        let now_local = zone.to_datetime(now.timestamp());
        let (mut upcoming, mut past): (Vec<_>, Vec<_>) =
            items.into_iter().partition(|i| i.span.end > now_local);
        upcoming.sort_by_key(|i| i.span.start);
        past.sort_by_key(|i| std::cmp::Reverse(i.span.start));
        upcoming.extend(past);
        Ok(upcoming)
    }

    /// Drops the search index after the cache or the visible calendars change.
    pub fn invalidate_search(&self) {
        *self.index.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    fn context(&self) -> Result<Context, DataError> {
        let accounts = self.services.store.accounts()?;
        let calendars = self.services.store.calendars(None)?;
        Ok(Context {
            account_order: accounts
                .iter()
                .enumerate()
                .map(|(i, a)| (a.id.clone(), i32::try_from(i).unwrap_or(i32::MAX)))
                .collect(),
            emails: accounts
                .iter()
                .map(|a| (a.id.clone(), a.email.clone()))
                .collect(),
            calendars: calendars
                .into_iter()
                .map(|c| ((c.account_id.clone(), c.id.clone()), c))
                .collect(),
        })
    }

    /// The cached events of visible calendars, parsed; unreadable ones are skipped.
    fn parse(&self, stored: Vec<StoredEvent>, context: &Context) -> Vec<CalendarEvent> {
        let mut events = Vec::new();
        for e in stored {
            let key = (e.key.account_id.clone(), e.key.calendar_id.clone());
            let Some(provider) = context
                .calendars
                .get(&key)
                .filter(|c| c.is_visible)
                .and(self.services.provider(&e.provider_id))
            else {
                continue;
            };
            match provider.parse_event(&e.key.account_id, &e.key.calendar_id, &e.payload) {
                Ok(event) => events.push(event),
                Err(error) => {
                    warn!(event = %e.key.event_id, %error, "Skipping unreadable cached event");
                }
            }
        }
        events
    }
}

impl Loaded {
    /// The occurrences of the load, declined ones left out unless `show_declined`, merged, with their spans, those
    /// overlapping the days asked for.
    pub(crate) fn merged(
        &self,
        show_declined: bool,
    ) -> Result<Vec<(MergedOccurrence<'_>, LocalSpan)>, DataError> {
        let occurrences = resolve(&self.events, self.from, self.to, |e, error| {
            warn!(event = %e.key.event_id, %error, "Skipping event: its repeat rule can't be read");
        });
        Ok(
            merge(occurrences, &self.context, &self.zone, show_declined)?
                .into_iter()
                .filter(|(_, span)| span.overlaps_days(self.first, self.after_last))
                .collect(),
        )
    }

    /// The owned item of one merged occurrence.
    pub(crate) fn item(&self, merged: &MergedOccurrence<'_>, span: LocalSpan) -> CalendarItem {
        // The calendars are there: `parse` kept only events of known calendars.
        item_of(merged, span, &self.context, &self.services)
    }
}

/// Declined occurrences left out unless `show_declined`, the rest merged, each with its span in `zone`.
fn merge<'e>(
    occurrences: Vec<EventOccurrence<'e>>,
    context: &Context,
    zone: &TimeZone,
    show_declined: bool,
) -> Result<Vec<(MergedOccurrence<'e>, LocalSpan)>, DataError> {
    let shown = occurrences.into_iter().filter(|o| {
        show_declined
            || o.event.self_attendee().map(|a| a.response) != Some(AttendeeResponse::Declined)
    });
    let merged = duplicate_merger::merge(shown, |id| {
        context.account_order.get(id).copied().unwrap_or(i32::MAX)
    });
    merged
        .into_iter()
        .map(|m| {
            let span = LocalSpan::of(&m.primary().start, &m.primary().end, zone)
                .map_err(DataError::Span)?;
            Ok((m, span))
        })
        .collect()
}

/// An item, failing where a copy's calendar isn't known (only a stale search index has such events).
fn checked_item(
    merged: &MergedOccurrence<'_>,
    span: LocalSpan,
    context: &Context,
    services: &AppServices,
) -> Result<CalendarItem, DataError> {
    for copy in merged.copies() {
        let key = &copy.event.key;
        if !context
            .calendars
            .contains_key(&(key.account_id.clone(), key.calendar_id.clone()))
        {
            return Err(DataError::MissingCalendar(key.calendar_id.clone()));
        }
    }
    Ok(item_of(merged, span, context, services))
}

/// The owned item; every copy's calendar is in `context`.
fn item_of(
    merged: &MergedOccurrence<'_>,
    span: LocalSpan,
    context: &Context,
    services: &AppServices,
) -> CalendarItem {
    let copies: Vec<ItemCopy> = merged
        .copies()
        .iter()
        .map(|c| {
            let key = &c.event.key;
            let calendar = &context.calendars[&(key.account_id.clone(), key.calendar_id.clone())];
            ItemCopy {
                occurrence: Occurrence::of(c),
                calendar_name: calendar.name.clone(),
                account_email: context
                    .emails
                    .get(&key.account_id)
                    .cloned()
                    .unwrap_or_default(),
                color: color_of(c.event, calendar, services),
                response: c.event.self_attendee().map(|a| a.response),
                access: calendar.access,
                is_primary: calendar.is_primary,
            }
        })
        .collect();
    CalendarItem {
        color: copies[0].color,
        meeting: merged.copies().iter().find_map(|c| meetings::find(c.event)),
        span,
        copies,
    }
}

/// The event's own colour if its provider knows it, otherwise its calendar's.
fn color_of(event: &CalendarEvent, calendar: &CalendarRecord, services: &AppServices) -> Rgb {
    let provider_id = calendar.account_id.split(':').next().unwrap_or_default();
    let own = event.color_id.as_deref().and_then(|id| {
        services
            .provider(provider_id)?
            .event_color(id)
            .map(str::to_owned)
    });
    parse_color(own.as_deref().or(calendar.background_color.as_deref()))
}

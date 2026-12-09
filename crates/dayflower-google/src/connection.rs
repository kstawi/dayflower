// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Google Calendar API access for one signed-in account: `GoogleCalendarConnection` in C#.

use std::sync::{Arc, LazyLock};

use dayflower_core::editing::series_shift::move_series;
use dayflower_core::editing::series_split::{continue_after, end_before, occurrences_before};
use dayflower_core::editing::{EditScope, EventEdit, EventTarget, Rsvp};
use dayflower_core::model::{AttendeeResponse, CalendarEvent, EventTime};
use dayflower_core::providers::{
    CalendarConnection, CalendarListChanges, CancellationToken, EventChange, EventChangeSet,
    EventUpdate, FreeBusy, ProviderError,
};
use dayflower_core::text::equals_ignoring_case;
use jiff::{SignedDuration, Timestamp};
use regex::Regex;
use tracing::warn;

use crate::api::{Api, Method, empty_answer};
use crate::json::{self, Node, Object, Unreadable, Value, copy};
use crate::mapping::{is_removed_calendar, map_calendar, map_event};
use crate::oauth::{OAuthClient, TokenSource, escape_data};
use crate::time::{parse_moment, utc_seconds};
use crate::writer;

pub(crate) struct GoogleCalendarConnection {
    pub(crate) account_id: String,
    pub(crate) api: Api,
    pub(crate) oauth: Arc<OAuthClient>,
    pub(crate) tokens: Arc<TokenSource>,
}

fn other(error: impl ToString) -> ProviderError {
    ProviderError::Other(error.to_string())
}

/// The page's items: its `items` when they're a list, none otherwise.
fn items<'v, 'a>(root: &'v Value<'a>) -> Result<&'v [Value<'a>], ProviderError> {
    match root.get("items").map_err(other)? {
        Some(items) if items.is_array() => items.items().map_err(other),
        _ => Ok(&[]),
    }
}

fn append_if_set(url: &mut String, name: &str, value: Option<&str>) {
    if let Some(value) = value {
        url.push('&');
        url.push_str(name);
        url.push('=');
        url.push_str(&escape_data(value));
    }
}

fn events_url(calendar_id: &str) -> String {
    format!("calendars/{}/events", escape_data(calendar_id))
}

fn event_url(calendar_id: &str, event_id: &str) -> String {
    format!("{}/{}", events_url(calendar_id), escape_data(event_id))
}

fn query(notify_guests: bool, conference: bool) -> String {
    format!(
        "?sendUpdates={}{}",
        if notify_guests { "all" } else { "none" },
        if conference {
            "&conferenceDataVersion=1"
        } else {
            ""
        }
    )
}

/// The writer's bodies, and core's series helpers, fail where C# throws; those are errors of the call.
fn failed(error: impl ToString) -> ProviderError {
    ProviderError::Other(error.to_string())
}

impl GoogleCalendarConnection {
    fn parse(text: &str) -> Result<Value<'_>, ProviderError> {
        json::parse(text).map_err(other)
    }

    fn get_event(
        &self,
        calendar_id: &str,
        event_id: &str,
        cancel: &CancellationToken,
    ) -> Result<String, ProviderError> {
        self.api.get(&event_url(calendar_id, event_id), cancel)
    }

    /// A cancelled one-off event or series means it's gone; a cancelled occurrence of a series is kept, because it's
    /// what removes that occurrence from the series.
    fn to_change(&self, item: &Value<'_>, calendar_id: &str) -> Result<EventChange, Unreadable> {
        let id = item
            .str("id")?
            .ok_or_else(|| Unreadable("Event without an ID.".to_owned()))?;
        let cancelled = item.str("status")?.as_deref() == Some("cancelled");
        let is_occurrence = item.str("recurringEventId")?.is_some();
        if cancelled && !is_occurrence {
            return Ok(EventChange {
                event_id: id,
                update: None,
            });
        }
        Ok(EventChange {
            event_id: id,
            update: Some(EventUpdate {
                event: map_event(item, &self.account_id, calendar_id)?,
                payload: item.raw.to_owned(),
            }),
        })
    }

    fn change_of(
        &self,
        text: Option<String>,
        calendar_id: &str,
    ) -> Result<EventChange, ProviderError> {
        let text = text.ok_or_else(empty_answer)?;
        self.to_change(&Self::parse(&text)?, calendar_id)
            .map_err(other)
    }

    fn map(&self, item: &Value<'_>, calendar_id: &str) -> Result<CalendarEvent, ProviderError> {
        map_event(item, &self.account_id, calendar_id).map_err(other)
    }

    /// Google's own list of events or occurrences at `url`, page after page, without cancelled ones (which may carry
    /// nothing but an ID, so they're skipped before mapping).
    fn expanded(
        &self,
        url: &str,
        calendar_id: &str,
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        let mut result = Vec::new();
        let mut page_token: Option<String> = None;
        loop {
            let mut page_url = url.to_owned();
            append_if_set(&mut page_url, "timeMin", Some(&utc_seconds(from)));
            append_if_set(&mut page_url, "timeMax", Some(&utc_seconds(to)));
            append_if_set(&mut page_url, "pageToken", page_token.as_deref());
            let text = self.api.get(&page_url, cancel)?;
            let page = Self::parse(&text)?;
            for item in items(&page)? {
                if item.str("status").map_err(other)?.as_deref() != Some("cancelled") {
                    result.push(self.map(item, calendar_id)?);
                }
            }
            page_token = page.str("nextPageToken").map_err(other)?;
            if page_token.is_none() {
                return Ok(result);
            }
        }
    }

    /// Ends a series before an occurrence: the PATCH of its shortened recurrence.
    fn truncate(
        &self,
        calendar_id: &str,
        series: &CalendarEvent,
        occurrence_start: &EventTime,
        notify_guests: bool,
        cancel: &CancellationToken,
    ) -> Result<Option<String>, ProviderError> {
        let lines = end_before(&series.recurrence, occurrence_start).map_err(failed)?;
        let body = Object::with([("recurrence", writer::lines(&lines))]);
        self.api.send(
            Method::Patch,
            &(event_url(calendar_id, &series.key.event_id) + &query(notify_guests, true)),
            Some(&body),
            cancel,
        )
    }
}

impl CalendarConnection for GoogleCalendarConnection {
    fn calendar_changes(
        &self,
        sync_token: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<CalendarListChanges, ProviderError> {
        let mut changed = Vec::new();
        let mut removed = Vec::new();
        let mut page_token: Option<String> = None;
        let mut next_sync_token = None;
        loop {
            let mut url = "users/me/calendarList?maxResults=250".to_owned();
            append_if_set(&mut url, "syncToken", sync_token);
            append_if_set(&mut url, "pageToken", page_token.as_deref());
            let text = self.api.get(&url, cancel)?;
            let page = Self::parse(&text)?;
            for entry in items(&page)? {
                if is_removed_calendar(entry).map_err(other)? {
                    // C# keeps a removed entry's ID even when there's none; Google always sends one.
                    removed.push(
                        entry
                            .str("id")
                            .map_err(other)?
                            .ok_or_else(|| other("A removed calendar without an ID."))?,
                    );
                } else {
                    changed.push(map_calendar(entry, &self.account_id).map_err(other)?);
                }
            }
            page_token = page.str("nextPageToken").map_err(other)?;
            next_sync_token = page
                .str("nextSyncToken")
                .map_err(other)?
                .or(next_sync_token);
            if page_token.is_none() {
                break;
            }
        }
        Ok(CalendarListChanges {
            is_full_sync: sync_token.is_none(),
            changed,
            removed_ids: removed,
            next_sync_token,
        })
    }

    fn event_changes(
        &self,
        calendar_id: &str,
        sync_token: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<EventChangeSet, ProviderError> {
        let mut changes = Vec::new();
        let mut page_token: Option<String> = None;
        let mut next_sync_token = None;
        loop {
            // singleEvents=false: series come back once, with their changed and cancelled occurrences.
            let mut url = format!(
                "{}?maxResults=2500&singleEvents=false",
                events_url(calendar_id)
            );
            append_if_set(&mut url, "syncToken", sync_token);
            append_if_set(&mut url, "pageToken", page_token.as_deref());
            let text = self.api.get(&url, cancel)?;
            let page = Self::parse(&text)?;
            for item in items(&page)? {
                match self.to_change(item, calendar_id) {
                    Ok(change) => changes.push(change),
                    Err(error) => {
                        // One unreadable event mustn't stop the calendar syncing; it stays as it was until Google
                        // sends it again. Naming it fails as C#'s log line does for an item that isn't an object.
                        let id = item.str("id").map_err(other)?;
                        warn!(event = id.as_deref(), %error, "skipping an event that couldn't be read");
                    }
                }
            }
            page_token = page.str("nextPageToken").map_err(other)?;
            next_sync_token = page
                .str("nextSyncToken")
                .map_err(other)?
                .or(next_sync_token);
            if page_token.is_none() {
                break;
            }
        }
        Ok(EventChangeSet {
            is_full_sync: sync_token.is_none(),
            changes,
            next_sync_token,
        })
    }

    fn occurrences(
        &self,
        calendar_id: &str,
        series_id: &str,
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        let url = format!(
            "{}/instances?maxResults=2500",
            event_url(calendar_id, series_id)
        );
        self.expanded(&url, calendar_id, from, to, cancel)
    }

    fn expanded_events(
        &self,
        calendar_id: &str,
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<CalendarEvent>, ProviderError> {
        let url = format!(
            "{}?maxResults=2500&singleEvents=true",
            events_url(calendar_id)
        );
        self.expanded(&url, calendar_id, from, to, cancel)
    }

    fn revoke(&self, cancel: &CancellationToken) -> Result<(), ProviderError> {
        self.tokens.check_configured()?;
        self.oauth.revoke(&self.tokens.refresh_token, cancel)
    }

    fn create_event(
        &self,
        calendar_id: &str,
        edit: &EventEdit,
        notify_guests: bool,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        let body = writer::build(edit, None).map_err(failed)?;
        let created = self.api.send(
            Method::Post,
            &(events_url(calendar_id) + &query(notify_guests, true)),
            Some(&body),
            cancel,
        )?;
        Ok(vec![self.change_of(created, calendar_id)?])
    }

    fn update_event(
        &self,
        target: &EventTarget,
        edit: &EventEdit,
        scope: EditScope,
        notify_guests: bool,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        let calendar_id = target.calendar_id();
        if !target.is_repeating() || scope == EditScope::ThisEvent {
            let id = target_id(target);
            let current = if edit.guests.is_some() || edit.meet == Some(true) {
                Some(self.get_event(calendar_id, &id, cancel)?)
            } else {
                None
            };
            let current = current.as_deref().map(Self::parse).transpose()?;
            let body = writer::build(edit, current.as_ref()).map_err(failed)?;
            let updated = self.api.send(
                Method::Patch,
                &(event_url(calendar_id, &id) + &query(notify_guests, true)),
                Some(&body),
                cancel,
            )?;
            return Ok(vec![self.change_of(updated, calendar_id)?]);
        }

        let series_id = target.series_id().unwrap_or_default();
        let series_text = self.get_event(calendar_id, series_id, cancel)?;
        let series_json = Self::parse(&series_text)?;
        let series = self.map(&series_json, calendar_id)?;
        let occurrence_start = target
            .original_start
            .as_ref()
            .unwrap_or(&target.occurrence_start);
        let is_first = series.start.occurrence_key() == occurrence_start.occurrence_key();

        if scope == EditScope::AllEvents || is_first {
            // Moving one occurrence with "all events" moves the whole series by as much.
            let mut edit = edit.clone();
            if let (Some(start), Some(end)) = (&edit.start, &edit.end) {
                let (start, end) =
                    move_series(&series, occurrence_start, start, end).map_err(failed)?;
                edit.start = Some(start);
                edit.end = Some(end);
            }
            let body = writer::build(&edit, Some(&series_json)).map_err(failed)?;
            let updated = self.api.send(
                Method::Patch,
                &(event_url(calendar_id, &series.key.event_id) + &query(notify_guests, true)),
                Some(&body),
                cancel,
            )?;
            return Ok(vec![self.change_of(updated, calendar_id)?]);
        }

        // This and following: the series ends before this occurrence and a new series continues from it. Without a
        // new time it continues from the occurrence's slot in the pattern (not from where a moved occurrence went),
        // and a repeating event needs a time zone, so it keeps the series' one.
        let (new_start, new_end) = match (&edit.start, &edit.end) {
            (Some(start), Some(end)) => (
                with_zone(start, series.start.zone()),
                with_zone(end, series.start.zone()),
            ),
            _ => slot(&series, occurrence_start).map_err(failed)?,
        };
        let recurrence = match &edit.recurrence {
            Some(recurrence) => recurrence.clone(),
            None => {
                let before = occurrences_before(&series, occurrence_start).map_err(failed)?;
                continue_after(&series.recurrence, before).map_err(failed)?
            }
        };
        let rest = EventEdit {
            recurrence: None,
            start: None,
            end: None,
            ..edit.clone()
        };
        let continuation =
            writer::continuation_of(&series_json, &new_start, &new_end, &recurrence, &rest)
                .map_err(failed)?;

        // The new series comes first, so a failure in between can at worst double the occurrences, never lose them.
        let created_text = self
            .api
            .send(
                Method::Post,
                &(events_url(calendar_id) + &query(notify_guests, true)),
                Some(&continuation),
                cancel,
            )?
            .ok_or_else(empty_answer)?;
        let created = Self::parse(&created_text)?;
        let created_id = created
            .str("id")
            .map_err(other)?
            .ok_or_else(|| other("Event without an ID."))?;

        let truncated = match self.truncate(
            calendar_id,
            &series,
            occurrence_start,
            notify_guests,
            cancel,
        ) {
            Ok(truncated) => truncated,
            Err(error) => {
                if matches!(
                    error,
                    ProviderError::SignInRequired(_)
                        | ProviderError::Refused {
                            status: 400..=499,
                            ..
                        }
                ) {
                    // Google refused, so the old series is as it was: take the new one away again, whatever happens
                    // to the edit meanwhile.
                    let undo = self.api.send(
                        Method::Delete,
                        &(event_url(calendar_id, &created_id) + &query(notify_guests, false)),
                        None,
                        &CancellationToken::new(),
                    );
                    if let Err(undo) = undo {
                        warn!(event = created_id, error = %undo, "couldn't remove the new series after Google refused to shorten the old one");
                    }
                } else {
                    // A server or network error may have shortened the old series anyway, so the new one stays:
                    // doubled, not lost.
                    warn!(
                        event = created_id,
                        series = series.key.event_id,
                        "kept the new series; the old one may not have been shortened"
                    );
                }
                return Err(error);
            }
        };
        Ok(vec![
            self.change_of(truncated, calendar_id)?,
            self.to_change(&created, calendar_id).map_err(other)?,
        ])
    }

    fn delete_event(
        &self,
        target: &EventTarget,
        scope: EditScope,
        notify_guests: bool,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        let calendar_id = target.calendar_id();
        if !target.is_repeating() || scope == EditScope::ThisEvent {
            let id = target_id(target);
            self.api.send(
                Method::Delete,
                &(event_url(calendar_id, &id) + &query(notify_guests, false)),
                None,
                cancel,
            )?;
            if !target.is_repeating() {
                return Ok(vec![EventChange {
                    event_id: id,
                    update: None,
                }]);
            }

            // A deleted occurrence becomes a cancelled exception, which is what hides it from the series. It's
            // written here as the next sync would bring it, rather than asked for (Google answers 410 for deleted
            // events).
            let original = target
                .original_start
                .as_ref()
                .unwrap_or(&target.occurrence_start);
            let cancelled = Object::with([
                ("id", Node::from(id.as_str())),
                ("status", Node::from("cancelled")),
                ("recurringEventId", Node::from(target.series_id())),
                ("originalStartTime", writer::time(original).into()),
            ]);
            let payload = cancelled.to_json().map_err(other)?;
            return Ok(vec![
                self.to_change(&Self::parse(&payload)?, calendar_id)
                    .map_err(other)?,
            ]);
        }

        let series_id = target.series_id().unwrap_or_default();
        let series_text = self.get_event(calendar_id, series_id, cancel)?;
        let series = self.map(&Self::parse(&series_text)?, calendar_id)?;
        let occurrence_start = target
            .original_start
            .as_ref()
            .unwrap_or(&target.occurrence_start);
        if scope == EditScope::AllEvents
            || series.start.occurrence_key() == occurrence_start.occurrence_key()
        {
            self.api.send(
                Method::Delete,
                &(event_url(calendar_id, &series.key.event_id) + &query(notify_guests, false)),
                None,
                cancel,
            )?;
            return Ok(vec![EventChange {
                event_id: series.key.event_id,
                update: None,
            }]);
        }

        let truncated = self.truncate(
            calendar_id,
            &series,
            occurrence_start,
            notify_guests,
            cancel,
        )?;
        Ok(vec![self.change_of(truncated, calendar_id)?])
    }

    fn respond(
        &self,
        target: &EventTarget,
        rsvp: &Rsvp,
        scope: EditScope,
        cancel: &CancellationToken,
    ) -> Result<Vec<EventChange>, ProviderError> {
        let calendar_id = target.calendar_id();
        let id = if target.is_repeating() && scope != EditScope::ThisEvent {
            target.series_id().unwrap_or_default().to_owned()
        } else {
            target_id(target)
        };

        // Google replaces the whole guest list on a patch, so send it back with only the user's own answer changed.
        let current_text = self.get_event(calendar_id, &id, cancel)?;
        let current = Self::parse(&current_text)?;
        let mut attendees = Vec::new();
        if let Some(list) = current.get("attendees").map_err(other)? {
            for a in list.items().map_err(other)? {
                let mut node = copy(a);
                if a.flag("self").map_err(other)? {
                    let object = match &mut node {
                        Node::Object(object) => object,
                        // C# changes the user's own entry, so a part it can't copy fails here.
                        Node::Invalid(error) => return Err(other(error.clone())),
                        _ => return Err(other("Unable to cast the attendee to an object.")),
                    };
                    object.set(
                        "responseStatus",
                        match rsvp.response {
                            AttendeeResponse::Accepted => "accepted",
                            AttendeeResponse::Declined => "declined",
                            AttendeeResponse::Tentative => "tentative",
                            AttendeeResponse::NeedsAction => "needsAction",
                        },
                    );
                    match rsvp.comment.as_deref().filter(|c| !c.is_empty()) {
                        Some(comment) => object.set("comment", comment),
                        None => object.remove("comment"),
                    }
                }
                attendees.push(node);
            }
        }

        let body = Object::with([("attendees", Node::Array(attendees))]);
        body.check().map_err(other)?;
        let updated = self.api.send(
            Method::Patch,
            &(event_url(calendar_id, &id) + "?sendUpdates=all"),
            Some(&body),
            cancel,
        )?;
        Ok(vec![self.change_of(updated, calendar_id)?])
    }

    fn free_busy(
        &self,
        emails: &[String],
        from: Timestamp,
        to: Timestamp,
        cancel: &CancellationToken,
    ) -> Result<Vec<(String, FreeBusy)>, ProviderError> {
        let body = Object::with([
            ("timeMin", Node::from(utc_seconds(from))),
            ("timeMax", Node::from(utc_seconds(to))),
            (
                "items",
                Node::Array(
                    emails
                        .iter()
                        .map(|e| Object::with([("id", Node::from(e.as_str()))]).into())
                        .collect(),
                ),
            ),
        ]);
        let text = self
            .api
            .send(Method::Post, "freeBusy", Some(&body), cancel)?
            .ok_or_else(empty_answer)?;
        let root = Self::parse(&text)?;

        let mut result: Vec<(String, FreeBusy)> = Vec::new();
        if let Some(Value {
            kind: json::Kind::Object(people),
            ..
        }) = root.get("calendars").map_err(other)?
        {
            for (name, person) in people {
                // C# reads each name it enumerates, and throws on a broken one.
                let name = name
                    .text
                    .clone()
                    .ok_or_else(|| other("Cannot read invalid UTF-16 JSON text as string."))?;
                let unknown = match person.get("errors").map_err(other)? {
                    Some(errors) => !errors.items().map_err(other)?.is_empty(),
                    None => false,
                };
                let busy = match person.get("busy").map_err(other)? {
                    Some(periods) => periods
                        .items()
                        .map_err(other)?
                        .iter()
                        .map(|p| -> Result<(Timestamp, Timestamp), ProviderError> {
                            let at = |key: &str| -> Result<Timestamp, ProviderError> {
                                let text = p
                                    .get(key)
                                    .map_err(other)?
                                    .ok_or_else(|| {
                                        other("The given key was not present in the dictionary.")
                                    })?
                                    .string()
                                    .map_err(other)?
                                    .ok_or_else(empty_answer)?;
                                Ok(parse_moment(&text).map_err(other)?.timestamp())
                            };
                            Ok((at("start")?, at("end")?))
                        })
                        .collect::<Result<_, _>>()?,
                    None => Vec::new(),
                };
                let answer = FreeBusy {
                    busy,
                    is_unknown: unknown,
                };
                match result
                    .iter_mut()
                    .find(|(known, _)| equals_ignoring_case(known, &name))
                {
                    Some((_, old)) => *old = answer,
                    None => result.push((name, answer)),
                }
            }
        } else if let Some(calendars) = root.get("calendars").map_err(other)? {
            // C# enumerates the property as an object; anything else throws.
            return Err(other(format!(
                "The calendars aren't an object: {}",
                calendars.raw
            )));
        }
        Ok(result)
    }
}

static SPLIT_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    // A fixed pattern, checked by the tests.
    Regex::new(r"_R\d{8}(T\d{6})?$").expect("the pattern is valid")
});

/// Google's ID for the target: the event's own ID, or for an unchanged occurrence of a series
/// "series_20261106T090000Z" (all-day: "series_20261106"). A series split off by "this and following" is named
/// "series_R20261105T170000", but its occurrences keep the original name.
pub(crate) fn target_id(target: &EventTarget) -> String {
    let event = &target.event;
    let Some(original) = target.original_start.as_ref().filter(|_| event.is_series()) else {
        return event.key.event_id.clone();
    };
    let base = SPLIT_SUFFIX.replace(&event.key.event_id, "");
    let when = match original {
        EventTime::Day(date) => date.strftime("%Y%m%d").to_string(),
        EventTime::At { moment, .. } => moment.timestamp().strftime("%Y%m%dT%H%M%SZ").to_string(),
    };
    format!("{base}_{when}")
}

/// Where an occurrence sits in the series' pattern: its original start, and the series' length.
pub(crate) fn slot(
    series: &CalendarEvent,
    original_start: &EventTime,
) -> Result<(EventTime, EventTime), jiff::Error> {
    match original_start {
        EventTime::Day(date) => {
            let days = match (series.start.date(), series.end.date()) {
                (Some(first), Some(last)) => (last - first).get_days().max(1),
                _ => 1,
            };
            Ok((
                original_start.clone(),
                EventTime::all_day(date.checked_add(jiff::Span::new().days(days))?),
            ))
        }
        EventTime::At { moment, zone } => {
            let length: SignedDuration = series
                .end
                .earliest_utc()
                .duration_since(series.start.earliest_utc());
            let zone = zone.as_deref().or(series.start.zone());
            let end = moment.checked_add(length)?;
            Ok((
                EventTime::at(moment.clone(), zone),
                EventTime::at(end, zone),
            ))
        }
    }
}

fn with_zone(time: &EventTime, zone: Option<&str>) -> EventTime {
    match (time, zone) {
        (EventTime::At { moment, zone: None }, Some(zone)) => {
            EventTime::at(moment.clone(), Some(zone))
        }
        _ => time.clone(),
    }
}

#[cfg(test)]
mod tests {
    use dayflower_core::model::EventTime;
    use jiff::civil::date;

    use super::*;

    const SERIES: &str = r#"{"id":"series","start":{"dateTime":"2026-11-05T09:00:00+01:00","timeZone":"Europe/Warsaw"},"end":{"dateTime":"2026-11-05T09:30:00+01:00","timeZone":"Europe/Warsaw"},"recurrence":["RRULE:FREQ=WEEKLY;COUNT=10"]}"#;

    fn parse(payload: &str) -> CalendarEvent {
        map_event(&json::parse(payload).unwrap(), "google:1", "me@example.com").unwrap()
    }

    fn target(event: CalendarEvent, start: EventTime) -> EventTarget {
        EventTarget {
            event,
            original_start: Some(start.clone()),
            occurrence_start: start.clone(),
            occurrence_end: start,
        }
    }

    #[test]
    fn occurrence_is_addressed_by_its_instance_id() {
        for (series_id, expected) in [
            ("series", "series_20261119T080000Z"),
            ("series_R20261105T080000", "series_20261119T080000Z"),
        ] {
            let series =
                parse(&SERIES.replace(r#""id":"series""#, &format!(r#""id":"{series_id}""#)));
            let moment =
                parse(r#"{"id":"x","start":{"dateTime":"2026-11-19T09:00:00+01:00"}}"#).start;
            assert_eq!(target_id(&target(series, moment)), expected, "{series_id}");
        }
    }

    #[test]
    fn all_day_occurrence_is_addressed_by_its_date() {
        let series = parse(
            r#"{"id":"birthday","start":{"date":"2026-03-14"},"end":{"date":"2026-03-15"},"recurrence":["RRULE:FREQ=YEARLY"]}"#,
        );

        assert_eq!(
            target_id(&target(series, EventTime::all_day(date(2027, 3, 14)))),
            "birthday_20270314"
        );
    }
}

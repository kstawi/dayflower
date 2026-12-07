// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Shows a meeting that's on several of the user's calendars once. Copies are the same meeting when they share the
//! iCalendar UID and the occurrence (for a repeating meeting, the originally scheduled start). Ported from
//! `DuplicateMerger`.

use std::collections::HashMap;

use crate::model::{AttendeeResponse, CalendarEvent};
use crate::recurrence::EventOccurrence;

/// One meeting as shown: every copy of it on the user's accounts and calendars, the one whose details are used first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergedOccurrence<'a> {
    /// Never empty.
    copies: Vec<EventOccurrence<'a>>,
}

impl<'a> MergedOccurrence<'a> {
    /// The copy whose details are used.
    pub fn primary(&self) -> &EventOccurrence<'a> {
        &self.copies[0]
    }

    /// Every copy, starting with the primary.
    pub fn copies(&self) -> &[EventOccurrence<'a>] {
        &self.copies
    }
}

/// Groups the copies of each meeting, in the order each meeting first appears. `account_order` is the position of
/// an account in the user's list; earlier accounts win ties.
pub fn merge<'a>(
    occurrences: impl IntoIterator<Item = EventOccurrence<'a>>,
    account_order: impl Fn(&str) -> i32,
) -> Vec<MergedOccurrence<'a>> {
    let mut groups: Vec<Vec<EventOccurrence<'a>>> = Vec::new();
    let mut group_of: HashMap<Key<'a>, usize> = HashMap::new();
    for occurrence in occurrences {
        let group = *group_of.entry(key_of(&occurrence)).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[group].push(occurrence);
    }

    groups
        .into_iter()
        .map(|mut copies| {
            // Once per copy, as C#'s OrderBy computes its keys.
            copies.sort_by_cached_key(|o| (rank(o.event), account_order(&o.event.key.account_id)));
            MergedOccurrence { copies }
        })
        .collect()
}

#[derive(PartialEq, Eq, Hash)]
enum Key<'a> {
    /// The iCalendar UID and the occurrence it was scheduled as.
    Uid(&'a str, String),
    /// Without a UID: the event's account and calendar, and its ID with its occurrence's start added, as C# does.
    Event(&'a str, &'a str, String),
}

fn key_of<'a>(o: &EventOccurrence<'a>) -> Key<'a> {
    let event: &'a CalendarEvent = o.event;
    match event.ical_uid.as_deref() {
        Some(uid) if !uid.is_empty() => Key::Uid(
            uid,
            o.original_start
                .as_ref()
                .unwrap_or(&o.start)
                .occurrence_key(),
        ),
        _ => Key::Event(
            &event.key.account_id,
            &event.key.calendar_id,
            format!("{}@{}", event.key.event_id, o.start.occurrence_key()),
        ),
    }
}

/// The copy to show: the organiser's, then one that's accepted (or has no answer of the user's), then tentative, then
/// unanswered, then declined.
fn rank(event: &CalendarEvent) -> u8 {
    let me = event.self_attendee();
    if event.organizer.as_ref().is_some_and(|o| o.is_self) || me.is_some_and(|a| a.is_organizer) {
        return 0;
    }
    match me.map(|a| a.response) {
        None | Some(AttendeeResponse::Accepted) => 1,
        Some(AttendeeResponse::Tentative) => 2,
        Some(AttendeeResponse::NeedsAction) => 3,
        Some(AttendeeResponse::Declined) => 4,
    }
}

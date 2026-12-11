// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `CalendarDataService.cs`, `CalendarItem.cs` and `JoinService.cs`: what the views show, search, and Join.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dayflower_core::model::{AttendeeResponse, CalendarAccess};
use dayflower_core::storage::CalendarStore;
use jiff::SignedDuration;

use super::common::*;
use crate::Rgb;
use crate::calendar_data::{CalendarData, DataError};

fn titles(items: &[crate::calendar_data::CalendarItem]) -> Vec<String> {
    items.iter().map(|i| i.title()).collect()
}

#[test]
fn a_view_shows_visible_calendars_merged_with_declined_ones_on_request() {
    let w = World::new("2026-11-06T09:00:00+01:00");
    w.account(ME, "me@example.com");
    w.account(OTHER, "work@example.com");
    w.calendar(ME, "primary", true);
    w.calendar(OTHER, "work", true);
    w.calendar(ME, "hidden", false);
    w.store.set_calendar_visible(ME, "hidden", false).unwrap();

    // The same meeting on both accounts (one iCalendar UID): one item, the first account's copy first.
    let mine = timed(
        ME,
        "primary",
        "m1",
        "2026-11-06T10:00:00+01:00",
        "2026-11-06T11:00:00+01:00",
    );
    let mut theirs = timed(
        OTHER,
        "work",
        "m2",
        "2026-11-06T10:00:00+01:00",
        "2026-11-06T11:00:00+01:00",
    );
    theirs.ical_uid = mine.ical_uid.clone();
    let declined = {
        let mut e = invitation(
            timed(
                ME,
                "primary",
                "no",
                "2026-11-06T12:00:00+01:00",
                "2026-11-06T13:00:00+01:00",
            ),
            "me@example.com",
        );
        e.attendees[0].response = AttendeeResponse::Declined;
        e
    };
    let on_hidden = timed(
        ME,
        "hidden",
        "h",
        "2026-11-06T14:00:00+01:00",
        "2026-11-06T15:00:00+01:00",
    );
    let next_day = timed(
        ME,
        "primary",
        "next",
        "2026-11-07T10:00:00+01:00",
        "2026-11-07T11:00:00+01:00",
    );
    for e in [&mine, &theirs, &declined, &on_hidden, &next_day] {
        w.event(e);
    }
    // An event the provider can't read is skipped.
    let mut broken = timed(
        ME,
        "primary",
        "broken",
        "2026-11-06T16:00:00+01:00",
        "2026-11-06T17:00:00+01:00",
    );
    broken.summary = None;
    w.event(&broken);
    w.provider
        .events
        .lock()
        .unwrap()
        .insert(format!("{ME}|primary|broken"), Err("not JSON".to_owned()));

    let show_declined = Arc::new(AtomicBool::new(false));
    let shown = show_declined.clone();
    let data = CalendarData::new(w.services.clone(), move || shown.load(Ordering::Relaxed));
    let items = data.load(day("2026-11-06"), day("2026-11-07")).unwrap();
    assert_eq!(titles(&items), ["Event m1"]);
    let meeting = &items[0];
    assert_eq!(meeting.copies().len(), 2);
    assert_eq!(meeting.accounts(), ["me@example.com", "work@example.com"]);
    assert_eq!(meeting.copies()[1].calendar_name, "Me");
    assert_eq!(meeting.span.start, clock("2026-11-06T10:00"));

    show_declined.store(true, Ordering::Relaxed);
    let items = data.load(day("2026-11-06"), day("2026-11-08")).unwrap();
    assert_eq!(titles(&items), ["Event m1", "Event no", "Event next"]);
}

#[test]
fn days_are_the_pcs_and_spans_are_on_its_clock() {
    // New York: 2026-11-06 is 05:00 UTC to 05:00 UTC.
    let w = World::in_zone("America/New_York", "2026-11-06T09:00:00-05:00");
    w.account(ME, "me@example.com");
    w.calendar(ME, "primary", true);
    let late = timed(
        ME,
        "primary",
        "late",
        "2026-11-07T04:30:00+00:00",
        "2026-11-07T05:30:00+00:00",
    );
    let early = timed(
        ME,
        "primary",
        "early",
        "2026-11-06T04:00:00+00:00",
        "2026-11-06T04:30:00+00:00",
    );
    w.event(&late);
    w.event(&early);
    let data = CalendarData::new(w.services.clone(), || false);
    let items = data.load(day("2026-11-06"), day("2026-11-07")).unwrap();
    assert_eq!(titles(&items), ["Event late"]);
    assert_eq!(items[0].span.start, clock("2026-11-06T23:30"));
    assert_eq!(items[0].span.end, clock("2026-11-07T00:30"));
}

#[test]
fn colours_come_from_the_event_then_the_calendar() {
    let w = World::new("2026-11-06T09:00:00+01:00");
    w.account(ME, "me@example.com");
    let mut calendar = w.calendar(ME, "primary", true);
    calendar.background_color = Some("#7ae7bf".to_owned());
    w.save_calendar(&calendar);
    let mut tomato = timed(
        ME,
        "primary",
        "1",
        "2026-11-06T10:00:00+01:00",
        "2026-11-06T11:00:00+01:00",
    );
    tomato.color_id = Some("11".to_owned());
    let mut unknown = timed(
        ME,
        "primary",
        "2",
        "2026-11-06T12:00:00+01:00",
        "2026-11-06T13:00:00+01:00",
    );
    unknown.color_id = Some("99".to_owned());
    w.event(&tomato);
    w.event(&unknown);
    let items = CalendarData::new(w.services.clone(), || false)
        .load(day("2026-11-06"), day("2026-11-07"))
        .unwrap();
    let rgb = |r, g, b| Rgb { r, g, b };
    assert_eq!(items[0].color, rgb(0xdc, 0x21, 0x27));
    assert_eq!(items[1].color, rgb(0x7a, 0xe7, 0xbf));
}

#[test]
fn an_item_says_what_the_user_can_do_with_it() {
    let w = World::new("2026-11-06T09:00:00+01:00");
    w.account(ME, "me@example.com");
    w.calendar(ME, "primary", true);
    let mut shared = w.calendar(ME, "shared", false);
    shared.access = CalendarAccess::Reader;
    w.save_calendar(&shared);
    let mut untitled = timed(
        ME,
        "primary",
        "own",
        "2026-11-06T10:00:00+01:00",
        "2026-11-06T11:00:00+01:00",
    );
    untitled.summary = Some("  ".to_owned());
    let invite = invitation(
        timed(
            ME,
            "primary",
            "inv",
            "2026-11-06T12:00:00+01:00",
            "2026-11-06T13:00:00+01:00",
        ),
        "me@example.com",
    );
    let read_only = timed(
        ME,
        "shared",
        "ro",
        "2026-11-06T14:00:00+01:00",
        "2026-11-06T15:00:00+01:00",
    );
    for e in [&untitled, &invite, &read_only] {
        w.event(e);
    }
    let items = CalendarData::new(w.services.clone(), || false)
        .load(day("2026-11-06"), day("2026-11-07"))
        .unwrap();
    let [own, inv, ro] = &items[..] else {
        panic!("{items:?}")
    };
    assert_eq!(own.title(), "(No title)");
    assert!(
        own.editable_copy().is_some()
            && own.deletable_copy().is_some()
            && own.respondable_copy().is_none()
    );
    assert!(
        inv.editable_copy().is_none()
            && inv.deletable_copy().is_none()
            && inv.respondable_copy().is_some()
    );
    assert!(ro.editable_copy().is_none() && ro.deletable_copy().is_none());
    assert_eq!(inv.my_response(), Some(AttendeeResponse::NeedsAction));
    assert!(!own.is_repeating());
}

#[test]
fn join_opens_meet_as_the_account_from_the_lead_time_until_the_end() {
    let w = World::new("2026-11-06T09:00:00+01:00");
    w.account(ME, "me@example.com");
    w.calendar(ME, "primary", true);
    w.event(&meeting(timed(
        ME,
        "primary",
        "m",
        "2026-11-06T10:00:00+01:00",
        "2026-11-06T11:00:00+01:00",
    )));
    w.event(&timed(
        ME,
        "primary",
        "plain",
        "2026-11-06T12:00:00+01:00",
        "2026-11-06T13:00:00+01:00",
    ));
    let items = CalendarData::new(w.services.clone(), || false)
        .load(day("2026-11-06"), day("2026-11-07"))
        .unwrap();
    let (m, plain) = (&items[0], &items[1]);

    let lead = SignedDuration::from_mins(10);
    assert!(!m.is_joinable(clock("2026-11-06T09:49:59"), lead));
    assert!(m.is_joinable(clock("2026-11-06T09:50"), lead));
    assert!(m.is_joinable(clock("2026-11-06T10:59:59"), lead));
    assert!(!m.is_joinable(clock("2026-11-06T11:00"), lead));
    assert!(!plain.is_joinable(clock("2026-11-06T12:30"), lead));

    m.join(&*w.platform, None);
    m.join(&*w.platform, Some("other@example.com"));
    plain.join(&*w.platform, None);
    w.platform.browser_fails.store(true, Ordering::Relaxed);
    m.join(&*w.platform, None);
    assert_eq!(
        *w.platform.opened.lock().unwrap(),
        [
            "https://meet.google.com:443/abc-defg-hij?authuser=me%40example.com",
            "https://meet.google.com:443/abc-defg-hij?authuser=other%40example.com",
        ]
    );
}

#[test]
fn search_lists_upcoming_soonest_first_then_past_latest_first() {
    let w = World::new("2026-11-06T09:00:00+01:00");
    w.account(ME, "me@example.com");
    w.calendar(ME, "primary", true);
    let named = |id: &str, start: &str, end: &str| {
        let mut e = timed(ME, "primary", id, start, end);
        e.summary = Some(format!("Review {id}"));
        e
    };
    for e in [
        named(
            "old",
            "2026-10-01T09:00:00+02:00",
            "2026-10-01T10:00:00+02:00",
        ),
        named(
            "later",
            "2026-12-01T09:00:00+01:00",
            "2026-12-01T10:00:00+01:00",
        ),
        named(
            "recent",
            "2026-11-05T09:00:00+01:00",
            "2026-11-05T10:00:00+01:00",
        ),
        named(
            "now",
            "2026-11-06T08:30:00+01:00",
            "2026-11-06T09:30:00+01:00",
        ),
        named(
            "soon",
            "2026-11-07T09:00:00+01:00",
            "2026-11-07T10:00:00+01:00",
        ),
    ] {
        w.event(&e);
    }
    let data = CalendarData::new(w.services.clone(), || false);
    assert_eq!(
        titles(&data.search("review").unwrap()),
        [
            "Review now",
            "Review soon",
            "Review later",
            "Review recent",
            "Review old"
        ]
    );

    // The index stays until it's dropped.
    w.event(&named(
        "new",
        "2026-11-08T09:00:00+01:00",
        "2026-11-08T10:00:00+01:00",
    ));
    assert_eq!(data.search("new").unwrap().len(), 0);
    data.invalidate_search();
    assert_eq!(titles(&data.search("new").unwrap()), ["Review new"]);

    // An index older than the calendars fails as C#'s KeyNotFoundException does.
    w.store.remove_account(ME).unwrap();
    assert!(matches!(
        data.search("review"),
        Err(DataError::MissingCalendar(_))
    ));
}

/// Search splits upcoming from past on the PC's clock (CalendarDataService.cs:72-74): in Warsaw's repeated autumn
/// hour, an event ending at 02:40 on the second pass is still to come at 02:50 on the first, but past on the clock.
#[test]
fn search_splits_upcoming_from_past_on_the_pcs_clock() {
    let w = World::new("2026-10-25T02:50:00+02:00");
    w.account(ME, "me@example.com");
    w.calendar(ME, "primary", true);
    let named = |id: &str, start: &str, end: &str| {
        let mut e = timed(ME, "primary", id, start, end);
        e.summary = Some(format!("Review {id}"));
        e
    };
    w.event(&named(
        "earlier",
        "2026-10-24T09:00:00+02:00",
        "2026-10-24T10:00:00+02:00",
    ));
    w.event(&named(
        "repeated",
        "2026-10-25T02:10:00+01:00",
        "2026-10-25T02:40:00+01:00",
    ));
    w.event(&named(
        "later",
        "2026-10-26T09:00:00+01:00",
        "2026-10-26T10:00:00+01:00",
    ));
    let data = CalendarData::new(w.services.clone(), || false);
    assert_eq!(
        titles(&data.search("review").unwrap()),
        ["Review later", "Review repeated", "Review earlier"]
    );
}

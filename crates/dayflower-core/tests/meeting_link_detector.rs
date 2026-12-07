// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! `MeetingLinkDetectorTests` from the C# tests, one to one; each `[Theory]` is one test with a table of its rows. The
//! C# tests compare `Uri.ToString()`; these compare [`WebUri::as_str`](dayflower_core::meetings::WebUri::as_str), the
//! text the app opens, which reads the same for every address here but the one `for_account` rebuilds (see
//! `meet_opens_as_the_given_account`).

mod common;

use dayflower_core::meetings::{self, MeetingProvider};
use dayflower_core::model::{CalendarEvent, ConferenceEntryPoint, ConferenceInfo};

/// The parts of an event the detector reads, as the C# tests' `Event(...)` takes them.
#[derive(Default)]
struct Event<'a> {
    location: Option<&'a str>,
    description: Option<&'a str>,
    hangout: Option<&'a str>,
    conference: Option<ConferenceInfo>,
}

impl Event<'_> {
    fn build(self) -> CalendarEvent {
        CalendarEvent {
            location: self.location.map(str::to_owned),
            description: self.description.map(str::to_owned),
            hangout_link: self.hangout.map(str::to_owned),
            conference: self.conference,
            ..common::timed(
                "e",
                "2026-11-06T10:00:00+01:00",
                "2026-11-06T11:00:00+01:00",
                None,
                &[],
            )
        }
    }
}

fn conference(solution: &str, entry_points: &[(&str, &str)]) -> ConferenceInfo {
    ConferenceInfo {
        solution_name: Some(solution.to_owned()),
        entry_points: entry_points
            .iter()
            .map(|&(kind, uri)| ConferenceEntryPoint {
                kind: kind.to_owned(),
                uri: uri.to_owned(),
                label: None,
            })
            .collect(),
    }
}

#[test]
fn google_meet_from_conference_data() {
    let link = meetings::find(
        &Event {
            hangout: Some("https://meet.google.com/abc-defg-hij"),
            conference: Some(conference(
                "Google Meet",
                &[
                    ("video", "https://meet.google.com/abc-defg-hij"),
                    ("phone", "tel:+48-22-000-0000"),
                ],
            )),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.provider, MeetingProvider::GoogleMeet);
    assert_eq!(link.uri.as_str(), "https://meet.google.com/abc-defg-hij");
    assert_eq!(link.join_label(), "Join Google Meet");
    assert_eq!(link.display_text(), "meet.google.com/abc-defg-hij");
}

#[test]
fn zoom_added_through_its_google_calendar_add_on() {
    let link = meetings::find(
        &Event {
            conference: Some(conference(
                "Zoom Meeting",
                &[
                    (
                        "video",
                        "https://us02web.zoom.us/j/81234567890?pwd=aBcDeF123",
                    ),
                    ("phone", "tel:+12063379723,,81234567890#"),
                ],
            )),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.provider, MeetingProvider::Zoom);
    assert_eq!(
        link.uri.as_str(),
        "https://us02web.zoom.us/j/81234567890?pwd=aBcDeF123"
    );
    assert_eq!(link.join_label(), "Join Zoom");
}

#[test]
fn unknown_service_in_conference_data_still_counts() {
    let link = meetings::find(
        &Event {
            conference: Some(conference(
                "Acme Video",
                &[("video", "https://video.acme.example/r/123")],
            )),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.provider, MeetingProvider::Other);
    assert_eq!(link.join_label(), "Join video call");
}

#[test]
fn conference_data_beats_links_in_the_text() {
    let link = meetings::find(
        &Event {
            description: Some("Backup: https://zoom.us/j/111"),
            conference: Some(conference(
                "Google Meet",
                &[("video", "https://meet.google.com/abc-defg-hij")],
            )),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.provider, MeetingProvider::GoogleMeet);
}

/// The C# test compares `Uri.ToString()`, "https://meet.google.com/abc-defg-hij?hs=122&authuser=kacper%40example.com".
/// What the app opens is the rebuilt address's original text, which `UriBuilder` writes with the port; the port
/// compares that instead (decided on 2026-12-07).
#[test]
fn meet_opens_as_the_given_account() {
    let link =
        meetings::recognize("https://meet.google.com/abc-defg-hij?hs=122&authuser=0").unwrap();

    assert_eq!(
        link.for_account(Some("kacper@example.com"))
            .unwrap()
            .as_str(),
        "https://meet.google.com:443/abc-defg-hij?hs=122&authuser=kacper%40example.com"
    );
    assert_eq!(link.for_account(None).unwrap(), link.uri);
}

#[test]
fn other_services_ignore_the_account() {
    let link = meetings::recognize("https://zoom.us/j/123?pwd=x").unwrap();

    assert_eq!(
        link.for_account(Some("kacper@example.com")).unwrap(),
        link.uri
    );
}

#[test]
fn non_web_links_are_never_opened() {
    assert_eq!(meetings::recognize("javascript:alert(1)"), None);
    assert_eq!(meetings::recognize("file:///C:/Windows/notepad.exe"), None);
    assert_eq!(
        meetings::find(
            &Event {
                conference: Some(conference("Evil", &[("video", "file:///C:/x.exe")])),
                ..Event::default()
            }
            .build()
        ),
        None
    );
}

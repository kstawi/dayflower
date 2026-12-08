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
fn conference_data_with_only_a_phone_number_falls_back_to_the_text() {
    let link = meetings::find(
        &Event {
            location: Some("https://acme.zoom.us/j/99887766554"),
            conference: Some(conference("Phone", &[("phone", "tel:+1-555-0100")])),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.provider, MeetingProvider::Zoom);
}

#[test]
fn zoom_link_in_the_location() {
    let link = meetings::find(
        &Event {
            location: Some("https://us06web.zoom.us/j/84567890123?pwd=XyZ.1"),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(
        link.uri.as_str(),
        "https://us06web.zoom.us/j/84567890123?pwd=XyZ.1"
    );
}

#[test]
fn teams_invite_written_by_outlook() {
    let description = concat!(
        "________________________________________________________________________________\n",
        "Microsoft Teams meeting\nJoin on your computer, mobile app or room device\n",
        "Click here to join the meeting<https://teams.microsoft.com/l/meetup-join/19%3ameeting_ZjQ1NmE4%40thread.v2/0?context=%7b%22Tid%22%3a%22a1b2%22%2c%22Oid%22%3a%22c3d4%22%7d>\n",
        "Meeting ID: 312 456 789 012\nPasscode: Ab3cDe\n",
        "Download Teams<https://www.microsoft.com/en-us/microsoft-teams/download-app> | Join on the web<https://www.microsoft.com/microsoft-teams/join-a-meeting>\n",
        "Learn More<https://aka.ms/JoinTeamsMeeting> | Meeting options<https://teams.microsoft.com/meetingOptions/?organizerId=c3d4>",
    );

    let link = meetings::find(
        &Event {
            description: Some(description),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.provider, MeetingProvider::MicrosoftTeams);
    assert!(link.uri.as_str().starts_with(
        "https://teams.microsoft.com/l/meetup-join/19%3ameeting_ZjQ1NmE4%40thread.v2/0?context="
    ));
    assert_eq!(link.join_label(), "Join Teams");
}

#[test]
fn newer_teams_links() {
    let rows = [
        "https://teams.microsoft.com/meet/2345678901234?p=AbCdEfGh",
        "https://teams.live.com/meet/9876543210987?p=xYz123",
    ];
    for url in rows {
        let description = format!("Join: {url}");
        let link = meetings::find(
            &Event {
                description: Some(&description),
                ..Event::default()
            }
            .build(),
        );

        assert_eq!(
            link.map(|link| link.provider),
            Some(MeetingProvider::MicrosoftTeams),
            "{url}"
        );
    }
}

#[test]
fn link_wrapped_by_outlook_safe_links_is_unwrapped() {
    let wrapped = "https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2Fzoom.us%2Fj%2F96123456789%3Fpwd%3Dabc&data=05%7C01%7C&reserved=0";

    let link = meetings::find(
        &Event {
            description: Some(wrapped),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.uri.as_str(), "https://zoom.us/j/96123456789?pwd=abc");
}

#[test]
fn link_wrapped_by_google_redirect_is_unwrapped() {
    let html = "<a href=\"https://www.google.com/url?q=https%3A%2F%2Fmeet.google.com%2Fxyz-abcd-efg&amp;sa=D&amp;source=calendar\">Join</a>";

    let link = meetings::find(
        &Event {
            description: Some(html),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.uri.as_str(), "https://meet.google.com/xyz-abcd-efg");
}

#[test]
fn other_meeting_services() {
    let rows = [
        (
            "https://acme.webex.com/acme/j.php?MTID=m1234abcd5678",
            MeetingProvider::Webex,
        ),
        ("https://acme.webex.com/meet/jdoe", MeetingProvider::Webex),
        (
            "https://app.slack.com/huddle/T012AB3C4/C012AB3C4",
            MeetingProvider::SlackHuddle,
        ),
        ("https://whereby.com/team-standup", MeetingProvider::Whereby),
        (
            "https://meet.goto.com/123456789",
            MeetingProvider::GoToMeeting,
        ),
        (
            "https://global.gotomeeting.com/join/123456789",
            MeetingProvider::GoToMeeting,
        ),
        (
            "https://meet.jit.si/DayflowerStandup",
            MeetingProvider::Jitsi,
        ),
        ("https://chime.aws/1234567890", MeetingProvider::AmazonChime),
        ("https://zoom.us/my/jdoe", MeetingProvider::Zoom),
        (
            "https://acme.zoomgov.com/j/1612345678",
            MeetingProvider::Zoom,
        ),
    ];
    for (url, provider) in rows {
        let link = meetings::find(
            &Event {
                location: Some(url),
                ..Event::default()
            }
            .build(),
        );

        assert_eq!(link.map(|link| link.provider), Some(provider), "{url}");
    }
}

#[test]
fn things_that_arent_meetings() {
    let rows = [
        "https://docs.google.com/spreadsheets/d/1tG99QD/edit?usp=sharing",
        "https://zoom.us/",
        "https://zoom.us/download",
        "https://teams.microsoft.com/",
        "https://www.microsoft.com/microsoft-teams/join-a-meeting",
        "https://meet.google.com/",
        "https://meet.google.com/new",
        "https://maps.google.com/?q=Warsaw",
        "Room 4, 2nd floor",
        "tel:+48-22-000-0000",
    ];
    for text in rows {
        let link = meetings::find(
            &Event {
                location: Some(text),
                description: Some(text),
                ..Event::default()
            }
            .build(),
        );

        assert_eq!(link, None, "{text}");
    }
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

#[test]
fn location_beats_description() {
    let link = meetings::find(
        &Event {
            location: Some("https://zoom.us/j/222"),
            description: Some("https://meet.jit.si/Other"),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.provider, MeetingProvider::Zoom);
}

#[test]
fn first_meeting_link_in_the_description_wins_and_trailing_punctuation_is_dropped() {
    let link = meetings::find(
        &Event {
            description: Some(
                "Agenda: https://docs.google.com/document/d/abc. Join here (https://zoom.us/j/333444555). Fallback https://meet.jit.si/X",
            ),
            ..Event::default()
        }
        .build(),
    )
    .unwrap();

    assert_eq!(link.uri.as_str(), "https://zoom.us/j/333444555");
}

/// The C# test compares `Uri.ToString()`, "https://meet.google.com/abc-defg-hij?hs=122&authuser=person%40example.com".
/// What the app opens is the rebuilt address's original text, which `UriBuilder` writes with the port; the port
/// compares that instead (decided on 2026-12-07). The address is a neutral one in place of the C# test's own.
#[test]
fn meet_opens_as_the_given_account() {
    let link =
        meetings::recognize("https://meet.google.com/abc-defg-hij?hs=122&authuser=0").unwrap();

    assert_eq!(
        link.for_account(Some("person@example.com"))
            .unwrap()
            .as_str(),
        "https://meet.google.com:443/abc-defg-hij?hs=122&authuser=person%40example.com"
    );
    assert_eq!(link.for_account(None).unwrap(), link.uri);
}

#[test]
fn other_services_ignore_the_account() {
    let link = meetings::recognize("https://zoom.us/j/123?pwd=x").unwrap();

    assert_eq!(
        link.for_account(Some("person@example.com")).unwrap(),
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

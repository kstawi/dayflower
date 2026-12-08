// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Finding the link to join an event's video meeting. Ported from `Dayflower.Core.Meetings`.
//!
//! [`find`] looks, in order, at the conference data the calendar attached (Google Meet, or Zoom and Teams through their
//! add-ons), Google's Meet link, the location, and the description. Only links to known meeting services count, so
//! documents, maps and other links in an invite are ignored. Addresses are read as .NET's `Uri` reads them
//! ([`WebUri`]); `tests/corpus/meetings-*.json` record what the C# code found.

mod unicode;
mod uri;

use std::sync::LazyLock;

use regex::Regex;

pub use uri::{InvalidUri, WebUri};

use crate::model::CalendarEvent;
use crate::text::{html_decode, to_lower_invariant};

/// The video meeting services Dayflower knows by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MeetingProvider {
    GoogleMeet,
    Zoom,
    MicrosoftTeams,
    Webex,
    SlackHuddle,
    Whereby,
    GoToMeeting,
    Jitsi,
    AmazonChime,
    /// A video link from the event's conference data whose service Dayflower doesn't know by name.
    Other,
}

/// The link to join an event's video meeting.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MeetingLink {
    pub provider: MeetingProvider,
    pub uri: WebUri,
}

impl MeetingLink {
    /// The service's name: "Google Meet", "Microsoft Teams", or "video call" for [`MeetingProvider::Other`].
    pub fn provider_name(&self) -> &'static str {
        match self.provider {
            MeetingProvider::GoogleMeet => "Google Meet",
            MeetingProvider::Zoom => "Zoom",
            MeetingProvider::MicrosoftTeams => "Microsoft Teams",
            MeetingProvider::Webex => "Webex",
            MeetingProvider::SlackHuddle => "Slack huddle",
            MeetingProvider::Whereby => "Whereby",
            MeetingProvider::GoToMeeting => "GoTo Meeting",
            MeetingProvider::Jitsi => "Jitsi Meet",
            MeetingProvider::AmazonChime => "Amazon Chime",
            MeetingProvider::Other => "video call",
        }
    }

    /// For buttons: "Join Google Meet", "Join Teams", "Join huddle".
    pub fn join_label(&self) -> String {
        let name = match self.provider {
            MeetingProvider::MicrosoftTeams => "Teams",
            MeetingProvider::SlackHuddle => "huddle",
            _ => self.provider_name(),
        };
        format!("Join {name}")
    }

    /// A short form of the link for display, e.g. "meet.google.com/abc-defg-hij" or "zoom.us". The path is shown
    /// escaped, as .NET's `Uri.AbsolutePath` has it.
    pub fn display_text(&self) -> String {
        match self.provider {
            MeetingProvider::GoogleMeet | MeetingProvider::Jitsi | MeetingProvider::Whereby => {
                format!(
                    "{}{}",
                    self.uri.host(),
                    self.uri.absolute_path().trim_end_matches('/')
                )
            }
            _ => self.uri.host().to_owned(),
        }
    }

    /// The link to open as a particular Google account. Google Meet's `authuser` parameter picks the account in a
    /// browser signed in to several, so a work meeting doesn't open as the personal account. Other services ignore it.
    ///
    /// For Google Meet the address is written out again from its parts, as .NET's `UriBuilder` does, so it gains its
    /// port: "https://meet.google.com:443/abc-defg-hij?authuser=…". The link's own address comes back as it is for any
    /// other service, or when `email` is missing or blank.
    ///
    /// # Errors
    ///
    /// [`InvalidUri`] when the Meet address can't be written out again: one with a password and no user name, as
    /// "https://:pw@meet.google.com/…" has (C# throws there).
    pub fn for_account(&self, email: Option<&str>) -> Result<WebUri, InvalidUri> {
        let email = match email {
            Some(email)
                if self.provider == MeetingProvider::GoogleMeet && !email.trim().is_empty() =>
            {
                email
            }
            _ => return Ok(self.uri.clone()),
        };

        let account = format!("authuser={}", uri::escape_data_string(email.trim()));
        let parameters: Vec<&str> = self
            .uri
            .query()
            .trim_start_matches('?')
            .split('&')
            .filter(|parameter| !parameter.is_empty() && !is_account_parameter(parameter))
            .chain([account.as_str()])
            .collect();
        self.uri.with_query(&parameters.join("&"))
    }
}

/// Whether a query parameter is `authuser=…`, ignoring case. The query is ASCII (Uri escapes the rest), so ASCII
/// case folding is .NET's `OrdinalIgnoreCase` here.
fn is_account_parameter(parameter: &str) -> bool {
    parameter
        .as_bytes()
        .get(.."authuser=".len())
        .is_some_and(|start| start.eq_ignore_ascii_case(b"authuser="))
}

/// The link to join `event`'s video meeting, if it has one.
pub fn find(event: &CalendarEvent) -> Option<MeetingLink> {
    if let Some(conference) = &event.conference {
        // Only the first video entry point is tried; if it isn't a web link, the conference data gives nothing.
        let video = conference.entry_points.iter().find(|p| p.kind == "video");
        if let Some(uri) = video.and_then(|p| web_uri(&p.uri)) {
            let uri = unwrap(uri);
            let provider = classify(&uri)
                .unwrap_or_else(|| from_solution_name(conference.solution_name.as_deref()));
            return Some(MeetingLink { provider, uri });
        }
    }

    event
        .hangout_link
        .as_deref()
        .and_then(recognize)
        .or_else(|| first_in(event.location.as_deref()))
        .or_else(|| first_in(event.description.as_deref()))
}

/// The meeting link `url` points to, or `None` if it isn't one.
pub fn recognize(url: &str) -> Option<MeetingLink> {
    let uri = unwrap(web_uri(url)?);
    classify(&uri).map(|provider| MeetingLink { provider, uri })
}

/// The first meeting link in a location or description, plain text or HTML: each web address in it, in order, once
/// HTML entities are decoded, with punctuation after it dropped.
fn first_in(text: Option<&str>) -> Option<MeetingLink> {
    // C#'s pattern is `https?://[^\s<>"']+` with IgnoreCase, which matches only the ASCII letters of "https" (Rust's
    // (?i) would also take "ſ" for "s"), so each is spelled out. Rust's \s is .NET's: the same 25 code points.
    static WEB_URL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"[hH][tT][tT][pP][sS]?://[^\s<>"']+"#).expect("a valid pattern")
    });

    let text = text.filter(|text| !text.trim().is_empty())?;
    let decoded = html_decode(text);
    WEB_URL.find_iter(&decoded).find_map(|address| {
        recognize(
            address
                .as_str()
                .trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '}', '*', '>']),
        )
    })
}

/// An http or https address, with white space around it ignored (.NET's `string.Trim`, which trims the same
/// characters as `str::trim`).
fn web_uri(text: &str) -> Option<WebUri> {
    WebUri::parse(text.trim())
}

/// Takes the real address out of redirect wrappers: Outlook Safe Links and Google's /url?q=. One level only.
fn unwrap(uri: WebUri) -> WebUri {
    let host = to_lower_invariant(uri.host());
    let inner = if host.ends_with(".safelinks.protection.outlook.com") {
        query_value(&uri, "url")
    } else if matches!(host.as_str(), "www.google.com" | "google.com")
        && uri.absolute_path() == "/url"
    {
        query_value(&uri, "q")
    } else {
        None
    };
    inner.as_deref().and_then(web_uri).unwrap_or(uri)
}

/// The first `name=value` in the query, with "+" read as a space and escapes decoded.
fn query_value(uri: &WebUri, name: &str) -> Option<String> {
    uri.query()
        .trim_start_matches('?')
        .split('&')
        .find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| uri::unescape_data_string(&value.replace('+', " ")))
        })
}

fn classify(uri: &WebUri) -> Option<MeetingProvider> {
    // A Meet code: "/abc-defg-hij". .NET's "$" also matches before a final line break, but the path never has one: Uri
    // escapes it.
    static MEET_CODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new("^/[a-z]{3}-[a-z]{4}-[a-z]{3}$").expect("a valid pattern"));

    let host = to_lower_invariant(uri.host());
    // Uri escapes everything but ASCII in the path, so its length in bytes is .NET's in UTF-16 units.
    let path = to_lower_invariant(uri.absolute_path());
    let starts = |prefix: &str| path.starts_with(prefix);
    let has_path = path.len() > 1;
    match host.as_str() {
        "meet.google.com" => {
            (MEET_CODE.is_match(&path) || starts("/lookup/")).then_some(MeetingProvider::GoogleMeet)
        }
        host if is_domain(host, "zoom.us") || is_domain(host, "zoomgov.com") => {
            ["/j/", "/my/", "/s/", "/w/", "/wc/"]
                .into_iter()
                .any(starts)
                .then_some(MeetingProvider::Zoom)
        }
        "teams.microsoft.com" => (starts("/l/meetup-join/") || starts("/meet/"))
            .then_some(MeetingProvider::MicrosoftTeams),
        "teams.live.com" => starts("/meet/").then_some(MeetingProvider::MicrosoftTeams),
        host if is_domain(host, "webex.com") => {
            ["/j.php", "/meet/", "/join/", "/wbxmjs/joinservice"]
                .into_iter()
                .any(|part| path.contains(part))
                .then_some(MeetingProvider::Webex)
        }
        "app.slack.com" if starts("/huddle/") => Some(MeetingProvider::SlackHuddle),
        host if is_domain(host, "whereby.com") && has_path => Some(MeetingProvider::Whereby),
        "meet.goto.com" if has_path => Some(MeetingProvider::GoToMeeting),
        "global.gotomeeting.com" if starts("/join/") => Some(MeetingProvider::GoToMeeting),
        "app.goto.com" if starts("/meeting/") => Some(MeetingProvider::GoToMeeting),
        "meet.jit.si" if has_path => Some(MeetingProvider::Jitsi),
        "chime.aws" if has_path => Some(MeetingProvider::AmazonChime),
        _ => None,
    }
}

/// The service a conference solution's name suggests, for a video address [`classify`] doesn't know. "Meet" inside
/// another word counts, so "Acme Meeting" is Google Meet.
fn from_solution_name(name: Option<&str>) -> MeetingProvider {
    let Some(name) = name else {
        return MeetingProvider::Other;
    };

    // .NET's OrdinalIgnoreCase never matches a non-ASCII letter with an ASCII one (text::equals_ignoring_case), so for
    // these ASCII words ASCII case folding is exact.
    let name = name.to_ascii_lowercase();
    [
        ("zoom", MeetingProvider::Zoom),
        ("teams", MeetingProvider::MicrosoftTeams),
        ("webex", MeetingProvider::Webex),
        ("meet", MeetingProvider::GoogleMeet),
    ]
    .into_iter()
    .find_map(|(word, provider)| name.contains(word).then_some(provider))
    .unwrap_or(MeetingProvider::Other)
}

/// `host` is `domain` or a name under it.
fn is_domain(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain)
        .is_some_and(|start| start.is_empty() || start.ends_with('.'))
}

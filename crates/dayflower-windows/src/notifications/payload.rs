// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Follows the source of the Windows App SDK (https://github.com/microsoft/WindowsAppSDK: AppNotificationBuilder and
// AppNotificationActivatedEventArgs), Copyright (c) Microsoft Corporation, under the MIT License; see
// THIRD-PARTY-NOTICES.md.

//! The notifications' payloads and their clicks, written and read as the C# app's `NotificationService` does through
//! the Windows App SDK 2.6.5. `tests/corpus/notifications.json` holds what the SDK wrote for each case.

use std::collections::HashMap;

use dayflower_services::platform::{InvitationToast, NotificationAction, ReminderToast};
use windows::Data::Xml::Dom::XmlDocument;
use windows::core::HSTRING;

/// The Windows App SDK's limit on a payload, in UTF-16 units; a longer one makes its builder throw `E_FAIL`.
pub const MAX_PAYLOAD: usize = 5120;

/// The Snooze choices (value, label), by time (decided 2026-12-11). The C# app's SDK keeps a list's items by value,
/// sorted as text, so its list reads 1, 10, 15, 5 minutes.
const SNOOZE_CHOICES: [(&str, &str); 5] = [
    ("1", "1 minute"),
    ("5", "5 minutes"),
    ("10", "10 minutes"),
    ("15", "15 minutes"),
    ("start", "Until it starts"),
];

/// A notification ready to show: its payload, and the tag and group it replaces others by (empty for none).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub xml: String,
    /// UTF-16 units, since an invitation's tag can start halfway through a character, as C#'s has it.
    pub tag: Vec<u16>,
    pub group: &'static str,
}

/// Why the Windows App SDK's builder would refuse a notification, so the C# app never showed it.
#[derive(Debug)]
pub enum Refused {
    /// Longer than [`MAX_PAYLOAD`] UTF-16 units (the SDK throws `E_FAIL`).
    TooLong(usize),
    /// Not XML Windows can read, such as a control character in an argument (text and labels are cleaned, decided
    /// 2026-12-11); the SDK throws the XML parser's error.
    BadXml(windows::core::Error),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLong(units) => write!(
                f,
                "The notification is too long to show ({units} of {MAX_PAYLOAD} characters)."
            ),
            Self::BadXml(error) => write!(
                f,
                "Windows can't read the notification ({:#010x}): {}",
                error.code().0,
                error.message()
            ),
        }
    }
}

/// `ShowReminder`: Join, Snooze with its choices, and Dismiss; kept on screen when asked; one per occurrence.
///
/// # Errors
///
/// [`Refused`] where the SDK's builder throws.
pub fn reminder(toast: &ReminderToast) -> Result<Toast, Refused> {
    let id = argument(&toast.id);
    let mut texts = vec![toast.title.as_str(), toast.when.as_str()];
    texts.extend(toast.detail.as_deref().filter(|d| !d.is_empty()));
    let mut actions = String::new();
    if let Some(join) = &toast.join_label {
        actions += &button(join, &format!("action=join;{}", pair("id", &id)));
    }
    if toast.offer_snooze {
        let mut input = String::from("<input id='snooze' type='selection' defaultInput='5'>");
        for (value, label) in SNOOZE_CHOICES {
            input += &format!("<selection id='{value}' content='{label}'/>");
        }
        input += "</input>";
        // The SDK writes inputs before buttons, wherever they were added.
        actions.insert_str(0, &input);
        actions += &button("Snooze", &format!("action=snooze;{}", pair("id", &id)));
    }
    actions += &button("Dismiss", &format!("action=dismiss;{}", pair("id", &id)));
    let scenario = if toast.keep_on_screen {
        " scenario='reminder'"
    } else {
        ""
    };
    let xml = payload(
        scenario,
        &format!("action=open;{}", pair("id", &id)),
        &texts,
        &actions,
    );
    finish(xml, toast.id.encode_utf16().collect(), "reminders")
}

/// `ShowInvitation`: Accept, Maybe and Decline; clicking it opens the app on that day.
///
/// # Errors
///
/// [`Refused`] where the SDK's builder throws.
pub fn invitation(toast: &InvitationToast) -> Result<Toast, Refused> {
    let id = pair("id", &argument(&toast.key));
    let title = format!("Invitation: {}", toast.title);
    let from = toast
        .from
        .as_deref()
        .filter(|f| !f.is_empty())
        .map(|f| format!("From {f}"));
    let mut texts = vec![title.as_str(), toast.when.as_str()];
    texts.extend(from.as_deref());
    let actions: String = [
        ("Accept", "accepted"),
        ("Maybe", "tentative"),
        ("Decline", "declined"),
    ]
    .iter()
    .map(|(label, response)| button(label, &format!("action=rsvp;{id};response={response}")))
    .collect();
    let xml = payload("", &format!("action=invite;{id}"), &texts, &actions);
    // The key's last 64 UTF-16 units, as C#'s `Key[^64..]` takes them.
    let key: Vec<u16> = toast.key.encode_utf16().collect();
    let tag = key[key.len().saturating_sub(64)..].to_vec();
    finish(xml, tag, "invitations")
}

/// `ShowNotice`: a title and a line; clicking it opens the app.
///
/// # Errors
///
/// [`Refused`] where the SDK's builder throws.
pub fn notice(title: &str, text: &str) -> Result<Toast, Refused> {
    finish(
        payload("", "action=open", &[title, text], ""),
        Vec::new(),
        "",
    )
}

/// What a click on a notification says, from the arguments and inputs Windows hands over: the SDK's
/// `AppNotificationActivatedEventArgs` read as C#'s `NotificationService.Parse` reads them.
pub fn parse_click(arguments: &str, inputs: &[(String, String)]) -> NotificationAction {
    // Every ';' ends a pair and the first '=' splits it; a pair without one is a key with an empty value. A key given
    // twice keeps its last value, as the SDK's map does.
    let arguments: HashMap<String, String> = arguments
        .split(';')
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (decode(key), decode(value)),
            None => (decode(pair), String::new()),
        })
        .collect();
    let snooze = inputs.iter().rev().find(|(key, _)| key == "snooze");
    NotificationAction {
        action: arguments
            .get("action")
            .cloned()
            .unwrap_or_else(|| "open".to_owned()),
        id: arguments.get("id").cloned(),
        snooze_choice: snooze.map(|(_, value)| value.clone()),
        response: arguments.get("response").cloned(),
    }
}

/// The SDK's toast layout, with no timestamp, duration, images, audio or button styles (the app uses none).
fn payload(scenario: &str, launch: &str, texts: &[&str], actions: &str) -> String {
    let texts: String = texts
        .iter()
        .map(|t| format!("<text>{}</text>", xml(t)))
        .collect();
    let actions = if actions.is_empty() {
        String::new()
    } else {
        format!("<actions>{actions}</actions>")
    };
    format!(
        "<toast{scenario} launch='{launch}'><visual><binding template='ToastGeneric'>{texts}</binding></visual>\
         {actions}</toast>"
    )
}

/// The SDK's size check, then the XML check its builder makes (Windows' own XML parser, as it uses).
fn finish(xml: String, tag: Vec<u16>, group: &'static str) -> Result<Toast, Refused> {
    let units = xml.encode_utf16().count();
    if units > MAX_PAYLOAD {
        return Err(Refused::TooLong(units));
    }
    XmlDocument::new()
        .and_then(|document| document.LoadXml(&HSTRING::from(&xml)))
        .map_err(Refused::BadXml)?;
    Ok(Toast { xml, tag, group })
}

/// A button. The SDK 2.6.5 writes its label as it is, so in the C# app a label with `&`, `<` or `'` is no XML and the
/// reminder is never shown; here those three are escaped and control characters dropped (decided 2026-12-11).
/// Other characters are written as the SDK writes them.
fn button(label: &str, arguments: &str) -> String {
    let mut content = String::with_capacity(label.len());
    for c in label.chars().filter(|&c| !dropped(c)) {
        match c {
            '&' => content += "&amp;",
            '<' => content += "&lt;",
            '\'' => content += "&apos;",
            _ => content.push(c),
        }
    }
    format!("<action content='{content}' arguments='{arguments}'/>")
}

/// An argument's `key=value`, or the key alone when the value is empty, as the SDK writes it.
fn pair(key: &str, value: &str) -> String {
    if value.is_empty() {
        key.to_owned()
    } else {
        format!("{key}={value}")
    }
}

/// An argument's value: `%`, `;` and `=` percent-escaped, then XML's five characters as entities.
fn argument(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '%' => escaped += "%25",
            ';' => escaped += "%3B",
            '=' => escaped += "%3D",
            _ => push_xml(&mut escaped, c),
        }
    }
    escaped
}

/// Text with XML's five characters as entities, and without the control characters XML can't hold (decided
/// 2026-12-11; with them, the C# app's builder throws and the reminder is never shown).
fn xml(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars().filter(|&c| !dropped(c)) {
        push_xml(&mut escaped, c);
    }
    escaped
}

/// A control character XML can't hold: all below U+0020 but tab, line feed and carriage return.
fn dropped(c: char) -> bool {
    c < ' ' && !matches!(c, '\t' | '\n' | '\r')
}

fn push_xml(escaped: &mut String, c: char) {
    match c {
        '&' => escaped.push_str("&amp;"),
        '"' => escaped.push_str("&quot;"),
        '<' => escaped.push_str("&lt;"),
        '>' => escaped.push_str("&gt;"),
        '\'' => escaped.push_str("&apos;"),
        _ => escaped.push(c),
    }
}

/// The SDK's `Decode`: `%25`, `%3B` and `%3D` back to their characters (upper case only); anything else as it is.
fn decode(value: &str) -> String {
    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;
    while let Some(c) = rest.chars().next() {
        let escaped = match rest.get(..3) {
            Some("%25") => Some('%'),
            Some("%3B") => Some(';'),
            Some("%3D") => Some('='),
            _ => None,
        };
        if let Some(e) = escaped {
            decoded.push(e);
            rest = &rest[3..];
        } else {
            decoded.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    decoded
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn clicks_measured_on_2026_12_10() {
        let snooze = parse_click("action=snooze;id=spike-a", &inputs(&[("snooze", "1")]));
        assert_eq!(snooze.action, "snooze");
        assert_eq!(snooze.id.as_deref(), Some("spike-a"));
        assert_eq!(snooze.snooze_choice.as_deref(), Some("1"));
        assert_eq!(snooze.response, None);
        let dismiss = parse_click("action=dismiss;id=spike-b", &inputs(&[("snooze", "5")]));
        assert_eq!(
            (dismiss.action.as_str(), dismiss.snooze_choice.as_deref()),
            ("dismiss", Some("5"))
        );
        let open = parse_click("action=open", &[]);
        assert_eq!((open.action.as_str(), open.id), ("open", None));
    }

    #[test]
    fn decoding_follows_the_sdk() {
        // No action reads as "open"; a key alone has an empty value; only the first '=' splits.
        let click = parse_click("id;response=a=b", &[]);
        assert_eq!(click.action, "open");
        assert_eq!(click.id.as_deref(), Some(""));
        assert_eq!(click.response.as_deref(), Some("a=b"));
        // Escapes are upper case only, and decoded once.
        let click = parse_click("action=x;id=%3B%3D%25%3b%253B", &[]);
        assert_eq!(click.id.as_deref(), Some(";=%%3b%3B"));
        // The later of two keys wins; an empty string is one empty key.
        assert_eq!(parse_click("id=a;id=b", &[]).id.as_deref(), Some("b"));
        assert_eq!(parse_click("", &[]).action, "open");
        // The last snooze input wins, as the SDK's map keeps it.
        let click = parse_click(
            "action=snooze",
            &inputs(&[("snooze", "1"), ("snooze", "15")]),
        );
        assert_eq!(click.snooze_choice.as_deref(), Some("15"));
    }

    #[test]
    fn escaping_round_trips() {
        for value in ["a;b=c%d", "%3B%25", "", "zespół 🎉"] {
            assert_eq!(decode(&argument(value).replace("&amp;", "&")), value);
        }
    }

    fn reminder_with(title: &str, join_label: Option<&str>, offer_snooze: bool) -> ReminderToast {
        ReminderToast {
            id: "0123456789ABCDEF".to_owned(),
            title: title.to_owned(),
            when: "Now".to_owned(),
            detail: None,
            join_label: join_label.map(str::to_owned),
            keep_on_screen: false,
            offer_snooze,
        }
    }

    #[test]
    fn snooze_choices_are_listed_by_time() {
        // Decided 2026-12-11; the C# app lists 1, 10, 15, 5 minutes.
        let xml = reminder(&reminder_with("Team sync", None, true))
            .unwrap()
            .xml;
        let values: Vec<&str> = xml
            .split("<selection id='")
            .skip(1)
            .map(|rest| &rest[..rest.find('\'').unwrap()])
            .collect();
        assert_eq!(values, ["1", "5", "10", "15", "start"]);
        assert!(xml.contains("defaultInput='5'"));
    }

    #[test]
    fn a_join_label_with_xml_characters_shows() {
        // Decided 2026-12-11; the C# app's builder throws on these and the reminder is never shown.
        for (label, content) in [
            ("Join A&B", "Join A&amp;B"),
            ("Join <now>", "Join &lt;now>"),
            ("Join A's", "Join A&apos;s"),
            ("Join \"A\" >", "Join \"A\" >"),
        ] {
            let xml = reminder(&reminder_with("Team sync", Some(label), false))
                .unwrap_or_else(|e| panic!("{label}: {e}"))
                .xml;
            assert!(
                xml.contains(&format!(
                    "<action content='{content}' arguments='action=join;"
                )),
                "{xml}"
            );
        }
    }

    #[test]
    fn control_characters_are_dropped_from_every_text() {
        // Decided 2026-12-11; the C# app's builder throws on them and the notification is never shown.
        let messy = "a\u{1}b\u{b}c\u{1f}d\te\nf\rg\u{7f}h";
        let kept = "abcd\te\nf\rg\u{7f}h";
        let toast = ReminderToast {
            detail: Some(messy.to_owned()),
            when: messy.to_owned(),
            ..reminder_with(messy, Some(messy), false)
        };
        let xml = reminder(&toast).unwrap().xml;
        assert_eq!(
            xml.matches(&format!("<text>{kept}</text>")).count(),
            3,
            "{xml}"
        );
        assert!(xml.contains(&format!("<action content='{kept}'")), "{xml}");
        let invitation = invitation(&InvitationToast {
            key: "k".to_owned(),
            title: messy.to_owned(),
            when: messy.to_owned(),
            from: Some(messy.to_owned()),
        })
        .unwrap()
        .xml;
        assert!(invitation.contains(&format!(
            "<text>Invitation: {kept}</text><text>{kept}</text><text>From {kept}</text>"
        )));
        assert!(
            notice(messy, messy)
                .unwrap()
                .xml
                .contains(&format!("<text>{kept}</text><text>{kept}</text>"))
        );
    }
}

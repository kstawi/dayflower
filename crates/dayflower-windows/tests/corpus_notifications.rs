// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden file tests/corpus/notifications.json, recorded from the Windows App SDK 2.6.5's builder with the C#
//! `NotificationService`'s calls by `dayflower-dev record-corpus`: every reminder, invitation and notice must give the
//! same payload, tag and group, or be refused where the SDK threw; and every argument in a payload must read back as
//! the value it was written from.
#![cfg(windows)]

use dayflower_services::platform::{InvitationToast, ReminderToast};
use dayflower_windows::notifications::payload::{self, Refused, Toast};
use serde_json::Value;

const CORPUS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/notifications.json"
);

fn text(value: &Value, field: &str) -> String {
    value[field]
        .as_str()
        .unwrap_or_else(|| panic!("{field} in {value}"))
        .to_owned()
}

fn optional(value: &Value, field: &str) -> Option<String> {
    value.get(field).and_then(Value::as_str).map(str::to_owned)
}

fn flag(value: &Value, field: &str) -> bool {
    value[field]
        .as_bool()
        .unwrap_or_else(|| panic!("{field} in {value}"))
}

fn reminder(value: &Value) -> ReminderToast {
    ReminderToast {
        id: text(value, "id"),
        title: text(value, "title"),
        when: text(value, "when"),
        detail: optional(value, "detail"),
        join_label: optional(value, "join_label"),
        keep_on_screen: flag(value, "keep_on_screen"),
        offer_snooze: flag(value, "offer_snooze"),
    }
}

fn invitation(value: &Value) -> InvitationToast {
    InvitationToast {
        key: text(value, "key"),
        title: text(value, "title"),
        when: text(value, "when"),
        from: optional(value, "from"),
    }
}

fn build(case: &Value) -> Result<Toast, Refused> {
    if let Some(toast) = case.get("reminder") {
        payload::reminder(&reminder(toast))
    } else if let Some(toast) = case.get("invitation") {
        payload::invitation(&invitation(toast))
    } else {
        let notice = &case["notice"];
        payload::notice(&text(notice, "title"), &text(notice, "text"))
    }
}

/// The HRESULT C# saw, from "COMException 0xC00CE50D".
fn recorded_code(error: &str) -> u32 {
    let hex = error
        .rsplit("0x")
        .next()
        .unwrap_or_else(|| panic!("{error}"));
    u32::from_str_radix(hex, 16).unwrap_or_else(|e| panic!("{error}: {e}"))
}

fn refused_code(refused: &Refused) -> u32 {
    match refused {
        Refused::TooLong(_) => 0x8000_4005, // E_FAIL, as the SDK throws it
        Refused::BadXml(error) => error.code().0.cast_unsigned(),
    }
}

fn recorded_tag(case: &Value) -> Vec<u16> {
    if let Some(units) = case.get("tag_utf16").and_then(Value::as_array) {
        units
            .iter()
            .map(|u| u16::try_from(u.as_u64().expect("a unit")).expect("a UTF-16 unit"))
            .collect()
    } else {
        optional(case, "tag")
            .unwrap_or_default()
            .encode_utf16()
            .collect()
    }
}

fn cases() -> Vec<Value> {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(CORPUS).expect("the golden file is there"))
            .expect("the golden file is JSON");
    let cases = corpus["cases"].as_array().expect("a list of cases").clone();
    assert!(
        cases.len() >= 42,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );
    cases
}

/// The C# app's Snooze choices, sorted as text by the SDK, and the Rust app's, by time (decided 2026-12-11).
const CSHARP_SNOOZE: &str = "<selection id='1' content='1 minute'/><selection id='10' content='10 minutes'/>\
<selection id='15' content='15 minutes'/><selection id='5' content='5 minutes'/>";
const DECIDED_SNOOZE: &str = "<selection id='1' content='1 minute'/><selection id='5' content='5 minutes'/>\
<selection id='10' content='10 minutes'/><selection id='15' content='15 minutes'/>";

/// Reminders the C# app's builder refuses and the Rust app shows (decided 2026-12-11): a Join label with `&`, `<` or
/// `'` escaped, and control characters dropped from the text. Each payload written out.
const DECIDED: [(&str, &str); 4] = [
    (
        "reminder: & in the Join label",
        "<toast launch='action=open;id=0123456789ABCDEF'><visual><binding template='ToastGeneric'><text>Team sync</text>\
<text>Now</text></binding></visual><actions><action content='Join A&amp;B' arguments='action=join;id=0123456789ABCDEF'/>\
<action content='Dismiss' arguments='action=dismiss;id=0123456789ABCDEF'/></actions></toast>",
    ),
    (
        "reminder: < in the Join label",
        "<toast launch='action=open;id=0123456789ABCDEF'><visual><binding template='ToastGeneric'><text>Team sync</text>\
<text>Now</text></binding></visual><actions><action content='Join &lt;now>' arguments='action=join;id=0123456789ABCDEF'/>\
<action content='Dismiss' arguments='action=dismiss;id=0123456789ABCDEF'/></actions></toast>",
    ),
    (
        "reminder: ' in the Join label",
        "<toast launch='action=open;id=0123456789ABCDEF'><visual><binding template='ToastGeneric'><text>Team sync</text>\
<text>Now</text></binding></visual><actions><action content='Join A&apos;s' arguments='action=join;id=0123456789ABCDEF'/>\
<action content='Dismiss' arguments='action=dismiss;id=0123456789ABCDEF'/></actions></toast>",
    ),
    (
        "reminder: a control character in the title",
        "<toast launch='action=open;id=0123456789ABCDEF'><visual><binding template='ToastGeneric'><text>Teamsync</text>\
<text>Now</text></binding></visual><actions>\
<action content='Dismiss' arguments='action=dismiss;id=0123456789ABCDEF'/></actions></toast>",
    ),
];

fn group(name: &str, case: &Value) -> &'static str {
    match optional(case, "group").as_deref() {
        Some("reminders") => "reminders",
        Some("invitations") => "invitations",
        None => "",
        Some(other) => panic!("{name}: group {other}"),
    }
}

#[test]
fn every_recorded_notification_is_built_as_the_sdk_built_it() {
    let (mut differences, mut decided) = (Vec::new(), 0);
    for case in cases() {
        let name = text(&case, "name");
        let built = build(&case);
        if let Some((_, xml)) = DECIDED.iter().find(|(decided, _)| *decided == name) {
            // C# refused it; the Rust app shows it.
            assert!(
                optional(&case, "error").is_some(),
                "{name}: C# no longer refuses it"
            );
            let want = Toast {
                xml: (*xml).to_owned(),
                tag: "0123456789ABCDEF".encode_utf16().collect(),
                group: "reminders",
            };
            match built {
                Ok(toast) if toast == want => decided += 1,
                other => differences.push(format!("{name}: decided {want:?}, Rust {other:?}")),
            }
            continue;
        }
        match (built, optional(&case, "error")) {
            (Ok(toast), None) => {
                let recorded = text(&case, "payload");
                let xml = if recorded.contains(CSHARP_SNOOZE) {
                    decided += 1;
                    recorded.replace(CSHARP_SNOOZE, DECIDED_SNOOZE)
                } else {
                    recorded
                };
                let want = Toast {
                    xml,
                    tag: recorded_tag(&case),
                    group: group(&name, &case),
                };
                if toast != want {
                    differences.push(format!("{name}\n  C#:   {want:?}\n  Rust: {toast:?}"));
                }
            }
            (Err(refused), Some(error)) => {
                if refused_code(&refused) != recorded_code(&error) {
                    differences.push(format!("{name}: C# threw {error}, Rust refused: {refused}"));
                }
            }
            (Ok(toast), Some(error)) => {
                differences.push(format!(
                    "{name}: C# threw {error}, Rust built {}",
                    toast.xml
                ));
            }
            (Err(refused), None) => {
                differences.push(format!("{name}: C# built it, Rust refused: {refused}"));
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    // Every Snooze list and the four refused reminders above.
    assert_eq!(decided, 8, "decided differences met");
}

/// The XML-escaped value of each `name='...'` attribute, read back as Windows' XML parser hands it over.
fn attributes(xml: &str, name: &str) -> Vec<String> {
    let marker = format!(" {name}='");
    xml.match_indices(&marker)
        .map(|(at, _)| {
            let rest = &xml[at + marker.len()..];
            let value = &rest[..rest.find('\'').expect("a closing quote")];
            value
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&apos;", "'")
                .replace("&amp;", "&")
        })
        .collect()
}

#[test]
fn every_recorded_argument_reads_back_as_written() {
    let mut checked = 0;
    for case in cases() {
        let Some(xml) = optional(&case, "payload") else {
            continue;
        };
        let name = text(&case, "name");
        let id = case
            .get("reminder")
            .map(|r| text(r, "id"))
            .or_else(|| case.get("invitation").map(|i| text(i, "key")));
        let clicks: Vec<String> = attributes(&xml, "launch")
            .into_iter()
            .chain(attributes(&xml, "arguments"))
            .collect();
        for arguments in clicks {
            let click = payload::parse_click(&arguments, &[]);
            assert!(
                ["open", "join", "snooze", "dismiss", "invite", "rsvp"]
                    .contains(&click.action.as_str()),
                "{name}: {arguments}"
            );
            assert_eq!(click.id, id, "{name}: {arguments}");
            if click.action == "rsvp" {
                assert!(
                    ["accepted", "tentative", "declined"]
                        .contains(&click.response.as_deref().unwrap_or("")),
                    "{name}: {arguments}"
                );
            } else {
                assert_eq!(click.response, None, "{name}: {arguments}");
            }
            checked += 1;
        }
    }
    assert!(checked >= 98, "only {checked} arguments read back");
}

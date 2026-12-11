// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files recorded from C# by `tools/Dayflower.DevTool/CorpusApp.cs`: settings.json
//! (`tests/corpus/app-settings.json`), reminders.json and invitations.json (`app-state.json`), and copies of small
//! pieces of the app's logic (`app-logic.json`). Every case must come out the same in Rust, apart from those the
//! project owner decided (docs/RUST-PORT.md, section 8), listed in `DECIDED` with the decision; each of those is
//! checked to give the decided result instead.

use std::collections::BTreeMap;

use dayflower_core::display::LocalSpan;
use jiff::ZonedDateTime;
use serde_json::Value;

use super::common::{TestCulture, TestPlatform, clock, moment};
use crate::json;
use crate::reminders::{id_of, snooze_until, when};
use crate::settings::{AppSettings, Theme, WorldClockEntry};
use crate::state::{InvitationState, ReminderState};

/// 2026-12-11, accepted difference: a value C# never writes, put in by hand, reads as that setting's default.
const HAND_EDIT: &str = "2026-12-11: a hand-edited value C# never writes reads as the default";

/// 2026-12-11, decided by the project owner (hand-edited files): a world-clock list with a broken entry reads as an
/// empty list; reminders.json or invitations.json holding values C# never writes reads as empty.
/// The same entry, as extended: "a settings value written in a form the C# app never writes (such as a whole number
/// written "-0.0") reads as that setting's default". serde_json reads "-0", which .NET reads as 0, as the same float.
const UNWRITTEN_FORM: &str =
    "2026-12-11: a value in a form C# never writes reads as the setting's default";

const HAND_EDITED_FILES: &str =
    "2026-12-11: a broken world-clock entry empties the list; a broken state file reads as empty";

/// 2026-12-07: the Rust app's dates end where jiff's do, late on 30 December 9999.
const LAST_DATE: &str = "2026-12-07: dates end at jiff's last moment, late on 30 December 9999";

/// The cases decided to differ from C#, with the decision.
const DECIDED: &[(&str, &str)] = &[
    ("write: a theme with no name", HAND_EDIT),
    ("read: theme \"dark,light\"", HAND_EDIT),
    ("read: theme \"Dark, Light\"", HAND_EDIT),
    ("read: theme \"-1\"", HAND_EDIT),
    ("read: theme 3", HAND_EDIT),
    ("read: theme 7", HAND_EDIT),
    ("read: theme -1", HAND_EDIT),
    ("read: workdayStartHour -0", UNWRITTEN_FORM),
    ("read: worldClocks null", HAND_EDITED_FILES),
    ("read: worldClocks [null]", HAND_EDITED_FILES),
    (
        "read: worldClocks [{\"zoneId\": null, \"label\": null}]",
        HAND_EDITED_FILES,
    ),
    ("read: a null dictionary", HAND_EDITED_FILES),
    ("read: a null set", HAND_EDITED_FILES),
    ("read: a null entry", HAND_EDITED_FILES),
    (
        "write: moments with their own offsets and fractions",
        LAST_DATE,
    ),
    (
        "read: the moment \"9999-12-31T23:59:59.9999999+00:00\"",
        LAST_DATE,
    ),
];

fn corpus(name: &str) -> Vec<Value> {
    let path = format!(
        "{}/../../tests/corpus/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"].as_array().expect("a list of cases").clone()
}

fn bytes(case: &Value) -> Vec<u8> {
    match (case["text"].as_str(), case["hex"].as_str()) {
        (Some(text), _) => text.as_bytes().to_vec(),
        (None, Some(hex)) => (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect(),
        (None, None) => panic!("a read case has a text or bytes"),
    }
}

/// What Rust should hold for the settings a case lists: C#'s, or the default where a hand edit put in a value C#
/// never writes. The reason, when it isn't C#'s.
fn settings(values: &Value) -> (AppSettings, Option<&'static str>) {
    let int = |name: &str| i32::try_from(values[name].as_i64().unwrap()).unwrap();
    let flag = |name: &str| values[name].as_bool().unwrap();
    let text = |name: &str| values[name].as_str().map(str::to_owned);
    let mut decided = None;
    let theme = match values["theme"].as_str().unwrap() {
        "System" => Theme::System,
        "Light" => Theme::Light,
        "Dark" => Theme::Dark,
        _ => {
            decided = Some(HAND_EDIT);
            Theme::System
        }
    };
    let clocks: Option<Vec<WorldClockEntry>> =
        values["world_clocks"].as_array().and_then(|clocks| {
            clocks
                .iter()
                .map(|c| {
                    Some(WorldClockEntry {
                        zone_id: c.get("zone_id")?.as_str()?.to_owned(),
                        label: c.get("label")?.as_str()?.to_owned(),
                    })
                })
                .collect()
        });
    let world_clocks = clocks.unwrap_or_else(|| {
        decided = Some(HAND_EDITED_FILES);
        Vec::new()
    });
    let settings = AppSettings {
        theme,
        workday_start_hour: int("workday_start_hour"),
        workday_end_hour: int("workday_end_hour"),
        join_lead_minutes: int("join_lead_minutes"),
        starting_now_alert: flag("starting_now_alert"),
        keep_reminders_on_screen: flag("keep_reminders_on_screen"),
        last_calendar: text("last_calendar"),
        default_calendar: text("default_calendar"),
        show_declined_events: flag("show_declined_events"),
        invitation_notifications: flag("invitation_notifications"),
        world_clocks,
        run_in_background: flag("run_in_background"),
        background_notice_shown: flag("background_notice_shown"),
    };
    (settings, decided)
}

/// Runs `check` on every case: it gives the reason a case differs from C#, if it does, which must be the one listed
/// in `DECIDED`; failures are gathered.
fn check_all(
    cases: &[Value],
    check: impl Fn(&Value) -> Result<Option<&'static str>, String>,
) -> usize {
    let mut failures = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let listed = DECIDED
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, why)| *why);
        match check(case) {
            Err(why) => failures.push(format!("{name}: {why}")),
            Ok(decided) if decided != listed => {
                failures.push(format!(
                    "{name}: differs by {decided:?}, listed as {listed:?}"
                ));
            }
            Ok(_) => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    cases.len()
}

#[test]
fn settings_json_is_written_and_read_as_csharp_does() {
    let cases = corpus("app-settings");
    let count = check_all(&cases, |case| {
        let (mut expected, mut decided) = settings(&case["settings"]);
        if case["name"] == "read: workdayStartHour -0" {
            expected.workday_start_hour = AppSettings::default().workday_start_hour;
            decided = Some(UNWRITTEN_FORM);
        }
        let saved = case["saved"].as_str().unwrap();
        if case["text"].is_null() && case["hex"].is_null() {
            // A write case; what's written must also read back the same.
            if decided.is_some() {
                // Rust can't hold what C# wrote; reading it gives the default.
                let read = AppSettings::from_json(saved).map_err(|_| "can't read C#'s file")?;
                return (read == expected)
                    .then_some(decided)
                    .ok_or(format!("read {read:?}"));
            }
            let written = expected.to_json();
            if written != saved {
                return Err(format!("wrote {written:?}"));
            }
            let read = AppSettings::from_json(&written).map_err(|_| "can't read it back")?;
            return (read == expected)
                .then_some(None)
                .ok_or(format!("read back {read:?}"));
        }

        let folder = temp_folder();
        std::fs::write(folder.join("settings.json"), bytes(case)).unwrap();
        let read = AppSettings::load(&folder);
        let text = json::read_file(&folder.join("settings.json"))
            .unwrap()
            .unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let failed = AppSettings::from_json(&text).is_err();
        let threw = case["threw"].as_str();
        if failed != threw.is_some() {
            return Err(format!("failed: {failed}, C# threw {threw:?}"));
        }
        if read != expected {
            return Err(format!("read {read:?}"));
        }
        let written = read.to_json();
        let wanted = if decided.is_some() {
            expected.to_json()
        } else {
            saved.to_owned()
        };
        (written == wanted)
            .then_some(decided)
            .ok_or(format!("saved {written:?}"))
    });
    assert_eq!(count, 105);
}

/// The values of a moment dictionary as C# listed them: [key, moment with all seven digits of its ticks], sorted. A
/// `null` dictionary, which C# never writes, marks the case decided: the whole file reads as empty.
fn moments(values: &Value, decided: &mut Option<&'static str>) -> Vec<(String, String)> {
    let Some(pairs) = values.as_array() else {
        *decided = Some(HAND_EDITED_FILES);
        return Vec::new();
    };
    let mut result: Vec<(String, String)> = pairs
        .iter()
        .map(|pair| {
            (
                pair[0].as_str().unwrap().to_owned(),
                pair[1].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    result.sort();
    result
}

/// A set as C# listed it. A `null` set or entry, which C# never writes, marks the case decided: the whole file reads
/// as empty.
fn set(values: &Value, decided: &mut Option<&'static str>) -> Vec<String> {
    let Some(entries) = values.as_array() else {
        *decided = Some(HAND_EDITED_FILES);
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|v| {
            let entry = v.as_str().map(str::to_owned);
            if entry.is_none() {
                *decided = Some(HAND_EDITED_FILES);
            }
            entry
        })
        .collect()
}

/// A decided state case: the file Rust reads as unreadable, so the state starts empty.
fn read_as_empty(
    read: Result<impl std::fmt::Debug, crate::json::Unreadable>,
) -> Result<Option<&'static str>, String> {
    match read {
        Err(_) => Ok(Some(HAND_EDITED_FILES)),
        Ok(state) => Err(format!(
            "read {state:?}, where the file should read as unreadable, so empty"
        )),
    }
}

fn ticks_text(at: &ZonedDateTime) -> String {
    let text = json::moment(at);
    // C#'s listing writes every digit of the ticks; ours drops trailing zeros and the point. Put them back.
    let (clock, offset) = text.split_at(text.len() - 6);
    let (whole, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    format!("{whole}.{fraction:0<7}{offset}")
}

/// Two compact files with the same entries: exact when each dictionary has at most one entry (key order may differ
/// from C#'s otherwise, which is fine: docs/RUST-PORT.md section 2), and the same values either way.
fn same_file(written: &str, expected: &str) -> Result<(), String> {
    let parsed = |text: &str| serde_json::from_str::<Value>(text).unwrap();
    let one_each = parsed(expected)
        .as_object()
        .unwrap()
        .values()
        .all(|v| v.as_object().is_none_or(|m| m.len() <= 1));
    if (one_each && written != expected) || parsed(written) != parsed(expected) {
        return Err(format!("wrote {written:?}"));
    }
    Ok(())
}

fn reminders_case(case: &Value) -> Result<Option<&'static str>, String> {
    let mut decided = None;
    let shown = moments(&case["shown"], &mut decided);
    let snoozed = moments(&case["snoozed"], &mut decided);
    if decided.is_some() {
        return read_as_empty(ReminderState::from_json(case["text"].as_str().unwrap()));
    }
    let state = match case["text"].as_str() {
        Some(text) => {
            let read = ReminderState::from_json(text);
            let threw = case["threw"].as_str();
            if read.is_err() != threw.is_some() {
                // A moment past jiff's last can't be read, where C# reads it.
                if read.is_err() && shown.iter().any(|(_, at)| at.starts_with("9999-12-31")) {
                    return Ok(Some(LAST_DATE));
                }
                return Err(format!("read {read:?}, C# threw {threw:?}"));
            }
            read.unwrap_or_default()
        }
        None => return written(case, &shown, &snoozed),
    };
    let listed = |values: &BTreeMap<String, ZonedDateTime>| {
        values
            .iter()
            .map(|(k, at)| (k.clone(), ticks_text(at)))
            .collect::<Vec<_>>()
    };
    if listed(&state.shown) != shown || listed(&state.snoozed) != snoozed {
        return Err(format!("read {state:?}"));
    }
    if decided.is_none() {
        same_file(&state.to_json(), case["saved"].as_str().unwrap())?;
    }
    Ok(decided)
}

/// A write case: the state from the values listed, written and compared with C#'s file. An entry past jiff's last
/// moment can't be held (decided 2026-12-07): it's left out of both sides, and the rest is still compared.
fn written(
    case: &Value,
    shown: &[(String, String)],
    snoozed: &[(String, String)],
) -> Result<Option<&'static str>, String> {
    let mut past = Vec::new();
    let mut state_of = |pairs: &[(String, String)]| -> BTreeMap<String, ZonedDateTime> {
        pairs
            .iter()
            .filter_map(|(key, at)| match moment(at) {
                Some(at) => Some((key.clone(), at)),
                None => {
                    past.push(key.clone());
                    None
                }
            })
            .collect()
    };
    let state = ReminderState {
        shown: state_of(shown),
        snoozed: state_of(snoozed),
    };
    let mut expected: Value = serde_json::from_str(case["saved"].as_str().unwrap()).unwrap();
    for map in expected.as_object_mut().unwrap().values_mut() {
        let map = map.as_object_mut().unwrap();
        for key in &past {
            map.remove(key);
        }
    }
    let written = state.to_json();
    if past.is_empty() {
        same_file(&written, case["saved"].as_str().unwrap())?;
    } else if serde_json::from_str::<Value>(&written).unwrap() != expected {
        return Err(format!("wrote {written:?}"));
    }
    Ok((!past.is_empty()).then_some(LAST_DATE))
}

fn invitations_case(case: &Value) -> Result<Option<&'static str>, String> {
    let mut decided = None;
    let expected = InvitationState {
        known: set(&case["known"], &mut decided),
        seeded: set(&case["seeded"], &mut decided),
    };
    if decided.is_some() {
        return read_as_empty(InvitationState::from_json(case["text"].as_str().unwrap()));
    }
    let state = match case["text"].as_str() {
        Some(text) => {
            let read = InvitationState::from_json(text);
            let threw = case["threw"].as_str();
            if read.is_err() != threw.is_some() {
                return Err(format!("read {read:?}, C# threw {threw:?}"));
            }
            read.unwrap_or_default()
        }
        None => expected.clone(),
    };
    if state != expected {
        return Err(format!("read {state:?}"));
    }
    // Sets are written in C#'s order, so the text is exact.
    let written = state.to_json();
    if decided.is_none() && written != case["saved"].as_str().unwrap() {
        return Err(format!("wrote {written:?}"));
    }
    Ok(decided)
}

#[test]
fn reminders_and_invitations_json_are_written_and_read_as_csharp_does() {
    let cases = corpus("app-state");
    let count = check_all(&cases, |case| {
        if case["file"] == "reminders" {
            reminders_case(case)
        } else {
            invitations_case(case)
        }
    });
    assert_eq!(count, 57);
}

#[test]
fn copied_logic_gives_what_csharp_gives() {
    let case = &corpus("app-logic")[0];
    let list = |name: &str| case[name].as_array().unwrap().clone();
    let text = |c: &Value, name: &str| c[name].as_str().unwrap().to_owned();

    let ids = list("ids");
    for c in &ids {
        assert_eq!(id_of(&text(c, "key")), text(c, "id"), "{c}");
    }

    let whens = list("when");
    for c in &whens {
        let span = LocalSpan {
            start: clock(&text(c, "start")),
            end: clock(&text(c, "end")),
            is_all_day: c["all_day"].as_bool().unwrap(),
        };
        let starting_now = c["starting_now"].as_bool().unwrap();
        assert_eq!(
            when(&span, starting_now, clock(&text(c, "now")), &TestCulture),
            text(c, "text"),
            "{c}"
        );
    }

    let snoozes = list("snooze");
    for c in &snoozes {
        let platform = TestPlatform::new(&text(c, "zone"), &text(c, "now"));
        let until =
            snooze_until(&*platform, clock(&text(c, "start")), c["choice"].as_str()).unwrap();
        assert_eq!(ticks_text(&until), text(c, "until"), "{c}");
    }

    let colors = list("colors");
    for c in &colors {
        let rgb = crate::parse_color(c["text"].as_str());
        assert_eq!(
            format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b),
            text(c, "color"),
            "{c}"
        );
    }

    assert_eq!(
        (ids.len(), whens.len(), snoozes.len(), colors.len()),
        (6, 57, 27, 28)
    );
}

fn temp_folder() -> std::path::PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!(
        "dayflower-services-golden-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

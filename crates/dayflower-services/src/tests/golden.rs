// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files recorded from C# by `tools/Dayflower.DevTool/CorpusApp.cs`: settings.json
//! (`tests/corpus/app-settings.json`), reminders.json and invitations.json (`app-state.json`), and copies of small
//! pieces of the app's logic (`app-logic.json`). Every case must come out the same in Rust, apart from those listed
//! in `PENDING` with the open question that settles them.

use serde_json::Value;

use dayflower_core::display::LocalSpan;

use super::common::{TestCulture, TestPlatform, clock};
use crate::json;
use crate::reminders::{id_of, snooze_until, when};
use crate::settings::{AppSettings, Theme, WorldClockEntry};
use crate::state::{InvitationState, ReminderState};

/// Cases whose C# result Rust can't hold, waiting for the owner's answer (docs/RUST-PORT.md, question Q8 of step 6:
/// files only a hand edit makes). Each is checked to still differ, so an answer that changes them is noticed.
const PENDING: &[&str] = &[
    "read: theme \"dark,light\"",
    "read: theme \"Dark, Light\"",
    "read: theme \"-1\"",
    "read: theme 3",
    "read: theme 7",
    "read: theme -1",
    "write: a theme with no name",
    "read: worldClocks null",
    "read: worldClocks [null]",
    "read: worldClocks [{\"zoneId\": null, \"label\": null}]",
    "read: a null dictionary",
    "read: a null set",
    "read: a null entry",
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

/// The settings a case lists, or `None` where Rust can't hold them.
fn settings(values: &Value) -> Option<AppSettings> {
    let int = |name: &str| i32::try_from(values[name].as_i64().unwrap()).unwrap();
    let flag = |name: &str| values[name].as_bool().unwrap();
    let text = |name: &str| values[name].as_str().map(str::to_owned);
    let mut clocks = Vec::new();
    for clock in values["world_clocks"].as_array()? {
        clocks.push(WorldClockEntry {
            zone_id: clock.get("zone_id")?.as_str()?.to_owned(),
            label: clock.get("label")?.as_str()?.to_owned(),
        });
    }
    Some(AppSettings {
        theme: match values["theme"].as_str().unwrap() {
            "System" => Theme::System,
            "Light" => Theme::Light,
            "Dark" => Theme::Dark,
            _ => return None,
        },
        workday_start_hour: int("workday_start_hour"),
        workday_end_hour: int("workday_end_hour"),
        join_lead_minutes: int("join_lead_minutes"),
        starting_now_alert: flag("starting_now_alert"),
        keep_reminders_on_screen: flag("keep_reminders_on_screen"),
        last_calendar: text("last_calendar"),
        default_calendar: text("default_calendar"),
        show_declined_events: flag("show_declined_events"),
        invitation_notifications: flag("invitation_notifications"),
        world_clocks: clocks,
        run_in_background: flag("run_in_background"),
        background_notice_shown: flag("background_notice_shown"),
    })
}

/// Cases the project owner decided differ from C# (docs/RUST-PORT.md, section 8), with the decision.
const DECIDED: &[(&str, &str)] = &[
    (
        "write: moments with their own offsets and fractions",
        "2026-12-07: dates end at jiff's last moment, late on 30 December 9999; a snooze until 31 December 9999 can't be held",
    ),
    (
        "read: the moment \"9999-12-31T23:59:59.9999999+00:00\"",
        "2026-12-07: the same; the file reads as broken, as one .NET can't read does",
    ),
];

/// Runs `check` on every case, gathering failures; a pending or decided case must fail, and is reported if it passes.
fn check_all(cases: &[Value], check: impl Fn(&Value) -> Result<(), String>) -> usize {
    let mut failures = Vec::new();
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let differs = PENDING.contains(&name) || DECIDED.iter().any(|(n, _)| *n == name);
        match (check(case), differs) {
            (Err(why), false) => failures.push(format!("{name}: {why}")),
            (Ok(()), true) => failures.push(format!("{name}: passes, so it no longer differs")),
            _ => {}
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    cases.len()
}

#[test]
fn settings_json_is_written_and_read_as_csharp_does() {
    let cases = corpus("app-settings");
    let count = check_all(&cases, |case| {
        let expected = settings(&case["settings"]).ok_or("C#'s settings can't be held")?;
        let threw = case["threw"].as_str();
        if case["text"].is_null() && case["hex"].is_null() {
            // A write case; what's written must also read back the same.
            let written = expected.to_json();
            if written != case["saved"].as_str().unwrap() {
                return Err(format!("wrote {written:?}"));
            }
            let read = AppSettings::from_json(&written).map_err(|_| "can't read it back")?;
            return (read == expected).then_some(()).ok_or(format!("read back {read:?}"));
        }
        let folder = temp_folder();
        std::fs::write(folder.join("settings.json"), bytes(case)).unwrap();
        let read = AppSettings::load(&folder);
        let failed = AppSettings::from_json(&json::read_file(&folder.join("settings.json")).unwrap().unwrap()).is_err();
        std::fs::remove_dir_all(&folder).unwrap();
        if failed != threw.is_some() {
            return Err(format!("failed: {failed}, C# threw {threw:?}"));
        }
        if read != expected {
            return Err(format!("read {read:?}"));
        }
        let saved = read.to_json();
        (saved == case["saved"].as_str().unwrap()).then_some(()).ok_or(format!("saved {saved:?}"))
    });
    assert_eq!(count, 105);
}

/// The values of a moment dictionary as C# listed them: [key, moment with all seven digits of its ticks].
fn moments(values: &Value) -> Option<Vec<(String, String)>> {
    let mut result: Vec<(String, String)> = values
        .as_array()?
        .iter()
        .map(|pair| {
            (
                pair[0].as_str().unwrap().to_owned(),
                pair[1].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    result.sort();
    Some(result)
}

fn ticks_text(at: &jiff::ZonedDateTime) -> String {
    let text = json::moment(at);
    // C#'s listing writes every digit of the ticks; ours drops trailing zeros and the point. Put them back.
    let (clock, offset) = text.split_at(text.len() - 6);
    let (whole, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    format!("{whole}.{fraction:0<7}{offset}")
}

/// Two compact files with the same entries: exact when each dictionary has at most one entry (key order may differ
/// from C#'s otherwise), and the same values either way.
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

#[test]
fn reminders_and_invitations_json_are_written_and_read_as_csharp_does() {
    let cases = corpus("app-state");
    let count = check_all(&cases, |case| {
        let text = case["text"].as_str();
        let threw = case["threw"].as_str();
        let saved = case["saved"].as_str().unwrap();
        if case["file"] == "reminders" {
            let state = match text {
                Some(text) => {
                    let read = ReminderState::from_json(text);
                    if read.is_err() != threw.is_some() {
                        return Err(format!("read {read:?}, C# threw {threw:?}"));
                    }
                    read.unwrap_or_default()
                }
                None => {
                    // A write case: build the state from the values listed.
                    let state_of = |values: &Value| {
                        moments(values)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|(k, at)| Some((k, json::parse_moment(&at)?)))
                            .collect::<Option<_>>()
                            .ok_or("a moment Rust can't hold")
                    };
                    ReminderState {
                        shown: state_of(&case["shown"])?,
                        snoozed: state_of(&case["snoozed"])?,
                    }
                }
            };
            let listed = |values: &std::collections::BTreeMap<String, jiff::ZonedDateTime>| {
                values.iter().map(|(k, at)| (k.clone(), ticks_text(at))).collect::<Vec<_>>()
            };
            let expected_shown = moments(&case["shown"]).ok_or("C#'s Shown is null")?;
            let expected_snoozed = moments(&case["snoozed"]).ok_or("C#'s Snoozed is null")?;
            if listed(&state.shown) != expected_shown || listed(&state.snoozed) != expected_snoozed {
                return Err(format!("read {state:?}"));
            }
            same_file(&state.to_json(), saved)
        } else {
            let list = |values: &Value| -> Option<Vec<String>> {
                values.as_array()?.iter().map(|v| v.as_str().map(str::to_owned)).collect()
            };
            let expected = InvitationState {
                known: list(&case["known"]).ok_or("C#'s Known can't be held")?,
                seeded: list(&case["seeded"]).ok_or("C#'s Seeded can't be held")?,
            };
            let state = match text {
                Some(text) => {
                    let read = InvitationState::from_json(text);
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
            (written == saved).then_some(()).ok_or(format!("wrote {written:?}"))
        }
    });
    assert_eq!(count, 57);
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
        let until = snooze_until(&*platform, clock(&text(c, "start")), c["choice"].as_str()).unwrap();
        assert_eq!(ticks_text(&until), text(c, "until"), "{c}");
    }

    let colors = list("colors");
    for c in &colors {
        let rgb = crate::parse_color(c["text"].as_str());
        assert_eq!(format!("#{:02x}{:02x}{:02x}", rgb.r, rgb.g, rgb.b), text(c, "color"), "{c}");
    }

    assert_eq!((ids.len(), whens.len(), snoozes.len(), colors.len()), (6, 57, 27, 28));
}

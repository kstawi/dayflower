// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The golden files tests/corpus/meetings-*.json, recorded from the C# `MeetingLinkDetector` and `MeetingLink` by
//! `dayflower-dev record-corpus` through their public calls: every link must come out the same in Rust, address,
//! parts and all.

mod common;

use dayflower_core::meetings::{self, MeetingLink, MeetingProvider};
use dayflower_core::model::{CalendarEvent, ConferenceEntryPoint, ConferenceInfo};
use serde_json::{Map, Value, json};

const FIND: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/meetings-find.json"
);
const RECOGNIZE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/meetings-recognize.json"
);
const ADDRESSES: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/meetings-uri.json"
);
const CHARACTERS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/corpus/meetings-chars.json"
);

/// The address `for_account` is asked for in every recorded link.
const SOMEONE: &str = "someone@example.com";

fn read(path: &str) -> Vec<Value> {
    let corpus: Value =
        serde_json::from_str(&std::fs::read_to_string(path).expect("the golden file is there"))
            .expect("the golden file is JSON");
    corpus["cases"].as_array().expect("a list of cases").clone()
}

fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
    value.get(field).and_then(Value::as_str)
}

fn event(case: &Value) -> CalendarEvent {
    let conference = case.get("conference").map(|conference| ConferenceInfo {
        solution_name: text(conference, "solution_name").map(str::to_owned),
        entry_points: conference["entry_points"]
            .as_array()
            .expect("entry points")
            .iter()
            .map(|p| ConferenceEntryPoint {
                kind: text(p, "type").expect("a type").to_owned(),
                uri: text(p, "uri").expect("a uri").to_owned(),
                label: None,
            })
            .collect(),
    });
    meeting_event(
        text(case, "location"),
        text(case, "description"),
        text(case, "hangout_link"),
        conference,
    )
}

fn meeting_event(
    location: Option<&str>,
    description: Option<&str>,
    hangout_link: Option<&str>,
    conference: Option<ConferenceInfo>,
) -> CalendarEvent {
    CalendarEvent {
        location: location.map(str::to_owned),
        description: description.map(str::to_owned),
        hangout_link: hangout_link.map(str::to_owned),
        conference,
        ..common::timed(
            "meeting",
            "2026-11-06T10:00:00+01:00",
            "2026-11-06T11:00:00+01:00",
            None,
            &[],
        )
    }
}

/// The link `find` gives for `uri` as the only video entry point, with no solution name.
fn link_in(uri: &str) -> Option<MeetingLink> {
    meetings::find(&meeting_event(
        None,
        None,
        None,
        Some(ConferenceInfo {
            solution_name: None,
            entry_points: vec![ConferenceEntryPoint {
                kind: "video".to_owned(),
                uri: uri.to_owned(),
                label: None,
            }],
        }),
    ))
}

/// A link as the golden files write it: empty parts left out, and `for_account` only where it differs from the link.
fn recorded(link: Option<&MeetingLink>) -> Value {
    let Some(link) = link else {
        return Value::Null;
    };

    let uri = &link.uri;
    let mut value = Map::new();
    value.insert("provider".into(), json!(format!("{:?}", link.provider)));
    value.insert("uri".into(), json!(uri.as_str()));
    value.insert("scheme".into(), json!(uri.scheme()));
    value.insert("host".into(), json!(uri.host()));
    value.insert("port".into(), json!(uri.port()));
    value.insert("absolute_path".into(), json!(uri.absolute_path()));
    let parts = [
        ("user_info", uri.user_info()),
        ("query", uri.query()),
        ("fragment", uri.fragment()),
    ];
    for (field, part) in parts {
        if !part.is_empty() {
            value.insert(field.into(), json!(part));
        }
    }
    value.insert("display_text".into(), json!(link.display_text()));
    match link.for_account(Some(SOMEONE)) {
        Ok(opened) if opened.as_str() == uri.as_str() => {}
        Ok(opened) => {
            value.insert("for_account".into(), json!(opened.as_str()));
        }
        Err(error) => {
            value.insert("for_account_error".into(), json!(error.to_string()));
        }
    }
    Value::Object(value)
}

/// An address's parts as "user info|host|port|path|query|fragment", as the character rows write them.
fn address_outcome(uri: &str) -> Option<String> {
    link_in(uri).map(|link| {
        let uri = link.uri;
        format!(
            "{}|{}|{}|{}|{}|{}",
            uri.user_info(),
            uri.host(),
            uri.port(),
            uri.absolute_path(),
            uri.query(),
            uri.fragment()
        )
    })
}

/// The link in a description as "provider|address|path", as the character rows write it.
fn text_outcome(description: &str) -> Option<String> {
    meetings::find(&meeting_event(None, Some(description), None, None)).map(|link| {
        format!(
            "{:?}|{}|{}",
            link.provider,
            link.uri.as_str(),
            link.uri.absolute_path()
        )
    })
}

fn report(file: &str, compared: usize, differences: &[String]) {
    eprintln!(
        "{file}: {compared} cases compared, {} different",
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

#[test]
fn links_found_in_events_match_csharp() {
    let cases = read(FIND);
    assert!(
        cases.len() >= 182,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in &cases {
        let name = text(case, "name").expect("a name");
        let rust = recorded(meetings::find(&event(case)).as_ref());
        if rust != case["link"] {
            differences.push(format!("{name}\n  C#:   {}\n  Rust: {rust}", case["link"]));
        }
    }
    report("meetings-find", cases.len(), &differences);
}

#[test]
fn recognized_links_and_their_accounts_match_csharp() {
    let cases = read(RECOGNIZE);
    assert!(
        cases.len() >= 117,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in &cases {
        let name = text(case, "name").expect("a name");
        let link = meetings::recognize(text(case, "url").expect("a url"));
        let rust = recorded(link.as_ref());
        if rust != case["link"] {
            differences.push(format!("{name}\n  C#:   {}\n  Rust: {rust}", case["link"]));
        }
        for account in case
            .get("accounts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let email = text(account, "email");
            let rust = link.as_ref().map(|link| link.for_account(email));
            let rust = match rust {
                Some(Ok(uri)) => json!({ "uri": uri.as_str() }),
                Some(Err(error)) => json!({ "error": error.to_string() }),
                None => Value::Null,
            };
            let mut csharp = account.clone();
            if let Some(fields) = csharp.as_object_mut() {
                fields.remove("email");
            }
            if rust != csharp {
                differences.push(format!(
                    "{name}, for {email:?}\n  C#:   {csharp}\n  Rust: {rust}"
                ));
            }
        }
    }
    report("meetings-recognize", cases.len(), &differences);
}

#[test]
fn addresses_read_as_dotnet_reads_them() {
    let cases = read(ADDRESSES);
    assert!(
        cases.len() >= 261,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let mut differences = Vec::new();
    for case in &cases {
        let uri = text(case, "uri").expect("a uri");
        let rust = recorded(link_in(uri).as_ref());
        if rust != case["link"] {
            differences.push(format!("{uri:?}\n  C#:   {}\n  Rust: {rust}", case["link"]));
        }
    }
    report("meetings-uri", cases.len(), &differences);
}

/// The provider names, the ASCII and percent-escape rows, the escaped-UTF-8 sweeps and the HTML entities.
#[test]
fn characters_in_addresses_read_as_dotnet_reads_them() {
    let rows = read(CHARACTERS);
    // The rows are found by their keys, so a file missing some would compare fewer cases and still pass.
    for (key, expected) in [("provider_name", 10), ("ascii", 128), ("text", 326)] {
        let found = rows.iter().filter(|row| row.get(key).is_some()).count();
        assert_eq!(
            found, expected,
            "{found} rows with {key:?}: was the golden file recorded in full?"
        );
    }
    let (mut compared, mut differences) = (0, Vec::new());
    let mut check = |what: String, csharp: Option<&str>, rust: Option<String>| {
        compared += 1;
        if rust.as_deref() != csharp {
            differences.push(format!("{what}\n  C#:   {csharp:?}\n  Rust: {rust:?}"));
        }
    };

    // Provider names.
    let any_uri = link_in("https://video.example.com/").expect("a link").uri;
    for row in rows.iter().filter(|row| row.get("provider_name").is_some()) {
        let link = MeetingLink {
            provider: provider(text(row, "provider").expect("a provider")),
            uri: any_uri.clone(),
        };
        let names = format!("{} / {}", link.provider_name(), link.join_label());
        let csharp = format!(
            "{} / {}",
            text(row, "provider_name").expect("a name"),
            text(row, "join_label").expect("a label")
        );
        check(format!("{:?}", link.provider), Some(&csharp), Some(names));
    }

    // Each ASCII character in each part of an address.
    for row in rows.iter().filter(|row| row.get("ascii").is_some()) {
        let c = char::from(u8::try_from(row["ascii"].as_u64().expect("a code")).expect("ASCII"));
        let templates = [
            ("host", format!("https://a{c}b.example/")),
            ("path", format!("https://video.example.com/a{c}b")),
            ("query", format!("https://video.example.com/?a{c}b")),
            ("fragment", format!("https://video.example.com/#a{c}b")),
            ("user_info", format!("https://a{c}b@video.example.com/")),
        ];
        for (part, uri) in templates {
            check(
                format!("{c:?} in the {part}: {uri:?}"),
                text(row, part),
                address_outcome(&uri),
            );
        }
        let description = format!("Join https://meet.jit.si/a{c}b now");
        check(
            format!("{c:?} in a link in a description: {description:?}"),
            text(row, "description"),
            text_outcome(&description),
        );
    }

    // HTML entities, and things like them, in a link in a description.
    for row in rows.iter().filter(|row| row.get("text").is_some()) {
        let entity = text(row, "text").expect("an entity");
        check(
            format!("{entity:?} in a link in a description"),
            text(row, "description"),
            text_outcome(&format!("Join https://meet.jit.si/a{entity}b now")),
        );
    }

    // Percent escapes: only those that don't come back as written are listed.
    let listed: Vec<&Value> = rows
        .iter()
        .filter(|row| row.get("escape").is_some())
        .collect();
    let escapes = (0..=0xFF_u8).flat_map(|byte| {
        let upper = format!("%{byte:02X}");
        let lower = upper.to_ascii_lowercase();
        if byte < 0x80 && lower != upper {
            vec![upper, lower]
        } else {
            vec![upper]
        }
    });
    for escape in escapes {
        let row = listed
            .iter()
            .find(|row| text(row, "escape") == Some(escape.as_str()));
        let parts = [
            (
                "path",
                format!("https://video.example.com/a{escape}b"),
                format!("/a{escape}b"),
            ),
            (
                "query",
                format!("https://video.example.com/?a{escape}b"),
                format!("?a{escape}b"),
            ),
            (
                "fragment",
                format!("https://video.example.com/#a{escape}b"),
                format!("#a{escape}b"),
            ),
            (
                "user_info",
                format!("https://a{escape}b@video.example.com/"),
                format!("a{escape}b"),
            ),
        ];
        for (part, uri, as_written) in parts {
            let csharp = row.map_or(Some(as_written.as_str()), |row| text(row, part));
            let rust = link_in(&uri).map(|link| match part {
                "path" => link.uri.absolute_path().to_owned(),
                "query" => link.uri.query().to_owned(),
                "fragment" => link.uri.fragment().to_owned(),
                _ => link.uri.user_info().to_owned(),
            });
            check(format!("{escape} in the {part}"), csharp, rust);
        }
    }

    // Escaped UTF-8 of each code point in each part: upper case, or as written where the sweeps say so.
    let sweeps = [
        "escaped path",
        "escaped query",
        "escaped fragment",
        "escaped user info",
    ];
    let runs = sweep_runs(&rows);
    for c in sampled_code_points(&runs) {
        let mut utf8 = [0; 4];
        let written: String = c
            .encode_utf8(&mut utf8)
            .bytes()
            .map(|byte| format!("%{byte:02x}"))
            .collect();
        let upper = written.to_ascii_uppercase();
        for (sweep, (prefix, suffix)) in sweeps.into_iter().zip([
            ("https://video.example.com/a", "b"),
            ("https://video.example.com/?a", "b"),
            ("https://video.example.com/#a", "b"),
            ("https://a", "b@video.example.com/"),
        ]) {
            let csharp = recorded_outcome(&runs, sweep, c).unwrap_or("upper");
            let link = link_in(&format!("{prefix}{written}{suffix}"));
            let part = link.as_ref().map(|link| match sweep {
                "escaped path" => link.uri.absolute_path(),
                "escaped query" => link.uri.query(),
                "escaped fragment" => link.uri.fragment(),
                _ => link.uri.user_info(),
            });
            let rust = match part.map(|part| part.trim_start_matches(['/', '?', '#'])) {
                Some(part) if part == format!("a{upper}b") => "upper",
                Some(part) if part == format!("a{written}b") => "typed",
                Some(_) => "something else",
                None => "rejected",
            };
            check(
                format!("U+{:04X} {sweep}", u32::from(c)),
                Some(csharp),
                Some(rust.to_owned()),
            );
        }
    }

    report("meetings-chars", compared, &differences);
}

/// Every code point in `https://a?b.example/` gives the host "a?b.example" in normalisation form C (the sweep's rule),
/// or what the "host" sweep lists.
#[test]
fn hosts_read_as_dotnet_reads_them() {
    let rows = read(CHARACTERS);
    let runs = sweep_runs(&rows);
    let nfc = icu_normalizer::ComposingNormalizerBorrowed::new_nfc();
    let mut differences = Vec::new();
    let code_points = sampled_code_points(&runs);
    for &c in &code_points {
        let rule = nfc.normalize(&format!("a{c}b.example")).into_owned();
        let csharp = recorded_outcome(&runs, "host", c).unwrap_or(&rule);
        let link = link_in(&format!("https://a{c}b.example/"));
        let rust = link.as_ref().map_or("rejected", |link| link.uri.host());
        if rust != csharp {
            let code = u32::from(c);
            differences.push(format!(
                "U+{code:04X}\n  C#:   {csharp:?}\n  Rust: {rust:?}"
            ));
        }
    }
    report("meetings-chars hosts", code_points.len(), &differences);
}

/// Every code point in "Join https://meet.jit.si/a?b now" gives that link with its path escaped as UTF-8 (the sweep's
/// rule), or what the "description" sweep lists: white space ends the link.
#[test]
fn text_around_links_read_as_dotnet_reads_it() {
    let rows = read(CHARACTERS);
    let runs = sweep_runs(&rows);
    let mut differences = Vec::new();
    let code_points = sampled_code_points(&runs);
    for &c in &code_points {
        let mut utf8 = [0; 4];
        let escaped: String = c
            .encode_utf8(&mut utf8)
            .bytes()
            .map(|byte| format!("%{byte:02X}"))
            .collect();
        let rule = format!("Jitsi|https://meet.jit.si/a{c}b|/a{escaped}b");
        let csharp = recorded_outcome(&runs, "description", c).unwrap_or(&rule);
        let rust = text_outcome(&format!("Join https://meet.jit.si/a{c}b now"));
        if rust.as_deref().unwrap_or("none") != csharp {
            let code = u32::from(c);
            differences.push(format!(
                "U+{code:04X}\n  C#:   {csharp:?}\n  Rust: {rust:?}"
            ));
        }
    }
    report("meetings-chars text", code_points.len(), &differences);
}

/// The sweeps' recorded runs: sweep, first and last code point, and outcome.
fn sweep_runs(rows: &[Value]) -> Vec<(&str, u32, u32, &str)> {
    rows.iter()
        .filter_map(|row| {
            let sweep = text(row, "sweep")?;
            let first = u32::try_from(row["first"].as_u64()?).ok()?;
            let last = u32::try_from(row["last"].as_u64()?).ok()?;
            Some((sweep, first, last, text(row, "outcome")?))
        })
        .collect()
}

/// What a sweep recorded for `c`, if `c` breaks the sweep's rule.
fn recorded_outcome<'a>(
    runs: &[(&str, u32, u32, &'a str)],
    sweep: &str,
    c: char,
) -> Option<&'a str> {
    runs.iter()
        .find(|&&(name, first, last, _)| name == sweep && (first..=last).contains(&u32::from(c)))
        .map(|run| run.3)
}

/// The code points a sweep is checked on: all of the Basic Multilingual Plane from U+0080, and above it the ends of
/// every recorded run and every 4,099th code point (the recorder went through all of them).
fn sampled_code_points(runs: &[(&str, u32, u32, &str)]) -> Vec<char> {
    let ends = runs.iter().flat_map(|&(_, first, last, _)| [first, last]);
    (0x80..0x1_0000)
        .chain((0x1_0000..=0x10_FFFF).step_by(4_099))
        .chain(ends)
        .filter_map(char::from_u32)
        .collect()
}

fn provider(name: &str) -> MeetingProvider {
    [
        MeetingProvider::GoogleMeet,
        MeetingProvider::Zoom,
        MeetingProvider::MicrosoftTeams,
        MeetingProvider::Webex,
        MeetingProvider::SlackHuddle,
        MeetingProvider::Whereby,
        MeetingProvider::GoToMeeting,
        MeetingProvider::Jitsi,
        MeetingProvider::AmazonChime,
        MeetingProvider::Other,
    ]
    .into_iter()
    .find(|p| format!("{p:?}") == name)
    .unwrap_or_else(|| panic!("{name:?} is a provider"))
}

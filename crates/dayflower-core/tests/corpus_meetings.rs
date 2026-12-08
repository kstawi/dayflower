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

/// Decided differences, by golden case name, with the link Rust gives written out (docs/RUST-PORT.md section 8).
/// Decided by the project owner on 2026-12-07: where .NET's IPv6 parser overruns (eight groups and an empty ninth before
/// a prefix or zone), C# `Find` and `Recognize` throw `IndexOutOfRangeException`; in the port that address is no link,
/// and `find` reads on as past any address it can't read, so a later link counts and a wrapper around it stays the
/// link. The test checks that C# threw on each and that Rust gives the link written here.
const DECIDED: [(&str, Option<(MeetingProvider, &str)>); 9] = [
    // meetings-find.json
    ("decided: IPv6 parser overrun in conference data", None),
    (
        "decided: IPv6 parser overrun with a zone, in conference data",
        None,
    ),
    (
        "decided: IPv6 parser overrun after a compressor, in conference data",
        None,
    ),
    ("decided: IPv6 parser overrun in a description", None),
    (
        "decided: IPv6 parser overrun in conference data, with a Zoom link in the location",
        Some((MeetingProvider::Zoom, "https://zoom.us/j/1")),
    ),
    (
        "decided: IPv6 parser overrun in a description, before a Zoom link",
        Some((MeetingProvider::Zoom, "https://zoom.us/j/1")),
    ),
    (
        "decided: IPv6 parser overrun wrapped by safe links, in conference data",
        Some((
            MeetingProvider::Other,
            "https://nam12.safelinks.protection.outlook.com/?url=https%3A%2F%2F%5B1%3A2%3A3%3A4%3A5%3A6%3A7%3A8%3A%2F64%5D%2Fx",
        )),
    ),
    (
        "decided: IPv6 parser overrun wrapped by a Google redirect in a description, before a Zoom link",
        Some((MeetingProvider::Zoom, "https://zoom.us/j/1")),
    ),
    // meetings-recognize.json
    ("decided: IPv6 parser overrun", None),
];

/// The link [`DECIDED`] writes out for a golden case, if the case is there.
fn decided(name: &str) -> Option<Option<(MeetingProvider, &'static str)>> {
    DECIDED
        .iter()
        .find(|(decided, _)| *decided == name)
        .map(|&(_, link)| link)
}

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
    link_in_solution(None, uri)
}

fn link_in_solution(solution: Option<&str>, uri: &str) -> Option<MeetingLink> {
    meetings::find(&meeting_event(
        None,
        None,
        None,
        Some(ConferenceInfo {
            solution_name: solution.map(str::to_owned),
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

/// Checks a case from [`DECIDED`]: C# threw there, and Rust gave the link written out.
fn check_decided(
    name: &str,
    case: &Value,
    rust: Option<&MeetingLink>,
    decided: Option<(MeetingProvider, &str)>,
    differences: &mut Vec<String>,
) {
    if text(case, "exception") != Some("IndexOutOfRangeException") {
        differences.push(format!(
            "{name}: decided because C# throws, but C# didn't: {case}"
        ));
    }
    let rust = rust.map(|link| (link.provider, link.uri.as_str()));
    if rust != decided {
        differences.push(format!(
            "{name}\n  decided: {decided:?}\n  Rust:    {rust:?}"
        ));
    }
}

/// A C# exception recorded for a case that isn't in [`DECIDED`] is a difference.
fn undecided_exception(name: &str, case: &Value, differences: &mut Vec<String>) {
    if let Some(exception) = text(case, "exception") {
        differences.push(format!(
            "{name}: C# threw {exception}, and no difference is decided here"
        ));
    }
}

/// Like [`report`], also checking the number of decided cases against the figure written in the test.
fn report_with_decided(
    file: &str,
    compared: usize,
    decided: usize,
    expected: usize,
    differences: &[String],
) {
    eprintln!(
        "{file}: {compared} cases compared, {} different, {decided} decided",
        differences.len()
    );
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    assert_eq!(decided, expected, "{file}: decided cases");
}

#[test]
fn links_found_in_events_match_csharp() {
    let cases = read(FIND);
    assert!(
        cases.len() >= 190,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let (mut compared, mut decided_count, mut differences) = (0, 0, Vec::new());
    for case in &cases {
        let name = text(case, "name").expect("a name");
        let link = meetings::find(&event(case));
        if let Some(expected) = decided(name) {
            decided_count += 1;
            check_decided(name, case, link.as_ref(), expected, &mut differences);
            continue;
        }

        compared += 1;
        undecided_exception(name, case, &mut differences);
        let rust = recorded(link.as_ref());
        if rust != case["link"] {
            differences.push(format!("{name}\n  C#:   {}\n  Rust: {rust}", case["link"]));
        }
    }
    report_with_decided("meetings-find", compared, decided_count, 8, &differences);
}

#[test]
fn recognized_links_and_their_accounts_match_csharp() {
    let cases = read(RECOGNIZE);
    assert!(
        cases.len() >= 118,
        "only {} cases: was the golden file recorded in full?",
        cases.len()
    );

    let (mut compared, mut decided_count, mut differences) = (0, 0, Vec::new());
    for case in &cases {
        let name = text(case, "name").expect("a name");
        let link = meetings::recognize(text(case, "url").expect("a url"));
        if let Some(expected) = decided(name) {
            decided_count += 1;
            check_decided(name, case, link.as_ref(), expected, &mut differences);
            continue;
        }

        compared += 1;
        undecided_exception(name, case, &mut differences);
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
    report_with_decided(
        "meetings-recognize",
        compared,
        decided_count,
        1,
        &differences,
    );
}

#[test]
fn addresses_read_as_dotnet_reads_them() {
    let cases = read(ADDRESSES);
    assert!(
        cases.len() >= 413,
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

        // With a solution name that contains "Meet", an unknown address is a Google Meet link, written out again.
        let meeting = link_in_solution(Some("Team Meeting"), uri);
        let rust = match meeting
            .as_ref()
            .map(|link| (link, link.for_account(Some(SOMEONE))))
        {
            Some((link, Ok(opened))) if opened.as_str() != link.uri.as_str() => {
                (Some(opened.as_str().to_owned()), None)
            }
            Some((_, Err(error))) => (None, Some(error.to_string())),
            _ => (None, None),
        };
        let csharp = (
            text(case, "meeting_named").map(str::to_owned),
            text(case, "meeting_named_error").map(str::to_owned),
        );
        if rust != csharp {
            differences.push(format!(
                "{uri:?} named Team Meeting, opened for an account\n  C#:   {csharp:?}\n  Rust: {rust:?}"
            ));
        }
    }
    report("meetings-uri", cases.len() * 2, &differences);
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

/// Every host up to four characters from the alphabet "1a-_.é☃": given back as written, rejected, or the host listed.
#[test]
fn hosts_of_every_short_shape_read_as_dotnet_reads_them() {
    let rows = read(CHARACTERS);
    let shapes: Vec<&Value> = rows
        .iter()
        .filter(|row| row.get("alphabet").is_some())
        .collect();
    assert_eq!(shapes.len(), 4, "was the golden file recorded in full?");

    let (mut compared, mut differences) = (0, Vec::new());
    for row in shapes {
        let alphabet: Vec<char> = text(row, "alphabet")
            .expect("an alphabet")
            .chars()
            .collect();
        let length = row["length"].as_u64().expect("a length");
        for (index, outcome) in text(row, "outcomes").expect("outcomes").chars().enumerate() {
            let mut host = String::new();
            let mut rest = index;
            for _ in 0..length {
                host.insert(0, alphabet[rest % alphabet.len()]);
                rest /= alphabet.len();
            }
            let csharp = match outcome {
                '=' => Some(host.clone()),
                '-' => None,
                _ => text(&row["hosts"], &host).map(str::to_owned),
            };
            let rust = link_in(&format!("https://{host}/x")).map(|link| link.uri.host().to_owned());
            compared += 1;
            if rust != csharp {
                differences.push(format!("{host:?}\n  C#:   {csharp:?}\n  Rust: {rust:?}"));
            }
        }
    }
    report("meetings-chars host shapes", compared, &differences);
}

/// `https://-c.example/` is a UNC name, which takes only letters (as .NET's `char.IsLetter` has them): every code point
/// from U+0080 is rejected where the "dash host rejected" sweep lists it, and otherwise gives the host as written.
#[test]
fn unc_hosts_take_letters_as_dotnet_has_them() {
    let rows = read(CHARACTERS);
    let rejected = code_point_set(&rows, "dash host rejected");
    let ends = rejected
        .iter()
        .flat_map(|&(first, last)| [first.saturating_sub(1), first, last, last + 1])
        .filter(|&code| code >= 0x80);
    let code_points: Vec<char> = (0x80..0x1_0000)
        .chain((0x1_0000..=0x10_FFFF).step_by(4_099))
        .chain(ends)
        .filter_map(char::from_u32)
        .collect();

    let mut differences = Vec::new();
    for &c in &code_points {
        let code = u32::from(c);
        let csharp = (!in_runs(&rejected, code)).then(|| format!("-{c}.example"));
        let rust =
            link_in(&format!("https://-{c}.example/")).map(|link| link.uri.host().to_owned());
        if rust != csharp {
            differences.push(format!(
                "U+{code:04X}\n  C#:   {csharp:?}\n  Rust: {rust:?}"
            ));
        }
    }
    report("meetings-chars UNC hosts", code_points.len(), &differences);
}

/// A "%" followed by two characters, in each part of an address.
#[test]
fn a_percent_that_starts_no_escape_reads_as_in_dotnet() {
    let rows = read(CHARACTERS);
    let bodies: Vec<&Value> = rows
        .iter()
        .filter(|row| row.get("body").is_some())
        .collect();
    assert_eq!(bodies.len(), 144, "was the golden file recorded in full?");

    let (mut compared, mut differences) = (0, Vec::new());
    for row in bodies {
        let body = text(row, "body").expect("a body");
        let parts = [
            ("path", format!("https://video.example.com/a{body}b")),
            ("query", format!("https://video.example.com/?a{body}b")),
            ("fragment", format!("https://video.example.com/#a{body}b")),
            ("user_info", format!("https://a{body}b@video.example.com/")),
        ];
        for (part, uri) in parts {
            let rust = link_in(&uri).map(|link| {
                match part {
                    "path" => link.uri.absolute_path(),
                    "query" => link.uri.query(),
                    "fragment" => link.uri.fragment(),
                    _ => link.uri.user_info(),
                }
                .to_owned()
            });
            compared += 1;
            if rust.as_deref() != text(row, part) {
                differences.push(format!(
                    "{uri:?}\n  C#:   {:?}\n  Rust: {rust:?}",
                    text(row, part)
                ));
            }
        }
    }
    report("meetings-chars lone percent", compared, &differences);
}

/// Rust's normaliser knows characters .NET's didn't when recording (Unicode 16 and 17). For every code point where the
/// two differ (in whether NFD decomposes it, or moves it before U+0301 or after U+0316), .NET must not know it at all,
/// and a host must keep it as .NET does: as a plain character that nothing composes or reorders across.
#[test]
fn hosts_are_normalised_as_dotnets_normaliser_does() {
    let rows = read(CHARACTERS);
    let dotnet = [
        code_point_set(&rows, "dotnet nfd decomposes"),
        code_point_set(&rows, "dotnet nfd moves before U+0301"),
        code_point_set(&rows, "dotnet nfd moves after U+0316"),
    ];
    let nfd = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd();
    let changes = |text: &str| nfd.normalize(text) != text;
    let host = |text: &str| {
        link_in(&format!("https://{text}.example/")).map(|link| link.uri.host().to_owned())
    };

    let (mut compared, mut differences) = (0, Vec::new());
    // Planes 4 to 13 have no characters, and 15 and 16 are private use.
    for code in (0x80..0x4_0000).chain(0xE_0000..0xF_0000) {
        let Some(c) = char::from_u32(code).filter(|&c| c != '\u{FFFE}') else {
            continue;
        };
        let rust = [
            changes(&c.to_string()),
            changes(&format!("\u{301}{c}")),
            changes(&format!("{c}\u{316}")),
        ];
        let csharp = dotnet.each_ref().map(|runs| in_runs(runs, code));
        if rust == csharp {
            continue;
        }

        compared += 1;
        if csharp != [false; 3] {
            differences.push(format!(
                "U+{code:04X}: .NET's normaliser knows it, differently: {csharp:?}, Rust {rust:?}"
            ));
            continue;
        }
        let decomposed = nfd.normalize(&c.to_string()).into_owned();
        let checks = [
            (format!("a{c}\u{316}b"), format!("a{c}\u{316}b")),
            (format!("a\u{301}{c}b"), format!("\u{E1}{c}b")),
            (format!("a{decomposed}b"), format!("a{decomposed}b")),
        ];
        for (typed, csharp) in checks {
            let rust = host(&typed);
            if rust.as_deref() != Some(format!("{csharp}.example").as_str()) {
                differences.push(format!(
                    "U+{code:04X} in {typed:?}\n  C#:   {csharp:?}.example\n  Rust: {rust:?}"
                ));
            }
        }
    }
    assert!(
        compared > 0,
        "Rust's normaliser should know characters .NET's doesn't"
    );
    report("meetings-chars normaliser", compared, &differences);
}

/// A "code points" sweep row's runs, from hex "first-last" or "single".
fn code_point_set(rows: &[Value], sweep: &str) -> Vec<(u32, u32)> {
    let runs = rows
        .iter()
        .find(|row| text(row, "sweep") == Some(sweep) && row.get("code_points").is_some())
        .and_then(|row| text(row, "code_points"))
        .unwrap_or_else(|| panic!("{sweep:?} is in the golden file"));
    runs.split(' ')
        .map(|run| {
            let (first, last) = run.split_once('-').unwrap_or((run, run));
            let hex = |text: &str| {
                u32::from_str_radix(text, 16).unwrap_or_else(|e| panic!("{text:?}: {e}"))
            };
            (hex(first), hex(last))
        })
        .collect()
}

fn in_runs(runs: &[(u32, u32)], code: u32) -> bool {
    runs.binary_search_by(|&(first, last)| {
        if last < code {
            std::cmp::Ordering::Less
        } else if first > code {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    })
    .is_ok()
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

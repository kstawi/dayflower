// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Golden-file tests of the crate's internals against what the C# provider gave for the same inputs
//! (`tests/corpus/google-*.json`, recorded by `tools/Dayflower.DevTool/CorpusGoogle.cs`): the mappers, the writer,
//! and the OAuth pieces, sign-in through the real loopback receiver included. A connection's exchanges are checked
//! through the public API in `tests/corpus_google_http.rs`.

#[path = "../tests/common/mod.rs"]
mod common;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use dayflower_core::model::CalendarEvent;
use dayflower_core::providers::{CancellationToken, ProviderError};
use regex::Regex;
use serde_json::{Value, json};

use common::{
    Clock, FakeHttp, body_text, cases, edit_of, environment, s, same_error, show_calendar,
    show_event, show_time, target_of, time_of,
};

use crate::oauth::{self, GoogleOAuthSettings, OAuthClient};
use crate::proxy::{Credentials, ProxyAddress, ProxySetting};
use crate::{connection, json, mapping, writer};

const ACCOUNT: &str = "google:1";
const CALENDAR: &str = "me@example.com";

/// OAuth cases where C# reads what Google never sends and Rust refuses it (decided 2026-12-09): a `null` subject, from
/// which C# would make the account ID "google:", and a `null` access token.
const REFUSED_OAUTH: [&str; 3] = [
    "a subject that is null",
    "sign-in: a subject that is null",
    "sign-in: an access token that is null",
];

/// Where C# reads what Google never sends and Rust refuses it (decided 2026-12-09), or where the time is past the
/// last instant the Rust app's dates hold (decided 2026-12-07). Rust may only refuse these, never read them
/// differently.
const REFUSED: [&str; 7] = [
    "the last moment of 9999",
    "a time without an offset",
    "a time without seconds",
    "an offset without a colon",
    "a time with a leading space",
    "a time with a decimal comma",
    "an offset of hours alone",
];

/// Bodies C# writes and Rust refuses (decided 2026-12-09): an object Google never sends, with a property twice, that
/// C# sends back as it came.
const REFUSED_WRITES: [&str; 2] = [
    "an untouched attendee with a property twice",
    "a split keeping an unknown field with a property twice",
];

/// Whether `decided` holds each of `refused` once, in any order.
fn each_once(decided: &[String], refused: &[&str]) -> bool {
    let mut decided: Vec<&str> = decided.iter().map(String::as_str).collect();
    let mut refused = refused.to_vec();
    decided.sort_unstable();
    refused.sort_unstable();
    decided == refused
}

/// A result as `{"Ok": ...}` or `{"Err": ...}`.
fn outcome(result: Result<Value, String>) -> Value {
    match result {
        Ok(value) => json!({ "Ok": value }),
        Err(error) => json!({ "Err": error }),
    }
}

fn parse_event(payload: &str) -> Result<CalendarEvent, ProviderError> {
    let value = json::parse(payload).map_err(|e| ProviderError::Other(e.to_string()))?;
    mapping::map_event(&value, ACCOUNT, CALENDAR).map_err(|e| ProviderError::Other(e.to_string()))
}

/// Whether C# threw what an `Unreadable` stands for, with the same text where the text is C#'s own.
fn same_unreadable(thrown: Option<&Value>, error: &json::Unreadable) -> bool {
    thrown.is_some_and(|t| {
        matches!(
            s(&t["type"]),
            "FormatException" | "InvalidOperationException"
        ) && same_error(t, &ProviderError::Other(error.0.clone()))
    })
}

#[test]
fn every_recorded_payload_reads_as_in_csharp() {
    let (mut compared, mut decided) = (0, Vec::new());
    let mut differences = Vec::new();
    for case in cases("google-events.json") {
        compared += 1;
        let name = s(&case["name"]);
        let payload = s(&case["payload"]);
        let thrown = case.get("throws");
        let value = match json::parse(payload) {
            Ok(value) => value,
            Err(error) => {
                if !thrown.is_some_and(|t| t["type"] == "JsonReaderException") {
                    differences.push(format!(
                        "{name}: Rust doesn't read it as JSON ({error}), C# did"
                    ));
                }
                continue;
            }
        };

        if case["kind"] == "calendar" {
            let shown = mapping::is_removed_calendar(&value).and_then(|removed| {
                Ok(if removed {
                    None
                } else {
                    Some(mapping::map_calendar(&value, ACCOUNT)?)
                })
            });
            let same = match &shown {
                Ok(None) => case["removed"] == true,
                Ok(Some(record)) => {
                    case["removed"] == false && case["result"] == show_calendar(record)
                }
                Err(error) => same_unreadable(thrown, error),
            };
            if !same {
                differences.push(format!("{name}\n  C#:   {case}\n  Rust: {shown:?}"));
            }
            continue;
        }

        match mapping::map_event(&value, ACCOUNT, CALENDAR) {
            Ok(event) if case["result"] == show_event(&event) => {}
            Err(error) if same_unreadable(thrown, &error) => {}
            Err(_) if REFUSED.contains(&name) && case.get("result").is_some() => {
                decided.push(name.to_owned())
            }
            other => differences.push(format!("{name}\n  C#:   {case}\n  Rust: {other:?}")),
        }
    }
    println!(
        "google-events: {compared} cases compared, {} different, {} decided",
        differences.len(),
        decided.len()
    );
    assert!(compared >= 148, "only {compared} cases");
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    assert!(each_once(&decided, &REFUSED), "decided: {decided:?}");
}

#[test]
fn every_recorded_body_is_written_as_in_csharp() {
    let mut compared = 0;
    let mut decided = Vec::new();
    let mut differences = Vec::new();
    for case in cases("google-writes.json") {
        compared += 1;
        let name = s(&case["name"]);
        let (want, got) = match s(&case["kind"]) {
            "build" => {
                let current = case["current"].as_str().map(|c| json::parse(c).unwrap());
                let got = writer::build(&edit_of(&case["edit"]), current.as_ref());
                match case.get("throws") {
                    // C# fails too; its text is .NET's own.
                    Some(_) => (
                        json!("fails"),
                        outcome(got.map(|_| json!("writes")).or(Ok(json!("fails")))),
                    ),
                    None => (
                        case["body"].clone(),
                        outcome(
                            got.and_then(|b| b.to_json())
                                .map(|t| json!(body_text(&t)))
                                .map_err(|e| e.0),
                        ),
                    ),
                }
            }
            "continuation" => {
                let series = json::parse(s(&case["series"])).unwrap();
                let recurrence: Vec<String> = case["recurrence"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|l| s(l).to_owned())
                    .collect();
                let got = writer::continuation_of(
                    &series,
                    &time_of(&case["start"]),
                    &time_of(&case["end"]),
                    &recurrence,
                    &edit_of(&case["edit"]),
                );
                (
                    case["body"].clone(),
                    outcome(
                        got.and_then(|b| b.to_json())
                            .map(|t| json!(body_text(&t)))
                            .map_err(|e| e.0),
                    ),
                )
            }
            "target_id" => {
                let target = target_of(&case["target"], parse_event);
                (
                    case["id"].clone(),
                    json!({ "Ok": connection::target_id(&target) }),
                )
            }
            "slot" => {
                let series = parse_event(s(&case["series"])).unwrap();
                let got = connection::slot(&series, &time_of(&case["original_start"]))
                    .map(|(start, end)| json!({ "start": show_time(&start), "end": show_time(&end) }))
                    .map_err(|e| e.to_string());
                (
                    json!({ "start": case["start"], "end": case["end"] }),
                    outcome(got),
                )
            }
            other => panic!("{name}: unknown kind {other}"),
        };
        if got.get("Err").is_some() && REFUSED_WRITES.contains(&name) && want.is_string() {
            decided.push(name.to_owned());
        } else if got != json!({ "Ok": want }) {
            differences.push(format!("{name}\n  C#:   {want}\n  Rust: {got}"));
        }
    }
    println!(
        "google-writes: {compared} cases compared, {} different, {} decided",
        differences.len(),
        decided.len()
    );
    assert!(compared >= 60, "only {compared} cases");
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    assert!(each_once(&decided, &REFUSED_WRITES), "decided: {decided:?}");
}

fn quiet_environment(http: Arc<FakeHttp>) -> crate::Environment {
    environment(
        http,
        Clock::new(),
        Arc::new(Mutex::new(Vec::new())),
        Arc::new(|_: &str| Ok(())),
    )
}

#[test]
fn every_recorded_oauth_case_goes_as_in_csharp() {
    let client = OAuthClient {
        settings: GoogleOAuthSettings {
            client_id: "client-id.apps.example".to_owned(),
            client_secret: "client-secret".to_owned(),
        },
        env: quiet_environment(Arc::new(FakeHttp::default())),
    };
    let mut compared = 0;
    let mut decided = Vec::new();
    let mut differences = Vec::new();
    for case in cases("google-oauth.json") {
        compared += 1;
        let name = s(&case["name"]);
        let same = match s(&case["kind"]) {
            "authorization_url" => {
                client.authorization_url(
                    s(&case["redirect"]),
                    s(&case["challenge"]),
                    s(&case["state"]),
                    case["hint"].as_str(),
                ) == s(&case["url"])
            }
            "challenge" => oauth::challenge(s(&case["verifier"])) == s(&case["challenge"]),
            "id_token" => match oauth::parse_id_token(s(&case["token"])) {
                Ok(claims) => {
                    case["result"]
                        == json!({ "subject": claims.subject, "email": claims.email, "name": claims.name })
                }
                Err(ProviderError::Other(_))
                    if REFUSED_OAUTH.contains(&name) && case.get("result").is_some() =>
                {
                    decided.push(name.to_owned());
                    true
                }
                Err(error) => case.get("throws").is_some_and(|t| same_error(t, &error)),
            },
            "missing_scopes" => {
                let granted: Vec<&str> =
                    case["granted"].as_array().unwrap().iter().map(s).collect();
                json!(oauth::missing_scopes(&granted)) == case["missing"]
            }
            "callback" => json!(oauth::parse_callback(s(&case["line"]))) == case["result"],
            "sign_in" => match sign_in(&case) {
                Ok(true) => true,
                Ok(false) => {
                    decided.push(name.to_owned());
                    true
                }
                Err(difference) => {
                    differences.push(format!("{name}: {difference}"));
                    continue;
                }
            },
            other => panic!("{name}: unknown kind {other}"),
        };
        if !same {
            differences.push(format!("{name}\n  C#: {case}"));
        }
    }
    println!(
        "google-oauth: {compared} cases compared, {} different, {} decided",
        differences.len(),
        decided.len()
    );
    assert!(compared >= 59, "only {compared} cases");
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    assert!(each_once(&decided, &REFUSED_OAUTH), "decided: {decided:?}");
}

/// The browser's side of a sign-in: the address it was sent to, and a thread sending the case's requests to the
/// loopback address and keeping the pages it got back.
type Browser = Arc<Mutex<Option<(String, JoinHandle<Vec<String>>)>>>;

/// One sign-in as the recorder ran it: the browser comes back to the real loopback receiver with the case's request
/// lines, and Google's token endpoint gives the case's answer. `Ok(false)` is a decided refusal.
fn sign_in(case: &Value) -> Result<bool, String> {
    let http = Arc::new(FakeHttp::default());
    http.on(
        "oauth2.googleapis.com/token",
        u16::try_from(case["token_status"].as_u64().unwrap()).unwrap(),
        s(&case["token_answer"]),
    );
    let lines: Vec<String> = case["browser"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| s(l).to_owned())
        .collect();
    let browser: Browser = Arc::new(Mutex::new(None));
    let opened = browser.clone();
    let open = Arc::new(move |url: &str| -> Result<(), String> {
        let port: u16 = Regex::new(r"redirect_uri=http%3A%2F%2F127\.0\.0\.1%3A(\d+)%2F")
            .unwrap()
            .captures(url)
            .and_then(|c| c[1].parse().ok())
            .ok_or("no loopback port")?;
        let state = Regex::new(r"[?&]state=([^&]+)")
            .unwrap()
            .captures(url)
            .ok_or("no state")?[1]
            .to_owned();
        let lines = lines.clone();
        let pages = thread::spawn(move || {
            lines
                .iter()
                .map(|line| {
                    let mut tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
                    let request = format!(
                        "{}\r\nHost: 127.0.0.1\r\n\r\n",
                        line.replace("{state}", &state)
                    );
                    tcp.write_all(request.as_bytes()).unwrap();
                    let mut page = String::new();
                    tcp.read_to_string(&mut page).unwrap();
                    page
                })
                .collect()
        });
        *opened.lock().unwrap() = Some((url.to_owned(), pages));
        Ok(())
    });

    let client = OAuthClient {
        settings: GoogleOAuthSettings {
            client_id: "client-id".to_owned(),
            client_secret: "client-secret".to_owned(),
        },
        env: environment(
            http.clone(),
            Clock::new(),
            Arc::new(Mutex::new(Vec::new())),
            open,
        ),
    };
    let outcome = client.sign_in(case["hint"].as_str(), &CancellationToken::new());
    let (url, pages) = browser
        .lock()
        .unwrap()
        .take()
        .ok_or("the browser wasn't opened")?;
    let pages = pages.join().map_err(|_| "the browser failed")?;

    // The random parts, checked and named as the recorder names them.
    let state = Regex::new(r"[?&]state=([^&]+)")
        .unwrap()
        .captures(&url)
        .ok_or("no state")?[1]
        .to_owned();
    let challenge = Regex::new(r"[?&]code_challenge=([^&]+)")
        .unwrap()
        .captures(&url)
        .ok_or("no challenge")?[1]
        .to_owned();
    let port = Regex::new(r"127\.0\.0\.1%3A(\d+)%2F")
        .unwrap()
        .captures(&url)
        .ok_or("no port")?[1]
        .to_owned();
    let requests = http.requests.lock().unwrap().clone();
    let verifier = requests.first().map(|r| {
        Regex::new(r"code_verifier=([^&]+)")
            .unwrap()
            .captures(s(&r["body"]))
            .unwrap()[1]
            .to_owned()
    });
    let url_safe = Regex::new("^[A-Za-z0-9_-]{43}$").unwrap();
    if !url_safe.is_match(&state) || verifier.as_ref().is_some_and(|v| !url_safe.is_match(v)) {
        return Err(format!(
            "the state or verifier isn't 32 random bytes: {state} {verifier:?}"
        ));
    }
    if verifier
        .as_ref()
        .is_some_and(|v| oauth::challenge(v) != challenge)
    {
        return Err("the challenge isn't the verifier's".to_owned());
    }
    let named = |text: &str| {
        let mut text = text
            .replace(&state, "<state>")
            .replace(&challenge, "<challenge>");
        if let Some(verifier) = &verifier {
            text = text.replace(verifier.as_str(), "<verifier>");
        }
        text.replace(&format!("127.0.0.1:{port}"), "127.0.0.1:<port>")
            .replace(&format!("127.0.0.1%3A{port}"), "127.0.0.1%3A<port>")
    };

    if named(&url) != s(&case["authorization_url"]) {
        return Err(format!(
            "the address differs\n  C#:   {}\n  Rust: {}",
            case["authorization_url"],
            named(&url)
        ));
    }
    if json!(pages) != case["pages"] {
        return Err(format!(
            "the pages differ\n  C#:   {}\n  Rust: {pages:?}",
            case["pages"]
        ));
    }
    let requests: Vec<Value> = requests
        .into_iter()
        .map(|mut r| {
            r["body"] = json!(named(s(&r["body"])));
            r
        })
        .collect();
    if json!(requests) != case["requests"] {
        return Err(format!(
            "the requests differ\n  C#:   {}\n  Rust: {requests:?}",
            case["requests"]
        ));
    }
    // C#'s result also holds the access token and the granted scopes, which the app doesn't keep.
    let same = match (&outcome, case.get("throws")) {
        (Ok(signed_in), None) => {
            let want = &case["result"];
            want["subject"] == signed_in.subject
                && want["email"] == signed_in.email
                && want["name"] == json!(signed_in.name)
                && want["refresh_token"] == signed_in.refresh_token
        }
        (Err(error), Some(thrown)) => same_error(thrown, error),
        (Err(ProviderError::Other(_)), None) if REFUSED_OAUTH.contains(&s(&case["name"])) => {
            return Ok(false);
        }
        _ => false,
    };
    if same {
        Ok(true)
    } else {
        Err(format!(
            "the outcome differs\n  C#:   {case}\n  Rust: {outcome:?}"
        ))
    }
}

/// The cases .NET reads and Dayflower refuses (decided 2026-12-09, "same as .NET, or refused"): proxies WinHTTP can't
/// use, and values whose reading by .NET isn't followed here.
const REFUSED_PROXY: [&str; 21] = [
    "https scheme",
    "socks5 scheme",
    "socks4a scheme, no port",
    "socks5h scheme",
    "ftp scheme",
    "port 0",
    "port with a non-ASCII digit",
    "IPv4 as one number",
    "IPv4 in hex",
    "IPv4 with leading zeros",
    "a path without a port",
    "a path with an empty part",
    "an empty part beside ALL_PROXY after a path",
    "a part 64 letters long",
    "spaces around the value",
    "a colon alone",
    "a non-ASCII password",
    "a NUL in the password",
    "an IPv4 address ending in a dot",
    "a non-ASCII host",
    "an IPv6 address with a zone",
];

/// Refused only for plain addresses, whose proxy WinHTTP can't use; secure ones still go as in C#.
const REFUSED_PROXY_PLAIN: [&str; 2] = [
    "a SOCKS HTTP_PROXY beside HTTPS_PROXY",
    "one address, two schemes",
];

/// Whether a route is the one C# recorded: the host ignoring case (.NET lower-cases it), an IPv6 one by value.
fn same_route(recorded: &Value, route: &ProxyAddress) -> bool {
    let credentials = match &route.credentials {
        None => Value::Null,
        Some(Credentials::Default) => json!("default"),
        Some(Credentials::Given {
            user,
            password,
            domain,
        }) => json!({ "user": user, "password": password, "domain": domain }),
    };
    let host = s(&recorded["host"]);
    let same_host = match (
        host.strip_prefix('[').and_then(|h| h.strip_suffix(']')),
        route.ipv6(),
    ) {
        (Some(recorded), Some(ours)) => recorded.parse::<std::net::Ipv6Addr>() == Ok(ours),
        _ => host.eq_ignore_ascii_case(&route.host),
    };
    let path = route
        .slash
        .map_or_else(|| "/".to_owned(), |port| format!("/:{port}/"));
    recorded["scheme"] == route.scheme
        && same_host
        && recorded["port"] == route.port
        && recorded["path"] == path.as_str()
        && recorded["credentials"] == credentials
}

#[test]
fn every_recorded_proxy_reading_matches_dotnet() {
    let (mut compared, mut decided, mut plain_only) = (0, Vec::new(), Vec::new());
    let mut differences = Vec::new();
    for case in cases("google-proxy.json") {
        compared += 1;
        let name = s(&case["name"]).to_owned();
        let variables: Vec<(String, String)> = case["variables"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pair| (s(&pair[0]).to_owned(), s(&pair[1]).to_owned()))
            .collect();
        let ours = ProxySetting::from_variables(|wanted| {
            variables
                .iter()
                .find(|(n, _)| n == wanted)
                .map(|(_, v)| v.clone())
        });
        match (&ours, &case["system"], &case["routes"]) {
            (ProxySetting::Unreadable(_), _, _) => decided.push(name),
            (ProxySetting::System, Value::Bool(true), _) => {}
            (ProxySetting::Environment(proxy), Value::Null, Value::Object(routes)) => {
                let (mut secure_refused, mut plain_refused) = (false, false);
                for (url, recorded) in routes {
                    let secure = url.starts_with("https://");
                    let host = url
                        .split("://")
                        .nth(1)
                        .and_then(|rest| rest.split(['/', ':']).next())
                        .unwrap_or_default();
                    match (proxy.proxy_for(secure, host), recorded) {
                        (None, Value::Null) => {}
                        (Some(Ok(route)), recorded) if same_route(recorded, route) => {}
                        (Some(Err(_)), recorded) if !recorded.is_null() => {
                            *(if secure {
                                &mut secure_refused
                            } else {
                                &mut plain_refused
                            }) = true;
                        }
                        (got, _) => {
                            differences.push(format!("{name}: {url}: {got:?} where C# {recorded}"));
                        }
                    }
                }
                if secure_refused {
                    decided.push(name);
                } else if plain_refused {
                    plain_only.push(name);
                }
            }
            _ => differences.push(format!("{name}: {ours:?} where C# {case}")),
        }
    }
    eprintln!(
        "google-proxy: {compared} cases compared, {} different, {} decided",
        differences.len(),
        decided.len() + plain_only.len()
    );
    assert!(differences.is_empty(), "{differences:#?}");
    assert!(each_once(&decided, &REFUSED_PROXY), "decided: {decided:?}");
    assert!(
        each_once(&plain_only, &REFUSED_PROXY_PLAIN),
        "plain only: {plain_only:?}"
    );
    assert!(compared >= 60, "only {compared} cases");
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What the provider needs from the outside world, behind small interfaces: the web, the browser, the clock and
//! waiting. The app gives Windows' own web connection ([`crate::WinHttp`]); tests give scripted ones.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use dayflower_core::providers::{CancellationToken, ProviderError};
use jiff::Timestamp;
use regex::Regex;

/// One HTTP request.
#[derive(Debug, Clone, Copy)]
pub struct Request<'a> {
    pub method: &'a str,
    /// The whole address, escaped as sent.
    pub url: &'a str,
    /// The `Authorization` header, if any.
    pub authorization: Option<&'a str>,
    /// The body and its `Content-Type`.
    pub content: Option<(&'a str, &'a [u8])>,
}

/// An HTTP answer: its status, body, and the body's `Content-Type` when it has one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
    pub content_type: Option<String>,
}

/// An exchange that didn't get an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpError {
    /// No connection: no network, a name that doesn't resolve, a refused or dropped connection, a TLS failure (C#'s
    /// `HttpRequestException`).
    Offline(String),
    /// No answer in time (C#'s `TaskCanceledException` with nothing cancelled).
    TimedOut(String),
}

impl From<HttpError> for ProviderError {
    fn from(error: HttpError) -> Self {
        match error {
            HttpError::Offline(message) => Self::Offline(message),
            HttpError::TimedOut(message) => Self::TimedOut(message),
        }
    }
}

/// Sends requests. A request already sent finishes or times out; cancelling is checked before sending (decided
/// 2026-12-08).
pub trait Http: Send + Sync {
    /// # Errors
    ///
    /// [`HttpError`] when no answer came.
    fn send(&self, request: &Request<'_>) -> Result<Response, HttpError>;
}

/// Opens an address in the user's default browser.
pub type OpenBrowser = dyn Fn(&str) -> Result<(), String> + Send + Sync;

/// The time now.
pub type Clock = dyn Fn() -> Timestamp + Send + Sync;

/// Waits before a retry, or stops with [`ProviderError::Cancelled`] when `cancel` is set meanwhile.
pub type Wait = dyn Fn(Duration, &CancellationToken) -> Result<(), ProviderError> + Send + Sync;

/// What the provider uses from outside.
#[derive(Clone)]
pub struct Environment {
    pub http: Arc<dyn Http>,
    pub open_browser: Arc<OpenBrowser>,
    pub now: Arc<Clock>,
    pub wait: Arc<Wait>,
}

impl Environment {
    /// The given web and browser, with the real clock and waiting.
    pub fn new(http: Arc<dyn Http>, open_browser: Arc<OpenBrowser>) -> Self {
        Self {
            http,
            open_browser,
            now: Arc::new(Timestamp::now),
            wait: Arc::new(wait),
        }
    }
}

/// A name or plain value in an HTTP header.
const TOKEN: &str = r"[A-Za-z0-9!#$%&'*+.^_`|~-]+";

/// A quoted value without escapes: printable ASCII but `"` and `\`.
const QUOTED: &str = r#""[ !#-\[\]-~]*""#;

/// White space as HTTP has it, spaces and tabs only (a no-break space, say, makes .NET read no label at all).
const SPACE: &str = "[ \t]*";

/// The `Content-Type` shapes read here: a media type, then `name=value` parameters whose values are tokens or quoted
/// strings without escapes. .NET reads more shapes, and some it can't parse at all as if there were no label; the
/// rest are refused.
static CONTENT_TYPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        "^{SPACE}{TOKEN}/{TOKEN}{SPACE}(?:;{SPACE}{TOKEN}{SPACE}={SPACE}(?:{TOKEN}|{QUOTED}){SPACE})*$"
    ))
    .expect("a fixed pattern")
});

/// One parameter of a `Content-Type` that matched [`CONTENT_TYPE`].
static PARAMETER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        ";{SPACE}({TOKEN}){SPACE}={SPACE}({TOKEN}|{QUOTED})"
    ))
    .expect("a fixed pattern")
});

/// An answer's text as .NET's `ReadAsStringAsync` reads it, for the character sets .NET reads without extra
/// encodings: UTF-8 (the one Google sends; bytes that aren't UTF-8 replaced, and a byte-order mark at the start
/// dropped), and ISO-8859-1 and US-ASCII (`?` for each byte past ASCII), labelled by the answer's first `charset`. An
/// empty answer is empty whatever its label, as in .NET. Anything else .NET would decode is refused (decided
/// 2026-12-09).
pub(crate) fn answer_text(response: &Response) -> Result<String, ProviderError> {
    let body = &response.body;
    if body.is_empty() {
        return Ok(String::new());
    }
    let refuse = |why: String| Err(ProviderError::Other(why));
    let charset = match response.content_type.as_deref() {
        None => None,
        Some(label) if CONTENT_TYPE.is_match(label) => PARAMETER
            .captures_iter(label)
            .find(|c| c[1].eq_ignore_ascii_case("charset"))
            .map(|c| c[2].trim_matches('"').to_ascii_lowercase()),
        Some(label) => return refuse(format!("The answer's Content-Type can't be read: {label}")),
    };
    match charset.as_deref() {
        None | Some("utf-8") => {
            // Without a character set .NET reads UTF-16 by its byte-order mark (and UTF-32 little-endian, whose mark
            // starts the same way); Google sends neither. With `charset=utf-8`, and for UTF-32 big-endian's mark,
            // which .NET doesn't know, those bytes are read as UTF-8.
            if charset.is_none()
                && (body.starts_with(&[0xFE, 0xFF]) || body.starts_with(&[0xFF, 0xFE]))
            {
                return refuse("The answer starts with a UTF-16 byte-order mark.".to_owned());
            }
            let text = String::from_utf8_lossy(body);
            Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
        }
        Some("iso-8859-1") => Ok(body.iter().map(|&b| char::from(b)).collect()),
        Some("us-ascii") => Ok(body
            .iter()
            .map(|&b| if b.is_ascii() { char::from(b) } else { '?' })
            .collect()),
        Some(other) => refuse(format!(
            "The answer is in the character set {other}, which Dayflower doesn't read."
        )),
    }
}

/// Sleeps for `duration` in short steps, stopping early when `cancel` is set (C#'s `Task.Delay` with a token).
///
/// # Errors
///
/// [`ProviderError::Cancelled`] when `cancel` was set.
pub fn wait(duration: Duration, cancel: &CancellationToken) -> Result<(), ProviderError> {
    let end = Instant::now() + duration;
    loop {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(50)));
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    /// Rust only: a retry's wait stops at once when cancelled before, and soon when cancelled during it.
    #[test]
    fn a_wait_stops_when_cancelled() {
        let cancel = CancellationToken::new();
        cancel.cancel();
        let started = Instant::now();
        assert_eq!(
            wait(Duration::from_secs(10), &cancel),
            Err(ProviderError::Cancelled)
        );
        assert!(started.elapsed() < Duration::from_secs(1));

        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(100));
            stop.cancel();
        });
        let started = Instant::now();
        assert_eq!(
            wait(Duration::from_secs(10), &cancel),
            Err(ProviderError::Cancelled)
        );
        assert!(started.elapsed() < Duration::from_secs(2));

        assert_eq!(
            wait(Duration::from_millis(60), &CancellationToken::new()),
            Ok(())
        );
    }
}

#[cfg(test)]
mod answer_tests {
    use super::*;

    fn read(body: &[u8], content_type: Option<&str>) -> Result<String, ProviderError> {
        answer_text(&Response {
            status: 200,
            body: body.to_vec(),
            content_type: content_type.map(str::to_owned),
        })
    }

    /// Rust only: what the recorder can't send, its bytes not being UTF-8 text.
    #[test]
    fn answers_are_read_as_dotnet_reads_them_or_refused() {
        // UTF-16 byte-order marks (UTF-32 little-endian's starts the same way), which .NET follows without a
        // character set.
        for body in [
            &b"\xFF\xFE{\x00}\x00"[..],
            b"\xFE\xFF\x00{\x00}",
            b"\xFF\xFE\x00\x00{\x00\x00\x00",
        ] {
            assert!(read(body, None).is_err(), "{body:?}");
            assert!(read(body, Some("application/json")).is_err(), "{body:?}");
        }
        // As .NET read them (recorded by the fourth review): with `charset=utf-8` the mark is just bytes, and
        // UTF-32 big-endian's isn't one .NET knows.
        assert_eq!(
            read(
                b"\xFF\xFE{\x00}\x00",
                Some("application/json; charset=utf-8")
            ),
            Ok("\u{fffd}\u{fffd}{\0}\0".to_owned())
        );
        assert_eq!(
            read(b"\x00\x00\xFE\xFF", None),
            Ok("\0\0\u{fffd}\u{fffd}".to_owned())
        );
        // An empty answer is empty whatever its label.
        assert_eq!(
            read(b"", Some("text/plain; charset=windows-1252")),
            Ok(String::new())
        );
        // ISO-8859-1 and US-ASCII byte for byte; UTF-8 with its mark dropped.
        assert_eq!(
            read(
                b"Caf\xE9 \xEF\xBB\xBF",
                Some("text/plain; charset=ISO-8859-1")
            ),
            Ok("Caf\u{e9} \u{ef}\u{bb}\u{bf}".to_owned())
        );
        assert_eq!(
            read(b"Caf\xC3\xA9", Some("text/plain; charset=us-ascii")),
            Ok("Caf??".to_owned())
        );
        assert_eq!(
            read(
                b"\xEF\xBB\xBFCaf\xC3\xA9",
                Some("text/plain; charset=\"UTF-8\"")
            ),
            Ok("Caf\u{e9}".to_owned())
        );
        // The first charset counts, and quotes don't hide one.
        assert_eq!(
            read(b"Caf\xC3\xA9", Some("a/b; charset=us-ascii; charset=utf-8")),
            Ok("Caf??".to_owned())
        );
        assert_eq!(
            read(
                b"Caf\xC3\xA9",
                Some("a/b; x=\";charset=utf-8\"; charset=us-ascii")
            ),
            Ok("Caf??".to_owned())
        );
        // Shapes outside the plain grammar are refused.
        for label in [
            "a/b; x=\"\\\"\"; charset=utf-8",
            "a/b; charset=utf-8;",
            "a/b; charset=",
            "a/b;; charset=utf-8",
            "a/b, c/d",
            // .NET reads these as unlabelled, so as UTF-8, where Latin-1 would read the body differently.
            "a/b;\u{a0}charset=iso-8859-1",
            "a/b; charset=iso-8859-1\u{a0}",
            "a/b; x=\"\u{e9}\"; charset=iso-8859-1",
            "a/b; x=\"\u{1}\"; charset=iso-8859-1",
        ] {
            assert!(read(b"Caf\xC3\xA9", Some(label)).is_err(), "{label}");
        }
        // Spaces and tabs are white space.
        assert_eq!(
            read(b"Caf\xC3\xA9", Some("a/b ;\tcharset = us-ascii ")),
            Ok("Caf??".to_owned())
        );
    }
}

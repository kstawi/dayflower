// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What the provider needs from the outside world, behind small interfaces: the web, the browser, the clock and
//! waiting. The app gives Windows' own web connection ([`crate::WinHttp`]); tests give scripted ones.

use std::sync::Arc;
use std::time::{Duration, Instant};

use dayflower_core::providers::{CancellationToken, ProviderError};
use jiff::Timestamp;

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

/// An answer's text as .NET's `ReadAsStringAsync` reads UTF-8, the character set Google sends: bytes that aren't UTF-8
/// replaced, and a byte-order mark at the start dropped. .NET decodes an answer labelled with another character set in
/// that set; that's refused here (decided 2026-12-09).
pub(crate) fn answer_text(response: &Response) -> Result<String, ProviderError> {
    let charset = response.content_type.as_deref().and_then(|t| {
        t.split(';').skip(1).find_map(|parameter| {
            let (name, value) = parameter.split_once('=')?;
            name.trim()
                .eq_ignore_ascii_case("charset")
                .then(|| value.trim().trim_matches('"'))
        })
    });
    if let Some(charset) = charset.filter(|c| !c.eq_ignore_ascii_case("utf-8")) {
        return Err(ProviderError::Other(format!(
            "The answer is in the character set {charset}, not UTF-8."
        )));
    }
    let text = String::from_utf8_lossy(&response.body);
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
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

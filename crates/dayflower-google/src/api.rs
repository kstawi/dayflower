// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Authorised requests to the Google Calendar API v3 for one account: `GoogleCalendarApi` in C#. It renews the access
//! token, retries rate limits and server errors, and turns Google's 410 on a sync into an expired sync token.

use std::sync::Arc;
use std::time::Duration;

use dayflower_core::providers::{CancellationToken, ProviderError};
use tracing::info;

use crate::http::{Environment, Request, answer_text};
use crate::json::{self, Object};
use crate::oauth::TokenSource;

pub(crate) const BASE_URL: &str = "https://www.googleapis.com/calendar/v3/";

const MAX_ATTEMPTS: u32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Method {
    Get,
    Post,
    Patch,
    Delete,
}

impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

pub(crate) struct Api {
    pub(crate) env: Environment,
    pub(crate) tokens: Arc<TokenSource>,
}

impl Api {
    /// A GET's answer; an empty one is the error C# meets on reading it.
    pub(crate) fn get(
        &self,
        relative_url: &str,
        cancel: &CancellationToken,
    ) -> Result<String, ProviderError> {
        self.send(Method::Get, relative_url, None, cancel)?
            .ok_or_else(empty_answer)
    }

    /// Sends a request; returns the answer's JSON text, or `None` for an empty answer (a DELETE's).
    pub(crate) fn send(
        &self,
        method: Method,
        relative_url: &str,
        body: Option<&Object>,
        cancel: &CancellationToken,
    ) -> Result<Option<String>, ProviderError> {
        // A POST that failed on the server may still have created something, so only rate limits (where Google says
        // nothing was done) are retried for it. GET, PATCH and DELETE are safe to repeat.
        let idempotent = method != Method::Post;
        let json = body
            .map(Object::to_json)
            .transpose()
            .map_err(|e| ProviderError::Other(e.to_string()))?;
        let url = format!("{BASE_URL}{relative_url}");
        let mut refreshed = false;

        let mut attempt = 1;
        loop {
            // The token source checks `cancel` first, so a cancelled call sends nothing more.
            let token = self.tokens.get(false, cancel)?;
            let authorization = format!("Bearer {token}");
            let response = self.env.http.send(&Request {
                method: method.name(),
                url: &url,
                authorization: Some(&authorization),
                content: json
                    .as_deref()
                    .map(|j| ("application/json; charset=utf-8", j.as_bytes())),
            })?;
            let text = answer_text(&response)?;
            if (200..300).contains(&response.status) {
                if text.is_empty() {
                    return Ok(None);
                }
                json::parse(&text).map_err(|e| ProviderError::Other(e.to_string()))?;
                return Ok(Some(text));
            }

            let error = ApiError::parse(response.status, &text);
            match response.status {
                // 410 also answers requests for deleted events; only on a sync does it mean "start over".
                410 if method == Method::Get && relative_url.contains("syncToken=") => {
                    return Err(ProviderError::SyncTokenExpired(error.message));
                }
                // The access token was revoked or expired early; get a new one and try once more.
                401 if !refreshed => {
                    refreshed = true;
                    self.tokens.get(true, cancel)?;
                    attempt += 1;
                    continue;
                }
                401 => {
                    return Err(ProviderError::SignInRequired(format!(
                        "Google rejected the account's access: {}",
                        error.message
                    )));
                }
                _ => {}
            }

            if error.is_retryable()
                && (idempotent || error.is_rate_limit())
                && attempt < MAX_ATTEMPTS
            {
                let wait =
                    Duration::from_secs(1 << (attempt - 1)) + Duration::from_millis(jitter());
                info!(
                    status = response.status,
                    reason = error.reason.as_deref(),
                    ?wait,
                    "Google API error; retrying"
                );
                (self.env.wait)(wait, cancel)?;
                attempt += 1;
                continue;
            }

            return Err(error.into());
        }
    }
}

/// C#'s `NullReferenceException` where it reads an answer that wasn't there.
pub(crate) fn empty_answer() -> ProviderError {
    ProviderError::Other("Object reference not set to an instance of an object.".to_owned())
}

/// Up to a quarter of a second at random, so retries from several copies don't arrive together.
fn jitter() -> u64 {
    let mut bytes = [0; 2];
    // Without the OS's randomness the retry simply comes on the second.
    if getrandom::fill(&mut bytes).is_err() {
        return 0;
    }
    u64::from(u16::from_le_bytes(bytes)) % 250
}

/// The "error" object of a Google API error answer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ApiError {
    status: u16,
    reason: Option<String>,
    message: String,
}

impl ApiError {
    fn is_rate_limit(&self) -> bool {
        self.status == 429
            || (self.status == 403
                && matches!(
                    self.reason.as_deref(),
                    Some("rateLimitExceeded" | "userRateLimitExceeded")
                ))
    }

    fn is_retryable(&self) -> bool {
        self.is_rate_limit() || self.status >= 500
    }

    /// Google's message and first reason; an answer of another shape is "HTTP {status}".
    fn parse(status: u16, body: &str) -> Self {
        let read = || -> Option<(Option<String>, String)> {
            let json = json::parse(body).ok()?;
            let error = json.get("error").ok()??;
            let message = match error.get("message").ok()? {
                Some(m) => m.string().ok()?.unwrap_or_default(),
                None => String::new(),
            };
            let reason = match error.get("errors").ok()? {
                Some(errors) => match errors.items().ok()?.first() {
                    Some(first) => match first.get("reason").ok()? {
                        Some(r) => r.string().ok()?,
                        None => None,
                    },
                    None => None,
                },
                None => None,
            };
            Some((reason, message))
        };
        let (reason, message) = read().unwrap_or_else(|| (None, format!("HTTP {status}")));
        Self {
            status,
            reason,
            message,
        }
    }
}

impl From<ApiError> for ProviderError {
    /// C#'s `GoogleApiException`, whose message the app shows part of.
    fn from(error: ApiError) -> Self {
        let reason = error
            .reason
            .as_deref()
            .map(|r| format!(" ({r})"))
            .unwrap_or_default();
        Self::Refused {
            status: error.status,
            message: format!(
                "Google Calendar API error {}{reason}: {}",
                error.status, error.message
            ),
            reason: error.reason,
        }
    }
}

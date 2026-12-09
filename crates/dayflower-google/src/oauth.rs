// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Google's OAuth 2.0 flow for installed apps: the system browser, a loopback redirect and PKCE
//! (<https://developers.google.com/identity/protocols/oauth2/native-app>). `GoogleOAuthClient`, `GoogleTokenSource`,
//! `LoopbackReceiver` and `Pkce` in C#.

use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::DecodePaddingMode;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, URL_SAFE_NO_PAD};
use dayflower_core::providers::{CancellationToken, ProviderError};
use jiff::{SignedDuration, Timestamp};
use sha2::{Digest, Sha256};

use crate::http::{Environment, Request, answer_text};
use crate::json::{self, Value};

const AUTHORIZATION_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const REVOKE_ENDPOINT: &str = "https://oauth2.googleapis.com/revoke";

/// Dayflower's Google OAuth client. Google treats a desktop app's client secret as not confidential (it ships inside
/// the app); it's kept out of the public repository only to discourage reuse of the app's quota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GoogleOAuthSettings {
    pub client_id: String,
    pub client_secret: String,
}

impl GoogleOAuthSettings {
    pub const CALENDAR_LIST_READ_ONLY_SCOPE: &str =
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly";
    pub const EVENTS_SCOPE: &str = "https://www.googleapis.com/auth/calendar.events";
    pub const EVENTS_FREE_BUSY_SCOPE: &str =
        "https://www.googleapis.com/auth/calendar.events.freebusy";

    /// Everything Dayflower asks for: who the account is, its calendar list, read/write access to events (for
    /// editing and RSVPs) and free/busy times (for guest availability). The narrowest set that covers the plan.
    pub const SCOPES: [&str; 6] = [
        "openid",
        "email",
        "profile",
        Self::CALENDAR_LIST_READ_ONLY_SCOPE,
        Self::EVENTS_SCOPE,
        Self::EVENTS_FREE_BUSY_SCOPE,
    ];

    /// Scopes Dayflower can't work without; free/busy is optional.
    pub const REQUIRED_SCOPES: [&str; 2] =
        [Self::CALENDAR_LIST_READ_ONLY_SCOPE, Self::EVENTS_SCOPE];

    /// The client this build was made with (see `build.rs`), or `None` if it was built without one.
    pub fn from_build() -> Option<Self> {
        let id = env!("DAYFLOWER_GOOGLE_CLIENT_ID");
        let secret = env!("DAYFLOWER_GOOGLE_CLIENT_SECRET");
        (!id.trim().is_empty() && !secret.trim().is_empty()).then(|| Self {
            client_id: id.to_owned(),
            client_secret: secret.to_owned(),
        })
    }
}

/// The result of a successful sign-in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SignIn {
    pub(crate) subject: String,
    pub(crate) email: String,
    pub(crate) name: Option<String>,
    pub(crate) refresh_token: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AccessToken {
    pub(crate) value: String,
    pub(crate) expires: Timestamp,
}

/// Why a token endpoint call failed: Google's own error (C#'s `OAuthErrorException`), or anything else.
enum PostError {
    OAuth { error: String, status: u16 },
    Failed(ProviderError),
}

impl From<PostError> for ProviderError {
    fn from(error: PostError) -> Self {
        match error {
            PostError::OAuth { error, status } => {
                Self::Other(format!("Google OAuth error {error} (HTTP {status})."))
            }
            PostError::Failed(error) => error,
        }
    }
}

impl From<ProviderError> for PostError {
    fn from(error: ProviderError) -> Self {
        Self::Failed(error)
    }
}

fn other(error: impl ToString) -> ProviderError {
    ProviderError::Other(error.to_string())
}

/// C#'s `KeyNotFoundException` from `GetProperty`.
fn missing_key() -> ProviderError {
    ProviderError::Other("The given key was not present in the dictionary.".to_owned())
}

pub(crate) struct OAuthClient {
    pub(crate) settings: GoogleOAuthSettings,
    pub(crate) env: Environment,
}

impl OAuthClient {
    /// Signs in in the browser and returns the account and its refresh token.
    pub(crate) fn sign_in(
        &self,
        login_hint: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<SignIn, ProviderError> {
        let receiver = Loopback::new()?;
        let verifier = random_string()?;
        let state = random_string()?;

        let url = self.authorization_url(
            &receiver.redirect_uri(),
            &challenge(&verifier),
            &state,
            login_hint,
        );
        (self.env.open_browser)(&url).map_err(ProviderError::Other)?;
        let callback = receiver.wait_for_callback(cancel)?;
        let value = |key: &str| {
            callback
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };

        if let Some(error) = value("error") {
            return Err(if error == "access_denied" {
                ProviderError::Cancelled
            } else {
                ProviderError::Other(format!("Google sign-in failed ({error})."))
            });
        }
        if value("state") != Some(state.as_str()) {
            return Err(ProviderError::Other(
                "The sign-in response didn't match the request.".to_owned(),
            ));
        }

        let code = value("code").ok_or_else(missing_key)?;
        let redirect = receiver.redirect_uri();
        let text = self.post(
            TOKEN_ENDPOINT,
            &[
                ("code", code),
                ("client_id", &self.settings.client_id),
                ("client_secret", &self.settings.client_secret),
                ("redirect_uri", &redirect),
                ("grant_type", "authorization_code"),
                ("code_verifier", &verifier),
            ],
            cancel,
        )?;
        let root = json::parse(&text).map_err(other)?;

        let granted = match root.get("scope").map_err(other)? {
            Some(scope) => scope.string().map_err(other)?.unwrap_or_default(),
            None => String::new(),
        };
        let granted: Vec<&str> = granted.split(' ').filter(|s| !s.is_empty()).collect();
        let missing = missing_scopes(&granted);
        if !missing.is_empty() {
            return Err(ProviderError::MissingPermissions(missing));
        }

        let refresh_token = match root.get("refresh_token").map_err(other)? {
            Some(token) => token.string().map_err(other)?.unwrap_or_default(),
            None => String::new(),
        };
        if refresh_token.is_empty() {
            return Err(ProviderError::Other(
                "Google didn't return a refresh token.".to_owned(),
            ));
        }

        let id_token = root
            .get("id_token")
            .map_err(other)?
            .ok_or_else(missing_key)?
            .string()
            .map_err(other)?
            .ok_or_else(crate::api::empty_answer)?;
        let claims = parse_id_token(&id_token)?;
        self.read_access_token(&root)?;
        Ok(SignIn {
            subject: claims.subject,
            email: claims.email,
            name: claims.name,
            refresh_token,
        })
    }

    /// A new access token for a saved refresh token; Google no longer accepting it means signing in again.
    pub(crate) fn refresh(
        &self,
        refresh_token: &str,
        cancel: &CancellationToken,
    ) -> Result<AccessToken, ProviderError> {
        let text = self
            .post(
                TOKEN_ENDPOINT,
                &[
                    ("refresh_token", refresh_token),
                    ("client_id", &self.settings.client_id),
                    ("client_secret", &self.settings.client_secret),
                    ("grant_type", "refresh_token"),
                ],
                cancel,
            )
            .map_err(|error| match error {
                PostError::OAuth { error, .. }
                    if matches!(
                        error.as_str(),
                        "invalid_grant" | "unauthorized_client" | "invalid_client"
                    ) =>
                {
                    ProviderError::SignInRequired(format!(
                        "Google rejected the saved sign-in ({error})."
                    ))
                }
                error => error.into(),
            })?;
        self.read_access_token(&json::parse(&text).map_err(other)?)
    }

    /// Withdraws Dayflower's access; a token Google already dropped counts as done.
    pub(crate) fn revoke(
        &self,
        token: &str,
        cancel: &CancellationToken,
    ) -> Result<(), ProviderError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let body = form(&[("token", token)]);
        let response = self.env.http.send(&Request {
            method: "POST",
            url: REVOKE_ENDPOINT,
            authorization: None,
            content: Some(("application/x-www-form-urlencoded", body.as_bytes())),
        })?;
        if (200..300).contains(&response.status) || response.status == 400 {
            Ok(())
        } else {
            // C#'s EnsureSuccessStatusCode, an HttpRequestException.
            Err(ProviderError::Offline(format!(
                "Response status code does not indicate success: {}.",
                response.status
            )))
        }
    }

    pub(crate) fn authorization_url(
        &self,
        redirect_uri: &str,
        code_challenge: &str,
        state: &str,
        login_hint: Option<&str>,
    ) -> String {
        let scope = GoogleOAuthSettings::SCOPES.join(" ");
        let mut query = vec![
            ("client_id", self.settings.client_id.as_str()),
            ("redirect_uri", redirect_uri),
            ("response_type", "code"),
            ("scope", &scope),
            ("code_challenge", code_challenge),
            ("code_challenge_method", "S256"),
            ("state", state),
            ("access_type", "offline"),
            // select_account: always let the user pick (or add) an account. consent: always get a refresh token.
            ("prompt", "select_account consent"),
        ];
        if let Some(hint) = login_hint.filter(|h| !h.is_empty()) {
            query.push(("login_hint", hint));
        }
        let pairs: Vec<String> = query
            .iter()
            .map(|(k, v)| format!("{}={}", escape_data(k), escape_data(v)))
            .collect();
        format!("{AUTHORIZATION_ENDPOINT}?{}", pairs.join("&"))
    }

    fn read_access_token(&self, root: &Value<'_>) -> Result<AccessToken, ProviderError> {
        let expires_in = match root.get("expires_in").map_err(other)? {
            Some(e) => e.int32().map_err(other)?,
            None => 3600,
        };
        let value = root
            .get("access_token")
            .map_err(other)?
            .ok_or_else(missing_key)?
            .string()
            .map_err(other)?
            .ok_or_else(crate::api::empty_answer)?;
        let expires = (self.env.now)()
            .checked_add(SignedDuration::from_secs(i64::from(expires_in)))
            .map_err(other)?;
        Ok(AccessToken { value, expires })
    }

    /// A form posted to Google's token endpoint; the answer's text, or the error Google gave.
    fn post(
        &self,
        url: &str,
        fields: &[(&str, &str)],
        cancel: &CancellationToken,
    ) -> Result<String, PostError> {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled.into());
        }
        let body = form(fields);
        let response = self
            .env
            .http
            .send(&Request {
                method: "POST",
                url,
                authorization: None,
                content: Some(("application/x-www-form-urlencoded", body.as_bytes())),
            })
            .map_err(ProviderError::from)?;
        let text = answer_text(&response)?;
        if (200..300).contains(&response.status) {
            json::parse(&text).map_err(other)?;
            return Ok(text);
        }

        let mut error = "unknown_error".to_owned();
        if let Ok(json) = json::parse(&text)
            && let Some(err) = json.get("error").map_err(other)?
            && let Some(text) = err.string().map_err(other)?
        {
            error = text;
        }
        Err(PostError::OAuth {
            error,
            status: response.status,
        })
    }
}

/// Hands out a valid access token for one account, renewing it shortly before it expires.
pub(crate) struct TokenSource {
    pub(crate) oauth: Arc<OAuthClient>,
    pub(crate) refresh_token: String,
    pub(crate) current: Mutex<Option<AccessToken>>,
    /// Whether the build has an OAuth client; without one C# can't connect at all.
    pub(crate) configured: bool,
}

impl TokenSource {
    const REFRESH_MARGIN: SignedDuration = SignedDuration::from_secs(120);

    pub(crate) fn get(
        &self,
        force_refresh: bool,
        cancel: &CancellationToken,
    ) -> Result<String, ProviderError> {
        self.check_configured()?;
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        // One renewal at a time; a panic elsewhere leaves at worst a token to renew again.
        let mut current = self.current.lock().unwrap_or_else(PoisonError::into_inner);
        // C# waits for its turn with the token, so a call cancelled meanwhile stops here too.
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let stale = match &*current {
            Some(token) => token
                .expires
                .checked_sub(Self::REFRESH_MARGIN)
                .map_or(true, |at| at <= (self.oauth.env.now)()),
            None => true,
        };
        if force_refresh || stale {
            *current = Some(self.oauth.refresh(&self.refresh_token, cancel)?);
        }
        Ok(current
            .as_ref()
            .map(|t| t.value.clone())
            .unwrap_or_default())
    }
}

impl TokenSource {
    pub(crate) fn check_configured(&self) -> Result<(), ProviderError> {
        if self.configured {
            Ok(())
        } else {
            Err(ProviderError::Other(
                "This build of Dayflower has no Google OAuth client.".to_owned(),
            ))
        }
    }
}

/// The scopes Dayflower needs that weren't granted, compared exactly.
pub(crate) fn missing_scopes(granted: &[&str]) -> Vec<String> {
    GoogleOAuthSettings::REQUIRED_SCOPES
        .iter()
        .filter(|s| !granted.contains(*s))
        .map(|s| (*s).to_owned())
        .collect()
}

/// What an ID token says about the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct IdTokenClaims {
    pub(crate) subject: String,
    pub(crate) email: String,
    pub(crate) name: Option<String>,
}

/// Reads the claims of an ID token. Its signature isn't checked: the token came straight from Google's token
/// endpoint over TLS, which OpenID Connect accepts in place of signature validation (Core 1.0, 3.1.3.7).
pub(crate) fn parse_id_token(id_token: &str) -> Result<IdTokenClaims, ProviderError> {
    let parts: Vec<&str> = id_token.split('.').collect();
    if parts.len() < 2 {
        return Err(ProviderError::Other("Malformed ID token.".to_owned()));
    }
    let payload = from_base64_url(parts[1])?;
    let text = String::from_utf8(payload).map_err(other)?;
    let root = json::parse(&text).map_err(other)?;
    let subject = root
        .get("sub")
        .map_err(other)?
        .ok_or_else(missing_key)?
        .string()
        .map_err(other)?
        .ok_or_else(crate::api::empty_answer)?;
    let email = match root.get("email").map_err(other)? {
        Some(email) => email.string().map_err(other)?.unwrap_or_default(),
        None => String::new(),
    };
    let name = match root.get("name").map_err(other)? {
        Some(name) => name.string().map_err(other)?,
        None => None,
    };
    Ok(IdTokenClaims {
        subject,
        email,
        name,
    })
}

/// A random, URL-safe string of 32 bytes, used for the code verifier and the state parameter.
fn random_string() -> Result<String, ProviderError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(other)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

/// The S256 code challenge for a verifier, of its ASCII bytes as .NET's `Encoding.ASCII` gives them (`?` for each
/// UTF-16 unit of anything else).
pub(crate) fn challenge(verifier: &str) -> String {
    let ascii: Vec<u8> = verifier
        .chars()
        .flat_map(|c| {
            let byte = if c.is_ascii() { c as u8 } else { b'?' };
            std::iter::repeat_n(byte, c.len_utf16())
        })
        .collect();
    URL_SAFE_NO_PAD.encode(Sha256::digest(ascii))
}

/// URL-safe Base64 as C#'s `Pkce.FromBase64Url` reads it: padded back with `=`, then standard Base64 (whose `+`
/// and `/` it also takes), without minding unused bits at the end as .NET doesn't.
fn from_base64_url(value: &str) -> Result<Vec<u8>, ProviderError> {
    const LENIENT: GeneralPurpose = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(DecodePaddingMode::RequireCanonical),
    );
    let standard = value.replace('-', "+").replace('_', "/");
    let padded = format!("{standard}{}", "=".repeat((4 - standard.len() % 4) % 4));
    LENIENT.decode(padded).map_err(|_| {
        ProviderError::Other(
            "The input is not a valid Base-64 string as it contains a non-base 64 character, more than two padding characters, or an illegal character among the padding characters.".to_owned(),
        )
    })
}

/// `Uri.EscapeDataString`: every byte of the UTF-8 text but RFC 3986's unreserved characters, as `%XX`.
pub(crate) fn escape_data(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `FormUrlEncodedContent`: each name and value escaped, with `+` for spaces.
fn form(fields: &[(&str, &str)]) -> String {
    let encode = |text: &str| escape_data(text).replace("%20", "+");
    fields
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

/// `Uri.UnescapeDataString`: `%XX` sequences that spell UTF-8 decoded, anything else left as it was.
pub(crate) fn unescape_data(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        // A run of %XX escapes, decoded together so several bytes can make one character.
        let start = i;
        let mut run = Vec::new();
        while i + 2 < bytes.len()
            && bytes[i] == b'%'
            && bytes[i + 1].is_ascii_hexdigit()
            && bytes[i + 2].is_ascii_hexdigit()
        {
            run.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap_or_default());
            i += 3;
        }
        if run.is_empty() {
            let c = text[i..].chars().next().unwrap_or_default();
            out.push(c);
            i += c.len_utf8();
            continue;
        }
        let mut rest = &run[..];
        let mut escaped = start;
        while !rest.is_empty() {
            match std::str::from_utf8(rest) {
                Ok(valid) => {
                    out.push_str(valid);
                    break;
                }
                Err(e) => {
                    let valid = e.valid_up_to();
                    out.push_str(std::str::from_utf8(&rest[..valid]).unwrap_or_default());
                    escaped += valid * 3;
                    let bad = e.error_len().unwrap_or(rest.len() - valid);
                    out.push_str(&text[escaped..escaped + bad * 3]);
                    escaped += bad * 3;
                    rest = &rest[valid + bad..];
                }
            }
        }
    }
    out
}

/// The query of a request line such as "GET /?code=abc&state=xyz HTTP/1.1", or `None` for anything else, the
/// later of two values with one name kept in the first one's place.
pub(crate) fn parse_callback(request_line: &str) -> Option<Vec<(String, String)>> {
    let parts: Vec<&str> = request_line.split(' ').collect();
    if parts.len() < 2 || parts[0] != "GET" {
        return None;
    }
    let target = parts[1];
    let (path, query) = match target.find('?') {
        Some(q) => (&target[..q], Some(&target[q + 1..])),
        None => (target, None),
    };
    if path != "/" {
        return None;
    }

    let decode = |s: &str| unescape_data(&s.replace('+', " "));
    let mut result: Vec<(String, String)> = Vec::new();
    for pair in query
        .unwrap_or_default()
        .split('&')
        .filter(|p| !p.is_empty())
    {
        let (key, value) = match pair.find('=') {
            Some(eq) => (decode(&pair[..eq]), decode(&pair[eq + 1..])),
            None => (decode(pair), String::new()),
        };
        match result.iter_mut().find(|(k, _)| *k == key) {
            Some((_, old)) => *old = value,
            None => result.push((key, value)),
        }
    }
    Some(result)
}

/// Receives Google's sign-in redirect on `http://127.0.0.1:{random port}/`, the loopback flow Google recommends for
/// desktop apps.
pub(crate) struct Loopback {
    listener: TcpListener,
    port: u16,
}

impl Loopback {
    const MAX_REQUEST_BYTES: usize = 16 * 1024;
    const POLL: Duration = Duration::from_millis(50);

    pub(crate) fn new() -> Result<Self, ProviderError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(other)?;
        let port = listener.local_addr().map_err(other)?.port();
        listener.set_nonblocking(true).map_err(other)?;
        Ok(Self { listener, port })
    }

    pub(crate) fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// Waits for the browser to come back and returns the redirect's query.
    pub(crate) fn wait_for_callback(
        &self,
        cancel: &CancellationToken,
    ) -> Result<Vec<(String, String)>, ProviderError> {
        loop {
            if cancel.is_cancelled() {
                return Err(ProviderError::Cancelled);
            }
            let mut stream = match self.listener.accept() {
                Ok((stream, _)) => stream,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Self::POLL);
                    continue;
                }
                Err(e) => return Err(other(e)),
            };
            stream.set_nonblocking(false).map_err(other)?;
            stream.set_read_timeout(Some(Self::POLL)).map_err(other)?;

            let query =
                read_request_line(&mut stream, cancel)?.and_then(|line| parse_callback(&line));
            match query {
                Some(query) if query.iter().any(|(k, _)| k == "code" || k == "error") => {
                    let signed_in = query.iter().any(|(k, _)| k == "code");
                    respond(&mut stream, "200 OK", &page(signed_in))?;
                    return Ok(query);
                }
                // Something else, like the browser asking for /favicon.ico.
                _ => respond(&mut stream, "404 Not Found", "Not found")?,
            }
        }
    }
}

/// The request's first line, read as ASCII (`?` for anything else), or `None` when the connection ends or 16 KiB
/// pass without one.
fn read_request_line(
    stream: &mut TcpStream,
    cancel: &CancellationToken,
) -> Result<Option<String>, ProviderError> {
    let mut buffer = vec![0_u8; Loopback::MAX_REQUEST_BYTES];
    let mut total = 0;
    while total < buffer.len() {
        if cancel.is_cancelled() {
            return Err(ProviderError::Cancelled);
        }
        let read = match stream.read(&mut buffer[total..]) {
            Ok(read) => read,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
            Err(e) => return Err(other(e)),
        };
        if read == 0 {
            break;
        }
        total += read;
        let so_far: String = buffer[..total]
            .iter()
            .map(|&b| if b.is_ascii() { char::from(b) } else { '?' })
            .collect();
        if let Some(end) = so_far.find("\r\n") {
            return Ok(Some(so_far[..end].to_owned()));
        }
    }
    Ok(None)
}

fn respond(stream: &mut TcpStream, status: &str, html: &str) -> Result<(), ProviderError> {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        html.len()
    );
    stream.write_all(head.as_bytes()).map_err(other)?;
    stream.write_all(html.as_bytes()).map_err(other)
}

fn page(signed_in: bool) -> String {
    let (title, text) = if signed_in {
        (
            "You're signed in",
            "Dayflower is adding your calendars. You can close this tab.",
        )
    } else {
        (
            "Sign-in didn't finish",
            "Nothing was changed. You can close this tab and try again in Dayflower.",
        )
    };
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Dayflower</title><meta name=\"viewport\" content=\"width=device-width\"><style>body{{font-family:'Segoe UI Variable','Segoe UI',sans-serif;display:grid;place-items:center;min-height:90vh;margin:0;background:#f3f3f3;color:#1a1a1a}}@media(prefers-color-scheme:dark){{body{{background:#202020;color:#fff}}}}main{{text-align:center;padding:24px}}h1{{font-weight:600;font-size:28px;margin:0 0 8px}}</style></head><body><main><h1>{title}</h1><p>{text}</p></main></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_the_rfc_example() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn random_strings_are_url_safe_and_different() {
        let a = random_string().unwrap();
        let b = random_string().unwrap();
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        );
    }

    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::{Arc, Mutex};
    use std::thread::{self, JoinHandle};

    use crate::http::{Environment, Http, HttpError, Request, Response};

    const SETTINGS_ID: &str = "client-id.apps.example";

    /// Google's token endpoint giving one answer, and every form posted to it.
    struct TokenEndpoint {
        answer: Option<String>,
        posted: Mutex<Vec<String>>,
    }

    impl Http for TokenEndpoint {
        fn send(&self, request: &Request<'_>) -> Result<Response, HttpError> {
            let body = request
                .content
                .map(|(_, b)| String::from_utf8_lossy(b).into_owned())
                .unwrap_or_default();
            self.posted.lock().unwrap().push(body);
            Ok(match &self.answer {
                Some(answer) => Response {
                    status: 200,
                    body: answer.clone().into_bytes(),
                    content_type: Some("application/json; charset=utf-8".to_owned()),
                },
                None => Response {
                    status: 404,
                    body: Vec::new(),
                    content_type: None,
                },
            })
        }
    }

    /// A browser that goes back to the loopback address with `query`, its `{state}` the request's state.
    fn browser(
        query: &'static str,
        done: Arc<Mutex<Option<JoinHandle<()>>>>,
    ) -> Arc<crate::http::OpenBrowser> {
        Arc::new(move |url: &str| {
            let parsed =
                parse_callback(&format!("GET /{} HTTP/1.1", &url[url.find('?').unwrap()..]))
                    .unwrap();
            let value = |key: &str| parsed.iter().find(|(k, _)| k == key).unwrap().1.clone();
            let port = value("redirect_uri")
                .trim_start_matches("http://127.0.0.1:")
                .trim_end_matches('/')
                .to_owned();
            let line = format!(
                "GET /?{} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                query.replace("{state}", &value("state"))
            );
            *done.lock().unwrap() = Some(thread::spawn(move || {
                let mut tcp = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
                tcp.write_all(line.as_bytes()).unwrap();
                let mut page = String::new();
                tcp.read_to_string(&mut page).unwrap();
            }));
            Ok(())
        })
    }

    fn client(
        answer: Option<String>,
        open: Arc<crate::http::OpenBrowser>,
    ) -> (OAuthClient, Arc<TokenEndpoint>) {
        let http = Arc::new(TokenEndpoint {
            answer,
            posted: Mutex::new(Vec::new()),
        });
        let mut env = Environment::new(http.clone(), open);
        env.now = Arc::new(|| "2026-11-06T08:00:00Z".parse().unwrap());
        let settings = GoogleOAuthSettings {
            client_id: SETTINGS_ID.to_owned(),
            client_secret: "client-secret".to_owned(),
        };
        (OAuthClient { settings, env }, http)
    }

    fn id_token(claims: &str) -> String {
        format!("h.{}.s", URL_SAFE_NO_PAD.encode(claims))
    }

    #[test]
    fn authorization_url_asks_for_offline_access_with_pkce() {
        let (oauth, _) = client(None, Arc::new(|_: &str| Ok(())));

        let url = oauth.authorization_url(
            "http://127.0.0.1:54321/",
            "challenge",
            "state-1",
            Some("me@example.com"),
        );
        let query =
            parse_callback(&format!("GET /{} HTTP/1.1", &url[url.find('?').unwrap()..])).unwrap();
        let value = |key: &str| {
            query
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str())
        };

        assert!(url.starts_with("https://accounts.google.com/o/oauth2/v2/auth?"));
        assert_eq!(value("client_id"), Some(SETTINGS_ID));
        assert_eq!(value("redirect_uri"), Some("http://127.0.0.1:54321/"));
        assert_eq!(value("response_type"), Some("code"));
        assert_eq!(value("code_challenge_method"), Some("S256"));
        assert_eq!(value("code_challenge"), Some("challenge"));
        assert_eq!(value("state"), Some("state-1"));
        assert_eq!(value("access_type"), Some("offline"));
        assert_eq!(value("prompt"), Some("select_account consent"));
        assert_eq!(value("login_hint"), Some("me@example.com"));
        assert_eq!(
            value("scope").unwrap().split(' ').collect::<Vec<_>>(),
            GoogleOAuthSettings::SCOPES
        );
    }

    #[test]
    fn id_token_claims_are_read() {
        let claims = parse_id_token(&id_token(
            r#"{"sub":"1234567890","email":"me@example.com","name":"Me Myself"}"#,
        ))
        .unwrap();

        assert_eq!(claims.subject, "1234567890");
        assert_eq!(claims.email, "me@example.com");
        assert_eq!(claims.name.as_deref(), Some("Me Myself"));
    }

    #[test]
    fn missing_calendar_permissions_are_reported_but_free_busy_is_optional() {
        let all = [
            "openid",
            GoogleOAuthSettings::CALENDAR_LIST_READ_ONLY_SCOPE,
            GoogleOAuthSettings::EVENTS_SCOPE,
        ];
        assert!(missing_scopes(&all).is_empty());
        assert_eq!(
            missing_scopes(&all[..2]),
            [GoogleOAuthSettings::EVENTS_SCOPE]
        );
    }

    #[test]
    fn callback_parameters_are_decoded() {
        for (line, key, value) in [
            ("GET /?state=s&code=4%2F0Abc HTTP/1.1", "code", "4/0Abc"),
            (
                "GET /?error=access_denied&state=s HTTP/1.1",
                "error",
                "access_denied",
            ),
        ] {
            let query = parse_callback(line).unwrap();
            assert_eq!(
                query
                    .iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v.as_str()),
                Some(value),
                "{line}"
            );
        }
    }

    #[test]
    fn other_requests_are_not_callbacks() {
        for line in [
            "GET /favicon.ico HTTP/1.1",
            "POST /?code=x HTTP/1.1",
            "garbage",
        ] {
            assert_eq!(parse_callback(line), None, "{line}");
        }
    }

    #[test]
    fn loopback_receiver_returns_the_redirect_and_shows_a_page() {
        let receiver = Loopback::new().unwrap();
        let redirect = receiver.redirect_uri();
        let port = receiver.port;
        let waiting = thread::spawn(move || receiver.wait_for_callback(&CancellationToken::new()));

        let get = |path: &str| {
            let mut tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
            tcp.write_all(format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").as_bytes())
                .unwrap();
            let mut page = String::new();
            tcp.read_to_string(&mut page).unwrap();
            page
        };
        let favicon = get("/favicon.ico");
        let page = get("/?state=s1&code=c1&scope=openid");
        let query = waiting.join().unwrap().unwrap();

        assert!(
            favicon.starts_with("HTTP/1.1 404 Not Found\r\n"),
            "{favicon}"
        );
        assert!(page.starts_with("HTTP/1.1 200 OK\r\n"), "{page}");
        assert!(page.contains("signed in"));
        assert!(query.contains(&("code".to_owned(), "c1".to_owned())));
        assert!(query.contains(&("state".to_owned(), "s1".to_owned())));
        assert!(redirect.starts_with("http://127.0.0.1:"));
    }

    #[test]
    fn sign_in_exchanges_the_code_and_checks_the_state() {
        let scopes = format!(
            "openid {} {}",
            GoogleOAuthSettings::CALENDAR_LIST_READ_ONLY_SCOPE,
            GoogleOAuthSettings::EVENTS_SCOPE
        );
        let answer = format!(
            r#"{{"access_token":"a","expires_in":3599,"refresh_token":"r","scope":"{scopes}","id_token":"{}"}}"#,
            id_token(r#"{"sub":"42","email":"me@example.com"}"#)
        );
        let done = Arc::new(Mutex::new(None));
        let (oauth, http) = client(
            Some(answer),
            browser("state={state}&code=the-code", done.clone()),
        );

        let signed_in = oauth.sign_in(None, &CancellationToken::new()).unwrap();
        done.lock().unwrap().take().unwrap().join().unwrap();

        assert_eq!(signed_in.subject, "42");
        assert_eq!(signed_in.refresh_token, "r");
        let posted = http.posted.lock().unwrap();
        assert_eq!(posted.len(), 1);
        assert!(posted[0].contains("code=the-code"));
        assert!(posted[0].contains("code_verifier="));
        assert!(posted[0].contains("grant_type=authorization_code"));
    }

    #[test]
    fn cancel_in_the_browser_cancels_the_sign_in() {
        let done = Arc::new(Mutex::new(None));
        let (oauth, _) = client(
            None,
            browser("error=access_denied&state={state}", done.clone()),
        );

        let error = oauth.sign_in(None, &CancellationToken::new()).unwrap_err();
        done.lock().unwrap().take().unwrap().join().unwrap();

        assert_eq!(error, ProviderError::Cancelled);
    }

    #[test]
    fn unticked_calendar_permission_fails_the_sign_in() {
        let answer = format!(
            r#"{{"access_token":"a","expires_in":3599,"refresh_token":"r","scope":"openid email","id_token":"{}"}}"#,
            id_token(r#"{"sub":"42","email":"me@example.com"}"#)
        );
        let done = Arc::new(Mutex::new(None));
        let (oauth, _) = client(Some(answer), browser("state={state}&code=c", done.clone()));

        let error = oauth.sign_in(None, &CancellationToken::new()).unwrap_err();
        done.lock().unwrap().take().unwrap().join().unwrap();

        assert_eq!(
            error,
            ProviderError::MissingPermissions(
                GoogleOAuthSettings::REQUIRED_SCOPES
                    .map(str::to_owned)
                    .to_vec()
            )
        );
    }

    /// Rust only: cancelling while the browser is away stops the sign-in and frees the loopback port.
    #[test]
    fn a_sign_in_cancelled_while_waiting_stops_and_frees_its_port() {
        let cancel = CancellationToken::new();
        let opened = Arc::new(Mutex::new(String::new()));
        let seen = opened.clone();
        let stop = cancel.clone();
        let (oauth, http) = client(
            None,
            Arc::new(move |url: &str| {
                *seen.lock().unwrap() = url.to_owned();
                let stop = stop.clone();
                thread::spawn(move || {
                    thread::sleep(std::time::Duration::from_millis(200));
                    stop.cancel();
                });
                Ok(())
            }),
        );

        let error = oauth.sign_in(None, &cancel).unwrap_err();

        assert_eq!(error, ProviderError::Cancelled);
        assert!(http.posted.lock().unwrap().is_empty());
        let url = opened.lock().unwrap().clone();
        let port: u16 = url
            .split("127.0.0.1%3A")
            .nth(1)
            .and_then(|rest| rest.split("%2F").next())
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            std::net::TcpListener::bind(("127.0.0.1", port)).is_ok(),
            "port {port} is still taken"
        );
    }

    /// Rust only: a browser that connects and says nothing doesn't keep a cancelled sign-in waiting.
    #[test]
    fn a_silent_browser_connection_doesnt_keep_a_cancelled_sign_in_waiting() {
        let receiver = Loopback::new().unwrap();
        let port = receiver.port;
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        let silent = thread::spawn(move || {
            let tcp = TcpStream::connect(("127.0.0.1", port)).unwrap();
            thread::sleep(std::time::Duration::from_millis(300));
            stop.cancel();
            thread::sleep(std::time::Duration::from_millis(300));
            drop(tcp);
        });

        assert_eq!(
            receiver.wait_for_callback(&cancel),
            Err(ProviderError::Cancelled)
        );
        silent.join().unwrap();
    }

    #[test]
    fn unescaping_leaves_what_isnt_utf8() {
        assert_eq!(unescape_data("%E2%82%AC=%zz"), "\u{20ac}=%zz");
        assert_eq!(unescape_data("%C3%A9%FF%41"), "\u{e9}%FFA");
        assert_eq!(unescape_data("%E2%82"), "%E2%82");
        assert_eq!(unescape_data("a%"), "a%");
    }
}

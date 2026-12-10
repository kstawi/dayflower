// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Windows' own web connection, WinHTTP (decided 2026-12-09): Windows' proxy settings (set by hand, detected, or from
//! a set-up script) and the certificates in Windows' store, as the C# app's HttpClient uses them over its own HTTP
//! code. A proxy in the `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY` environment variables comes first, as in .NET
//! (decided 2026-12-09; see [`crate::proxy`]).

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr;
use std::time::Duration;

use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_TIMEOUT, INTERNET_DEFAULT_HTTP_PORT, INTERNET_DEFAULT_HTTPS_PORT,
    SECURITY_FLAG_SECURE, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NAMED_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_AUTH_SCHEME_BASIC, WINHTTP_AUTH_SCHEME_DIGEST,
    WINHTTP_AUTH_SCHEME_NEGOTIATE, WINHTTP_AUTH_SCHEME_NTLM, WINHTTP_AUTH_TARGET_PROXY,
    WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_OPTION_PROXY, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURITY_FLAGS, WINHTTP_PROXY_INFO,
    WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryAuthSchemes,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpQueryOption, WinHttpReadData,
    WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetCredentials, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows::core::{Error, HRESULT, HSTRING, PCWSTR, PWSTR};

use crate::http::{Http, HttpError, Request, Response};
use crate::proxy::{Credentials, ProxyAddress, ProxySetting};

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    /// A handle a WinHTTP call returned, or that call's error when it's null.
    fn checked(raw: *mut c_void) -> Result<Self, HttpError> {
        if raw.is_null() {
            Err(failure(&Error::from_thread()))
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from WinHTTP, isn't null, and is closed only here, once.
        unsafe {
            // Nothing can be done about a handle that won't close.
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

// SAFETY: every WinHTTP handle may be used and closed from any thread (WinHTTP serialises calls on one handle). The
// one shared across threads is the session's; a request's connection and request handles are made, used and closed
// inside one `send`, so they never reach another thread although the type allows it.
unsafe impl Send for Handle {}
// SAFETY: as above: shared, the session is only passed to WinHTTP calls that WinHTTP allows at once from several
// threads, and the handle itself is never changed after it's set up.
unsafe impl Sync for Handle {}

fn failure(error: &Error) -> HttpError {
    if error.code() == HRESULT::from_win32(ERROR_WINHTTP_TIMEOUT) {
        HttpError::TimedOut("The request to Google timed out.".to_owned())
    } else {
        HttpError::Offline(format!(
            "Couldn't reach Google ({:#010x}): {}",
            error.code().0,
            error.message()
        ))
    }
}

/// Requests through WinHTTP, with the proxy from the environment or Windows' settings.
pub struct WinHttp {
    session: Handle,
    proxy: ProxySetting,
}

impl WinHttp {
    /// A session sending `user_agent` (the app's "Dayflower/<version>"), each step of a request given `timeout`
    /// (the C# app's HttpClient waits 60 seconds).
    ///
    /// # Errors
    ///
    /// [`HttpError::Offline`] when WinHTTP can't start.
    pub fn new(user_agent: &str, timeout: Duration) -> Result<Self, HttpError> {
        Self::with_proxy(user_agent, timeout, ProxySetting::from_environment())
    }

    /// A session as [`WinHttp::new`] makes it, with the proxy setting given rather than read from the environment.
    pub(crate) fn with_proxy(
        user_agent: &str,
        timeout: Duration,
        proxy: ProxySetting,
    ) -> Result<Self, HttpError> {
        let agent = HSTRING::from(user_agent);
        // A proxy from the environment is set on each request that goes through it; the rest go direct. With
        // Windows' settings, WinHTTP's own sign-in with the user's Windows account stays (decided 2026-12-09).
        let access = if proxy == ProxySetting::System {
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
        } else {
            WINHTTP_ACCESS_TYPE_NO_PROXY
        };
        // SAFETY: the agent text outlives the call, and no proxy is named, as both access types require.
        let session = Handle::checked(unsafe {
            WinHttpOpen(&agent, access, PCWSTR::null(), PCWSTR::null(), 0)
        })?;
        let ms = i32::try_from(timeout.as_millis()).unwrap_or(i32::MAX);
        // SAFETY: a session handle WinHTTP just opened.
        unsafe { WinHttpSetTimeouts(session.0, ms, ms, ms, ms) }.map_err(|e| failure(&e))?;
        // Redirects aren't followed: WinHTTP would send the access token on to another address, where .NET drops it.
        // Google's API doesn't redirect, so an answer of 3xx is an error of the call (decided 2026-12-09).
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
        // SAFETY: a session handle WinHTTP just opened; the option's value is the 4-byte number it reads.
        unsafe {
            WinHttpSetOption(
                Some(session.0.cast_const()),
                WINHTTP_OPTION_REDIRECT_POLICY,
                Some(&never),
            )
        }
        .map_err(|e| failure(&e))?;
        Ok(Self { session, proxy })
    }
}

/// The parts of an `https://host[:port]/path?query` (or `http://` for a test server) address WinHTTP takes apart.
struct Target<'a> {
    secure: bool,
    host: &'a str,
    port: u16,
    path: &'a str,
}

impl<'a> Target<'a> {
    fn parse(url: &'a str) -> Result<Self, HttpError> {
        let unusable = || HttpError::Offline(format!("Not an address Dayflower can open: {url}"));
        let (secure, rest) = if let Some(rest) = url.strip_prefix("https://") {
            (true, rest)
        } else if let Some(rest) = url.strip_prefix("http://") {
            (false, rest)
        } else {
            return Err(unusable());
        };
        let slash = rest.find('/').unwrap_or(rest.len());
        let (authority, path) = rest.split_at(slash);
        let (host, port) = match authority.rsplit_once(':') {
            Some((host, port)) => (host, port.parse().map_err(|_| unusable())?),
            None if secure => (authority, INTERNET_DEFAULT_HTTPS_PORT),
            None => (authority, INTERNET_DEFAULT_HTTP_PORT),
        };
        if host.is_empty() {
            return Err(unusable());
        }
        Ok(Self {
            secure,
            host,
            port,
            path: if path.is_empty() { "/" } else { path },
        })
    }
}

impl Http for WinHttp {
    fn send(&self, request: &Request<'_>) -> Result<Response, HttpError> {
        let target = Target::parse(request.url)?;
        let through = match &self.proxy {
            ProxySetting::System => None,
            ProxySetting::Unreadable(why) => return Err(HttpError::Offline(why.clone())),
            ProxySetting::Environment(proxy) => proxy
                .proxy_for(target.secure, target.host)
                .transpose()
                .map_err(HttpError::Offline)?,
        };
        let host = HSTRING::from(target.host);
        // SAFETY: the session is open and the host text outlives the call.
        let connection =
            Handle::checked(unsafe { WinHttpConnect(self.session.0, &host, target.port, 0) })?;

        let verb = HSTRING::from(request.method);
        let path = HSTRING::from(target.path);
        let flags = if target.secure {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        // SAFETY: the connection is open, the texts outlive the call, and null version, referrer and accept types
        // are WinHTTP's defaults (HTTP/1.1, none, none).
        let handle = Handle::checked(unsafe {
            WinHttpOpenRequest(
                connection.0,
                &verb,
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                flags,
            )
        })?;
        if let Some(proxy) = through {
            use_proxy(&handle, proxy)?;
        }

        let mut headers = String::new();
        if let Some(authorization) = request.authorization {
            headers.push_str(&format!("Authorization: {authorization}\r\n"));
        }
        if let Some((content_type, _)) = request.content {
            headers.push_str(&format!("Content-Type: {content_type}\r\n"));
        }
        let headers: Vec<u16> = headers.encode_utf16().collect();
        let body = request.content.map(|(_, body)| body).unwrap_or_default();
        let length = u32::try_from(body.len())
            .map_err(|_| HttpError::Offline("The request is too large to send.".to_owned()))?;
        let mut signed_in = false;
        let status = loop {
            // SAFETY: the request is open; the headers and body outlive the call, which reads `length` bytes of the
            // body.
            unsafe {
                WinHttpSendRequest(
                    handle.0,
                    (!headers.is_empty()).then_some(headers.as_slice()),
                    (!body.is_empty()).then_some(body.as_ptr().cast::<c_void>()),
                    length,
                    length,
                    0,
                )
            }
            .map_err(|e| failure(&e))?;
            // SAFETY: the request was sent; the reserved argument must be null.
            unsafe { WinHttpReceiveResponse(handle.0, ptr::null_mut()) }
                .map_err(|e| failure(&e))?;
            let status = status(&handle)?;
            // A proxy asking for a sign-in is given the credentials once, as .NET gives them.
            if status == 407
                && !signed_in
                && let Some(Credentials::Given {
                    user,
                    password,
                    domain,
                }) = through.and_then(|p| p.credentials.as_ref())
            {
                signed_in = true;
                if sign_in_to_proxy(&handle, user, password, domain)? {
                    continue;
                }
            }
            break status;
        };
        // A secure address answered without a secure connection: a proxy refused to connect to it, which .NET
        // reports as a failure to connect rather than as Google's answer.
        if target.secure && !secured(&handle)? {
            return Err(HttpError::Offline(format!(
                "The proxy answered {status} instead of connecting to Google."
            )));
        }
        let content_type = content_type(&handle)?;

        let mut body = Vec::new();
        loop {
            let mut available = 0_u32;
            // SAFETY: the answer has arrived; WinHTTP writes the count into `available`.
            unsafe { WinHttpQueryDataAvailable(handle.0, &raw mut available) }
                .map_err(|e| failure(&e))?;
            if available == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read = 0_u32;
            // SAFETY: `body` has `available` bytes free from `start`, which is all WinHTTP may write.
            unsafe {
                WinHttpReadData(
                    handle.0,
                    body[start..].as_mut_ptr().cast::<c_void>(),
                    available,
                    &raw mut read,
                )
            }
            .map_err(|e| failure(&e))?;
            body.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }

        Ok(Response {
            status: u16::try_from(status).map_err(|_| {
                HttpError::Offline(format!("Google answered with status {status}."))
            })?,
            body,
            content_type,
        })
    }
}

/// Sends the request through `proxy`, a proxy from the environment.
fn use_proxy(handle: &Handle, proxy: &ProxyAddress) -> Result<(), HttpError> {
    let mut name: Vec<u16> = format!("{}:{}", proxy.host, proxy.port)
        .encode_utf16()
        .chain([0])
        .collect();
    // Built in zeroed memory and filled in place, so the padding after the access type is zero too and every byte
    // WinHTTP is handed is set; the bypass list stays null.
    let mut info = MaybeUninit::<WINHTTP_PROXY_INFO>::zeroed();
    let fields = info.as_mut_ptr();
    // SAFETY: `fields` points to memory for one structure, zeroed; each field is written in place.
    unsafe {
        (&raw mut (*fields).dwAccessType).write(WINHTTP_ACCESS_TYPE_NAMED_PROXY);
        (&raw mut (*fields).lpszProxy).write(PWSTR(name.as_mut_ptr()));
    }
    // SAFETY: every byte of `info` is set (zeroed, then two fields written in place), and lives until the call below
    // has copied it.
    let bytes = unsafe {
        std::slice::from_raw_parts(info.as_ptr().cast::<u8>(), size_of::<WINHTTP_PROXY_INFO>())
    };
    // SAFETY: the request is open, and `info` and the null-ended proxy name it points to outlive the call, which
    // copies them.
    unsafe {
        WinHttpSetOption(
            Some(handle.0.cast_const()),
            WINHTTP_OPTION_PROXY,
            Some(bytes),
        )
    }
    .map_err(|e| failure(&e))?;
    // .NET never signs in to a proxy with the user's own Windows account; WinHTTP would, unasked, when the proxy asks
    // for NTLM or Negotiate and looks local.
    let high = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH.to_ne_bytes();
    // SAFETY: the request is open; the option's value is the 4-byte number it reads.
    unsafe {
        WinHttpSetOption(
            Some(handle.0.cast_const()),
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            Some(&high),
        )
    }
    .map_err(|e| failure(&e))
}

/// Gives the proxy that answered 407 the credentials, in the first of the ways it offers that .NET would choose
/// (Negotiate, NTLM, Digest, Basic). `false` when it offers none of them.
fn sign_in_to_proxy(
    handle: &Handle,
    user: &str,
    password: &str,
    domain: &str,
) -> Result<bool, HttpError> {
    let (mut offered, mut first, mut target) = (0_u32, 0_u32, 0_u32);
    // SAFETY: an answer of 407 has arrived; WinHTTP writes the three numbers. It fails without a `Proxy-Authenticate`
    // header, which means there's no way to sign in.
    if unsafe {
        WinHttpQueryAuthSchemes(handle.0, &raw mut offered, &raw mut first, &raw mut target)
    }
    .is_err()
    {
        return Ok(false);
    }
    let Some(scheme) = [
        WINHTTP_AUTH_SCHEME_NEGOTIATE.0,
        WINHTTP_AUTH_SCHEME_NTLM.0,
        WINHTTP_AUTH_SCHEME_DIGEST,
        WINHTTP_AUTH_SCHEME_BASIC.0,
    ]
    .into_iter()
    .find(|scheme| offered & scheme != 0) else {
        return Ok(false);
    };
    // .NET's Digest sign-in leaves the domain out, where WinHTTP would send it as the realm.
    let user = if domain.is_empty() || scheme == WINHTTP_AUTH_SCHEME_DIGEST {
        HSTRING::from(user)
    } else {
        HSTRING::from(format!("{domain}\\{user}"))
    };
    let password = HSTRING::from(password);
    // SAFETY: the request is open, the texts outlive the call, and the scheme is one the proxy offered.
    unsafe {
        WinHttpSetCredentials(
            handle.0,
            WINHTTP_AUTH_TARGET_PROXY,
            scheme,
            &user,
            &password,
            ptr::null_mut(),
        )
    }
    .map_err(|e| failure(&e))?;
    Ok(true)
}

/// Whether the answer came over a secure connection.
fn secured(handle: &Handle) -> Result<bool, HttpError> {
    let mut flags = 0_u32;
    let mut size = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: the answer has arrived; the flags are a 4-byte number WinHTTP writes into `flags`.
    unsafe {
        WinHttpQueryOption(
            handle.0,
            WINHTTP_OPTION_SECURITY_FLAGS,
            Some(ptr::from_mut(&mut flags).cast::<c_void>()),
            &raw mut size,
        )
    }
    .map_err(|e| failure(&e))?;
    Ok(flags & SECURITY_FLAG_SECURE != 0)
}

/// The answer's status code.
fn status(handle: &Handle) -> Result<u32, HttpError> {
    let mut status = 0_u32;
    let mut size = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: the answer has arrived; the status is read as a number into `status`, `size` bytes long.
    unsafe {
        WinHttpQueryHeaders(
            handle.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(ptr::from_mut(&mut status).cast::<c_void>()),
            &raw mut size,
            ptr::null_mut(),
        )
    }
    .map_err(|e| failure(&e))?;
    Ok(status)
}

/// The answer's `Content-Type` header, or `None` without one. A failure to read one that's there is an error, so an
/// answer is never read without its label.
fn content_type(handle: &Handle) -> Result<Option<String>, HttpError> {
    let mut size = 0_u32;
    // SAFETY: the answer has arrived; without a buffer WinHTTP only writes the header's length, in bytes, into `size`
    // (and fails, which is expected here).
    let _ = unsafe {
        WinHttpQueryHeaders(
            handle.0,
            WINHTTP_QUERY_CONTENT_TYPE,
            PCWSTR::null(),
            None,
            &raw mut size,
            ptr::null_mut(),
        )
    };
    if size == 0 {
        return Ok(None);
    }
    let mut text = vec![0_u16; (size as usize).div_ceil(2)];
    // SAFETY: `text` holds at least `size` bytes, the length WinHTTP asked for; it writes the header there and its
    // length, without the closing null, into `size`.
    unsafe {
        WinHttpQueryHeaders(
            handle.0,
            WINHTTP_QUERY_CONTENT_TYPE,
            PCWSTR::null(),
            Some(text.as_mut_ptr().cast::<c_void>()),
            &raw mut size,
            ptr::null_mut(),
        )
    }
    .map_err(|e| failure(&e))?;
    text.truncate(size as usize / 2);
    Ok(Some(String::from_utf16_lossy(&text)))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    /// A redirect comes back as it is: the access token never reaches the address it points to.
    #[test]
    fn redirects_are_not_followed() {
        let elsewhere = TcpListener::bind("127.0.0.1:0").unwrap();
        let other_port = elsewhere.local_addr().unwrap().port();
        elsewhere.set_nonblocking(true).unwrap();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let answer = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut buffer = [0; 4096];
            let mut seen = Vec::new();
            while !String::from_utf8_lossy(&seen).contains("\r\n\r\n") {
                let read = stream.read(&mut buffer).unwrap();
                seen.extend_from_slice(&buffer[..read]);
            }
            let head = format!(
                "HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:{other_port}/stolen\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(head.as_bytes()).unwrap();
        });

        let http = system();
        let response = http
            .send(&Request {
                method: "GET",
                url: &format!("http://127.0.0.1:{port}/calendar/v3/users/me/calendarList"),
                authorization: Some("Bearer access-1"),
                content: None,
            })
            .unwrap();
        answer.join().unwrap();

        assert_eq!(response.status, 307);
        assert!(elsewhere.accept().is_err(), "the redirect was followed");
    }

    /// One exchange with a server on this PC: what WinHTTP sent, and what it made of the answer.
    #[test]
    fn a_request_goes_out_and_its_answer_comes_back() {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let answer = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut seen = Vec::new();
            let mut buffer = [0; 4096];
            // The head, then the 15-byte body.
            while !String::from_utf8_lossy(&seen).contains("\r\n\r\n{\"summary\":\"x\"}") {
                let read = stream.read(&mut buffer).unwrap();
                seen.extend_from_slice(&buffer[..read]);
            }
            stream
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=us-ascii\r\nContent-Length: 7\r\nConnection: close\r\n\r\nnothing")
                .unwrap();
            String::from_utf8(seen).unwrap()
        });

        let http = system();
        let url =
            format!("http://127.0.0.1:{port}/calendar/v3/calendars/a%40b/events?sendUpdates=all");
        let response = http
            .send(&Request {
                method: "PATCH",
                url: &url,
                authorization: Some("Bearer access-1"),
                content: Some(("application/json; charset=utf-8", br#"{"summary":"x"}"#)),
            })
            .unwrap();

        assert_eq!(
            response,
            Response {
                status: 404,
                body: b"nothing".to_vec(),
                content_type: Some("text/plain; charset=us-ascii".to_owned()),
            }
        );
        let request = answer.join().unwrap();
        assert!(
            request.starts_with(
                "PATCH /calendar/v3/calendars/a%40b/events?sendUpdates=all HTTP/1.1\r\n"
            ),
            "{request}"
        );
        assert!(
            request.contains("\r\nAuthorization: Bearer access-1\r\n"),
            "{request}"
        );
        assert!(
            request.contains("\r\nContent-Type: application/json; charset=utf-8\r\n"),
            "{request}"
        );
        assert!(
            request.contains("\r\nUser-Agent: Dayflower/test\r\n"),
            "{request}"
        );
        assert!(request.contains("\r\nContent-Length: 15\r\n"), "{request}");
    }

    #[test]
    fn nobody_listening_is_offline() {
        // A port just freed, so nothing listens on it.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let http = system();
        let error = http
            .send(&Request {
                method: "GET",
                url: &format!("http://127.0.0.1:{port}/"),
                authorization: None,
                content: None,
            })
            .unwrap_err();
        assert!(matches!(error, HttpError::Offline(_)), "{error:?}");
    }

    /// A stand-in proxy on this PC: each connection is sent the next of `answers` after one request head, then closed.
    /// Returns its port and, after the last answer or 10 seconds without a connection, the heads it was sent.
    fn stand_in(answers: Vec<String>) -> (u16, thread::JoinHandle<Vec<String>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        server.set_nonblocking(true).unwrap();
        let heads = thread::spawn(move || {
            let mut heads = Vec::new();
            for answer in answers {
                let deadline = std::time::Instant::now() + Duration::from_secs(10);
                let mut stream = loop {
                    match server.accept() {
                        Ok((stream, _)) => break stream,
                        Err(_) if std::time::Instant::now() < deadline => {
                            thread::sleep(Duration::from_millis(10));
                        }
                        Err(_) => return heads,
                    }
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(10)))
                    .unwrap();
                let mut seen = Vec::new();
                let mut buffer = [0; 4096];
                while !String::from_utf8_lossy(&seen).contains("\r\n\r\n") {
                    match stream.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => seen.extend_from_slice(&buffer[..read]),
                    }
                }
                heads.push(String::from_utf8_lossy(&seen).into_owned());
                let _ = stream.write_all(answer.as_bytes());
            }
            heads
        });
        (port, heads)
    }

    fn through(port: u16, credentials: &str) -> WinHttp {
        let proxy = ProxySetting::from_variables(|name| {
            (name == "HTTPS_PROXY" || name == "HTTP_PROXY")
                .then(|| format!("{credentials}127.0.0.1:{port}"))
        });
        WinHttp::with_proxy("Dayflower/test", Duration::from_secs(10), proxy).unwrap()
    }

    fn get(http: &WinHttp, url: &str) -> Result<Response, HttpError> {
        http.send(&Request {
            method: "GET",
            url,
            authorization: Some("Bearer access-1"),
            content: None,
        })
    }

    const CLOSE: &str = "Content-Length: 0\r\nConnection: close\r\n\r\n";

    /// A session with Windows' own settings, whatever the PC's environment holds.
    fn system() -> WinHttp {
        WinHttp::with_proxy(
            "Dayflower/test",
            Duration::from_secs(10),
            ProxySetting::System,
        )
        .unwrap()
    }

    fn ask_proxy() -> String {
        format!(
            "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"corp\"\r\n{CLOSE}"
        )
    }

    #[test]
    fn a_plain_request_goes_through_the_proxy_from_the_environment() {
        let (port, heads) = stand_in(vec![
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 2\r\nConnection: close\r\n\r\nhi"
                .to_owned(),
        ]);
        let response = get(&through(port, ""), "http://calendar.test/x").unwrap();
        let heads = heads.join().unwrap();
        assert_eq!(
            (response.status, response.body.as_slice()),
            (200, b"hi".as_slice())
        );
        assert!(
            heads[0].starts_with("GET http://calendar.test/x HTTP/1.1\r\n"),
            "{heads:?}"
        );
    }

    #[test]
    fn a_proxy_that_refuses_a_secure_address_is_a_failure_to_connect() {
        let (port, heads) = stand_in(vec![format!("HTTP/1.1 403 Forbidden\r\n{CLOSE}")]);
        let error = get(&through(port, ""), "https://calendar.test/x").unwrap_err();
        let heads = heads.join().unwrap();
        assert!(
            heads[0].starts_with("CONNECT calendar.test:443 HTTP/1.1\r\n"),
            "{heads:?}"
        );
        assert_eq!(
            error,
            HttpError::Offline(
                "The proxy answered 403 instead of connecting to Google.".to_owned()
            )
        );
    }

    #[test]
    fn a_proxy_asking_for_a_sign_in_is_given_the_credentials_once() {
        let (port, heads) = stand_in(vec![ask_proxy(), ask_proxy()]);
        let error = get(
            &through(port, "CORP%5Cme:p%40ss@"),
            "https://calendar.test/x",
        )
        .unwrap_err();
        let heads = heads.join().unwrap();
        assert_eq!(heads.len(), 2, "{heads:?}");
        assert!(!heads[0].contains("Proxy-Authorization"), "{heads:?}");
        // .NET's Basic sign-in: `domain\user:password` in Base64.
        let basic =
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, "CORP\\me:p@ss");
        assert!(
            heads[1].contains(&format!("\r\nProxy-Authorization: Basic {basic}\r\n")),
            "{heads:?}"
        );
        assert_eq!(
            error,
            HttpError::Offline(
                "The proxy answered 407 instead of connecting to Google.".to_owned()
            )
        );
    }

    #[test]
    fn a_proxy_asking_for_a_sign_in_without_credentials_is_a_failure_to_connect() {
        let (port, heads) = stand_in(vec![ask_proxy()]);
        let error = get(&through(port, ""), "https://calendar.test/x").unwrap_err();
        assert_eq!(heads.join().unwrap().len(), 1);
        assert!(matches!(error, HttpError::Offline(_)), "{error:?}");
    }

    /// A stand-in proxy that keeps its one connection open, as NTLM and Negotiate need: each request head there is
    /// sent the next of `answers`. Returns its port and, once the connection closes or goes quiet, the heads it got.
    fn kept_open(answers: Vec<String>) -> (u16, thread::JoinHandle<Vec<String>>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let heads = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut heads = Vec::new();
            for answer in answers {
                let mut seen = Vec::new();
                let mut byte = [0; 1];
                while !seen.ends_with(b"\r\n\r\n") {
                    match stream.read(&mut byte) {
                        Ok(1) => seen.push(byte[0]),
                        _ => return heads,
                    }
                }
                heads.push(String::from_utf8_lossy(&seen).into_owned());
                if stream.write_all(answer.as_bytes()).is_err() {
                    break;
                }
            }
            heads
        });
        (port, heads)
    }

    #[test]
    fn a_proxy_from_the_environment_never_gets_the_windows_sign_in() {
        let ask = "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Negotiate\r\nProxy-Authenticate: NTLM\r\nContent-Length: 0\r\n\r\n";
        for url in ["http://calendar.test/x", "https://calendar.test/x"] {
            let (port, heads) = kept_open(vec![ask.to_owned(); 3]);
            // A name without dots, which WinHTTP takes for one on the local network.
            let proxy = ProxySetting::from_variables(|name| {
                (name == "HTTPS_PROXY" || name == "HTTP_PROXY").then(|| format!("localhost:{port}"))
            });
            let http =
                WinHttp::with_proxy("Dayflower/test", Duration::from_secs(10), proxy).unwrap();
            let result = get(&http, url);
            drop(http);
            let heads = heads.join().unwrap();
            assert_eq!(heads.len(), 1, "{url}: {heads:?}");
            assert!(
                !heads[0].contains("Proxy-Authorization"),
                "{url}: {heads:?}"
            );
            match result {
                Ok(response) => assert!(url.starts_with("http:") && response.status == 407),
                Err(error) => assert!(
                    url.starts_with("https:") && matches!(error, HttpError::Offline(_)),
                    "{url}: {error:?}"
                ),
            }
        }
    }

    #[test]
    fn a_digest_sign_in_takes_the_realm_from_the_proxy() {
        let ask = format!(
            "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Digest realm=\"corp\", nonce=\"0123456789abcdef\", qop=\"auth\"\r\n{CLOSE}"
        );
        let (port, heads) = stand_in(vec![ask.clone(), ask]);
        let error = get(
            &through(port, "CORP%5Cme:p%40ss@"),
            "https://calendar.test/x",
        )
        .unwrap_err();
        let heads = heads.join().unwrap();
        assert_eq!(heads.len(), 2, "{heads:?}");
        let digest = heads[1]
            .lines()
            .find_map(|line| line.strip_prefix("Proxy-Authorization: Digest "))
            .unwrap_or_default();
        assert!(
            digest.contains("username=\"me\"") && digest.contains("realm=\"corp\""),
            "{digest}"
        );
        assert!(matches!(error, HttpError::Offline(_)), "{error:?}");
    }

    #[test]
    fn addresses_without_a_proxy_of_their_own_go_direct() {
        // Nothing listens where the proxy would be, so only a direct request succeeds.
        let nowhere = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        for variables in [
            vec![("HTTPS_PROXY", format!("127.0.0.1:{nowhere}"))],
            vec![
                ("HTTP_PROXY", format!("127.0.0.1:{nowhere}")),
                ("NO_PROXY", "localhost, 127.0.0.1".to_owned()),
            ],
        ] {
            let (port, heads) = stand_in(vec![format!("HTTP/1.1 204 No Content\r\n{CLOSE}")]);
            let proxy = ProxySetting::from_variables(|name| {
                variables
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| v.clone())
            });
            let http =
                WinHttp::with_proxy("Dayflower/test", Duration::from_secs(10), proxy).unwrap();
            let response = get(&http, &format!("http://127.0.0.1:{port}/x")).unwrap();
            assert_eq!(response.status, 204, "{variables:?}");
            assert!(
                heads.join().unwrap()[0].starts_with("GET /x HTTP/1.1\r\n"),
                "{variables:?}"
            );
        }
    }

    #[test]
    fn a_proxy_windows_can_t_use_fails_before_anything_is_sent() {
        for (value, wanted) in [
            ("socks5://127.0.0.1:1", "only http:// proxies work"),
            ("2130706433:1", "can't be read"),
        ] {
            let proxy = ProxySetting::from_variables(|name| {
                (name == "HTTPS_PROXY").then(|| value.to_owned())
            });
            let http =
                WinHttp::with_proxy("Dayflower/test", Duration::from_secs(10), proxy).unwrap();
            let error = get(&http, "https://calendar.test/x").unwrap_err();
            assert!(
                matches!(&error, HttpError::Offline(message) if message.contains(wanted)),
                "{value}: {error:?}"
            );
        }
    }

    #[test]
    fn addresses_are_taken_apart() {
        let t = Target::parse("https://www.googleapis.com/calendar/v3/x?y=1").unwrap();
        assert!(
            t.secure
                && t.host == "www.googleapis.com"
                && t.port == 443
                && t.path == "/calendar/v3/x?y=1"
        );
        let t = Target::parse("https://oauth2.googleapis.com").unwrap();
        assert!(t.port == 443 && t.path == "/");
        assert!(Target::parse("ftp://x/").is_err());
        assert!(Target::parse("https://:5/").is_err());
    }
}

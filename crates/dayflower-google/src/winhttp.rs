// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Windows' own web connection, WinHTTP (decided 2026-12-09): Windows' proxy settings (set by hand, detected, or from
//! a set-up script) and the certificates in Windows' store, as the C# app's HttpClient uses them over its own HTTP
//! code. Unlike .NET, WinHTTP doesn't read the `HTTPS_PROXY` and `HTTP_PROXY` environment variables.

use std::ffi::c_void;
use std::ptr;
use std::time::Duration;

use windows::Win32::Networking::WinHttp::{
    ERROR_WINHTTP_TIMEOUT, INTERNET_DEFAULT_HTTP_PORT, INTERNET_DEFAULT_HTTPS_PORT,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
    WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{Error, HRESULT, HSTRING, PCWSTR};

use crate::http::{Http, HttpError, Request, Response};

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

/// Requests through WinHTTP, with Windows' proxy settings.
pub struct WinHttp {
    session: Handle,
}

impl WinHttp {
    /// A session sending `user_agent` (the app's "Dayflower/<version>"), each step of a request given `timeout`
    /// (the C# app's HttpClient waits 60 seconds).
    ///
    /// # Errors
    ///
    /// [`HttpError::Offline`] when WinHTTP can't start.
    pub fn new(user_agent: &str, timeout: Duration) -> Result<Self, HttpError> {
        let agent = HSTRING::from(user_agent);
        // SAFETY: the agent text outlives the call, and no proxy is named, as the automatic access type requires.
        let session = Handle::checked(unsafe {
            WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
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
        Ok(Self { session })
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
        // SAFETY: the request is open; the headers and body outlive the call, which reads `length` bytes of the body.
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
        unsafe { WinHttpReceiveResponse(handle.0, ptr::null_mut()) }.map_err(|e| failure(&e))?;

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

        let http = WinHttp::new("Dayflower/test", Duration::from_secs(10)).unwrap();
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

        let http = WinHttp::new("Dayflower/test", Duration::from_secs(10)).unwrap();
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
        let http = WinHttp::new("Dayflower/test", Duration::from_secs(10)).unwrap();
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

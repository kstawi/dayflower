// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Downloads through Windows' own web connection, WinHTTP, for updates (decided 2026-12-11): Windows' proxy settings
//! (set by hand, detected, or from a set-up script) and the certificates in Windows' store, as the C# app's
//! Velopack downloads them through .NET's HttpClient. A proxy in the `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY`
//! environment variables comes first, read as the Google connection reads it (`dayflower_google::ProxySetting`), as
//! HttpClient takes it (decided 2026-12-11). Redirects are followed here, not by WinHTTP, as .NET's HttpClient
//! follows them: each address on the way gets its own choice of proxy (`NO_PROXY` included) and its own proxy
//! sign-in; a secure address is never followed to a plain one; at most 50 in a row (`MaxAutomaticRedirections`).

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr;

use dayflower_google::{Credentials, ProxyAddress, ProxySetting};
use windows::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTP_PORT, INTERNET_DEFAULT_HTTPS_PORT, SECURITY_FLAG_SECURE,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ACCESS_TYPE_NAMED_PROXY,
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_AUTH_SCHEME_BASIC, WINHTTP_AUTH_SCHEME_DIGEST,
    WINHTTP_AUTH_SCHEME_NEGOTIATE, WINHTTP_AUTH_SCHEME_NTLM, WINHTTP_AUTH_TARGET_PROXY,
    WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_AUTOLOGON_POLICY, WINHTTP_OPTION_PROXY, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURITY_FLAGS, WINHTTP_PROXY_INFO,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_FLAG_NUMBER64,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryAuthSchemes, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpQueryOption, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetCredentials, WinHttpSetOption,
};
use windows::core::{Error, HSTRING, PCWSTR, PWSTR};

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn checked(raw: *mut c_void, url: &str) -> Result<Self, String> {
        if raw.is_null() {
            Err(failure(url, &Error::from_thread()))
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: a handle WinHTTP gave, closed only here, once.
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// What went wrong with `url`, the address on the way that failed.
fn failure(url: &str, error: &Error) -> String {
    format!(
        "Couldn't download {url} ({:#010x}): {}",
        error.code().0,
        error.message()
    )
}

/// The answers .NET's HttpClient follows to their `Location`.
const REDIRECTS: [u32; 6] = [300, 301, 302, 303, 307, 308];

/// How many redirects in a row are followed, as .NET's `MaxAutomaticRedirections`.
const MAX_REDIRECTS: usize = 50;

/// One address's request, open, with its answer's status.
struct Answer {
    // The request's session and connection stay open while its body is read; they close after it (fields drop in
    // this order).
    request: Handle,
    _connection: Handle,
    _session: Handle,
    status: u32,
}

/// Gets `url` with the given headers, through `proxy` (the app gives [`ProxySetting::from_environment`]), and hands
/// the answer's body to `chunk` as it arrives, with the full length when the server gave it.
///
/// # Errors
///
/// Why there was no answer, an answer other than success (2xx), or what `chunk` said.
pub(crate) fn get(
    proxy: &ProxySetting,
    url: &str,
    headers: &[(&str, &str)],
    mut chunk: impl FnMut(&[u8], Option<u64>) -> Result<(), String>,
) -> Result<(), String> {
    let headers: String = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}\r\n"))
        .collect();
    let headers: Vec<u16> = headers.encode_utf16().collect();
    let mut url = url.to_owned();
    let mut redirects = 0;
    let answer = loop {
        let answer = request(proxy, &url, &headers)?;
        if REDIRECTS.contains(&answer.status)
            && redirects < MAX_REDIRECTS
            && let Some(next) = text(&answer.request, WINHTTP_QUERY_LOCATION)
                .and_then(|location| next_hop(&url, &location))
        {
            redirects += 1;
            url = next;
            continue;
        }
        break answer;
    };
    let (status, request) = (answer.status, &answer.request);
    if !(200..300).contains(&status) {
        return Err(format!("{url} answered {status}"));
    }
    let length = number::<u64>(
        request,
        WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER64,
    );

    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let mut available = 0u32;
        // SAFETY: the answer has arrived; WinHTTP writes the count.
        unsafe { WinHttpQueryDataAvailable(request.0, &raw mut available) }
            .map_err(|e| failure(&url, &e))?;
        if available == 0 {
            return Ok(());
        }
        let wanted = buffer.len().min(available as usize);
        let mut read = 0u32;
        // SAFETY: the buffer has `wanted` bytes, all WinHTTP is allowed to write.
        unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                u32::try_from(wanted).unwrap_or(u32::MAX),
                &raw mut read,
            )
        }
        .map_err(|e| failure(&url, &e))?;
        if read == 0 {
            return Ok(());
        }
        chunk(&buffer[..read as usize], length)?;
    }
}

/// Sends one address's request: through the proxy its address gets, signed in once when the proxy asks, and with
/// WinHTTP's own redirects off (they're followed in [`get`]).
fn request(proxy: &ProxySetting, url: &str, headers: &[u16]) -> Result<Answer, String> {
    let address = Address::parse(url)?;
    let (secure, host, port, path) = (
        address.secure,
        address.host.as_str(),
        address.port,
        address.path.as_str(),
    );
    let through = match proxy {
        ProxySetting::System => None,
        ProxySetting::Unreadable(why) => return Err(why.clone()),
        ProxySetting::Environment(proxy) => proxy.proxy_for(secure, host).transpose()?,
    };
    // A proxy from the environment is set on the request that goes through it, and the rest go direct; otherwise
    // Windows' settings apply.
    let access = if *proxy == ProxySetting::System {
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY
    } else {
        WINHTTP_ACCESS_TYPE_NO_PROXY
    };
    // SAFETY: the agent text outlives the call; neither access type takes a proxy name or bypass list.
    let session = Handle::checked(
        unsafe {
            WinHttpOpen(
                &HSTRING::from("Dayflower"),
                access,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        },
        url,
    )?;
    let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_ne_bytes();
    // SAFETY: an open session; the option's value is the 4-byte number it reads.
    unsafe {
        WinHttpSetOption(
            Some(session.0.cast_const()),
            WINHTTP_OPTION_REDIRECT_POLICY,
            Some(&never),
        )
    }
    .map_err(|e| failure(url, &e))?;
    // SAFETY: an open session, and a host text that outlives the call.
    let connection = Handle::checked(
        unsafe { WinHttpConnect(session.0, &HSTRING::from(host), port, 0) },
        url,
    )?;
    let flags = if secure {
        WINHTTP_FLAG_SECURE
    } else {
        WINHTTP_OPEN_REQUEST_FLAGS(0)
    };
    // SAFETY: an open connection, texts that outlive the call, and WinHTTP's defaults for version, referrer and
    // accepted types.
    let request = Handle::checked(
        unsafe {
            WinHttpOpenRequest(
                connection.0,
                &HSTRING::from("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                ptr::null(),
                flags,
            )
        },
        url,
    )?;
    if let Some(proxy) = through {
        use_proxy(&request, proxy).map_err(|e| format!("{e} ({url})"))?;
    }
    let mut signed_in = false;
    loop {
        // SAFETY: an open request and headers that outlive the call; there's no body.
        unsafe {
            WinHttpSendRequest(
                request.0,
                (!headers.is_empty()).then_some(headers),
                None,
                0,
                0,
                0,
            )
        }
        .map_err(|e| failure(url, &e))?;
        // SAFETY: the request was sent; the reserved argument is null.
        unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) }
            .map_err(|e| failure(url, &e))?;
        // A proxy asking for a sign-in is given the credentials once, as .NET gives them.
        let asked = number::<u32>(
            &request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
        ) == Some(407);
        if asked
            && !signed_in
            && let Some(Credentials::Given {
                user,
                password,
                domain,
            }) = through.and_then(|p| p.credentials.as_ref())
        {
            signed_in = true;
            if sign_in_to_proxy(&request, user, password, domain)
                .map_err(|e| format!("{e} ({url})"))?
            {
                continue;
            }
        }
        break;
    }
    let status = number::<u32>(
        &request,
        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
    )
    .ok_or_else(|| format!("{url} gave no status"))?;
    // A secure address answered without a secure connection: a proxy refused to connect to it, which .NET reports as
    // a failure to connect rather than as the server's answer (as the Google connection checks).
    if secure && !secured(&request).map_err(|e| format!("{e} ({url})"))? {
        return Err(format!(
            "The proxy answered {status} instead of connecting to {host}."
        ));
    }
    Ok(Answer {
        request,
        _connection: connection,
        _session: session,
        status,
    })
}

/// Where a redirect from `current` to `location` goes, as .NET's `new Uri(current, location)` makes it (RFC 3986's
/// resolution: the fragment dropped, a query alone keeping the path, `.` and `..` resolved; a scheme like the current
/// one with no `//` is a relative address); `None` when it isn't followed: another scheme (`\\\\server\\share` is
/// `file:`), no address .NET can make, or a secure address to a plain one (.NET's HttpClient refuses that).
fn next_hop(current: &str, location: &str) -> Option<String> {
    let base = Address::parse(current).ok()?;
    let location = location.split('#').next().unwrap_or_default();
    let next = match split_scheme(location) {
        Some((scheme, rest))
            if matches!(scheme.as_str(), "http" | "https") && rest.starts_with("//") =>
        {
            Address::parse(location).ok()?
        }
        Some((scheme, rest)) if scheme == base.scheme() => base.resolve(rest)?,
        Some(_) => return None,
        None if location.starts_with("\\\\") => return None,
        None => base.resolve(location)?,
    };
    (!(base.secure && !next.secure)).then(|| next.to_url())
}

/// The scheme (lower case) and the rest, when `location` starts with one: a colon before any `/`, `?` or `#`.
fn split_scheme(location: &str) -> Option<(String, &str)> {
    let head = location.split(['/', '?', '#']).next().unwrap_or_default();
    let (scheme, _) = head.split_once(':')?;
    let valid = scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
    valid.then(|| (scheme.to_ascii_lowercase(), &location[scheme.len() + 1..]))
}

/// A text header of the answer, such as its `Location`; `None` when it isn't there.
fn text(request: &Handle, query: u32) -> Option<String> {
    let mut size = 0u32;
    // SAFETY: the answer has arrived; with no buffer, only the size is written.
    let _ = unsafe {
        WinHttpQueryHeaders(
            request.0,
            query,
            PCWSTR::null(),
            None,
            &raw mut size,
            ptr::null_mut(),
        )
    };
    if size == 0 {
        return None;
    }
    let mut value = vec![0u16; (size as usize).div_ceil(2)];
    // SAFETY: the buffer holds `size` bytes, as WinHTTP is told.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            query,
            PCWSTR::null(),
            Some(value.as_mut_ptr().cast()),
            &raw mut size,
            ptr::null_mut(),
        )
    }
    .ok()?;
    value.truncate(size as usize / 2);
    Some(String::from_utf16_lossy(&value))
}

/// Sends the request through `proxy`, a proxy from the environment, as the Google connection does.
fn use_proxy(request: &Handle, proxy: &ProxyAddress) -> Result<(), String> {
    let mut name: Vec<u16> = format!("{}:{}", proxy.host, proxy.port)
        .encode_utf16()
        .chain([0])
        .collect();
    // Built in zeroed memory and filled in place, so every byte WinHTTP is handed is set; the bypass list stays null.
    let mut info = MaybeUninit::<WINHTTP_PROXY_INFO>::zeroed();
    let fields = info.as_mut_ptr();
    // SAFETY: `fields` points to memory for one structure, zeroed; each field is written in place.
    unsafe {
        (&raw mut (*fields).dwAccessType).write(WINHTTP_ACCESS_TYPE_NAMED_PROXY);
        (&raw mut (*fields).lpszProxy).write(PWSTR(name.as_mut_ptr()));
    }
    // SAFETY: every byte of `info` is set, and it lives until the call below has copied it.
    let bytes = unsafe {
        std::slice::from_raw_parts(info.as_ptr().cast::<u8>(), size_of::<WINHTTP_PROXY_INFO>())
    };
    // SAFETY: an open request; `info` and the proxy name it points to outlive the call, which copies them.
    unsafe {
        WinHttpSetOption(
            Some(request.0.cast_const()),
            WINHTTP_OPTION_PROXY,
            Some(bytes),
        )
    }
    .map_err(|e| failure("the update", &e))?;
    // .NET never signs in to a proxy with the user's own Windows account; WinHTTP would, unasked, for a local one.
    let high = WINHTTP_AUTOLOGON_SECURITY_LEVEL_HIGH.to_ne_bytes();
    // SAFETY: an open request; the option's value is the 4-byte number it reads.
    unsafe {
        WinHttpSetOption(
            Some(request.0.cast_const()),
            WINHTTP_OPTION_AUTOLOGON_POLICY,
            Some(&high),
        )
    }
    .map_err(|e| failure("the update", &e))
}

/// Gives the proxy that answered 407 the credentials, in the first of the ways it offers that .NET would choose
/// (Negotiate, NTLM, Digest, Basic), as the Google connection does. `false` when it offers none of them.
fn sign_in_to_proxy(
    request: &Handle,
    user: &str,
    password: &str,
    domain: &str,
) -> Result<bool, String> {
    let (mut offered, mut first, mut target) = (0_u32, 0_u32, 0_u32);
    // SAFETY: an answer of 407 has arrived; WinHTTP writes the three numbers. It fails without a
    // `Proxy-Authenticate` header, which means there's no way to sign in.
    if unsafe {
        WinHttpQueryAuthSchemes(request.0, &raw mut offered, &raw mut first, &raw mut target)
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
    // SAFETY: an open request, texts that outlive the call, and a scheme the proxy offered.
    unsafe {
        WinHttpSetCredentials(
            request.0,
            WINHTTP_AUTH_TARGET_PROXY,
            scheme,
            &user,
            &HSTRING::from(password),
            ptr::null_mut(),
        )
    }
    .map_err(|e| failure("the update", &e))?;
    Ok(true)
}

/// Whether the answer came over a secure connection.
fn secured(request: &Handle) -> Result<bool, String> {
    let mut flags = 0_u32;
    let mut size = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: the answer has arrived; the flags are a 4-byte number WinHTTP writes into `flags`.
    unsafe {
        WinHttpQueryOption(
            request.0,
            WINHTTP_OPTION_SECURITY_FLAGS,
            Some((&raw mut flags).cast::<c_void>()),
            &raw mut size,
        )
    }
    .map_err(|e| failure("the update", &e))?;
    Ok(flags & SECURITY_FLAG_SECURE != 0)
}

/// A number from the answer's headers, of the size the flag asks for; `None` when it isn't there.
fn number<T: Default + Copy>(request: &Handle, query: u32) -> Option<T> {
    let mut value = T::default();
    let mut size = u32::try_from(size_of::<T>()).unwrap_or(0);
    // SAFETY: the answer has arrived; WinHTTP writes at most `size` bytes into `value`, which is that size.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            query,
            PCWSTR::null(),
            Some((&raw mut value).cast()),
            &raw mut size,
            ptr::null_mut(),
        )
    }
    .ok()?;
    Some(value)
}

/// An address requests can go to: `http` or `https`, a host (in lower case, an IPv6 address in brackets), a port and
/// the path with its query; no user info and no fragment, as .NET's `Uri` gives them to HttpClient.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Address {
    secure: bool,
    host: String,
    port: u16,
    /// From the first `/`, with `.` and `..` resolved, and the query.
    path: String,
}

impl Address {
    fn parse(url: &str) -> Result<Self, String> {
        let unusable = || format!("Not an address updates can come from: {url}");
        let (scheme, rest) = split_scheme(url).ok_or_else(unusable)?;
        let secure = match scheme.as_str() {
            "https" => true,
            "http" => false,
            _ => return Err(unusable()),
        };
        let rest = rest.strip_prefix("//").ok_or_else(unusable)?;
        let rest = rest.split('#').next().unwrap_or_default();
        let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        // User info isn't sent.
        let authority = authority
            .rsplit_once('@')
            .map_or(authority, |(_, host)| host);
        let (host, port) = match authority.strip_prefix('[') {
            Some(ipv6) => {
                let (inside, after) = ipv6.split_once(']').ok_or_else(unusable)?;
                (format!("[{inside}]"), after.strip_prefix(':'))
            }
            None => match authority.rsplit_once(':') {
                Some((host, port)) => (host.to_owned(), Some(port)),
                None => (authority.to_owned(), None),
            },
        };
        let default = if secure {
            INTERNET_DEFAULT_HTTPS_PORT
        } else {
            INTERNET_DEFAULT_HTTP_PORT
        };
        let port = match port.filter(|p| !p.is_empty()) {
            Some(port) => port.parse().map_err(|_| unusable())?,
            None => default,
        };
        if host.is_empty() || host == "[]" {
            return Err(unusable());
        }
        let (path, query) = path
            .split_once('?')
            .map_or((path, None), |(p, q)| (p, Some(q)));
        let path = if path.is_empty() {
            "/".to_owned()
        } else {
            without_dots(path)
        };
        Ok(Self {
            secure,
            host: host.to_ascii_lowercase(),
            port,
            path: query.map_or(path.clone(), |q| format!("{path}?{q}")),
        })
    }

    fn scheme(&self) -> &'static str {
        if self.secure { "https" } else { "http" }
    }

    fn to_url(&self) -> String {
        let default = if self.secure {
            INTERNET_DEFAULT_HTTPS_PORT
        } else {
            INTERNET_DEFAULT_HTTP_PORT
        };
        if self.port == default {
            format!("{}://{}{}", self.scheme(), self.host, self.path)
        } else {
            format!(
                "{}://{}:{}{}",
                self.scheme(),
                self.host,
                self.port,
                self.path
            )
        }
    }

    /// A relative address (no scheme, no fragment) against this one, as RFC 3986 section 5.2.2 resolves it.
    fn resolve(&self, reference: &str) -> Option<Self> {
        if let Some(rest) = reference.strip_prefix("//") {
            return Self::parse(&format!("{}://{rest}", self.scheme())).ok();
        }
        let (own_path, own_query) = self
            .path
            .split_once('?')
            .map_or((self.path.as_str(), None), |(p, q)| (p, Some(q)));
        let (path, query) = reference
            .split_once('?')
            .map_or((reference, None), |(p, q)| (p, Some(q)));
        let (path, query) = if path.is_empty() {
            (own_path.to_owned(), query.or(own_query))
        } else if path.starts_with('/') {
            (without_dots(path), query)
        } else {
            let folder = &own_path[..=own_path.rfind('/').unwrap_or(0)];
            (without_dots(&format!("{folder}{path}")), query)
        };
        Some(Self {
            path: query.map_or(path.clone(), |q| format!("{path}?{q}")),
            ..self.clone()
        })
    }
}

/// A path with its `.` and `..` segments resolved (RFC 3986 section 5.2.4), as .NET's `Uri` resolves them.
fn without_dots(path: &str) -> String {
    let mut input = path.to_owned();
    let mut output = String::new();
    while !input.is_empty() {
        if input.starts_with("../") {
            input.drain(..3);
        } else if input.starts_with("./") || input.starts_with("/./") {
            input.drain(..2);
        } else if input == "/." {
            input = "/".to_owned();
        } else if input.starts_with("/../") || input == "/.." {
            input = format!("/{}", &input[if input == "/.." { 3 } else { 4 }..]);
            output.truncate(output.rfind('/').unwrap_or(0));
        } else if input == "." || input == ".." {
            input.clear();
        } else {
            let end = input[1..].find('/').map_or(input.len(), |i| i + 1);
            output.push_str(&input[..end]);
            input.drain(..end);
        }
    }
    if output.is_empty() {
        "/".to_owned()
    } else {
        output
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    #[test]
    fn addresses_are_taken_apart() {
        let address = |url| Address::parse(url).map(|a| (a.secure, a.host, a.port, a.path));
        assert_eq!(
            address("https://api.github.com/repos/kstawi/dayflower/releases?per_page=10&page=1"),
            Ok((
                true,
                "api.github.com".to_owned(),
                443,
                "/repos/kstawi/dayflower/releases?per_page=10&page=1".to_owned()
            ))
        );
        assert_eq!(
            address("http://127.0.0.1:8080"),
            Ok((false, "127.0.0.1".to_owned(), 8080, "/".to_owned()))
        );
        // The authority ends at the first '/', '?' or '#'.
        assert_eq!(
            address("https://b.example?x=1#f"),
            Ok((true, "b.example".to_owned(), 443, "/?x=1".to_owned()))
        );
        assert_eq!(
            address("http://[::1]:8080/x").map(|a| a.1),
            Ok("[::1]".to_owned())
        );
        assert!(Address::parse("ftp://example.com/x").is_err());
        assert!(Address::parse("https://:443/x").is_err());
        assert!(Address::parse("https://example.com:x/").is_err());
        assert!(Address::parse("https:/example.com/x").is_err());
    }

    /// A local server for exactly `requests` requests, one per connection: `answer(port, path)` gives each body (sent as
    /// 200 with its length) or a whole answer (starting `HTTP/1.1 `), except `/start`, which redirects to `/file`, and
    /// `/missing`, which isn't found. Returns the paths asked for.
    pub(crate) fn serve(
        requests: usize,
        answer: impl Fn(u16, &str) -> String + Send + 'static,
    ) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // Waits at most 10 seconds for the requests, so a test whose requests never come fails instead of hanging.
        listener.set_nonblocking(true).unwrap();
        let server = std::thread::spawn(move || {
            let mut paths = Vec::new();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
            let connections = std::iter::from_fn(|| {
                while std::time::Instant::now() < deadline {
                    match listener.accept() {
                        Ok((stream, _)) => return Some(stream),
                        Err(_) => std::thread::sleep(std::time::Duration::from_millis(10)),
                    }
                }
                None
            });
            for mut stream in connections.take(requests) {
                stream.set_nonblocking(false).unwrap();
                let mut request = Vec::new();
                let mut byte = [0u8; 1];
                while !request.ends_with(b"\r\n\r\n") {
                    if stream.read(&mut byte).unwrap_or(0) == 0 {
                        break;
                    }
                    request.push(byte[0]);
                }
                let request = String::from_utf8_lossy(&request).into_owned();
                let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
                let reply = match path.as_str() {
                    "/start" => "HTTP/1.1 302 Found\r\nLocation: /file\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .to_owned(),
                    "/missing" => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
                    _ => {
                        let body = answer(port, &path);
                        if body.starts_with("HTTP/1.1 ") {
                            body
                        } else {
                            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                        }
                    }
                };
                stream.write_all(reply.as_bytes()).unwrap();
                // Whole requests where a test reads their headers: the redirect's, and those sent to a proxy.
                paths.push(
                    if path == "/start" || path == "/file" || path.starts_with("http://") {
                        request
                    } else {
                        path
                    },
                );
            }
            paths
        });
        (port, server)
    }

    #[test]
    fn a_download_follows_redirects_and_arrives_whole() {
        let (port, server) = serve(2, |_, _| "x".repeat(200_000));
        let mut got = Vec::new();
        let mut lengths = Vec::new();
        get(
            &ProxySetting::System,
            &format!("http://127.0.0.1:{port}/start"),
            &[("Accept", "application/octet-stream")],
            |chunk, length| {
                got.extend_from_slice(chunk);
                lengths.push(length);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(got.len(), 200_000);
        assert!(lengths.iter().all(|&l| l == Some(200_000)));
        let requests = server.join().unwrap();
        assert!(
            requests[0].starts_with("GET /start HTTP/1.1"),
            "{}",
            requests[0]
        );
        assert!(
            requests[0].contains("Accept: application/octet-stream"),
            "{}",
            requests[0]
        );
        assert!(
            requests[1].starts_with("GET /file HTTP/1.1"),
            "{}",
            requests[1]
        );
    }

    #[test]
    fn an_error_status_is_an_error() {
        let (port, server) = serve(1, |_, _| String::new());
        let result = get(
            &ProxySetting::System,
            &format!("http://127.0.0.1:{port}/missing"),
            &[],
            |_, _| Ok(()),
        );
        assert_eq!(
            result,
            Err(format!("http://127.0.0.1:{port}/missing answered 404"))
        );
        server.join().unwrap();
    }

    fn environment(variables: &[(&str, String)]) -> ProxySetting {
        let variables = variables.to_vec();
        ProxySetting::from_variables(move |name| {
            variables
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(name))
                .map(|(_, value)| value.clone())
        })
    }

    #[test]
    fn a_proxy_from_the_environment_comes_first() {
        // As C#'s HttpClient takes it (decided 2026-12-11): the download goes through the proxy.
        let (port, proxy) = serve(1, |_, _| "through the proxy".to_owned());
        let setting = environment(&[("HTTP_PROXY", format!("http://127.0.0.1:{port}"))]);
        let mut got = Vec::new();
        get(
            &setting,
            "http://updates.example.invalid/feed.json",
            &[],
            |chunk, _| {
                got.extend_from_slice(chunk);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(got, b"through the proxy");
        let requests = proxy.join().unwrap();
        assert!(
            requests[0].starts_with("GET http://updates.example.invalid/feed.json HTTP/1.1"),
            "{}",
            requests[0]
        );
    }

    #[test]
    fn a_proxy_asking_for_a_sign_in_gets_the_credentials() {
        let (port, proxy) = serve(2, |_, path| {
            assert_eq!(path, "http://updates.example.invalid/feed.json");
            "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"corp\"\r\n\
             Content-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned()
        });
        let setting = environment(&[("HTTP_PROXY", format!("http://user:pass@127.0.0.1:{port}"))]);
        // The test proxy refuses both times; what counts is what the second request carried.
        let result = get(
            &setting,
            "http://updates.example.invalid/feed.json",
            &[],
            |_, _| Ok(()),
        );
        assert_eq!(
            result,
            Err("http://updates.example.invalid/feed.json answered 407".to_owned())
        );
        let requests = proxy.join().unwrap();
        assert!(
            !requests[0].contains("Proxy-Authorization"),
            "{}",
            requests[0]
        );
        // "user:pass" in Base64.
        assert!(
            requests[1].contains("Proxy-Authorization: Basic dXNlcjpwYXNz"),
            "{}",
            requests[1]
        );
    }

    #[test]
    fn a_host_in_no_proxy_is_reached_directly() {
        // The proxy listens but never answers; the host is in NO_PROXY, so the request goes straight to it (and
        // fails there: the name doesn't exist), and the proxy sees nothing. (WinHTTP never sends a loopback address
        // through a proxy, so a made-up name is used.)
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        proxy.set_nonblocking(true).unwrap();
        let setting = environment(&[
            (
                "HTTP_PROXY",
                format!("http://127.0.0.1:{}", proxy.local_addr().unwrap().port()),
            ),
            ("NO_PROXY", ".example.invalid".to_owned()),
        ]);
        assert!(
            get(
                &setting,
                "http://updates.example.invalid/file",
                &[],
                |_, _| Ok(())
            )
            .is_err()
        );
        assert!(proxy.accept().is_err(), "the proxy was asked");
    }

    #[test]
    fn a_proxy_that_cant_be_used_fails_the_download() {
        let socks = environment(&[("HTTPS_PROXY", "socks5://127.0.0.1:1080".to_owned())]);
        let error = get(&socks, "https://api.github.com/x", &[], |_, _| Ok(())).unwrap_err();
        assert!(error.contains("only http:// proxies work"), "{error}");
        let unreadable = environment(&[("HTTP_PROXY", "http://[".to_owned())]);
        let error = get(&unreadable, "http://example.invalid/", &[], |_, _| Ok(())).unwrap_err();
        assert!(error.contains("HTTP_PROXY"), "{error}");
    }

    #[test]
    fn a_proxy_that_wont_connect_to_a_secure_address_is_an_error() {
        // The proxy refuses the tunnel to the secure address; its answer isn't taken for the server's.
        let (port, proxy) = serve(1, |_, path| {
            assert_eq!(path, "updates.example.invalid:443");
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
        });
        let setting = environment(&[("HTTPS_PROXY", format!("http://127.0.0.1:{port}"))]);
        let result = get(
            &setting,
            "https://updates.example.invalid/feed.json",
            &[],
            |_, _| Ok(()),
        );
        assert_eq!(
            result,
            Err(
                "The proxy answered 403 instead of connecting to updates.example.invalid."
                    .to_owned()
            )
        );
        proxy.join().unwrap();
    }

    #[test]
    fn redirects_are_followed_as_dotnet_follows_them() {
        // What .NET 10's `new Uri(base, location)` gives (recorded with `dotnet fsi`, .NET 10.0.14), as the address
        // a request goes to: no fragment, no user info, the host in lower case and a default port left out. `None`:
        // not followed (another scheme, a secure address to a plain one, or no address .NET can make).
        let a = "https://a.example/dir/sub/file.json?a=1";
        let c = "http://127.0.0.1:8080/a/b";
        for (base, location, next) in [
            (a, "?y=2", Some("https://a.example/dir/sub/file.json?y=2")),
            (a, "#f", Some("https://a.example/dir/sub/file.json?a=1")),
            (a, "/file4#frag", Some("https://a.example/file4")),
            (a, "../x", Some("https://a.example/dir/x")),
            (a, "/x/../y", Some("https://a.example/y")),
            (a, "./x", Some("https://a.example/dir/sub/x")),
            (a, "x/./y/../z", Some("https://a.example/dir/sub/x/z")),
            (a, "../../../../x", Some("https://a.example/x")),
            (a, "https://b.example?x=1", Some("https://b.example/?x=1")),
            (a, "https://b.example#f", Some("https://b.example/")),
            (a, "https://[::1]/x", Some("https://[::1]/x")),
            (a, "https://[::1]:8443/x", Some("https://[::1]:8443/x")),
            (
                a,
                "https://user:pw@b.example/x",
                Some("https://b.example/x"),
            ),
            (
                a,
                "https:/b.example/x",
                Some("https://a.example/b.example/x"),
            ),
            (
                a,
                "https:b.example/x",
                Some("https://a.example/dir/sub/b.example/x"),
            ),
            (a, "\\\\host\\x", None),
            (a, "//cdn.example.com/z", Some("https://cdn.example.com/z")),
            (
                a,
                "/cb?next=https://b.example/",
                Some("https://a.example/cb?next=https://b.example/"),
            ),
            (
                a,
                "x?next=http://c.example/",
                Some("https://a.example/dir/sub/x?next=http://c.example/"),
            ),
            (
                a,
                "HTTPS://Objects.example.com/x",
                Some("https://objects.example.com/x"),
            ),
            (
                a,
                "https://objects.example.com/x?sig=1",
                Some("https://objects.example.com/x?sig=1"),
            ),
            (a, "/other/y", Some("https://a.example/other/y")),
            (a, "y.json", Some("https://a.example/dir/sub/y.json")),
            (a, "https://b.example:443/x", Some("https://b.example/x")),
            (a, "https://B.EXAMPLE/X", Some("https://b.example/X")),
            // .NET's HttpClient never follows a secure address to a plain one.
            (a, "http://objects.example.com/x", None),
            (a, "ftp://objects.example.com/x", None),
            (c, "?y=2", Some("http://127.0.0.1:8080/a/b?y=2")),
            (c, "#f", Some("http://127.0.0.1:8080/a/b")),
            (c, "../x", Some("http://127.0.0.1:8080/x")),
            (c, "c", Some("http://127.0.0.1:8080/a/c")),
            (c, "//cdn.example.com/z", Some("http://cdn.example.com/z")),
            (c, "https://b.example?x=1", Some("https://b.example/?x=1")),
            (c, "http://b.example/y", Some("http://b.example/y")),
            (c, "https:/b.example/x", None),
            (c, "https:b.example/x", None),
            (c, "\\\\host\\x", None),
        ] {
            assert_eq!(
                next_hop(base, location).as_deref(),
                next,
                "{base} + {location}"
            );
        }
    }

    #[test]
    fn redirects_stop_after_fifty() {
        // A redirect to itself: the 51st answer is taken as it is, as .NET's MaxAutomaticRedirections does.
        let (port, server) = serve(51, |_, _| {
            "HTTP/1.1 302 Found\r\nLocation: /loop\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
        });
        let result = get(
            &ProxySetting::System,
            &format!("http://127.0.0.1:{port}/loop"),
            &[],
            |_, _| Ok(()),
        );
        assert_eq!(
            result,
            Err(format!("http://127.0.0.1:{port}/loop answered 302"))
        );
        assert_eq!(server.join().unwrap().len(), 51);
    }

    #[test]
    fn each_address_on_the_way_signs_in_to_the_proxy() {
        // GitHub's downloads redirect to another host: its request goes through the proxy again and signs in again,
        // as .NET's HttpClient does for each request.
        let answers = std::sync::Mutex::new(
            vec![
                "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"corp\"\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n",
                "HTTP/1.1 302 Found\r\nLocation: http://b.example.invalid/file\r\nContent-Length: 0\r\n\
                 Connection: close\r\n\r\n",
                "HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"corp\"\r\n\
                 Content-Length: 0\r\nConnection: close\r\n\r\n",
                "the file",
            ]
            .into_iter(),
        );
        let (port, proxy) = serve(4, move |_, _| {
            answers.lock().unwrap().next().unwrap().to_owned()
        });
        let setting = environment(&[("HTTP_PROXY", format!("http://user:pass@127.0.0.1:{port}"))]);
        let mut got = Vec::new();
        get(
            &setting,
            "http://a.example.invalid/start",
            &[],
            |chunk, _| {
                got.extend_from_slice(chunk);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(got, b"the file");
        let requests = proxy.join().unwrap();
        let signed = |request: &str| request.contains("Proxy-Authorization: Basic dXNlcjpwYXNz");
        assert!(
            requests[0].starts_with("GET http://a.example.invalid/start ") && !signed(&requests[0])
        );
        assert!(
            requests[1].starts_with("GET http://a.example.invalid/start ") && signed(&requests[1])
        );
        assert!(
            requests[2].starts_with("GET http://b.example.invalid/file ") && !signed(&requests[2])
        );
        assert!(
            requests[3].starts_with("GET http://b.example.invalid/file ") && signed(&requests[3]),
            "{}",
            requests[3]
        );
    }

    #[test]
    fn no_proxy_is_looked_at_again_after_a_redirect() {
        // The first address goes through the proxy; the second is in NO_PROXY, so it goes direct (and fails there:
        // the name doesn't exist), and the proxy sees one request only.
        let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = proxy.local_addr().unwrap().port();
        let setting = environment(&[
            ("HTTP_PROXY", format!("http://127.0.0.1:{port}")),
            ("NO_PROXY", "b.example.invalid".to_owned()),
        ]);
        let answering = std::thread::spawn(move || {
            let (mut stream, _) = proxy.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            stream
                .write_all(
                    b"HTTP/1.1 302 Found\r\nLocation: http://b.example.invalid/file\r\nContent-Length: 0\r\n\
                      Connection: close\r\n\r\n",
                )
                .unwrap();
            drop(stream);
            proxy.set_nonblocking(true).unwrap();
            (String::from_utf8_lossy(&request).into_owned(), proxy)
        });
        let error = get(&setting, "http://a.example.invalid/start", &[], |_, _| {
            Ok(())
        })
        .unwrap_err();
        let (first, proxy) = answering.join().unwrap();
        assert!(
            first.starts_with("GET http://a.example.invalid/start "),
            "{first}"
        );
        assert!(
            error.contains("http://b.example.invalid/file"),
            "the failing address is named: {error}"
        );
        assert!(
            proxy.accept().is_err(),
            "the proxy was asked for the second address"
        );
    }

    #[test]
    fn an_ipv6_address_is_reached() {
        // A redirect may name an IPv6 address; WinHTTP takes it with its brackets.
        let Ok(listener) = TcpListener::bind("[::1]:0") else {
            return; // no IPv6 on this machine
        };
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nv6")
                .unwrap();
        });
        let mut got = Vec::new();
        get(
            &ProxySetting::System,
            &format!("http://[::1]:{port}/file"),
            &[],
            |chunk, _| {
                got.extend_from_slice(chunk);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(got, b"v6");
        server.join().unwrap();
    }
}

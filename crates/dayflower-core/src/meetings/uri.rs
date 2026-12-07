// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Web addresses as .NET's `System.Uri` reads them, for the http and https links the detector handles: what it accepts,
//! and the forms it puts the host, path, query, fragment and user info in. `tests/corpus/meetings-uri.json` and
//! `meetings-chars.json` record what .NET does.

use std::fmt;

use icu_normalizer::ComposingNormalizerBorrowed;

use crate::text::to_lower_invariant;

/// An absolute http or https address, read as .NET's `Uri` reads it.
///
/// [`as_str`](Self::as_str) is the text as written, which is what the app opens: the C# app hands Windows
/// `Uri.OriginalString` (CsWinRT does). The parts are .NET's normalised forms, which the detector and a link's display
/// text read.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WebUri {
    original: String,
    scheme: Scheme,
    user_info: String,
    host: String,
    port: u16,
    path: String,
    query: String,
    fragment: String,
}

impl WebUri {
    /// The address as written (.NET's `OriginalString`).
    pub fn as_str(&self) -> &str {
        &self.original
    }

    /// "http" or "https".
    pub fn scheme(&self) -> &'static str {
        self.scheme.name()
    }

    /// The user name and password before the host, escaped, without the "@"; empty when there are none.
    pub fn user_info(&self) -> &str {
        &self.user_info
    }

    /// The host as .NET writes it: a name in lower case (see `host_name` for the non-ASCII rules), an IPv4 address in
    /// dotted decimal, or an IPv6 address in brackets.
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The port written in the address, or the scheme's own (80 or 443).
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The path, escaped, with "." and ".." segments taken out; "/" when the address has none.
    pub fn absolute_path(&self) -> &str {
        &self.path
    }

    /// The query, escaped, with its "?"; empty when there is no "?".
    pub fn query(&self) -> &str {
        &self.query
    }

    /// The fragment, escaped, with its "#"; empty when there is no "#".
    pub fn fragment(&self) -> &str {
        &self.fragment
    }

    /// `Uri.TryCreate(text, UriKind.Absolute)` for an http or https address; `None` for any other.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let (scheme, rest) = text.split_once(':')?;
        let scheme = Scheme::named(scheme)?;
        // Two slashes, either way round.
        let rest = rest.strip_prefix(['/', '\\'])?.strip_prefix(['/', '\\'])?;
        let (authority, rest) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
        if authority.contains('\\') {
            return None;
        }

        let (user_info, host_and_port) = match authority.split_once('@') {
            Some((user_info, host)) => (escape(user_info, Part::UserInfo), host),
            None => (String::new(), authority),
        };
        // After an IPv6 address, anything but a port starts the path: "https://[::1]x" has the path "/x".
        let (host, port, path_start) = if let Some(bracketed) = host_and_port.strip_prefix('[') {
            let (address, after) = bracketed.split_once(']')?;
            let host = format!("[{}]", ipv6_text(ipv6(address)?));
            match after.strip_prefix(':') {
                Some(port) => (host, port_number(port, scheme)?, ""),
                None => (host, scheme.default_port(), after),
            }
        } else {
            let (host, port) = match host_and_port.split_once(':') {
                Some((host, port)) => (host, port_number(port, scheme)?),
                None => (host_and_port, scheme.default_port()),
            };
            let host = match ipv4(host) {
                Some(address) => std::net::Ipv4Addr::from(address).to_string(),
                None => host_name(host)?,
            };
            (host, port, "")
        };
        let (rest, fragment) = rest.split_at(rest.find('#').unwrap_or(rest.len()));
        let (path, query) = rest.split_at(rest.find('?').unwrap_or(rest.len()));
        Some(Self {
            original: text.to_owned(),
            scheme,
            user_info,
            host,
            port,
            path: absolute_path(&format!("{path_start}{path}")),
            query: escape(query, Part::Query),
            fragment: escape(fragment, Part::Fragment),
        })
    }

    /// `new UriBuilder(uri) { Query = query }.Uri`: the address written out again from its parts, with `query` in
    /// place of its own. The port is always written, so "https://meet.google.com/x" becomes
    /// "https://meet.google.com:443/x?…".
    pub(crate) fn with_query(&self, query: &str) -> Result<Self, InvalidUri> {
        let (user, password) = self
            .user_info
            .split_once(':')
            .unwrap_or((&self.user_info, ""));
        let user_info = match (user.is_empty(), password.is_empty()) {
            (true, true) => String::new(),
            (false, true) => format!("{user}@"),
            (false, false) => format!("{user}:{password}@"),
            (true, false) => return Err(InvalidUri::PasswordWithoutUserName),
        };
        let query = if query.is_empty() || query.starts_with('?') {
            query.to_owned()
        } else {
            format!("?{query}")
        };
        let text = format!(
            "{}://{user_info}{}:{}{}{query}{}",
            self.scheme.name(),
            self.host,
            self.port,
            self.path,
            self.fragment
        );
        Self::parse(&text).ok_or(InvalidUri::Unreadable)
    }
}

/// Why a link couldn't be written out again for an account; .NET's `UriBuilder` throws a `UriFormatException` here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidUri {
    /// The address has a password but no user name, which `UriBuilder` won't write.
    PasswordWithoutUserName,
    /// The rebuilt text isn't an address `Uri` reads.
    Unreadable,
}

impl fmt::Display for InvalidUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // .NET's messages.
        f.write_str(match self {
            Self::PasswordWithoutUserName => {
                "Invalid URI: The username:password construct is badly formed."
            }
            Self::Unreadable => "Invalid URI: The format of the URI could not be determined.",
        })
    }
}

impl std::error::Error for InvalidUri {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn named(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("https") {
            Some(Self::Https)
        } else if name.eq_ignore_ascii_case("http") {
            Some(Self::Http)
        } else {
            None
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }

    fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }
}

/// The digits after the host's ":", the scheme's own port when there are none.
fn port_number(text: &str, scheme: Scheme) -> Option<u16> {
    if text.is_empty() {
        return Some(scheme.default_port());
    }

    text.bytes().try_fold(0_u16, |port, digit| {
        digit
            .is_ascii_digit()
            .then(|| port.checked_mul(10)?.checked_add(u16::from(digit - b'0')))?
    })
}

/// An IPv4 address as .NET reads one in a host: up to four parts, each decimal, octal ("0" first) or hex ("0x" first),
/// where the last fills the bytes the others leave, so "127.1" is 127.0.0.1 and "0127.0.0.1" is 87.0.0.1. Anything else
/// is read as a host name instead.
fn ipv4(host: &str) -> Option<u32> {
    let parts: Vec<u32> = host.split('.').map(ipv4_part).collect::<Option<_>>()?;
    let (&last, leading) = parts.split_last()?;
    if leading.len() > 3 || leading.iter().any(|&part| part > 0xFF) {
        return None;
    }

    // The leading parts are the top bytes; the last must fit in the bytes left.
    let last_bytes = 4 - leading.len();
    if u64::from(last) >> (8 * last_bytes) != 0 {
        return None;
    }
    let top = leading
        .iter()
        .zip([24, 16, 8])
        .fold(0, |address, (&part, shift)| address | part << shift);
    Some(top | last)
}

fn ipv4_part(part: &str) -> Option<u32> {
    let (digits, radix) =
        if let Some(hex) = part.strip_prefix("0x").or_else(|| part.strip_prefix("0X")) {
            (hex, 16)
        } else if part.len() > 1 && part.starts_with('0') {
            (&part[1..], 8)
        } else {
            (part, 10)
        };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    // Too big for an address is no address at all.
    digits.chars().try_fold(0_u32, |value, digit| {
        value
            .checked_mul(radix)?
            .checked_add(digit.to_digit(radix)?)
    })
}

/// An IPv6 address between brackets, as its eight 16-bit groups; a scope ("%eth0") is dropped, as .NET drops it from
/// the host. The last part may be an IPv4 address in dotted decimal.
fn ipv6(address: &str) -> Option<[u16; 8]> {
    let address = address
        .split_once('%')
        .map_or(address, |(address, _scope)| address);
    let (head, tail) = match address.split_once("::") {
        Some((head, tail)) => (head, Some(tail)),
        None => (address, None),
    };
    let head = ipv6_groups(head, tail.is_none())?;
    let tail = match tail {
        Some(tail) => Some(ipv6_groups(tail, true)?),
        None => None,
    };
    let mut groups = [0; 8];
    match tail {
        None if head.len() == 8 => groups.copy_from_slice(&head),
        Some(tail) if head.len() + tail.len() < 8 => {
            groups[..head.len()].copy_from_slice(&head);
            groups[8 - tail.len()..].copy_from_slice(&tail);
        }
        _ => return None,
    }
    Some(groups)
}

/// The groups of one side of an IPv6 address's "::": up to four hex digits each, and an IPv4 address (two groups)
/// allowed at the very end.
fn ipv6_groups(text: &str, ends_address: bool) -> Option<Vec<u16>> {
    if text.is_empty() {
        return Some(Vec::new());
    }

    let pieces: Vec<&str> = text.split(':').collect();
    let mut groups = Vec::with_capacity(8);
    for (at, piece) in pieces.iter().enumerate() {
        if piece.contains('.') {
            if !ends_address || at + 1 != pieces.len() {
                return None;
            }
            let bytes: Vec<u8> = piece
                .split('.')
                .map(|byte| {
                    let digits =
                        (1..=3).contains(&byte.len()) && byte.bytes().all(|b| b.is_ascii_digit());
                    digits.then(|| byte.parse().ok()).flatten()
                })
                .collect::<Option<_>>()?;
            let [a, b, c, d] = bytes[..] else {
                return None;
            };
            groups.extend([u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])]);
        } else if (1..=4).contains(&piece.len()) && piece.chars().all(|c| c.is_ascii_hexdigit()) {
            groups.push(u16::from_str_radix(piece, 16).ok()?);
        } else {
            return None;
        }
    }
    (groups.len() <= 8).then_some(groups)
}

/// An IPv6 address as .NET writes it in a host: lower-case hex, the longest run of two or more zero groups (the first,
/// on a tie) written "::", and the last two groups in dotted decimal for the forms that carry an IPv4 address
/// ("::1.2.3.4", "::ffff:1.2.3.4", "::ffff:0:1.2.3.4" and ISATAP's "…:0:5efe:1.2.3.4").
fn ipv6_text(groups: [u16; 8]) -> String {
    let ipv4_at_end = (groups[..4] == [0; 4]
        && groups[6] != 0
        && matches!((groups[4], groups[5]), (0, 0 | 0xFFFF) | (0xFFFF, 0)))
        || (groups[4], groups[5]) == (0, 0x5EFE);
    let (zeros_start, zeros_end) = longest_zero_run(&groups);
    let mut text = String::new();
    for (at, group) in groups.iter().enumerate() {
        if ipv4_at_end && at == 6 {
            let [a, b] = groups[6].to_be_bytes();
            let [c, d] = groups[7].to_be_bytes();
            text.push_str(&format!(":{a}.{b}.{c}.{d}"));
            break;
        }
        if at == zeros_start {
            text.push(':');
        }
        if (zeros_start..zeros_end).contains(&at) {
            if zeros_end == groups.len() {
                text.push(':');
                break;
            }
            continue;
        }
        if at != 0 {
            text.push(':');
        }
        text.push_str(&format!("{group:x}"));
    }
    text
}

/// The first longest run of at least two zero groups, as start and end; an empty range at 8 when there is none.
fn longest_zero_run(groups: &[u16; 8]) -> (usize, usize) {
    let mut longest = (groups.len(), groups.len());
    let mut at = 0;
    while at < groups.len() {
        let length = groups[at..].iter().take_while(|&&group| group == 0).count();
        if length >= 2 && length > longest.1 - longest.0 {
            longest = (at, at + length);
        }
        at += length.max(1);
    }
    longest
}

/// A host name as .NET reads it.
///
/// It may hold ASCII letters, digits, "-", "_" and dots, and any non-ASCII character but U+0080 to U+009F and U+FFFE,
/// with no empty label but the one after a final dot ("。", "．" and "｡" count as dots here, though they stay as
/// written). Then .NET takes out bidi controls, puts the name in Unicode normalisation form C, and lower-cases it, all
/// of it, only when it then has an ASCII capital: "BÜCHER" becomes "bücher", "Ü" stays "Ü", and the Kelvin sign "K"
/// composes to "K" and so becomes "k".
fn host_name(host: &str) -> Option<String> {
    let valid_characters = host.chars().all(|c| {
        if c.is_ascii() {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
        } else {
            !matches!(c, '\u{80}'..='\u{9F}' | '\u{FFFE}')
        }
    });
    let is_dot = |c: char| matches!(c, '.' | '\u{3002}' | '\u{FF0E}' | '\u{FF61}');
    let labels = host.strip_suffix(is_dot).unwrap_or(host);
    if !valid_characters || labels.split(is_dot).any(str::is_empty) {
        return None;
    }

    if host.is_ascii() {
        return Some(host.to_ascii_lowercase());
    }
    let without_bidi: String = host
        .chars()
        .filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'))
        .collect();
    let composed = ComposingNormalizerBorrowed::new_nfc()
        .normalize(&without_bidi)
        .into_owned();
    Some(if composed.bytes().any(|b| b.is_ascii_uppercase()) {
        to_lower_invariant(&composed)
    } else {
        composed
    })
}

/// The parts of an address that .NET escapes; each escapes the same characters, but a code point's escaped UTF-8 is
/// left as written in more places outside the query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    UserInfo,
    Path,
    Query,
    Fragment,
}

/// The path with "\" read as "/", escaped, and with "." and ".." segments taken out after unreserved escapes are
/// decoded, so "/a/%2e%2e/b" is "/b".
fn absolute_path(path: &str) -> String {
    let path = remove_dot_segments(&escape(&path.replace('\\', "/"), Part::Path));
    if path.starts_with('/') {
        path
    } else {
        format!("/{path}")
    }
}

/// RFC 3986's remove_dot_segments, which .NET's path compression matches.
fn remove_dot_segments(path: &str) -> String {
    let mut input = path;
    let mut output: Vec<&str> = Vec::new();
    while !input.is_empty() {
        if let Some(rest) = input
            .strip_prefix("../")
            .or_else(|| input.strip_prefix("./"))
        {
            input = rest;
        } else if input.starts_with("/./") {
            input = &input[2..];
        } else if input == "/." {
            input = "/";
        } else if input.starts_with("/../") {
            input = &input[3..];
            output.pop();
        } else if input == "/.." {
            input = "/";
            output.pop();
        } else if input == "." || input == ".." {
            input = "";
        } else {
            let start = usize::from(input.starts_with('/'));
            let end = input[start..]
                .find('/')
                .map_or(input.len(), |at| at + start);
            output.push(&input[..end]);
            input = &input[end..];
        }
    }
    output.concat()
}

/// One part of an address as .NET writes it out.
///
/// - An escape of an unreserved ASCII character ("%41", "%7e") is decoded; any other ASCII escape stays as written.
/// - Escaped UTF-8 that makes a code point .NET allows in an address is written in upper case; anything else (a code
///   point it doesn't allow there, or bytes that aren't UTF-8) stays as written.
/// - A "%" that doesn't start an escape becomes "%25".
/// - Control characters, space, `"<>\^`{|}` and every non-ASCII character are escaped as UTF-8.
fn escape(text: &str, part: Part) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(byte) = escaped_byte(rest) {
            if byte >= 0x80 {
                let run = escaped_run(rest);
                for_each_escaped_char(run, |c, written| match c {
                    Some(c) if allowed_unescaped(c, part) => {
                        out.push_str(&written.to_ascii_uppercase())
                    }
                    _ => out.push_str(written),
                });
                rest = &rest[run.len()..];
                continue;
            }

            if is_unreserved(byte) {
                out.push(char::from(byte));
            } else {
                out.push_str(&rest[..3]);
            }
            rest = &rest[3..];
            continue;
        }

        if c == '%' {
            out.push_str("%25");
        } else if !c.is_ascii()
            || c.is_ascii_control()
            || matches!(
                c,
                ' ' | '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}'
            )
        {
            push_escaped(&mut out, c);
        } else {
            out.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// .NET's `Uri.EscapeDataString`: everything but unreserved ASCII characters escaped as UTF-8.
pub(crate) fn escape_data_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if u8::try_from(c).is_ok_and(is_unreserved) {
            out.push(c);
        } else {
            push_escaped(&mut out, c);
        }
    }
    out
}

/// .NET's `Uri.UnescapeDataString`: every escape decoded, except bytes that don't make UTF-8, which stay as written.
pub(crate) fn unescape_data_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        match escaped_byte(rest) {
            Some(byte) if byte >= 0x80 => {
                let run = escaped_run(rest);
                for_each_escaped_char(run, |c, written| match c {
                    Some(c) => out.push(c),
                    None => out.push_str(written),
                });
                rest = &rest[run.len()..];
            }
            Some(byte) => {
                out.push(char::from(byte));
                rest = &rest[3..];
            }
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

/// Whether .NET keeps code point `c` unescaped in an address (its IRI ranges): the escaped UTF-8 of any other is left
/// as written. Private use is allowed in the query only.
fn allowed_unescaped(c: char, part: Part) -> bool {
    let code = u32::from(c);
    match code {
        0xA0..=0xD7FF | 0xF900..=0xFDCF | 0xFDF0..=0xFFEF => true,
        0xE000..=0xF8FF => part == Part::Query,
        0x1_0000.. => {
            code & 0xFFFE != 0xFFFE
                && !(0xE_0000..=0xE_0FFF).contains(&code)
                && (code < 0xF_0000 || part == Part::Query)
        }
        _ => false,
    }
}

fn push_escaped(out: &mut String, c: char) {
    let mut utf8 = [0; 4];
    for byte in c.encode_utf8(&mut utf8).bytes() {
        out.push_str(&format!("%{byte:02X}"));
    }
}

/// The byte `text` starts with an escape of ("%41" is 0x41), if it does.
fn escaped_byte(text: &str) -> Option<u8> {
    match text.as_bytes() {
        [b'%', high, low, ..] => Some(hex_digit(*high)? << 4 | hex_digit(*low)?),
        _ => None,
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte)
        .to_digit(16)
        .and_then(|digit| u8::try_from(digit).ok())
}

/// The escapes `text` starts with that are of bytes 0x80 and up: "%e2%82%ac" of "%e2%82%ac%41".
fn escaped_run(text: &str) -> &str {
    let mut end = 0;
    while escaped_byte(&text[end..]).is_some_and(|byte| byte >= 0x80) {
        end += 3;
    }
    &text[..end]
}

/// Reads a run of escaped bytes as UTF-8, as .NET does: `each` gets every code point with the escapes it was written
/// as, and every stretch of bytes that isn't UTF-8 (the longest that could start a code point, or one byte) with
/// `None`.
fn for_each_escaped_char(run: &str, mut each: impl FnMut(Option<char>, &str)) {
    let bytes: Vec<u8> = run
        .as_bytes()
        .chunks(3)
        .filter_map(|escape| Some(hex_digit(escape[1])? << 4 | hex_digit(escape[2])?))
        .collect();
    let mut at = 0;
    while at < bytes.len() {
        let (valid, invalid) = match std::str::from_utf8(&bytes[at..]) {
            Ok(valid) => (valid, 0),
            Err(error) => {
                let valid = &bytes[at..at + error.valid_up_to()];
                let invalid = error.error_len().unwrap_or(bytes.len() - at - valid.len());
                (std::str::from_utf8(valid).unwrap_or_default(), invalid)
            }
        };
        for c in valid.chars() {
            each(Some(c), &run[3 * at..3 * (at + c.len_utf8())]);
            at += c.len_utf8();
        }
        if invalid > 0 {
            each(None, &run[3 * at..3 * (at + invalid)]);
            at += invalid;
        }
    }
}

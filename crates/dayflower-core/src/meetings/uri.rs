// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Web addresses as .NET's `System.Uri` reads them, for the http and https links the detector handles: what it accepts,
//! and the forms it puts the host, path, query, fragment and user info in. `tests/corpus/meetings-uri.json` and
//! `meetings-chars.json` record what .NET does.

use std::fmt;

use icu_normalizer::ComposingNormalizerBorrowed;

use super::unicode;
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

    /// The host as .NET writes it: a DNS or UNC name (see `host_name` for how each is normalised and lower-cased), an
    /// IPv4 address in dotted decimal, or an IPv6 address in brackets.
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

        // User info runs to an "@" that comes before any "/", "\", "?" or "#" and isn't the last character.
        let (user_info, rest) = match rest.find(['@', '/', '\\', '?', '#']) {
            Some(at) if rest[at..].starts_with('@') && at + 1 < rest.len() => {
                (escape(&rest[..at], Part::UserInfo), &rest[at + 1..])
            }
            _ => (String::new(), rest),
        };

        // An IPv6 address runs to its "]", wherever "/", "?" or "#" are; anything else to the next delimiter.
        let (host, rest) = if let Some(bracketed) = rest.strip_prefix('[') {
            let end = ipv6_end(bracketed)?;
            (
                format!("[{}]", ipv6_text(ipv6(&bracketed[..end])?)),
                &bracketed[end..],
            )
        } else {
            let end = rest.find(['/', '\\', ':', '?', '#']).unwrap_or(rest.len());
            (host_name(&rest[..end])?, &rest[end..])
        };

        // Right after the host, "\" makes the address unreadable and ":" starts the port; anything else, even after
        // an IPv6 address ("https://[::1]x"), starts the path.
        if rest.starts_with('\\') {
            return None;
        }
        let (port, rest) = match rest.strip_prefix(':') {
            Some(after) => {
                let end = after.find(['/', '?', '#']).unwrap_or(after.len());
                (port_number(&after[..end], scheme)?, &after[end..])
            }
            None => (scheme.default_port(), rest),
        };

        let (rest, fragment) = rest.split_at(rest.find('#').unwrap_or(rest.len()));
        let (path, query) = rest.split_at(rest.find('?').unwrap_or(rest.len()));
        Some(Self {
            original: text.to_owned(),
            scheme,
            user_info,
            host,
            port,
            path: absolute_path(path),
            query: escape(query, Part::Query),
            fragment: escape(
                fragment,
                Part::Fragment {
                    trimmed: iri_mode(text),
                },
            ),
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
        // Every other part is written as Uri reads it, so only the host can fail to be read again: "https://\u{200E}/x"
        // has an empty host, and "https://a\u{37E}b.example/" the host "a;b.example".
        Self::parse(&text).ok_or(InvalidUri::UnreadableHost)
    }
}

/// Why a link couldn't be written out again for an account; .NET's `UriBuilder` throws a `UriFormatException` here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvalidUri {
    /// The address has a password but no user name, which `UriBuilder` won't write.
    PasswordWithoutUserName,
    /// The host, as `Uri` gives it, isn't one `Uri` reads.
    UnreadableHost,
}

impl fmt::Display for InvalidUri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // .NET's messages.
        f.write_str(match self {
            Self::PasswordWithoutUserName => {
                "Invalid URI: The username:password construct is badly formed."
            }
            Self::UnreadableHost => "Invalid URI: The hostname could not be parsed.",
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

/// .NET's `IPv6AddressHelper.IsValid`, given what follows the "[": where the address ends, just past its "]".
///
/// Groups are one to four hex digits, eight of them, or fewer with one "::". A zone ("%eth0") may hold anything up to
/// the "]" or a "/", "/" starts a prefix of one or two digits, and the last part may be an IPv4 address in dotted
/// decimal. What follows the "]" isn't looked at here.
fn ipv6_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.first() == Some(&b':') && bytes.get(1) != Some(&b':') {
        return None;
    }

    let (mut groups, mut digits, mut last_group) = (0, 0, 0);
    let (mut compressed, mut has_ipv4, mut has_prefix, mut expecting_digits) =
        (false, false, false, true);
    let mut at = 0;
    while at < bytes.len() {
        let byte = bytes[at];
        let digit = if has_prefix {
            byte.is_ascii_digit()
        } else {
            byte.is_ascii_hexdigit()
        };
        if digit {
            digits += 1;
            expecting_digits = false;
            at += 1;
            continue;
        }
        if digits > 4 {
            return None;
        }
        if digits != 0 {
            groups += 1;
            last_group = at - digits;
        }

        let mut byte = byte;
        if byte == b'%' {
            at += bytes[at..].iter().position(|&b| b == b']' || b == b'/')?;
            byte = bytes[at];
        }
        match byte {
            b']' => {
                if has_prefix && !(1..=2).contains(&digits) {
                    return None;
                }
                let expected = if has_prefix { 9 } else { 8 };
                let complete = if compressed {
                    groups < expected
                } else {
                    groups == expected
                };
                return (!expecting_digits && digits <= 4 && complete).then_some(at + 1);
            }
            b':' if at > 0 && bytes[at - 1] == b':' => {
                if compressed {
                    return None;
                }
                compressed = true;
                expecting_digits = false;
            }
            b':' => expecting_digits = true,
            b'/' => {
                if groups == 0 || has_prefix {
                    return None;
                }
                has_prefix = true;
                expecting_digits = true;
            }
            b'.' => {
                if has_ipv4 {
                    return None;
                }
                at = dotted_ipv4_end(bytes, last_group)?;
                groups += 1;
                has_ipv4 = true;
                digits = 0;
                continue;
            }
            _ => return None,
        }
        digits = 0;
        at += 1;
    }
    None
}

/// .NET's `IPv4AddressHelper.IsValidCanonical` inside an IPv6 address: four decimal bytes from `start`, up to a "]",
/// "/" or "%". A byte may not start "00", and only the last may have a leading "0" before other digits. Returns where
/// it ends.
fn dotted_ipv4_end(bytes: &[u8], start: usize) -> Option<usize> {
    let (mut dots, mut number, mut has_number, mut leading_zero) = (0, 0_u32, false, false);
    let mut at = start;
    while let Some(&byte) = bytes.get(at) {
        if matches!(byte, b']' | b'/' | b'%') {
            break;
        }
        if byte.is_ascii_digit() {
            if !has_number && byte == b'0' {
                if bytes.get(at + 1) == Some(&b'0') {
                    return None;
                }
                leading_zero = true;
            }
            has_number = true;
            number = number * 10 + u32::from(byte - b'0');
            if number > 255 {
                return None;
            }
        } else if byte == b'.' {
            if !has_number || (number > 0 && leading_zero) {
                return None;
            }
            dots += 1;
            (number, has_number, leading_zero) = (0, false, false);
        } else {
            return None;
        }
        at += 1;
    }
    (dots == 3 && has_number).then_some(at)
}

/// .NET's `IPv6AddressHelper.Parse`: the eight 16-bit groups of an address [`ipv6_end`] accepted, given what follows
/// the "[". A zone and a prefix are left out, as .NET leaves them out of the host.
///
/// Every ":" ends a group, so an empty one is a zero; the groups after "::" move to the end. A dotted IPv4 address is
/// read only after a "::" or six groups, and only when its first dot is within four characters.
///
/// `None` for eight groups and an empty ninth before a prefix or zone ("[1:2:3:4:5:6:7:8:/64]"), which [`ipv6_end`]
/// accepts and .NET's `Parse` then overruns: `Uri.TryCreate` throws `IndexOutOfRangeException` there, out of the C#
/// detector. The project owner decided on 2026-12-07 that such an address is no link in the port, read past as any
/// address that can't be read is: a later link still counts, and a redirect wrapper around it stays the link
/// (docs/RUST-PORT.md section 8). `DECIDED` in `tests/corpus_meetings.rs` lists the cases.
fn ipv6(address: &str) -> Option<[u16; 8]> {
    /// Stores the next group, counting those past the eighth.
    fn push(groups: &mut [u16; 8], count: &mut usize, value: u16) {
        if let Some(slot) = groups.get_mut(*count) {
            *slot = value;
        }
        *count += 1;
    }

    let bytes = address.as_bytes();
    let mut groups = [0_u16; 8];
    let (mut count, mut number, mut pending, mut compressor) = (0, 0_u16, true, None);
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        match byte {
            b']' => break,
            b'%' | b'/' => {
                if pending {
                    push(&mut groups, &mut count, number);
                    pending = false;
                }
                at += bytes[at..]
                    .iter()
                    .position(|&b| b == b']')
                    .unwrap_or(bytes.len() - at);
            }
            b':' => {
                push(&mut groups, &mut count, number);
                number = 0;
                at += 1;
                if bytes.get(at) == Some(&b':') {
                    compressor = Some(count);
                    at += 1;
                } else if compressor.is_none() && count < 6 {
                    continue;
                }
                let dot_follows = bytes[at..]
                    .iter()
                    .take(4)
                    .find(|b| matches!(b, b']' | b':' | b'%' | b'/' | b'.'))
                    == Some(&b'.');
                if dot_follows {
                    let end = at
                        + bytes[at..]
                            .iter()
                            .position(|b| matches!(b, b']' | b'/' | b'%'))
                            .unwrap_or(bytes.len() - at);
                    let ipv4 = address[at..end].split('.').fold(0_u32, |value, part| {
                        value << 8 | part.parse::<u32>().unwrap_or(0)
                    });
                    let [a, b, c, d] = ipv4.to_be_bytes();
                    push(&mut groups, &mut count, u16::from_be_bytes([a, b]));
                    push(&mut groups, &mut count, u16::from_be_bytes([c, d]));
                    (at, number, pending) = (end, 0, false);
                }
            }
            _ => {
                number = number
                    .wrapping_mul(16)
                    .wrapping_add(u16::from(hex_digit(byte).unwrap_or(0)));
                at += 1;
            }
        }
    }
    if pending {
        push(&mut groups, &mut count, number);
    }
    if count > 8 {
        return None;
    }

    // The groups after "::" move to the end, and zeros fill the gap.
    if let Some(compressor) = compressor.filter(|&c| c > 0 && count < 8) {
        for step in 0..count - compressor {
            let (from, to) = (count - 1 - step, 7 - step);
            groups[to] = groups[from];
            groups[from] = 0;
        }
    }
    Some(groups)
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

/// A host that isn't an IPv6 address, as .NET reads it: an IPv4 address when it starts with a digit and is one, else a
/// DNS name, else a UNC name, else nothing.
///
/// A DNS name's bidi controls are taken out and it is put in Unicode normalisation form C as .NET's normaliser does; a
/// UNC name stays as written. Either way the name is then lower-cased, all of it, only when it has an ASCII capital
/// ("BÜCHER" becomes "bücher", "Ü" stays "Ü", and the Kelvin sign "K" composes to "K" and so becomes "k"), and
/// "localhost" and "loopback" become "localhost".
fn host_name(host: &str) -> Option<String> {
    if host.starts_with(|c: char| c.is_ascii_digit())
        && let Some(address) = ipv4(host)
    {
        return Some(std::net::Ipv4Addr::from(address).to_string());
    }

    let name = if is_dns_name(host) {
        if host.is_ascii() {
            host.to_owned()
        } else {
            let without_bidi: String = host
                .chars()
                .filter(|c| !matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}'))
                .collect();
            // .NET's normaliser throws on U+FFFE, and Uri then rejects the host.
            if without_bidi.contains('\u{FFFE}') {
                return None;
            }
            compose_as_dotnet(&without_bidi)
        }
    } else if is_unc_name(host) && host.encode_utf16().count() <= 256 {
        host.to_owned()
    } else {
        return None;
    };

    // DomainNameHelper.ParseCanonicalName.
    let has_capital = name.bytes().any(|b| b.is_ascii_uppercase());
    let known = |known: &str| {
        if has_capital {
            name.eq_ignore_ascii_case(known)
        } else {
            name == known
        }
    };
    Some(if known("localhost") || known("loopback") {
        "localhost".to_owned()
    } else if has_capital {
        to_lower_invariant(&name)
    } else {
        name
    })
}

/// .NET's `DomainNameHelper.IsValid` for IRI hosts. A name holds ASCII letters, digits, "-", "_" and dots, and any
/// non-ASCII character but U+0080 to U+009F. Each label (split at ".", "。", "．" or "｡") starts with an ASCII letter
/// or digit or a character from U+00A0, and is 1 to 63 UTF-16 units long, counting 4 more for a non-ASCII label and 1
/// more for each unit above U+00FF; only the last label may be empty, after a final dot.
fn is_dns_name(host: &str) -> bool {
    let valid_characters = host.chars().all(|c| {
        if c.is_ascii() {
            c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')
        } else {
            !matches!(c, '\u{80}'..='\u{9F}')
        }
    });
    if !valid_characters || host.is_empty() {
        return false;
    }

    let mut rest = host;
    while let Some(first) = rest.chars().next() {
        if u32::from(first) < 0xA0 && !first.is_ascii_alphanumeric() {
            return false;
        }
        let dot = rest.find(['.', '\u{3002}', '\u{FF0E}', '\u{FF61}']);
        let label = &rest[..dot.unwrap_or(rest.len())];
        let mut length = label.encode_utf16().count();
        if !label.is_ascii() {
            length += 4 + label.encode_utf16().filter(|&unit| unit > 0xFF).count();
        }
        if !(1..=63).contains(&length) {
            return false;
        }
        let Some(dot) = dot else {
            return true;
        };
        let dot_length = rest[dot..].chars().next().map_or(1, char::len_utf8);
        rest = &rest[dot + dot_length..];
    }
    // The name ended with a dot.
    true
}

/// .NET's `UncNameHelper.IsValid`: letters (`char.IsLetter`), ASCII digits, "-", "_" and dots. The first segment may
/// start with anything allowed but may not be all digits; from the third on, a segment starts with a letter or digit;
/// segments may not be empty, but the name may end with a dot.
fn is_unc_name(host: &str) -> bool {
    let chars: Vec<char> = host.chars().collect();
    let mut segment_valid = false;
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        at += 1;
        if c == '.' {
            break;
        }
        if unicode::is_letter(c) || matches!(c, '-' | '_') {
            segment_valid = true;
        } else if !c.is_ascii_digit() {
            return false;
        }
    }
    if !segment_valid {
        return false;
    }

    while let Some(&c) = chars.get(at) {
        if c == '.' {
            if !segment_valid || chars[at - 1] == '.' {
                return false;
            }
            segment_valid = false;
        } else if matches!(c, '-' | '_') {
            if !segment_valid {
                return false;
            }
        } else if unicode::is_letter(c) || c.is_ascii_digit() {
            segment_valid = true;
        } else {
            return false;
        }
        at += 1;
    }
    segment_valid || chars.last() == Some(&'.')
}

/// Unicode normalisation form C as .NET's normaliser gives it: characters it doesn't know are left as they are, and
/// nothing is composed or reordered across them.
fn compose_as_dotnet(text: &str) -> String {
    let normaliser = ComposingNormalizerBorrowed::new_nfc();
    let mut out = String::with_capacity(text.len());
    let mut run_start = 0;
    for (at, c) in text.char_indices() {
        if crate::text::unknown_to_dotnet_normaliser(c) {
            out.push_str(&normaliser.normalize(&text[run_start..at]));
            out.push(c);
            run_start = at + c.len_utf8();
        }
    }
    out.push_str(&normaliser.normalize(&text[run_start..]));
    out
}

/// The parts of an address that .NET escapes; each escapes the same characters, but a code point's escaped UTF-8 is
/// left as written in more places outside the query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    UserInfo,
    Path,
    Query,
    /// `trimmed`: .NET read the address in its IRI mode ([`iri_mode`]), which drops white space, "%20" included, from
    /// the fragment's end.
    Fragment {
        trimmed: bool,
    },
}

/// Whether .NET reads an address in its IRI mode (`Uri.CheckForUnicodeOrEscapedUnreserved`): it holds a non-ASCII
/// character, or a "%" with two characters after it that aren't the escape of a reserved ASCII character (an escaped
/// unreserved character, an escaped byte from 0x80, or no escape at all).
fn iri_mode(text: &str) -> bool {
    if !text.is_ascii() {
        return true;
    }
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' && at + 2 < bytes.len() {
            match escaped_byte(&text[at..]) {
                Some(byte) if byte < 0x80 && !is_unreserved(byte) => {}
                _ => return true,
            }
            at += 2;
        }
        at += 1;
    }
    false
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

/// One part of an address as .NET writes it out, in its two passes, on UTF-16 units as .NET has them.
///
/// First `EscapeUnescapeIri`:
/// - an escape of an unreserved ASCII character ("%41", "%7e") or of a space is decoded; any other ASCII escape stays
///   as written;
/// - escaped UTF-8 that makes a code point .NET allows in an address is written in upper case; anything else (a code
///   point it doesn't allow there, or bytes that aren't UTF-8) stays as written;
/// - a "%" with two units after it that aren't hex is copied with those two units, unread, so "%4" before an emoji
///   splits its surrogate pair.
///
/// Then, after a trimmed fragment loses its trailing white space, the escaping: a "%" that doesn't start an escape
/// becomes "%25", and control characters, space, `"<>\^`{|}`, every non-ASCII character and every lone surrogate (as
/// U+FFFD) are escaped as UTF-8.
fn escape(text: &str, part: Part) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut decoded = unescape_iri(&units, part);
    if part == (Part::Fragment { trimmed: true }) {
        // Not the "#" itself.
        while decoded.len() > 1
            && decoded
                .last()
                .is_some_and(|&unit| matches!(unit, 0x09 | 0x0A | 0x0D | 0x20))
        {
            decoded.pop();
        }
    }

    let chars: Vec<char> = char::decode_utf16(decoded)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    let mut out = String::with_capacity(chars.len());
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        let escape_follows = c == '%'
            && chars
                .get(at + 1..at + 3)
                .is_some_and(|hex| hex.iter().all(char::is_ascii_hexdigit));
        if escape_follows {
            out.extend(&chars[at..at + 3]);
            at += 3;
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
        at += 1;
    }
    out
}

/// The first pass of [`escape`], .NET's `EscapeUnescapeIri`.
fn unescape_iri(units: &[u16], part: Part) -> Vec<u16> {
    let mut out = Vec::with_capacity(units.len());
    let mut at = 0;
    while let Some(&unit) = units.get(at) {
        if unit != u16::from(b'%') {
            // A surrogate pair stays; a lone surrogate (one left by a split pair, too) becomes U+FFFD here.
            let pair = (0xD800..0xDC00).contains(&unit)
                && units
                    .get(at + 1)
                    .is_some_and(|next| (0xDC00..0xE000).contains(next));
            if pair {
                out.extend_from_slice(&units[at..at + 2]);
                at += 2;
            } else {
                out.push(if (0xD800..0xE000).contains(&unit) {
                    0xFFFD
                } else {
                    unit
                });
                at += 1;
            }
            continue;
        }

        match escaped_unit(units, at) {
            Some(byte) if byte >= 0x80 => {
                let mut end = at;
                while escaped_unit(units, end).is_some_and(|byte| byte >= 0x80) {
                    end += 3;
                }
                // The run is all "%" and hex digits, ASCII in UTF-16 as in UTF-8.
                let run: String = char::decode_utf16(units[at..end].iter().copied())
                    .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                    .collect();
                for_each_escaped_char(&run, |c, written| {
                    let written = match c {
                        Some(c) if allowed_unescaped(c, part) => written.to_ascii_uppercase(),
                        _ => written.to_owned(),
                    };
                    out.extend(written.encode_utf16());
                });
                at = end;
            }
            Some(byte) if is_unreserved(byte) || byte == b' ' => {
                out.push(u16::from(byte));
                at += 3;
            }
            Some(_) => {
                out.extend_from_slice(&units[at..at + 3]);
                at += 3;
            }
            // Not an escape: "%" and the two units after it are copied unread, or "%" alone near the end.
            None if at + 2 < units.len() => {
                out.extend_from_slice(&units[at..at + 3]);
                at += 3;
            }
            None => {
                out.push(unit);
                at += 1;
            }
        }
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

/// The byte the UTF-16 `units` have an escape of at `at`, if they do.
fn escaped_unit(units: &[u16], at: usize) -> Option<u8> {
    let hex = |unit: u16| u8::try_from(unit).ok().and_then(hex_digit);
    match units.get(at..at + 3)? {
        [0x25, high, low] => Some(hex(*high)? << 4 | hex(*low)?),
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

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The proxy .NET's HttpClient takes from environment variables on Windows ahead of Windows' own settings
//! (`HttpEnvironmentProxy`; followed as the owner decided on 2026-12-09, and checked against .NET's own readings in
//! `tests/corpus/google-proxy.json`):
//! - `HTTPS_PROXY` for secure addresses and `HTTP_PROXY` for plain ones (ignored under CGI, when `GATEWAY_INTERFACE`
//!   is set), `ALL_PROXY` for whichever gives none;
//! - when none of them gives a proxy, Windows' settings apply; when one does, they replace Windows' settings, so a
//!   secure address with no proxy of its own goes direct;
//! - `NO_PROXY` lists hosts, comma-separated, reached directly: `example.com` that host alone, `.example.com` it and
//!   every host under it, ignoring case.
//!
//! What .NET may read in a way not followed here fails every request; a proxy .NET would use and WinHTTP can't (SOCKS,
//! TLS to the proxy, the user's own Windows sign-in, credentials beyond ASCII or with a NUL) fails the requests that
//! would go through it.

use std::fmt;
use std::net::Ipv6Addr;

use dayflower_core::text::equals_ignoring_case;

use crate::oauth::unescape_data;

/// The variables read.
pub(crate) const VARIABLES: [&str; 5] = [
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "GATEWAY_INTERFACE",
];

/// A proxy given in a variable, as .NET's `Uri` for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyAddress {
    /// `http`, `https`, `socks4`, `socks4a` or `socks5`.
    pub(crate) scheme: &'static str,
    /// As written (ASCII), an IPv6 address in brackets.
    pub host: String,
    pub port: u16,
    /// For an address whose host ends in a slash, the port written after it, or the scheme's: .NET's `Uri` then has
    /// the path `/:<port>/` and the scheme's port, so it's another proxy than the same address without the slash when
    /// deciding whose credentials apply.
    pub(crate) slash: Option<u16>,
    /// How to sign in to the proxy, when the address gave a user.
    pub credentials: Option<Credentials>,
}

/// How to sign in to the proxy.
#[derive(Clone, PartialEq, Eq)]
pub enum Credentials {
    /// `:` alone: the user's own Windows sign-in.
    Default,
    /// A user, the domain written before it (`domain\user`) or empty, and a password.
    Given {
        user: String,
        password: String,
        domain: String,
    },
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("Default"),
            Self::Given { user, domain, .. } => {
                write!(f, "Given {{ user: {user:?}, domain: {domain:?}, .. }}")
            }
        }
    }
}

impl ProxyAddress {
    /// Whether .NET's `Uri.Equals` calls the two addresses one: scheme, host ignoring case, port and path.
    fn same_as(&self, other: &Self) -> bool {
        let host = match (self.ipv6(), other.ipv6()) {
            (Some(a), Some(b)) => a == b,
            _ => self.host.eq_ignore_ascii_case(&other.host),
        };
        self.scheme == other.scheme && host && self.port == other.port && self.slash == other.slash
    }

    pub(crate) fn ipv6(&self) -> Option<Ipv6Addr> {
        self.host.strip_prefix('[')?.strip_suffix(']')?.parse().ok()
    }

    /// Why WinHTTP can't send through this proxy, if it can't.
    fn unusable(&self) -> Option<String> {
        let name = format!("{}://{}:{}", self.scheme, self.host, self.port);
        if self.scheme != "http" {
            Some(format!(
                "The proxy {name} from the environment is of a kind Dayflower can't use; only http:// proxies work."
            ))
        } else if self.port == 0 {
            Some(format!(
                "The proxy {name} from the environment has no port Dayflower can use."
            ))
        } else if self.credentials == Some(Credentials::Default) {
            Some(format!(
                "The proxy {name} from the environment asks for your Windows sign-in, which Dayflower can't pass on."
            ))
        } else if let Some(Credentials::Given {
            user,
            password,
            domain,
        }) = &self.credentials
            && [user, password, domain]
                .iter()
                .any(|text| !text.is_ascii() || text.contains('\0'))
        {
            // WinHTTP's Basic sign-in sends these in Windows' code page, where .NET sends UTF-8, and ends them at a
            // NUL.
            Some(format!(
                "The proxy {name} from the environment has a non-ASCII user name or password, which Dayflower can't send."
            ))
        } else {
            None
        }
    }
}

/// Where requests go: the setting the Rust app's WinHTTP connections follow, for Google and for updates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProxySetting {
    /// Windows' own settings.
    System,
    Environment(Box<EnvironmentProxy>),
    /// A variable .NET may read in a way not followed here; every request fails with this.
    Unreadable(String),
}

/// The proxies the environment variables give, and the hosts reached directly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentProxy {
    http: Option<ProxyAddress>,
    https: Option<ProxyAddress>,
    bypass: Vec<String>,
}

impl ProxySetting {
    /// The setting this process's environment gives.
    pub fn from_environment() -> Self {
        // .NET would read a value that isn't Unicode text in its own way.
        if let Some(name) = VARIABLES
            .iter()
            .find(|name| std::env::var_os(name).is_some_and(|value| value.to_str().is_none()))
        {
            return Self::Unreadable(format!(
                "The {name} environment variable isn't text Dayflower can read."
            ));
        }
        Self::from_variables(|name| std::env::var(name).ok())
    }

    /// The setting the variables give; `var` reads one (on Windows, names match ignoring case).
    pub fn from_variables(var: impl Fn(&str) -> Option<String>) -> Self {
        let read = |name: &str| -> Result<Option<ProxyAddress>, String> {
            match var(name) {
                Some(value) => parse(&value).map_err(|why| {
                    format!("The proxy in the {name} environment variable can't be read: {why}.")
                }),
                None => Ok(None),
            }
        };
        let result = (|| -> Result<Self, String> {
            let mut http = if var("GATEWAY_INTERFACE").is_none() {
                read("HTTP_PROXY")?
            } else {
                None
            };
            let mut https = read("HTTPS_PROXY")?;
            if http.is_none() || https.is_none() {
                let all = read("ALL_PROXY")?;
                if http.is_none() {
                    http.clone_from(&all);
                }
                if https.is_none() {
                    https = all;
                }
            }
            if http.is_none() && https.is_none() {
                return Ok(Self::System);
            }
            // .NET finds a proxy's credentials by its address, so the secure proxy takes the plain one's when the two
            // are one address.
            if let (Some(http), Some(https)) = (&http, &mut https)
                && http.same_as(https)
            {
                https.credentials.clone_from(&http.credentials);
            }
            let bypass = var("NO_PROXY")
                .map(|list| {
                    list.split(',')
                        .map(str::trim)
                        .filter(|entry| !entry.is_empty())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            Ok(Self::Environment(Box::new(EnvironmentProxy {
                http,
                https,
                bypass,
            })))
        })();
        result.unwrap_or_else(Self::Unreadable)
    }
}

impl EnvironmentProxy {
    /// The proxy for a request to `host`: `None` to connect directly, an error where .NET would use a proxy WinHTTP
    /// can't.
    pub fn proxy_for(&self, secure: bool, host: &str) -> Option<Result<&ProxyAddress, String>> {
        let proxy = if secure {
            self.https.as_ref()
        } else {
            self.http.as_ref()
        }?;
        if self.bypasses(host) {
            return None;
        }
        Some(proxy.unusable().map_or(Ok(proxy), Err))
    }

    fn bypasses(&self, host: &str) -> bool {
        self.bypass
            .iter()
            .any(|entry| match entry.strip_prefix('.') {
                Some(domain) => {
                    equals_ignoring_case(domain, host)
                        || host
                            .len()
                            .checked_sub(entry.len())
                            .and_then(|start| host.get(start..))
                            .is_some_and(|tail| equals_ignoring_case(tail, entry))
                }
                None => equals_ignoring_case(entry, host),
            })
    }
}

/// A variable's value as .NET's `GetUriFromString` reads it: `None` where .NET finds no proxy, an error where its
/// reading isn't followed here.
fn parse(value: &str) -> Result<Option<ProxyAddress>, &'static str> {
    if value.is_empty() {
        return Ok(None);
    }
    let lower = value.to_ascii_lowercase();
    let (scheme, default_port, rest) = [
        ("http://", "http", 80),
        ("https://", "https", 443),
        ("socks4://", "socks4", 80),
        ("socks5://", "socks5", 80),
        ("socks4a://", "socks4a", 80),
    ]
    .into_iter()
    .find(|(prefix, _, _)| lower.starts_with(prefix))
    .map_or(("http", 80, value), |(prefix, scheme, port)| {
        (scheme, port, &value[prefix.len()..])
    });
    if rest.contains("://") {
        return Err("it names a kind of address .NET doesn't");
    }

    let (auth, address) = match rest.rfind('@') {
        Some(at) => (Some(&rest[..at]), &rest[at + 1..]),
        None => (None, rest),
    };
    let ipv6_end = address.find(']');
    let (mut host, mut port) = match address
        .rfind(':')
        .filter(|&i| ipv6_end.is_none_or(|end| i > end))
    {
        Some(colon) => {
            let after = &address[colon + 1..];
            let digits = after
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(after.len());
            if after[digits..].starts_with(char::is_numeric) {
                return Err("its port has a digit Dayflower doesn't read");
            }
            match after[..digits].parse::<u16>() {
                Ok(port) => (&address[..colon], port),
                // .NET finds no proxy in an address whose port isn't a number that fits.
                Err(_) => return Ok(None),
            }
        }
        None => (address, default_port),
    };
    // .NET's `Uri` reads `host/` as the host with the path `/:<port>/`, so a port written after the slash is lost.
    let slash = host.ends_with('/').then_some(port);
    if slash.is_some() {
        host = &host[..host.len() - 1];
        port = default_port;
    }

    let ipv6 = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .is_some_and(|inner| inner.parse::<Ipv6Addr>().is_ok());
    let name = !host.is_empty()
        && host.split('.').all(|label| {
            label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        });
    if !ipv6 && !name {
        return Err("its host isn't of a shape Dayflower reads");
    }
    // .NET reads `2130706433`, `0x7f.0.0.1` and `127.000.000.001` all as 127.0.0.1; only the plain form is taken here.
    let numeric = host
        .strip_suffix('.')
        .unwrap_or(host)
        .split('.')
        .all(|label| label.starts_with(|c: char| c.is_ascii_digit()));
    if !ipv6 && numeric && !is_plain_ipv4(host) {
        return Err("its host is an IP address not written in the usual way");
    }
    if !ipv6 {
        if host.len() > 253 || host.split('.').any(|label| label.len() > 63) {
            return Err("its host is longer than a host name may be");
        }
        if !dotnet_takes_host(host) {
            // .NET's `Uri` refuses the host, so it finds no proxy there.
            return Ok(None);
        }
    }

    let credentials = match auth.map(unescape_data) {
        None => None,
        Some(auth) => match auth.split_once(':') {
            _ if auth.is_empty() => None,
            Some(("", "")) => Some(Credentials::Default),
            // .NET's `Uri` refuses a password without a user, so it finds no proxy.
            Some(("", _)) => return Ok(None),
            Some((user, password)) => Some(given(user, password)),
            None => Some(given(&auth, "")),
        },
    };
    Ok(Some(ProxyAddress {
        scheme,
        host: host.to_owned(),
        port,
        slash,
        credentials,
    }))
}

/// Whether .NET's `Uri` takes a host of letters, digits, `-`, `_` and dots (measured with `UriBuilder` by the fifth
/// review, and recorded): a host name, every part starting with a letter or digit; or else, by its fallback check, one
/// whose first part isn't all digits, no part from the third on starts with `-` or `_`, and no part is empty but for
/// one trailing dot.
fn dotnet_takes_host(host: &str) -> bool {
    let labels: Vec<&str> = host.strip_suffix('.').unwrap_or(host).split('.').collect();
    if labels
        .iter()
        .all(|label| label.starts_with(|c: char| c.is_ascii_alphanumeric()))
    {
        return true;
    }
    !labels.contains(&"")
        && !labels[0].bytes().all(|b| b.is_ascii_digit())
        && !labels
            .iter()
            .skip(2)
            .any(|label| label.starts_with(['-', '_']))
}

/// .NET's `NetworkCredential`: the user before the first backslash is the domain.
fn given(user: &str, password: &str) -> Credentials {
    let (domain, user) = user.split_once('\\').unwrap_or(("", user));
    Credentials::Given {
        user: user.to_owned(),
        password: password.to_owned(),
        domain: domain.to_owned(),
    }
}

/// Four numbers up to 255, without leading zeros.
fn is_plain_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.bytes().all(|b| b.is_ascii_digit())
                && (p.len() == 1 || !p.starts_with('0'))
                && p.parse::<u8>().is_ok()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_never_show_the_password() {
        let shown = format!("{:?}", given("CORP\\me", "secret"));
        assert!(
            !shown.contains("secret") && shown.contains("CORP"),
            "{shown}"
        );
    }

    #[test]
    fn plain_ipv4_addresses_are_told_apart() {
        for (host, plain) in [
            ("127.0.0.1", true),
            ("255.255.255.255", true),
            ("0.0.0.0", true),
            ("256.0.0.1", false),
            ("127.0.0.01", false),
            ("127.0.1", false),
            ("1.2.3.4.5", false),
        ] {
            assert_eq!(is_plain_ipv4(host), plain, "{host}");
        }
    }
}

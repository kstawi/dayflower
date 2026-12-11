// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Google Calendar for Dayflower: signing in, the Calendar API v3, and events read and written as Google has them.
//! Ported from `Dayflower.Providers.Google` (docs/RUST-PORT.md, step 4); `PORTING.md` maps each C# item to its Rust
//! one.

mod api;
mod connection;
mod http;
mod json;
mod mapping;
mod oauth;
#[cfg(any(windows, test))]
mod proxy;
mod time;
#[cfg(windows)]
mod winhttp;
mod writer;

// The golden tests' helpers in tests/common name the crate as the other tests do.
#[cfg(test)]
extern crate self as dayflower_google;
#[cfg(test)]
mod golden;

use std::sync::{Arc, Mutex};

use dayflower_core::model::CalendarEvent;
use dayflower_core::providers::{
    CalendarConnection, CalendarProvider, CancellationToken, NewAccount, ProviderError,
};

pub use http::{Clock, Environment, Http, HttpError, OpenBrowser, Request, Response, Wait, wait};
pub use oauth::GoogleOAuthSettings;
#[cfg(windows)]
pub use proxy::{Credentials, EnvironmentProxy, ProxyAddress, ProxySetting};
#[cfg(windows)]
pub use winhttp::WinHttp;

use api::Api;
use connection::GoogleCalendarConnection;
use oauth::{OAuthClient, TokenSource};

/// The provider ID in account IDs and the cache.
pub const PROVIDER_ID: &str = "google";

/// Google's event colours by ID, as the API's colors.get returns them (the palette is the same for everyone).
const EVENT_COLORS: [(&str, &str); 11] = [
    ("1", "#a4bdfc"),
    ("2", "#7ae7bf"),
    ("3", "#dbadff"),
    ("4", "#ff887c"),
    ("5", "#fbd75b"),
    ("6", "#ffb878"),
    ("7", "#46d6db"),
    ("8", "#e1e1e1"),
    ("9", "#5484ed"),
    ("10", "#51b749"),
    ("11", "#dc2127"),
];

/// Google Calendar.
pub struct GoogleCalendarProvider {
    oauth: Option<Arc<OAuthClient>>,
    env: Environment,
}

impl GoogleCalendarProvider {
    /// `settings` is the OAuth client, or `None` for a build without one, which can't sign in.
    pub fn new(settings: Option<GoogleOAuthSettings>, env: Environment) -> Self {
        Self {
            oauth: settings.map(|settings| {
                Arc::new(OAuthClient {
                    settings,
                    env: env.clone(),
                })
            }),
            env,
        }
    }

    fn oauth(&self) -> Result<&Arc<OAuthClient>, ProviderError> {
        self.oauth.as_ref().ok_or_else(|| {
            ProviderError::Other("This build of Dayflower has no Google OAuth client.".to_owned())
        })
    }
}

impl CalendarProvider for GoogleCalendarProvider {
    fn id(&self) -> &str {
        PROVIDER_ID
    }

    fn is_configured(&self) -> bool {
        self.oauth.is_some()
    }

    fn sign_in(
        &self,
        login_hint: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<NewAccount, ProviderError> {
        let sign_in = self.oauth()?.sign_in(login_hint, cancel)?;
        Ok(NewAccount {
            account_id: format!("{PROVIDER_ID}:{}", sign_in.subject),
            email: sign_in.email,
            display_name: sign_in.name,
            secret: sign_in.refresh_token,
        })
    }

    /// A connection without an OAuth client fails each call as C#'s throws on connecting.
    fn connect(&self, account_id: &str, secret: &str) -> Box<dyn CalendarConnection> {
        let oauth = self.oauth.clone().unwrap_or_else(|| {
            // Every call through it needs a token, which this client refuses to get.
            Arc::new(OAuthClient {
                settings: GoogleOAuthSettings {
                    client_id: String::new(),
                    client_secret: String::new(),
                },
                env: self.env.clone(),
            })
        });
        let tokens = Arc::new(TokenSource {
            oauth: oauth.clone(),
            refresh_token: secret.to_owned(),
            current: Mutex::new(None),
            configured: self.oauth.is_some(),
        });
        Box::new(GoogleCalendarConnection {
            account_id: account_id.to_owned(),
            api: Api {
                env: self.env.clone(),
                tokens: tokens.clone(),
            },
            oauth,
            tokens,
        })
    }

    fn parse_event(
        &self,
        account_id: &str,
        calendar_id: &str,
        payload: &str,
    ) -> Result<CalendarEvent, ProviderError> {
        let json = json::parse(payload).map_err(|e| ProviderError::Other(e.to_string()))?;
        mapping::map_event(&json, account_id, calendar_id)
            .map_err(|e| ProviderError::Other(e.to_string()))
    }

    fn event_color(&self, color_id: &str) -> Option<&str> {
        EVENT_COLORS
            .iter()
            .find(|(id, _)| *id == color_id)
            .map(|(_, color)| *color)
    }
}

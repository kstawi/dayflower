// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What the services need from Windows (`dayflower_services::platform::Platform`).

use std::io;
use std::sync::{Arc, Mutex};

use dayflower_services::platform::Platform;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use windows::Win32::System::Time::DYNAMIC_TIME_ZONE_INFORMATION;

use crate::{network, zone};

/// Windows' clock, time zone, network and browser, for the services.
///
/// The PC's zone is built once and kept while Windows gives the same answer for it: each call asks Windows again
/// (`GetDynamicTimeZoneInformation`, cheap) and builds the zone anew when the answer changed, so a change of zone or
/// of the daylight-saving switch shows at once. Each sync also forgets it ([`Platform::forget_zone`]), as the C# app
/// drops .NET's zone at every sync, so an update of Windows' time-zone data is read then.
#[derive(Default)]
pub struct WindowsPlatform {
    zone: Mutex<Option<(DYNAMIC_TIME_ZONE_INFORMATION, Arc<zone::LocalZone>)>>,
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self::default()
    }

    fn zone(&self) -> Arc<zone::LocalZone> {
        self.zone_for(zone::current())
    }

    /// The zone for Windows' answer, built only when the answer differs from the last one. When Windows can't say,
    /// .NET's last resort, logged.
    fn zone_for(&self, info: io::Result<DYNAMIC_TIME_ZONE_INFORMATION>) -> Arc<zone::LocalZone> {
        let info = match info {
            Ok(info) => info,
            Err(error) => {
                tracing::error!(%error, "Windows didn't say the PC's time zone");
                return Arc::new(zone::LocalZone::unknown());
            }
        };
        // A poisoned lock only means a build panicked; the cached value is still whole.
        let mut cache = self
            .zone
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((cached, zone)) = cache.as_ref()
            && *cached == info
        {
            return Arc::clone(zone);
        }
        // As .NET's GetLocalTimeZone: the key's zone, else the rule in Windows' answer, else that rule without daylight
        // saving, else its last resort. shortcut: .NET's search for a registered zone with the answer's rule, between
        // the first two, isn't made; add it if a PC is found whose key Windows can't read.
        let zone = zone::zone_from(&info)
            .or_else(|error| {
                tracing::error!(%error, "The PC's time zone couldn't be read from Windows' data for it");
                zone::zone_from_answer(&info)
            })
            .or_else(|_| {
                zone::zone_from_answer(&DYNAMIC_TIME_ZONE_INFORMATION {
                    DynamicDaylightTimeDisabled: true,
                    ..info
                })
            })
            .unwrap_or_else(|error| {
                tracing::error!(%error, "The PC's time zone couldn't be read from Windows' answer either");
                zone::LocalZone::unknown()
            });
        let zone = Arc::new(zone);
        *cache = Some((info, Arc::clone(&zone)));
        zone
    }
}

impl Platform for WindowsPlatform {
    fn now(&self) -> Timestamp {
        Timestamp::now()
    }

    fn local_zone(&self) -> TimeZone {
        self.zone().tz.clone()
    }

    fn local_zone_id(&self) -> String {
        zone::local_zone_id(&self.zone().id)
    }

    fn local_moment(&self, clock: jiff::civil::DateTime) -> Option<ZonedDateTime> {
        self.zone().at(clock)
    }

    fn forget_zone(&self) {
        *self
            .zone
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    fn is_online(&self) -> bool {
        network::is_online()
    }

    fn open_in_browser(&self, url: &str) -> Result<(), String> {
        network::open_in_browser(url)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pcs_zone_is_windows_own_and_kept_while_windows_says_the_same() {
        let platform = WindowsPlatform::new();
        let now = platform.now();
        assert!((Timestamp::now().as_second() - now.as_second()).abs() < 5);
        let windows = zone::local_zone().unwrap();
        assert_eq!(
            platform.local_zone().to_offset(now),
            windows.tz.to_offset(now)
        );
        assert_eq!(platform.local_zone_id(), zone::local_zone_id(&windows.id));
        let clock = jiff::civil::date(2026, 7, 1).at(12, 0, 0, 0);
        assert_eq!(platform.local_moment(clock), windows.at(clock));
        // Asked again with the same answer, the zone isn't built again; after a sync forgets it, it is.
        let kept = platform.zone();
        assert!(Arc::ptr_eq(&kept, &platform.zone()));
        platform.forget_zone();
        let rebuilt = platform.zone();
        assert!(!Arc::ptr_eq(&kept, &rebuilt));
        assert_eq!(rebuilt.tz.to_offset(now), kept.tz.to_offset(now));
        // Past jiff's last moment there's none, as decided on 2026-12-07.
        assert_eq!(
            platform.local_moment(jiff::civil::date(9999, 12, 31).at(23, 59, 0, 0)),
            None
        );
    }

    #[test]
    fn a_new_answer_builds_the_zone_again_and_a_failure_is_dotnets_last_resort() {
        let platform = WindowsPlatform::new();
        // SAFETY: an all-zero DYNAMIC_TIME_ZONE_INFORMATION is valid: a made-up zone without a key at UTC+0.
        let mut info: DYNAMIC_TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        let first = platform.zone_for(Ok(info));
        assert!(Arc::ptr_eq(&first, &platform.zone_for(Ok(info))));
        info.Bias = -120;
        let second = platform.zone_for(Ok(info));
        assert!(!Arc::ptr_eq(&first, &second));
        let summer = "2026-07-01T00:00:00Z".parse::<Timestamp>().unwrap();
        assert_eq!(second.tz.to_offset(summer).seconds(), 7200);
        let failed = platform.zone_for(Err(io::Error::other("made up")));
        assert_eq!(
            (failed.id.as_str(), failed.tz.to_offset(summer).seconds()),
            ("Local", 0)
        );
        // The cache still holds the last zone Windows gave.
        assert!(Arc::ptr_eq(&second, &platform.zone_for(Ok(info))));
    }
}

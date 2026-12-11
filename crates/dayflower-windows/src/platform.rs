// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What the services need from Windows (`dayflower_services::platform::Platform`).

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use dayflower_services::platform::Platform;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use windows::Win32::System::Time::DYNAMIC_TIME_ZONE_INFORMATION;

use crate::{network, zone};

/// Windows' clock, time zone, network and browser, for the services.
///
/// The PC's zone is built once and kept while Windows gives the same answer for it: each call asks Windows again
/// (`GetDynamicTimeZoneInformation`, cheap) and builds the zone anew when the answer changed, so a change of zone or
/// of the daylight-saving switch shows at once. Each sync also builds it again ([`Platform::forget_zone`]), as the C#
/// app drops .NET's zone at every sync, so an update of Windows' time-zone data is read then; that build runs on the
/// sync's thread, not on whichever thread asks next.
pub struct WindowsPlatform {
    zone: Mutex<Option<(DYNAMIC_TIME_ZONE_INFORMATION, Arc<zone::LocalZone>)>>,
    /// Whether Windows' last answer was a failure, so it's logged once, not on every call.
    failing: AtomicBool,
    /// Whether the last build went wrong, so a failure that lasts is logged once, not at every sync.
    build_failing: AtomicBool,
    builder: fn(&DYNAMIC_TIME_ZONE_INFORMATION) -> Built,
}

/// What a build gave: the zone, and what went wrong on the way. It's logged once the cache is unlocked: the log asks
/// this platform for the zone, so logging under the lock would wait on itself.
type Built = (zone::LocalZone, Vec<String>);

impl Default for WindowsPlatform {
    fn default() -> Self {
        Self {
            zone: Mutex::default(),
            failing: AtomicBool::default(),
            build_failing: AtomicBool::default(),
            builder: build,
        }
    }
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self::default()
    }

    fn zone(&self) -> Arc<zone::LocalZone> {
        self.zone_for(zone::current())
    }

    fn cache(
        &self,
    ) -> MutexGuard<'_, Option<(DYNAMIC_TIME_ZONE_INFORMATION, Arc<zone::LocalZone>)>> {
        // A poisoned lock only means a build panicked; the cached value is still whole.
        self.zone.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The zone for Windows' answer, built only when the answer differs from the last one. When Windows can't say,
    /// .NET's last resort.
    fn zone_for(&self, info: io::Result<DYNAMIC_TIME_ZONE_INFORMATION>) -> Arc<zone::LocalZone> {
        let Some(info) = self.answer(info) else {
            return Arc::new(zone::LocalZone::unknown());
        };
        let mut cache = self.cache();
        if let Some((cached, zone)) = cache.as_ref()
            && *cached == info
        {
            return Arc::clone(zone);
        }
        let (zone, problems) = (self.builder)(&info);
        let zone = Arc::new(zone);
        *cache = Some((info, Arc::clone(&zone)));
        drop(cache);
        self.report(&problems);
        zone
    }

    /// Windows' answer, each name cut at its first null so leftover characters after it don't count as a change, or
    /// `None` when it fails, logged once until Windows answers again.
    fn answer(
        &self,
        info: io::Result<DYNAMIC_TIME_ZONE_INFORMATION>,
    ) -> Option<DYNAMIC_TIME_ZONE_INFORMATION> {
        match info {
            Ok(mut info) => {
                self.failing.store(false, Ordering::Relaxed);
                for name in [
                    &mut info.StandardName[..],
                    &mut info.DaylightName[..],
                    &mut info.TimeZoneKeyName[..],
                ] {
                    if let Some(end) = name.iter().position(|&c| c == 0) {
                        name[end..].fill(0);
                    }
                }
                Some(info)
            }
            Err(error) => {
                if !self.failing.swap(true, Ordering::Relaxed) {
                    tracing::error!(%error, "Windows didn't say the PC's time zone");
                }
                None
            }
        }
    }

    /// [`Platform::forget_zone`] with Windows' answer given.
    fn rebuild(&self, info: io::Result<DYNAMIC_TIME_ZONE_INFORMATION>) {
        let Some(info) = self.answer(info) else {
            *self.cache() = None;
            return;
        };
        // Built before the lock is taken, so a reader meanwhile gets the old zone without waiting.
        let (zone, problems) = (self.builder)(&info);
        *self.cache() = Some((info, Arc::new(zone)));
        self.report(&problems);
    }

    /// Logs what went wrong in a build, once while builds keep going wrong.
    fn report(&self, problems: &[String]) {
        if problems.is_empty() {
            self.build_failing.store(false, Ordering::Relaxed);
        } else if !self.build_failing.swap(true, Ordering::Relaxed) {
            for problem in problems {
                tracing::error!("{problem}");
            }
        }
    }
}

/// As .NET's GetLocalTimeZone: the key's zone, else the rule in Windows' answer, else its last resort.
fn build(info: &DYNAMIC_TIME_ZONE_INFORMATION) -> Built {
    let mut problems = Vec::new();
    let zone = match zone::zone_from(info) {
        Ok(zone) => zone,
        Err(error) => {
            problems.push(format!(
                "The PC's time zone couldn't be read from Windows' data for it: {error}"
            ));
            zone::zone_from_answer(info).unwrap_or_else(|error| {
                problems.push(format!(
                    "The PC's time zone couldn't be read from Windows' answer either: {error}"
                ));
                zone::LocalZone::unknown()
            })
        }
    };
    (zone, problems)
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

    /// Builds the zone again from Windows' answer now, on the calling thread (the sync's), and swaps it in.
    fn forget_zone(&self) {
        self.rebuild(zone::current());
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
    use std::sync::atomic::AtomicUsize;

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
        // Asked again with the same answer, the zone isn't built again. A sync builds it again, itself: the next
        // reader gets that very zone, not one it builds.
        let kept = platform.zone();
        assert!(Arc::ptr_eq(&kept, &platform.zone()));
        platform.forget_zone();
        let built_by_the_sync = Arc::clone(&platform.cache().as_ref().unwrap().1);
        let rebuilt = platform.zone();
        assert!(Arc::ptr_eq(&built_by_the_sync, &rebuilt));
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

    /// Counts the events logged while it's the default.
    struct Count(Arc<AtomicUsize>);

    impl tracing::Subscriber for Count {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    #[test]
    fn windows_failing_is_logged_once_and_a_syncs_zone_goes_to_the_readers_as_built() {
        let platform = WindowsPlatform::new();
        // SAFETY: an all-zero DYNAMIC_TIME_ZONE_INFORMATION is valid: a made-up zone without a key at UTC+0.
        let mut info: DYNAMIC_TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        let events = Arc::new(AtomicUsize::new(0));
        tracing::subscriber::with_default(Count(Arc::clone(&events)), || {
            for _ in 0..3 {
                platform.zone_for(Err(io::Error::other("made up")));
            }
            assert_eq!(events.load(Ordering::Relaxed), 1);
            platform.zone_for(Ok(info));
            platform.zone_for(Err(io::Error::other("made up")));
            assert_eq!(events.load(Ordering::Relaxed), 2);
        });
        info.Bias = -60;
        platform.rebuild(Ok(info));
        let built = Arc::clone(&platform.cache().as_ref().unwrap().1);
        assert!(Arc::ptr_eq(&built, &platform.zone_for(Ok(info))));
        assert_eq!(built.tz.to_offset(Timestamp::UNIX_EPOCH).seconds(), 3600);
    }

    /// A log that asks the platform for the zone, as the file log does, and counts its events.
    struct AsksForTheZone(Arc<WindowsPlatform>, Arc<AtomicUsize>);

    impl tracing::Subscriber for AsksForTheZone {
        fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }
        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
        fn event(&self, _: &tracing::Event<'_>) {
            self.1.fetch_add(1, Ordering::Relaxed);
            let _ = self.0.local_zone();
        }
        fn enter(&self, _: &tracing::span::Id) {}
        fn exit(&self, _: &tracing::span::Id) {}
    }

    /// A made-up answer whose key name no Windows zone has.
    fn made_up(key: &str) -> DYNAMIC_TIME_ZONE_INFORMATION {
        // SAFETY: an all-zero DYNAMIC_TIME_ZONE_INFORMATION is valid: a zone at UTC+0 without daylight saving.
        let mut info: DYNAMIC_TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
        for (to, from) in info.TimeZoneKeyName.iter_mut().zip(key.encode_utf16()) {
            *to = from;
        }
        info
    }

    /// A stand-in build that goes wrong only for the made-up key name "made up": the running PC's own answer never
    /// has it (with a key or without one), so asking for its zone builds without trouble on any PC.
    fn going_wrong_when_made_up(info: &DYNAMIC_TIME_ZONE_INFORMATION) -> Built {
        let problems = if info.TimeZoneKeyName == made_up("made up").TimeZoneKeyName {
            vec!["made up".to_owned()]
        } else {
            vec![]
        };
        (zone::LocalZone::unknown(), problems)
    }

    /// A build that goes wrong is logged after the cache is free, so a log that asks for the zone doesn't wait on
    /// itself, both when a reader builds and when a sync does. On a thread of its own, so a regression fails here
    /// instead of hanging.
    #[test]
    fn logging_a_build_that_went_wrong_doesnt_wait_on_the_zone() {
        let platform = Arc::new(WindowsPlatform {
            builder: going_wrong_when_made_up,
            ..WindowsPlatform::new()
        });
        let events = Arc::new(AtomicUsize::new(0));
        let (done, finished) = std::sync::mpsc::channel();
        let (shared, counted) = (Arc::clone(&platform), Arc::clone(&events));
        std::thread::spawn(move || {
            tracing::subscriber::with_default(AsksForTheZone(Arc::clone(&shared), counted), || {
                let info = made_up("made up");
                shared.zone_for(Ok(info));
                // The log's question built the PC's own zone without trouble, so the sync's failure is logged again.
                shared.rebuild(Ok(info));
            });
            let _ = done.send(());
        });
        assert!(
            finished
                .recv_timeout(std::time::Duration::from_secs(10))
                .is_ok(),
            "the log waited on the zone"
        );
        assert_eq!(events.load(Ordering::Relaxed), 2, "both builds were logged");
    }

    #[test]
    fn a_build_that_keeps_going_wrong_is_logged_once() {
        let platform = WindowsPlatform {
            builder: going_wrong_when_made_up,
            ..WindowsPlatform::new()
        };
        let events = Arc::new(AtomicUsize::new(0));
        tracing::subscriber::with_default(Count(Arc::clone(&events)), || {
            platform.rebuild(Ok(made_up("made up")));
            platform.rebuild(Ok(made_up("made up")));
            assert_eq!(events.load(Ordering::Relaxed), 1);
            platform.rebuild(Ok(made_up("fine")));
            platform.rebuild(Ok(made_up("made up")));
            assert_eq!(events.load(Ordering::Relaxed), 2);
        });
    }

    /// Characters Windows leaves after a name's closing null aren't a change of answer: the zone is kept.
    #[test]
    fn leftovers_after_a_names_null_dont_build_the_zone_again() {
        let platform = WindowsPlatform::new();
        let mut info = made_up("fine");
        let first = platform.zone_for(Ok(info));
        info.TimeZoneKeyName[10] = u16::from(b'x');
        info.StandardName[31] = u16::from(b'y');
        info.DaylightName[1] = u16::from(b'z');
        assert!(Arc::ptr_eq(&first, &platform.zone_for(Ok(info))));
        info.TimeZoneKeyName[3] = u16::from(b'x');
        assert!(!Arc::ptr_eq(&first, &platform.zone_for(Ok(info))));
    }
}

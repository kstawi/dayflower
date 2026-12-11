// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The network, as the C# app asks Windows' `NetworkInformation` about it, and opening a web address in the browser.

use windows::Foundation::Uri;
use windows::Networking::Connectivity::{
    NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler,
};
use windows::System::Launcher;
use windows::core::HSTRING;

/// Whether the PC has internet access: the internet profile's connectivity level is `InternetAccess`
/// (EventEditService.cs:39-40). No profile means offline, as C#'s `?.` gives; so does a query Windows fails, where C#
/// would throw.
pub fn is_online() -> bool {
    NetworkInformation::GetInternetConnectionProfile()
        .and_then(|profile| profile.GetNetworkConnectivityLevel())
        .is_ok_and(|level| level == NetworkConnectivityLevel::InternetAccess)
}

/// Calls `back` each time Windows reports a network change after which the PC has internet access, as the C# app's
/// `SyncCoordinator` does (SyncCoordinator.cs:55, :129-136): on every such change, not only when it was offline
/// before. `back` runs on a Windows thread pool thread; a panic in it is logged there and goes no further, since it
/// mustn't unwind into Windows. The watch ends when the returned value is dropped.
///
/// # Errors
///
/// Windows' reason, when it won't report changes.
pub fn on_network_back(
    back: impl Fn() + Send + Sync + 'static,
) -> windows::core::Result<NetworkWatch> {
    let handler = NetworkStatusChangedEventHandler::new(move |_| {
        if is_online() {
            guarded(&back);
        }
        Ok(())
    });
    NetworkInformation::NetworkStatusChanged(&handler).map(NetworkWatch)
}

/// Runs `back`, catching a panic so it can't unwind into Windows' callback.
fn guarded(back: &dyn Fn()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(back)).is_err() {
        tracing::error!("Hearing that the network came back panicked");
    }
}

/// Hears network changes until dropped (see [`on_network_back`]).
#[must_use = "dropping it ends the watch"]
#[derive(Debug)]
pub struct NetworkWatch(i64);

impl Drop for NetworkWatch {
    fn drop(&mut self) {
        // If Windows refuses, the handler stays until the app ends, like a C# handler never removed.
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.0);
    }
}

/// Opens a web address in the user's browser, as the C# app's `OpenInBrowserAsync` does with
/// `Launcher.LaunchUriAsync` (AppServices.cs:87-93).
///
/// It waits until Windows has launched the browser (C# awaited it), so callers must not be on the window's thread:
/// the window would freeze meanwhile, perhaps until the user answers a "choose an app" prompt. The launch itself runs
/// on a thread of its own.
///
/// # Errors
///
/// Windows' reason when the address can't be read or the launch fails (its code when Windows has no text for it), and
/// C#'s message when Windows says it didn't open the browser.
pub fn open_in_browser(url: &str) -> Result<(), String> {
    let url = HSTRING::from(url);
    let launched = std::thread::spawn(move || Launcher::LaunchUriAsync(&uri(&url)?)?.join())
        .join()
        .map_err(|_| "opening the browser panicked".to_owned())?
        .map_err(|e| reason(&e))?;
    if launched {
        Ok(())
    } else {
        Err("Windows couldn't open the browser.".to_owned())
    }
}

/// Windows' text for an error, or its code when Windows has none.
fn reason(error: &windows::core::Error) -> String {
    let message = error.message();
    if message.is_empty() {
        format!("Windows error {:#010x}", error.code().0)
    } else {
        message
    }
}

/// The address as Windows reads it; C# has a `Uri` before it asks.
fn uri(url: &HSTRING) -> windows::core::Result<Uri> {
    Uri::CreateUri(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_state_and_its_watch_can_be_had() {
        // The answer depends on the PC; the call must work.
        let _ = is_online();
        let watch = on_network_back(|| {}).unwrap();
        drop(watch);
    }

    #[test]
    fn a_panic_in_the_callback_stays_there() {
        guarded(&|| panic!("made up"));
        let called = std::sync::atomic::AtomicBool::new(false);
        guarded(&|| called.store(true, std::sync::atomic::Ordering::Relaxed));
        assert!(called.load(std::sync::atomic::Ordering::Relaxed));
    }

    #[test]
    fn an_error_windows_has_no_text_for_reads_as_its_code() {
        // A customer-defined code, which Windows has no text for.
        let made_up = windows::core::Error::from_hresult(windows::core::HRESULT(
            0xA000_1234_u32.cast_signed(),
        ));
        assert_eq!(reason(&made_up), "Windows error 0xa0001234");
        let known = windows::core::Error::from_hresult(windows::core::HRESULT(
            0x8007_0005_u32.cast_signed(),
        ));
        assert_eq!(reason(&known), known.message());
        assert!(!reason(&known).is_empty());
    }

    /// Only the address is checked here: a test never opens the browser.
    #[test]
    fn addresses_are_read_as_windows_reads_them() {
        assert!(uri(&HSTRING::from("not a web address")).is_err());
        assert!(uri(&HSTRING::from("")).is_err());
        let address = uri(&HSTRING::from("https://example.com/a?b=c")).unwrap();
        assert_eq!(address.Host().unwrap(), "example.com");
    }
}

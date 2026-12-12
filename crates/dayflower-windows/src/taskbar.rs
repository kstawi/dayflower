// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Gives an installed copy's window the taskbar identity (app ID) its Start menu shortcut carries, however Dayflower
//! was started, so the window and a pinned button are one taskbar button with the shortcut's icon: the C# app's
//! `TaskbarIdentity.Apply`. Pointing shortcuts back from the first betas' dated icon isn't ported (decided
//! 2026-12-10).

use windows::Win32::Foundation::HWND;
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::SHStrDupW;
use windows::core::HSTRING;

use crate::app_identity;

/// Gives `window` the installer's app ID for Windows (`velopack.<app ID>`); a development build's window keeps the
/// process's. When Windows refuses, the window keeps the process's app ID.
pub fn apply(window: HWND) {
    if let Some(installed) = app_identity::installed() {
        let _ = set_window_app_id(window, &installed.app_user_model_id);
    }
}

fn set_window_app_id(window: HWND, app_id: &str) -> windows::core::Result<()> {
    // SAFETY: a window handle; Windows checks it and fails for one that isn't a window.
    let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(window) }?;
    // The text in memory from Windows' task allocator, as a PROPVARIANT's is, freed by PropVariantClear below (with
    // the program's own memory instead, the window's store corrupted the heap).
    // SAFETY: a text that outlives the call, copied.
    let text = unsafe { SHStrDupW(&HSTRING::from(app_id)) }?;
    let mut value = PROPVARIANT::default();
    // SAFETY: the variant's kind and its text, the two fields VT_LPWSTR uses; SetValue copies them, and the variant
    // is cleared (its text freed) once, after.
    unsafe {
        let fields = &mut *value.Anonymous.Anonymous;
        fields.vt = VT_LPWSTR;
        fields.Anonymous.pwszVal = text;
        let set = store.SetValue(&PKEY_AppUserModel_ID, &raw const value);
        PropVariantClear(&raw mut value)?;
        set
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    #[test]
    fn a_window_takes_the_app_id() {
        // As on the app's window thread, which is in a single-threaded apartment.
        // SAFETY: this test's own thread joins one, and leaves it at the end.
        unsafe {
            windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
        }
        .unwrap();
        // A window that's never shown.
        // SAFETY: a system window class, no parent, never shown; destroyed below.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Dayflower test"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        set_window_app_id(window, "velopack.DayflowerTest").unwrap();
        // SAFETY: the window made above.
        let store: IPropertyStore = unsafe { SHGetPropertyStoreForWindow(window) }.unwrap();
        // SAFETY: reading the property back; the variant and its text are freed below.
        let read = unsafe {
            let mut value = store.GetValue(&PKEY_AppUserModel_ID).unwrap();
            assert_eq!(value.Anonymous.Anonymous.vt, VT_LPWSTR);
            let text = PropVariantToStringAlloc(&raw const value).unwrap();
            let read = text.to_string().unwrap();
            windows::Win32::System::Com::CoTaskMemFree(Some(text.as_ptr().cast()));
            PropVariantClear(&raw mut value).unwrap();
            read
        };
        assert_eq!(read, "velopack.DayflowerTest");
        // A development build leaves the window as it is.
        apply(window);
        drop(store);
        // SAFETY: as above; then this thread leaves its apartment.
        unsafe {
            DestroyWindow(window).unwrap();
            windows::Win32::System::Com::CoUninitialize();
        }
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What Dayflower reads from or does to the operating system, kept in one place so Mac and Linux versions can sit
//! beside the Windows one.

/// Picks Slint's winit backend, with `renderer` ("femtovg", "software", …) or the software renderer. The window draws
/// its own title bar, so on Windows it asks for the shadow and rounded corners a framed window gets.
///
/// Software is the default: in the step 1 trial, FemtoVG's OpenGL path froze the PC while the window was resized and
/// grew to over 800 MB, where software stayed near 40 MB and resized faster (confirmed by hand on 2026-12-03).
pub fn select_backend(renderer: Option<&str>) -> Result<(), slint::PlatformError> {
    let selector = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| {
            #[cfg(windows)]
            let attributes = {
                use slint::winit_030::winit::platform::windows::{
                    CornerPreference, WindowAttributesExtWindows,
                };
                attributes
                    .with_undecorated_shadow(true)
                    .with_corner_preference(CornerPreference::Round)
            };
            attributes
        });
    selector
        .renderer_name(renderer.unwrap_or("software").into())
        .select()
}

// Moving between screens with different scaling (Win+arrow, Win+Shift+arrow, dragging): Windows announces the new
// scale with WM_DPICHANGED and suggests where the window should go. winit 0.30 ignores that rect: it rescales the old
// size itself and nudges the window until it sits mostly on the screen it's on, which for Win+arrow is still the old
// one. Between the 100% and 125% screens of the step 1 trial that left the window stuck across both. So the window
// moves to the suggested rect before winit sees the message, and winit is handed that rect's size.

/// Hooks the native window so moves between differently scaled screens land where Windows puts them. Returns `false`
/// while the native window doesn't exist yet, to be called again on the next event.
#[cfg(windows)]
pub fn follow_scale_changes(window: &slint::Window) -> bool {
    use slint::winit_030::WinitWindowAccessor;
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::SetWindowSubclass;

    let hwnd = window
        .with_winit_window(|window| match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(std::ptr::with_exposed_provenance_mut(
                handle.hwnd.get().cast_unsigned(),
            ))),
            _ => None,
        })
        .flatten();
    let Some(hwnd) = hwnd else {
        return false;
    };
    // SAFETY: `hwnd` is the live window winit made for `window`, and this runs on the thread that owns it (winit's
    // event loop, handling one of its events), as SetWindowSubclass requires. `scale_change_subclass` is a plain
    // function with the SUBCLASSPROC signature, so it outlives the window; it removes itself at WM_NCDESTROY.
    unsafe { SetWindowSubclass(hwnd, Some(scale_change_subclass), SUBCLASS_ID, 0) }.as_bool()
}

#[cfg(not(windows))]
pub fn follow_scale_changes(_window: &slint::Window) -> bool {
    true
}

/// For winit's scale-change event: applies the new scale to Slint and hands winit the size Windows suggested.
/// Slint's own handling is skipped, as it may ask for the size from before the move instead.
#[cfg(windows)]
pub fn scale_changed(
    window: &slint::Window,
    event: &slint::winit_030::winit::event::WindowEvent,
) -> slint::winit_030::EventResult {
    use slint::winit_030::EventResult;
    use slint::winit_030::winit::dpi::PhysicalSize;
    use slint::winit_030::winit::event::WindowEvent;

    let WindowEvent::ScaleFactorChanged {
        scale_factor,
        inner_size_writer,
    } = event
    else {
        return EventResult::Propagate;
    };
    // Only a suggestion from this very change counts: its DPI matches the new scale.
    let Some(suggested) = SUGGESTED
        .take()
        .filter(|s| (f64::from(s.dpi) / 96.0 - scale_factor).abs() < 1e-6)
    else {
        return EventResult::Propagate;
    };
    let scale = *scale_factor as f32;
    window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
        scale_factor: scale,
    });
    // The subclass already gave the window this size, so winit sends no resize afterwards: Slint learns the size in
    // its new units here, or it would draw 1.25 times too big for the window's buffer.
    window.dispatch_event(slint::platform::WindowEvent::Resized {
        size: slint::LogicalSize::new(
            suggested.width as f32 / scale,
            suggested.height as f32 / scale,
        ),
    });
    // The window has no frame, so its inner size is the whole suggested rect. This only fails once the window is gone.
    inner_size_writer
        .clone()
        .request_inner_size(PhysicalSize::new(suggested.width, suggested.height))
        .ok();
    EventResult::PreventDefault
}

#[cfg(not(windows))]
pub fn scale_changed(
    _window: &slint::Window,
    _event: &slint::winit_030::winit::event::WindowEvent,
) -> slint::winit_030::EventResult {
    slint::winit_030::EventResult::Propagate
}

#[cfg(windows)]
const SUBCLASS_ID: usize = 1;

/// The size Windows suggested in the latest WM_DPICHANGED, and that message's DPI.
#[cfg(windows)]
#[derive(Clone, Copy)]
struct Suggested {
    dpi: u32,
    width: u32,
    height: u32,
}

#[cfg(windows)]
thread_local! {
    static SUGGESTED: std::cell::Cell<Option<Suggested>> = const { std::cell::Cell::new(None) };
    // True while the subclass moves the window, so a scale change that move might raise is left to winit alone.
    static MOVING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The rect Windows suggests in a WM_DPICHANGED message, or `None` for a null pointer.
///
/// # Safety
///
/// `lparam` must be the LPARAM of a WM_DPICHANGED message that is still being handled.
#[cfg(windows)]
unsafe fn suggested_rect(
    lparam: windows::Win32::Foundation::LPARAM,
) -> Option<windows::Win32::Foundation::RECT> {
    let rect = std::ptr::with_exposed_provenance::<windows::Win32::Foundation::RECT>(
        lparam.0.cast_unsigned(),
    );
    // SAFETY: Windows documents WM_DPICHANGED's LPARAM as a pointer to an aligned RECT it keeps alive for the whole
    // message, and the caller promises this is that LPARAM, during the message. Null is checked all the same.
    (!rect.is_null()).then(|| unsafe { rect.read() })
}

// Nothing here may panic: a panic can't unwind out of a Windows callback, so it would end the app.
#[cfg(windows)]
unsafe extern "system" fn scale_change_subclass(
    hwnd: windows::Win32::Foundation::HWND,
    message: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        IsZoomed, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WM_DPICHANGED, WM_NCDESTROY,
    };

    // A maximised window keeps its size, which winit already handles.
    if message == WM_DPICHANGED
        && !MOVING.get()
        // SAFETY: Windows calls a subclass only with the live window it was installed on.
        && !unsafe { IsZoomed(hwnd) }.as_bool()
        // SAFETY: this is WM_DPICHANGED's own LPARAM, read while the message is handled.
        && let Some(rect) = unsafe { suggested_rect(lparam) }
        && let Some(width) = rect.right.checked_sub(rect.left)
        && let Some(height) = rect.bottom.checked_sub(rect.top)
        && let (Ok(w), Ok(h), Ok(dpi)) = (
            u32::try_from(width),
            u32::try_from(height),
            u32::try_from(wparam.0 & 0xffff),
        )
    {
        SUGGESTED.set(Some(Suggested {
            dpi,
            width: w,
            height: h,
        }));
        MOVING.set(true);
        // SAFETY: `hwnd` is live as above, and moving it to the suggested rect is what Windows asks for in this
        // message; any message the move sends comes back through this subclass, which MOVING keeps from looping.
        let _ = unsafe {
            SetWindowPos(
                hwnd,
                None,
                rect.left,
                rect.top,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        MOVING.set(false);
    }
    if message == WM_NCDESTROY {
        // SAFETY: removes this subclass from its own window, as the docs ask at WM_NCDESTROY.
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(scale_change_subclass), id) };
    }
    // SAFETY: passes every message on, unchanged, to the next handler (winit's window procedure).
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

/// Windows' accent shades as WinUI uses them: fills (accent buttons) take AccentDark1 in light mode and AccentLight2
/// in dark mode; text (links, today's day name) takes AccentDark2 and AccentLight3.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Accent {
    pub for_light: slint::Color,
    pub for_dark: slint::Color,
    pub text_for_light: slint::Color,
    pub text_for_dark: slint::Color,
}

#[cfg(windows)]
pub fn accent() -> Option<Accent> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    let settings = UISettings::new().ok()?;
    let shade = |kind| {
        settings
            .GetColorValue(kind)
            .ok()
            .map(|c| slint::Color::from_argb_u8(c.A, c.R, c.G, c.B))
    };
    Some(Accent {
        for_light: shade(UIColorType::AccentDark1)?,
        for_dark: shade(UIColorType::AccentLight2)?,
        text_for_light: shade(UIColorType::AccentDark2)?,
        text_for_dark: shade(UIColorType::AccentLight3)?,
    })
}

/// Other systems keep the Theme's built-in accent until they get their own lookup.
#[cfg(not(windows))]
pub fn accent() -> Option<Accent> {
    None
}

/// Windows' "Animation effects" setting (Accessibility > Visual effects); on where it can't be read.
#[cfg(windows)]
pub fn animations_enabled() -> bool {
    windows::UI::ViewManagement::UISettings::new()
        .and_then(|settings| settings.AnimationsEnabled())
        .unwrap_or(true)
}

#[cfg(not(windows))]
pub fn animations_enabled() -> bool {
    true
}

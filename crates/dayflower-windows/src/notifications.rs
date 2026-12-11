// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.
//
// Follows the source of the Windows App SDK (https://github.com/microsoft/WindowsAppSDK: AppNotificationManager and
// AppNotificationUtility, for a program without a package), Copyright (c) Microsoft Corporation, under the MIT
// License; see THIRD-PARTY-NOTICES.md.

//! Windows notifications, as the C# app's `NotificationService` shows them through the Windows App SDK: reminders
//! with Join, Snooze and Dismiss, invitations with Accept, Maybe and Decline, and plain notices; and the clicks on
//! them.
//!
//! Windows knows the app's notifications by an app ID registered under `HKCU\Software\Classes\AppUserModelId`, with
//! its name, icon and a COM class (`CustomActivator`) whose `LocalServer32` starts the app for a click. The app ID
//! and class are the ones the C# app registered (docs/RUST-PORT.md, risk 7), so its notifications keep working
//! after the update. Clicks reach a COM class object registered on a thread of its own in the multithreaded
//! apartment, started first in `main`; they wait until the app is ready for them.

pub mod payload;

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use dayflower_services::platform::{
    InvitationToast, NotificationAction, Notifier, NotifyError, ReminderToast,
};
use windows::Data::Xml::Dom::XmlDocument;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, CloseHandle, HANDLE};
use windows::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_MANDATORY_LABEL,
    TOKEN_QUERY, TokenIntegrityLevel,
};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoIncrementMTAUsage, CoInitializeEx,
    CoRegisterClassObject, CoRevokeClassObject, CoUninitialize, IClassFactory, IClassFactory_Impl,
    REGCLS_MULTIPLEUSE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Notifications::{
    INotificationActivationCallback, INotificationActivationCallback_Impl,
    NOTIFICATION_USER_INPUT_DATA,
};
use windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID;
use windows::core::{BOOL, GUID, HSTRING, IUnknown, Interface, PCWSTR, Ref};
use windows_core::implement;

use crate::inbox::Inbox;
use crate::registry::{self, Text};
use payload::{Refused, Toast};

/// On the command line when Windows starts the app for a click (with `-Embedding` after it).
pub const LAUNCHED_BY_CLICK: &str = "----AppNotificationActivated:";

/// The name Windows shows for the notifications.
const DISPLAY_NAME: &str = "Dayflower";

/// The 48-pixel icon beside the program; left to itself, Windows would scale up the program's 16-pixel one, blurred.
const ICON: &str = "Square44x44Logo.targetsize-48_altform-unplated.png";

/// How long a copy started for a click waits for it, as the SDK's `GetActivatedEventArgs` does.
const LAUNCH_CLICK_WAIT: Duration = Duration::from_millis(2000);

/// Where Windows reads the registration: the current user's `Software\Classes`.
const CLASSES: &str = r"Software\Classes";

/// The app's notifications: registered with Windows, listening for clicks, and showing reminders, invitations and
/// notices ([`Notifier`]).
pub struct Notifications {
    app_id: String,
    /// Why notifications aren't available, when they aren't (C#'s `_registered` false).
    unavailable: Mutex<Option<String>>,
    listener: Mutex<Option<Listener>>,
    clicks: Arc<Clicks>,
}

impl Notifications {
    /// Registers for notifications and their clicks, as C#'s `RegisterForClicks` does first thing in `Main`: when a
    /// click started the app, Windows hands it over once the app has registered. `installed_app_id` is the
    /// installer's app ID for notifications (`velopack.<app ID>`); a copy the installer didn't put there (a
    /// development build) gets an app ID of its own for its path, as the SDK gives one, so it never touches an
    /// installed copy's registration.
    ///
    /// It never fails: when notifications can't be had (as administrator, without the icon, or when Windows
    /// refuses), they're shown as unavailable ([`Self::unavailable`]) and every `show_*` says so.
    pub fn register_for_clicks(installed_app_id: Option<&str>) -> Self {
        let launched_by_click = std::env::args().any(|arg| arg == LAUNCHED_BY_CLICK);
        match std::env::current_exe() {
            Ok(exe) => Self::register_in(
                CLASSES,
                installed_app_id,
                &exe,
                launched_by_click,
                is_elevated(),
            ),
            Err(error) => Self::not_registered(String::new(), error.to_string()),
        }
    }

    /// `elevated`: whether this process runs as administrator ([`is_elevated`]; tests say no, since GitHub's runners
    /// run them as administrator).
    fn register_in(
        classes: &str,
        installed_app_id: Option<&str>,
        exe: &Path,
        launched_by_click: bool,
        elevated: bool,
    ) -> Self {
        // The SDK registers nothing at all as administrator.
        if elevated {
            return Self::not_registered(
                installed_app_id.unwrap_or_default().to_owned(),
                "Windows doesn't show an app's notifications while it runs as administrator"
                    .to_owned(),
            );
        }
        let app_id = match installed_app_id {
            Some(id) => Ok(id.to_owned()),
            None => own_app_id(classes, exe),
        };
        let app_id = match app_id {
            Ok(id) => id,
            Err(error) => {
                return Self::not_registered(String::new(), error.message());
            }
        };
        let clicks = Arc::new(Clicks::new(launched_by_click));
        let registered = register(classes, &app_id, exe)
            .map_err(|e| e.message())
            .and_then(|class| Listener::start(class, Arc::clone(&clicks)));
        match registered {
            Ok(listener) => Self {
                app_id,
                unavailable: Mutex::new(None),
                listener: Mutex::new(Some(listener)),
                clicks,
            },
            Err(reason) => Self::not_registered(app_id, reason),
        }
    }

    /// Without registration no click can come, so a launch for one doesn't wait for it.
    fn not_registered(app_id: String, reason: String) -> Self {
        Self {
            app_id,
            unavailable: Mutex::new(Some(reason)),
            listener: Mutex::new(None),
            clicks: Arc::new(Clicks::new(false)),
        }
    }

    /// The app ID Windows knows the notifications by.
    pub fn app_id(&self) -> &str {
        &self.app_id
    }

    /// Why notifications aren't available (C# logs "App notifications aren't available"), or `None` when they are.
    pub fn unavailable(&self) -> Option<String> {
        self.unavailable
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The click that started the app, when Windows started it for one: it waits up to 2 seconds for it, as the
    /// SDK's `GetActivatedEventArgs` does (not at all when notifications aren't registered). That click isn't also
    /// passed to [`Self::deliver_clicks_to`], as the SDK keeps it for the launch.
    pub fn launch_click(&self) -> Option<NotificationAction> {
        self.clicks.launch_click(LAUNCH_CLICK_WAIT)
    }

    /// Starts passing clicks to `deliver`, including any that came before: C#'s `Register` and `ActionInvoked`.
    /// `deliver` runs on one of COM's threads while a lock is held, one click at a time: it must return quickly
    /// (hand the click to the app's own thread), must not call back into these `Notifications`, and must not panic.
    pub fn deliver_clicks_to(&self, deliver: impl Fn(NotificationAction) + Send + 'static) {
        self.clicks.inbox.deliver_to(deliver);
    }

    /// Stops listening for clicks (on Quit, as C#'s `Unregister`); the registration stays for next time.
    pub fn unregister(&self) {
        self.clicks.inbox.stop();
        if let Some(listener) = self
            .listener
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            listener.stop();
            *self
                .unavailable
                .lock()
                .unwrap_or_else(PoisonError::into_inner) =
                Some("Notifications were unregistered".to_owned());
        }
    }

    /// Clicks that arrived and weren't delivered yet, taken away (a second copy hands them to the running one).
    pub fn take_waiting_clicks(&self) -> Vec<NotificationAction> {
        self.clicks.inbox.take_waiting()
    }

    fn show(&self, toast: Result<Toast, Refused>) -> Result<(), NotifyError> {
        if let Some(reason) = self.unavailable() {
            return Err(NotifyError::Retry(format!(
                "App notifications aren't available: {reason}"
            )));
        }
        let toast = toast.map_err(|refused| NotifyError::Never(refused.to_string()))?;
        show(&self.app_id, &toast).map_err(|e| {
            NotifyError::Retry(format!(
                "Windows didn't show the notification ({:#010x}): {}",
                e.code().0,
                e.message()
            ))
        })
    }
}

impl Notifier for Notifications {
    fn show_reminder(&self, toast: &ReminderToast) -> Result<(), NotifyError> {
        self.show(payload::reminder(toast))
    }

    fn show_invitation(&self, toast: &InvitationToast) -> Result<(), NotifyError> {
        self.show(payload::invitation(toast))
    }

    fn show_notice(&self, title: &str, text: &str) -> Result<(), NotifyError> {
        self.show(payload::notice(title, text))
    }
}

/// Removes what registering wrote, as the uninstall step's `UnregisterAll` does: the app ID's key and its COM
/// class. Each is removed even when the other can't be.
///
/// # Errors
///
/// Windows' reason for the first that couldn't be removed.
pub fn unregister_all(app_id: &str) -> windows::core::Result<()> {
    unregister_all_in(CLASSES, app_id)
}

fn unregister_all_in(classes: &str, app_id: &str) -> windows::core::Result<()> {
    let key = format!(r"{classes}\AppUserModelId\{app_id}");
    // Only a well-formed class ID names a key to delete: an empty one would name every class.
    let class = registry::text(&key, "CustomActivator")
        .ok()
        .flatten()
        .and_then(|value| parse_braced(&value));
    let class_removed = class.map_or(Ok(()), |class| {
        registry::delete_tree(&class_key(classes, &class))
    });
    let app_removed = registry::delete_tree(&key);
    class_removed.and(app_removed)
}

fn show(app_id: &str, toast: &Toast) -> windows::core::Result<()> {
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(&toast.xml))?;
    let notification = ToastNotification::CreateToastNotification(&document)?;
    if !toast.tag.is_empty() {
        notification.SetTag(&HSTRING::from_wide(&toast.tag))?;
    }
    if !toast.group.is_empty() {
        notification.SetGroup(&HSTRING::from(toast.group))?;
    }
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(app_id))?.Show(&notification)
}

/// The app ID of a copy the installer didn't put there, as the SDK finds one for a program without one of its own:
/// the one the process was given, if any, else a GUID kept per program path (its `\` written as `.`).
fn own_app_id(classes: &str, exe: &Path) -> windows::core::Result<String> {
    // SAFETY: no arguments; the returned text is freed once below.
    if let Ok(given) = unsafe { GetCurrentProcessExplicitAppUserModelID() } {
        // SAFETY: Windows returned a valid zero-terminated string.
        let id = String::from_utf16_lossy(unsafe { given.as_wide() });
        // SAFETY: the string Windows allocated, freed once after its last use.
        unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(given.as_ptr().cast())) };
        return Ok(id);
    }
    let key = format!(
        r"{classes}\AppUserModelId\{}",
        exe.display().to_string().replace('\\', ".")
    );
    if let Some(id) = registry::text(&key, "NotificationGUID")? {
        return Ok(id);
    }
    let id = braced(&GUID::new()?);
    registry::set_text(&key, "NotificationGUID", &id, Text::Plain)?;
    Ok(id)
}

/// Writes the registration the SDK writes for a program without a package (`RegisterUnpackagedApp`): the name and
/// icon Windows shows, and the COM class a click starts. A class already registered for the app ID is reused, as
/// the SDK reuses it, unless its `LocalServer32` is gone; it's pointed at this program either way (decided
/// 2026-12-11), where the SDK leaves an existing one as it is.
fn register(classes: &str, app_id: &str, exe: &Path) -> windows::core::Result<GUID> {
    let icon = icon_beside(exe);
    if !icon.exists() {
        // The SDK refuses a missing icon, and the C# app is then without notifications.
        return Err(windows::core::Error::new(
            windows::Win32::Foundation::E_INVALIDARG,
            format!("The notification icon {} is missing", icon.display()),
        ));
    }
    let key = format!(r"{classes}\AppUserModelId\{app_id}");
    let class = registry::text(&key, "CustomActivator")?
        .and_then(|value| parse_braced(&value))
        .filter(|class| {
            registry::key_exists(&format!(r"{}\LocalServer32", class_key(classes, class)))
        });
    let class = match class {
        Some(class) => class,
        None => GUID::new()?,
    };
    registry::set_text(&key, "DisplayName", DISPLAY_NAME, Text::Expandable)?;
    registry::set_text(
        &key,
        "IconUri",
        &icon.display().to_string(),
        Text::Expandable,
    )?;
    registry::set_text(&key, "CustomActivator", &braced(&class), Text::Plain)?;
    let server = format!("\"{}\" {LAUNCHED_BY_CLICK}", exe.display());
    registry::set_text(
        &format!(r"{}\LocalServer32", class_key(classes, &class)),
        "",
        &server,
        Text::Plain,
    )?;
    Ok(class)
}

fn icon_beside(exe: &Path) -> PathBuf {
    exe.parent().unwrap_or(exe).join("Assets").join(ICON)
}

fn class_key(classes: &str, class: &GUID) -> String {
    format!(r"{classes}\CLSID\{}", braced(class))
}

/// A class ID as Windows writes it in the registry: `{XXXXXXXX-XXXX-XXXX-XXXX-XXXXXXXXXXXX}`.
fn braced(class: &GUID) -> String {
    format!("{{{class:?}}}")
}

fn parse_braced(value: &str) -> Option<GUID> {
    let inner = value.strip_prefix('{')?.strip_suffix('}')?;
    // A GUID's text is 36 characters; anything else isn't one.
    (inner.len() == 36)
        .then(|| GUID::try_from(inner).ok())
        .flatten()
}

/// Whether this process runs above medium integrity (as administrator), where the SDK says notifications aren't
/// supported. When that can't be read, it counts as not elevated.
fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    // SAFETY: the current process's own pseudo-handle, and a token handle closed below.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.is_err() {
        return false;
    }
    let mut size = 0u32;
    // SAFETY: an open token; the first call only asks for the size.
    let _ = unsafe { GetTokenInformation(token, TokenIntegrityLevel, None, 0, &raw mut size) };
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    // SAFETY: the buffer holds at least `size` bytes, 8-byte aligned for the label it receives.
    let read = unsafe {
        GetTokenInformation(
            token,
            TokenIntegrityLevel,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &raw mut size,
        )
    };
    let level = read.ok().map(|()| {
        // SAFETY: Windows filled the buffer with a TOKEN_MANDATORY_LABEL whose SID points inside it.
        unsafe {
            let label = &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>();
            let count = *GetSidSubAuthorityCount(label.Label.Sid);
            *GetSidSubAuthority(label.Label.Sid, u32::from(count.saturating_sub(1)))
        }
    });
    // SAFETY: the token opened above, closed once.
    let _ = unsafe { CloseHandle(token) };
    level.is_some_and(above_medium)
}

/// The SDK's `IsIntegrityLevelElevated`: High (`SECURITY_MANDATORY_HIGH_RID`, 0x3000) or above.
fn above_medium(integrity_level: u32) -> bool {
    integrity_level >= 0x3000
}

/// Where clicks go: the one that started the app, kept for [`Notifications::launch_click`], and the rest.
struct Clicks {
    launched_by_click: bool,
    launch: Mutex<Launch>,
    arrived: Condvar,
    inbox: Inbox<NotificationAction>,
}

#[derive(Default)]
struct Launch {
    first_received: bool,
    click: Option<NotificationAction>,
}

impl Clicks {
    fn new(launched_by_click: bool) -> Self {
        Self {
            launched_by_click,
            launch: Mutex::new(Launch::default()),
            arrived: Condvar::new(),
            inbox: Inbox::new(),
        }
    }

    /// The SDK's `Activate`: when Windows started the app for a click, the first click is that one.
    fn receive(&self, click: NotificationAction) {
        let mut launch = self.launch.lock().unwrap_or_else(PoisonError::into_inner);
        if !launch.first_received {
            launch.first_received = true;
            if self.launched_by_click {
                launch.click = Some(click);
                self.arrived.notify_all();
                return;
            }
        }
        drop(launch);
        self.inbox.push(click);
    }

    fn launch_click(&self, wait: Duration) -> Option<NotificationAction> {
        if !self.launched_by_click {
            return None;
        }
        let launch = self.launch.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut launch, _) = self
            .arrived
            .wait_timeout_while(launch, wait, |launch| !launch.first_received)
            .unwrap_or_else(PoisonError::into_inner);
        launch.click.take()
    }
}

/// Keeps the process's multithreaded apartment for as long as it runs. Threads that never joined one (the services'
/// own) show notifications in it, and windows-rs keeps the factories they get, so it must never be torn down when
/// the listener's thread leaves it.
fn keep_multithreaded_apartment() -> windows::core::Result<()> {
    static KEPT: std::sync::OnceLock<Result<(), windows::core::Error>> = std::sync::OnceLock::new();
    KEPT.get_or_init(|| {
        // SAFETY: no arguments; the usage is never released, on purpose.
        unsafe { CoIncrementMTAUsage() }.map(|_cookie| ())
    })
    .clone()
}

/// The thread holding the COM class object Windows hands clicks to.
struct Listener {
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}

impl Listener {
    fn start(class: GUID, clicks: Arc<Clicks>) -> Result<Self, String> {
        keep_multithreaded_apartment().map_err(|e| e.message())?;
        let (ready, registered) = mpsc::channel();
        let (stop, stopped) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("notification clicks".to_owned())
            .spawn(move || {
                // SAFETY: this thread joins the multithreaded apartment once and leaves it at the end.
                if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
                    let _ = ready.send(Err(e.message()));
                    return;
                }
                let factory: IClassFactory = Factory(clicks).into();
                // SAFETY: the class ID and factory outlive the registration, which is revoked below.
                match unsafe {
                    CoRegisterClassObject(&class, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)
                } {
                    Ok(cookie) => {
                        let _ = ready.send(Ok(()));
                        // Until told to stop, or until the Notifications are dropped.
                        let _ = stopped.recv();
                        // SAFETY: the registration made above, revoked once.
                        let _ = unsafe { CoRevokeClassObject(cookie) };
                    }
                    Err(e) => {
                        let _ = ready.send(Err(e.message()));
                    }
                }
                drop(factory);
                // SAFETY: balances the CoInitializeEx above, on the same thread.
                unsafe { CoUninitialize() };
            })
            .map_err(|e| e.to_string())?;
        match registered.recv() {
            Ok(Ok(())) => Ok(Self { stop, thread }),
            Ok(Err(reason)) => Err(reason),
            Err(_) => Err("The notification listener stopped".to_owned()),
        }
    }

    fn stop(self) {
        let _ = self.stop.send(());
        let _ = self.thread.join();
    }
}

#[implement(IClassFactory)]
struct Factory(Arc<Clicks>);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        object: *mut *mut core::ffi::c_void,
    ) -> windows::core::Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let callback: INotificationActivationCallback = Callback(Arc::clone(&self.0)).into();
        // SAFETY: COM passes a valid interface ID and a place for the object.
        unsafe { callback.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(INotificationActivationCallback)]
struct Callback(Arc<Clicks>);

impl INotificationActivationCallback_Impl for Callback_Impl {
    fn Activate(
        &self,
        _app_id: &PCWSTR,
        arguments: &PCWSTR,
        data: *const NOTIFICATION_USER_INPUT_DATA,
        count: u32,
    ) -> windows::core::Result<()> {
        // SAFETY: Windows passes zero-terminated strings (or none) and `count` inputs at `data`.
        let (arguments, inputs) = unsafe { (wide(*arguments), inputs(data, count)) };
        self.0.receive(payload::parse_click(&arguments, &inputs));
        Ok(())
    }
}

/// # Safety
///
/// `text` is null or a zero-terminated string.
unsafe fn wide(text: PCWSTR) -> String {
    if text.is_null() {
        String::new()
    } else {
        // SAFETY: as the caller promises.
        String::from_utf16_lossy(unsafe { text.as_wide() })
    }
}

/// # Safety
///
/// `data` is null or points at `count` inputs whose strings are zero-terminated.
unsafe fn inputs(data: *const NOTIFICATION_USER_INPUT_DATA, count: u32) -> Vec<(String, String)> {
    if data.is_null() {
        return Vec::new();
    }
    // SAFETY: as the caller promises.
    unsafe { std::slice::from_raw_parts(data, count as usize) }
        .iter()
        // SAFETY: as the caller promises.
        .map(|input| unsafe { (wide(input.Key), wide(input.Value)) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::tests::{Scratch, kind};
    use crate::test_support::TempPath;
    use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};

    fn action(name: &str) -> NotificationAction {
        payload::parse_click(&format!("action={name}"), &[])
    }

    /// A made-up program with its icon beside it, in a fresh folder.
    fn program() -> (PathBuf, TempPath) {
        let folder = TempPath::new("notifications", "");
        std::fs::create_dir_all(folder.join("Assets")).unwrap();
        std::fs::write(folder.join("Assets").join(ICON), b"png").unwrap();
        (folder.join("Dayflower.exe"), folder)
    }

    #[test]
    fn the_registration_is_written_as_the_sdk_writes_it() {
        let scratch = Scratch::new();
        let classes = scratch.path("Classes");
        let (exe, folder) = program();
        let app_id = "velopack.DayflowerTest";
        let key = format!(r"{classes}\AppUserModelId\{app_id}");

        let class = register(&classes, app_id, &exe).unwrap();
        assert_eq!(
            registry::text(&key, "DisplayName").unwrap().as_deref(),
            Some("Dayflower")
        );
        assert_eq!(
            registry::text(&key, "IconUri").unwrap().map(PathBuf::from),
            Some(folder.join("Assets").join(ICON))
        );
        assert_eq!(
            registry::text(&key, "CustomActivator").unwrap(),
            Some(braced(&class))
        );
        let server = format!(r"{}\LocalServer32", class_key(&classes, &class));
        let command = format!("\"{}\" ----AppNotificationActivated:", exe.display());
        assert_eq!(registry::text(&server, "").unwrap(), Some(command.clone()));
        // As the SDK writes them: the name and icon expandable, the class and command plain.
        assert_eq!(kind(&key, "DisplayName"), Some(REG_EXPAND_SZ));
        assert_eq!(kind(&key, "IconUri"), Some(REG_EXPAND_SZ));
        assert_eq!(kind(&key, "CustomActivator"), Some(REG_SZ));
        assert_eq!(kind(&server, ""), Some(REG_SZ));

        // A registered class is reused, and pointed at this program again.
        registry::set_text(
            &server,
            "",
            r#""C:\Elsewhere\Dayflower.exe" ----AppNotificationActivated:"#,
            Text::Plain,
        )
        .unwrap();
        assert_eq!(register(&classes, app_id, &exe).unwrap(), class);
        assert_eq!(registry::text(&server, "").unwrap(), Some(command));

        // Without its LocalServer32, or written wrong, a new class is made.
        registry::delete_tree(&server).unwrap();
        let second = register(&classes, app_id, &exe).unwrap();
        assert_ne!(second, class);
        registry::set_text(&key, "CustomActivator", "", Text::Plain).unwrap();
        assert_ne!(register(&classes, app_id, &exe).unwrap(), second);

        // Uninstall removes the app ID and its class, and nothing else.
        let kept = format!(r"{classes}\CLSID\{}", braced(&class));
        registry::set_text(&kept, "", "another class", Text::Plain).unwrap();
        let current =
            parse_braced(&registry::text(&key, "CustomActivator").unwrap().unwrap()).unwrap();
        unregister_all_in(&classes, app_id).unwrap();
        assert!(!registry::key_exists(&key));
        assert!(!registry::key_exists(&class_key(&classes, &current)));
        assert!(registry::key_exists(&kept));
        unregister_all_in(&classes, app_id).unwrap();

        drop(folder);
    }

    #[test]
    fn an_empty_class_id_never_names_every_class() {
        let scratch = Scratch::new();
        let classes = scratch.path("Classes");
        let key = format!(r"{classes}\AppUserModelId\velopack.DayflowerTest");
        registry::set_text(&key, "CustomActivator", "", Text::Plain).unwrap();
        registry::set_text(
            &format!(r"{classes}\CLSID\{{00000000-0000-0000-0000-000000000001}}"),
            "",
            "x",
            Text::Plain,
        )
        .unwrap();
        unregister_all_in(&classes, "velopack.DayflowerTest").unwrap();
        assert!(registry::key_exists(&format!(r"{classes}\CLSID")));
        assert_eq!(parse_braced("{}"), None);
        assert_eq!(
            parse_braced("{12345678-ABCD-4EF0-9876-0123456789AB}x"),
            None
        );
        assert!(parse_braced("{12345678-ABCD-4EF0-9876-0123456789AB}").is_some());
    }

    #[test]
    fn a_development_build_gets_an_app_id_for_its_path() {
        let scratch = Scratch::new();
        let classes = scratch.path("Classes");
        let exe = Path::new(r"C:\Code\dayflower\target\debug\dayflower.exe");
        let id = own_app_id(&classes, exe).unwrap();
        assert!(parse_braced(&id).is_some(), "{id}");
        assert_eq!(own_app_id(&classes, exe).unwrap(), id, "kept");
        let key = format!(r"{classes}\AppUserModelId\C:.Code.dayflower.target.debug.dayflower.exe");
        assert_eq!(
            registry::text(&key, "NotificationGUID").unwrap(),
            Some(id.clone())
        );
        assert_ne!(
            own_app_id(&classes, Path::new(r"C:\Other\dayflower.exe")).unwrap(),
            id
        );
    }

    #[test]
    fn clicks_wait_until_the_app_is_ready() {
        let clicks = Clicks::new(false);
        clicks.receive(action("open"));
        clicks.receive(action("snooze"));
        assert_eq!(clicks.launch_click(Duration::ZERO), None);
        let got = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&got);
        clicks
            .inbox
            .deliver_to(move |click| sink.lock().unwrap().push(click.action));
        clicks.receive(action("dismiss"));
        assert_eq!(*got.lock().unwrap(), ["open", "snooze", "dismiss"]);
    }

    #[test]
    fn the_click_that_started_the_app_is_kept_for_the_launch() {
        let clicks = Arc::new(Clicks::new(true));
        let later = Arc::clone(&clicks);
        let sender = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            later.receive(action("dismiss"));
            later.receive(action("open"));
        });
        assert_eq!(
            clicks
                .launch_click(Duration::from_secs(10))
                .map(|c| c.action)
                .as_deref(),
            Some("dismiss")
        );
        sender.join().unwrap();
        assert_eq!(clicks.launch_click(Duration::ZERO), None, "taken once");
        let waiting: Vec<String> = clicks
            .inbox
            .take_waiting()
            .into_iter()
            .map(|c| c.action)
            .collect();
        assert_eq!(waiting, ["open"]);
        // No click within the wait: none.
        assert_eq!(
            Clicks::new(true).launch_click(Duration::from_millis(10)),
            None
        );
    }

    #[test]
    fn windows_hands_clicks_to_the_class_object() {
        let clicks = Arc::new(Clicks::new(false));
        let factory: IClassFactory = Factory(Arc::clone(&clicks)).into();
        // SAFETY: a factory made above, asked for the callback interface.
        let callback: INotificationActivationCallback =
            unsafe { factory.CreateInstance::<Option<&IUnknown>, _>(None) }.unwrap();
        let (key, value) = (HSTRING::from("snooze"), HSTRING::from("1"));
        let input = [NOTIFICATION_USER_INPUT_DATA {
            Key: PCWSTR(key.as_ptr()),
            Value: PCWSTR(value.as_ptr()),
        }];
        let arguments = HSTRING::from("action=snooze;id=spike-a");
        // SAFETY: strings and inputs that outlive the call.
        unsafe { callback.Activate(&HSTRING::from("velopack.DayflowerTest"), &arguments, &input) }
            .unwrap();
        let waiting = clicks.inbox.take_waiting();
        assert_eq!(waiting.len(), 1);
        assert_eq!(
            (
                waiting[0].action.as_str(),
                waiting[0].id.as_deref(),
                waiting[0].snooze_choice.as_deref()
            ),
            ("snooze", Some("spike-a"), Some("1"))
        );
    }

    #[test]
    fn registering_listens_and_unregistering_stops() {
        let scratch = Scratch::new();
        let classes = scratch.path("Classes");
        let (exe, folder) = program();
        let app_id = format!("Dayflower.Tests.{:?}", GUID::new().unwrap());
        let notifications = Notifications::register_in(&classes, Some(&app_id), &exe, false, false);
        assert_eq!(notifications.unavailable(), None);
        assert_eq!(notifications.app_id(), app_id);
        notifications.unregister();
        // Nothing is shown once unregistered, and it may show later.
        assert!(matches!(
            notifications.show_notice("Title", "Text"),
            Err(NotifyError::Retry(_))
        ));
        drop(folder);
    }

    #[test]
    fn without_registration_nothing_shows_and_it_may_later() {
        // C# returns without a word when it isn't registered, so a reminder was lost (fixed by decision, 2026-12-11).
        let (exe, folder) = program();
        std::fs::remove_file(folder.join("Assets").join(ICON)).unwrap();
        let scratch = Scratch::new();
        let notifications = Notifications::register_in(
            &scratch.path("Classes"),
            Some("velopack.DayflowerTest"),
            &exe,
            true,
            false,
        );
        assert!(
            notifications
                .unavailable()
                .is_some_and(|r| r.contains("icon"))
        );
        // Started for a click that can't come: no wait for it.
        let start = std::time::Instant::now();
        assert_eq!(notifications.launch_click(), None);
        assert!(start.elapsed() < Duration::from_millis(500));
        let reminder = ReminderToast {
            id: "0123456789ABCDEF".to_owned(),
            title: "Team sync".to_owned(),
            when: "Now".to_owned(),
            detail: None,
            join_label: None,
            keep_on_screen: false,
            offer_snooze: true,
        };
        assert!(matches!(
            notifications.show_reminder(&reminder),
            Err(NotifyError::Retry(_))
        ));
        drop(folder);
    }

    #[test]
    fn a_refused_notification_never_shows() {
        let (exe, folder) = program();
        let scratch = Scratch::new();
        let app_id = format!("Dayflower.Tests.{:?}", GUID::new().unwrap());
        let notifications =
            Notifications::register_in(&scratch.path("Classes"), Some(&app_id), &exe, false, false);
        assert_eq!(notifications.unavailable(), None);
        // What the SDK's builder refuses is never tried again (nothing reaches Windows here).
        assert!(matches!(
            notifications.show(Err(Refused::TooLong(6000))),
            Err(NotifyError::Never(_))
        ));
        notifications.unregister();
        drop(folder);
    }

    /// Run alone in a child process (below), so no other test's apartment hides the problem.
    #[test]
    #[ignore = "run by showing_still_works_after_unregistering, in a process of its own"]
    fn apartment_child() {
        let (exe, folder) = program();
        let scratch = Scratch::new();
        let app_id = format!("Dayflower.Tests.{:?}", GUID::new().unwrap());
        let notifications =
            Notifications::register_in(&scratch.path("Classes"), Some(&app_id), &exe, false, false);
        assert_eq!(notifications.unavailable(), None);
        // A thread that never joined an apartment uses the listener's, and windows-rs keeps the factory it got.
        std::thread::spawn(|| payload::notice("a", "b").unwrap())
            .join()
            .unwrap();
        notifications.unregister();
        // The listener's thread has left its apartment; building a payload again must still work.
        std::thread::spawn(|| payload::notice("c", "d").unwrap())
            .join()
            .unwrap();
        drop(folder);
    }

    #[test]
    fn showing_still_works_after_unregistering() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "notifications::tests::apartment_child",
                "--ignored",
                "--quiet",
            ])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
    }

    #[test]
    fn as_administrator_nothing_is_registered() {
        // The SDK's IsSupported: no keys written, no listener, and every notification may show later.
        let scratch = Scratch::new();
        let classes = scratch.path("Classes");
        let (exe, folder) = program();
        let notifications =
            Notifications::register_in(&classes, Some("velopack.DayflowerTest"), &exe, false, true);
        assert!(
            notifications
                .unavailable()
                .is_some_and(|r| r.contains("administrator")),
            "{:?}",
            notifications.unavailable()
        );
        assert!(!registry::key_exists(&classes));
        match notifications.show_notice("Title", "Text") {
            Err(NotifyError::Retry(reason)) => {
                assert!(reason.contains("administrator"), "{reason}")
            }
            other => panic!("{other:?}"),
        }
        drop(folder);
    }

    #[test]
    fn high_integrity_and_above_count_as_administrator() {
        // Medium and Medium Plus are a normal user's; High (an administrator's, or every process on GitHub's
        // runners) and System are elevated.
        for (level, elevated) in [
            (0x1000, false),
            (0x2000, false),
            (0x2100, false),
            (0x3000, true),
            (0x4000, true),
        ] {
            assert_eq!(above_medium(level), elevated, "{level:#x}");
        }
    }

    #[test]
    fn reading_this_processs_integrity_level_works() {
        // Only that it reads at all: GitHub's runners are administrators and a developer's PC usually isn't.
        let _ = is_elevated();
    }
}

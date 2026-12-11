// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What the services need from the system they run on. The app passes Windows' versions (`dayflower-windows`);
//! tests pass stand-ins.

use jiff::Timestamp;
use jiff::tz::TimeZone;

/// The clock, the PC's own time zone, the network and the browser.
pub trait Platform: Send + Sync {
    /// The current moment.
    fn now(&self) -> Timestamp;

    /// The PC's own time zone, with Windows' rules (decided 2026-12-10 and 2026-12-11). Asked again whenever it's
    /// needed, so a change of zone is picked up.
    fn local_zone(&self) -> TimeZone;

    /// The PC's own time zone's IANA name, as C#'s `TimeZones.LocalId` gives it: what new and moved events carry to
    /// Google.
    fn local_zone_id(&self) -> String;

    /// A clock time in the PC's own time zone turned into a moment, as C#'s `TimeZones.At(clock, null)` turns it
    /// (decided 2026-12-11): .NET's reading of local times, a skipped time moved an hour later. The result has the
    /// offset C# gives it, as a fixed offset, like a `DateTimeOffset`; a moment shown as a clock time uses
    /// [`local_zone`](Self::local_zone) instead. `None` past jiff's last moment, where the Rust app's dates end
    /// (decided 2026-12-07), such as the last hours of 9999 east of UTC.
    fn local_moment(&self, clock: jiff::civil::DateTime) -> Option<jiff::ZonedDateTime>;

    /// Drops what's cached of the PC's time zone, so an update of Windows' time-zone data is read again: called on
    /// each sync pass, where the C# app calls `TimeZoneInfo.ClearCachedData`.
    fn forget_zone(&self) {}

    /// Whether the PC has a network connection, as Windows' `NetworkInformation` says.
    fn is_online(&self) -> bool;

    /// Opens a web address in the user's browser.
    ///
    /// # Errors
    ///
    /// Windows' reason, when the browser couldn't be opened.
    fn open_in_browser(&self, url: &str) -> Result<(), String>;
}

/// Shows notifications: `ShowReminder`, `ShowInvitation` and `ShowNotice` of the C# `NotificationService`.
///
/// Called by the reminder scheduler and the invitation watcher, never with the scheduler's plan and state locks held.
/// Their checks call it while holding their own one-check-at-a-time lock: a reminder check that finds one running
/// returns, an invitation check waits for it (as C#'s `SemaphoreSlim` does; that lock spans the check's notifications
/// and its file write). The invitation watcher's notices from `respond` and `find_day` ("Couldn't answer …",
/// "Invitation not found") are shown outside a check, with no lock held. It must not wait on the window's thread or
/// call back into the services while it shows one.
pub trait Notifier: Send + Sync {
    /// # Errors
    ///
    /// Why it wasn't shown, so a reminder that may show later is tried again (a C# bug fixed by decision,
    /// 2026-12-11).
    fn show_reminder(&self, toast: &ReminderToast) -> Result<(), NotifyError>;

    /// # Errors
    ///
    /// Why it wasn't shown.
    fn show_invitation(&self, toast: &InvitationToast) -> Result<(), NotifyError>;

    /// A plain notice, such as "Dayflower is still running".
    ///
    /// # Errors
    ///
    /// Why it wasn't shown.
    fn show_notice(&self, title: &str, text: &str) -> Result<(), NotifyError>;
}

/// Why a notification wasn't shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotifyError {
    /// It may show if tried again, such as before the app has registered for notifications.
    Retry(String),
    /// It never will as it is, such as one too long for Windows to show; the C# app drops it, and so does the Rust
    /// one rather than trying again every check.
    Never(String),
}

impl std::fmt::Display for NotifyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Retry(reason) | Self::Never(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for NotifyError {}

/// A reminder, as the C# `ReminderToast` record holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReminderToast {
    pub id: String,
    pub title: String,
    pub when: String,
    pub detail: Option<String>,
    pub join_label: Option<String>,
    pub keep_on_screen: bool,
    pub offer_snooze: bool,
}

/// A new invitation, as the C# `InvitationToast` record holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvitationToast {
    pub key: String,
    pub title: String,
    pub when: String,
    pub from: Option<String>,
}

/// What the user did with a notification, as the C# `NotificationAction` record holds it: `action` is `open`,
/// `join`, `snooze`, `dismiss`, `invite` or `rsvp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationAction {
    pub action: String,
    pub id: Option<String>,
    pub snooze_choice: Option<String>,
    pub response: Option<String>,
}

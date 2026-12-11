// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The Windows pieces of the app, step 6 of docs/RUST-PORT.md. They implement `dayflower_services::platform` for
//! the services and give the app the rest: one running copy, notifications and their clicks, starting with Windows,
//! the installer's steps and updates, the taskbar identity, the PC's time zone with Windows' rules, and the date
//! names and regional formats. On other systems the crate is empty.

#[cfg(windows)]
pub mod app_identity;
#[cfg(windows)]
pub mod app_paths;
#[cfg(windows)]
pub mod file_log;
#[cfg(windows)]
mod inbox;
#[cfg(windows)]
pub mod installer;
#[cfg(windows)]
pub mod instance;
#[cfg(windows)]
pub mod network;
#[cfg(windows)]
pub mod notifications;
#[cfg(windows)]
pub mod platform;
#[cfg(windows)]
pub mod regional;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod taskbar;
#[cfg(all(windows, test))]
mod test_support;
#[cfg(windows)]
pub mod updates;
#[cfg(windows)]
mod winhttp;
#[cfg(windows)]
pub mod zone;

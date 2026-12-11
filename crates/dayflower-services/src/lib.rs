// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The app's background work, step 6 of docs/RUST-PORT.md: what `src/Dayflower.App/Services` and
//! `src/Dayflower.App/Calendar` do in the C# app, without Windows. The services keep no timers and read no clock of
//! their own: the app calls them from its timers (reminders every 10 seconds, sync every 2 minutes) and they ask
//! [`platform::Platform`] for the time, so tests drive them with a stand-in clock.

mod json;
pub mod platform;
pub mod settings;
mod state;

#[cfg(test)]
mod golden;

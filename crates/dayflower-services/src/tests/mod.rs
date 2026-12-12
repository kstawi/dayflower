// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! The services' tests: each drives a service through stand-ins for Windows, the provider and the window, over the
//! real cache in a temporary folder, with a stand-in clock. The C# services have no tests; each behaviour pinned
//! here is read from the C# source, cited where it's tested.

mod accounts;
mod actions;
mod calendar_data;
mod common;
mod edits;
mod golden;
mod invitations;
mod reminders;
mod sync;

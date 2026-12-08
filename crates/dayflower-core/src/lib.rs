// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Dayflower's provider-neutral model and logic: events, merging, Join links, reminders, recurrence and search.
//! Nothing here touches the screen, files or the network. Ported from `Dayflower.Core` in step 2 of
//! `docs/RUST-PORT.md`.

pub mod calendar;
pub mod display;
pub mod editing;
pub mod meetings;
pub mod model;
pub mod providers;
pub mod recurrence;
pub mod reminders;
pub mod search;
pub mod security;
pub mod storage;
pub mod sync;
pub mod text;

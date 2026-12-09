// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Dayflower's cache in a SQLite file, and Windows' protection of saved sign-ins. Ported from `Dayflower.Storage`
//! in step 3 of `docs/RUST-PORT.md`.

#[cfg(windows)]
mod dpapi;
mod sqlite;

#[cfg(windows)]
pub use dpapi::DpapiSecretProtector;
pub use sqlite::SqliteCalendarStore;

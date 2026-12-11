// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! For tests: a file or folder in the temporary folder, deleted when dropped, also when a test fails.

use std::ops::Deref;
use std::path::{Path, PathBuf};

pub(crate) struct TempPath(PathBuf);

impl TempPath {
    /// `dayflower-<tag>-<GUID><extension>` in the temporary folder; nothing is made there yet.
    pub(crate) fn new(tag: &str, extension: &str) -> Self {
        let id = windows::core::GUID::new().expect("a new GUID");
        Self(std::env::temp_dir().join(format!("dayflower-{tag}-{id:?}{extension}")))
    }
}

impl Deref for TempPath {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl AsRef<Path> for TempPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempPath {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = std::fs::remove_file(&self.0);
    }
}

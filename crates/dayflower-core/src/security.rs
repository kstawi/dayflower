// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Encrypting secrets such as refresh tokens before they're saved. Ported from `Dayflower.Core.Security`, for now only
//! what the sync engine uses; encrypting comes with the cache (docs/RUST-PORT.md, section 8, 2026-12-08).

use std::fmt;

pub trait SecretProtector: Send + Sync {
    /// A saved secret, decrypted.
    ///
    /// # Errors
    ///
    /// [`SecretError`] when it can't be decrypted, as when Windows refuses data another user or PC saved (C#'s
    /// `CryptographicException`).
    fn unprotect(&self, protected_secret: &[u8]) -> Result<String, SecretError>;
}

/// A saved secret couldn't be decrypted, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretError {
    pub message: String,
}

impl fmt::Display for SecretError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for SecretError {}

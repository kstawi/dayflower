// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Saved sign-ins encrypted with Windows' DPAPI for the current Windows user, as the C# app's `ProtectedData` does,
//! so a copied cache file is useless on another account or PC, and sign-ins the C# app saved still open.

use dayflower_core::security::{SecretError, SecretProtector};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::PCWSTR;

/// The extra entropy the C# app passes; without it, its saved sign-ins don't decrypt.
const ENTROPY: &[u8] = b"Dayflower sign-in";

#[derive(Debug, Clone, Copy, Default)]
pub struct DpapiSecretProtector;

impl SecretProtector for DpapiSecretProtector {
    fn protect(&self, secret: &str) -> Result<Vec<u8>, SecretError> {
        crypt(secret.as_bytes(), Direction::Protect)
    }

    fn unprotect(&self, protected_secret: &[u8]) -> Result<String, SecretError> {
        let secret = crypt(protected_secret, Direction::Unprotect)?;
        // As C#'s Encoding.UTF8.GetString, which replaces bytes that aren't UTF-8.
        Ok(String::from_utf8_lossy(&secret).into_owned())
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Protect,
    Unprotect,
}

fn crypt(data: &[u8], direction: Direction) -> Result<Vec<u8>, SecretError> {
    let failed = |message: &str| SecretError {
        message: message.to_owned(),
    };
    let blob = |bytes: &[u8]| {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(bytes.len()).map_err(|_| failed("the secret is too long"))?,
            // Windows only reads the input and the entropy.
            pbData: bytes.as_ptr().cast_mut(),
        })
    };
    let (input, entropy) = (blob(data)?, blob(ENTROPY)?);
    let mut output = CRYPT_INTEGER_BLOB::default();
    // UI_FORBIDDEN and the current user's key, as .NET's ProtectedData with DataProtectionScope.CurrentUser.
    // SAFETY: `input` and `entropy` point at `data` and `ENTROPY`, which outlive the call, with their lengths;
    // `output` is a valid place for Windows to write.
    let done = unsafe {
        match direction {
            Direction::Protect => CryptProtectData(
                &input,
                PCWSTR::null(),
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
            Direction::Unprotect => CryptUnprotectData(
                &input,
                None,
                Some(&entropy),
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            ),
        }
    };
    done.map_err(|e| SecretError {
        message: e.message(),
    })?;

    // As .NET's ProtectedData, which treats no output as out of memory.
    if output.pbData.is_null() {
        return Err(failed("Windows returned nothing"));
    }
    // SAFETY: on success Windows has allocated `cbData` bytes at `pbData` (not null, checked above) with LocalAlloc;
    // they are copied out, a decrypted secret is wiped as .NET wipes it, and the block is freed once and not used again.
    let bytes = unsafe {
        let length = output.cbData as usize;
        let bytes = std::slice::from_raw_parts(output.pbData, length).to_vec();
        if matches!(direction, Direction::Unprotect) {
            std::ptr::write_bytes(output.pbData, 0, length);
        }
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        bytes
    };
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_comes_back_as_it_was_saved() {
        let protector = DpapiSecretProtector;
        let saved = protector.protect("refresh-token-é").unwrap();
        assert_ne!(saved, b"refresh-token-\xc3\xa9");
        assert_eq!(protector.unprotect(&saved).unwrap(), "refresh-token-é");
        let empty = protector.protect("").unwrap();
        assert_eq!(protector.unprotect(&empty).unwrap(), "");
    }

    #[test]
    fn a_damaged_secret_is_an_error() {
        let protector = DpapiSecretProtector;
        let mut saved = protector.protect("refresh-token").unwrap();
        let last = saved.len() - 1;
        saved[last] ^= 0xff;
        assert!(protector.unprotect(&saved).is_err());
        assert!(protector.unprotect(b"not a protected secret").is_err());
    }
}

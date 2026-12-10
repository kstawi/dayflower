// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Builds in Dayflower's Google OAuth client from where the C# build reads it: `google-oauth.local.props` at the
//! repository's root (local builds; Git ignores it), which wins as an MSBuild property does, or else the
//! `GoogleOAuthClientId` and `GoogleOAuthClientSecret` environment variables (release builds). Without either the
//! app builds but can't sign in. The values never enter the repository and aren't printed.

use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let root = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap_or_default()).join("../..");
    let props = root.join("google-oauth.local.props");
    println!("cargo:rerun-if-changed={}", props.display());
    println!("cargo:rerun-if-env-changed=GoogleOAuthClientId");
    println!("cargo:rerun-if-env-changed=GoogleOAuthClientSecret");

    let local = fs::read_to_string(&props).unwrap_or_default();
    for (property, key) in [
        ("GoogleOAuthClientId", "DAYFLOWER_GOOGLE_CLIENT_ID"),
        ("GoogleOAuthClientSecret", "DAYFLOWER_GOOGLE_CLIENT_SECRET"),
    ] {
        let value = element(&local, property)
            .or_else(|| env::var(property).ok())
            .unwrap_or_default();
        println!("cargo:rustc-env={key}={}", value.trim());
    }
}

/// The text of the first `<name>...</name>` in an MSBuild file.
fn element(xml: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = xml.find(&open)? + open.len();
    let end = start + xml[start..].find(&format!("</{name}>"))?;
    Some(xml[start..end].to_owned())
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! How this copy of Dayflower is installed, as the C# app's `AppIdentity` finds it: by Dayflower's installer
//! (Velopack), or not at all (a development build). The MSIX package isn't ported (decided 2026-12-10).

use std::path::Path;
use std::sync::OnceLock;

use velopack::locator::{LocationContext, VelopackLocator, auto_locate_app_manifest};

/// The name of the real thing's data folder and start-up entry, and of a development build's.
pub const DEFAULT_NAME: &str = "Dayflower";

/// What the installer says about this copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// The installer's app ID ("Dayflower", or a test install's own, such as "DayflowerTest").
    pub app_id: String,
    /// Windows' app ID for the Start menu shortcut, the taskbar and notifications (`velopack.<app ID>`).
    pub app_user_model_id: String,
}

/// The installer's app ID and Windows' app ID when the installer put this copy here, found once (C#'s
/// `InstalledAppId`); `None` for a development build.
pub fn installed() -> Option<&'static Installed> {
    static INSTALLED: OnceLock<Option<Installed>> = OnceLock::new();
    INSTALLED.get_or_init(find_installed).as_ref()
}

/// The name of this copy's data folder and start-up entry: the installer's app ID ("Dayflower" for the real thing),
/// so a test install under another ID never touches the real data. Development builds use "Dayflower" too, and so
/// share data with an installed copy.
pub fn name() -> &'static str {
    installed().map_or(DEFAULT_NAME, |installed| installed.app_id.as_str())
}

/// Finds the installer's app ID afresh (C#'s `FindInstalledAppId`), or `None` when the installer didn't put this
/// copy here.
pub fn find_installed() -> Option<Installed> {
    from_locator(auto_locate_app_manifest(LocationContext::FromCurrentExe).ok()?)
}

/// As [`find_installed`], for the program at `exe`.
pub fn find_installed_for(exe: &Path) -> Option<Installed> {
    from_locator(
        auto_locate_app_manifest(LocationContext::FromSpecifiedAppExecutable(
            exe.to_path_buf(),
        ))
        .ok()?,
    )
}

/// Only an ID that is safe as a folder name counts, since the uninstaller deletes the data folder named after it.
fn from_locator(locator: VelopackLocator) -> Option<Installed> {
    let app_id = locator.get_manifest_id();
    usable(&app_id).then(|| Installed {
        app_user_model_id: locator.get_app_user_model_id(),
        app_id,
    })
}

/// ASCII letters and digits, `.`, `-` and `_`, as C# allows. (`.` and `..` pass too, as in C#; the installer's own
/// rules for IDs come first.)
fn usable(app_id: &str) -> bool {
    !app_id.is_empty()
        && app_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A made-up installed copy, as the installer lays it out: `<root>\Update.exe` and `<root>\current\sq.version`
    /// beside `<root>\current\Dayflower.exe`. Deleted when dropped.
    pub(crate) struct FakeInstall {
        pub root: PathBuf,
    }

    impl FakeInstall {
        pub(crate) fn new(app_id: &str, version: &str) -> Self {
            let root = std::env::temp_dir().join(format!(
                "dayflower-install-{:?}",
                windows::core::GUID::new().unwrap()
            ));
            std::fs::create_dir_all(root.join("current")).unwrap();
            std::fs::create_dir_all(root.join("packages")).unwrap();
            std::fs::write(root.join("Update.exe"), b"").unwrap();
            std::fs::write(
                root.join("current").join("sq.version"),
                format!(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<package \
                     xmlns=\"http://schemas.microsoft.com/packaging/2010/07/nuspec.xsd\"><metadata><id>{app_id}</id>\
                     <title>Dayflower</title><version>{version}</version><channel>win-x64</channel>\
                     <mainExe>Dayflower.exe</mainExe></metadata></package>"
                ),
            )
            .unwrap();
            Self { root }
        }

        pub(crate) fn exe(&self) -> PathBuf {
            self.root.join("current").join("Dayflower.exe")
        }
    }

    impl Drop for FakeInstall {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn an_installed_copy_is_known_by_the_installers_app_id() {
        let install = FakeInstall::new("DayflowerTest", "0.7.0");
        assert_eq!(
            find_installed_for(&install.exe()),
            Some(Installed {
                app_id: "DayflowerTest".to_owned(),
                app_user_model_id: "velopack.DayflowerTest".to_owned(),
            })
        );
    }

    #[test]
    fn an_app_id_unsafe_as_a_folder_name_doesnt_count() {
        let install = FakeInstall::new(r"Day\flower", "0.7.0");
        assert_eq!(find_installed_for(&install.exe()), None);
        for id in ["Dayflower", "DayflowerTest", "a.b-c_d", "..", "0"] {
            assert!(usable(id), "{id}");
        }
        for id in ["", "Dayflöwer", "a b", "a/b", r"a\b", "a:b", "*"] {
            assert!(!usable(id), "{id}");
        }
    }

    #[test]
    fn a_development_build_isnt_installed() {
        assert_eq!(find_installed(), None, "the test program isn't installed");
        assert_eq!(installed(), None);
        assert_eq!(name(), "Dayflower");
        assert_eq!(
            find_installed_for(Path::new(r"C:\Nowhere\Dayflower.exe")),
            None
        );
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Keeps an installed Dayflower up to date from GitHub Releases, as the C# app's `UpdateService` does: it checks a
//! minute after start and every six hours (the app's timers, [`FIRST_CHECK`] and [`INTERVAL`]), and downloads in the
//! background. Dayflower rarely closes, so a downloaded update is applied the next time it starts (usually at
//! sign-in), when it's quit, or at once from Settings. Velopack does the steps; the downloads go through WinHTTP
//! (decided 2026-12-11).

mod github;

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use velopack::sources::{FileSource, HttpSource, UpdateSource};
use velopack::{UpdateCheck, UpdateManager, VelopackAsset};

use crate::app_identity;
use crate::startup::BACKGROUND_ARGUMENT;

/// Where updates come from.
pub const REPOSITORY: &str = "https://github.com/kstawi/dayflower";

/// A folder or web address to take updates from instead of GitHub, for testing updates locally.
pub const SOURCE_OVERRIDE: &str = "DAYFLOWER_UPDATE_SOURCE";

/// When the app checks first, after it starts.
pub const FIRST_CHECK: Duration = Duration::from_secs(60);

/// How often the app checks after that.
pub const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// Where an installed Dayflower stands with updates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateStatus {
    /// A development build: updates come some other way.
    NotAvailable,
    UpToDate,
    Checking,
    Downloading,
    /// Downloaded; applied the next time Dayflower starts, or at once with [`Updates::restart_to_update`].
    Ready,
    Failed,
}

/// An installed Dayflower's updates.
pub struct Updates {
    manager: Option<UpdateManager>,
    state: Mutex<State>,
    changed: Box<dyn Fn() + Send + Sync>,
}

struct State {
    status: UpdateStatus,
    ready: Option<VelopackAsset>,
    last_checked: Option<SystemTime>,
}

impl Updates {
    /// The updates of this copy; `changed` is called (on the thread that changed it) whenever the status or the
    /// version ready changes.
    pub fn new(changed: impl Fn() + Send + Sync + 'static) -> Self {
        Self::with_manager(create_manager(), changed)
    }

    fn with_manager(
        manager: Option<UpdateManager>,
        changed: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let ready = manager
            .as_ref()
            .and_then(UpdateManager::get_update_pending_restart);
        let status = match (&manager, &ready) {
            (None, _) => UpdateStatus::NotAvailable,
            (Some(_), None) => UpdateStatus::UpToDate,
            (Some(_), Some(_)) => UpdateStatus::Ready,
        };
        Self {
            manager,
            state: Mutex::new(State {
                status,
                ready,
                last_checked: None,
            }),
            changed: Box::new(changed),
        }
    }

    pub fn status(&self) -> UpdateStatus {
        self.state().status
    }

    /// The version that's downloaded and ready, if any.
    pub fn ready_version(&self) -> Option<String> {
        self.state()
            .ready
            .as_ref()
            .map(|asset| asset.Version.clone())
    }

    pub fn last_checked(&self) -> Option<SystemTime> {
        self.state().last_checked
    }

    /// Checks for an update now and downloads it: C#'s `CheckAsync`. It waits for the network, so the app calls it
    /// off its window's thread. A check while one runs does nothing.
    pub fn check(&self) {
        let Some(manager) = &self.manager else {
            return;
        };
        {
            let mut state = self.state();
            if matches!(
                state.status,
                UpdateStatus::Checking | UpdateStatus::Downloading
            ) {
                return;
            }
            state.status = UpdateStatus::Checking;
        }
        (self.changed)();
        let found = manager.check_for_updates();
        if found.is_ok() {
            // As in C#, only a check that got an answer counts.
            self.state().last_checked = Some(SystemTime::now());
        }
        let outcome = found.and_then(|check| match check {
            UpdateCheck::UpdateAvailable(update) => {
                self.set(UpdateStatus::Downloading, None);
                manager.download_updates(&update, None)?;
                Ok(Some(update.TargetFullRelease))
            }
            UpdateCheck::NoUpdateAvailable | UpdateCheck::RemoteIsEmpty => Ok(None),
        });
        match outcome {
            Ok(Some(downloaded)) => self.set(UpdateStatus::Ready, Some(downloaded)),
            Ok(None) => self.settle(UpdateStatus::UpToDate),
            Err(_) => self.settle(UpdateStatus::Failed),
        }
    }

    /// Closes Dayflower, applies the downloaded update and starts the new version. Returns only when it couldn't.
    ///
    /// # Errors
    ///
    /// Velopack's reason the update couldn't be applied.
    pub fn restart_to_update(&self) -> Result<(), velopack::Error> {
        match (&self.manager, self.state().ready.clone()) {
            (Some(manager), Some(ready)) => manager.apply_updates_and_restart(&ready),
            _ => Ok(()),
        }
    }

    /// On Quit: has a downloaded update applied once Dayflower has exited, without starting it again.
    ///
    /// # Errors
    ///
    /// Velopack's reason the installer couldn't be started.
    pub fn apply_after_exit(&self) -> Result<(), velopack::Error> {
        match (&self.manager, self.state().ready.clone()) {
            (Some(manager), Some(ready)) => {
                manager.wait_exit_then_apply_updates(&ready, true, false, Vec::<String>::new())
            }
            _ => Ok(()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self, status: UpdateStatus, ready: Option<VelopackAsset>) {
        {
            let mut state = self.state();
            state.status = status;
            if ready.is_some() {
                state.ready = ready;
            }
        }
        (self.changed)();
    }

    /// `status`, unless an update is already downloaded: then it stays Ready.
    fn settle(&self, status: UpdateStatus) {
        let status = if self.state().ready.is_some() {
            UpdateStatus::Ready
        } else {
            status
        };
        self.set(status, None);
    }
}

/// Applies an update downloaded earlier and starts the new version, hidden again if this start was (at sign-in):
/// C#'s `ApplyPendingUpdate`, called at start-up before anything else. Returns `false`, and Dayflower starts as
/// usual, when there's nothing to apply or it can't be applied (it's tried again next time); otherwise the process
/// ends inside.
pub fn apply_pending_update(background: bool) -> bool {
    let Some(manager) = create_manager() else {
        return false;
    };
    let Some(pending) = manager.get_update_pending_restart() else {
        return false;
    };
    let arguments: &[&str] = if background {
        &[BACKGROUND_ARGUMENT]
    } else {
        &[]
    };
    manager
        .apply_updates_and_restart_with_args(&pending, arguments)
        .is_ok()
}

/// The update manager for an installed copy, or `None` for a development build.
fn create_manager() -> Option<UpdateManager> {
    app_identity::installed()?;
    UpdateManager::new_boxed(
        source(std::env::var(SOURCE_OVERRIDE).ok().as_deref()),
        None,
        None,
    )
    .ok()
}

/// Where updates come from: the override's web address or folder (Velopack's own sources, as C#'s
/// `CreateSimpleSource` picks them), else GitHub through WinHTTP.
fn source(override_source: Option<&str>) -> Box<dyn UpdateSource> {
    match override_source.filter(|s| !s.is_empty()) {
        Some(web) if is_web_address(web) => Box::new(HttpSource::new(web)),
        Some(folder) => Box::new(FileSource::new(folder)),
        None => Box::new(github::GithubOverWinHttp::new(REPOSITORY)),
    }
}

/// An absolute `http` or `https` address, as .NET's `Uri.TryCreate` and Velopack's `IsHttpUrl` see one.
fn is_web_address(source: &str) -> bool {
    let lower = source.trim().to_ascii_lowercase();
    lower.starts_with("http://") || lower.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_identity::tests::FakeInstall;
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::path::Path;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use velopack::locator::create_config_from_root_dir;

    /// A made-up package of `version`: a zip with its manifest, as Velopack reads one.
    fn package(path: &Path, version: &str) {
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        zip.start_file(
            "DayflowerTest.nuspec",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        write!(
            zip,
            "<?xml version=\"1.0\"?><package><metadata><id>DayflowerTest</id><version>{version}</version>\
             <mainExe>Dayflower.exe</mainExe><channel>win-x64</channel></metadata></package>"
        )
        .unwrap();
        zip.finish().unwrap();
    }

    /// A feed in `folder` offering `version`, whose package is there too.
    fn feed(folder: &Path, version: &str) {
        let name = format!("DayflowerTest-{version}-full.nupkg");
        package(&folder.join(&name), version);
        let bytes = std::fs::read(folder.join(&name)).unwrap();
        let sha256: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        std::fs::write(
            folder.join("releases.win-x64.json"),
            format!(
                r#"{{"Assets": [{{"PackageId": "DayflowerTest", "Version": "{version}", "Type": "Full",
                   "FileName": "{name}", "SHA1": "", "SHA256": "{sha256}", "Size": {}}}]}}"#,
                bytes.len()
            ),
        )
        .unwrap();
    }

    fn updates_from(install: &FakeInstall, folder: &Path) -> (Updates, Arc<AtomicUsize>) {
        let manager = UpdateManager::new(
            FileSource::new(folder),
            None,
            Some(create_config_from_root_dir(&install.root)),
        )
        .unwrap();
        let changes = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&changes);
        let updates = Updates::with_manager(Some(manager), move || {
            counter.fetch_add(1, Ordering::SeqCst);
        });
        (updates, changes)
    }

    #[test]
    fn a_development_build_has_no_updates() {
        let updates = Updates::new(|| {});
        assert_eq!(updates.status(), UpdateStatus::NotAvailable);
        updates.check();
        assert_eq!(
            (updates.status(), updates.last_checked()),
            (UpdateStatus::NotAvailable, None)
        );
        assert!(updates.restart_to_update().is_ok());
        assert!(updates.apply_after_exit().is_ok());
        assert!(!apply_pending_update(true));
    }

    #[test]
    fn a_newer_version_is_downloaded_and_ready() {
        let install = FakeInstall::new("DayflowerTest", "0.7.0");
        let folder = install.root.join("feed");
        std::fs::create_dir_all(&folder).unwrap();
        feed(&folder, "0.8.0");
        let (updates, changes) = updates_from(&install, &folder);
        assert_eq!(updates.status(), UpdateStatus::UpToDate);
        updates.check();
        assert_eq!(updates.status(), UpdateStatus::Ready);
        assert_eq!(updates.ready_version().as_deref(), Some("0.8.0"));
        assert!(updates.last_checked().is_some());
        // Checking, Downloading, Ready.
        assert_eq!(changes.load(Ordering::SeqCst), 3);
        assert!(
            install
                .root
                .join("packages")
                .join("DayflowerTest-0.8.0-full.nupkg")
                .exists()
        );

        // Next start: the download is pending, so it's Ready at once, and a later check keeps it Ready.
        let (again, _) = updates_from(&install, &folder);
        assert_eq!(again.status(), UpdateStatus::Ready);
        assert_eq!(again.ready_version().as_deref(), Some("0.8.0"));
        std::fs::remove_dir_all(&folder).unwrap();
        again.check();
        assert_eq!(
            again.status(),
            UpdateStatus::Ready,
            "a failed check keeps what's downloaded"
        );
    }

    #[test]
    fn up_to_date_and_failed() {
        let install = FakeInstall::new("DayflowerTest", "0.8.0");
        let folder = install.root.join("feed");
        std::fs::create_dir_all(&folder).unwrap();
        feed(&folder, "0.8.0");
        let (updates, _) = updates_from(&install, &folder);
        updates.check();
        assert_eq!(updates.status(), UpdateStatus::UpToDate);
        let checked = updates.last_checked();
        assert!(checked.is_some());
        std::fs::remove_dir_all(&folder).unwrap();
        updates.check();
        assert_eq!(updates.status(), UpdateStatus::Failed);
        assert_eq!(updates.ready_version(), None);
        assert_eq!(
            updates.last_checked(),
            checked,
            "a check that got no answer doesn't count"
        );
    }

    #[test]
    fn a_check_while_one_runs_does_nothing() {
        let install = FakeInstall::new("DayflowerTest", "0.7.0");
        let (updates, changes) = updates_from(&install, &install.root.join("nowhere"));
        updates.state().status = UpdateStatus::Downloading;
        updates.check();
        assert_eq!(
            (
                updates.status(),
                updates.last_checked(),
                changes.load(Ordering::SeqCst)
            ),
            (UpdateStatus::Downloading, None, 0)
        );
    }

    #[test]
    fn the_source_is_picked_as_csharp_picks_it() {
        assert!(is_web_address("https://example.com/releases"));
        assert!(is_web_address("HTTP://example.com"));
        assert!(!is_web_address(r"C:\releases"));
        assert!(!is_web_address(r"\\server\share"));
        assert!(!is_web_address("ftp://example.com"));
    }
}

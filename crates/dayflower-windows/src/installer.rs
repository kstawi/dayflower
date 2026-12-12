// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! What Dayflower's installer (Velopack) runs at install and uninstall, as the C# app's `InstallerSteps` does. Each
//! runs in a short-lived copy of Dayflower, started by the installer, that exits straight after; it may show no UI
//! and has 30 seconds. Deleting the first betas' Temp folder of icons isn't ported (decided 2026-12-10).

use std::path::Path;
use std::time::Duration;

use velopack::VelopackApp;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::core::PWSTR;

use crate::app_paths::{data_folder_for, same_path};
use crate::{app_identity, notifications, startup};

/// First thing in `main`, as the installer requires: when it starts Dayflower to run an install or uninstall step,
/// the step runs here and the process exits. Dayflower applies downloaded updates itself
/// ([`crate::updates::apply_pending_update`]), so that a start at sign-in stays hidden after an update.
pub fn run_hooks() {
    VelopackApp::build()
        .set_auto_apply_on_startup(false)
        .on_after_install_fast_callback(|_| after_install())
        .on_before_uninstall_fast_callback(|_| before_uninstall())
        .run();
}

/// Starts with Windows by default, as the MSIX package did.
fn after_install() {
    if let Some(installed) = app_identity::find_installed() {
        // Nothing more can be done in the installer's step when it fails; Settings can turn it on later.
        let _ = startup::add_run_entry(&installed.app_id);
    }
}

/// Leaves nothing behind, as removing the MSIX package did: the start-up entry, the notification registration, and
/// the data folder with the cache, settings and saved sign-ins. Without a usable app ID it deletes nothing. Each part
/// is tried even when one before it fails (in C#, a failure to remove the Run entry ends the step there).
fn before_uninstall() {
    let Some(installed) = app_identity::find_installed() else {
        return;
    };
    // Dayflower is usually running in the background, and the installer doesn't stop it: it would keep the cache
    // open and its own files in use, and both folders would stay behind.
    if let Ok(exe) = std::env::current_exe() {
        stop_other_copies(&exe);
    }
    let _ = startup::remove_run_entry(&installed.app_id);
    let _ = notifications::unregister_all(&installed.app_user_model_id);
    if let Ok(data) = data_folder_for(&installed.app_id) {
        delete_folder(&data, 5, Duration::from_millis(500));
    }
}

/// Deletes `folder`, trying up to `tries` times with `pause` between: a stopped copy's files take a moment to be
/// released. (C# retries only an `IOException`; any failure is retried here.)
fn delete_folder(folder: &Path, tries: u32, pause: Duration) {
    for _ in 0..tries {
        if !folder.exists() || std::fs::remove_dir_all(folder).is_ok() {
            return;
        }
        std::thread::sleep(pause);
    }
}

/// Ends every other running copy of `exe` (the same program as this step's), waiting up to 5 seconds for each, as
/// C#'s `Process.Kill` and `WaitForExit(5000)` do. A copy that's gone already, or isn't this user's to stop, is left.
fn stop_other_copies(exe: &Path) {
    let Some(name) = exe.file_name() else {
        return;
    };
    let name: Vec<u16> = name.to_string_lossy().encode_utf16().collect();
    let me = std::process::id();
    // SAFETY: a snapshot of the processes, closed below.
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return;
    };
    let mut entry = PROCESSENTRY32W {
        dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or_default(),
        ..Default::default()
    };
    // SAFETY: an open snapshot and an entry whose size is set, as the calls require.
    let mut next = unsafe { Process32FirstW(snapshot, &raw mut entry) };
    while next.is_ok() {
        let end = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let same_name = String::from_utf16_lossy(&entry.szExeFile[..end])
            .eq_ignore_ascii_case(&String::from_utf16_lossy(&name));
        if entry.th32ProcessID != me && same_name {
            stop_if_copy_of(entry.th32ProcessID, exe);
        }
        // SAFETY: as above.
        next = unsafe { Process32NextW(snapshot, &raw mut entry) };
    }
    // SAFETY: the snapshot opened above, closed once.
    let _ = unsafe { CloseHandle(snapshot) };
}

fn stop_if_copy_of(process_id: u32, exe: &Path) {
    let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;
    // SAFETY: a process ID from the snapshot; the handle is closed below.
    let Ok(process) = (unsafe { OpenProcess(access, false, process_id) }) else {
        return;
    };
    if image(process).is_some_and(|path| same_path(Path::new(&path), exe)) {
        // -1, as .NET's Kill ends a process.
        // SAFETY: an open handle with the right to end the process and wait for it.
        if unsafe { TerminateProcess(process, u32::MAX) }.is_ok() {
            // SAFETY: as above.
            let _ = unsafe { WaitForSingleObject(process, 5000) };
        }
    }
    // SAFETY: the handle opened above, closed once.
    let _ = unsafe { CloseHandle(process) };
}

/// The program a process runs, as its full path.
fn image(process: HANDLE) -> Option<String> {
    let mut path = vec![0u16; 32_768];
    let mut size = u32::try_from(path.len()).unwrap_or_default();
    // SAFETY: an open handle with query rights, and a buffer of `size` units that Windows writes at most.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &raw mut size,
        )
    }
    .ok()?;
    Some(String::from_utf16_lossy(&path[..size as usize]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempPath;
    use std::os::windows::fs::OpenOptionsExt;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    fn scratch_folder(tag: &str) -> TempPath {
        let folder = TempPath::new(tag, "");
        std::fs::create_dir_all(folder.join("logs")).unwrap();
        std::fs::write(folder.join("dayflower.db"), b"made up").unwrap();
        folder
    }

    #[test]
    fn a_data_folder_in_use_is_deleted_once_released() {
        let folder = scratch_folder("data");
        // Held without sharing, as a running copy holds its cache, for a while.
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(folder.join("dayflower.db"))
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(held);
        });
        let start = Instant::now();
        delete_folder(&folder, 5, Duration::from_millis(200));
        release.join().unwrap();
        assert!(!folder.exists());
        assert!(
            start.elapsed() >= Duration::from_millis(200),
            "it had to try again"
        );
    }

    #[test]
    fn a_data_folder_still_in_use_after_every_try_stays() {
        let folder = scratch_folder("kept");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(folder.join("dayflower.db"))
            .unwrap();
        let start = Instant::now();
        delete_folder(&folder, 3, Duration::from_millis(10));
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "it gives up after its tries"
        );
        assert!(folder.join("dayflower.db").exists());
        drop(held);
        delete_folder(&folder, 1, Duration::ZERO);
        assert!(!folder.exists());
    }

    /// Run as another copy of a program by the test below; it waits to be stopped.
    #[test]
    #[ignore = "run by other_copies_of_the_program_are_stopped, as the copy it stops"]
    fn waiting_copy() {
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn other_copies_of_the_program_are_stopped() {
        // A copy of this test program under another path, so no other test's process is ever touched.
        let folder = scratch_folder("copies");
        let exe = folder.join("dayflower-copies.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let mut copy = Command::new(&exe)
            .args([
                "--exact",
                "installer::tests::waiting_copy",
                "--ignored",
                "--quiet",
            ])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(copy.try_wait().unwrap().is_none(), "the copy is running");
        let start = Instant::now();
        stop_other_copies(&exe);
        let status = copy.wait().unwrap();
        assert!(start.elapsed() < Duration::from_secs(30));
        assert_eq!(status.code(), Some(-1), "ended as .NET's Kill ends it");
        // A program nobody runs: nothing to stop.
        stop_other_copies(&folder.join("nobody.exe"));
        drop(folder);
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

//! Development aid for the local cache, the port of `tools/Dayflower.DevTool`. It never prints event titles,
//! descriptions or guests, and prints what the C# tool prints, line for line, so the two can be diffed.
//!
//! ```text
//! dayflower-dev stats  [--data <folder>]               what's in the cache
//! dayflower-dev sync   [--data <folder>]               run one sync, as the app does
//! dayflower-dev audit  [--data <folder>] [--from yyyy-MM-dd] [--days 120]
//!                                                      compare repeating events with Google's own expansion
//! dayflower-dev recent [--data <folder>] [--count 5]   the most recently changed events (times and IDs only)
//! dayflower-dev compare [--data <folder>] [--from yyyy-MM-dd] [--days 42]
//!                                                      what the views show vs Google's expanded list, per calendar
//! dayflower-dev meetings [--data <folder>] [--from yyyy-MM-dd] [--days 60]
//!                                                      which events get a Join button, and which might miss one
//! dayflower-dev edit-test [--data <folder>] [--account <email>]
//!                                                      every kind of change, on throwaway events, checked at Google
//! ```
//!
//! `--data` defaults to the installed app's folder. `record-corpus` stays in the C# tool: it records what the C#
//! code does.

/// `println!` with Windows' line ending, as .NET's `Console.WriteLine` ends a line.
#[cfg(windows)]
macro_rules! say {
    () => {
        print!("\r\n")
    };
    ($($arg:tt)*) => {
        print!("{}\r\n", format_args!($($arg)*))
    };
}

/// `eprintln!` with Windows' line ending, as .NET's `Console.Error.WriteLine`.
#[cfg(windows)]
macro_rules! say_error {
    ($($arg:tt)*) => {
        eprint!("{}\r\n", format_args!($($arg)*))
    };
}

#[cfg_attr(not(windows), allow(dead_code))]
mod check;
#[cfg(windows)]
mod commands;
#[cfg(windows)]
mod edit_test;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    commands::main()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!(
        "dayflower-dev runs on Windows: it reads the app's saved sign-ins with Windows' DPAPI."
    );
    std::process::ExitCode::from(1)
}

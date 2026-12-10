# Porting notes: `dayflower-dev`

The Rust port of `tools/Dayflower.DevTool` (step 5 of `docs/RUST-PORT.md`): the development aid for the local cache.
The unit of parity is the tool's output: the same commands, options and exit codes, and the same text, line for line,
so the two tools can be diffed over the same cache. Like the C# tool, it never prints event titles, descriptions or
guests.

## Items

| C# (`Program.cs`) | Rust | Notes |
|---|---|---|
| Top-level statements: the command, `--data`, opening the cache, `Cache:` | `commands::main`, `run`, `option`, `find_app_data_folder` | The command is the first argument not starting with `--`, as in C#; `--data` defaults to `%AppData%\Dayflower`, else the MSIX package's `LocalState`. |
| `StatsAsync` | `Tool::stats` | The same SQL, padded as .NET pads (UTF-16 units). A calendar with no cached events stops the tool, as C#'s `GetInt32` on the `NULL` sum does. |
| `SyncAsync` | `Tool::sync` | `SyncEngine` with the Google provider and DPAPI. |
| `AuditAsync` | `Tool::audit` | `check::Window`, `check::same`; a key twice stops the tool, as `ToDictionary` throws. |
| `CompareAsync`, `InstanceId` | `Tool::compare`, `check::instance_id` | |
| `MeetingsAsync` | `Tool::meetings`, `check::mentions_meeting`, `check::link_hosts` | `dayflower_core::meetings::find` and `dayflower_core::text::html_decode`; services in the order met, then by count, as LINQ's stable `OrderByDescending`. |
| `EditTestAsync` | `edit_test::run` | Every step, check and message in C#'s order; a failure in the steps is a `FAIL` line, and the clean-up always runs. |
| `Recent` | `Tool::recent` | |
| `record-corpus` | not ported | It records what the C# code does, so it stays in the C# tool; the Rust tool says so and exits 1. |
| An exception C# doesn't catch | `Failure` | Named after the exception C# throws there, on stderr; the tool exits with .NET's code for an unhandled exception (0xE0434352). |
| `Console.WriteLine` | `say!`, `say_error!` | Windows' line ending, as .NET writes it. |
| `ToLocalTime()`, `TimeZoneInfo.Local` | `jiff::tz::TimeZone::system()` | The PC's zone; `edit-test` names it by its IANA name, as .NET converts Windows' name. |

## Tests

The C# tool has no tests. The Rust tool's evidence is its output diffed against the C# tool's over the owner's real
calendar (below); the parts that need no cache or network have table tests on made-up events (`check.rs`,
`commands.rs`): the check window and its edges, a series' occurrence names (split series, all-day), meeting hints,
link hosts with entities, UTF-16 padding, options, access levels, cached days and the exit code. They were seen
failing on 14 breaks of those parts.

## Decided differences

- 2026-12-10: the Rust tool always writes UTF-8; the C# tool writes the console's code page, losing letters it lacks.
- 2026-12-10: the time a sync took is printed with a point (`3.0 s`); the C# tool uses the PC's decimal separator.

Also differing, by earlier decisions: the text of an error .NET makes itself (a failed request, a refused proxy
tunnel), and of a failure C# doesn't catch (.NET adds the namespace and a stack trace); the exit code is the same.
The headers the tool's requests carry differ as the Google crate's do.

## Quirks kept

- `--data` must follow the command: an option before it is taken for the command, as in C#.
- `stats` stops on a calendar with no cached events (see above).
- `meetings` looks at every account, `audit` and `compare` only at those signed in.

## Follow-ups

- C# orders the keys and IDs of differing occurrences with the PC's culture, Rust ordinally; only the order of
  lines for differences could differ, and the run below had none.
- A calendar with no cached events stops `stats` in both tools (read from the code; the owner's cache had none);
  worth fixing after the port, in both or neither.

## Verification

Run on 2026-12-10, Windows x64, as the owner decided the same day (section 8 of the plan): both tools built with
Dayflower's real OAuth client in a separate copy of the code, run on copies of the app's cache, and every output
kept on the owner's PC. The counts went to the owner only.

- `stats`, `recent` and `meetings`, which read only the cache: identical byte for byte, exit codes included.
- `compare` and `audit`, which ask Google: identical, and a second C# run identical too.
- `sync` on identical copies: the same report, and the two caches identical row by row (sync tokens, sync times and
  the encrypted sign-ins left out); again after clearing every sync token, so both downloaded everything.
- `compare` through a local proxy asking for a password, via `HTTPS_PROXY`: identical to the direct run in both
  tools; without the password, both stop on the proxy's 407 with the same exit code.
- `edit-test` on the owner's personal Google account: every check passed in both, the outputs identical apart from
  the throwaway events' IDs, and no test events left.
- `cargo test -p dayflower-dev --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`.

This was the Rust Google crate's first run against Google itself and through a real proxy tunnel.

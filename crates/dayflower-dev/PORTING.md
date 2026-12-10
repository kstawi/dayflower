# Porting notes: `dayflower-dev`

The Rust port of `tools/Dayflower.DevTool` (step 5 of `docs/RUST-PORT.md`): the development aid for the local cache.
The unit of parity is the tool's output: the same commands, options and exit codes, and the same text, line for line,
so the two tools can be diffed over the same cache. Like the C# tool, it never prints event titles, descriptions or
guests.

## Items

| C# (`Program.cs`) | Rust | Notes |
|---|---|---|
| Top-level statements: the command, `--data`, opening the cache, `Cache:` | `commands::main`, `run`, `option`, `combine`, `find_app_data_folder` | The command is the first argument not starting with `--`, as in C#; `--data` defaults to `%AppData%\Dayflower`, else the MSIX package's `LocalState`; the cache's path is joined as `Path.Combine` joins it (`C:` gives `C:\dayflower.db`). Arguments that aren't Unicode are read as .NET reads them, and `TZ` is ignored, as .NET ignores it on Windows. |
| `int.Parse`, `DateTime.ParseExact("yyyy-MM-dd")`, `AddDays` | `parse_number`, `check::Window::new` | Only tabs, line breaks and spaces around a number, one written wrong as `FormatException` before one too large as `OverflowException`; a day of exactly that shape from the year 1; a range before the year 1 as `ArgumentOutOfRangeException`, with the inner part only for `audit` and `compare`, as in C#; and, as C#'s store widens a range by 28 hours before reading it, a range starting on 1 or 2 January of the year 1 too, where each command reads the cache. A range past late on 30 December 9999 is refused too, where Rust's dates end (decided 2026-12-07); .NET's go a day further. |
| `GoogleCalendarProvider.Connect` without an OAuth client | `Tool::connect`, `Tool::stop_where_csharp_sync_connects` | C# throws outside any `try`, so the tool stops: in `audit`, `compare` and `edit-test` after the saved sign-in is decrypted, and in `sync` at the first signed-in account the engine reaches. |
| `StatsAsync` | `Tool::stats` | The same SQL, padded as .NET pads (UTF-16 units). A calendar with no cached events stops the tool, as C#'s `GetInt32` on the `NULL` sum does. |
| `SyncAsync` | `Tool::sync` | `SyncEngine` with the Google provider and DPAPI. |
| `AuditAsync` | `Tool::audit` | `check::Window`, `check::same`; a key twice stops the tool, as `ToDictionary` throws. |
| `CompareAsync`, `InstanceId` | `Tool::compare`, `check::instance_id` | |
| `MeetingsAsync` | `Tool::meetings`, `check::mentions_meeting`, `check::link_hosts` | `dayflower_core::meetings::find` and `dayflower_core::text::html_decode`; services in the order met, then by count, as LINQ's stable `OrderByDescending`. |
| `EditTestAsync` | `edit_test::run` | Every step, check and message in C#'s order; a failure in the steps is a `FAIL` line, and the clean-up always runs. |
| `Recent` | `Tool::recent` | |
| `record-corpus` | not ported | It records what the C# code does, so it stays in the C# tool; the Rust tool says so and exits 1. |
| An exception C# doesn't catch | `Failure` | Named after the exception C# throws there, on stderr; the tool exits with .NET's code for an unhandled exception (0xE0434352). |
| `Console.WriteLine` | `say!`, `say_error!`, `write_line` | Windows' line ending, as .NET writes it; a reader that has gone away (a closed pipe) doesn't stop the tool, as it doesn't stop .NET, so `edit-test` still cleans up. |
| LINQ's `Order()` on keys and IDs | `check::dotnet_order` | The PC's culture-aware order (ICU's root order for ASCII): punctuation and symbols, digits, then letters ignoring case, lower case first on a tie. Measured on .NET 10 for every printable ASCII character and 3,000 random ID-like strings, all in the same place. |
| `ToLocalTime()`, `TimeZoneInfo.Local` | `jiff::tz::TimeZone::system()` | The PC's zone; `edit-test` names it by its IANA name, as .NET converts Windows' name. |

## Tests

The C# tool has no tests. The Rust tool's evidence is its output diffed against the C# tool's over the owner's real
calendar (below); the parts that need no cache or network have table tests on made-up events (`check.rs`,
`commands.rs`): the check window and its edges, a series' occurrence names (split series, all-day), meeting hints,
link hosts with entities, UTF-16 padding, .NET's sort order, options, numbers, days and ranges as .NET reads them,
paths joined as `Path.Combine` joins them, a closed reader, error names, access levels, cached days and the exit code;
and a build without the OAuth client, against a made-up cache in the temporary folder. They were seen failing on 34
breaks of those parts. Where `audit` and `compare` call the sort is checked by the live
run on an altered cache below, not by a unit test.

## Decided differences

- 2026-12-10: the Rust tool always writes UTF-8; the C# tool writes the console's code page, losing letters it lacks.
- 2026-12-10: the time a sync took is printed with a point (`3.0 s`); the C# tool uses the PC's decimal separator.

Also differing, by earlier decisions: the text of an error .NET makes itself (a failed request, a refused proxy
tunnel), and of a failure C# doesn't catch (.NET adds the namespace and a stack trace); the exit code is the same.
The headers the tool's requests carry differ as the Google crate's do.

## Quirks kept

- In `edit-test`, a change list ending without an event fails at once, where C# fails where the event is first used
  (after a listing and its check); Google never answers that way.
- `sync`'s mirror of C#'s "no saved sign-in" branch can't be reached through the cache, whose sign-in column can't be
  empty; it's kept for an account removed during the sync.
- `--data` must follow the command: an option before it is taken for the command, as in C#.
- `stats` stops on a calendar with no cached events (see above).
- `meetings` looks at every account, `audit` and `compare` only at those signed in.

## Follow-ups

- For the app (step 6): in a build without the OAuth client, C#'s sync engine stops at `Connect`, where the Rust one
  goes on and each call fails; and jiff takes the PC's zone from `TZ` where .NET ignores it on Windows.
- `--data=<folder>`, or `--data` with nothing after it, falls back to the app's own cache in both tools, which `sync`
  then writes to; worth a guard after the port, in both or neither.
- A calendar with no cached events stops `stats` in both tools (seen on the altered cache below); worth fixing after
  the port, in both or neither.
- Not exercised by any run: the lines a failed sync prints (an account needing sign-in, offline, failed calendars),
  `audit`'s `skip` lines, `edit-test`'s Workspace steps (the account is a Gmail one), its `FAIL` lines and clean-up
  errors, and a calendar named beyond the Basic Multilingual Plane in `stats`. They were compared with `Program.cs`
  by reading.

## Verification

Run on 2026-12-10, Windows x64, as the owner decided the same day (section 8 of the plan): both tools built with
Dayflower's real OAuth client in a separate copy of the code, run on copies of the app's cache, and every output
kept on the owner's PC. The counts went to the owner only.

- `stats`, `recent` and `meetings`, which read only the cache: identical byte for byte, exit codes included, with
  the C# tool's console set to UTF-8 (see the decided differences).
- `compare` and `audit`, which ask Google: identical, and a second C# run identical too.
- `sync` on identical copies: the same report apart from the time it took, and the two caches identical row by row
  (sync tokens, sync times and the encrypted sign-ins left out); again after clearing every sync token, so both
  downloaded everything.
- `compare` through a local proxy asking for a password, via `HTTPS_PROXY`: identical to the direct run in both
  tools; without the password, both stop on the proxy's 407 with the same exit code.
- `edit-test` on the owner's personal Google account: every check passed in both, the outputs identical apart from
  the throwaway events' IDs, and no test events left.
- On a copy altered so that differences show (two events deleted, one event and one endless repeating event moved an
  hour, five clones under made-up IDs such as `_probe` and `Aprobe`, one with only "zoom" in its location, and a
  calendar emptied): `compare`, `audit` and `meetings` identical line for line, difference lines and their order
  included; `stats` identical up to the emptied calendar, where both stop with the same exit code.
- `cargo test -p dayflower-dev --locked`, `cargo clippy --workspace --all-targets --locked -- -D warnings`.

This was the Rust Google crate's first run against Google itself and through a real proxy tunnel.

The runs that ask Google (`compare`, `audit`, the syncs, the proxy and `edit-test`) used the tool before the two
reviews' fixes below; those fixes are covered by unit tests and breaks. `stats`, `recent` and `meetings` were run again
with the final code on a fresh copy: identical byte for byte.

An independent review the same day compared the paths no run reached with `Program.cs` by reading, and ran .NET and
Rust side by side on made-up input. It found two medium differences (writing to a closed pipe stopped the tool, and
`edit-test` before its clean-up; a build without the OAuth client went on where C# stops) and six low ones (`--from`,
`--days` and `--count` read more loosely, a bare drive in `--data`, `TZ`, the name of an OAuth error, a missing
summary in `edit-test`), each fixed, with a test that failed before the fix where one can be written. It found
nothing printing titles, descriptions or guests, and nothing writing to a cache other than the one `--data` names.
A second review confirmed those fixes and found two more small ones (a number written wrong and too large named as an
overflow; `meetings` refusing a range near the year 1 that it doesn't need the inner part of), both fixed with tests.
A third review confirmed the first and showed the second only half right: C#'s store widens the range by 28 hours, so
C# stops on a start of 1 or 2 January of the year 1 in all three commands that read the cache. That is mirrored where
they read it, with a test that failed before; there was no fourth review.

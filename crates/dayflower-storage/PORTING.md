# Porting notes: `Dayflower.Storage` to `dayflower-storage`

Step 3 of [docs/RUST-PORT.md](../../docs/RUST-PORT.md): the cache in a SQLite file and Windows' protection of saved
sign-ins. The parity contract (section 2 of the plan) asks that a cache the C# app wrote reads the same; the owner
decided on 2026-12-09 that the C# app needn't open a cache the Rust app wrote (section 8).

## Items

| C# (`src/Dayflower.Storage`) | Rust (`crates/dayflower-storage/src`) | Notes |
|---|---|---|
| `SqliteCalendarStore` | `SqliteCalendarStore` (`sqlite.rs`) | Every statement as C# runs it, the schema word for word (with the Windows line endings C#'s release builds stored), and the same value formats: Unix seconds rounded down, whole days widened by 14 hours, .NET's round-trip text for the sync time, the reminders' JSON as System.Text.Json writes and reads it (names matched exactly, others ignored, a missing number read as 0), the enums' numbers. Each call opens its own connection, set up as Microsoft.Data.Sqlite sets up C#'s (checked on 2026-12-09): foreign keys on, a locked file waited for 30 seconds, and transactions that take the write lock at once (`BEGIN IMMEDIATE`). Setting up a new file is retried for those 30 seconds too, as Microsoft.Data.Sqlite retries any busy answer and SQLite's own wait doesn't cover switching a new file to WAL; as each try can wait too, a file locked for good gives up after 30 to 60 seconds (about 40 measured). |
| `DpapiSecretProtector` | `DpapiSecretProtector` (`dpapi.rs`, Windows only) | `CryptProtectData` and `CryptUnprotectData` with the current user's key, the entropy `Dayflower sign-in` and `CRYPTPROTECT_UI_FORBIDDEN`, as .NET's `ProtectedData` calls them; no output is an error, and a decrypted secret is wiped before Windows' copy is freed, as .NET does. Bytes that aren't UTF-8 are replaced, as `Encoding.UTF8.GetString` does. |

The interfaces they implement are in `dayflower-core` (`storage::CalendarStore`, `security::SecretProtector`).

## Golden files

Recorded by `dayflower-dev record-corpus` (`tools/Dayflower.DevTool/CorpusStorage.cs`) from the real C# cache, with
made-up accounts, events and secret bytes.

| File | Recorded from | Cases | Rust test | Compared / different |
|---|---|---|---|---|
| `tests/corpus/storage.json` | `SqliteCalendarStore`: each case's operations on a new file, each result or exception, and after each change every row of every table with its SQLite type and `rowid`, the schema, `user_version` and the journal mode; then what the app reads back | 47 (241 steps), 3 of them twins | `tests/corpus_storage.rs` | 241 / 0 (7 decided); every case's last C# file, rebuilt from its rows, reads the same in Rust |

The rows' `rowid`s are compared too: SQLite returns the range, override and calendar-list queries, which have no
`ORDER BY`, in that order, so the Rust cache gives them in C#'s order.

## C# tests

`SqliteCalendarStoreTests`: all 13, ported one to one in `tests/sqlite_calendar_store.rs`.

Rust only: in `src/sqlite.rs`, seconds before 1970 rounded down, the round-trip time format, and the reminders' JSON;
in `src/dpapi.rs`, a secret round trip (an empty one too) and a damaged secret; in `tests/concurrency.rs`, a write
waiting for another connection's, copies of the app opening a new cache at once, and two threads writing at once.

## Decided differences

Each is dated in the plan's section 8 and written out in `DECIDED` in `tests/corpus_storage.rs`.

- 2026-12-08, the year-1 rule: a whole day on 1 January of the year 1 is saved, with its range 14 hours before the
  year 1, and an event query starting at the year 1 answers; C# throws (`EventTime.EarliestUtc`, or moving the
  window 28 hours back). Two cases, each checked against the same case 400 years later, its rows moved back.
- 2026-12-09: the event query takes moments, so ahead of UTC in the last hours of 9999 it answers where C#, adding
  its 28 hours on that clock, throws. One case, checked against the same moments asked in UTC.
- 2026-12-09: an account state, calendar access or reminder method the C# app never writes (a number only a later
  version could) makes reading the accounts or calendars fail; the file still opens, and C# keeps the unknown number.
  So does an empty reminder entry (`null`), which C# keeps and would fail on later. Four cases; Rust may fail only
  where C#'s answer holds such a value, with an error that names its kind.

A twin is used only where C# threw `ArgumentOutOfRangeException`, and only when its operation is the decided case's
(every date 400 years later, or the same moments).

A whole day on 31 December 9999 is saved with the same numbers as C# (its end, 14 hours on, is past jiff's last
moment but is only stored as a number), so it isn't a difference.

## Quirks kept

- The `provider` column is the account ID's part before `:`, not the account's provider ID.
- Saving an account that's already there keeps its provider and its place in the list.
- The range query counts an event ending exactly at its start, and changed occurrences originally scheduled from 28
  hours before its start to 28 hours after its end. Where `to` plus 28 hours is past the end of 9999, it fails, as C#
  throws.
- A removed event takes every event whose series is its ID with it, in a sync and in an edit's local changes.
- A cache with a later `user_version` is opened as it is.
- A secret for an account that isn't there is `None`.

## Follow-ups

- What the app shows when the cache can't be read (an unknown value, or a damaged file) is for the screens step, like
  open question 4 in the plan's section 6.
- A caller whose window ends at jiff's last moment gets an error from `events` (its end plus 28 hours is past 9999);
  the app's windows stop before that.
- The golden test can't tell a year-1 query that cuts its widened start at the year 1 from one that doesn't: no event
  C# can save ends before the year 1, so no recorded case can show the difference (found by the second review).
- The text of the cache's errors differs from C#'s (rusqlite's words, not Microsoft.Data.Sqlite's). It reaches only
  the log: the app shows "with problems, see the log" (section 2 allows log wording to differ).

## Verification

Run on 2026-12-09, Windows x64:

- `cargo test -p dayflower-storage --locked`: the golden test (241 steps, 0 different, 7 decided), the 13 ported
  tests, the 3 concurrency tests and the 5 unit tests pass. The golden test was seen failing on 31 breaks: the
  schema without Windows line endings, seconds rounded toward zero, the sync time with 6 digits, a space in the
  reminders' JSON, foreign keys off, no check of the range's end in 9999, whole days widened by 12 hours, the provider
  column holding the whole account ID; 17 statements no longer kept to their account or calendar (the full sync's
  delete, an event's and a calendar's removal, the overrides, `event`, hiding a calendar, the event sync tokens, and
  an account's state, sync time and removal); the last range end moved 100 ns either way or 3 hours back; an unknown
  reminder method named as a calendar access; an empty reminder entry skipped; and a missing reminder field refused.
  It also failed on a twin whose operation was 1 second off. The ported tests failed on a full sync that kept old
  events and on calendars listed without the primary first. The concurrency tests failed, three runs out of three,
  without the 30-second wait (and, holding the lock 6 seconds, with rusqlite's own 5), without the retry when setting
  up a new file, and with transactions that don't take the write lock at once.
- An independent review (2026-12-09) recorded 22 more cases from C# (extreme times, an empty payload, two accounts
  with the same IDs, long and non-ASCII text, duplicate IDs, a later version's new column, an empty secret and more)
  and read 56 real C#-written files, with and without C#'s WAL file: all the same in Rust but for the decided
  differences above. A second review the same day found ten more statements that could lose their account or
  calendar unnoticed, the 9999 bound not pinned, a lock test that couldn't tell 30 seconds from 5, and reminder JSON
  C# reads that Rust refused; each is fixed or decided above, and DPAPI blobs passed both ways with C# again.
- On this PC only, with scratch programs and made-up data, nothing committed: a cache the C# app's code wrote (an
  account with a DPAPI-protected sign-in, two calendars, four events with a series and a changed occurrence, a sync
  time) reads the same in Rust, line for line, sign-in included; and a sign-in the Rust protector saved opens in C#.
  The DPAPI blobs were deleted afterwards: they depend on this PC's key.

Not run here: the Linux job, which runs `cargo test -p dayflower-storage` from this step on (the DPAPI part is Windows
only).

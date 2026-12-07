# Porting notes: `Dayflower.Core` to `dayflower-core`

Step 2 of [docs/RUST-PORT.md](../../docs/RUST-PORT.md). This file is the ledger the reviewer checks the port against:
which C# items and tests have a Rust counterpart, which golden files check them, and every difference that was decided
rather than ported. The parity contract itself is section 2 of the plan; this file doesn't repeat it.

Status: the model and repeating events are ported. The other modules follow, each after its golden files.

## Items

| C# (`src/Dayflower.Core`) | Rust (`crates/dayflower-core/src`) | Notes |
|---|---|---|
| `Model/EventTime` | `model::EventTime` | An enum: `Day(Date)` or `At { moment, zone }`. `DateTimeOffset` becomes a jiff `ZonedDateTime` in a fixed offset; like `DateTimeOffset`, two moments are equal when they are the same instant. `EarliestUtc` and `LatestUtc` stop at the ends of jiff's range instead of throwing. |
| `Model/CalendarEvent` and its records and enums | `model::CalendarEvent` and the types beside it | `CalendarEvent::new` sets the C# defaults. `Updated` is a `Timestamp`. |
| `Model/Accounts` | `model::AccountRecord`, `CalendarRecord`, `AccountState`, `CalendarAccess` | `CalendarAccess` is ordered, as the C# enum's values are. `LastSyncedUtc` is a `Timestamp`. |
| `string.Equals(a, b, StringComparison.OrdinalIgnoreCase)` | `text::equals_ignoring_case` | The model uses it to compare an organiser's email with a calendar ID. |
| `Recurrence/RecurrenceExpander.Expand` | `recurrence::expand` | Returns an error instead of throwing. See "Repeating events" below. |
| `Recurrence/RecurrenceExpander.Overlaps` | `recurrence::overlaps` | |
| `Recurrence/OccurrenceResolver.Resolve` and `EventOccurrence` | `recurrence::resolve` and `EventOccurrence` | `skipped` gets the `RecurrenceError`; occurrences borrow their event. |

### Repeating events

Ical.Net expanded the rules in C#. In Rust, the rrule crate steps through the RRULE and EXRULE patterns, given only
wall-clock times written as UTC, and jiff turns those into instants in the series' zone. COUNT, UNTIL, EXDATE, RDATE
and EXRULE are applied to instants in `recurrence.rs`, so the two passes of a repeated autumn hour stay apart. A rule's
steps become instants in one of three ways, by its shape (the golden files show Ical.Net does each):

- daily and longer: a wall-clock time in the series' zone; a skipped one moves forward, a repeated one is its earlier
  pass;
- hourly and shorter with no BY part: real time, laid out in UTC;
- hourly and shorter with a BY part: every instant with that clock reading (BY parts are read in the series' zone).

## Golden files

Recorded by `dayflower-dev record-corpus` (run it from the repo root; `tools/Dayflower.DevTool/Corpus*.cs`) from the C#
code as built, with made-up events only. Recording twice gives the same files.

| File | Recorded from | Cases | Rust test | Compared / different |
|---|---|---|---|---|
| `tests/corpus/recurrence.json` | `RecurrenceExpander.Expand` | 79 | `tests/corpus_recurrence.rs` | 79 / 0 (7 decided, below) |
| `tests/corpus/resolve.json` | `OccurrenceResolver.Resolve` | 11 | `tests/corpus_resolve.rs` | 11 / 0 |
| `tests/corpus/casing.json` | `string.Equals(..., OrdinalIgnoreCase)` | 21 | `tests/corpus_casing.rs` | 21 / 0 |

Each file starts with the C# tests' own cases (names starting `test:`) and adds the risks listed in the plan's
section 4 for that module.

## C# tests

167 test cases in `Dayflower.Core.Tests`, by the C# test runner's count. Ported so far: 20, one Rust test each, with the
C# name in snake case.

| C# (`tests/Dayflower.Core.Tests`) | Rust (`crates/dayflower-core/tests`) |
|---|---|
| `RecurrenceExpanderTests`: all 8 | `recurrence_expander.rs` |
| `OccurrenceResolverTests`: all 6 | `occurrence_resolver.rs` |
| `EditingTests`: the 6 permission tests, from `Own_events_can_be_edited_with_write_access` to `Organiser_cant_respond_to_their_own_event` | `event_permissions.rs` |

Rust only: `time_range_edges.rs` (2 tests), for the end of jiff's range below.

## Decided differences

Each one is dated in the plan's section 8, and each recurrence case is written out by hand in `DECIDED` in
`tests/corpus_recurrence.rs`, which also fails if the C# output it was decided against changes.

- 2026-12-05: an occurrence that starts in the repeated hour of an autumn clock change ends its length after its start
  (C# ended it before its start). Three cases.
- 2026-12-07: an occurrence that runs across an autumn clock change keeps its full length (C# cut it to one hour). One
  case.
- 2026-12-07: a series repeating hourly or more often steps through every real hour, both passes of the repeated
  autumn hour included (C# lost the occurrences after it). Two cases.
- 2026-12-07: dates end where jiff's do, at 22:00 UTC on 30 December 9999, a day before .NET's. One case.

## Quirks kept

- A zoneless UNTIL is wall-clock time in the series' zone: in a repeated hour the earlier pass, in a skipped hour with
  the offset after the change. A zoneless EXDATE or RDATE time is UTC. On an all-day series only UNTIL's date counts,
  and that day is included.
- An unknown or missing time zone repeats in UTC and keeps its name on every occurrence.
- A first occurrence on a day the rule doesn't pick isn't shown or counted.
- An occurrence lasts as long as the series' first one, so occurrences keep their length across clock changes.
- A recurrence line other than RRULE, EXRULE, EXDATE and RDATE is ignored, and so is an EXDATE or RDATE value that
  can't be read. An EXDATE or RDATE in an unknown zone, or a rule with both COUNT and UNTIL, makes the series
  unreadable, so it is skipped and reported.
- With RDATE lines and no rule, the series' own start is an occurrence too.

## Follow-ups

- Shortcut: a rule repeating hourly or more often with a BY part and an INTERVAL above 1 steps a clock interval after a
  clock change, not a real one (plan, section 7).
- Shortcut: EXRULE starts are kept up to the end of the range with no cap, so a SECONDLY EXRULE over a long range is
  slow.
- `tests/corpus_recurrence.rs` takes about 9 seconds in a debug build, almost all of it the "every minute since years
  before the range" case.

## Verification

Run on 2026-12-07, Windows x64:

- The Windows job's commands from `.github/workflows/rust.yml`: `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` and the ARM64 build all pass. In `dayflower-core`, 25 tests
  pass (20 ported, 3 golden-file tests, 2 Rust only); the golden-file tests report the counts in the table above.
- Each golden-file test was seen failing on deliberate breaks. Recurrence: nine, of `recurrence.rs` and of the
  hand-written `DECIDED` lists, each caught by the cases it should be. Resolve: without the final sort, 4 of 11
  differ. Casing: without the rule that a non-ASCII letter never matches an ASCII one, 2 of 21 differ.
- `cargo deny check advisories`: ok.

Not run yet: the Linux job, which runs `cargo test -p dayflower-core` when this work reaches a pull request or the
`rust-port` branch. Not checked: what Google Calendar does with a first occurrence its rule doesn't pick; the corpus
only has the C# behaviour.

# Porting notes: `Dayflower.Core` to `dayflower-core`

Step 2 of [docs/RUST-PORT.md](../../docs/RUST-PORT.md). This file is the ledger the reviewer checks the port against:
which C# items and tests have a Rust counterpart, which golden files check them, and every difference that was decided
rather than ported. The parity contract itself is section 2 of the plan; this file doesn't repeat it.

Status: golden files are being recorded module by module; the Rust port follows each module's golden files.

## Golden files

Recorded by `dayflower-dev record-corpus` (run it from the repo root; `tools/Dayflower.DevTool/Corpus*.cs`) from the C#
code as built, with made-up events only. Recording twice gives the same files.

| File | Recorded from | Cases | Rust test | Compared / different |
|---|---|---|---|---|
| `tests/corpus/recurrence.json` | `RecurrenceExpander.Expand` | 67 | not yet committed | – |
| `tests/corpus/resolve.json` | `OccurrenceResolver.Resolve` | 11 | not yet committed | – |
| `tests/corpus/casing.json` | `string.Equals(..., OrdinalIgnoreCase)` | 21 | not yet committed | – |

Each file starts with the C# tests' own cases (names starting `test:`) and adds the risks listed in the plan's
section 4 for that module.

## C# tests

167 test cases in `Dayflower.Core.Tests`, by the C# test runner's count. Their Rust counterparts are listed here as each
module lands.

## Decided differences

Each one is dated in the plan's section 8.

- 2026-12-05: an occurrence of a repeating event that starts in the repeated hour of an autumn clock change ends its
  length after its start (C# ended it before its start).

# Porting notes: `Dayflower.Core` to `dayflower-core`

Step 2 of [docs/RUST-PORT.md](../../docs/RUST-PORT.md). This file is the ledger the reviewer checks the port against:
which C# items and tests have a Rust counterpart, which golden files check them, and every difference that was decided
rather than ported. The parity contract itself is section 2 of the plan; this file doesn't repeat it.

Status: all of `Dayflower.Core` is ported: the model, repeating events, calendar periods and headings, the display
maths, meeting links, editing, reminders, search and the sync engine, with the storage, security and provider
interfaces whole (steps 3 and 4 completed them; `crates/dayflower-storage/PORTING.md` has the cache and
`crates/dayflower-google/PORTING.md` Google).

## Items

| C# (`src/Dayflower.Core`) | Rust (`crates/dayflower-core/src`) | Notes |
|---|---|---|
| `Model/EventTime` | `model::EventTime` | An enum: `Day(Date)` or `At { moment, zone }`. `DateTimeOffset` becomes a jiff `ZonedDateTime` in a fixed offset; like `DateTimeOffset`, two moments are equal when they are the same instant. `EarliestUtc` and `LatestUtc` stop at the ends of jiff's range instead of throwing. |
| `Model/CalendarEvent` and its records and enums: `EventKey`, `EventStatus`, `EventKind`, `EventVisibility`, `Attendee`, `AttendeeResponse`, `EventPerson`, `Reminder`, `ReminderMethod`, `ReminderSettings`, `ConferenceInfo`, `ConferenceEntryPoint`, `AutoDeclineMode`, `WorkingLocationType`, `WorkspaceDetails` | `model::CalendarEvent` and the types of the same names beside it | `CalendarEvent::new` sets the C# defaults. `Updated` is a `Timestamp`. |
| `Model/Accounts` | `model::AccountRecord`, `CalendarRecord`, `AccountState`, `CalendarAccess` | `CalendarAccess` is ordered, as the C# enum's values are. `LastSyncedUtc` is a `Timestamp`. |
| `string.Equals(a, b, StringComparison.OrdinalIgnoreCase)` | `text::equals_ignoring_case` | The model uses it to compare an organiser's email with a calendar ID. |
| `string.ToUpperInvariant`, `ToLowerInvariant` | `text::to_upper_invariant`, `to_lower_invariant` | Rust's simple case mappings, with .NET's exceptions: "ı" keeps its case, Greek letters with iota subscript take one capital, and 150 letters only newer Unicode gives a case are left alone (the Unicode data .NET had when recording). |
| `WebUtility.HtmlDecode` (used by `Display/HtmlText` and meeting links) | `text::html_decode` | The 253 names .NET knows, copied from `html-decode.json` and checked against it by `text::tests::html_entities_are_the_names_dotnet_knows`; .NET's NUL and number-parsing quirks kept. |
| `Recurrence/RecurrenceExpander.Expand`, `SeriesOccurrence` | `recurrence::expand`, `SeriesOccurrence` | Returns an error instead of throwing, also where the search range runs past .NET's dates. Works in whole seconds, as C# writes the series for Ical.Net. See "Repeating events" below. |
| `Recurrence/RecurrenceExpander.Overlaps` | `recurrence::overlaps` | |
| `Recurrence/OccurrenceResolver.Resolve` and `EventOccurrence` | `recurrence::resolve` and `EventOccurrence` | `skipped` gets the `RecurrenceError`; occurrences borrow their event. |
| `Calendar/CalendarViewKind` | `calendar::CalendarViewKind` | |
| `Calendar/CalendarPeriod` | `calendar::CalendarPeriod` and `start_of_week` | Fields are read through methods. Panics past 31 December 9999, where C# throws. |
| `Calendar/PeriodTitleFormatter` | `calendar::PeriodTitleFormatter` | Takes `DateNames` and the regional short date pattern instead of two `CultureInfo`s. Returns an error where C# throws. See "Calendars and headings" below. |
| The parts of .NET's `ThaiBuddhistCalendar`, `PersianCalendar` and `UmAlQuraCalendar` the heading uses | `calendar::CalendarSystem::date` | Built from tables recorded out of .NET. |
| The parts of .NET's `JapaneseCalendar`, `TaiwanCalendar`, `KoreanCalendar`, `HijriCalendar` and `HebrewCalendar` the app writes dates with (step 6, decided 2026-12-11) | `calendar::CalendarSystem::{Japanese, Taiwan, Korean, Hijri, Hebrew}` and `date` | The Japanese eras and the Hijri adjustment are inputs, which .NET reads on Windows from ICU and from the user's `AddHijriDate` setting. As in .NET, a Japanese day and month need only the calendar's range (from 8 September 1868), and only the year needs an era that covers the day; a Hijri adjustment outside -2 to 2 counts as 0, as .NET's registry reader takes one. `calendar/hijri.rs` follows .NET's arithmetic step by step; `calendar/hebrew.rs` works Hebrew dates out with the calendar's own rules, checked against every day .NET writes. See "Calendars and headings" below. |
| .NET's custom date formatting (`DateOnly.ToString(pattern, culture)`) for the letters `d`, `M` and `y`, with its Hebrew, Japanese and Taiwan rules and its genitive rule (`IsUseGenitiveForm`) | `calendar::DateNames::format` (inside the crate) | Shared by the heading, the repeat description and `TimeText`, each with its C# patterns. .NET's quotes, escapes and time letters aren't read, so a user's own pattern can't be passed to it. |
| `App/Views/TimeText` (step 6): `Time`, `Hour`, `TimeRange`, `DayName`, `LongDate`, `ShortDate`, `When` | `display::time_text::TimeText` | Takes `DateNames` and the regional short date and time patterns instead of reading the PC's cultures, `today` instead of `DateTime.Today`, and `When` the item's `LocalSpan`. Returns an error where C# throws; `hour` panics past 23 on a 12-hour clock, where C# throws. |
| `Display/DuplicateMerger`, `MergedOccurrence` | `display::duplicate_merger` | Copies are sorted with their keys worked out once each, as C#'s `OrderBy` does. |
| `Display/HtmlText` | `display::html_text::to_plain_text` | .NET's regex patterns as they are. |
| `Display/LaneLayout`, `DaySpan`, `LanePlacement` | `display::lane_layout` | Indexes are `usize`. |
| `Display/LocalSpan` | `display::LocalSpan` | `of` returns `DayOutOfRange` where C# throws (an all-day event on 31 December 9999 with no day after it); `Overlaps(DateOnly, DateOnly)` is `overlaps_days`; before the year 1 it clamps as .NET does. |
| `Display/LocalDays` | `display::local_days::start_utc` | Never panics: a midnight still skipped an hour later starts when the clocks start again (Apia, 30 December 2011, in IANA's data), and days before the year 1 give .NET's first moment. |
| `Display/TimeGridLayout`, `TimeSlot`, `SlotPlacement` | `display::time_grid_layout` | `DEFAULT_MINIMUM_MINUTES` stands for C#'s default parameter; sorting and the maximum follow .NET's rules for NaN and -0. |
| `Display/WorldClock`, `WorldClockReading` | `display::world_clock` | |
| `Editing/EventEdit`, `GuestEdit`, `EditScope`, `EventTarget`, `Rsvp` | `editing::` the same names | `EventTarget` owns its event; `EventEdit::is_empty` compares with `Default`. |
| `Editing/RecurrenceRule`, `RepeatFrequency` | `editing::RecurrenceRule`, `RepeatFrequency`, `WeekOfMonth` | `interval` and `count` are `u32` and the week an enum (what the editor and `Parse` produce). `parse` returns `DuplicatePart`, `describe` `DateOutsideCalendar` and `to_rrule` `UnwritableUntil` (23:59:59 on the UNTIL day skipped, or past .NET's last date without a zone), each where C# throws. `describe` takes `DateNames`. Times past .NET's dates are clamped to them, as C# does. |
| `Editing/SeriesShift.Move` | `editing::series_shift::move_series` | Returns `OutOfRange` where C# throws, and past jiff's last instant (decided); panics only on a start and end of different kinds, a caller's mistake. |
| `Editing/SeriesSplit` | `editing::series_split::{end_before, continue_after, occurrences_before}` | `end_before` returns `OutOfRange`, `continue_after` `UnreadableCount` and `occurrences_before` `CountError`, each where C# throws. |
| `Meetings/MeetingProvider` | `meetings::MeetingProvider` | |
| `Meetings/MeetingLink` | `meetings::MeetingLink` | Its `Uri` is a `WebUri`: `as_str()` is .NET's `OriginalString`, the text the app opens (CsWinRT hands Windows `OriginalString`), and the other accessors are .NET's normalised parts; `Uri.ToString()` isn't ported. `JoinLabel` returns a `String`. `ForAccount` returns `Result<WebUri, InvalidUri>` where `UriBuilder` throws. |
| `Meetings/MeetingLinkDetector.Find`, `.Recognize` | `meetings::find`, `meetings::recognize` | An address that overruns .NET's IPv6 parser is no link (decided 2026-12-07), and `find` reads on past it. |
| .NET's `Uri` for http and https, `UriBuilder`, `Uri.EscapeDataString`/`UnescapeDataString`, as the detector uses them | `meetings::WebUri` (`src/meetings/uri.rs`), with .NET's letter and normaliser data in `src/meetings/unicode.rs` | IPv4 first (when the host starts with a digit), then DNS and UNC names as `DomainNameHelper` and `UncNameHelper` check them; "localhost" and "loopback" become "localhost"; .NET's IPv6 validator and parser ported as they are; escaping in .NET's two passes on UTF-16 units; the fragment trimmed in IRI mode; NFC as .NET's older normaliser does it; the builder always writes the port. |
| `Reminders/ReminderPlanner.Plan`, `Due`, `OccurrenceKey`, `PlannedReminder`, `ReminderKind` | `reminders::reminder_planner::{plan, due, occurrence_key, PlannedReminder, ReminderKind}` | `plan` takes the calendar defaults and the meeting check as closures, and returns `OutOfRange`, naming the occurrence, where a reminder's time, its event's end or its all-day start is past jiff's last moment (decided 2026-12-07); a reminder before the year 1 is planned as usual (decided 2026-12-08). Sorting is stable, as LINQ's `OrderBy`. |
| `Reminders/InvitationWatch.Key`, `IsOpen`, `FindNew` | `reminders::invitation_watch::{key, is_open, find_new}` | `is_open` returns `OutOfRange` where a year after now is past 9999, on now's clock or in UTC, as C# throws; past jiff's last moment the year ahead ends there, so an invitation whose only occurrence ahead lies past it isn't open (decided 2026-12-08). `find_new` sorts an all-day invitation on 1 January of the year 1 as usual (decided 2026-12-08), and leaves `known` and `seeded_accounts` as they were when it fails. |
| `Display/City`, `Cities.All` | `display::cities` | |
| `Display/Cities.Find` | `display::cities::{find, DEFAULT_LIMIT, invariant_order}` | Uses Search's folding. Takes the order of names from the caller, where C# sorts with the user's culture (decided 2026-12-07); `invariant_order` is .NET's invariant order, the one the app starts with. Returns an error for a query holding U+FFFE, where C# throws. |
| `Search/EventSearchIndex` | `search::EventSearchIndex::{new, len, is_empty, find}`, `DEFAULT_LIMIT`, `FindError` | `new` returns `InvalidUnicode` and `find` `FindError::InvalidUnicode` for text holding U+FFFE, which .NET's normaliser refuses. `find` returns `FindError::OutOfRange` where a look ahead or back (60 days, then 730) runs past 9999 on now's clock or in UTC, or before the year 1 in UTC, as C# throws; a clock behind UTC at the year 1 gives results (decided 2026-12-08), and a window ends at jiff's last moment (decided 2026-12-07 and 08). |
| `Sync/SyncEngine`, `SyncOutcome`, `AccountSyncResult`, `SyncReport` | `sync::{SyncEngine, SyncOutcome, AccountSyncResult, SyncReport, SyncError}` | Its calls wait for their answers, so it runs on a background thread (decided 2026-12-08). `sync_all` and `sync_account` take a `CancellationToken`, check it before each cache call (C#'s cache refuses every command once it is cancelled; decided 2026-12-08), and return `SyncError` where C# throws: the cache failing outside a calendar, a sign-in that can't be decrypted, cancelling, an unknown account. It takes `&mut self`, one owner at a time, where C# keeps its six-hour marks in a concurrent dictionary. `new` panics on two providers with one ID, where `ToDictionary` throws. The clock is a closure (C#'s `TimeProvider`), and log events go through `tracing` (their wording may differ, section 2). |
| `Providers/ICalendarProvider`, `NewAccount`, `ICalendarConnection`, `FreeBusy`, `CalendarListChanges`, `EventChange`, `EventChangeSet`, `AccountSignInRequiredException`, `SyncTokenExpiredException`, `MissingPermissionsException` | `providers::{CalendarProvider, NewAccount, CalendarConnection, FreeBusy, CalendarListChanges, EventChange, EventUpdate, EventChangeSet, ProviderError, CancellationToken}` | Every member; traits whose calls wait for their answers (decided 2026-12-08). The exceptions a provider throws are `ProviderError`'s variants: a time-out (`TaskCanceledException` with nothing cancelled) and Google's refusals (`GoogleApiException`, with its status and reason) are their own. An `EventChange`'s event and payload are one `Option<EventUpdate>`. `connect` can't fail; C#'s throws only for a build without an OAuth client, where each call fails instead. Free/busy answers are a list in Google's order, matched ignoring case as C#'s dictionary was. |
| `Storage/ICalendarStore`, `StoredEvent`, `CacheStats` | `storage::{CalendarStore, StoreError, StoredEvent, CacheStats}` | Every member; `calendars(None)` is C#'s `GetCalendarsAsync()` for every account. The cache is `dayflower_storage::SqliteCalendarStore` (step 3). |
| `Security/ISecretProtector` | `security::{SecretProtector, SecretError}` | `protect` returns an error where C#'s `Protect` would throw. Windows' protector is `dayflower_storage::DpapiSecretProtector` (step 3). |
| The folding and word splitting `EventSearchIndex` and `Cities.Find` share | `search::{fold, words}`, with .NET's table of marks in `src/search/unicode.rs` | NFD as .NET's normaliser does it, then .NET's nonspacing marks dropped and lower-cased invariantly; words split on .NET's white space. |

### Repeating events

Ical.Net expanded the rules in C#. In Rust, the rrule crate steps through the RRULE and EXRULE patterns, given only
wall-clock times written as UTC, and jiff turns those into instants in the series' zone. COUNT, UNTIL, EXDATE, RDATE
and EXRULE are applied to instants in `recurrence.rs`, so the two passes of a repeated autumn hour stay apart. A rule's
steps become instants in one of three ways, by its shape (the golden files show Ical.Net does each):

- daily and longer: a wall-clock time in the series' zone; a skipped one moves forward, a repeated one is its earlier
  pass;
- hourly and shorter with no BY part: real time, laid out in UTC;
- hourly and shorter with a BY part: every instant with that clock reading (BY parts are read in the series' zone).

As C#, the series' start and end and the search range are cut to whole seconds, and a search range that runs before
the year 1 (also after Ical.Net takes the event's length off its start once more) or, for all-day series, past
31 December 9999 is an error, which `resolve` reports and skips.

### Calendars and headings

The C# heading formatter takes day and month names from one .NET culture (the display language) and the order of day
and month from another (the regional format). Rust takes the same data as plain values: `DateNames` (the names and the
calendar they belong to) and the short date pattern. Where they come from in the Rust app is open question 3 in the
plan's section 6. The heading writes dates in the language's own calendar, as C# does (decided 2026-12-07): .NET
cultures default to the Thai Buddhist, Umm al-Qura or Persian calendar for Thai, Saudi Arabic, and Persian with a few
others. `calendar/systems.rs` holds the Persian leap years and the Umm al-Qura month lengths as .NET has them; the common
33-year arithmetic rule differs from .NET's Persian leap years in 2,738 of the 9,378 years.

Step 6 added the calendars a user can pick in Windows' regional settings that the C# app then writes dates in
(decided 2026-12-11): Japanese, Taiwan, Korean, Hebrew and Hijri other than Umm al-Qura, used only when the display
language is the regional format. Two of their inputs vary by PC or user, so `CalendarSystem` carries them and the
Windows crate reads them where .NET does: the Japanese eras' first days (from Windows' ICU in the ICU mode the app
runs in, `JapaneseCalendar.Icu.cs`, with .NET's own list as the fallback) and the Hijri adjustment of -2 to 2 days
(the user's `AddHijriDate` registry value, `HijriCalendar.Win32.cs`). Everything else about them is fixed in .NET.
The era list must be the one .NET keeps: ICU's eras that start on or after 8 September 1868, or .NET's own list (Meiji
from 1 January 1868) when reading ICU fails; Core uses it as given, and a day no era covers has its day and month
written but not its year, as in .NET (golden cases with only Reiwa).
`DateNames` holds .NET's lists as they are: abbreviated day names (`TimeText.DayName`), month lists of 13 (the last
empty in a calendar of 12 months), and the leap-year month names, which only the Hebrew calendar has its own of.
Dates are written by one function, `DateNames::format`, with the C# patterns: in the Hebrew calendar the day and year
are Hebrew letters and the month follows .NET's leap-year rule, and Japanese and Taiwan years have at least two digits.

## Golden files

Recorded by `dayflower-dev record-corpus` (run it from the repo root; `tools/Dayflower.DevTool/Corpus*.cs`) from the C#
code as built, with made-up events only. Recording twice on one machine gives the same files; day and month names come
from its culture data, so `date-names.json` and `titles.json` can differ on another Windows version. The titles test
reads the names from `date-names.json`, so the two always agree.

| File | Recorded from | Cases | Rust test | Compared / different |
|---|---|---|---|---|
| `tests/corpus/recurrence.json` | `RecurrenceExpander.Expand` | 121, 4 of them twins | `tests/corpus_recurrence.rs` | 121 / 0 (12 decided, below) |
| `tests/corpus/resolve.json` | `OccurrenceResolver.Resolve` | 12 | `tests/corpus_resolve.rs` | 12 / 0 |
| `tests/corpus/casing.json` | `string.Equals(..., OrdinalIgnoreCase)` | 21 | `tests/corpus_casing.rs` | 21 / 0 |
| `tests/corpus/casing-invariant.json` | `ToUpperInvariant`, `ToLowerInvariant` | 2,877 code points that change | `tests/corpus_casing_invariant.rs` | 1,112,064 code points / 0 |
| `tests/corpus/html-decode.json` | `WebUtility.HtmlDecode` | 405 | `tests/corpus_html_decode.rs` | 405 / 0 |
| `tests/corpus/periods.json` | `CalendarPeriod` | 84 | `tests/corpus_periods.rs` | 84 / 0 |
| `tests/corpus/titles.json`, with the names in `date-names.json` (8 languages; 11 more entries for the calendars a user can pick: Japanese, Japanese with only Reiwa, Taiwan, Korean, Hijri with each adjustment, Hebrew in Hebrew and English) | `PeriodTitleFormatter` | 1,080: 180, then each kind of heading in the 10, each calendar's edges, Japanese era changes and headings before Reiwa with only Reiwa, Hebrew leap and common Adar months, a month in every Hebrew year .NET writes and every day of a month of 30 | `tests/corpus_titles.rs` | 1,080 / 0 |
| `tests/corpus/calendars.json` | .NET's Thai Buddhist, Persian, Umm al-Qura, Japanese, Taiwan, Korean, Hijri and Hebrew calendars; the Japanese years as .NET gave them on every day, kept as the days their offset changes | 8 | `tests/corpus_calendars.rs` | Rust's dates against .NET's, 781,880 days / 0: every month start in each calendar's range, the day before it, every day of the Hebrew calendar's range, every 1 January and 31 December and each Japanese era's first day and the day before, and the days just outside the range. Rust's Hijri dates with each adjustment (and four outside -2 to 2) against .NET's without one, the given days later: 2,087,496 days / 0, on each month's first day and the day before; the recorder checked that .NET's adjustments move dates so on every day whose moved day is in the range too, up to two days before its end. Each adjustment's own dates from .NET are in `titles.json`, `display-time-text.json` and `date-formats.json`. The Japanese eras in .NET's order and in .NET's own list, against .NET's years |
| `tests/corpus/date-formats.json`, with the names in `date-names.json` | .NET's `DateOnly.ToString` with patterns the app doesn't write yet (`dd`, `M`, `MM`, `y`, `yy`, `yyy`, `yyyyy`, other orders, and day and month without a year), in 7 languages and every calendar, at each calendar's edges | 1,170 | a unit test in `src/calendar/format.rs` (`format` is the crate's own) | 1,170 / 0 |
| `tests/corpus/display-html.json` | `HtmlText.ToPlainText` | 96 | `tests/corpus_display_html.rs` | 96 / 0 |
| `tests/corpus/display-lanes.json`, `display-time-grid.json`, `display-merge.json` | `LaneLayout`, `TimeGridLayout`, `DuplicateMerger` | 30, 42, 30 | `tests/corpus_display_layout.rs` | 30 / 0, 42 / 0, 30 / 0 |
| `tests/corpus/display-spans.json` | `LocalSpan.Of` and both `Overlaps` | 42 | `tests/corpus_display_time.rs` | 42 / 0 |
| `tests/corpus/display-local-days.json` | `LocalDays.StartUtc` | 389 | `tests/corpus_display_time.rs` | 389 / 0 (3 decided) |
| `tests/corpus/display-world-clock.json`, `display-clock-text.json` | `WorldClock.Read`, `FormatDifference`, `FormatDay` | 29, 48 | `tests/corpus_display_time.rs` | 29 / 0 (1 decided), 48 / 0 |
| `tests/corpus/display-zone-sweep.json` | `WorldClock.Read` and the offset changes of every city zone, 2020 to 2030 | 2,682 readings, 88 zones | `tests/corpus_display_time.rs` | 2,682 / 0 (22 decided); changes: 3 zones decided |
| `tests/corpus/display-cities.json` | `Cities.All` | 131 | `tests/corpus_display_time.rs` | 131 / 0 |
| `tests/corpus/display-city-search.json` | `Cities.Find` | 37 | `tests/corpus_search.rs` | 37 / 0 |
| `tests/corpus/search-cities.json` | `Cities.Find`, and the order of every city in 8 cultures | 108 (100 searches) | `tests/corpus_search.rs` | 100 / 0; in the invariant order 131 / 0 |
| `tests/corpus/search-text.json` | .NET's folding and word splitting, as `EventSearchIndex` uses them | 53: 48 texts, and the per-code-point sweeps | `tests/corpus_search.rs`, and a unit test in `src/search/unicode.rs` | 48 / 0; every code point folded 1,112,064 / 0; marks and white space 1,112,063 / 0 |
| `tests/corpus/search-find.json` | `EventSearchIndex.Find` | 130, 20 of them twins | `tests/corpus_search.rs` | 130 / 0 (21 decided) |
| `tests/corpus/editing-parse.json` | `RecurrenceRule.Parse`, with `ToRRule` | 111 | `tests/corpus_editing.rs` | 111 / 0 (1 decided) |
| `tests/corpus/editing-build.json` | `RecurrenceRule.ToRRule`, with `Parse` | 49 | `tests/corpus_editing.rs` | 49 / 0 (5 decided) |
| `tests/corpus/editing-describe.json`, with the names in `date-names.json` | `RecurrenceRule.Describe` | 279: 209, then the calendars a user can pick, Hebrew Adar months, the calendars' edges and days before Reiwa with only Reiwa | `tests/corpus_editing.rs` | 279 / 0 |
| `tests/corpus/display-time-text.json`, with the names in `date-names.json` | a copy of the app's `TimeText` in the recorder, its PC reads made parameters | 1,066 | `tests/corpus_display_time_text.rs` | 1,066 / 0 |
| `tests/corpus/editing-split.json` | `SeriesSplit` | 53 | `tests/corpus_editing.rs` | 53 / 0 |
| `tests/corpus/editing-shift.json` | `SeriesShift.Move` | 34 | `tests/corpus_editing.rs` | 34 / 0 (5 decided) |
| `tests/corpus/editing-edits.json`, `editing-targets.json` | `EventEdit`, `EventTarget` | 18, 4 | `tests/corpus_editing.rs` | 18 / 0, 4 / 0 |
| `tests/corpus/reminders-plan.json` | `ReminderPlanner.Plan`, and `Due` on some of its plans | 87, 6 of them twins | `tests/corpus_reminders.rs` | 87 / 0 (12 decided) |
| `tests/corpus/reminders-due.json` | `ReminderPlanner.Due` | 11 | `tests/corpus_reminders.rs` | 11 / 0 |
| `tests/corpus/reminders-invitations.json` | `InvitationWatch.IsOpen` and `FindNew`, step by step | 54, 4 of them twins | `tests/corpus_reminders.rs` | 54 / 0 (4 decided) |
| `tests/corpus/sync.json` | `SyncEngine` against scripted stand-ins: every call to the cache, the connections, the protector and the clock, with its answer, and each step's report or exception; the stand-in cache refuses calls once the sync is cancelled, as the real one does | 64 (89 steps) | `tests/corpus_sync.rs` | 64 / 0 (89 steps, every call compared) |
| `tests/corpus/meetings-find.json` | `MeetingLinkDetector.Find` | 190 | `tests/corpus_meetings.rs` | 182 / 0 (8 decided) |
| `tests/corpus/meetings-recognize.json` | `Recognize`, and `ForAccount` for 8 e-mails on 2 Meet links | 118 | `tests/corpus_meetings.rs` | 117 / 0 (1 decided) |
| `tests/corpus/meetings-uri.json` | .NET's `Uri`, through `Find`'s conference data, each also under a solution name with "Meet" in it | 413 | `tests/corpus_meetings.rs` | 826 / 0 |
| `tests/corpus/meetings-chars.json` | provider names; each ASCII character and percent escape in each part of an address; HTML entities; host shapes; lone `%` bodies; .NET's normaliser and letters, per code point | 786 rows | `tests/corpus_meetings.rs`, and a unit test in `src/meetings/unicode.rs` | 257,472 / 0; host shapes 2,800 / 0, UNC hosts 65,132 / 0, lone `%` 576 / 0, normaliser 100 / 0, hosts and text 63,788 / 0 each |

Each file starts with the C# tests' own cases (names starting `test:`) and adds the risks listed in the plan's
section 4 for that module. A case that turns on a time zone lists the offsets C# used, at instants and at wall-clock
times it placed; it may differ only where jiff's IANA data gives another offset (decided 2026-12-07), and from 2020 on
only in the zones each test names as known to be behind in Windows' data.

## C# tests

167 test cases in `Dayflower.Core.Tests`, by the C# test runner's count, where each row of a `[Theory]` counts as one.
Ported: all 167, as Rust tests with the C# name in snake case; a `[Theory]` becomes one test that runs its rows as a
table.

| C# (`tests/Dayflower.Core.Tests`) | Rust (`crates/dayflower-core/tests`) |
|---|---|
| `RecurrenceExpanderTests`: all 8 | `recurrence_expander.rs` |
| `OccurrenceResolverTests`: all 6 | `occurrence_resolver.rs` |
| `EditingTests`: the 6 permission tests, from `Own_events_can_be_edited_with_write_access` to `Organiser_cant_respond_to_their_own_event` | `event_permissions.rs` |
| `EditingTests`: the other 26 cases (`RecurrenceRuleTests` 18, `SeriesSplitTests` 5, `SeriesShiftTests` 3) | `editing_recurrence_rule.rs`, `editing_series_split.rs`, `editing_series_shift.rs` (13 tests) |
| `CalendarPeriodTests`: all 15 cases (9 tests, two of them `[Theory]`s of 4 rows) | `calendar_period.rs` (9 tests) |
| `PeriodTitleFormatterTests`: all 6 | `period_title_formatter.rs`, with the English names written out |
| `DisplayTests`: all 26 cases (`CalendarGridTests` 2, `LocalSpanTests` 5, `TimeGridLayoutTests` 4, `LaneLayoutTests` 1, `DuplicateMergerTests` 5, `HtmlTextTests` a `[Theory]` of 9 rows) | `display_calendar_grid.rs`, `display_local_span.rs`, `display_time_grid_layout.rs`, `display_lane_layout.rs`, `display_duplicate_merger.rs`, `display_html_text.rs` |
| `MeetingLinkDetectorTests`: all 36 cases (14 `[Fact]`s and three `[Theory]`s of 2, 10 and 10 rows) | `meeting_link_detector.rs` (17 tests). `Meet_opens_as_the_given_account` expects `https://meet.google.com:443/abc-defg-hij?hs=122&authuser=person%40example.com` (with a neutral address in place of the C# test's): the C# test compares `Uri.ToString()`, which drops the port, but the app opens `OriginalString`, which `UriBuilder` writes with it. The other `ToString()` asserts compare `as_str()`, which reads the same for those addresses. |
| `ReminderPlannerTests`: all 12 | `reminder_planner.rs` |
| `InvitationWatchTests` (in `SearchAndClockTests.cs`): all 7 | `invitation_watch.rs` |
| `WorldClockTests` (in `SearchAndClockTests.cs`): 4 of 5; `Every_city_has_a_time_zone_windows_knows` becomes `every_citys_time_zone_is_known_to_jiff` | `display_world_clock.rs`. `Cities_are_found_by_the_start_of_their_name_or_country` is in `search_cities.rs`. |
| `EventSearchTests` (in `SearchAndClockTests.cs`): all 6 | `search_event_search_index.rs` |
| `SyncEngineTests`: all 8 | `sync_engine.rs`, with the same stand-ins |

Rust only:
- `time_range_edges.rs` (3 tests): the ends of jiff's range, and fractions of a second in repeating events, which the
  golden files (written to the second) can't show;
- `corpus_calendars.rs::persian_dates_match_dotnet_spot_checks`, four Persian dates .NET printed (the recorder also
  checks that each Persian year starts where the leap years before it put it);
- `display_local_span.rs`: a day skipped entirely (Apia) and days before the year 1;
- `text::tests::html_entities_are_the_names_dotnet_knows`, a unit test in `src/text.rs`;
- `meetings::unicode::tests::the_normaliser_table_is_what_the_golden_file_implies`, a unit test in
  `src/meetings/unicode.rs`;
- `reminder_planner.rs`: `a_reminder_keeps_the_offset_of_a_start_given_in_a_time_zone` and
  `an_out_of_range_reminder_names_its_occurrence`; `invitation_watch.rs`: `now_in_a_time_zone_counts_a_year_in_its_offset`
  and `an_out_of_range_check_names_the_invitation`;
- `corpus_reminders.rs`: `guards_read_times_in_every_form` and `twins_move_dates_as_jiff_writes_them`, and
  `corpus_search.rs`: `the_cause_checks_read_every_time`, for the golden tests' own checks;
- `search::unicode::tests::the_mark_table_is_what_the_golden_file_records`, a unit test in `src/search/unicode.rs`.

## Decided differences

Each one is dated in the plan's section 8, and each case is written out by hand in a `DECIDED` list in its golden test,
which also fails if the C# output it was decided against changes. Where a twin is named, the hand-written output must
equal C#'s output for another recorded case (the twin), so a wrong decision fails too.

- 2026-12-05: an occurrence that starts in the repeated hour of an autumn clock change ends its length after its start
  (C# ended it before its start). Three cases.
- 2026-12-07: an occurrence that runs across an autumn clock change keeps its full length (C# cut it to one hour). One
  case.
- 2026-12-07: a series repeating hourly or more often steps through every real hour, both passes of the repeated
  autumn hour included (C# lost the occurrences after it). Two cases.
- 2026-12-07: dates end where jiff's do, at 22:00 UTC on 30 December 9999, a day before .NET's. Recurrence: one case;
  local days: two.
- 2026-12-07: an address that overruns .NET's IPv6 parser (eight groups and an empty ninth before a prefix or zone,
  such as `https://[1:2:3:4:5:6:7:8:/64]/x`) is no link, and `find` reads on past it as past any address it can't
  read; C# throws `IndexOutOfRangeException`. Nine cases, in `tests/corpus_meetings.rs`.
- 2026-12-07, editing: zone data (Warsaw in summer 1975, twice; Apia's skipped 30 December 2011; Almaty until
  29 February and 1 March 2024; Volgograd in 2020, twice; Antarctica/Troll, which .NET doesn't know; New York in the
  year 1, local mean time) and jiff's range (two moves past its last instant, which C# writes on 31 December 9999).
  Eleven cases, in `tests/corpus_editing.rs`.
- 2026-12-07: zone rules come from IANA's data, not Windows'. Recurrence: a daily series in Vancouver across
  1 November 2026. Display: 22 world-clock readings and 3 zones' change lists (Vancouver, Edmonton, Casablanca), one
  local day (Casablanca, 15 January 2026), and the world clock in Warsaw in October 1990. Reminders: Vancouver's
  all-day reminders on 2 November 2026.
- 2026-12-08: a series whose UNTIL is dated 31 December 9999, in any zone, shows as usual (C# shows nothing). Three
  cases in `tests/corpus_recurrence.rs`, each twinned with the same series ending on 30 December.
- 2026-12-08: a series that starts before the year 1 on its own clock gets its real occurrences (C# clamps its start to
  .NET's first moment). One case in `tests/corpus_recurrence.rs`, twinned with the same series 400 years later.
- Search (`tests/corpus_search.rs`), each but the zone-data case checked against a twin and, beside it, the edge that
  gave C#'s answer (a twin moved by years removes every edge at once, those Rust keeps included):
  - 2026-12-07: zone data, a weekly series in Vancouver against an event in Warsaw. One case.
  - 2026-12-07 and 08: past jiff's end, the error, or the last past occurrence where the look ahead ends at jiff's last
    moment. Five cases, each twinned with the series ending just before its occurrence past jiff.
  - 2026-12-08: occurrences Ical.Net loses in 9999, of any rule. Eight cases, twinned 400 years earlier; C#'s 60 days
    ahead must stay within .NET's dates, and Rust's extra rows within the days C# could search.
  - 2026-12-08: at the year 1, a clock behind UTC (four cases, twinned with now in UTC), an all-day event on 1 January
    (two) and a series starting before the year 1 on its own clock (one), twinned 400 years later; a past occurrence
    must come from a look back that stays from the year 1 in UTC.
- Reminders, at the ends of the dates (`tests/corpus_reminders.rs`):
  - 2026-12-07: a plan with a reminder time, an end or an all-day start past jiff's last moment fails, naming the
    occurrence. Five cases.
  - 2026-12-08: an invitation whose only occurrence ahead lies past jiff's last moment isn't open (C# announces it).
    Two cases, each twinned with the same series ending a second before that occurrence.
  - 2026-12-08: a reminder before the year 1 is planned, and an all-day invitation on 1 January of the year 1 is
    sorted, as usual (C# throws). Seven cases, each twinned with the same case 400 years later (2,400 for a reminder
    over 4,000 years early). One named difference: on 1 January of the year 1 ahead of UTC, the day starts at .NET's
    first moment, as C#'s `LocalDays.StartUtc` clamps it, so a reminder a minute before fires at 23:59 UTC on
    31 December of the year 0, 9 hours after the twin's.
  - 2026-12-08: an occurrence Ical.Net loses in 9999 is found (a weekly all-day invitation from 29 December 9999). One
    case, twinned with the same case 400 years earlier.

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
- A heading puts the day before the month when the regional short date pattern's first `d` comes before its first
  `M`: Swedish "yyyy-MM-dd" gives "Friday, November 6, 2026", and "ddd M/d/yyyy" gives "Friday, 6 November 2026".
- The month after a day number takes its genitive form in both orders, as .NET has it: Polish names with US order give
  "piątek, listopada 6, 2026".
- Whether a week or agenda spans two months or years is judged on the Gregorian dates, then written in the language's
  calendar, so a Saudi Arabic week can read "جمادى الأولى – جمادى الأولى 1448".
- Years are written with at least four digits, as .NET's "yyyy": "0001", "10542". Japanese and Taiwan years have at
  least two ("08", "115") and the Japanese era's name isn't written; Hebrew years are written in Hebrew letters.
- Hebrew calendar: the day and year are written in Hebrew letters whatever the language (English "Saturday, ט"ו
  Tishri תשפ"ד"); in a leap year an abbreviated month is the full leap-year name; in a common year an abbreviated Adar
  reads as Adar I ("אדר א׳", "Adar I"), because .NET swaps only the full list, so a repeat rule's until can read
  "ט"ו אדר א׳ תשפ"ה"; months never take a genitive form.
- Hijri calendar: with an adjustment backwards, .NET's arithmetic gives year 0 on some of the first days of its range
  and fails on others: at -2, 18 July 622 is "28 ذو الحجة 0000" and 19 July fails; at -1, 18 July fails.
- A weekday name fails before 8 September 1868 in the Japanese calendar and before 1 January 1912 in the Taiwan one,
  as .NET checks the range there, but not outside the Hebrew, Hijri, Umm al-Qura or Persian ranges.
- `TimeText::long_date` shows the year when the Gregorian year differs from today's, written in the language's
  calendar.
- Event descriptions: when a link has both `href` and `data-href`, the last one written wins; a link's address is
  decoded twice, and a tag escaped inside it is removed after decoding; `<link>` reads as a list item; a link inside a
  link keeps the outer address.
- A span that ends in the second pass of a repeated autumn hour, before its start on the clock, has no length.
- Copies without a UID merge when they are the same event on one calendar at one start.
- The world clock shows a difference of under a minute as "+0h".
- Editing (each with its golden case): a split with an EXDATE before it counts one occurrence too many, and one with an
  RDATE one too few; the count before a split stops at 5,000; a line with COUNT before FREQ keeps its COUNT and gains
  an UNTIL, which the expander then can't read; `x-count=` is rewritten too; DAILY with BYMONTHDAY, and WEEKLY or
  MONTHLY with BYMONTH, are read as plain rules and written back without their BY part; a zoneless UNTIL is read as UTC
  (the expander reads it as wall-clock time); a split after a COUNT series has ended, or COUNT=0, gives COUNT=1; a
  skipped time moves on by one hour (also across Lord Howe's half hour), a repeated one is its later pass; whether
  "until" shows the year is judged on Gregorian years.
- Search: a query or event text holding U+FFFE fails, as .NET's normaliser throws. A look back that runs before the
  year 1 in UTC itself fails, as in C# (three golden cases).
- Sync: a saved sign-in that can't be decrypted, or the cache failing while reading the accounts or a sign-in or
  while marking that one is needed, stops the sync of every account. A lost connection, a rejected sign-in or a
  time-out while syncing one calendar stops its whole account (Offline or NeedsSignIn, no counts, no sync time),
  though the calendars before it were saved. A calendar whose token expires again on its full sync fails and is tried
  again next time. One whose token keeps expiring is downloaded again at most every six hours and counts as synced in
  between; the six-hour mark is set before its events are saved, so a failed save is skipped for six hours too.
  `sync_account` syncs an account whatever its state. After quitting, nothing more is read or saved: an answer that
  arrives then isn't saved, and a rejected sign-in isn't marked.
- Reminders: after `find_new`, the seeded accounts are the accounts synced, replacing the old ones (C#'s comment says
  they are added; its code replaces them). An all-day event using its calendar's defaults gets no reminders, as Google
  doesn't share its all-day defaults.
- Meeting links: a solution name containing "Meet" counts as Google Meet, and `for_account` then adds `authuser` to a
  non-Google address; `for_account` errs on a Meet link with a password and no user name; the opened Meet link carries
  `:443`; only the first video entry point is tried; the display text shows a path's non-ASCII letters escaped; a UNC
  host keeps its characters as typed; "loopback" becomes "localhost"; the Kelvin sign in a host lower-cases to "k".

## Follow-ups

- Known limit of the golden tests: a zone-data decision is checked only by jiff giving some recorded instant another
  offset than C# used, not by the rest of the output being right (reminders, editing, display, search). A twin can't
  stand in for it.
- Known limit of the search golden test: a case mixing an event the year-1 rulings cover (an all-day event on 1 January
  of the year 1, or a series starting before the year 1 on its own clock) with a series whose look back runs before
  the year 1 in UTC gets the real result for the first and C#'s skip, showing a changed occurrence, for the second.
  C# throws there and no twin shows that mix, so such cases aren't recorded. Fuzzing found about 40 in 8,000; without
  the covered event, C# and Rust agree on each.
- Shortcut: a rule repeating hourly or more often with a BY part and an INTERVAL above 1 steps a clock interval after a
  clock change, not a real one (plan, section 7).
- Shortcut: EXRULE starts are kept up to the end of the range with no cap, so a SECONDLY EXRULE over a long range is
  slow.
- Where C# throws and Rust returns an error, what the Rust app shows is for the screens step (plan, section 6, question
  4): `to_rrule` for a skipped 23:59:59 (Nuuk, Pyongyang) or past .NET's last date; `end_before`,
  `occurrences_before` and `move_series` at the ends of .NET's dates; `LocalSpan::of` on 31 December 9999;
  `PeriodTitleFormatter::format` and `TimeText`'s dates outside a calendar's range (also the Japanese, Taiwan,
  Hebrew and Hijri ones); `expand` for a search past .NET's dates, which `resolve`
  reports and skips as C# does; `reminder_planner::plan` past jiff's last moment; `invitation_watch::is_open` and
  `find_new` a year past 9999; `EventSearchIndex::find` at the ends of the dates, and text holding U+FFFE in search and
  city search.
- `CalendarPeriod::new` panics past 31 December 9999, where C# throws: how navigation stops there is for the screens
  step.
- For step 7: the editor's "Annually on" (`EventEditor.cs:798`) needs `DateNames::format` public, and its date picker
  `TimeText.DayBeforeMonth`. `format` reads only .NET's `d`, `M` and `y` letters; a user's own pattern would need
  .NET's quotes, escapes, time letters and the Japanese first-year sign (元) added first, and a pattern of one letter
  read as .NET's standard format ("d" is the short date), which `format` refuses in debug builds.
- When Windows' ICU gains a Japanese era: the era-order test's hand-written lists and the recorder's "Reiwa only"
  calendar (the newest era only) assume Reiwa is the newest, so re-recording then fails the first and moves the
  second; neither is a regression.
- `world_clock::format_difference` writes hours as whole numbers where C# goes through floating point; they differ
  only past about 250,000 hours, which two zones' offsets never reach.
- `tests/corpus_recurrence.rs` takes about 9 seconds in a debug build, almost all of it the "every minute since years
  before the range" case, and `tests/corpus_calendars.rs` about 8 to 14, most of it walking Persian years one by
  one.

## Verification

Run on 2026-12-08, Windows x64:

- The Windows job's commands from `.github/workflows/rust.yml`: `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets --locked -- -D warnings`, `cargo test --workspace --locked` and the ARM64 build all pass. In
  `dayflower-core`, 183 tests pass, the ported C# tests, the golden-file tests and the Rust-only ones; the golden-file
  tests report the counts in the table above.
- Each golden-file test was seen failing on deliberate breaks. Recurrence: nine, of `recurrence.rs` and of the
  hand-written `DECIDED` lists, each caught by the cases it should be. Resolve: without the final sort, 4 of 11
  differ. Casing: without the rule that a non-ASCII letter never matches an ASCII one, 2 of 21 differ. Periods: a
  month step of 30 days, and a grid end off by one, both caught. Titles: the plain month name after a day number,
  judging the same month in the language's calendar, and never failing outside Umm al-Qura's range, each caught.
  Calendars: one changed byte of the Persian table, one changed Umm al-Qura year, and a Thai offset of 542, each
  caught. Casing: 177 code points differed before .NET's exceptions were added. HTML decoding: six breaks, among them
  an extra entity name. Display: 33 breaks across its modules, and dropping any part of the merge key without a UID.
  Recurrence's whole-second and range rules: the golden cases differed before each change.
- The sync engine: its golden test was seen failing on nine breaks (the six-hour mark set after the save, a refresh at
  exactly six hours, six-hour marks kept by calendar only, a time-out failing the account, a time-out after cancelling
  not taken as the cancel, a lost connection failing only its calendar, a rejected sign-in not saved, the provider
  checked after the sign-in is read, `sync_account` skipping accounts that need to sign in), and its ported tests on
  two. Its review's fault sweep (524 cases, 1,620 steps: each kind of failure at each call of a two-account sync, with
  and without quitting, then a clean sync) was rerun on the final engine with 0 different; of the review's 24 broken
  engines, the committed tests catch 23, and the 24th (a rejected sign-in while quitting stopping before it is
  marked) is equivalent to the engine now that nothing is saved after quitting. Each of the engine's eleven checks
  for quitting before a cache call was removed on its own, and each removal fails a committed case.
- Search passed four reviews (the owner approved the fourth), which fuzzed it against the real C# code (folding over
  800,000 texts, city search over 100,000 queries, and searches at normal dates and at both ends of the dates)
  and injected wrong decisions. The fourth review's attacks on the twin checks (two 9999-end mutants of the look
  ahead, a year-1 decision through a kept look back) were rerun with its own tools after the cause checks were added
  (2026-12-08), and each is refused with its reason; in its year-0 fuzz (8,000 cases), every difference left is a ruled
  one or the mixed kind in Follow-ups. Those cause checks and the own-clock fix in `recurrence.rs` had no independent
  review (the owner chose that); their evidence is those reruns, every module's golden tests, and each new check seen
  refusing a wrong decision made for it.
- Reminders passed four reviews (the owner approved the fourth), which fuzzed plans, due checks and invitation checks
  against the real C# code (about 22,000 of each) and injected wrong decisions; each wrong decision is refused by its
  twin, except the zone-data kind (Follow-ups). Re-recording all golden files changes none.
- Display and the HTML decoder each passed two independent reviews, which fuzzed them against the real C# code
  (HTML decoding over 2.8 million inputs; layout, merging and description text over 140,000; local days over 1.6
  million days).
- `cargo deny check advisories`: ok.

Step 6, run on 2026-12-11, Windows x64, for the calendars a user can pick and `TimeText`:

- The golden tests report the counts in the table above: titles 1,080 / 0, descriptions 279 / 0, `TimeText`
  1,066 / 0, other patterns 1,170 / 0, calendar days 781,880 / 0 and Hijri adjustments 2,087,496 days / 0, each against
  .NET's values. The recorder itself checks what each new table claims: Japanese months and days on every day (the
  years are recorded as .NET gave them), the Taiwan and Korean offsets on every 1 January, every Persian and Hijri
  day and month length, the shift each Hijri adjustment makes (on every day whose moved day is in the range, up to two
  days before its end), and every Hebrew year's start and month count and every Hebrew day; and that the leap-year
  month names it reads from .NET are the ones .NET writes. Five recorder breaks, each seen throwing: the Hebrew day walk
  and the Persian and Hijri one (shared, thrown on Persian, the first) started a day late, the Japanese months and days
  compared with the next day's, the Hijri adjustments compared with the day after the shift, and the leap-year names
  compared with a common year's. The Taiwan and Korean offset checks weren't broken.
- Review 1 (2026-12-11) fixes: 11 runs of 10 breaks, each caught. New: Japanese days and months needing an era again
  (run against `TimeText` and against the date writer), a Hijri adjustment outside -2 to 2 used as it is, Japanese
  years one more than .NET's, `dd` without its zero, Hebrew numeric months in digits, Japanese and Taiwan `yyy`
  padded to three digits, and `y` and `yy` writing the whole year. Run again against the calendars test, now compared
  with .NET's values: the Hijri sign flipped, a Japanese era taken as starting a day late, and one taken from the
  list's order.
- Review 2 (2026-12-11) fixes, 5 breaks, each caught: a numeric month asking for the whole date (date formats, now
  with "dd.MM" and "d M"); the one-letter guard removed (its unit test); the calendars and Hijri adjustment tests run
  over no tables (their minimum counts); and the "Reiwa only" calendar left with every era (the recorder throws).
- 23 deliberate breaks before review 1, each undone after, each caught: a Taiwan offset of 1910 and a Korean one of
  2334; a Japanese era taken as starting a day late, and taken from the list's order; the Hijri adjustment's sign
  flipped (titles and calendars) and its year-0 failure removed; the Hijri leap rule changed; a Hebrew postponement
  dropped, its leap rule changed, and the 15th of each month written as the 14th (calendars); Hebrew 15 written as
  י"ה, abbreviated names in a Hebrew leap year, Nisan not skipping Adar II in a common year, Japanese and Taiwan years
  padded to four digits (titles); Hebrew days in digits (descriptions); genitive names never used, the 24-hour clock
  read from `h`, `long_date` judging the year on the day itself, no weekday range check for Taiwan, and midnight as
  "0 AM" (`TimeText`); the genitive look-back ignoring the length of a run of `d`, and Hebrew 16 written as י"ו (the
  unit tests in `calendar/format.rs`).

Not run yet: the Linux job, which runs `cargo test -p dayflower-core` when this work reaches a pull request or the
`rust-port` branch. Not checked: what Google Calendar does with a first occurrence its rule doesn't pick; the corpus
only has the C# behaviour.

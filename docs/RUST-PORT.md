# Dayflower in Rust: port plan and parity contract

Dayflower is being rewritten in Rust. This file is the agreement the port is checked against: what has to stay the
same, how that's measured, and the order the work goes in. It changes only on purpose, with a dated line in
[Contract changes](#8-contract-changes).

Status: planned on 2026-12-03. 0.7.0 shipped from the C# app the same day. Steps 0 (toolchain, workspace and CI), 1
(the Slint trial, Slint chosen), 2 (Core), 3 (the cache), 4 (Google) and 5 (the dev tool) are done; step 6 (Windows
pieces and app services) is under way. Each crate's
`PORTING.md` maps its C# items and tests to the Rust ones.

## 1. Decisions

Decided by the project owner on 2026-12-03.

| Topic | Decision |
|---|---|
| End state | A Rust app that replaces the C# one. The C# code is deleted at cut-over. No C# code ever calls Rust, so there are no bindings to build or keep. |
| Why | One language, a smaller and faster app, and Mac and Linux later. |
| Screens | [Slint](https://slint.dev), chosen by the project owner on 2026-12-03 after the step 1 trial of the main window; [Tauri](https://tauri.app) was the fallback. Slint's software renderer is the default: in the trial, its FemtoVG (OpenGL) renderer froze the PC during window resizes, and the software one didn't (confirmed by hand on 2026-12-03). |
| Look | Close to Windows 11, not identical: Slint draws its own controls (Fluent style), and Mica may not be available. This replaces the "Look" row of [PLAN.md](PLAN.md) for the Rust app. |
| Platforms | Windows 11 first, x64 and ARM64 as today. Mac and Linux later, so Windows-only code stays in one place behind a small interface. |
| Existing installs | Update to the Rust version through the same Velopack updater, keeping sign-ins, cached events, settings and reminder state. |
| Timing and place | After 0.7.0. The `rust-port` branch of this repo, merged from `main` as it moves. The C# app gets bug fixes only until the Rust app replaces it; a fix made in C# meanwhile also gets a corpus case (section 3). |
| Repeating events | Decided by the project owner on 2026-12-07, after trying three set-ups against the golden files: the [rrule](https://crates.io/crates/rrule) crate steps through the rule patterns, and [jiff](https://crates.io/crates/jiff) does every date, time and time zone, with its zone data compiled in. rrule brings chrono and chrono-tz, which RUSTSEC lists as unmaintained (RUSTSEC-2026-0543, RUSTSEC-2026-0555, no fixed version); the port only gives rrule wall-clock times written as UTC, so chrono-tz's frozen zone data (2025b) is never used. Look again when rrule moves off chrono, or when a jiff-based rule crate (such as `occur`, 0.1.1 when tried) is mature; the default `cargo deny` set-up stopped reporting the two notices once neither crate was a direct dependency. |
| Network | Decided by the project owner on 2026-12-09: the Rust app reaches Google through Windows' own web connection (WinHTTP), so a company proxy (manual, detected or set by a script) and certificates from Windows' store keep working after the update. The C# app's HttpClient has its own HTTP code over sockets, with the same Windows proxy settings and Windows' TLS and certificates; it also takes a proxy from the `HTTPS_PROXY`, `HTTP_PROXY` and `ALL_PROXY` environment variables first, and the Rust app does the same (decided 2026-12-09, section 8). It's Windows-only code behind the provider's small HTTP interface; Mac and Linux get their own later. |
| Toolchain | Stable Rust with the MSVC target, which needs Microsoft's C++ Build Tools (command line only, no Visual Studio). Installed when step 0 starts. Building the ARM64 version also needs the Build Tools' C++ Clang compiler, which the velopack crate's dependencies use (added on 2026-12-11). Packing the installer still uses Velopack's `vpk`, which needs the .NET SDK on the build machine; the app itself ships without .NET. |

## 2. Parity contract

### What is compared

| Layer | Unit of parity | Measured by |
|---|---|---|
| Core logic (no files, network or UI) | One call: inputs in, result out | Every C# test case, ported one to one, plus golden files recorded from the C# code (section 3) |
| Cache and saved files | A data folder the C# app wrote | Rust opens a C#-written `dayflower.db`, `settings.json`, `reminders.json` and `invitations.json` and reads the same accounts, calendars, events and state |
| Google | One HTTP exchange | The same request (method, path, query, body) for the same change, and the same Google response mapped to the same events; live checks on a throwaway test account with the Rust dev tool |
| App services: reminder timing, Snooze, missed reminders, invitation alerts, when sync runs, saving edits, loading a view's events (`ReminderScheduler`, `InvitationWatcher`, `SyncCoordinator`, `EventEditService`, `CalendarDataService`, `EventActions`, `UpdateService`; ~1.5k lines with no C# tests) | One scripted run on a test install | The same written steps run on both versions, taken from the checks in PLAN.md phases 4 to 7, with the results compared; logic that can be separated from Windows gets golden cases recorded from the C# code |
| Windows integration | The identity checklist (section 5, step 6) | Checked by hand on a test install |
| Screens | The feature list in [PLAN.md](PLAN.md) section 2 | Checked by hand, with Narrator and keyboard only |

### Differences that are fine

A closed list. Anything not on it is a difference to triage.

- Log wording and log file layout (the logs stay in the data folder's `logs`).
- Timing within the same schedule: sync every 2 minutes, reminders checked every 10 seconds, updates every 6 hours.
- How the screens look and animate, within the Look decision above.
- Whitespace and key order in the JSON files Dayflower writes.
- Installer and update sizes, start-up time and memory use (these are expected to improve).
- The order of things no screen or file shows.

### Differences that are not

These need a dated decision by the project owner in section 8 before they're allowed.

- Which events show, on which day and at what time; merged copies; colours; declined and tentative styling.
- The occurrences of repeating events, checked against Google's own expansion with `audit`.
- Which reminders fire and when, Snooze, the "starting now" alert, and missed reminders after sleep or start-up.
- The Join link found for any event (provider and address), including `authuser` for Meet.
- Search results and their order.
- Anything sent to Google.
- Reading everything the C# app saved. The cache schema stays at `user_version` 1; a change to it is a separate,
  decided migration.
- What the user can tell apart after an error: sign-in required, sync token expired, missing permissions, offline.
- The identity Windows and the updater know Dayflower by (section 5, step 6).

### When the two disagree

1. The C# behaviour is right and the port is wrong: fix the port.
2. The C# behaviour was a bug: the project owner decides, and the decision goes in section 8 with a date.
3. The difference doesn't matter: it's added to "Differences that are fine", also by the project owner.

Whoever runs the port never picks 2 or 3 alone. Bugs found in the C# code go in section 7 and are fixed after parity,
not during the port.

## 3. Where the two versions meet

Rust is never loaded into the C# app; that would be throwaway binding work. The versions meet in four places:

1. **Golden files**, in `tests/corpus/`: JSON inputs and the outputs the C# code gave for them, recorded by a new
   `dayflower-dev record-corpus` command and read by the Rust tests. Only made-up events go in: the repo is public.
   The starting set is the C# test suite's own cases (236 cases in 186 tests today). The corpus covers the error
   paths too: an expired sync token, a revoked sign-in, missing permissions, an event that can't be read, offline.
2. **The saved data**: a cache and settings written by the C# app are test input for the Rust storage code.
3. **Google's HTTP**: the requests the C# tests capture with `FakeHttp` and the two recorded Google responses in
   `tests/Dayflower.Providers.Google.Tests/Fixtures/` become golden files too.
4. **A real calendar, locally only**: the Rust dev tool runs `compare`, `audit` and `meetings` over a real cache and
   its output is diffed against the C# dev tool's. Nothing from this run is committed, since it holds private data.

Reports give the number of inputs compared and the number of differences, never just "passed".

## 4. Known parity risks

Each gets its own golden-file cases before its module is ported.

1. **Repeating events.** Ical.Net expands RRULE, EXDATE and RDATE today (`RecurrenceExpander`, its only use); a Rust
   crate such as `rrule` replaces it. Watch: daylight-saving changes, UNTIL in UTC versus local time, all-day series,
   the 5,000-occurrence cap, and rules running past the dates Ical.Net can represent.
2. **Time zones.** .NET on Windows uses Windows' own time-zone data, matched to Google's IANA names; Rust crates
   carry the IANA database. Old rules can differ. Also: finding the PC's zone, picking up a zone change while
   running, and the world clock's list of "every Windows time zone", which has no Mac or Linux equivalent.
3. **Regional formats.** Week start, 12/24-hour time, and month and day names come from Windows' regional settings
   and .NET's culture data (`PeriodTitleFormatter`, `RecurrenceRule.Describe`, `TimeText`).
4. **Text.** Search ignores case and accents (Unicode FormD); .NET's invariant lower-casing and Rust's differ on a
   few letters. .NET strings are UTF-16, so any index or length in `HtmlText` and `MeetingLinkDetector` is checked.
5. **Regular expressions.** Core's patterns use named groups and lazy matches, which Rust's `regex` crate supports,
   and no look-arounds. Case-insensitive matching is checked on non-ASCII text.
6. **Dates.** `DateTimeOffset` and `DateOnly`, the cache's Unix-second columns, and the 14-hour widening of all-day
   events in them.
7. **Notifications.** The Windows App SDK registers notifications for the unpackaged app itself
   (`AppNotificationManager.Register("Dayflower", <48-pixel icon>)`). The Rust app must use the same app ID and
   activator, so Windows' notification settings keep one "Dayflower" and a notification raised by the C# version
   still works after the update: its arguments are `action` (`open`, `join`, `snooze`, `dismiss`, `invite`, `rsvp`),
   `id` and, for `rsvp`, `response`. Uninstall removes what either version registered.
   Checked on 2026-12-10, at the start of step 6, with a throwaway Rust program under a test app ID: the installed
   app's ID is the installer's `AppUserModelId` (`velopack.<app ID>`), registered with its name, icon and a
   `CustomActivator` class ID whose `LocalServer32` starts the installed program with `----AppNotificationActivated:`.
   The Windows App SDK keeps a `CustomActivator` it finds already registered for the app ID (and then leaves
   `LocalServer32` as it is), so the Rust app does the same: it reuses the registered class ID and points it at
   itself. A Rust process registered for that class got the click on a notice the C# app raised (`action=open`), a
   Snooze with the chosen time (`action=snooze;id=…` and the input `snooze`), and, while it wasn't running, a
   Dismiss: Windows started it with `----AppNotificationActivated: -Embedding` and handed it the click once it
   registered. Still to record from C#: how several arguments are written and escaped, and the tag and group of a
   reminder.
8. **One running copy.** The C# app uses the Windows App SDK's instance key `Dayflower`; Rust needs its own. Only one
   version runs at a time, but the moment the update applies is checked.
9. **Saved sign-ins.** DPAPI, current-user scope, with the extra entropy `Dayflower sign-in`; Rust calls the same
   Windows function with the same values.
10. **The OAuth client.** Built in from `google-oauth.local.props` or CI secrets today; Rust reads the same values at
    build time and they never enter the repo.

## 5. Order of work

The Slint trial comes first: it needs only made-up events, and it's the one result that can change the plan. After it,
leaf first. Each step ends with both test suites passing and is its own draft pull request into `rust-port`. Sizes are
today's C# lines, comments included.

| Step | What | C# today | Done when |
|---|---|---|---|
| 0 | Toolchain, Cargo workspace, CI job (build, test, clippy and format on Windows; Core also on Linux), an ARM64 build of Slint (its default renderers, FemtoVG and software) and the bundled SQLite | – | CI green on an empty workspace; the ARM64 build links |
| 1 | Slint trial, with made-up events (scope set by the project owner on 2026-12-03): the whole main window, meaning the title bar, the side pane (mini month, time zones, calendars, sync status, Settings), the week view with drag to move and resize, and the details popup with Join. It also gets a keyboard-only pass, and a Narrator pass: a script reads the UI Automation tree, then the project owner listens. Must-haves: the Windows 11 look, and smooth drag and resize. The trial's code is kept if Slint wins | – | The project owner chooses Slint or Tauri from the result |
| 2 | `record-corpus` in the C# dev tool, then Core: model, periods and titles, display maths, Join links, recurrence, editing rules, reminders, invitations, search, sync engine. One module at a time: its golden files are recorded and committed before the Rust that they check | `Dayflower.Core`, ~2.2k | Every Core test case and golden file passes in Rust; `PORTING.md` maps each C# item and test to its Rust one |
| 3 | Cache and saved sign-ins | `Dayflower.Storage`, ~0.4k | Storage tests pass; a C#-written cache reads the same |
| 4 | Google sign-in, API, mapping and writes | `Dayflower.Providers.Google`, ~1.3k | Google tests and HTTP golden files pass |
| 5 | Rust dev tool: `stats`, `sync`, `audit`, `compare`, `meetings`, `edit-test` | `tools/Dayflower.DevTool`, ~0.5k | The live checks pass on the project owner's personal account (decided 2026-12-10); the real-calendar diff has run, every difference is triaged and the counts are reported |
| 6 | Windows pieces and app services: one running copy, notifications with buttons, start with Windows, Velopack install and uninstall steps, updates, taskbar identity, logs, settings and reminder state, time-zone changes, reminder scheduling, invitation alerts, sync timing, saving edits | part of `Dayflower.App` | The identity checklist below holds on a test install; the app-services scripted runs match |
| 7 | The other screens: day, month, agenda, side pane, world clock, editor, quick create, search, settings, shortcuts, themes, accessibility | rest of `Dayflower.App`, ~7.9k in total | The PLAN.md feature list checked item by item |
| 8 | Run both: the Rust build as a test install (`Pack.ps1 -PackId DayflowerTest`) used alongside the C# app on the same accounts | – | Every difference found is triaged |
| 9 | Upgrade test and cut-over | – | Below; then the C# code is deleted |

**Identity checklist (step 6)**, all as the C# app has them: data in `%AppData%\<app ID>`; the Velopack app ID
`Dayflower` and its updates from GitHub Releases, one channel per processor type (`win-x64`, `win-arm64`),
pre-releases ignored, `DAYFLOWER_UPDATE_SOURCE` for local testing; the Start menu shortcut; the window's taskbar app
ID (Velopack's `AppUserModelId`); the Run entry named after the app ID, running `"<exe>" --background`, and Windows'
own Startup apps switch respected; the notification app ID, activator and icon, recorded from a real C# install at
the start of step 6, and the notification arguments in section 4; uninstall stopping running copies and deleting the
data folder, Run entry and notification registration.

**Upgrade test (step 9):** install the last C# release as a test install, sign in, set up the world clock, settings
and a snoozed reminder, then update it to the Rust build. Sign-ins, cached events, settings, world clock, reminder
state, start with Windows and notifications all carry over without signing in again.

**Cut-over (step 9)** also changes `.github/workflows/build.yml` and `release.yml` (Cargo, then `vpk`), `run.ps1`,
`tools/Pack.ps1`, the README's Building, Releasing and Project layout sections, where release builds get the OAuth
client in `docs/google-cloud-setup.md`, PLAN.md, `.gitignore`, and any site copy that names WinUI or .NET.

## 6. Open questions

For the project owner, before the step that needs the answer.

1. The MSIX build kept "for a possible Microsoft Store listing": port it, or drop it? Decided on 2026-12-10: dropped
   (section 8).
2. Clean-ups that only fix early betas, such as the Temp folder of dated icons and shortcuts pointed at them (the code
   already says to drop them once no copy that old is left): port them, or drop them? Decided on 2026-12-10: dropped
   (section 8).
3. Where the Rust app reads the display language's day and month names, its calendar, and the regional short date
   format. The C# app gets them from .NET, which takes them from ICU; Windows' own lists and data bundled with the app
   can differ from those in visible text, such as abbreviated month names. Core takes them as plain values
   (`dayflower_core::calendar::DateNames`). Decided on 2026-12-10: from Windows' own ICU, as .NET reads them
   (section 8).
4. What the app shows where the old app throws and the Rust port returns an error instead: the heading outside a
   calendar's range (Saudi Arabic outside 30 April 1900 to 16 November 2077, Persian before 22 March 622, and since
   step 6 the calendars a user can pick: Japanese before 8 September 1868, Taiwan before 1912, Hebrew outside 1
   January 1583 to 29 September 2239, and the Hijri calendar's first days with an adjustment backwards), a repeat
   rule whose UNTIL day has no 23:59:59 in its zone (Nuuk, Pyongyang), and edits, splits and spans at the ends of
   .NET's dates (`crates/dayflower-core/PORTING.md`, "Follow-ups"). (Before step 7.)
5. Which rules apply to the PC's own time zone. Section 8 (2026-12-07) has the app follow IANA's zone data; where
   Windows' data is behind (British Columbia and Alberta from November 2026, on the PC where it was checked), the
   app's times would then be an hour off the taskbar clock for people there. Decided on 2026-12-10: Windows' rules
   for the PC's own zone, so the app agrees with the taskbar clock (section 8).
6. City search order: decided on 2026-12-07 (section 8). Still open: whether the Rust app later plugs in a
   per-language order, and where it gets the language from (question 3). (Before step 7.)

## 7. Follow-ups

Bugs and improvements found during the port, fixed after parity.

- **winit workaround to drop (found in step 1, 2026-12-03).** winit 0.30 ignores the rect Windows suggests when a
  window moves between screens with different scaling, which left the window stuck between a 100% and a 125% screen on
  Win+arrow. `crates/dayflower/src/platform.rs` hooks the window's messages to apply Windows' rect instead. Remove it
  once Slint ships a winit that uses the suggested rect, then recheck Win+arrow, Win+Shift+arrow, dragging and a
  maximised move between two such screens.
- **C# bugs, fixed in Rust by decision (found in step 2, 2026-12-05 and 2026-12-07).** Nothing to fix in the C# app,
  which the port replaces; see section 8. `RecurrenceExpander`, around the autumn clock change in Warsaw (25 October
  2026):
  - a daily 02:30-03:00 occurrence that starts in the repeated hour ends at 02:00+02:00, before it starts;
  - a daily 01:30-03:30 occurrence that runs across the change ends at 02:30+02:00, one real hour long;
  - an hourly series loses the occurrences after the repeated hour: 3 of 5 for `FREQ=HOURLY;COUNT=5` from midnight,
    and 5 of 9 for `FREQ=HOURLY;BYHOUR=1,2,3;COUNT=9`.
- **C# bug: the heading throws at the edge of a calendar (found in step 2, 2026-12-07).** `PeriodTitleFormatter`
  writes dates in the display language's calendar, and .NET's `UmAlQuraCalendar` only covers 30 April 1900 to
  16 November 2077 (and `PersianCalendar` starts on 22 March 622), so with a Saudi Arabic display language the heading
  throws `ArgumentOutOfRangeException` for a view outside that range, reachable with Next. The app's handler logs it;
  what the app does next wasn't checked. The Rust formatter returns an error; what the Rust app shows is open question
  4 in section 6.
- **C# bugs and oddities in the display maths, kept for parity (found in step 2, 2026-12-07).** In event
  descriptions the last of `href` and `data-href` wins, a link's address is decoded twice, `<link>` becomes a bullet,
  and a link inside a link keeps the outer address; copies of one event without a UID on one calendar merge; a
  world-clock difference under a minute reads "+0h". `crates/dayflower-core/PORTING.md`, "Quirks kept", lists each with
  its golden case.
- **C# bugs in editing, kept for parity (found in step 2, 2026-12-07).** Splitting a series with an EXDATE before the
  split gives the new series one occurrence too many (one too few with an RDATE); with more than 5,000 occurrences
  before the split the count stops at 5,000; a rule written with COUNT before FREQ keeps its COUNT and gains an UNTIL,
  which the expander can't read; `x-count=` is rewritten as COUNT; BY parts the editor can't show (BYMONTHDAY on a daily
  rule, BYMONTH on a weekly or monthly one) are dropped when the start date changes, and the editor then sends that
  rule (`EventEditor.cs:1421`); a zoneless UNTIL is read as UTC where the expander reads wall-clock time; a split after
  a COUNT series ends, or COUNT=0, gives COUNT=1. Several change what the shipped app writes to Google.
- **C# bugs at the ends of .NET's dates, not copied (found in step 2, 2026-12-07 and 08).** In the year 9999,
  Ical.Net loses occurrences depending on where a search starts, and a series whose UNTIL is dated 31 December 9999,
  in any zone, shows nothing at all, even in 2026; at the year 1, an all-day event on 1 January or a clock just behind
  UTC makes search and the resolver throw, and a series that starts before the year 1 on its own clock is clamped to
  .NET's first moment, which shortens it. The Rust port returns real results there (section 8).
- **C# bugs in meeting links, kept for parity except the crash (found in step 2, 2026-12-07).** A conference
  solution named like "Acme Meeting" counts as Google Meet, and opening it for an account adds Google's `authuser` to
  a non-Google address; a Meet link with a password and no user name can't be opened for an account (`UriBuilder`
  throws, the app logs it and Join does nothing); the opened Meet address carries `:443`; only the first video entry
  point is tried; the shortened link text shows non-ASCII path letters escaped. And `MeetingLinkDetector` throws
  `IndexOutOfRangeException` on an address that overruns .NET's IPv6 parser, even beside a usable link, which the Rust
  port doesn't copy (section 8).
- **Headings that may read wrong, kept for parity (found in step 2, 2026-12-07).** `PeriodTitleFormatter` puts the day
  before the month only when the regional short date pattern's first `d` comes before its first `M`, so a Swedish
  `yyyy-MM-dd` format gives "Friday, November 6, 2026", and a custom format starting with the weekday (`ddd`) counts
  as day first. It judges whether a week spans two months on the Gregorian dates, so in Saudi Arabic a week can read
  "جمادى الأولى – جمادى الأولى 1448". The Rust port does the same (`crates/dayflower-core/PORTING.md`, "Quirks
  kept"). Since step 6: in the Hebrew calendar a common year's Adar is written as Adar I wherever an abbreviated month
  is (a week heading, a repeat rule's until), and a leap year's abbreviated months are the full names; with an
  adjustment backwards, the Hijri calendar's first days read year 0000 or can't be written.
- **C# bug in the agenda, for step 7 (found in step 6 by reading, 2026-12-11).** `AgendaView.xaml.cs:118` appends the
  year to `TimeText.LongDate`, which already writes it for another year, so a past event in another year reads
  "..., 2025 2025". Step 7 decides whether the Rust agenda copies it.
- **Shortcut in the Rust recurrence (step 2, 2026-12-07).** A rule repeating hourly or more often that also has a BY
  part (such as BYHOUR) steps through clock readings, so with an INTERVAL above 1 its steps after a clock change are a
  clock interval apart, not a real one. Ical.Net's own output for that case wasn't recorded. Fix it if a real
  calendar has such a rule.
- **C# bugs in the app services, fixed in Rust by decision (found in step 6 by reading, 2026-12-11; none run).**
  See section 8. In `src/Dayflower.App`:
  1. A reminder of an occurrence still in the plan whose reminder fired more than 3 days ago is due again every 10
     seconds until the event ends: saving drops shown entries older than 3 days, the one just marked included
     (`ReminderScheduler.cs:130-133`, `:250-254`). It hits timed events over about 3 days long and multi-day all-day
     events with their own reminders.
  2. The plan only covers yesterday to three days ahead (`ReminderScheduler.cs:67-68`), so a reminder set earlier than
     that before its event fires when the event enters the plan, two days before it.
  3. A reminder is marked shown before its notification is tried, and a failed or unregistered notification is
     never retried (`ReminderScheduler.cs:130-133`, `:179-182`; `NotificationService.cs:115-118`).
  4. A sync pass that throws only logs it (`SyncCoordinator.cs:116-119`): `Completed` never fires, so the status stays
     "Syncing…" and reminders, invitations and the view aren't refreshed until a later pass succeeds.
  5. Hiding the main calendar forgets its invitations but not the account (`InvitationWatcher.cs:121-124`,
     `InvitationWatch.cs:53-54`), so showing it again announces every pending invitation again (up to 5 and a notice).
  6. Two sign-ins at once share one cancellation source, and the second's clean-up throws
     (`AccountsViewModel.cs:127`, `:159-160`); answering or opening an invitation whose event can't be read throws
     from `async void` code (`InvitationWatcher.cs:81`, `:103`, `:145-151`; `App.xaml.cs:45`, `:85`).
- **C# oddities in the app services, kept for parity (found in step 6 by reading, 2026-12-11).** A replan asked for
  while one runs is dropped, not queued (`ReminderScheduler.cs:60-63`), so the plan can be a sync interval stale; the
  sign-in bars stay up through the first sync (`AccountsViewModel.cs:140`, `:158`, `:213`); the last-used calendar is
  saved before Google confirms the new event (`EventActions.cs:92-94`).

## 8. Contract changes

Dated changes to this contract and why.

- 2026-12-03: `record-corpus` moved from step 0 to the start of step 2, built one module at a time, because the
  golden files' shape is only settled once a Rust test reads them. The rule that a module's golden files come first
  is unchanged.
- 2026-12-05, decided by the project owner: an occurrence of a repeating event that starts in the repeated hour of an
  autumn clock change ends its length after its start, not before it as the C# app has it (section 7). The golden
  cases "dst: start time that happens twice on the autumn change", "exdate: a UTC time on the second pass of the
  repeated autumn hour" and "until: a UTC time between the two passes of the repeated autumn hour" keep the C#
  output; the Rust test expects the correct end, written out in `DECIDED` in
  `crates/dayflower-core/tests/corpus_recurrence.rs`.
- 2026-12-07, decided by the project owner, for repeating events (section 7 has the C# output; each case is written
  out in `DECIDED` in `crates/dayflower-core/tests/corpus_recurrence.rs`):
  - an occurrence that runs across an autumn clock change keeps its full length ("dst: occurrence that runs across
    the autumn change");
  - a series repeating hourly or more often steps through every real hour, so both passes of the repeated autumn hour
    count ("dst: hourly in Warsaw across the autumn change"; also "sub-daily: hourly at chosen hours in Warsaw across
    the autumn change", where a BYHOUR hour is matched on both passes);
  - the Rust app's dates end where jiff's do, at 22:00 UTC on 30 December 9999, a day before .NET's ("limit: a rule
    running past the last representable date" gives 6 occurrences instead of 7);
  - the libraries in the "Repeating events" row of section 1.
- 2026-12-07, decided by the project owner: headings keep writing dates in the display language's own calendar, as the
  C# app does, even though the grid below is Gregorian: Thai Buddhist years for Thai, Umm al-Qura dates for Saudi
  Arabic, and Persian dates for Persian, Pashto and a few others (the calendars .NET cultures default to). The Rust
  port builds the three from tables recorded out of .NET (`tests/corpus/calendars.json`), so it matches it on every
  date .NET can write in them.
- 2026-12-07, decided by the project owner: time-zone rules come from IANA's database as jiff bundles it, not from
  Windows' as the C# app has them, everywhere (repeating events, display, editing). They differ where Windows is
  behind or simpler: British Columbia and Alberta keep summer time from November 2026 (Vancouver and Edmonton an hour
  apart from the C# app from then on), Morocco's clock change around Ramadan in early 2026, and many zones' history
  before 2007. Golden cases record the offsets C# used; a case may differ only where jiff's offset differs, and each
  such case is written out in its Rust test (the first: "zone data: daily in Vancouver across 1 November 2026").
  The decision covers every module and every zone, the PC's own included (question 5). Zones found so far where
  Windows' data on the recording PC is behind IANA's or lacks the zone: Vancouver and Edmonton (November 2026 on),
  Casablanca (2026), Almaty (March 2024 on), Scoresbysund (2025), Volgograd (2020), Chihuahua (October 2022 on), Gaza
  and Nuuk (2035 on), and Antarctica/Troll and America/Ciudad_Juarez, which .NET doesn't know at all.
- 2026-12-07, decided by the project owner: zone names are found as jiff finds them, IANA names in any letter case;
  Windows' own names such as "Central European Standard Time" aren't. .NET finds a name in another case only after
  its proper spelling was looked up in the same run, and does know Windows' names; Google and the app's own picker
  only write correctly spelled IANA names.
- 2026-12-07, decided by the project owner: an address that overruns .NET's IPv6 parser (eight groups and an empty
  ninth before a prefix or zone, such as `https://[1:2:3:4:5:6:7:8:/64]/x`) is no meeting link, and the detector
  reads on past it to any later link; C# throws `IndexOutOfRangeException` there (section 7). Nine cases are written
  out in `DECIDED` in `crates/dayflower-core/tests/corpus_meetings.rs`. On the same day, the full copy of .NET's
  address rules for meeting links was approved.
- 2026-12-07 (the port's own choice, no change in what the app does): a meeting link exposes the text the app opens
  (.NET's `OriginalString`), not `Uri.ToString()`, so the ported `Meet_opens_as_the_given_account` expects the opened
  address with `:443`, which C#'s test hid by comparing `ToString()`.
- 2026-12-07, decided by the project owner: city search in the world clock takes its name order from the app
  (`cities::find` is given the comparison), so Core can match the C# app's culture-sorted results exactly in tests. The
  app starts with one fixed order (folded name, then name), which is .NET's invariant order and matches 802 of .NET's
  890 cultures; a per-language order can be plugged in later without changing Core.
- 2026-12-07, decided by the project owner (the year-9999 answer above): the Rust app's dates end where jiff's do,
  in every module. A result C# gives past that point is an error in Rust, written out as decided. This covers any C#
  answer that depends on a time whose start or end lies past jiff's last moment, an all-day event starting on
  31 December 9999 included; where C#'s answer is representable, Rust gives it (a search window or a year ahead ends at
  jiff's last moment instead of failing).
- 2026-12-08, decided by the project owner: at the year 1, where C# throws only because a time falls before .NET's
  first moment (on a clock behind UTC, or through `EventTime.EarliestUtc` for an all-day event on 1 January of the year
  1), the Rust port returns its normal results instead. Copying the throw would change the shared date code in every
  module for dates no calendar has. Each such case is written out as decided.
- 2026-12-08, decided by the project owner: in the year 9999, Ical.Net loses yearly occurrences depending on where a
  search starts (a yearly event on 29 June 9999 isn't found from mid-May, but is from 1 January); the Rust port finds
  them. Each such case is written out as decided, and the C# behaviour is in section 7.
- 2026-12-08, decided by the project owner: the year-1 rule above covers reminders too. Where C# throws because a
  reminder would fire before .NET's first moment, or because sorting new invitations reads an all-day invitation on
  1 January of the year 1 through `EventTime.EarliestUtc`, the Rust port gives the reminder or invitation as usual.
  Each such case is written out as decided.
- 2026-12-08, decided by the project owner: the year-9999 rule above covers occurrences of any repeat rule that
  Ical.Net loses there, not only yearly ones (it also loses weekly all-day occurrences in late December 9999). Each
  such case is written out as decided.
- 2026-12-08, decided by the project owner: the year-1 rule above also covers search results C# gets wrong without
  throwing, because a time it reads internally falls before .NET's first moment: it leaves out a repeating event whose
  look back runs before the year 1, and gives a series that starts before the year 1 on its own clock a zero-length
  occurrence at the wrong time. The Rust port gives the real results. Each such case is written out as decided.
- 2026-12-08, decided by the project owner: when search looks ahead and its window ends at jiff's last moment, the Rust
  port shows what it finds before that, as for any window; a series whose next occurrence lies past jiff's last moment
  then shows its last past occurrence, where C# shows the next one (an error would also hit searches where C# shows
  the past occurrence too, since the Rust port can't tell an occurrence past its end exists).
- 2026-12-08, decided by the project owner: a repeating event whose UNTIL is dated 31 December 9999, in any zone, timed
  or all-day, shows as usual, as it would with an UNTIL on 30 December; C# shows nothing for the whole series. An UNTIL
  past jiff's last moment ends nothing the Rust port can hold. The cases are written out as decided in
  `crates/dayflower-core/tests/corpus_recurrence.rs`, each checked against C#'s output for the same series ending on
  30 December.
- 2026-12-08, decided by the project owner: invitations follow the look-ahead rule above. The year ahead ends at jiff's
  last moment, and an invitation whose only occurrence ahead lies past it isn't open, where C# announces it.
- 2026-12-08, decided by the project owner, for the sync engine and what it talks to:
  - the Rust app talks to providers and the cache with plain calls that wait for their answer, run on a background
    thread, not async tasks. The interfaces are ordinary traits, Core has no async runtime, and cancelling is a shared
    flag the provider checks, so a request already sent finishes or times out first (C# can drop it at once);
  - step 2 defines only the parts of `ICalendarProvider`, `ICalendarConnection`, `ICalendarStore` and `ISecretProtector`
    that the sync engine uses; the rest come with the code that implements and tests them, in steps 3 (cache) and 4
    (Google), and `crates/dayflower-core/PORTING.md` lists them as coming there;
  - the engine is checked against call traces recorded from the C# engine run against scripted stand-ins
    (`tests/corpus/sync.json`): every call to the cache, the connection, the secret protector and the clock, in order,
    with its arguments and the answer or exception, and each step's report or escaping exception. The Rust test
    answers the same calls with the recorded answers. The 8 C# tests are ported too.
- 2026-12-08, decided by the project owner: once a sync is cancelled (the app quitting), nothing more is read from or
  saved to the cache, as in C#, whose cache refuses every command then; an answer that arrives after quitting isn't
  saved. The engine checks the token before each cache call, so the cache trait takes none.
- 2026-12-09, decided by the project owner, for the cache: the Rust app reads a cache the C# app wrote, but the C#
  app needn't open one the Rust app wrote (no going back after the update). The Rust app still writes the C# format,
  since every existing file holds the C# app's rows. A value only a later version could write (an account state,
  calendar access or reminder method the Rust app doesn't know) makes reading the accounts or calendars fail (the
  file still opens; confirmed by the owner the same day), where C# keeps the unknown number.
- 2026-12-09, decided by the project owner: the cache's event query takes its window as moments, without the time
  zone it was asked in. C# adds the 28 hours of its window on that zone's clock, so ahead of UTC it throws up to 14
  hours before the end of 9999 where the Rust cache answers; at the year 1 the year-1 rule above already applies.
- 2026-12-09, decided by the project owner: an empty entry in a calendar's saved reminders (`null`, which the C# app
  never writes; C# keeps it and would fail later, when it plans that calendar's reminders) makes reading the
  calendars fail, as for an unknown value above.
- 2026-12-09, decided by the project owner, for Google: what Google's API reference says it sends is read exactly as
  the C# app reads it. Input outside that (a time without its offset from UTC, a number with decimals where a whole
  one belongs, broken text and the like), in a fresh answer or an event already in the cache, may be refused: the
  event is skipped as unreadable, or the sync step fails as for a broken answer, where C# sometimes reads it (a time
  without an offset in the PC's own time zone, for instance). It's never read as something different. Each such case
  is written out in the Google crate's `PORTING.md`.
- 2026-12-09, decided by the project owner: the headers the HTTP code adds by itself (the user agent's version
  text, keep-alive and the like) may differ from C#'s. Method, address, query, the access token, the content type
  and the body are compared, the body as exact text.
- 2026-12-09, decided by the project owner: the Rust app follows a proxy set in the `HTTPS_PROXY`, `HTTP_PROXY` or
  `ALL_PROXY` environment variable (with `NO_PROXY`) ahead of Windows' settings, as the C# app's HttpClient does.
  Under the rule above ("as C# does, or refused"), a proxy Windows' connection can't use (SOCKS, a secure connection
  to the proxy, the user's own Windows sign-in, a user name or password beyond ASCII) fails the requests that would
  go through it, and a value .NET reads in a way not followed (an IP address written as one number, a host with a
  path, a leading space and the like) fails every request. Each refused case is in the Google crate's `PORTING.md`.
- 2026-12-09, decided by the project owner: a proxy from Windows' own settings (set by hand, detected or set by a
  script) that asks for the user's Windows sign-in (NTLM or Negotiate) gets it, as Windows' connection gives it by
  itself to a proxy it takes for a local one. The C# app never sends it, so it can't get through such a proxy. A
  proxy from the environment variables never gets it, as in the C# app.
- 2026-12-10, decided by the project owner, for step 5: both dev tools run over the real calendar on copies of the
  app's cache, on the owner's PC only, so the app's own copy is never touched. Their output, counts and differences
  go to the owner and never into the repo, commits or pull requests; a difference that needs a fix becomes a
  made-up golden case. Both tools are built there with Dayflower's real OAuth client, read from the owner's own
  `google-oauth.local.props`, which never enters the repo. The live write test (`edit-test`) runs on the owner's
  personal Google account rather than a separate test account; its throwaway events, a month ahead and without
  guests or notifications, are deleted at the end.
- 2026-12-10, decided by the project owner, for the dev tool: it always writes UTF-8, where the C# tool writes the
  console's code page and loses letters it lacks (such as "Ś", printed as "S"); and it prints how long a sync
  took with a point ("3.0 s") where the C# tool uses the PC's decimal separator ("3,0 s").
- 2026-12-10, decided by the project owner, for step 6 (questions 1 and 2): the MSIX build isn't ported; the Rust app
  ships only as the installer's (Velopack) program, and the C# MSIX build goes with the rest of the C# code at
  cut-over. The clean-ups for betas before 0.7.0 aren't ported either: pointing shortcuts back from a dated icon
  (`TaskbarIdentity`) and deleting the Temp folder of icons on uninstall (`InstallerSteps`). Every copy that ran 0.7.0
  already did the first.
- 2026-12-10, decided by the project owner (question 3): the display language's day and month names, its calendar
  and the regional date formats come from Windows' own ICU, the data .NET reads on Windows, with the regional
  settings the user changed read where .NET reads them. The Rust text is compared with the C# app's before it's
  relied on. Mac and Linux get their own source later.
- 2026-12-10, decided by the project owner (question 5): the PC's own time zone, used to show times and to turn a
  clock time on screen into a moment, follows Windows' rules for that zone, so times, the "now" line and reminders
  agree with the taskbar clock where Windows' data is behind IANA's. Events' own zones (repeats, editing) keep IANA's
  rules. This changes the 2026-12-07 decision above for the PC's own zone only.
- 2026-12-10, decided by the project owner, for step 6's checks: test copies of both apps, under their own app ID
  (`DayflowerTest`), run on the owner's PC next to the real install, whose data they never touch. They're built with
  Dayflower's real OAuth client from the owner's `google-oauth.local.props`, never in the repo, and uninstalled at
  the end of step 6. The owner signs them in to the owner's personal Google account; they're never seeded from the
  real data folder, and their test events go on a far-off day and are deleted afterwards. Notification clicks and
  the other hand checks are done during step 6; the invitation alert, which needs an invitation from another account,
  stays in the owner's full check after the port.
- 2026-12-10, decided by the project owner, for step 6's end: the step 1 window shows the real calendar, meaning the
  week view with real events, dragging to move and resize saved to Google, and the details with Join, so reminders,
  sync and saving edits are checked in the running app. The other screens come in step 7.
- 2026-12-11, decided by the project owner, adding to the entry above: step 6 also brings these pieces of the C#
  window into the step 1 window, ahead of step 7, so the checks run on real data: Add account (signing in through
  the browser), Today, Previous and Next, the questions saving a drag asks (which occurrences of a repeating event,
  whether to email guests), the error messages, and closing the window keeping Dayflower running in the background.
  A notification click that opens a day shows that day's week until the Day view comes in step 7.
- 2026-12-11, measured: a zone built in Rust from Windows' own data, read as .NET reads it, gave .NET's offsets in
  all 144 Windows zones on the owner's PC, at all 10,864 changes from 1970 to 2061, also with Windows' daylight-saving
  switch off as .NET builds such a zone (what the taskbar clock does with the switch off isn't checked yet). That
  data now also keeps summer time in British Columbia and Alberta from November 2026, so the list of zones where
  Windows is behind IANA in the 2026-12-07 entry may be out of date (not compared line by line). .NET's offsets and Windows' own conversion (the taskbar clock's) differ in 18 past moments, all before
  2026, nearly all an hour around a new year (parts of Russia between 2009 and 2020, Libya 2011, Samoa 2011, a day
  there, North Korea 2014, Venezuela 2007, Morocco 2025, Turks and Caicos 2018, Sao Tome 2018), and agree everywhere
  from 2026 on. Windows' day and month names, calendars and formats, read through ICU as .NET reads them, gave .NET's
  values for all 890 cultures .NET lists and all 928 Windows names, with and without the user's own settings: 0 of
  249,190 values differ.
- 2026-12-11, decided by the project owner (time zones, after the measurement above): the PC's own zone follows
  Windows' own conversion, the taskbar clock's, also in those 18 past moments, where the C# app follows .NET's
  reading. Turning a clock time on screen into a moment gives the moment the C# app gives (`TimeZones.At`, .NET's
  reading of local times), also there.
- 2026-12-11, decided by the project owner (calendars): the calendars a user can choose in Windows' regional
  settings that the C# app then writes dates in (Japanese, Taiwan, Korean, Hebrew and Hijri other than Umm al-Qura)
  are added to Core, so the Rust app writes them as the C# app does, checked with golden files recorded from C#. No
  language uses them unless the user picks them, with the display language the same as the regional format. Checked
  against tables recorded out of .NET (each calendar's every day in its range, Hijri with each adjustment) and every
  pattern the app writes, 0 different; Hijri dates follow .NET's arithmetic step by step, Hebrew dates are worked out
  from the calendar's own rules. The Japanese era list (from ICU, cut as .NET cuts it) and the Hijri adjustment (the
  user's `AddHijriDate`) are inputs the Windows crate reads as .NET does.
- 2026-12-11, decided by the project owner (regional settings): for a regional format whose name ICU writes
  differently from Windows (Valencian Catalan, `ca-ES-valencia`) or with an alternate sort order (14, such as
  `es-ES_tradnl`), the Rust app reads the user's own regional settings, where .NET ignores them and uses the
  format's defaults.
  The same rule also reaches `x-IV_mathan`, an alternate sort of the invariant format that can only be named, not
  picked in Windows' settings (confirmed by the owner on 2026-12-11).
- 2026-12-11, decided by the project owner (C# bugs): the six app-service bugs listed in section 7 ("C# bugs in the
  app services") are fixed in the Rust port, each with a test, and each is a decided difference from the C# app.
- 2026-12-11, decided by the project owner (how fix 2 behaves): the reminders are planned four weeks and a day
  ahead, Google's longest reminder, so each fires at its own time; the first start after the update, or after the PC
  was off for days, shows once each reminder of the next four weeks that came due meanwhile, as the C# app already
  does for those it planned.
- 2026-12-11, decided by the project owner (step 6's checks, changing the 2026-12-10 entry): test events for the
  starting-now alert, Join from a reminder and reminders with the window closed may be a few minutes ahead on the day
  of the check, in the owner's personal account only, without guests, and deleted right after each check. The
  update applied after quitting is checked in step 7, with the Settings page's Quit; step 6 checks the other two
  (restart to update, and an update at the next start).
- 2026-12-11, correcting the entry above: "Restart to update" is a button on the Settings page too, so it is also
  checked in step 7. Step 6 checks the update applied at the next start. (The question put to the owner said step 6
  would check restart to update; that was wrong.)
- 2026-12-11, decided by the project owner (how the fixes in section 7 behave): after a sync pass that fails, the
  status line reads "Couldn't sync at {time}. See the log."; invitations that arrived while the main calendar was
  hidden are announced when it's shown again; an invitation whose event can't be read shows the existing
  "Invitation not found" notice and opens the window without moving to a day; while a sign-in waits in the browser,
  Add account and Sign in are disabled.
- 2026-12-11, decided by the project owner (differences accepted, each written out in the services crate's
  `PORTING.md`): error dialogs give the Rust app's own wording of a technical error where the C# app shows .NET's;
  the calendars in the new-event list sort in the fixed order decided on 2026-12-07 for city search; a settings value
  the C# app never writes, put in by hand, reads as that setting's default; where the C# app would end on an error
  in background work (a timer, a call nobody waits for), the Rust app logs it and carries on; a change of the PC's
  time zone shows at once, where the C# app shows it at its next sync.
- 2026-12-11, decided by the project owner (hand-edited files, extending the settings rule above): a world-clock list
  in settings.json with a broken entry (an empty entry, zone or label) reads as an empty list; reminders.json or
  invitations.json holding values the C# app never writes (empty entries, a time without its offset, another text
  encoding) reads as empty, as if nothing had been shown or known yet. Under the same rule, a settings value written
  in a form the C# app never writes (such as a whole number written "-0.0") reads as that setting's default, and a
  settings.json in a text encoding the C# app never writes (UTF-32) reads as all the defaults.
- 2026-12-11, decided by the project owner (Windows identity): a second start gives up after 5 seconds when the
  running copy holds the lock but doesn't answer, where the C# app waits with no limit; uninstalling carries on past
  a step that fails and retries deleting the data folder on any error, where the C# app stops at the first failure
  and retries only some; and uninstalling removes the notification ID's key and its activator's key each on its own,
  where the C# app's Windows App SDK removes neither when the activator's key is already broken.
- 2026-12-11, decided by the project owner (updates): the Rust app downloads updates through Windows' own connection
  (WinHTTP), as it reaches Google (2026-12-09), so a company proxy and Windows' certificates work as they do for the
  C# app's updates. Velopack's Rust library keeps the install, uninstall and update steps, given an update source of
  our own over WinHTTP that follows Velopack's GitHub source; `DAYFLOWER_UPDATE_SOURCE`, for testing, keeps
  Velopack's own folder and web sources. The library's own connection would ignore both.
- 2026-12-11, decided by the project owner (toolchain): the Build Tools' C++ Clang compiler is installed on the
  owner's PC so the ARM64 version builds with the velopack crate (its encryption code needs clang).
- 2026-12-12, decided by the project owner (before the step 1 window shows real data): a Rust build that wasn't
  installed (a development build) keeps its data in its own folder, `%AppData%\DayflowerDev`, where the C# app's
  development builds share the installed app's; the controls of the step 1 window that the step 6 list didn't name
  (Delete in an event's details, showing and hiding calendars, Remove account, Sign in again, answering invitations
  from a notification) work as in the C# app, with the same questions; and for the side-by-side checks the Rust test
  copy is installed under its own app ID, `DayflowerTestRust`, next to the C# one's `DayflowerTest`, changing the
  2026-12-10 entry.
- 2026-12-11, decided by the project owner (notifications, after recording the C# app's payloads from the Windows
  App SDK 2.6.5 it ships): the Snooze choices are listed 1, 5, 10 and 15 minutes, then "Until it starts", where the
  C# app's list comes out sorted as text (1, 10, 15, 5 minutes); and a reminder whose Join label holds `&`, `<` or
  `'`, or whose text holds a control character other than tab, line feed and carriage return, is shown (the label
  escaped, the control characters dropped), where the C# app's notification builder throws and the reminder is never
  shown.

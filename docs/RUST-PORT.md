# Dayflower in Rust: port plan and parity contract

Dayflower is being rewritten in Rust. This file is the agreement the port is checked against: what has to stay the
same, how that's measured, and the order the work goes in. It changes only on purpose, with a dated line in
[Contract changes](#8-contract-changes).

Status: planned on 2026-12-03. 0.7.0 shipped from the C# app the same day, and step 0 (toolchain, workspace and CI)
is done. Step 1, the Slint trial, ended the same day with Slint chosen; step 2 is next.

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
| Toolchain | Stable Rust with the MSVC target, which needs Microsoft's C++ Build Tools (command line only, no Visual Studio). Installed when step 0 starts. Packing the installer still uses Velopack's `vpk`, which needs the .NET SDK on the build machine; the app itself ships without .NET. |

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
| 5 | Rust dev tool: `stats`, `sync`, `audit`, `compare`, `meetings`, `edit-test` | `tools/Dayflower.DevTool`, ~0.5k | The live checks pass on a test account; the real-calendar diff has run, every difference is triaged and the counts are reported |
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

1. The MSIX build kept "for a possible Microsoft Store listing": port it, or drop it? (Before step 6.)
2. Clean-ups that only fix early betas, such as the Temp folder of dated icons and shortcuts pointed at them (the code
   already says to drop them once no copy that old is left): port them, or drop them? (Before step 6.)

## 7. Follow-ups

Bugs and improvements found during the port, fixed after parity.

- **winit workaround to drop (found in step 1, 2026-12-03).** winit 0.30 ignores the rect Windows suggests when a
  window moves between screens with different scaling, which left the window stuck between a 100% and a 125% screen on
  Win+arrow. `crates/dayflower/src/platform.rs` hooks the window's messages to apply Windows' rect instead. Remove it
  once Slint ships a winit that uses the suggested rect, then recheck Win+arrow, Win+Shift+arrow, dragging and a
  maximised move between two such screens.

## 8. Contract changes

Dated changes to this contract and why.

- 2026-12-03: `record-corpus` moved from step 0 to the start of step 2, built one module at a time, because the
  golden files' shape is only settled once a Rust test reads them. The rule that a module's golden files come first
  is unchanged.

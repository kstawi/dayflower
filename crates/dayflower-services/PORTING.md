# Porting notes: the app services to `dayflower-services`

Part of step 6 of [docs/RUST-PORT.md](../../docs/RUST-PORT.md): what `src/Dayflower.App/Services` and
`src/Dayflower.App/Calendar` do in the C# app, without Windows, so it builds and is tested on any system. The parity
contract (section 2 of the plan) compares the app services with one scripted run on a test install; logic that can be
separated from Windows gets golden cases recorded from the C# code. The C# services have no tests of their own: each
behaviour here was read from the C# source and is pinned by a Rust test that cites it.

Windows reaches the services through the traits in `platform` (the coordinator's seam): the clock, the PC's zone, the
network, the browser and notifications. The window reaches them through `actions::Dialogs` (the questions an edit
asks, the error dialog, the editor) and `Culture` (date and time texts, which the app takes from Core). The services
keep no timers and read no clock of their own: the app's timers call in, and the time comes from `Platform`.

## Items

| C# | Rust (`src`) | Notes |
|---|---|---|
| `Services/AppSettings.cs`: `AppSettings`, `AppTheme`, `WorldClockEntry` | `settings::{AppSettings, Theme, WorldClockEntry, Settings}` | The file as C# writes it (indented, Windows line ends, camelCase, the theme by name, `null`s written, System.Text.Json's escaping) and reads it (names exactly as written, unknown names ignored, the last of a name twice wins, the theme by name in any case, by number, or as numbers and names joined by commas; a value of the wrong kind makes the whole file read as the defaults). Decoded as `File.ReadAllText` decodes: a UTF-8 or UTF-16 byte-order mark, bytes that aren't UTF-8 replaced. `Settings` is the shared copy: `change` sets and saves, as setting a property and calling `Save`; `SaveAndApply`'s `Changed` event is the app's, which replans and reloads after a change. |
| `ReminderScheduler.ReminderState` (private) | `state::ReminderState` | reminders.json: `{"Shown":{...},"Snoozed":{...}}`, compact, each moment in its own offset as .NET writes a `DateTimeOffset` (ticks, trailing zeros dropped, the offset always written and its `+` not escaped), read as System.Text.Json reads one (with or without seconds and fraction, `Z` or an offset of up to 14 hours, in the years 1 to 9999). Kept in key order, which may differ from C#'s (fine: section 2). |
| `InvitationWatcher.State` (private) | `state::InvitationState` | invitations.json: `{"Known":[...],"Seeded":[...]}`, written in the order C#'s sets enumerate after `InvitationWatch.FindNew` refills them: the order the open invitations and the synced accounts come in. |
| `ReminderScheduler` | `reminders::ReminderScheduler` | `start` (replan, then check), `replan` (a panic in it is logged and the next replan runs, as C# logs what a replan throws and lets go of its flag in `finally`), `check_due` (the app's ten-second timer), `handle` (Join and Snooze), `find`. What's due is worked out under the scheduler's plan and state locks and shown, and the file written, after letting go of them (`Notifier` must not wait on the window's thread). One check runs at a time, as C#'s timer ran them one after another on the window's thread: a check that finds one running returns, and the next tick catches up (review 2, finding 1: `two_checks_at_once_show_a_reminder_once`); `find` and `handle` don't wait for a check, and a snooze clicked while a check shows is kept, as C# runs clicks and checks one after another (review 3, finding 1: `a_snooze_clicked_while_a_check_shows_is_kept`); a check after one that panicked runs (`a_check_after_one_that_panicked_still_runs`). The file is written only if no newer save was written first (`an_older_save_doesnt_overwrite_a_newer_one`). Plans with Core's `reminder_planner::plan` and `due`. The notification text is `when`, a copy of C#'s `When`: minutes counted on the PC's clock and rounded half to even as `Math.Round`, the date and time texts from `Culture`. `id_of` is `IdOf`. The snooze time is `snooze_until`: "Until it starts" reads the start's clock time as `new DateTimeOffset(DateTime)` does (`local_moment`, and for a skipped time the offset before the change, .NET's standard offset there); the minutes are read as `int.TryParse`. Three bugs fixed, below. |
| `InvitationWatcher` | `invitations::InvitationWatcher` | `check` (after each sync), `respond` (Accept, Maybe, Decline from a notification; a series for all its occurrences, the note kept), `find_day`. Uses Core's `invitation_watch::find_new`. Two bugs fixed, below; an invitation that isn't there opens quietly, as in C#. |
| `SyncCoordinator` | `sync::{SyncCoordinator, SyncListener, SyncWait, SyncFailure}` | One sync at a time on a thread of its own (C#'s `Task.Run`), requests meanwhile folded into one more pass, `sync_now` waitable as C#'s returned task. The pass is a closure (the app passes `SyncEngine::sync_all`); `start`, `request` (the app's two-minute timer), `on_window_activated` (30 seconds after the last good pass), `on_network_changed` (if online), `shutdown`. Before each pass, `Platform::forget_zone`, as C# calls `TimeZoneInfo.ClearCachedData` (`SyncCoordinator.cs:106`). `Started` and `Completed` are `SyncListener`, called on the sync's thread; a panic in either is logged and the sync goes on, as C# logs what a handler throws, and a run ends (so later requests sync and waits return) however its thread leaves, as C# resets its flag in `finally`. A pass that fails is reported (a bug fixed, below), one that panics too (`SyncFailure::Panicked`). |
| `EventEditService`, `EditFailedException`, `KnownPerson` | `edits::{EventEditService, EditFailed, KnownPerson}` | `create`, `update`, `delete`, `respond`: offline check first (no sync after it), then the account's connection (kept per account, made again when its saved sign-in changes), the change, the cache (`apply_local_changes`), and a sync requested whatever happened. Errors worded as C#'s catch blocks: sign-in needed (and the account marked), Google's 403, 404 or 410, other refusals ("Google says: …" after the first ": " of its message, or the fallback), offline; anything else "Something went wrong" with its text. `free_busy` and `known_people` (±180 days, addresses ignoring case as .NET's `OrdinalIgnoreCase`, first spelling and latest name, most frequent first, kept until a change). |
| `JoinService` | `calendar_data::CalendarItem::join` | Opens the meeting as the given account, or the primary copy's; failures are only logged. |
| `Calendar/CalendarDataService.cs` | `calendar_data::{CalendarData, DataError}` | `load` (the days on the PC's clock read through `local_moment`, the visible calendars' events, Core's resolver, declined ones left out unless shown, Core's merger in account order, spans on the PC's clock, colours, the overlap filter) and `search` (the whole cache indexed once, 1970 to 2200, until `invalidate_search`; upcoming soonest first, then past latest first, on the PC's clock). Where C# throws, a `DataError`. |
| `Calendar/CalendarItem.cs`: `CalendarItem`, `CalendarCopy` | `calendar_data::{CalendarItem, ItemCopy, Occurrence}` | Owned, so an item outlives its load: each copy holds its occurrence (C#'s `MergedOccurrence` borrows the parsed events in Rust). Only the services make items (`copies()` is never empty). `title`, `my_response`, `is_repeating`, `accounts`, `editable_copy`, `deletable_copy`, `respondable_copy`, `is_joinable`, and the meeting from whichever copy has one. |
| `CalendarItemViewModel.ParseColor` | `parse_color`, `Rgb` | `NumberStyles.HexNumber` after the "#": white space either side, NULs at the end. |
| `Calendar/EventActions.cs` | `actions::EventActions` | `writable_calendars`, `default_calendar`, `new_event`, `create`, `edit`, `move_event`, `delete`, `respond`, `respond_with_note`, `is_online`, the working callback (C#'s `WorkingChanged`; its count and the callback share a lock, so the bar can't go out while another change starts; a change counts down however it ends, a panic included, as C# does in `finally`: `a_panic_during_a_change_takes_the_saving_bar_down`). The questions in C#'s order and with its titles, through `Dialogs`; a drag's clock times read through `local_moment`, in the event's own zone or the PC's (`local_zone_id`). |
| `Views/EditPrompts.cs`, `EventEditor` (the parts `EventActions` uses) | `actions::{Dialogs, EditorSession, EditorSetup, EditorCalendar, NewEventDraft, EditorResult, GuestNotice}` | The window implements `Dialogs`; each method waits for the user. `EditorCalendar` has what `EventActions` uses; its `HasWorkspaceTypes` and `ToString` come with the editor in step 7. |
| `ViewModels/AccountsViewModel.cs`: `AccountsViewModel`, `AccountItemViewModel`, `CalendarItemViewModel` | `accounts::{Accounts, AccountsView, AccountView, CalendarView, Message, Severity}` | `load` (the list rebuilt only when what it shows changed, then the calendars-changed callback), `add_account`, `sign_in_again`, `cancel_sign_in`, `remove` (confirm, revoke for at most ten seconds, forget), `set_calendar_visible`, `sync_started`, `sync_completed` (the status line), `hide_message`. The window draws `view()`; the six-second message hide is the window's timer calling `hide_message` with the message's number. |
| `TimeText.LongDate`, `TimeRange`, `DateTime.ToString("t")` | `Culture` | Inputs from the app (Core's display module). `long_date` takes today, which C# reads itself. |

Not ported here: `NotificationService`, `UpdateService`, `StartupService`, `InstallerSteps`, `TaskbarIdentity`,
`AppIdentity` and `AppPaths` (the Windows crate), `TimeZones` (the PC's zone: `Platform`), `AppServices.Create` and
`App.xaml.cs`'s wiring (the app). The cache statistics `AccountsViewModel` reads on every load
(`AccountsViewModel.cs:228-231`) are only visible with no accounts (`MainWindow.xaml:401`), when the fixed "Add a
Google account to get started" text shows instead, so they aren't read.

## Golden files

Recorded by `dayflower-dev record-corpus` (`tools/Dayflower.DevTool/CorpusApp.cs`). The DevTool doesn't reference
the app, and the state classes are private, so the recorder copies the three file shapes (and the settings
serializer's options) and calls the real System.Text.Json; the logic cases call copies of the C# methods, each named
after what it copies.

| File | Recorded from | Cases | Rust test | Compared / different |
|---|---|---|---|---|
| `tests/corpus/app-settings.json` | A copy of `AppSettings`' properties and options, the real serializer: 5 written (every code point to U+00FF and more in each kind of text), 100 read (as `Load` reads: names, types, numbers, the theme's forms, world clocks, broken files, byte-order marks) | 105 | `src/tests/golden.rs` | 105 / 11 (decided) |
| `tests/corpus/app-state.json` | Copies of the two state classes, the real serializer: reminders.json 44 (moments with fractions and offsets, escaping in keys, 32 moment values read), invitations.json 13 (the sets' order after `FindNew` refills them) | 57 | `src/tests/golden.rs` | 57 / 5 (decided) |
| `tests/corpus/app-logic.json` | Copies of `IdOf` (6 keys), `When` with TimeText's two calls as markers (57: half-minute ties, ±1 minute, midnight, the year's end, all-day), the snooze time with a named zone for the PC's (27: every choice, the one-minute edge, clock changes in Warsaw, Santiago's midnight, Lord Howe's half hour), `ParseColor` (28) | 118 | `src/tests/golden.rs` | 118 / 0 |

A moment without an offset (or a bare date) in reminders.json is read on the PC's own clock by .NET, so it isn't
recorded: the file would depend on the PC that recorded it. Rust refuses it (a hand edit; see below).

## Tests

The C# services have no tests. The Rust tests (`src/tests`, 95; 2 more each in `json.rs` and `state.rs`) drive
each service through stand-ins for Windows (clock, zone with .NET's reading of local times, network, browser,
notifications), the provider (events parsed from registered payloads, scripted answers and sign-ins) and the window
(scripted dialogs and editor), over the real SQLite cache in a temporary folder. They run on Linux.

| Module | Test file | What's pinned |
|---|---|---|
| `sync` | `sync.rs` (8) | folding requests into one more pass, the zone forgotten before each, `sync_now` waiting, the 30-second activation rule (a failed pass not counting), the network, a failed pass reported, quitting, a listener that panics, a pass that panics |
| `edits` | `edits.rs` (10) | cache and sync after a change, offline, every error's wording, sign-in needed marking the account, no saved sign-in, a secret that can't be read, the connection per account, each kind of change, known people, free/busy |
| `calendar_data` | `calendar_data.rs` (7) | visible calendars, declined ones, merging, unreadable events, the PC's days and clock, colours, what an item allows, Join and its lead time, search order and its index, upcoming and past on the PC's clock across a clock change |
| `reminders` | `reminders.rs` (27) | minutes on the PC's clock across a clock change, once when due, the "starting now" alert, the toast's content and settings, catching up with the latest, restarts, declined events, snoozing, a new reminder replacing a snooze, Join, forgetting what no plan can reach, snooze until the event's last minute, a replan that panics, a click while a reminder shows, two checks at once, a check after one that panicked, a snooze clicked while a check shows, an older save after a newer one, and the fixes below |
| `invitations` | `invitations.rs` (9) | seeding, announcing with the text, a series' next occurrence, the setting, five and a notice, accounts not synced, answering, the day, one not there opening quietly, and the fixes below |
| `actions` | `actions.rs` (20) | dragging in the event's zone or the PC's, written with the offset C# gives (a skipped time read an hour on), all-day drags, past the last date, the scope and guest questions in order, offline and failures, deleting, declining an invitation, answering with and without a note, creating, the default calendar and the list's order, the editor's draft and re-showing, editing a changed occurrence (and one whose series can't be read), an edit whose calendar isn't found, guest notices, the saving bar while two changes overlap, after a change that panics, and when hiding it panics during that |
| `accounts` | `accounts.rs` (11) | the list and its rebuilds, adding and signing in again, why a sign-in didn't finish, cancelling and the time limit, a second sign-in, a sign-in that panics (in its first callback, in loading, and in ending during that), removing, the status line, the message bar |
| `json` | `json.rs` (2) | a negative zero reading as the setting's default, file decoding |
| `state` | `state.rs` (2) | a time without its offset, and a UTF-32 file, reading as empty |
| golden | `golden.rs` (3) | the three files above |

## Decided differences

C# bugs fixed in Rust by decision (section 7, "C# bugs in the app services"; section 8, 2026-12-11: "the six
app-service bugs listed in section 7 ... are fixed in the Rust port, each with a test, and each is a decided
difference from the C# app"). Each test fails on the C# behaviour:

1. A shown reminder is forgotten only when both of these hold (chosen with the coordinator on 2026-12-11, review 1,
   finding 3):
   - it fired before the plan's earliest reach, yesterday's start less four weeks (Google's longest reminder). Until
     then it's kept even while its event isn't planned, so hiding and showing its calendar doesn't repeat it
     (`a_reminder_isnt_shown_again_after_its_calendar_is_hidden_and_shown`);
   - and it isn't planned now. An event under way for longer than the reach stays planned, and so remembered, while
     its reminder is still due; the time rule alone would forget it at the next save and show it every ten seconds
     again (`a_reminder_of_an_event_running_for_months_shows_once`).

   C# forgot a shown reminder after three days, at the very save that remembered it, and showed it every ten seconds
   until the event ended (`a_reminder_that_fired_days_ago_shows_once`; forgetting past the reach:
   `shown_reminders_are_forgotten_once_no_plan_can_reach_them`).

   Left, as decided (2026-12-11, review 2, finding 4: keep the rule and document it): a save forgets a reminder that
   fired more than four weeks before yesterday's start if its event isn't planned at that moment, even while the event
   is still under way; when the event is planned again, its reminder shows once more. That happens:
   - when its calendar is hidden across a save (a snooze, or another reminder shown) and shown again. With a
     ten-minute reminder, that's an event under way for more than about four weeks; with a four-week reminder, any
     event that started before yesterday and hasn't ended;
   - when a save is made while the plan is still empty, which only a snooze that ran out does: at start-up, when
     `start`'s replan was dropped because a sync's replan was running (a quirk kept, below), or after the first replan
     failed.
2. Decided 2026-12-11 (how fix 2 behaves): "the reminders are planned four weeks and a day ahead, Google's longest
   reminder, so each fires at its own time; the first start after the update, or after the PC was off for days, shows
   once each reminder of the next four weeks that came due meanwhile, as the C# app already does for those it
   planned." Google takes pop-up reminders up to 40,320 minutes (four weeks) before an event (its API reference; the
   C# editor's limit too, `EventEditor.cs:1288`). The plan runs from yesterday up to, not including, today plus 30
   days, so the last planned day is today plus 29: four weeks and a day, as the entry says, even where a spring clock
   change puts a four-week reminder's day 29 days before its event's (review
   1, finding 4: `a_four_week_reminder_fires_on_time_across_the_spring_change`); C# planned three
   (`a_reminder_a_week_ahead_fires_a_week_ahead`, and the start-up catch-up,
   `the_first_start_catches_up_reminders_csharp_never_planned`). Fix 1 is what keeps reminders fired weeks ahead from
   coming back.
3. A reminder is remembered as shown only once its notification was shown; one that failed is tried again at each
   ten-second check, its failure logged once (`a_reminder_that_wasnt_shown_is_tried_again`). The same for a snooze that
   ran out (`a_snoozed_reminder_that_wasnt_shown_is_tried_again`): "a reminder that wasn't shown is tried again". The
   seam tells a notification that will never show as it is (`NotifyError::Never`) from one that may later
   (`Retry`); one that never will is dropped as C# drops any that fails, remembered as shown and logged
   (`a_reminder_that_will_never_show_is_dropped`).
4. A sync pass that fails is reported (`SyncListener::completed` with the error), so reminders, invitations and the
   view reload and the status line leaves "Syncing…" (`a_failed_pass_is_reported`); so is a pass that panics
   (`a_pass_that_panics_is_reported_as_failed`). Its wording, decided 2026-12-11:
   "after a sync pass that fails, the status line reads "Couldn't sync at {time}. See the log.""
   (`the_status_line_says_how_the_sync_went`). A failed pass doesn't count for the 30-second activation rule, as in
   C#.
5. Hiding the main calendar keeps what was known on it, so showing it again doesn't announce its invitations again;
   decided 2026-12-11: "invitations that arrived while the main calendar was hidden are announced when it's shown
   again" (`hiding_the_main_calendar_and_showing_it_again_announces_only_what_arrived_meanwhile`).
6. One sign-in at a time: decided 2026-12-11, "while a sign-in waits in the browser, Add account and Sign in are
   disabled" (`AccountsView::is_signing_in`, which the window uses to grey them; one asked for anyway is ignored,
   `a_second_sign_in_while_one_waits_is_ignored`). And decided the same day: "an invitation whose event can't be read
   shows the existing "Invitation not found" notice and opens the window without moving to a day"
   (`an_invitation_that_cant_be_read_is_not_found`): answering it, and opening it, show the notice; a cache failure
   or a repeat rule that can't be read is treated the same.

Differences accepted by the owner (section 8, 2026-12-11: "differences accepted, each written out in the services
crate's `PORTING.md`"):

- **Error wording.** "Error dialogs give the Rust app's own wording of a technical error where the C# app shows
  .NET's": "Something went wrong" after an edit and "Couldn't sign in" show the Rust error's text.
- **The new-event calendar list.** "The calendars in the new-event list sort in the fixed order decided on 2026-12-07
  for city search" (Core's `cities::invariant_order`: folded name, then name), where C# sorts by the user's culture
  ignoring case (`EventActions.cs:325`).
- **Hand-edited values.** "A settings value the C# app never writes, put in by hand, reads as that setting's default":
  a theme given as a number other than 0 to 2, or as names joined by commas, reads as "system" (C# keeps the number
  and writes it back); 7 golden cases.
- **Hand-edited files.** Decided by the project owner on 2026-12-11 (hand-edited files, extending the settings rule):
  "a world-clock list in settings.json with a broken entry (an empty entry, zone or label) reads as an empty list;
  reminders.json or invitations.json holding values the C# app never writes (empty entries, a time without its
  offset, another text encoding) reads as empty, as if nothing had been shown or known yet." So a `null` world-clock
  list, entry, zone or label makes the world clocks read as none (C# keeps the `null` and fails where it's used; 3
  golden cases); and a `null` dictionary, set or entry in a state file, a moment without an offset (which .NET reads on
  the PC's clock), or a UTF-32 file makes that file read as empty (C# keeps the `null`s and its next check fails). The
  state files' `null`s are 3 golden cases; these 6 are written out in `DECIDED` in `src/tests/golden.rs`. The time
  without an offset and the UTF-32 file are `state.rs`'s unit tests (the golden file records no time without an
  offset, as .NET would read it on the recording PC's clock).
- **Forms C# never writes.** The same entry, as extended on 2026-12-11: "under the same rule, a settings value written
  in a form the C# app never writes (such as a whole number written "-0.0") reads as that setting's default, and a
  settings.json in a text encoding the C# app never writes (UTF-32) reads as all the defaults." A negative zero for a
  whole number ("-0", "-0.0" or "-0e0", which serde_json reads as the same float) reads as that setting's default;
  .NET reads "-0" as 0 (1 golden case) and refuses the file for the other two (`json.rs`'s unit test). A UTF-32
  settings.json reads as all the defaults, where .NET reads it.
- **Background errors.** "Where the C# app would end on an error in background work (a timer, a call nobody waits
  for), the Rust app logs it and carries on": settings.json or a state file that can't be read for a reason other than
  an `IOException` (no permission, say) gives the defaults; a state file that can't be written; settings that can't be
  saved when creating an event (the event is still created); the cache failing while marking an account as needing
  sign-in after an edit (the edit's own message still shows); an account the cache can't remove; showing or hiding a
  calendar the cache refuses; a snooze past the year 9999; a panic in a sync listener or a replan (review 1, finding
  1). (A sync pass that fails or panics is logged and reported, as C# logs what a pass throws.) Also, a panic from
  the saving bar's callback as a change ends, or from the side pane's callback as a sign-in ends, after a change or
  sign-in that ended normally, is logged with its message and the change or sign-in counts as done (review 3,
  finding 3). C# raises these in `finally` (`EventActions.cs:296-302`, `AccountsViewModel.cs:156-158`): from Edit
  or Delete (an `async` handler with no catch, `EventDetailsView.cs:195-198`) the exception reaches
  `App.xaml.cs:33`, which logs it and lets the app end; from Add account or Sign in, CommunityToolkit.Mvvm's async
  command rethrows it (the toolkit's documented behaviour, not code in this repo); from a drag, C# catches it and
  carries on too (`MainWindow.xaml.cs:595-609`).
- **Zone changes.** "A change of the PC's time zone shows at once, where the C# app shows it at its next sync":
  `Platform::local_zone` is asked each time, where C# uses its cached zone until it drops it before a sync pass
  (`SyncCoordinator.cs:106`; the Rust coordinator still calls `Platform::forget_zone` there, so Windows' zone data is
  read again).

Earlier decisions that apply here:

- 2026-12-07, dates end at jiff's last moment: a moment in reminders.json past late on 30 December 9999 makes the file
  read as broken (2 golden cases, in `DECIDED`); the invitations' year ahead ends there; a drag to a clock time past it
  (`Platform::local_moment` gives none) isn't saved and snaps back, where C# saves it
  (`a_drag_past_the_last_date_there_is_snaps_back`); a view's day past it starts at jiff's last moment.
- 2026-12-08, providers and the cache are called with plain calls on a background thread, and cancelling is a flag: a
  revoke still waiting when an account is removed goes on in the background after the ten seconds, until it's answered
  or times out, where C# drops it at once; the removal doesn't wait for it.
- 2026-12-10 and 2026-12-11, the PC's zone: moments are shown on the PC's clock through `Platform::local_zone`
  (Windows' own conversion) and clock times read through `Platform::local_moment` (.NET's reading, `TimeZones.At`).
  Core's reminder planner places all-day events in the `TimeZone` it's given (`local_zone`); C# read local midnight
  as .NET reads it, which differs only in moments of 2025 and before, which the plan never reaches.

## Quirks kept

- The three C# oddities kept for parity (section 7): a replan asked for while one runs is dropped, not queued
  (`a_replan_asked_for_while_one_runs_is_dropped`); the signing-in bar stays up through the first sync, and
  "downloading calendars…" can stay until the next one (`an_added_account_is_saved_and_the_bar_stays_up_through_its_first_sync`);
  the last-used calendar is saved before the provider has the new event (`creating_remembers_the_calendar_even_when_it_fails`).
- Reminders never come for declined events, whatever "Show declined events" says (`declined_events_never_remind`).
- "Until it starts" goes through the start's clock time, so for an event starting in the first pass of a repeated
  autumn hour it snoozes until the second pass, as in C#.
- Invitation notifications are announced after the state is saved, so one that fails to show isn't tried again (the
  fixes are about reminders); a failure is logged.
- A due reminder without its item (only when the two disagree) is remembered as shown without a notification.
- A search whose index is older than the calendars fails (C#'s `KeyNotFoundException`) until the app drops the index.
- An edit's connection comes from the provider named before the account ID's ":"; the series of a changed occurrence
  is parsed by the provider the cache names (C# always uses Google's; there's only Google).
- The sign-in, and the revoke, use the provider "google", as C# uses `AppServices.Google`.

## Follow-ups

- For the app (step 6 wiring): build `AppServices`; call `ReminderScheduler::check_due` every ten seconds and
  `SyncCoordinator::request` every two minutes; pass Windows' network changes to `on_network_changed` and window
  activation to `on_window_activated`; fan `SyncListener::completed` out to the reminders (replan), the invitations
  (check), the side pane and the view, and `started` to the side pane; replan when settings or calendars change; route
  notification clicks as `App.xaml.cs:107-135` does (a click that opens a day shows that day's week until step 7,
  decided 2026-12-11; `find_day` and `find` give the day); show the "still running" notice once (`App.xaml.cs:137-146`);
  hide the message bar after six seconds; grey Add account and Sign in while `is_signing_in`; and implement `Dialogs`
  and `Culture`.
- Step 7: the editor (`Dialogs::open_editor`), with `EditorCalendar`'s editor-only members, free/busy and known people.
- Search takes no cancel, where C# passes one to skip wasted work while typing: the window drops stale results.

## Verification

Run on 2026-12-11, and again for review 3 on 2026-12-12, Windows x64:

- `cargo test -p dayflower-services`: 99 tests pass (92 service tests and 3 golden tests in `src/tests`, covering 280
  golden cases, 16 of them decided; 2 each in `json.rs` and `state.rs`), several runs in a row the same, and six
  copies of the test binary at once with 32 threads each (99 passed in each).
- Each test was seen failing. Before review 1, two rounds broke the code 88 times, each break run against the whole
  suite, and every test of that time failed under at least one; 5 more breaks hit the JSON writer and readers. Breaks
  first missed, and what changed so they're caught: the activation test asserted before a pass could start on its
  thread; the replan test hung instead of failing; the snooze-offer and delete tests lacked the boundary case; the
  cancel test couldn't tell a cancel from the time limit; the drag tests compared moments, not the offset Google gets;
  and declined events are kept from reminding in three places (the services' load and two checks in Core's planner),
  so only all three broken at once show it.
- After review 1 rewrote the due check, the prune, the sync run and the invitation reader, each of the six decided
  fixes was put back to C#'s behaviour again, against the whole suite, and each failed its own test: fix 1 (forgotten
  after 72 hours, planned or not) `a_reminder_that_fired_days_ago_shows_once` and three more; fix 2 (three days) the
  week-ahead, start-up catch-up and four-week tests; fix 3 (remembered whether shown or not) both "tried again"
  tests, and a `Never` retried fails `a_reminder_that_will_never_show_is_dropped`; fix 4 (no report for a failed pass)
  `a_failed_pass_is_reported`; fix 5 its hide-and-show test; fix 6a `a_second_sign_in_while_one_waits_is_ignored`,
  which first hung instead (its assertion fired while the first sign-in was held, and nothing let it go; it now
  asserts after letting go); fix 6b `an_invitation_that_cant_be_read_is_not_found`.
- Review 1's fixes: 17 more breaks, each run against the whole suite and each caught by its own test: a listener
  panic with neither guard, a panicking pass not reported, a panicking replan not caught, the prune without its
  planned guard and with the old three-day rule, 29 and 11 days ahead, a failed pass counted for activation, a time
  without an offset read as UTC, UTF-32 read, a lock held while showing, the saving bar told outside its lock,
  opening an unreadable invitation silently, negative offsets written as positive (which the golden write case now
  catches), and the three branches the review found untested. Two breaks needed fixing themselves: one didn't
  compile, and one held the lock to the end, so its own thread locked it twice.
- Review 2's fixes: 4 more breaks, each run against the whole suite and each caught by its own test: the check's
  one-at-a-time guard let go at once (`two_checks_at_once_show_a_reminder_once`; a first break, `let _ =`, is refused
  by the compiler), the saving bar counted down after the change instead of in a guard
  (`a_panic_during_a_change_takes_the_saving_bar_down`), the sign-in ended after it instead of in a guard
  (`a_panic_during_a_sign_in_ends_it`), and every save written whatever its number
  (`an_older_save_doesnt_overwrite_a_newer_one`, through a test-only hook between a check's save and its write).
- Review 3's fixes: 5 more breaks, each run against the whole suite: every shown reminder's snooze removed
  (`a_snooze_clicked_while_a_check_shows_is_kept`, which also fails on the code before the fix), a poisoned check
  lock read as running (`a_check_after_one_that_panicked_still_runs`), the sign-in's guard made after its first
  callback (`a_sign_in_whose_first_callback_panics_ends`), each failing its own test alone; and no `catch_unwind`
  in the saving bar's guard, or in the sign-in's, which aborts the test binary (`exit code: 0xc0000409`) in the
  whole suite and with `a_panic_hiding_the_saving_bar_during_another_doesnt_end_the_app` or
  `a_panic_ending_a_sign_in_during_another_doesnt_end_the_app` run alone.
- Not seen failing on their own: the replan's `Release` guard, which its `catch_unwind` covers; and either of the
  sync run's two guards (the listener's `catch_unwind` and the end-of-run guard), as each is enough, so only both
  broken fail `a_listener_that_panics_doesnt_stop_syncing`. The no-saved-sign-in test can't check that the account is
  marked, as the account isn't in the cache.
- `dayflower-dev record-corpus` run again over every golden file: nothing changed. `dotnet build Dayflower.slnx -c
  Release` and `dotnet test` (236 tests) pass, without the OAuth client.
- The workspace's `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
  `cargo test --workspace --locked` and `cargo build --workspace --locked --target aarch64-pc-windows-msvc` pass (the
  ARM64 build with the Build Tools' clang on the PATH, which the velopack crate's `ring` needs; see the Windows
  crate's `PORTING.md`).
- Not checked here: the services in the running app (the step 6 wiring and the scripted run on a test install are the
  coordinator's), and Linux: the tests ran on Windows only (WSL on this PC has no Rust toolchain); CI's Linux job runs
  them.

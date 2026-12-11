# Porting notes: `dayflower-windows`

The Windows pieces of the C# app (`src/Dayflower.App`), step 6 of `docs/RUST-PORT.md`, in two halves.

- **Settings** (the sections headed "Settings"): the display language's day and month names and its calendar, the
  regional formats, the week start, the PC's own time zone, the network, the browser, the log file, and
  `dayflower_services::platform::Platform`. The unit of parity is what .NET gives the C# app on the same Windows: the
  Rust code reads the same Windows data (Windows' ICU, NLS, the registry and Windows' time-zone functions) with
  .NET's rules, measured against .NET 10.
- **Identity with Windows** (the sections headed so): how Windows and the installer know Dayflower: one running
  copy, notifications and their clicks, starting with Windows, the installer's steps, updates and the taskbar
  identity. The unit of parity is the identity checklist of section 5, checked by hand on a test install, and, for
  the notification payloads, golden files recorded from the C# app's Windows App SDK.

Code that follows another project's source (dotnet/runtime, the Windows App SDK, Velopack) says so at the top of
its file; the licences are in `THIRD-PARTY-NOTICES.md`.

## Settings: items

| C# | Rust | Notes |
|---|---|---|
| `CultureInfo.CurrentUICulture.DateTimeFormat`'s names (`PeriodTitleFormatter`, `TimeText`, `EventEditor`) | `regional::display_language`, `display_language_date_names`, `date_names` | The user's preferred UI languages as .NET reads them, the culture's calendar, and every name list as .NET lists it (13 months, Hebrew's leap-year names). Into Core's `DateNames`. |
| `CultureInfo.CurrentCulture`'s `ShortDatePattern`, `ShortTimePattern`, `AMDesignator`, `PMDesignator`, `TimeSeparator` (`TimeText.cs:17-18`, `AccountsViewModel.cs:203`) | `regional::regional_format`, `CultureDates::uses_24_hour` | ICU's patterns in .NET's letters, with the user's own settings from NLS where .NET reads them. |
| .NET's calendar for a culture (`CalendarData`, `CultureInfo.GetCalendarInstance`) | `CultureDates::calendar`, `date_names` | .NET's calendar IDs to Core's `CalendarSystem`; the lunisolar ones (13 to 21) are Gregorian, as .NET has no class for them. |
| `JapaneseCalendar`'s eras (`GetEraInfo`, from ICU) | `regional::japanese_era_starts` | The calls .NET makes; .NET's own five eras when ICU fails. |
| `HijriCalendar.HijriAdjustment` (the user's `AddHijriDate`) | `regional::add_hijri_date`, `hijri_adjustment` | Read and parsed as .NET does: only -2 to 2 counts. |
| `GlobalizationPreferences.WeekStartsOn` (`MainWindow.xaml.cs:68`, `EventEditor.cs:542`, `:741`) | `regional::week_start` | The same WinRT call. |
| `TimeZoneInfo.Local`, shown as clock times (`CalendarDataService`, `ReminderScheduler`, `TimeZones.WallTime`) | `zone::current`, `zone::zone_from`, `LocalZone::tz`, `Platform::local_zone` | Windows' own conversion, the taskbar clock's (decided). |
| `TimeZones.At(clock, null)` | `LocalZone::at`, `Platform::local_moment` | .NET's reading of a local clock time, ported from `TimeZoneInfo.cs`. |
| `TimeZones.LocalId` (`TimeZoneInfo.TryConvertWindowsIdToIanaId`) | `zone::local_zone_id`, `zone::iana_id`, `Platform::local_zone_id` | .NET's rules over Windows' ICU. |
| `TimeZoneInfo.ClearCachedData` at each sync (`SyncCoordinator.cs:106`) | `Platform::forget_zone`, `WindowsPlatform`'s kept zone | Windows is asked again on each call and the zone built again when its answer changes, so a change of zone or of the daylight-saving switch shows at once. Each sync also builds the zone again, as C# drops .NET's, so an update of Windows' time-zone data is read then; that build runs on the sync's thread and is swapped in, so a reader never waits for it. |
| `EventEditService.IsOnline` | `network::is_online`, `Platform::is_online` | |
| `NetworkInformation.NetworkStatusChanged` (`SyncCoordinator.cs:55`, `:129-136`) | `network::on_network_back` | The app connects it to the services' sync request. |
| `AppServices.OpenInBrowserAsync` (`Launcher.LaunchUriAsync`) | `network::open_in_browser`, `Platform::open_in_browser` | It waits for the launch, where C# awaited it, so callers mustn't be on the window's thread. C#'s message when Windows says no, and Windows' error code when it has no text for its error. |
| Serilog's file sink (`AppServices.cs:51-57`) | `file_log::start` | Information and worse, `dayflower-YYYYMMDD.log` in the data folder's `logs`, the newest 7 of Serilog's series kept. Each line in the PC's zone as it is then. |
| `TimeProvider.System` | `Platform::now` | |

## Settings: tests

The C# app has no tests for these parts. The Rust tests (46) are unit tests that run on any Windows; none replays
data recorded on one PC (those runs are under Verification):

- `regional`: .NET's pattern letters and re-escaping; the time separator; 24-hour; the week start; the calendar
  mapping; Japanese eras from ICU; `AddHijriDate` parsing (23 cases) and the registry read (on a made-up key of the
  test's own, removed afterwards); Hebrew's leap-year names; the golden file `tests/corpus/date-names.json`; neutral
  Arabic taking Umm al-Qura through .NET's insert branch; the decided Valencian and alternate-sort rule; the display
  language's names.
- `zone`:
  - .NET's reading of clock times, against the golden file `tests/corpus/zone-local-reading.json`: 12 zones made from
    made-up yearly rules in Windows' form (whole years of daylight saving, January rules that start or end a year,
    new base offsets between years, negative daylight saving at the turn of the year and ending on a January rule,
    southern daylight saving, a skipped hour across the new year, fixed dates cut to the month's end, a year whose
    start equals its end), 1,962 clock times with their offset, whether they're skipped, and `At`'s moment;
  - zones built from made-up rules against Windows' one-rule conversion (changes, footer, 1601, a southern rule),
    and the second before and of each change at 23:59:59.999;
  - zones built on the machine running the test (every 12th zone it has and its own) against its own Windows;
  - the daylight-saving switch off with a key; a zone without a key, whose daylight saving holds whatever the switch,
    and whose unreadable rule falls back to its standard offset; `At` past jiff's last moment; .NET's last resort;
    too many offsets for TZif, and a bias no zone has; `iana_id` and `local_zone_id`.
- `platform`, `network`, `file_log`: the zone kept (characters after a name's null don't count), built again on a
  new answer and by a sync for the readers, a failure of Windows' answer and a build that keeps going wrong each
  logged once, and a log that asks for the zone while a build is logged; network state and its watch, a panic in its
  callback kept there; addresses as Windows reads them (no browser is opened), and an error Windows has no text for;
  log levels, layout, a change of zone, a new day's file and only forward, and Serilog's 7 kept.

Each test was seen failing on a deliberate break of the code it covers. What each part's correctness rests on:

- **In the repo, on any Windows:**
  - .NET's reading of a clock time (`zone`'s `dotnet` module, behind `at()` and `local_moment`), its year-marker,
    year-crossing and fixed-date branches included, rests on the golden file recorded from .NET;
  - the Windows-built zone's machinery (finding each change, the TZif data and its footer, the 23:59:59.999 round-up)
    rests on made-up rules checked against Windows' own one-rule conversion, for rules of floating dates ("the last
    Sunday of March");
  - reading a real zone's yearly data and building it rests on the same-machine test, against that machine's Windows;
  - the names and formats rest on the golden file `date-names.json` and the unit tests above.
- **Only on the owner's PC, out of the repo (Verification):** every real zone's history against Windows (all 144
  zones, 1601-2061), .NET's `At` on every real zone, and the sweeps of every culture and calendar against .NET.
- **On reading only:** the Windows-built zone for a rule with an absolute date (a `SYSTEMTIME` year other than 0):
  the candidate moments' absolute branch and the footer's `J` form. No zone in Windows' data has one (0 of 894 rules,
  each zone's own and its yearly ones, on the owner's PC), so the replay never reached them either. Windows' one-rule
  conversion applies such a date only in its own year (ran). The built zone reads it in every year, the explicit
  years included, as .NET does (but without .NET's cut of a day past the month's end); see Follow-ups.

Some tests read the running machine's Windows data, so a Windows with other data can fail them without a bug in the
code: the golden file and neutral Arabic (ICU and NLS data), Japanese eras (ICU's era list), the Valencian and
alternate-sort rule (NLS), and the IANA names of two zones.

## Settings: decided differences

- **2026-12-10 (question 5) and 2026-12-11 (time zones):** "the PC's own zone follows Windows' own conversion, the
  taskbar clock's, also in those 18 past moments, where the C# app follows .NET's reading. Turning a clock time on
  screen into a moment gives the moment the C# app gives (`TimeZones.At`, .NET's reading of local times), also
  there." `LocalZone::tz` and `LocalZone::at` are those two.
- **2026-12-11 (regional settings):** "for a regional format whose name ICU writes differently from Windows
  (Valencian Catalan, `ca-ES-valencia`) or with an alternate sort order (14, such as `es-ES_tradnl`), the Rust app
  reads the user's own regional settings, where .NET ignores them".
  - The rule is one: the user's settings apply when the culture's name as given is the user's locale name, and NLS
    is then read under that name (NLS refuses ICU's spelling of an alternate sort).
  - So a `ca-ES-valencia` display language with the same regional format takes the user's settings too. This is
    within the decision (confirmed 2026-12-11), and nothing visible changes today: the display language's settings
    reach only its calendar, and Windows offers Catalan only the Gregorian one (measured).
  - `x-IV_mathan` is reached too, an alternate sort judged to be only nameable, not offered in Windows' settings
    (not measured): the same decision covers it, confirmed by the owner (2026-12-11; docs/RUST-PORT.md, section 8).
  - Measured, the rule changes 38 values in 16 names (below).
- **2026-12-07 (dates end where jiff's do):** `LocalZone::at` and `Platform::local_moment` give no moment for a
  clock time past late on 30 December 9999 UTC (`None`), where C# still has one.
- **Log wording and layout (section 2, "Differences that are fine"):**
  - Lines read `yyyy-MM-dd HH:mm:ss.fff +hh:mm [INF] target: message name=value`, the target being the Rust module.
  - Times, and the day's file, are in the PC's zone as the app's `Platform` gives it at each line, as the C# app's
    follow `DateTime.Now` once a sync has dropped .NET's zone. As Serilog's, the file only moves forward a day: a line
    dated before the open file's day goes on into it.
  - Lines from Slint's `log` records aren't written; the C# file had only the app's own lines.

## Settings: quirks kept

- Five Windows zones have no IANA name in Windows' ICU on the recording PC (British Columbia, Alberta, Manitoba,
  Mid-Atlantic, Kamchatka). Their events carry "UTC", as in C#.
- Windows' own key for UTC, "UTC", stays "UTC" as the local zone's name (.NET counts it as an IANA name), where the
  conversion would give "Etc/UTC".
- The user's short time is taken as Windows gives it, not re-escaped, unlike the short date (as .NET).
- With Windows' daylight-saving switch off, both directions use the key's own standard offset (.NET's), the zone's
  history included. What the taskbar clock does then isn't checked.
- A repeated clock time reads as standard time, and a skipped one moves on an hour (`TimeZones.At`). In a skipped hour
  that runs into the new year, only the part before midnight counts as skipped, as .NET reads it (recorded).
- Without a key (a custom zone set by a program, or a key Windows can't read), the zone keeps the daylight saving in
  Windows' answer whatever the switch says, as .NET does. It drops it only when Windows or jiff refuses the rule;
  .NET drops it when its own checks of the rule throw. The two sets of refused rules may differ (not checked).
- A preferred UI language list longer than 85 characters, nulls included, gives the invariant culture's English
  names, as in .NET.
- The log keeps Serilog's series: `dayflower-` and 8 digits, then `_` and 3 or more digits when Serilog numbered a
  file, then `.log`, in that letter case. 8 digits that aren't a date count as the oldest log.
- Every network change while the PC has internet access counts as the network coming back, as in C#. A failed query
  reads as offline (C#'s `?.` gives no profile the same way).

## Settings: follow-ups

- **Shortcuts, each noted in the code:**
  - `regional`: .NET's fallback for old names such as `zh-CHS`; BCP 47 extensions in a name; .NET's Taiwan insert
    for `zh-TW`, which can't change the default.
  - `zone` and `platform`: .NET's search for a registered zone with the same rule as Windows' answer, which .NET
    makes for a zone without a key, or when the key's data gives no zone, before it falls back to the answer's own
    rule (then the same without daylight saving, then its last resort), as the Rust app does.
  - `file_log`: Serilog's numbered files when another process holds the day's file (a line that can't open it is
    dropped and the next one tries again); spans; .NET's `\d` taking other scripts' digits, and Serilog's failure on
    a file number past `int`'s range, in names neither app writes.
- **An absolute date in a zone's own rule:** Windows' conversion applies it only in its own year, where .NET and
  the built zone apply it every year, the explicit years included. That would be a gap against the decided rule (the
  PC's own zone follows Windows' conversion). No zone in Windows' data has one; make the build follow Windows if one
  ever appears.
- **Hand checks:** a user's own short date, short time, long time, AM/PM and calendar, in the user's own format and
  in a Valencian or alternate-sort one; Windows' daylight-saving switch; a change of the PC's zone while the app
  runs; opening the browser; the network coming back.

## Settings: verification

All run on the owner's PC on 2026-12-11, against .NET 10.0.14 with Windows' `icu.dll` (UseNls false). The measuring
programs and their outputs stay outside the repo; none holds the owner's settings or calendar.

- **Names, formats and calendars, before the port** (names measurement), 0 of 249,190 values differing:
  - 890 cultures with overrides off;
  - the same 890, each as the user's own locale;
  - 928 Windows locale names, each as the user's own.
- **The delivered `regional` module, with the time separator added:**
  - 890 cultures with overrides off: 80,100 values, 0 differing.
  - The same 890 as the user's own: 80,100 values, 0 differing.
  - 928 Windows names as the user's own: 83,520 values. 38 differ in 16 names, all from the decided rule:
    OverridesApplied 16, ShortTimePattern 9, ShortDatePattern 4, AM 3, PM 3, Uses24Hour 3.
- **Every culture in every calendar .NET lets it take:** 1,040 pairs (Gregorian 890, Hijri 120, Persian 12, Umm
  al-Qura 6, Hebrew 4, Japanese, Taiwan, Korean and Thai 2 each), 89,442 values, 0 differing. The Japanese era starts
  and the Hijri adjustment are the same as .NET's.
- **`TryConvertWindowsIdToIanaId`:** all 144 Windows zones and 10 made-up and edge IDs, 0 differing.
- **`TimeZones.LocalId`'s own expression** (`HasIanaId ? Id : IANA name ?? "UTC"`) for every Windows zone as
  `TimeZoneInfo.FindSystemTimeZoneById` gives it, and for .NET's last resort: 145, 0 differing.
- **`AddHijriDate`'s parsing:** .NET's two calls (`string.Compare` ignoring case, `int.TryParse`) on 22 texts, the
  same as `hijri_adjustment` (the registry itself was left alone).
- **The zone (time-zone measurement, by the code this crate brings in):**
  - **Windows' own conversion against the built zones**, in all 144 zones: 10,838 changes from 1970 to 2061 against
    10,838, 0 differing. 58,301 changes from 1601 to 1969, 0 zones differing. jiff's exact transitions match in 144
    of 144 zones.
  - **`At` against .NET's recorded `TimeZones.At`:** 3,543,670 clock times, 0 differing in skipped, repeated or the
    moment.
  - **Replayed again against this crate's `zone.rs` itself:**
    - Windows' recorded changes: 144 zones, 10,982 lines (each zone's first state and its changes), 0 differing at
      each change or the second before.
    - .NET's recorded `At` results, switch-off zones included: 3,543,670 clock times, 0 differing.
    - Windows' own conversion with the switch off isn't compared: the zone follows .NET's offset there, as decided.
  - **Why these replays aren't repo tests:** they replay one Windows installation's data, so they would fail on a
    Windows with other data. The golden file `zone-local-reading.json` covers the same .NET paths with made-up rules
    instead, recorded by `dayflower-dev record-corpus` (`tools/Dayflower.DevTool/CorpusZones.cs`):
    - .NET makes each year's rule from the made-up data with its own private `CreateAdjustmentRuleFromTimeZoneInformation`
      (called by reflection), and the recorder puts them together as `TryCreateAdjustmentRules` does (copied);
    - the zone is made with `TimeZoneInfo.CreateCustomTimeZone`, which goes to the private constructor a registry
      zone goes to, and `GetUtcOffset` of an unspecified time and `IsInvalidTime` use only the zone's base offset and
      rules, whatever made it (read in .NET 10.0.14's source). The same Rust reading gives 0 differing on the registry
      zones' recordings above and on these;
    - `TimeZones.At`'s four lines are copied into the recorder;
    - the recorder depends on .NET's private names, so a later .NET that renames them stops it with an error.
- **The PC's zone and its readers** (ran, release build): a sync's rebuild took 20-25 ms for the slowest zones
  (Chatham Islands, Saint Pierre, Middle East) and 0.3 ms for a one-rule zone; a reader then took 62 ns a call, plus
  0.2-0.7 µs to ask Windows for its answer.

## Identity with Windows: items

| C# | Rust | Notes |
|---|---|---|
| `AppIdentity.DefaultName`, `Name` | `app_identity::DEFAULT_NAME`, `name` | |
| `AppIdentity.InstalledAppId`, `FindInstalledAppId` | `app_identity::installed`, `find_installed` | Velopack's locator from the running program; the ID counts only when it's ASCII letters, digits, `.`, `-` or `_`. `Installed` also carries Windows' app ID, `velopack.<app ID>` (C#'s `VelopackLocator.Current.AppUserModelId`). |
| `AppIdentity.IsPackaged`, `GetCurrentPackageFullName` | not ported | The MSIX build isn't ported (decided 2026-12-10). |
| `AppPaths.DataFolder`, `Database`, `LogsFolder`, `DataFolderFor` | `app_paths::data_folder`, `database`, `logs_folder`, `data_folder_for` | `%AppData%` from Windows' known folders, as .NET's `GetFolderPath` takes it; made when first asked for. The MSIX `LocalState` isn't ported. |
| `Program.Main`: `VelopackApp.Build()...Run()` | `installer::run_hooks` | `set_auto_apply_on_startup(false)` and the two fast callbacks; Velopack exits after a step. |
| `Program.Main`: `NotificationService.RegisterForClicks()` | `notifications::Notifications::register_for_clicks` | |
| `Program.RedirectToRunningInstance`, `AppInstance.FindOrRegisterForKey`, `RedirectActivationToAsync` | `instance::start`, `MainCopy::deliver_activations_to`, `Activation` | Own design (the SDK isn't available): see "Own design" below. |
| `UpdateService.ApplyPendingUpdate` | `updates::apply_pending_update` | |
| `App.OnLaunched`: `GetActivatedEventArgs()` for a notification start | `Notifications::launch_click` | The click that started the app, waited for up to 2 seconds (the SDK's `c_receiveArgsTimeoutInMSec`), and not delivered a second time, as the SDK keeps it for the launch. |
| `NotificationService.RegisterForClicks`, `Register` (`Early`, `ActionInvoked`), `Unregister` | `register_for_clicks`, `deliver_clicks_to`, `unregister` | Clicks wait in an early queue until the app says where they go, then arrive in order. |
| `NotificationService.ShowReminder`, `ShowInvitation`, `ShowNotice` | `impl dayflower_services::platform::Notifier for Notifications` | Payloads from `notifications::payload`; shown through `ToastNotificationManager` under the same app ID, with the same tag and group. |
| `NotificationService.Parse` | `notifications::payload::parse_click` | |
| `AppNotificationBuilder`, `AppNotificationButton`, `AppNotificationComboBox` (Windows App SDK 2.6.5) | `payload::reminder`, `invitation`, `notice` | Written as the SDK writes them, checked against the recorded payloads; the 5,120-unit limit and the XML check made by the SDK's builder (through Windows' own XML parser) refuse what it refused. |
| `AppNotificationActivatedEventArgs.DecodeArguments`, `Decode` | `parse_click` | Every `;` ends a pair, the first `=` splits it, `%25`, `%3B` and `%3D` (upper case only) are decoded; a key given twice keeps the later value. |
| `AppNotificationManager.Register(name, icon)`: `RegisterUnpackagedApp`, `GetOrCreateComActivatorGuid`, `GetActivatorGuid`, `RegisterAssets`, `RegisterComServer` | `notifications::register` | `DisplayName` and `IconUri` as `REG_EXPAND_SZ`, `CustomActivator` and `LocalServer32` as `REG_SZ`; a registered class is reused unless its `LocalServer32` is missing. `LocalServer32` is always pointed at the running program (risk 7 in section 4, committed 2026-12-10; confirmed 2026-12-11), where the SDK leaves an existing one as it is. Nothing is registered as administrator (the SDK's `IsSupported`) or without the icon (its `ValidateAssets`). |
| `RetrieveUnpackagedNotificationAppId` | `notifications::own_app_id` | A build that isn't installed gets the SDK's app ID: the process's own, else a GUID kept per program path. It never registers as `velopack.Dayflower` (decided 2026-12-11). |
| `AppNotificationManager.Activate` and its COM server | `Listener`, `Factory`, `Callback`, `Clicks` | The class object lives on a thread of its own in the multithreaded apartment, which is kept for the life of the process. |
| `AppNotificationManager.UnregisterAll` | `notifications::unregister_all` | Deletes the app ID's key and its class. |
| `StartupService.BackgroundArgument` | `startup::BACKGROUND_ARGUMENT` | |
| `StartupService.GetStateAsync`, `SetEnabledAsync`, `AddRunEntry`, `RemoveRunEntry`, `RunEntryIsThisCopy`, `TurnedOffInWindows` | `startup::state`, `set_enabled`, `add_run_entry`, `remove_run_entry`, `starts`, `turned_off` | `StartupTaskState` becomes `StartupState` (the Run entry gives only Enabled, Disabled and DisabledByUser), and `null` becomes `None`. The `StartupTask` branch isn't ported (MSIX). |
| `InstallerSteps.AfterInstall`, `BeforeUninstall`, `StopRunningCopies` | `installer::after_install`, `before_uninstall`, `stop_other_copies` | Deleting the first betas' Temp folder of icons isn't ported (decided 2026-12-10). |
| `UpdateStatus` | `updates::UpdateStatus` | The same six values. |
| `UpdateService` constructor, `Status`, `ReadyVersion`, `LastChecked`, `Changed` | `updates::Updates::new`, `status`, `ready_version`, `last_checked`, the `changed` callback | The timers stay in the app (`FIRST_CHECK`, `INTERVAL`); `check` waits for the network, so the app runs it off its window's thread. |
| `UpdateService.CheckAsync`, `RestartToUpdate`, `ApplyAfterExit`, `CreateManager` | `check`, `restart_to_update`, `apply_after_exit`, `create_manager`, `source` | `DAYFLOWER_UPDATE_SOURCE` picks Velopack's web or folder source as C#'s `CreateSimpleSource` picks them. |
| Velopack's `GithubSource` and `GitBase` (C#) | `updates::github::GithubOverWinHttp` | The newest 10 releases without pre-releases, each release's `releases.<channel>.json`, and each package from the newest release whose feed lists it (the entry Velopack picks; in C# a package keeps its feed's release). Where Velopack's Rust source differs (it skips a feed it can't read, and looks a package up again), C# is followed. |
| Velopack's `HttpClientFileDownloader` | `winhttp::get` | WinHTTP with Windows' proxy settings and certificates (decided 2026-12-11), after a proxy from `HTTPS_PROXY`, `HTTP_PROXY` or `ALL_PROXY` (with `NO_PROXY`), read by `dayflower_google::ProxySetting` as the Google connection reads it, as HttpClient takes it; a proxy asking for a sign-in gets the address's credentials once per address; a secure address that answered without TLS (a proxy refusing the tunnel) is an error, as on the Google connection. Redirects (300, 301, 302, 303, 307, 308) are followed here, as HttpClient follows them, not by WinHTTP: each address gets its own choice of proxy (`NO_PROXY` again) and its own sign-in, a `Location` is resolved as .NET's `new Uri(address, location)` resolves it (the fragment dropped, a query alone keeping the path, `.` and `..` resolved, user info not sent, IPv6 addresses, a scheme like the current one without `//` taken as relative; checked against .NET 10's own results), a secure address is never followed to a plain one, and at most 50 in a row (`MaxAutomaticRedirections`); an error names the address that failed. The proxy setting is read once, when the GitHub source is made. |
| `TaskbarIdentity.Apply`, `SetWindowAppId` | `taskbar::apply`, `set_window_app_id` | |
| `TaskbarIdentity.OurShortcuts`, `ShortcutTarget`, `ResetDatedIcon` | not ported | Decided 2026-12-10. |

## Identity with Windows: own design

- **One running copy.** The Windows App SDK's `AppInstance` keys an unpackaged program's instances by a hash of its
  path, lowercased (`ComputeAppId`), with named objects in the user's session. The Rust app does the same, with a
  hash written out (FNV-1a, 64 bits, over the path's UTF-16 units), so every version of the app gives the same name:
  - the lock is the named mutex `Local\Dayflower-<hash>`, owned by the window's thread for the life of the process;
  - a copy that ended without letting go leaves the mutex abandoned, which counts as free;
  - the running copy listens on a message-only window of the class `Dayflower-<hash>`; when the window can't be
    made, the reason is logged and kept (`MainCopy::not_listening`);
  - a second copy calls `AllowSetForegroundWindow` and sends one `WM_COPYDATA`. The message is a JSON list of its
    arguments (so `--background` still keeps the window hidden) or the notification click that started it, plus any
    clicks that reached it meanwhile. The running copy takes the whole list or none of it. A send that times out ends
    the handover (`NoAnswer`): the running copy may still take that message, so sending again could deliver it
    twice. A send that fails otherwise (no window yet) is tried again until the deadline, and no send lasts past
    it;
  - a second copy that becomes the running copy while it tries (the other one quit meanwhile) keeps what it took for
    the handover as its own launch.

  As in C#, the second copy registers for clicks before handing over. The app's callbacks for clicks and launches
  run on COM's or the window's thread inside a lock: they must return at once, not call back in, and not panic. A running copy that doesn't answer within 5
  seconds is given up on, and the second copy exits without starting; C# waits with no limit (decided 2026-12-11).
- **The apartment.** Threads that never joined an apartment (the services') show notifications in the listener's
  multithreaded apartment, and windows-rs keeps the factories they get. So the apartment is kept for the life of the
  process (`CoIncrementMTAUsage`), and not torn down when the listener stops. Without that the tests crashed in about
  one run in four; `showing_still_works_after_unregistering` checks it in a process of its own.
- **The window's app ID** goes into the window's property store as text from Windows' task allocator, cleared after.
  With the program's own memory, the store corrupted the heap.

## Identity with Windows: tests

- `tests/corpus_notifications.rs` reads `tests/corpus/notifications.json`, recorded by `dayflower-dev record-corpus`
  (`tools/Dayflower.DevTool/CorpusNotifications.cs`).
  - The recorder copies `NotificationService`'s builder calls, call for call, and runs them through the real
    `AppNotificationBuilder` of the Windows App SDK 2.6.5. Nothing is shown.
  - The 42 cases cover each kind with every part on and off, XML and argument characters, non-ASCII and non-BMP
    text, invitation keys around the 64-unit tag (one split inside a surrogate pair), and the payload limit.
  - Every case gives the same payload, tag and group, or the same error code: `E_FAIL` for the limit, and the XML
    parser's code for the rest.
  - Every argument in every payload reads back as written (98 arguments).
  - 8 cases differ by decision and are written out in the test: 4 Snooze lists, and the 4 reminders the C# builder
    refused.
- Unit tests, in each module:
  - the two clicks measured on 2026-12-10 and the SDK's decoding rules;
  - the registration on throwaway registry keys (values and their kinds, a class reused, made anew, removed, and an
    empty class ID that must never name every class);
  - a development build's app ID;
  - the early queue and the click that started the app;
  - a click through the class object, which is called directly. COM's routing to it isn't tested here: the
    throwaway program of 2026-12-10 proved it with the same registration (`REGCLS_MULTIPLEUSE`, a multithreaded
    apartment), not with this code;
  - no notification without registration (`Retry`), none as administrator (`Retry`, no keys written), and a refused
    one is `Never`; no wait for a launch click when not registered;
  - the Run entry's command as C# reads it, the Startup apps switch, and the entry written, read and removed on
    throwaway keys;
  - the data folder in the roaming folder, deleted once released or left after the last try;
  - another copy of the program stopped, using a copy of the test program under its own path, so no other test is
    touched;
  - a made-up install's app ID, and IDs unsafe as folder names;
  - updates driven through the real Velopack library on a made-up install, feed and package: up to date, ready,
    pending at the next start, failed, a failed check keeping a download, and a check while one runs;
  - the GitHub source and the WinHTTP download against a local server (redirects, an error status, a byte-order
    mark, a feed that can't be read or downloaded, the newer of two releases listing a package), and the proxy from
    the environment: used first, given the credentials when it asks (again for a redirect's address), skipped for a
    host in `NO_PROXY` (also when only a redirect's address is listed), refusing the tunnel to a secure address, and a
    proxy that can't be used or read failing the download; where a redirect goes (37 cases recorded from .NET 10's `Uri`; never secure to
    plain) and the limit of 50;
  - a second launch handed over, an abandoned lock, a copy that doesn't answer, one that becomes the running copy
    while trying and keeps its launch (started 400 ms late, the order held by the test), a handover taken whole or
    not at all, a send to a busy copy ending at the deadline and its launch arriving at most once, a send that timed
    out ending the handover with no second send (counted), a running copy without its
    window, the message encoding and the pinned name. The copies are threads of one test process; two real processes are a live
    check;
  - a window taking the app ID.
- Every registry test uses its own throwaway key, `Software\DayflowerTests-<GUID>`, and deletes it; temporary files
  and folders are deleted too, also when a test fails. No test shows a
  notification, installs anything or touches a real install's keys. The tests don't depend on the machine: they
  pass with `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY` set to a proxy that can't be used, and as administrator
  (checked by making `is_elevated` say yes: all pass; nothing else in the crate depends on it). The integrity
  level's threshold is tested on its own, and a smoke test reads this process's level; reading it from a real
  administrator's process is a live check.
- Deliberate breaks: 109 breaks of the code under test, each of which made a test fail; the change was then undone.
  The harness checked the last 93 compiled before testing. The first 16 were swapped values and removed lines in
  `payload.rs`, 4 of them checked again for compiling.
  - For 35 of them, only the test aimed at the break was run, so that test itself was seen failing.
  - For the other 74, the whole crate's tests ran, so a test failed but which one wasn't recorded. Each test has at
    least one break aimed at it.
  - Two breaks weren't caught: a flag the registry read didn't need (the code was simplified), and "the launch is
    worked out once", which `FnOnce` already guarantees.

## Identity with Windows: decided differences

- 2026-12-10: the MSIX build isn't ported, nor the clean-ups for betas before 0.7.0: pointing shortcuts back from a
  dated icon (`TaskbarIdentity`) and deleting the Temp folder of icons on uninstall (`InstallerSteps`).
- 2026-12-11 (C# bugs, fix 3): a notification that isn't shown says so. When the app isn't registered it gives
  `NotifyError::Retry`, where C# returns without a word. What the SDK's builder refuses (over 5,120 units) gives
  `NotifyError::Never`.
- 2026-12-11 (notifications): the Snooze choices are listed 1, 5, 10 and 15 minutes, then "Until it starts", where
  the C# app's list comes out sorted as text (1, 10, 15, 5 minutes). A reminder whose Join label holds `&`, `<` or
  `'`, or whose text holds a control character other than tab, line feed and carriage return, is shown: the label
  is escaped (those three only, so other labels stay as the SDK writes them) and the control characters are dropped
  from every text. The C# app's builder throws on these and the reminder is never shown.
- 2026-12-11 (updates): updates are downloaded through WinHTTP, with Velopack's steps and our own GitHub source,
  following a proxy from the environment first as the C# app's HttpClient and the Rust Google connection do (the
  coordinator's ruling the same day). `DAYFLOWER_UPDATE_SOURCE` keeps Velopack's own sources.
- 2026-12-11, decided by the project owner (Windows identity): "a second start gives up after 5 seconds when the
  running copy holds the lock but doesn't answer, where the C# app waits with no limit; uninstalling carries on past
  a step that fails and retries deleting the data folder on any error, where the C# app stops at the first failure
  and retries only some; and uninstalling removes the notification ID's key and its activator's key each on its own,
  where the C# app's Windows App SDK removes neither when the activator's key is already broken."
- Section 4, risk 7 (2026-12-10; confirmed 2026-12-11): an existing `LocalServer32` is pointed at the running
  program.

## Identity with Windows: quirks kept

- An app ID of `.` or `..` passes C#'s character rule, and so passes here; Velopack's own ID rules come first.
- An invitation's tag is the key's last 64 UTF-16 units, so it can start halfway through a character, as in C#.
- Control characters in an argument (a reminder's ID, an invitation's key) still make Windows' parser refuse the
  notification (`Never`), as in C#. So do U+FFFE and U+FFFF in text. Neither comes from Google.
- The second copy registers for clicks before it hands over, as in C#, so a click can reach it in that moment.
  Clicks it got are handed over too.

## Identity with Windows: follow-ups

- Live checks, on a test install (the coordinator's):
  - the registration next to the C# app's;
  - a click on a reminder, Snooze with a choice, and a click while Dayflower isn't running;
  - a toast raised by the C# app, clicked after the update;
  - the toasts' look;
  - starting with Windows and its switch;
  - install and uninstall;
  - an update at the next start;
  - the taskbar button;
  - a second launch from Start, at sign-in and by a click;
  - a real release asset's redirect (github.com to its download host, with a signed query), direct and through a
    proxy from `HTTPS_PROXY` that asks for a sign-in. Review 3 ran the same path live on another HTTPS redirect
    (www.github.com to github.com), direct and through a sign-in proxy, with `NO_PROXY` both ways: it passed.
- Redirect addresses .NET's `Uri` would write differently and that aren't handled here: a backslash inside a
  relative path (.NET turns it into `/`), and escaping or unescaping of characters in the path or query (sent as
  received). GitHub's redirects are absolute `https` addresses, so neither applies to updates today.
- Packaging: the Rust program ships as `current\Dayflower.exe`, with
  `Assets\Square44x44Logo.targetsize-48_altform-unplated.png` beside it (without it, notifications are unavailable,
  as in C#).
- Velopack logs through the `log` crate; the app needs a bridge into its own logging to keep those lines.
- CI: ring, under the velopack crate, needs `clang` on the PATH for `aarch64-pc-windows-msvc`. The x64 build doesn't.
- In C#, a notification click that starts Dayflower always shows the window (`App.xaml.cs`, `OnLaunched`), even for
  Dismiss or Snooze. The app's wiring decides whether the Rust app does the same.

## Identity with Windows: verification

Run on 2026-12-11, Windows x64, on the tree of the last commit of review round 3. Nothing was run live: no notification
shown, nothing installed or registered for real, no request to an outside address.

- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`: clean.
- `cargo test --workspace --locked`, 3 runs in a row: all pass (391 passed, 2 ignored, the 2 being run by their
  wrappers in a process of their own). The crate's tests 3 more times, and once with `HTTP_PROXY`, `HTTPS_PROXY`
  and `ALL_PROXY` set to a SOCKS proxy: all pass.
- `cargo build --workspace --locked --target aarch64-pc-windows-msvc`, with clang on the PATH: builds.
- `dotnet build Dayflower.slnx -c Release` and `dotnet test --solution Dayflower.slnx -c Release --no-build`: 236
  of 236 pass.
- No `Software\DayflowerTests-*` key and no test folder left afterwards.

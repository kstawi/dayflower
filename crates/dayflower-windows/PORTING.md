# Porting notes: `dayflower-windows`

The Windows pieces of the C# app (`src/Dayflower.App`), step 6 of `docs/RUST-PORT.md`. This part covers the PC's
settings: the display language's day and month names and its calendar, the regional formats, the week start, the
PC's own time zone, the network, the browser, the log file, and `dayflower_services::platform::Platform`. The unit
of parity is what .NET gives the C# app on the same Windows: the Rust code reads the same Windows data (Windows' ICU,
NLS, the registry and Windows' time-zone functions) with .NET's rules, measured against .NET 10 (below). Code that
follows dotnet/runtime says so at the top of its file; the licence is in `THIRD-PARTY-NOTICES.md`.

## Items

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

## Tests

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

## Decided differences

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

## Quirks kept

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

## Follow-ups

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

## Verification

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

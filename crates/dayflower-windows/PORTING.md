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
| `TimeZoneInfo.ClearCachedData` at each sync (`SyncCoordinator.cs:106`) | `WindowsPlatform`'s kept zone | Windows is asked again on each call and the zone built again when its answer changes. |
| `EventEditService.IsOnline` | `network::is_online`, `Platform::is_online` | |
| `NetworkInformation.NetworkStatusChanged` (`SyncCoordinator.cs:55`, `:129-136`) | `network::on_network_back` | The app connects it to the services' sync request. |
| `AppServices.OpenInBrowserAsync` (`Launcher.LaunchUriAsync`) | `network::open_in_browser`, `Platform::open_in_browser` | On a thread of its own, so a caller on the window's thread doesn't wait on itself; C#'s message when Windows says no. |
| Serilog's file sink (`AppServices.cs:51-57`) | `file_log::start` | Information and worse, `dayflower-YYYYMMDD.log` in the data folder's `logs`, the newest 7 kept. |
| `TimeProvider.System` | `Platform::now` | |

## Tests

The C# app has no tests for these parts. The Rust tests (33) are unit tests that run on any Windows; none replays
data recorded on one PC (those runs are under Verification):

- `regional`: .NET's pattern letters and re-escaping; the time separator; 24-hour; the week start; the calendar
  mapping; Japanese eras from ICU; `AddHijriDate` parsing (23 cases) and the registry read (on a made-up key of the
  test's own, removed afterwards); Hebrew's leap-year names; the golden file `tests/corpus/date-names.json`; neutral
  Arabic taking Umm al-Qura through .NET's insert branch; the decided Valencian and alternate-sort rule; the display
  language's names.
- `zone`: zones built from made-up rules against Windows' one-rule conversion (changes, footer, 1601, a
  23:59:59.999 change, a southern rule); zones built on the machine running the test (every 12th zone it has and its
  own) against its own Windows conversion; the daylight-saving switch off; a zone without a key; `At` for skipped,
  repeated and fractional clock times, with the switch off and past jiff's last moment; the zone from the rule in
  Windows' answer alone; .NET's last resort; `iana_id` and `local_zone_id`.
- `platform`, `network`, `file_log`: the zone kept and built again, a failure; network state and its watch; addresses
  as Windows reads them (no browser is opened); log levels, layout, a new day's file and the 7 kept.

Each was seen failing on a deliberate break of the code it covers.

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
  - `x-IV_mathan` is reached too: it's an alternate sort by Windows' own flags.
  - Measured, the rule changes 38 values in 16 names (below).
- **2026-12-07 (dates end where jiff's do):** `LocalZone::at` has no moment for a clock time past late on
  30 December 9999 UTC, where C# still has one. `Platform::local_moment` must return a moment, so it panics there;
  see Follow-ups.
- **Log wording and layout (section 2, "Differences that are fine"):**
  - Lines read `yyyy-MM-dd HH:mm:ss.fff +hh:mm [INF] target: message name=value`, the target being the Rust module.
  - Times are in the zone the app passes at start, read once.
  - Lines from Slint's `log` records aren't written; the C# file had only the app's own lines.

## Quirks kept

- Five Windows zones have no IANA name in Windows' ICU on the recording PC (British Columbia, Alberta, Manitoba,
  Mid-Atlantic, Kamchatka). Their events carry "UTC", as in C#.
- Windows' own key for UTC, "UTC", stays "UTC" as the local zone's name (.NET counts it as an IANA name), where the
  conversion would give "Etc/UTC".
- The user's short time is taken as Windows gives it, not re-escaped, unlike the short date (as .NET).
- With Windows' daylight-saving switch off, both directions use the key's own standard offset (.NET's), the zone's
  history included. What the taskbar clock does then isn't checked.
- A repeated clock time reads as standard time, and a skipped one moves on an hour (`TimeZones.At`).
- Every network change while the PC has internet access counts as the network coming back, as in C#. A failed query
  reads as offline (C#'s `?.` gives no profile the same way).

## Follow-ups

- **Shortcuts, each noted in the code:**
  - `regional`: .NET's fallback for old names such as `zh-CHS`; BCP 47 extensions in a name; .NET's Taiwan insert
    for `zh-TW`, which can't change the default.
  - `zone` and `platform`: .NET's search for a registered zone with the same rule as Windows' answer, which .NET
    makes for a zone without a key, or when the key's data gives no zone, before it falls back to the answer's own
    rule (then the same without daylight saving, then its last resort), as the Rust app does.
  - `file_log`: Serilog's numbered files when another process holds the day's file; spans.
- **`Platform::local_moment` panics past jiff's last moment** (late on 30 December 9999 UTC), which the last week of
  9999 in the week view can reach. An `Option` there would let the services refuse it as decided on 2026-12-07.
- **A Windows time-zone update** that changes a year other than the one Windows' answer describes is picked up at the
  next start, where C# picks it up at the next sync.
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
    Windows with other data. .NET's `At` reads a custom zone the same way, so made-up rules could be recorded from
    C#. But how .NET turns Windows' yearly data into its rules is private to .NET, so a custom zone could check only
    the reading, from rules written by hand to match Rust's model. The made-up-rule and same-machine tests above
    cover the building instead.

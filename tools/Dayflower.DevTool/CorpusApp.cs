// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Dayflower.Core.Display;

/// <summary>
/// Golden files for the app's services (src/Dayflower.App), which this tool doesn't reference: the app's classes are
/// private or need WinUI. So each piece here is a copy, named after what it copies, and the golden file records what
/// .NET does with it:
/// <list type="bullet">
/// <item>app-settings.json: settings.json, through a copy of <c>AppSettings</c>' properties and serializer options and
/// the real System.Text.Json, written and read as <c>AppSettings.Load</c> and <c>Save</c> do.</item>
/// <item>app-state.json: reminders.json and invitations.json, through copies of the two private state classes
/// (<c>ReminderScheduler.ReminderState</c>, <c>InvitationWatcher.State</c>) and the real System.Text.Json.</item>
/// <item>app-logic.json: copies of <c>ReminderScheduler.IdOf</c>, <c>When</c> (with TimeText's two calls swapped for
/// markers) and the snooze time (with <c>TimeZoneInfo.Local</c> swapped for a named zone), and of
/// <c>CalendarItemViewModel.ParseColor</c>.</item>
/// </list>
/// </summary>
internal static partial class Corpus
{
    private static void RecordApp(string folder)
    {
        Write(folder, "app-settings", SettingsCases());
        Write(folder, "app-state", StateCases());
        Write(folder, "app-logic", [AppLogic()]);
    }

    // ---- settings.json --------------------------------------------------------------------------------------------

    private enum AppThemeCopy
    {
        System,
        Light,
        Dark,
    }

    /// <summary>AppSettings.cs:20-75, the properties in their order with their defaults, and its serializer options.</summary>
    private sealed class AppSettingsCopy
    {
        public static readonly JsonSerializerOptions Options = new()
        {
            WriteIndented = true,
            PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
            Converters = { new JsonStringEnumConverter(JsonNamingPolicy.CamelCase) },
        };

        public AppThemeCopy Theme { get; set; } = AppThemeCopy.System;

        public int WorkdayStartHour { get; set; } = 8;

        public int WorkdayEndHour { get; set; } = 18;

        public int JoinLeadMinutes { get; set; } = 10;

        public bool StartingNowAlert { get; set; } = true;

        public bool KeepRemindersOnScreen { get; set; } = true;

        public string? LastCalendar { get; set; }

        public string? DefaultCalendar { get; set; }

        public bool ShowDeclinedEvents { get; set; }

        public bool InvitationNotifications { get; set; } = true;

        public List<WorldClockEntryCopy> WorldClocks { get; set; } = [];

        public bool RunInBackground { get; set; } = true;

        public bool BackgroundNoticeShown { get; set; }
    }

    /// <summary>AppSettings.cs:97-102.</summary>
    private sealed class WorldClockEntryCopy
    {
        public string ZoneId { get; set; } = "Etc/UTC";

        public string Label { get; set; } = string.Empty;
    }

    /// <summary>Settings as values: <c>Theme</c> is the enum's name, or its number when it has none.</summary>
    private sealed record SettingsValues(
        string Theme, int WorkdayStartHour, int WorkdayEndHour, int JoinLeadMinutes, bool StartingNowAlert,
        bool KeepRemindersOnScreen, string? LastCalendar, string? DefaultCalendar, bool ShowDeclinedEvents,
        bool InvitationNotifications, IReadOnlyList<WorldClockValues?>? WorldClocks, bool RunInBackground,
        bool BackgroundNoticeShown);

    private sealed record WorldClockValues(string? ZoneId, string? Label);

    /// <summary>
    /// One settings.json case. A read case has the file's text (<c>Text</c>, written as UTF-8) or its bytes
    /// (<c>Hex</c>); <c>Settings</c> is what <c>Load</c> made of it, <c>Threw</c> the exception its <c>Deserialize</c>
    /// threw (Load gives the defaults for JsonException and IOException, and lets others through). A write case has no
    /// file. Either way <c>Saved</c> is what <c>Save</c> writes for <c>Settings</c>.
    /// </summary>
    private sealed record SettingsCase(string Name, string? Text, string? Hex, SettingsValues Settings, string? Threw, string Saved);

    private static List<SettingsCase> SettingsCases()
    {
        var cases = new List<SettingsCase>();

        void Writes(string name, AppSettingsCopy settings) =>
            cases.Add(new SettingsCase(name, null, null, Values(settings), null, JsonSerializer.Serialize(settings, AppSettingsCopy.Options)));

        void Read(string name, string text) => ReadBytes(name, text, null, Encoding.UTF8.GetBytes(text));

        void ReadBytes(string name, string? text, string? hex, byte[] bytes)
        {
            // As AppSettings.Load: File.ReadAllText, then Deserialize.
            string path = Path.Combine(Path.GetTempPath(), $"dayflower-corpus-{Guid.NewGuid():N}.json");
            File.WriteAllBytes(path, bytes);
            AppSettingsCopy settings;
            string? threw = null;
            try
            {
                settings = JsonSerializer.Deserialize<AppSettingsCopy>(File.ReadAllText(path), AppSettingsCopy.Options) ?? new AppSettingsCopy();
            }
            catch (Exception ex)
            {
                settings = new AppSettingsCopy();
                threw = ex.GetType().Name;
            }
            finally
            {
                File.Delete(path);
            }

            cases.Add(new SettingsCase(name, text, hex, Values(settings), threw, Saved(settings)));
        }

        Writes("write: defaults", new AppSettingsCopy());
        Writes("write: every value changed", new AppSettingsCopy
        {
            Theme = AppThemeCopy.Dark,
            WorkdayStartHour = 7,
            WorkdayEndHour = 19,
            JoinLeadMinutes = 0,
            StartingNowAlert = false,
            KeepRemindersOnScreen = false,
            LastCalendar = "google:1|primary",
            DefaultCalendar = "google:2|team@group.calendar.example.com",
            ShowDeclinedEvents = true,
            InvitationNotifications = false,
            WorldClocks = [new() { ZoneId = "America/New_York", Label = "New York" }, new() { ZoneId = "Asia/Tokyo", Label = "" }],
            RunInBackground = false,
            BackgroundNoticeShown = true,
        });
        Writes("write: light theme, negative and large numbers", new AppSettingsCopy
        {
            Theme = AppThemeCopy.Light,
            WorkdayStartHour = -1,
            WorkdayEndHour = int.MaxValue,
            JoinLeadMinutes = int.MinValue,
        });
        Writes("write: a theme with no name", new AppSettingsCopy { Theme = (AppThemeCopy)7 });

        // Every code point up to U+00FF, then a few beyond, in each kind of text the file holds.
        var sweep = new StringBuilder();
        for (int c = 0; c <= 0xFF; c++)
        {
            sweep.Append((char)c);
        }

        sweep.Append("\u0100\u017A\u2028\u2029\u200B\uFDD0\uFEFF\uFFFD\uFFFE\uFFFF\u4E2D\U0001F600\U0010FFFF");
        Writes("write: escaping in every kind of text", new AppSettingsCopy
        {
            LastCalendar = sweep.ToString(),
            DefaultCalendar = "<a href='x'>&amp;</a> + `tick` \"quoted\" back\\slash",
            WorldClocks = [new() { ZoneId = "Europe/Warsaw", Label = "Zażółć gęślą jaźń 😀" }, new() { ZoneId = sweep.ToString(), Label = sweep.ToString() }],
        });

        Read("read: the defaults as written", JsonSerializer.Serialize(new AppSettingsCopy(), AppSettingsCopy.Options));
        Read("read: an empty object", "{}");
        Read("read: null", "null");
        Read("read: empty", "");
        Read("read: white space only", " \r\n");
        Read("read: truncated", "{\"theme\": \"dark\", \"workdayStartHour\"");
        Read("read: a comment", "{\n  // mine\n  \"theme\": \"dark\"\n}");
        Read("read: a trailing comma", "{\"theme\": \"dark\",}");
        Read("read: two values", "{} {}");
        Read("read: an array", "[]");
        Read("read: keys in another case are ignored", "{\"Theme\": \"dark\", \"WORKDAYSTARTHOUR\": 5, \"workdayEndHour\": 20}");
        Read("read: unknown keys are ignored", "{\"colour\": \"red\", \"theme\": \"light\", \"nested\": {\"a\": [1, 2, {\"b\": null}]}}");
        Read("read: a key twice, the last wins", "{\"theme\": \"dark\", \"theme\": \"light\", \"workdayStartHour\": 5, \"workdayStartHour\": 6}");
        Read("read: keys in another order", "{\"backgroundNoticeShown\": true, \"theme\": \"dark\", \"worldClocks\": [], \"workdayEndHour\": 17}");
        Read("read: escaped key names", "{\"th\\u0065me\": \"dark\"}");
        foreach (string theme in new[] { "\"dark\"", "\"Dark\"", "\"DARK\"", "\"light\"", "\"system\"", "\"System\"", "\" dark\"", "\"dark \"", "\"\"", "\"night\"", "\"d\\u0061rk\"", "\"\\t dark \\n\"", "\"dark,light\"", "\"Dark, Light\"", "\"1\"", "\" 1 \"", "\"-1\"", "\"+1\"", "\"01\"", "\"0x1\"", "0", "1", "2", "3", "7", "-1", "2147483648", "1.0", "1e0", "true", "null", "[]", "{}" })
        {
            Read($"read: theme {theme}", $"{{\"theme\": {theme}}}");
        }

        foreach (string number in new[] { "9", "-0", "0", "-7", "2147483647", "-2147483648", "2147483648", "9.0", "9.5", "9e0", "1E1", "\"9\"", "null", "true", "[9]" })
        {
            Read($"read: workdayStartHour {number}", $"{{\"workdayStartHour\": {number}}}");
        }

        foreach (string flag in new[] { "true", "false", "\"true\"", "1", "0", "null", "True" })
        {
            Read($"read: startingNowAlert {flag}", $"{{\"startingNowAlert\": {flag}}}");
            Read($"read: showDeclinedEvents {flag}", $"{{\"showDeclinedEvents\": {flag}}}");
        }

        foreach (string text in new[] { "\"google:1|primary\"", "null", "\"\"", "1", "true", "[]", "\"\\u00e9\\u0026\\/\"", "\"\\ud83d\\ude00\"" })
        {
            Read($"read: lastCalendar {text}", $"{{\"lastCalendar\": {text}}}");
        }

        foreach (string clocks in new[]
                 {
                     "[]",
                     "null",
                     "[null]",
                     "[{}]",
                     "[{\"zoneId\": \"Asia/Tokyo\"}]",
                     "[{\"label\": \"Home\"}]",
                     "[{\"zoneId\": null, \"label\": null}]",
                     "[{\"ZoneId\": \"Asia/Tokyo\", \"Label\": \"Tokyo\"}]",
                     "[{\"zoneId\": \"Asia/Tokyo\", \"label\": \"Tokyo\", \"extra\": 1}]",
                     "[{\"zoneId\": 5}]",
                     "{}",
                     "\"Asia/Tokyo\"",
                 })
        {
            Read($"read: worldClocks {clocks}", $"{{\"worldClocks\": {clocks}}}");
        }

        byte[] utf8 = Encoding.UTF8.GetBytes("{\"theme\": \"dark\", \"lastCalendar\": \"zażółć\"}");
        ReadBytes("read: UTF-8 with a byte-order mark", null, "EFBBBF" + Convert.ToHexString(utf8), [0xEF, 0xBB, 0xBF, .. utf8]);
        byte[] utf16 = Encoding.Unicode.GetBytes("{\"theme\": \"dark\", \"lastCalendar\": \"zażółć\"}");
        ReadBytes("read: UTF-16 with a byte-order mark", null, "FFFE" + Convert.ToHexString(utf16), [0xFF, 0xFE, .. utf16]);
        byte[] broken = [.. Encoding.UTF8.GetBytes("{\"lastCalendar\": \"a"), 0xFF, .. Encoding.UTF8.GetBytes("b\"}")];
        ReadBytes("read: a byte that isn't UTF-8", null, Convert.ToHexString(broken), broken);
        return cases;
    }

    private static string Saved(AppSettingsCopy settings) => JsonSerializer.Serialize(settings, AppSettingsCopy.Options);

    private static SettingsValues Values(AppSettingsCopy s) => new(
        Enum.IsDefined(s.Theme) ? s.Theme.ToString() : ((int)s.Theme).ToString(CultureInfo.InvariantCulture),
        s.WorkdayStartHour, s.WorkdayEndHour, s.JoinLeadMinutes, s.StartingNowAlert, s.KeepRemindersOnScreen, s.LastCalendar,
        s.DefaultCalendar, s.ShowDeclinedEvents, s.InvitationNotifications,
        s.WorldClocks?.Select(c => c is null ? null : new WorldClockValues(c.ZoneId, c.Label)).ToList(), s.RunInBackground,
        s.BackgroundNoticeShown);

    // ---- reminders.json and invitations.json ---------------------------------------------------------------------

    /// <summary>ReminderScheduler.cs:222-233: what the file holds (ShownKeys is ignored).</summary>
    private sealed class ReminderStateCopy
    {
        public Dictionary<string, DateTimeOffset> Shown { get; set; } = [];

        public Dictionary<string, DateTimeOffset> Snoozed { get; set; } = [];

        [JsonIgnore]
        public IReadOnlySet<string> ShownKeys => Shown.Keys.ToHashSet();
    }

    /// <summary>InvitationWatcher.cs:173-177.</summary>
    private sealed class InvitationStateCopy
    {
        public HashSet<string> Known { get; set; } = [];

        public HashSet<string> Seeded { get; set; } = [];
    }

    /// <summary>
    /// One reminders.json (<c>File</c> "reminders") or invitations.json ("invitations") case, as the app loads and
    /// saves it with default serializer options. A read case has the file's text; <c>Threw</c> is the exception
    /// Deserialize threw (the app starts empty for JsonException and IOException). Values are listed in the order the
    /// collections enumerate them; <c>Shown</c> and <c>Snoozed</c> are [key, moment] with the moment in its own offset
    /// and every digit of its ticks (<c>null</c> for a missing dictionary). <c>Saved</c> is what Save writes for them
    /// (for reminders after nothing was dropped: the cut-off is the app's).
    /// </summary>
    private sealed record StateCase(
        string Name, string File, string? Text, string? Threw, IReadOnlyList<IReadOnlyList<string>>? Shown,
        IReadOnlyList<IReadOnlyList<string>>? Snoozed, IReadOnlyList<string?>? Known, IReadOnlyList<string?>? Seeded,
        string Saved);

    private static List<StateCase> StateCases()
    {
        var cases = new List<StateCase>();

        void Reminders(string name, string? text, ReminderStateCopy? given = null)
        {
            var state = given ?? new ReminderStateCopy();
            string? threw = null;
            if (text is not null)
            {
                try
                {
                    state = JsonSerializer.Deserialize<ReminderStateCopy>(text) ?? new ReminderStateCopy();
                }
                catch (Exception ex)
                {
                    state = new ReminderStateCopy();
                    threw = ex.GetType().Name;
                }
            }

            cases.Add(new StateCase(name, "reminders", text, threw, Pairs(state.Shown), Pairs(state.Snoozed), null, null,
                                    JsonSerializer.Serialize(state)));
        }

        void Invitations(string name, string? text, InvitationStateCopy? given = null)
        {
            var state = given ?? new InvitationStateCopy();
            string? threw = null;
            if (text is not null)
            {
                try
                {
                    state = JsonSerializer.Deserialize<InvitationStateCopy>(text) ?? new InvitationStateCopy();
                }
                catch (Exception ex)
                {
                    state = new InvitationStateCopy();
                    threw = ex.GetType().Name;
                }
            }

            cases.Add(new StateCase(name, "invitations", text, threw, null, null, state.Known?.ToList(), state.Seeded?.ToList(),
                                    JsonSerializer.Serialize(state)));
        }

        var warsaw = TimeSpan.FromHours(1);
        Reminders("write: empty", null);
        Reminders("write: moments with their own offsets and fractions", null, new ReminderStateCopy
        {
            Shown = new()
            {
                ["google:1|primary|evt1|2026-11-06T08:00:00Z@10"] = new DateTimeOffset(2026, 11, 6, 8, 50, 0, warsaw),
                ["google:1|primary|day|2026-11-07@600"] = new DateTimeOffset(2026, 11, 6, 14, 0, 0, TimeSpan.Zero),
                ["google:1|primary|evt2|2026-11-06T08:00:00Z|2026-11-06T09:00:00Z@start"] = new DateTimeOffset(2026, 11, 6, 10, 0, 0, TimeSpan.FromHours(-3.5)),
                ["google:2|team@group.calendar.example.com|evt3|2026-11-06T08:00:00Z@0"] = new DateTimeOffset(2026, 11, 6, 13, 45, 0, new TimeSpan(5, 45, 0)),
                ["k14"] = new DateTimeOffset(2026, 11, 6, 23, 0, 0, TimeSpan.FromHours(14)),
                ["k-12"] = new DateTimeOffset(2026, 11, 6, 0, 0, 0, TimeSpan.FromHours(-12)),
            },
            Snoozed = new()
            {
                ["0123456789ABCDEF"] = new DateTimeOffset(2026, 11, 6, 9, 5, 12, warsaw).AddTicks(3456789),
                ["1111111111111111"] = new DateTimeOffset(2026, 11, 6, 9, 5, 12, warsaw).AddTicks(1),
                ["2222222222222222"] = new DateTimeOffset(2026, 11, 6, 9, 5, 12, warsaw).AddTicks(5000000),
                ["3333333333333333"] = new DateTimeOffset(2026, 11, 6, 9, 5, 12, warsaw).AddTicks(1200000),
                ["4444444444444444"] = new DateTimeOffset(1, 1, 1, 0, 0, 0, TimeSpan.Zero),
                ["5555555555555555"] = new DateTimeOffset(9999, 12, 31, 23, 59, 59, TimeSpan.Zero).AddTicks(9999999),
            },
        });
        Reminders("write: escaping in keys", null, new ReminderStateCopy
        {
            Shown = new() { ["a<b>&'+`\"\\|zażółć|😀|\u0001\u001F\u007F"] = new DateTimeOffset(2026, 11, 6, 8, 50, 0, warsaw) },
        });

        string written = JsonSerializer.Serialize(new ReminderStateCopy
        {
            Shown = new() { ["k"] = new DateTimeOffset(2026, 11, 6, 8, 50, 0, warsaw) },
            Snoozed = new() { ["0123456789ABCDEF"] = new DateTimeOffset(2026, 11, 6, 9, 5, 12, warsaw).AddTicks(3456789) },
        });
        Reminders("read: as written", written);
        Reminders("read: null", "null");
        Reminders("read: empty", "");
        Reminders("read: truncated", "{\"Shown\":{\"k\":\"2026-11-06T08:50:00+01:00\"");
        Reminders("read: names in another case are ignored", "{\"shown\":{\"k\":\"2026-11-06T08:50:00+01:00\"},\"SNOOZED\":{}}");
        Reminders("read: unknown names are ignored", "{\"Shown\":{},\"Later\":[1,2],\"ShownKeys\":[\"x\"]}");
        Reminders("read: a missing dictionary", "{\"Snoozed\":{}}");
        Reminders("read: a null dictionary", "{\"Shown\":null,\"Snoozed\":{}}");
        Reminders("read: a key twice, the last wins", "{\"Shown\":{\"k\":\"2026-11-06T08:50:00+01:00\",\"k\":\"2026-11-07T08:50:00+01:00\"}}");
        // A moment without an offset (or a bare date) is read in the PC's own zone, so it isn't recorded: the file would
        // depend on the PC that recorded it.
        foreach (string moment in new[]
                 {
                     "2026-11-06T08:50:00+01:00", "2026-11-06T08:50:00.1234567+01:00", "2026-11-06T08:50:00.12345678+01:00",
                     "2026-11-06T08:50:00.1+01:00", "2026-11-06T08:50:00Z", "2026-11-06T08:50:00.5Z", "2026-11-06T08:50:00-00:00",
                     "2026-11-06T08:50:00+14:00", "2026-11-06T08:50:00+14:01", "2026-11-06T08:50:00+0100", "2026-11-06T08:50:00+01",
                     "2026-11-06T08:50+01:00", "2026-11-06T08:50:00.99999999+01:00", "2026-11-06T08:50:00.+01:00", "2026-11-06T08:50:00z", "2026-11-06 08:50:00+01:00",
                     "2026-11-06t08:50:00+01:00", "2026-11-06T24:00:00+01:00", "2026-02-30T08:50:00+01:00", "0001-01-01T00:00:00+00:00",
                     "0001-01-01T00:00:00+01:00", "9999-12-31T23:59:59.9999999+00:00", "9999-12-31T23:59:59-01:00", " 2026-11-06T08:50:00+01:00",
                     "2026-11-06T08:50:60+01:00", "", "x",
                 })
        {
            Reminders($"read: the moment \"{moment}\"", $"{{\"Shown\":{{\"k\":\"{moment}\"}}}}");
        }

        foreach (string value in new[] { "null", "1", "true", "{}", "[]" })
        {
            Reminders($"read: the moment {value}", $"{{\"Shown\":{{\"k\":{value}}}}}");
        }

        Invitations("write: empty", null);
        Invitations("write: in the order added", null, new InvitationStateCopy
        {
            Known = ["google:2|me@example.com|b", "google:1|me@example.com|a", "google:1|other@example.com|c<&>'+`\"\\😀"],
            Seeded = ["google:2", "google:1"],
        });

        // InvitationWatch.FindNew empties both sets and fills them again; the file is written in the order they enumerate then.
        var loaded = JsonSerializer.Deserialize<InvitationStateCopy>("{\"Known\":[\"c\",\"x\",\"a\"],\"Seeded\":[\"google:9\",\"google:1\"]}")!;
        loaded.Known.Clear();
        loaded.Known.UnionWith(["b", "a", "c", "b"]);
        loaded.Seeded.Clear();
        loaded.Seeded.UnionWith(["google:2", "google:1"]);
        Invitations("write: emptied and filled again, as FindNew does", null, loaded);

        Invitations("read: as written", "{\"Known\":[\"google:1|me@example.com|a\",\"x\"],\"Seeded\":[\"google:1\"]}");
        Invitations("read: null", "null");
        Invitations("read: empty", "");
        Invitations("read: a missing set", "{\"Seeded\":[\"google:1\"]}");
        Invitations("read: a null set", "{\"Known\":null,\"Seeded\":[]}");
        Invitations("read: a null entry", "{\"Known\":[null,\"a\"],\"Seeded\":[]}");
        Invitations("read: an entry twice", "{\"Known\":[\"a\",\"b\",\"a\"],\"Seeded\":[]}");
        Invitations("read: names in another case are ignored", "{\"known\":[\"a\"],\"Seeded\":[\"google:1\"]}");
        Invitations("read: a number entry", "{\"Known\":[1],\"Seeded\":[]}");
        Invitations("read: an object for a set", "{\"Known\":{},\"Seeded\":[]}");
        return cases;
    }

    private static List<IReadOnlyList<string>>? Pairs(Dictionary<string, DateTimeOffset>? values) =>
        values?.Select(p => (IReadOnlyList<string>)new[] { p.Key, AppMoment(p.Value) }).ToList();

    /// <summary>A moment in its own offset with all seven digits of its ticks, so nothing is hidden.</summary>
    private static string AppMoment(DateTimeOffset moment) =>
        moment.ToString("yyyy-MM-dd'T'HH:mm:ss.fffffffzzz", CultureInfo.InvariantCulture);

    // ---- Copied logic -----------------------------------------------------------------------------------------------

    private sealed record IdCase(string Key, string Id);

    /// <summary>
    /// A copy of ReminderScheduler.When over a span (its <c>Start</c>, <c>End</c> and <c>AllDay</c>) at the clock time
    /// <c>Now</c>; TimeText.LongDate and TimeRange are written as markers: "LongDate(2026-11-06)" and
    /// "TimeRange(2026-11-06T09:00:00|2026-11-06T10:00:00)".
    /// </summary>
    private sealed record WhenCase(string Start, string End, bool AllDay, bool StartingNow, string Now, string Text);

    /// <summary>
    /// A copy of the snooze time in ReminderScheduler.HandleAsync: the user chose <c>Choice</c> (null for none) at the
    /// moment <c>Now</c>, for an item whose span starts at the clock time <c>Start</c>, with <c>Zone</c> as the PC's.
    /// <c>Until</c> is what was saved, in its own offset.
    /// </summary>
    private sealed record SnoozeCase(string Zone, string Now, string Start, string? Choice, string Until);

    /// <summary>A copy of CalendarItemViewModel.ParseColor: "#rrggbb" for what it gives.</summary>
    private sealed record ColorCase(string? Text, string Color);

    private sealed record AppLogicCase(
        IReadOnlyList<IdCase> Ids, IReadOnlyList<WhenCase> When, IReadOnlyList<SnoozeCase> Snooze, IReadOnlyList<ColorCase> Colors);

    private static AppLogicCase AppLogic()
    {
        var ids = new[]
            {
                "", "google:1|primary|evt1|2026-11-06T08:00:00Z", "google:1|primary|day|2026-11-07",
                "google:2|team@group.calendar.example.com|series_R20261106|2026-11-06T08:00:00Z", "zażółć gęślą jaźń", "😀",
            }
            .Select(k => new IdCase(k, IdOfCopy(k)))
            .ToList();

        var when = new List<WhenCase>();
        var now = new DateTime(2026, 11, 6, 9, 0, 0);
        void When(DateTime start, DateTime end, bool allDay, bool startingNow, DateTime at) => when.Add(new WhenCase(
            AppClock(start), AppClock(end), allDay, startingNow, AppClock(at), WhenCopy(new LocalSpan(start, end, allDay), startingNow, at)));

        foreach (double minutes in new[]
                 {
                     -1440, -90, -61, -60.5, -59.5, -2.5, -1.5, -1, -0.999, -0.5, 0, 0.5, 0.999, 1, 1.4, 1.5, 2.5, 3.5, 4.5, 30,
                     59.4, 59.5, 60, 600, 899, 900, 1440, 2000, 4320, 60 * 24 * 60,
                 })
        {
            var start = now.AddMinutes(minutes);
            When(start, start.AddHours(1), false, false, now);
        }

        When(now.AddMinutes(2.5).AddTicks(1), now.AddMinutes(3.5), false, false, now);
        When(now.AddMinutes(2.5).AddTicks(-1), now.AddMinutes(3.5), false, false, now);
        When(now.AddMinutes(-2.5).AddTicks(-1), now, false, false, now);
        When(now.AddMinutes(10), now.AddMinutes(40), false, true, now);
        When(now.AddMinutes(-10), now.AddMinutes(40), false, true, now);
        When(now.AddMinutes(10), now.AddMinutes(10), false, false, now);
        When(new DateTime(2026, 11, 6, 23, 30, 0), new DateTime(2026, 11, 7, 0, 30, 0), false, false, new DateTime(2026, 11, 6, 23, 0, 0));
        When(new DateTime(2026, 11, 7, 0, 30, 0), new DateTime(2026, 11, 7, 1, 30, 0), false, false, new DateTime(2026, 11, 6, 23, 0, 0));
        When(new DateTime(2026, 11, 7, 0, 30, 0), new DateTime(2026, 11, 7, 1, 30, 0), false, false, new DateTime(2026, 11, 6, 21, 0, 0));
        When(new DateTime(2027, 1, 1, 9, 0, 0), new DateTime(2027, 1, 1, 10, 0, 0), false, false, new DateTime(2026, 12, 31, 9, 0, 0));
        When(new DateTime(2027, 1, 2, 9, 0, 0), new DateTime(2027, 1, 2, 10, 0, 0), false, false, new DateTime(2026, 12, 31, 9, 0, 0));
        foreach (int days in new[] { -1, 0, 1, 2, 400 })
        {
            var day = now.Date.AddDays(days);
            When(day, day.AddDays(1), true, false, now);
            When(day, day.AddDays(3), true, true, now);
            When(day.AddHours(9), day.AddHours(33), false, false, now);
        }

        When(now.AddHours(1), now.AddHours(25).AddTicks(-1), false, false, now);

        var snooze = new List<SnoozeCase>();
        void Snooze(string zoneId, DateTimeOffset at, DateTime start, string? choice)
        {
            var zone = TimeZoneInfo.FindSystemTimeZoneById(zoneId);
            snooze.Add(new SnoozeCase(zoneId, AppMoment(at), AppClock(start), choice, AppMoment(SnoozeCopy(zone, at, start, choice))));
        }

        var nowWarsaw = new DateTimeOffset(2026, 11, 6, 9, 0, 0, TimeSpan.FromHours(1)).AddTicks(1234567);
        foreach (string? choice in new[] { "1", "5", "10", "15", "start", null, "", "abc", " 7 ", "+3", "-2", "007", "99999999999", "2147483647", "1.5", "٣" })
        {
            Snooze("Europe/Warsaw", nowWarsaw, new DateTime(2026, 11, 6, 9, 30, 0), choice);
        }

        foreach (int seconds in new[] { 59, 60, 61, -60 })
        {
            Snooze("Europe/Warsaw", nowWarsaw, nowWarsaw.DateTime.AddSeconds(seconds), "start");
        }

        // The PC's offset changes between now and the event, and the event's clock time is skipped or happens twice.
        Snooze("Europe/Warsaw", new DateTimeOffset(2026, 3, 28, 22, 0, 0, TimeSpan.FromHours(1)), new DateTime(2026, 3, 29, 2, 30, 0), "start");
        Snooze("Europe/Warsaw", new DateTimeOffset(2026, 3, 28, 22, 0, 0, TimeSpan.FromHours(1)), new DateTime(2026, 3, 29, 3, 30, 0), "start");
        Snooze("Europe/Warsaw", new DateTimeOffset(2026, 10, 24, 22, 0, 0, TimeSpan.FromHours(2)), new DateTime(2026, 10, 25, 2, 30, 0), "start");
        Snooze("Europe/Warsaw", new DateTimeOffset(2026, 10, 25, 2, 59, 0, TimeSpan.FromHours(2)), new DateTime(2026, 10, 25, 2, 30, 0), "10");
        Snooze("America/Santiago", new DateTimeOffset(2026, 9, 5, 12, 0, 0, TimeSpan.FromHours(-4)), new DateTime(2026, 9, 6, 0, 0, 0), "start");
        Snooze("Australia/Lord_Howe", new DateTimeOffset(2026, 10, 3, 12, 0, 0, TimeSpan.FromHours(10.5)), new DateTime(2026, 10, 4, 2, 15, 0), "start");
        Snooze("Asia/Kolkata", new DateTimeOffset(2026, 11, 6, 9, 0, 0, new TimeSpan(5, 30, 0)), new DateTime(2026, 11, 6, 15, 0, 0), "start");

        var colors = new[]
            {
                "#039be5", "#FFFFFF", "#a4BDfc", "#000000", "#fff", "039be5", "#039be", "#039be5f", "# 12345", "#12345 ", "#\t12345",
                "#\n12345", "#12345\r", "#  1234", "#12 345", "#\u00A012345", "#１２３４５", "#12345\0", "#\012345", "#0x1234",
                "#-12345", "#+12345", "#ggg000", "", "#", null, "#\u0661\u0662\u0663\u0664\u0665\u0666", "x039be5",
            }
            .Select(t => new ColorCase(t, ParseColorCopy(t)))
            .ToList();

        return new AppLogicCase(ids, when, snooze, colors);
    }

    /// <summary>ReminderScheduler.cs:218-219.</summary>
    private static string IdOfCopy(string occurrenceKey) =>
        Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(occurrenceKey)))[..16];

    /// <summary>ReminderScheduler.cs:185-215, with <c>item.Span</c> given as <paramref name="span"/>.</summary>
    private static string WhenCopy(LocalSpan span, bool startingNow, DateTime now)
    {
        if (span.IsAllDayLike)
        {
            var day = span.FirstDay;
            var today = DateOnly.FromDateTime(now);
            string which = day == today ? "Today" : day == today.AddDays(1) ? "Tomorrow" : LongDateMarker(day);
            return $"{which} · All day";
        }

        string range = TimeRangeMarker(span.Start, span.End);
        double minutes = (span.Start - now).TotalMinutes;
        if (startingNow || Math.Abs(minutes) < 1)
        {
            return $"Starting now · {range}";
        }

        if (minutes > 0)
        {
            int m = (int)Math.Round(minutes);
            string inText = m < 60 ? $"In {m} {(m == 1 ? "minute" : "minutes")}"
                : DateOnly.FromDateTime(span.Start) == DateOnly.FromDateTime(now) ? "Later today"
                : DateOnly.FromDateTime(span.Start) == DateOnly.FromDateTime(now).AddDays(1) ? "Tomorrow"
                : LongDateMarker(DateOnly.FromDateTime(span.Start));
            return $"{inText} · {range}";
        }

        int ago = (int)Math.Round(-minutes);
        return $"Started {ago} {(ago == 1 ? "minute" : "minutes")} ago · {range}";
    }

    private static string LongDateMarker(DateOnly day) => $"LongDate({day.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture)})";

    private static string TimeRangeMarker(DateTime start, DateTime end) => $"TimeRange({AppClock(start)}|{AppClock(end)})";

    /// <summary>
    /// ReminderScheduler.cs:106-108 at <paramref name="now"/>, with <paramref name="zone"/> for TimeZoneInfo.Local:
    /// DateTimeOffset.Now is now in the zone's offset, DateTime.Now its clock time, and new DateTimeOffset(DateTime)
    /// takes the zone's GetUtcOffset of the clock time.
    /// </summary>
    private static DateTimeOffset SnoozeCopy(TimeZoneInfo zone, DateTimeOffset now, DateTime start, string? choice)
    {
        var localNow = TimeZoneInfo.ConvertTime(now, zone);
        return choice == "start" && start > localNow.DateTime.AddMinutes(1)
            ? new DateTimeOffset(start, zone.GetUtcOffset(start))
            : localNow.AddMinutes(int.TryParse(choice, out int minutes) ? minutes : 5);
    }

    /// <summary>AccountsViewModel.cs:319-328, giving the colour as "#rrggbb".</summary>
    private static string ParseColorCopy(string? hex)
    {
        if (hex is { Length: 7 } && hex[0] == '#'
            && uint.TryParse(hex.AsSpan(1), NumberStyles.HexNumber, CultureInfo.InvariantCulture, out uint rgb))
        {
            return $"#{(byte)(rgb >> 16):x2}{(byte)(rgb >> 8):x2}{(byte)rgb:x2}";
        }

        return "#039be5";
    }

    /// <summary>A clock time; fractions of a second only where there are some.</summary>
    private static string AppClock(DateTime time) => time.ToString("yyyy-MM-dd'T'HH:mm:ss.FFFFFFF", CultureInfo.InvariantCulture);
}

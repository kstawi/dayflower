// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Reflection;

/// <summary>
/// The golden file for how the PC's own time zone reads a clock time (the Windows crate's `zone`): made-up yearly
/// rules in Windows' own form, and what .NET gives a clock time in a zone built from them, the way the C# app's
/// `TimeZones.At` asks (GetUtcOffset and IsInvalidTime of an unspecified time, a skipped time moved an hour on).
/// </summary>
/// <remarks>
/// .NET makes the zone's rules from Windows' data with its own private `CreateAdjustmentRuleFromTimeZoneInformation`,
/// called here by reflection for each made-up year, and puts them together as its `TryCreateAdjustmentRules` does
/// (copied below: the first year's rule reaches back to the year 1, the last one's on to 9999). The zone is then made
/// with TimeZoneInfo.CreateCustomTimeZone, which goes to the private constructor a zone read from the registry goes
/// to; GetUtcOffset of an unspecified time and IsInvalidTime use only the zone's base offset and rules, whatever made
/// it. Nothing here depends on the machine's own zones, but it does depend on those private .NET names (10.0.14): if
/// a later .NET renames them, recording stops with an error.
/// </remarks>
internal static partial class Corpus
{
    /// <summary>One year's rule as Windows stores it: biases in minutes (UTC = local + bias), dates as SYSTEMTIME's
    /// fields (year, month, day of week, day or week, hour, minute, second, millisecond).</summary>
    private sealed record WindowsRule(
        int Bias, int StandardBias, int DaylightBias, int[] StandardDate, int[] DaylightDate);

    /// <summary>A clock time, .NET's offset for it in minutes, whether it's skipped, and TimeZones.At's moment (UTC)
    /// and offset in minutes.</summary>
    private sealed record LocalProbe(string Clock, int Offset, bool Skipped, string AtUtc, int AtOffset);

    private sealed record LocalZoneCase(
        string Name, WindowsRule Default, int FirstYear, IReadOnlyList<WindowsRule> Years,
        IReadOnlyList<LocalProbe> Probes);

    private static void RecordLocalZones(string folder)
    {
        static int[] Floating(
            int month, int dayOfWeek, int week, int hour, int minute = 0, int second = 0, int ms = 0) =>
            [0, month, dayOfWeek, week, hour, minute, second, ms];
        // A year other than 0 makes an absolute date, which .NET reads as that day in every year.
        static int[] Fixed(int month, int day, int hour) => [2001, month, 0, day, hour, 0, 0, 0];
        int[] none = [0, 0, 0, 0, 0, 0, 0, 0];
        WindowsRule Rule(int bias, int daylightBias, int[] standardDate, int[] daylightDate) =>
            new(bias, 0, daylightBias, standardDate, daylightDate);
        WindowsRule NoDst(int bias) => new(bias, 0, -60, none, none);
        var cet = Rule(-60, -60, Floating(10, 0, 5, 3), Floating(3, 0, 5, 2));

        // 1 January 2010 and 31 December 2010 are both Fridays: daylight saving the whole year, as Windows writes it.
        var wholeYear = Rule(-60, -60, Floating(12, 5, 5, 23, 59, 59, 999), Floating(1, 5, 1, 0));
        var newBias = Rule(-120, -60, Floating(10, 0, 5, 3), Floating(3, 0, 5, 2));
        var startEqualsEnd = Rule(-120, -60, Floating(3, 0, 5, 2), Floating(3, 0, 5, 2));
        var southern = Rule(180, -60, Floating(2, 6, 3, 23, 59, 59, 999), Floating(10, 6, 3, 23, 59, 59, 999));
        var newYearsEve = Rule(-600, -60, Floating(3, 0, 1, 3), Floating(12, 3, 5, 23, 30));
        var cases = new List<LocalZoneCase>
        {
            Case("one rule", cet, 0, [], 2025, 2027),
            Case("one Dynamic DST year, read for every year", NoDst(-60), 2020, [cet], 2019, 2021),
            Case(
                "daylight saving from 1 January to 31 December 23:59:59.999 between ordinary years, "
                + "then a new base offset",
                cet, 2009, [cet, wholeYear, cet, NoDst(-120), newBias], 2008, 2014),
            Case(
                "daylight saving from November to a January week rule at midnight (the year's end)",
                NoDst(240), 2004,
                [
                    Rule(240, -60, Floating(1, 4, 1, 0), Floating(11, 2, 1, 0)),
                    Rule(240, -60, Floating(2, 6, 3, 23), Floating(10, 0, 3, 0)),
                ],
                2003, 2006),
            Case(
                "daylight saving from 1 January on the new year's clock (a new base offset)",
                NoDst(-420), 2013,
                [NoDst(-420), Rule(-360, -60, Floating(10, 0, 5, 2), Floating(1, 3, 1, 0)), NoDst(-360)],
                2012, 2016),
            Case(
                "negative daylight saving from October to a January week rule at midnight (the year's end)",
                NoDst(-60), 2020,
                [NoDst(-60), Rule(-60, 60, Floating(1, 0, 1, 0), Floating(10, 0, 5, 3)), NoDst(-60)],
                2019, 2022),
            Case(
                "negative daylight saving at the turn of the year",
                NoDst(0), 2017,
                [
                    NoDst(0),
                    Rule(-60, 60, Floating(1, 1, 1, 1), Floating(1, 1, 1, 0)),
                    Rule(0, -60, Floating(1, 2, 1, 2), Floating(1, 2, 1, 0)),
                    NoDst(0),
                ],
                2016, 2020),
            Case(
                "southern daylight saving across the new year, ending with a year without it",
                southern, 2017,
                [
                    southern,
                    Rule(180, -60, Floating(2, 6, 3, 23, 59, 59, 999), Floating(11, 6, 1, 23, 59, 59, 999)),
                    NoDst(180),
                ],
                2016, 2020),
            Case(
                "fixed dates on the 30th of February and the 31st of April, cut to the month's end (a leap year too)",
                Rule(-60, -60, Fixed(4, 31, 3), Fixed(2, 30, 2)), 0, [], 2023, 2025),
            Case(
                "a year whose start equals its end has no rule, and loses its bias",
                cet, 2009, [cet, startEqualsEnd, cet], 2009, 2011),
            // 31 December 2025 is the last Wednesday of the year: its skipped hour runs into 2026.
            Case(
                "daylight saving starting at 23:30 on the last Wednesday of December, across the new year",
                newYearsEve, 0, [], 2024, 2027),
            Case(
                "the same as one Dynamic DST year among others",
                NoDst(-600), 2024,
                [NoDst(-600), newYearsEve, newYearsEve],
                2024, 2027),
        };
        Write(folder, "zone-local-reading", cases);
    }

    private static readonly Assembly CoreLib = typeof(object).Assembly;
    private const BindingFlags PrivateStatic = BindingFlags.NonPublic | BindingFlags.Static;
    private const BindingFlags AnyInstance = BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic;

    private static LocalZoneCase Case(
        string name, WindowsRule @default, int firstYear, WindowsRule[] years, int fromYear, int toYear)
    {
        var rules = AdjustmentRules(@default, firstYear, years);
        var zone = TimeZoneInfo.CreateCustomTimeZone(
            "Made up", TimeSpan.FromMinutes(-@default.Bias), "Made up", "Made up", "Made up", rules);

        // Around each 1 January and each daylight-saving start and end: every 30 minutes for 3 hours either side, the
        // seconds either side, and the last two ticks before.
        var transitionTime = typeof(TimeZoneInfo).GetMethod("TransitionTimeToDateTime", PrivateStatic)!;
        var centers = new SortedSet<DateTime>();
        for (int year = fromYear; year <= toYear; year++)
        {
            centers.Add(new DateTime(year, 1, 1));
            foreach (var rule in rules.Where(r => r.DateStart.Year <= year && year <= r.DateEnd.Year))
            {
                centers.Add((DateTime)transitionTime.Invoke(null, [year, rule.DaylightTransitionStart])!);
                centers.Add((DateTime)transitionTime.Invoke(null, [year, rule.DaylightTransitionEnd])!);
            }
        }

        var clocks = new SortedSet<DateTime>();
        foreach (var center in centers)
        {
            for (int minutes = -180; minutes <= 180; minutes += 30)
            {
                clocks.Add(center.AddMinutes(minutes));
            }

            clocks.UnionWith([center.AddSeconds(-1), center.AddSeconds(1), center.AddTicks(-1), center.AddTicks(-2)]);
        }

        var probes = clocks.Select(clock =>
        {
            var unspecified = DateTime.SpecifyKind(clock, DateTimeKind.Unspecified);
            bool skipped = zone.IsInvalidTime(unspecified);
            // TimeZones.At (src/Dayflower.App/Calendar/TimeZones.cs:46-57), copied.
            var moved = skipped ? unspecified.AddHours(1) : unspecified;
            var at = new DateTimeOffset(moved, zone.GetUtcOffset(moved));
            return new LocalProbe(
                unspecified.ToString("yyyy-MM-ddTHH:mm:ss.fffffff", CultureInfo.InvariantCulture),
                (int)zone.GetUtcOffset(unspecified).TotalMinutes, skipped,
                at.UtcDateTime.ToString("yyyy-MM-ddTHH:mm:ss.fffffffZ", CultureInfo.InvariantCulture),
                (int)at.Offset.TotalMinutes);
        }).ToList();
        return new LocalZoneCase(name, @default, firstYear, years, probes);
    }

    /// <summary>TryCreateAdjustmentRules (TimeZoneInfo.Win32.cs), copied, over .NET's own rule maker.</summary>
    private static TimeZoneInfo.AdjustmentRule[] AdjustmentRules(
        WindowsRule @default, int firstYear, WindowsRule[] years)
    {
        var start = DateTime.MinValue.Date;
        var end = DateTime.MaxValue.Date;
        List<TimeZoneInfo.AdjustmentRule?> made = years.Length switch
        {
            0 => [AdjustmentRule(@default, start, end, @default.Bias)],
            1 => [AdjustmentRule(years[0], start, end, @default.Bias)],
            _ => years.Select((rule, i) => AdjustmentRule(
                rule,
                i == 0 ? start : new DateTime(firstYear + i, 1, 1),
                i == years.Length - 1 ? end : new DateTime(firstYear + i, 12, 31),
                @default.Bias)).ToList(),
        };
        return made.OfType<TimeZoneInfo.AdjustmentRule>().ToArray();
    }

    /// <summary>.NET's private CreateAdjustmentRuleFromTimeZoneInformation, given a rule as Windows stores it.</summary>
    private static TimeZoneInfo.AdjustmentRule? AdjustmentRule(
        WindowsRule rule, DateTime start, DateTime end, int defaultBias)
    {
        var tziType = CoreLib.GetType("Interop+Kernel32+REG_TZI_FORMAT", throwOnError: true)!;
        var systemTimeType = CoreLib.GetType("Interop+Kernel32+SYSTEMTIME", throwOnError: true)!;
        object SystemTime(int[] f)
        {
            object st = Activator.CreateInstance(systemTimeType)!;
            string[] names = ["Year", "Month", "DayOfWeek", "Day", "Hour", "Minute", "Second", "Milliseconds"];
            for (int i = 0; i < names.Length; i++)
            {
                var field = systemTimeType.GetField(names[i], AnyInstance)!;
                field.SetValue(st, Convert.ChangeType(f[i], field.FieldType, CultureInfo.InvariantCulture));
            }

            return st;
        }

        object tzi = Activator.CreateInstance(tziType)!;
        void Set(string name, object value) =>
            tziType.GetField(name, AnyInstance)!.SetValue(tzi, value);
        Set("Bias", rule.Bias);
        Set("StandardBias", rule.StandardBias);
        Set("DaylightBias", rule.DaylightBias);
        Set("StandardDate", SystemTime(rule.StandardDate));
        Set("DaylightDate", SystemTime(rule.DaylightDate));
        var make = typeof(TimeZoneInfo).GetMethod("CreateAdjustmentRuleFromTimeZoneInformation", PrivateStatic)!;
        return (TimeZoneInfo.AdjustmentRule?)make.Invoke(null, [tzi, start, end, defaultBias]);
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Text.RegularExpressions;
using Dayflower.Core.Editing;
using Dayflower.Core.Model;

/// <summary>
/// Golden files for editing: reading, writing and describing repeat rules (RecurrenceRule), ending, continuing and
/// moving a series (SeriesSplit, SeriesShift), and what an edit and its target say about themselves (EventEdit,
/// EventTarget).
/// </summary>
/// <remarks>
/// A case that turns on a time zone lists in <c>Offsets</c> what the C# code converted in that zone and the UTC offset
/// .NET's zone data (Windows') gave it: "zone instant offset" for an instant it read in the zone (the instant ends in
/// Z), "zone local-time offset" for a wall-clock time it placed in the zone. The Rust port takes zone rules from IANA's
/// data instead (decided by the project owner on 2026-12-07), so its test lets a case differ only where jiff gives one
/// of those another offset. A zone .NET doesn't know is listed as "zone unknown": C# treats it as no zone. Descriptions
/// use the display languages of date-names.json, whose names the Rust test reads.
/// </remarks>
internal static partial class Corpus
{
    /// <summary>A RecurrenceRule's values: days as DayOfWeek names, Until as yyyy-MM-dd.</summary>
    private sealed record EditingRule(
        string Frequency, int Interval, IReadOnlyList<string> Days, int? WeekOfMonth, int? Count, string? Until);

    /// <summary>
    /// RecurrenceRule.Parse of a line for a start, and the parsed rule written back by ToRRule ("throws" and the
    /// exception's name where ToRRule throws; <c>Error</c> is Parse's own).
    /// </summary>
    private sealed record EditingParseCase(
        string Name, string Line, string Start, string? TimeZone, EditingRule? Rule = null, string? Rewritten = null,
        string? Error = null, IReadOnlyList<string>? Offsets = null);

    /// <summary>RecurrenceRule.ToRRule of a rule for a start, and that line read back by Parse.</summary>
    private sealed record EditingBuildCase(
        string Name, EditingRule Rule, string Start, string? TimeZone, string? Line = null, EditingRule? ReadBack = null,
        string? Error = null, IReadOnlyList<string>? Offsets = null);

    /// <summary>RecurrenceRule.Describe, in display language <c>Names</c>, of the rule a line reads as.</summary>
    private sealed record EditingDescribeCase(
        string Name, string Names, string Line, string Start, string? TimeZone, string? Description = null,
        string? Error = null, IReadOnlyList<string>? Offsets = null);

    /// <summary>
    /// SeriesSplit for one occurrence, in the order the app calls it: OccurrencesBefore of the series (when
    /// <c>Start</c> is given) or the <c>Given</c> count, then ContinueAfter with that count, then EndBefore.
    /// <c>Error</c> names the call that threw; the calls after it aren't made.
    /// </summary>
    private sealed record EditingSplitCase(
        string Name, IReadOnlyList<string> Recurrence, string OccurrenceStart, string? TimeZone, string? Start = null,
        string? End = null, int? Given = null, IReadOnlyList<string>? EndBefore = null, int? OccurrencesBefore = null,
        IReadOnlyList<string>? ContinueAfter = null, string? Error = null, IReadOnlyList<string>? Offsets = null);

    /// <summary>SeriesShift.Move of a series whose occurrence moved; the occurrence is in the series' zone.</summary>
    private sealed record EditingShiftCase(
        string Name, string SeriesStart, string SeriesEnd, string? SeriesTimeZone, string OccurrenceStart, string NewStart,
        string NewEnd, string? NewTimeZone, string? Start = null, string? End = null, string? Error = null,
        IReadOnlyList<string>? Offsets = null);

    /// <summary>An EventEdit with nothing or one property (<c>Set</c>) given.</summary>
    private sealed record EditingEditCase(string Name, string? Set, bool IsEmpty, bool AffectsGuests);

    /// <summary>An EventTarget for an event with or without recurrence lines and a series ID.</summary>
    private sealed record EditingTargetCase(
        string Name, bool HasRecurrence, string? RecurringEventId, string CalendarId, bool IsRepeating, string? SeriesId);

    // Friday 6 November 2026, 10:00 in Warsaw, the C# tests' start.
    private const string Friday10 = "2026-11-06T10:00:00+01:00";

    // The display languages date-names.json has names for.
    private static readonly string[] EditingCultures = ["en-US", "pl-PL", "de-DE", "ru-RU", "ja-JP", "th-TH", "ar-SA", "fa-IR"];

    private static void RecordEditing(string folder)
    {
        Write(folder, "editing-parse", EditingParse());
        Write(folder, "editing-build", EditingBuild());
        Write(folder, "editing-describe", EditingDescribe());
        Write(folder, "editing-split", EditingSplit());
        Write(folder, "editing-shift", EditingShift());
        Write(folder, "editing-edits", EditingEdits());
        Write(folder, "editing-targets", EditingTargets());
    }

    // ---- RecurrenceRule.Parse -------------------------------------------------------------------------------

    private static List<EditingParseCase> EditingParse()
    {
        var cases = new List<EditingParseCase>();
        void Add(string name, string line, string start = Friday10, string? zone = Warsaw)
        {
            var time = Time(start, zone);
            var input = new EditingParseCase(name, line, start, zone, Offsets: EditingOffsets(zone, time.DateTime, EditingUntilInstant(line)));
            RecurrenceRule? rule;
            try
            {
                rule = RecurrenceRule.Parse(line, time);
            }
            catch (Exception ex)
            {
                cases.Add(input with { Error = ex.GetType().Name });
                return;
            }

            if (rule is null)
            {
                cases.Add(input);
                return;
            }

            string rewritten = EditingRewrite(rule, time);
            cases.Add(input with
            {
                Rule = EditingRuleOf(rule),
                Rewritten = rewritten,
                Offsets = EditingOffsetsUsed(zone, z => EditingInstants(z, time.DateTime, EditingUntilInstant(line))
                    .Concat(EditingUntilWritten(z, rewritten, rule.Until))),
            });
        }

        // The C# tests' own cases (RecurrenceRuleTests).
        foreach (string line in EditingTestLines)
        {
            Add($"test: {line}", line);
        }

        foreach (string line in new[] { "RRULE:FREQ=MONTHLY;BYSETPOS=-1;BYDAY=MO,TU,WE,TH,FR", "RRULE:FREQ=MONTHLY;BYMONTHDAY=15", "RRULE:FREQ=HOURLY", "RRULE:FREQ=MONTHLY;BYDAY=2MO" })
        {
            Add($"test: left alone: {line}", line);
        }

        // How the line is split into parts.
        Add("text: lowercase", "rrule:freq=weekly;byday=mo;count=3");
        Add("text: no RRULE: prefix", "FREQ=DAILY;COUNT=3");
        Add("text: an empty part", "RRULE:FREQ=DAILY;;COUNT=3");
        Add("text: a part without =", "RRULE:FREQ=DAILY;COUNT");
        Add("text: a part with two =", "RRULE:FREQ=DAILY;COUNT=3=4");
        Add("text: an empty name", "RRULE:FREQ=DAILY;=3");
        Add("text: a name with a space", "RRULE:FREQ=DAILY; COUNT=3");
        Add("text: an unknown part", "RRULE:FREQ=DAILY;X-NAME=1");
        Add("text: BYHOUR", "RRULE:FREQ=DAILY;BYHOUR=9");
        Add("text: WKST with any value", "RRULE:FREQ=WEEKLY;WKST=XX");
        Add("text: no FREQ", "RRULE:COUNT=3");
        Add("text: an EXRULE line", "EXRULE:FREQ=DAILY");
        Add("text: every minute", "RRULE:FREQ=MINUTELY");

        // Parts are upper-cased with .NET's invariant casing, then must be unique.
        Add("casing: dotless i stays as it is", "RRULE:FREQ=DAıLY");
        Add("casing: dotted capital I stays as it is", "RRULE:FREQ=DAİLY");
        Add("casing: long s becomes S", "RRULE:FREQ=WEEKLY;BYDAY=ſU");
        Add("casing: a name given twice in two cases", "RRULE:FREQ=DAILY;freq=daily");
        Add("casing: non-ASCII names equal once upper-cased", "RRULE:FREQ=DAILY;Xé=1;XÉ=2");
        Add("repeated: COUNT twice", "RRULE:FREQ=DAILY;COUNT=1;COUNT=2");

        // Numbers are read as .NET's int.TryParse reads them, in the invariant culture.
        foreach (var (label, value) in new[]
                 {
                     ("zero", "0"), ("minus one", "-1"), ("a plus sign", "+2"), ("a leading space", " 2"), ("a trailing tab", "2\t"),
                     ("a leading zero", "02"), ("a trailing NUL", "2\0"), ("NUL then a space", "2\0 "), ("the largest int", "2147483647"),
                     ("past the largest int", "2147483648"), ("an Arabic-Indic digit", "٢"), ("a no-break space", " 2"),
                     ("a decimal point", "1.0"), ("minus zero", "-0"),
                 })
        {
            Add($"number: INTERVAL with {label}", $"RRULE:FREQ=DAILY;INTERVAL={value}");
        }

        Add("number: COUNT=0", "RRULE:FREQ=DAILY;COUNT=0");
        Add("number: COUNT=1", "RRULE:FREQ=DAILY;COUNT=1");
        Add("number: COUNT=+5", "RRULE:FREQ=DAILY;COUNT=+5");
        Add("number: COUNT=-1", "RRULE:FREQ=DAILY;COUNT=-1");
        Add("count and until: both are kept", "RRULE:FREQ=DAILY;COUNT=3;UNTIL=20261218");

        // BYDAY on weekly rules: the days, in Monday-first order.
        Add("weekly: an empty day", "RRULE:FREQ=WEEKLY;BYDAY=MO,,WE");
        Add("weekly: an empty BYDAY", "RRULE:FREQ=WEEKLY;BYDAY=");
        Add("weekly: a numbered day", "RRULE:FREQ=WEEKLY;BYDAY=1MO");
        Add("weekly: a day given twice", "RRULE:FREQ=WEEKLY;BYDAY=FR,FR,MO");
        Add("weekly: all seven days", "RRULE:FREQ=WEEKLY;BYDAY=SU,MO,TU,WE,TH,FR,SA");
        Add("weekly: Sunday before Monday", "RRULE:FREQ=WEEKLY;BYDAY=SU,MO");

        // BYDAY on monthly rules: one numbered day, the start's weekday.
        Add("monthly: a plus sign", "RRULE:FREQ=MONTHLY;BYDAY=+1FR");
        Add("monthly: a leading zero", "RRULE:FREQ=MONTHLY;BYDAY=01FR");
        Add("monthly: a leading space", "RRULE:FREQ=MONTHLY;BYDAY= 1FR");
        Add("monthly: a trailing space", "RRULE:FREQ=MONTHLY;BYDAY=1FR ");
        Add("monthly: the fourth Friday", "RRULE:FREQ=MONTHLY;BYDAY=4FR", "2026-11-27T10:00:00+01:00");
        Add("monthly: the fifth Friday", "RRULE:FREQ=MONTHLY;BYDAY=5FR", "2026-10-30T10:00:00+01:00");
        Add("monthly: the last Friday at the month end", "RRULE:FREQ=MONTHLY;BYDAY=-1FR", "2026-10-30T10:00:00+01:00");
        Add("monthly: week zero", "RRULE:FREQ=MONTHLY;BYDAY=0FR");
        Add("monthly: the second to last", "RRULE:FREQ=MONTHLY;BYDAY=-2FR");
        Add("monthly: two days", "RRULE:FREQ=MONTHLY;BYDAY=1FR,3FR");
        Add("monthly: no number", "RRULE:FREQ=MONTHLY;BYDAY=FR");
        Add("monthly: a euro sign as the day", "RRULE:FREQ=MONTHLY;BYDAY=1€");
        Add("monthly: a euro sign as the number", "RRULE:FREQ=MONTHLY;BYDAY=€FR");
        Add("monthly: another weekday than the start's", "RRULE:FREQ=MONTHLY;BYDAY=1TH");
        Add("daily: BYDAY", "RRULE:FREQ=DAILY;BYDAY=FR");
        Add("yearly: BYDAY", "RRULE:FREQ=YEARLY;BYDAY=1FR");

        // BYMONTHDAY and BYMONTH that repeat the start's day or month, on any frequency.
        Add("by part: the start's day of the month", "RRULE:FREQ=MONTHLY;BYMONTHDAY=6");
        Add("by part: the start's day with a leading zero", "RRULE:FREQ=MONTHLY;BYMONTHDAY=06");
        Add("by part: the start's month and day", "RRULE:FREQ=YEARLY;BYMONTH=11;BYMONTHDAY=6");
        Add("by part: another month", "RRULE:FREQ=YEARLY;BYMONTH=12");
        Add("by part: daily on the start's day of the month", "RRULE:FREQ=DAILY;BYMONTHDAY=6");
        Add("by part: weekly in the start's month", "RRULE:FREQ=WEEKLY;BYMONTH=11");
        Add("by part: monthly in the start's month", "RRULE:FREQ=MONTHLY;BYMONTH=11");

        // UNTIL: a date, a UTC time, or a time without Z (read as UTC); the last day in the start's zone.
        Add("until: a date", "RRULE:FREQ=DAILY;UNTIL=20261218");
        Add("until: a UTC time", "RRULE:FREQ=DAILY;UNTIL=20261218T225959Z");
        Add("until: a UTC time that is the next day in Warsaw", "RRULE:FREQ=DAILY;UNTIL=20261218T233000Z");
        Add("until: a time without Z is read as UTC", "RRULE:FREQ=DAILY;UNTIL=20261218T233000");
        Add("until: lowercase t and z", "RRULE:FREQ=DAILY;UNTIL=20261218t225959z");
        Add("until: in summer time", "RRULE:FREQ=DAILY;UNTIL=20260701T223000Z", "2026-06-05T10:00:00+02:00");
        Add("until: 30 February", "RRULE:FREQ=DAILY;UNTIL=20260230");
        Add("until: year zero", "RRULE:FREQ=DAILY;UNTIL=00000101");
        Add("until: seven digits", "RRULE:FREQ=DAILY;UNTIL=2026121");
        Add("until: a leading space", "RRULE:FREQ=DAILY;UNTIL= 20261218");
        Add("until: fractions of a second", "RRULE:FREQ=DAILY;UNTIL=20261218T225959.5Z");
        Add("until: second 60", "RRULE:FREQ=DAILY;UNTIL=20261231T235960Z");
        Add("until: hour 24", "RRULE:FREQ=DAILY;UNTIL=20261231T240000Z");
        Add("until: a UTC time on an all-day start", "RRULE:FREQ=WEEKLY;UNTIL=20261218T233000Z", "2026-11-06", null);
        Add("until: a UTC time on a start without a zone", "RRULE:FREQ=WEEKLY;UNTIL=20261218T233000Z", Friday10, null);
        Add("until: a UTC time with an unknown zone", "RRULE:FREQ=WEEKLY;UNTIL=20261218T233000Z", Friday10, "Mars/Olympus");

        // The ends of .NET's dates: a time past them in the start's zone is kept at them.
        Add("range: the last second .NET has, read in Warsaw", "RRULE:FREQ=DAILY;UNTIL=99991231T235959Z");
        Add("range: the last hour jiff has, read in Warsaw", "RRULE:FREQ=DAILY;UNTIL=99991230T215959Z");
        Add("range: 9999-12-31 for a start without a zone, behind UTC", "RRULE:FREQ=DAILY;UNTIL=99991231", "2026-11-06T09:00:00-05:00", null);
        Add("zone data: the first second .NET has, read in New York", "RRULE:FREQ=DAILY;UNTIL=00010101T000000Z", "2026-11-06T09:00:00-05:00", NewYork);
        Add("range: a start whose local day is before .NET's first, its day of the month", "RRULE:FREQ=MONTHLY;BYMONTHDAY=1", "0001-01-01T03:00:00Z", "Etc/GMT+5");

        // The start's day, weekday and month are its date in its own zone.
        Add("start: all day", "RRULE:FREQ=WEEKLY;BYDAY=FR", "2026-11-06", null);
        Add("start: the next day in Warsaw", "RRULE:FREQ=MONTHLY;BYDAY=1SA", "2026-11-06T23:30:00Z");
        Add("start: the next day in Warsaw, its day of the month", "RRULE:FREQ=MONTHLY;BYMONTHDAY=7", "2026-11-06T23:30:00Z");
        Add("start: the same instant without a zone", "RRULE:FREQ=MONTHLY;BYDAY=1FR", "2026-11-06T23:30:00Z", null);
        Add("start: the same instant with an unknown zone", "RRULE:FREQ=MONTHLY;BYDAY=1FR", "2026-11-06T23:30:00Z", "Mars/Olympus");
        Add("start: New York evening, already Saturday in UTC", "RRULE:FREQ=MONTHLY;BYDAY=1FR", "2026-11-06T22:00:00-05:00", NewYork);
        Add("month end: the 31st", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31", "2027-01-31T10:00:00+01:00");
        Add("month end: 29 February", "RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=29", "2028-02-29", null);
        return cases;
    }

    // RecurrenceRuleTests.Rules_are_read_and_described, read and described with en-US names.
    private static readonly string[] EditingTestLines =
    [
        "RRULE:FREQ=DAILY", "RRULE:FREQ=WEEKLY;BYDAY=MO,WE", "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=FR",
        "RRULE:FREQ=MONTHLY", "RRULE:FREQ=MONTHLY;BYDAY=1FR", "RRULE:FREQ=MONTHLY;BYDAY=-1FR", "RRULE:FREQ=YEARLY", "RRULE:FREQ=DAILY;COUNT=10",
        "RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=20261218T225959Z", "RRULE:FREQ=WEEKLY;WKST=SU;BYDAY=FR",
    ];

    // ---- RecurrenceRule.ToRRule ------------------------------------------------------------------------------

    private static List<EditingBuildCase> EditingBuild()
    {
        var cases = new List<EditingBuildCase>();
        void Add(string name, RecurrenceRule rule, string start = Friday10, string? zone = Warsaw)
        {
            var time = Time(start, zone);
            var input = new EditingBuildCase(name, EditingRuleOf(rule), start, zone);
            try
            {
                string rrule = rule.ToRRule(time);
                var back = RecurrenceRule.Parse(rrule, time);
                cases.Add(input with
                {
                    Line = rrule,
                    ReadBack = back is null ? null : EditingRuleOf(back),
                    Offsets = EditingOffsetsUsed(zone, z => EditingInstants(z, time.DateTime)
                        .Concat(EditingUntilWritten(z, rrule, rule.Until))
                        .Concat(EditingInstants(z, EditingUntilInstant(rrule)))),
                });
            }
            catch (Exception ex)
            {
                cases.Add(input with { Error = ex.GetType().Name, Offsets = EditingOffsets(zone, time.DateTime) });
            }
        }

        static RecurrenceRule Rule(RepeatFrequency frequency, int interval = 1, DayOfWeek[]? days = null, int? week = null, int? count = null,
                                   string? until = null) =>
            new()
            {
                Frequency = frequency, Interval = interval, Days = days ?? [], WeekOfMonth = week, Count = count,
                Until = until is null ? null : Day(until),
            };

        // The C# tests' own cases.
        Add("test: weekly on the start's day", Rule(RepeatFrequency.Weekly));
        Add("test: every 2 weeks on Monday and Wednesday", Rule(RepeatFrequency.Weekly, 2, [DayOfWeek.Wednesday, DayOfWeek.Monday]));
        Add("test: monthly on the last Friday", Rule(RepeatFrequency.Monthly, week: -1));
        Add("test: daily, 5 times", Rule(RepeatFrequency.Daily, count: 5));
        Add("test: until is the end of that day in UTC for timed events", Rule(RepeatFrequency.Weekly, until: "2026-12-18"));
        Add("test: until is a date for all-day events", Rule(RepeatFrequency.Weekly, until: "2026-12-18"), "2026-11-06", null);
        Add("test: a built rule reads back the same", Rule(RepeatFrequency.Monthly, 3, week: 1, until: "2027-06-30"));

        Add("days: given twice and out of order", Rule(RepeatFrequency.Weekly, days: [DayOfWeek.Sunday, DayOfWeek.Friday, DayOfWeek.Monday, DayOfWeek.Friday]));
        Add("days: all seven", Rule(RepeatFrequency.Weekly, days: Enum.GetValues<DayOfWeek>()));
        Add("days: the start's day is its day in Warsaw", Rule(RepeatFrequency.Weekly), "2026-11-06T23:30:00Z");
        Add("interval: 99 days", Rule(RepeatFrequency.Daily, 99));
        Add("interval: 0, which the editor can't make", Rule(RepeatFrequency.Daily, 0));
        Add("monthly: on the day of the month", Rule(RepeatFrequency.Monthly));
        for (int week = 1; week <= 4; week++)
        {
            Add($"monthly: week {week}", Rule(RepeatFrequency.Monthly, week: week));
        }

        Add("monthly: week 1 of a start that is Saturday in Warsaw", Rule(RepeatFrequency.Monthly, week: 1), "2026-11-06T23:30:00Z");
        Add("yearly", Rule(RepeatFrequency.Yearly));
        Add("count and until: only COUNT is written", Rule(RepeatFrequency.Daily, count: 3, until: "2026-12-18"));
        Add("count: 730", Rule(RepeatFrequency.Daily, count: 730));

        // UNTIL on timed starts: 23:59:59 that day in the start's zone, in UTC.
        Add("until: Warsaw in summer", Rule(RepeatFrequency.Weekly, until: "2026-07-17"), "2026-07-03T10:00:00+02:00");
        Add("until: Warsaw on the spring change day", Rule(RepeatFrequency.Weekly, until: "2027-03-28"));
        Add("until: Warsaw on the autumn change day", Rule(RepeatFrequency.Weekly, until: "2026-10-25"), "2026-10-02T10:00:00+02:00");
        Add("until: New York", Rule(RepeatFrequency.Weekly, until: "2026-12-18"), "2026-11-06T09:00:00-05:00", NewYork);
        Add("until: Kolkata, half-hour offset", Rule(RepeatFrequency.Weekly, until: "2026-12-18"), "2026-11-06T09:00:00+05:30", "Asia/Kolkata");
        Add("until: Santiago, where 23:59:59 happens twice", Rule(RepeatFrequency.Daily, until: "2027-04-03"), "2027-03-05T10:00:00-03:00", "America/Santiago");
        Add("until: Juba, where 23:59:59 happens twice as the zone moves from +03 to +02", Rule(RepeatFrequency.Daily, until: "2021-01-31"),
            "2021-01-10T10:00:00+03:00", "Africa/Juba");
        Add("until: a start written in another offset than its zone's", Rule(RepeatFrequency.Weekly, until: "2026-12-18"), "2026-11-06T09:00:00Z");
        Add("until: no zone uses the start's offset", Rule(RepeatFrequency.Weekly, until: "2026-12-18"), "2026-07-03T10:00:00+02:00", null);
        Add("until: an unknown zone uses the start's offset", Rule(RepeatFrequency.Weekly, until: "2026-12-18"), "2026-11-06T10:00:00+05:00", "Mars/Olympus");
        Add("until: a UTC start without a zone", Rule(RepeatFrequency.Weekly, until: "2026-12-18"), "2026-11-06T10:00:00Z", null);
        Add("until: a year before 1000", Rule(RepeatFrequency.Weekly, until: "0999-02-01"), "0999-01-01", null);

        // The ends of .NET's dates: a time in UTC past them is kept at them, except without a zone, where C# throws.
        Add("range: until 9999-12-31 in Warsaw", Rule(RepeatFrequency.Daily, until: "9999-12-31"));
        Add("range: until 9999-12-30 in Warsaw", Rule(RepeatFrequency.Daily, until: "9999-12-30"));
        Add("range: until 9999-12-31 in New York, past .NET's last second", Rule(RepeatFrequency.Daily, until: "9999-12-31"), "2026-11-06T09:00:00-05:00", NewYork);
        Add("range: until 9999-12-31 without a zone, ahead of UTC", Rule(RepeatFrequency.Daily, until: "9999-12-31"), Friday10, null);
        Add("range: until 9999-12-31 without a zone, behind UTC", Rule(RepeatFrequency.Daily, until: "9999-12-31"), "2026-11-06T09:00:00-05:00", null);
        Add("range: until 9999-12-31 with an unknown zone, behind UTC", Rule(RepeatFrequency.Daily, until: "9999-12-31"), "2026-11-06T09:00:00-05:00", "Mars/Olympus");

        // A clock change that skips 23:59:59 on the last day: C# throws.
        Add("gap: 23:59:59 skipped in Nuuk in 2027", Rule(RepeatFrequency.Daily, until: "2027-03-27"), "2027-03-05T10:00:00-02:00", "America/Nuuk");
        Add("gap: 23:59:59 skipped in Nuuk in 2026", Rule(RepeatFrequency.Daily, until: "2026-03-28"), "2026-03-05T10:00:00-02:00", "America/Nuuk");
        Add("gap: 23:59:59 skipped in Pyongyang in 2018", Rule(RepeatFrequency.Daily, until: "2018-05-04"), "2018-04-06T10:00:00+08:30", "Asia/Pyongyang");

        // Zone data: Windows' rules (C#) against IANA's (Rust).
        Add("zone data: Warsaw in summer 1975", Rule(RepeatFrequency.Weekly, until: "1975-06-27"), "1975-06-06T09:00:00+01:00");
        Add("zone data: Apia's skipped 30 December 2011", Rule(RepeatFrequency.Daily, until: "2011-12-30"), "2011-12-01T10:00:00-10:00", "Pacific/Apia");
        Add("zone data: Almaty until 2024-02-29", Rule(RepeatFrequency.Daily, until: "2024-02-29"), "2024-02-01T10:00:00+06:00", "Asia/Almaty");
        Add("zone data: Almaty until 2024-03-01", Rule(RepeatFrequency.Daily, until: "2024-03-01"), "2024-02-01T10:00:00+06:00", "Asia/Almaty");
        Add("zone data: Volgograd until 2020-12-26", Rule(RepeatFrequency.Daily, until: "2020-12-26"), "2020-12-20T10:00:00+04:00", "Europe/Volgograd");

        // A zone name in another case: .NET finds it once the proper name has been looked up in the process, as it has
        // been here, and not before.
        Add("zone name: lower case, after the proper name was looked up", Rule(RepeatFrequency.Daily, until: "2026-12-01"), "2026-11-06T23:30:00Z",
            "europe/warsaw");

        // A start whose local time is before .NET's first date: C# keeps it at that date.
        Add("range: weekly on a start whose local day is before .NET's first", Rule(RepeatFrequency.Weekly), "0001-01-01T03:00:00Z", "Etc/GMT+5");
        return cases;
    }

    /// <summary>
    /// 23:59:59 on the UNTIL day, when ToRRule wrote it as a time in UTC, with the offset .NET placed it at (as
    /// ConvertTimeToUtc does, so a result kept at .NET's last second still shows the zone's offset).
    /// </summary>
    private static IEnumerable<(string When, TimeSpan Offset)> EditingUntilWritten(TimeZoneInfo zone, string rrule, DateOnly? until)
    {
        if (until is { } day && EditingUntilInstant(rrule) is not null)
        {
            var endOfDay = day.ToDateTime(new TimeOnly(23, 59, 59));
            yield return (EditingLocalText(endOfDay), zone.GetUtcOffset(endOfDay));
        }
    }

    /// <summary>What ToRRule writes, or "throws" and the exception's name.</summary>
    private static string EditingRewrite(RecurrenceRule rule, EventTime start)
    {
        try
        {
            return rule.ToRRule(start);
        }
        catch (Exception ex)
        {
            return $"throws {ex.GetType().Name}";
        }
    }

    // ---- RecurrenceRule.Describe -----------------------------------------------------------------------------

    private static List<EditingDescribeCase> EditingDescribe()
    {
        var cases = new List<EditingDescribeCase>();
        void Add(string name, string names, string line, string start = Friday10, string? zone = Warsaw)
        {
            var time = Time(start, zone);
            var rule = RecurrenceRule.Parse(line, time) ?? throw new InvalidOperationException($"{name}: {line} doesn't read as a rule.");
            var input = new EditingDescribeCase(name, names, line, start, zone, Offsets: EditingOffsets(zone, time.DateTime, EditingUntilInstant(line)));
            try
            {
                cases.Add(input with { Description = rule.Describe(time, NamesCulture(names)) });
            }
            catch (ArgumentException ex)
            {
                cases.Add(input with { Error = ex.GetType().Name });
            }
        }

        // The C# tests' own cases.
        foreach (string line in EditingTestLines)
        {
            Add($"test: {line}", "en-US", line);
        }

        // Every shape, in every display language.
        string[] shapes =
        [
            "RRULE:FREQ=DAILY", "RRULE:FREQ=WEEKLY", "RRULE:FREQ=WEEKLY;BYDAY=MO,WE", "RRULE:FREQ=WEEKLY;BYDAY=MO,WE,FR",
            "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR", "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR,SA,SU", "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=FR",
            "RRULE:FREQ=MONTHLY", "RRULE:FREQ=MONTHLY;BYDAY=1FR", "RRULE:FREQ=MONTHLY;BYDAY=-1FR", "RRULE:FREQ=YEARLY", "RRULE:FREQ=DAILY;COUNT=1",
            "RRULE:FREQ=DAILY;COUNT=10", "RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=20261218", "RRULE:FREQ=YEARLY;UNTIL=20270505",
            "RRULE:FREQ=MONTHLY;INTERVAL=3;BYDAY=1FR;UNTIL=20270630T215959Z",
        ];
        foreach (string names in EditingCultures)
        {
            foreach (string line in shapes)
            {
                Add($"{names}: {line}", names, line);
            }
        }

        // English wording.
        Add("wording: every 2 days", "en-US", "RRULE:FREQ=DAILY;INTERVAL=2");
        Add("wording: every 3 months", "en-US", "RRULE:FREQ=MONTHLY;INTERVAL=3");
        Add("wording: every 2 years", "en-US", "RRULE:FREQ=YEARLY;INTERVAL=2");
        Add("wording: Monday to Saturday", "en-US", "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR,SA");
        Add("wording: five days, Saturday among them", "en-US", "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,SA");
        Add("wording: weekdays with Friday twice", "en-US", "RRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR,FR");
        Add("wording: the second Friday", "en-US", "RRULE:FREQ=MONTHLY;BYDAY=2FR", "2026-11-13T10:00:00+01:00");
        Add("wording: the third Friday", "en-US", "RRULE:FREQ=MONTHLY;BYDAY=3FR", "2026-11-20T10:00:00+01:00");
        Add("wording: the fourth Friday", "en-US", "RRULE:FREQ=MONTHLY;BYDAY=4FR", "2026-11-27T10:00:00+01:00");
        Add("wording: daily, 3 times, with an until too", "en-US", "RRULE:FREQ=DAILY;COUNT=3;UNTIL=20261218");
        Add("wording: until next year", "en-US", "RRULE:FREQ=DAILY;UNTIL=20270105");
        Add("month end: on day 31", "en-US", "RRULE:FREQ=MONTHLY", "2027-01-31", null);
        Add("month end: 29 February", "en-US", "RRULE:FREQ=YEARLY", "2028-02-29", null);

        // The start's weekday and day are its date in its zone; the app passes an all-day start.
        Add("start: all day, as the app passes it", "en-US", "RRULE:FREQ=WEEKLY;BYDAY=MO,WE", "2026-11-06", null);
        Add("start: Saturday in Warsaw, weekly", "en-US", "RRULE:FREQ=WEEKLY", "2026-11-06T23:30:00Z");
        Add("start: Saturday in Warsaw, monthly", "en-US", "RRULE:FREQ=MONTHLY", "2026-11-06T23:30:00Z");
        Add("start: the same instant without a zone", "en-US", "RRULE:FREQ=WEEKLY", "2026-11-06T23:30:00Z", null);
        Add("start: the same instant with an unknown zone", "en-US", "RRULE:FREQ=MONTHLY", "2026-11-06T23:30:00Z", "Mars/Olympus");
        Add("start: an until time that is the next day in Warsaw", "en-US", "RRULE:FREQ=DAILY;UNTIL=20261218T233000Z");

        // Month names after a day number, full and abbreviated, in every month.
        foreach (string names in new[] { "pl-PL", "ru-RU", "de-DE" })
        {
            for (int month = 1; month <= 12; month++)
            {
                var first = new DateOnly(2027, month, 1);
                Add($"month: {names} {Text(first)}", names, $"RRULE:FREQ=YEARLY;UNTIL=2027{month:00}15", Text(first), null);
            }
        }

        // The year after "until" shows when the Gregorian years differ, written in the language's calendar.
        foreach (string names in new[] { "en-US", "th-TH", "ar-SA", "fa-IR" })
        {
            Add($"year: {names}, into the next Gregorian year", names, "RRULE:FREQ=DAILY;UNTIL=20270105", "2026-12-20", null);
        }

        Add("year: fa-IR, into a new Persian year in the same Gregorian one", "fa-IR", "RRULE:FREQ=DAILY;UNTIL=20260325", "2026-03-10", null);
        Add("year: ar-SA, into a new Hijri year in the same Gregorian one", "ar-SA", "RRULE:FREQ=DAILY;UNTIL=20260630", "2026-06-01", null);

        // The edges of the calendars, and rules that write no date.
        Add("calendar: ar-SA on the last day Umm al-Qura can write", "ar-SA", "RRULE:FREQ=YEARLY", "2077-11-16", null);
        Add("calendar: ar-SA on the day after", "ar-SA", "RRULE:FREQ=YEARLY", "2077-11-17", null);
        Add("calendar: ar-SA until the day after", "ar-SA", "RRULE:FREQ=DAILY;UNTIL=20771117", "2077-01-01", null);
        Add("calendar: ar-SA on the first day", "ar-SA", "RRULE:FREQ=MONTHLY", "1900-04-30", null);
        Add("calendar: ar-SA on the day before", "ar-SA", "RRULE:FREQ=MONTHLY", "1900-04-29", null);
        Add("calendar: ar-SA weekly, which writes no date", "ar-SA", "RRULE:FREQ=WEEKLY;COUNT=3", "2080-01-05", null);
        Add("calendar: fa-IR on the first day", "fa-IR", "RRULE:FREQ=YEARLY", "0622-03-22", null);
        Add("calendar: fa-IR on the day before", "fa-IR", "RRULE:FREQ=YEARLY", "0622-03-21", null);

        // A start whose local time is before .NET's first date: C# keeps it at that date.
        Add("range: yearly on a start whose local day is before .NET's first", "en-US", "RRULE:FREQ=YEARLY", "0001-01-01T03:00:00Z", "Etc/GMT+5");

        // The calendars a user can pick (decided 2026-12-11): a day and month, an until this year and one next year.
        foreach (string names in OtherCalendars)
        {
            foreach (string line in new[] { "RRULE:FREQ=YEARLY", "RRULE:FREQ=WEEKLY;BYDAY=FR;UNTIL=20261218", "RRULE:FREQ=YEARLY;UNTIL=20270505" })
            {
                Add($"{names}: {line}", names, line);
            }
        }

        // Hebrew months: Adar I and Adar II in a leap year, Adar in a common one, as the start and as the until.
        foreach (string names in new[] { "he-IL/HebrewCalendar", "en-IL/HebrewCalendar" })
        {
            Add($"hebrew: {names} yearly in Adar I", names, "RRULE:FREQ=YEARLY", "2024-02-20", null);
            Add($"hebrew: {names} yearly in Adar II", names, "RRULE:FREQ=YEARLY", "2024-03-20", null);
            Add($"hebrew: {names} yearly in a common year's Adar", names, "RRULE:FREQ=YEARLY", "2025-03-20", null);
            Add($"hebrew: {names} yearly in a common year's Nisan", names, "RRULE:FREQ=YEARLY", "2025-04-15", null);
            Add($"hebrew: {names} until Adar II this year", names, "RRULE:FREQ=DAILY;UNTIL=20240320", "2024-01-10", null);
            Add($"hebrew: {names} until Adar I this year", names, "RRULE:FREQ=DAILY;UNTIL=20240220", "2024-01-10", null);
            Add($"hebrew: {names} until a common year's Adar next year", names, "RRULE:FREQ=DAILY;UNTIL=20250320", "2024-11-06", null);
            Add($"hebrew: {names} until a common year's Heshvan", names, "RRULE:FREQ=DAILY;UNTIL=20241116", "2024-10-20", null);
            Add($"hebrew: {names} until past the last day", names, "RRULE:FREQ=DAILY;UNTIL=22391001", "2239-09-01", null);
        }

        // The edges: a start before the Japanese and Taiwan calendars, and the Hijri ones' first days.
        Add("calendar: Japanese yearly on the day before the first", "ja-JP/JapaneseCalendar", "RRULE:FREQ=YEARLY", "1868-09-07", null);
        Add("calendar: Japanese yearly on the first day", "ja-JP/JapaneseCalendar", "RRULE:FREQ=YEARLY", "1868-09-08", null);
        Add("calendar: Taiwan yearly on the day before the first", "zh-TW/TaiwanCalendar", "RRULE:FREQ=YEARLY", "1911-12-31", null);
        Add("calendar: Taiwan until the first day", "zh-TW/TaiwanCalendar", "RRULE:FREQ=DAILY;UNTIL=19120101", "1911-12-20", null);
        Add("calendar: Japanese with only Reiwa, yearly before it", ReiwaOnly, "RRULE:FREQ=YEARLY", "2018-01-01", null);
        Add("calendar: Japanese with only Reiwa, until before it this year", ReiwaOnly, "RRULE:FREQ=DAILY;UNTIL=20180320", "2018-01-10", null);
        Add("calendar: Japanese with only Reiwa, until before it next year", ReiwaOnly, "RRULE:FREQ=DAILY;UNTIL=20180320", "2017-12-10", null);
        foreach (string names in OtherCalendars.Where(n => n.Contains("Hijri", StringComparison.Ordinal)))
        {
            foreach (string start in new[] { "0622-07-18", "0622-07-19", "0622-07-20" })
            {
                Add($"calendar: {names} yearly on {start}", names, "RRULE:FREQ=YEARLY", start, null);
            }
        }

        return cases;
    }

    // ---- SeriesSplit -----------------------------------------------------------------------------------------

    private static List<EditingSplitCase> EditingSplit()
    {
        var cases = new List<EditingSplitCase>();
        const string Daily10 = "RRULE:FREQ=DAILY;COUNT=10";

        void Add(string name, string start, string end, string occurrence, params string[] recurrence) =>
            cases.Add(EditingSplitOne(new EditingSplitCase(name, recurrence, occurrence, Warsaw, start, end)));
        void AddIn(string? zone, string name, string start, string end, string occurrence, params string[] recurrence) =>
            cases.Add(EditingSplitOne(new EditingSplitCase(name, recurrence, occurrence, zone, start, end)));
        void Lines(string name, int given, string occurrence, params string[] recurrence) =>
            cases.Add(EditingSplitOne(new EditingSplitCase(name, recurrence, occurrence, Warsaw, Given: given)));
        void LinesIn(string? zone, string name, int given, string occurrence, params string[] recurrence) =>
            cases.Add(EditingSplitOne(new EditingSplitCase(name, recurrence, occurrence, zone, Given: given)));

        // The C# tests' own cases (SeriesSplitTests).
        Add("test: original series ends just before the split", "2026-11-02T09:00:00+01:00", "2026-11-02T09:30:00+01:00",
            "2026-11-16T09:00:00+01:00", "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=20", "EXDATE;TZID=Europe/Warsaw:20261111T090000");
        AddIn(null, "test: all-day series ends the day before", "2026-11-01", "2026-11-02", "2026-11-20", "RRULE:FREQ=DAILY;UNTIL=20270101");
        Lines("test: new series gets the remaining count", 3, "2026-11-06T09:00:00+01:00", Daily10);
        Lines("test: a rule without COUNT keeps going", 3, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=WEEKLY;BYDAY=FR");
        Add("test: occurrences before the split are counted", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-06T09:00:00+01:00", Daily10);
        Add("test: none come before the first", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-02T09:00:00+01:00", Daily10);

        Add("count: a split before the series starts", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-10-30T09:00:00+01:00", Daily10);
        Add("count: a split after a COUNT series has ended", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-20T09:00:00+01:00", Daily10);
        Lines("count: COUNT=0", 0, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;COUNT=0");
        Lines("count: a leading zero", 3, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;COUNT=010");
        Add("dst: weekly, split after the autumn change", "2026-10-05T09:00:00+02:00", "2026-10-05T09:30:00+02:00", "2026-11-02T09:00:00+01:00",
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=20");
        Add("dst: weekly, split in summer time", "2026-10-05T09:00:00+02:00", "2026-10-05T09:30:00+02:00", "2026-10-12T09:00:00+02:00",
            "RRULE:FREQ=WEEKLY;BYDAY=MO,WE;COUNT=20");
        Add("exdate: an excluded date before the split is not counted", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00",
            "2026-11-06T09:00:00+01:00", Daily10, "EXDATE;TZID=Europe/Warsaw:20261103T090000");
        Add("rdate: an added date before the split is counted", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00",
            "2026-11-06T09:00:00+01:00", Daily10, "RDATE;TZID=Europe/Warsaw:20261104T150000");
        Add("limit: more than 5,000 occurrences before the split", "2010-01-01T09:00:00+01:00", "2010-01-01T09:15:00+01:00",
            "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;COUNT=9000");
        AddIn(null, "all-day: weekly, split at the fourth", "2026-11-02", "2026-11-03", "2026-11-23", "RRULE:FREQ=WEEKLY;COUNT=6");
        AddIn(null, "all-day: monthly on the 31st, split at 31 March", "2027-01-31", "2027-02-01", "2027-03-31", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31");
        Add("month end: monthly on the 31st, split in May", "2027-01-31T09:00:00+01:00", "2027-01-31T09:30:00+01:00", "2027-05-31T09:00:00+02:00",
            "RRULE:FREQ=MONTHLY;BYMONTHDAY=31;COUNT=5");
        Add("until: a date on a timed series becomes a UTC time", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00",
            "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;UNTIL=20270101");

        // How the lines are rewritten.
        Add("text: COUNT before FREQ is kept, and UNTIL added", "2026-11-02T09:00:00+01:00", "2026-11-02T09:30:00+01:00",
            "2026-11-16T09:00:00+01:00", "RRULE:COUNT=20;FREQ=WEEKLY");
        Add("text: a lowercase line", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-06T09:00:00+01:00", "rrule:freq=daily;count=10");
        Lines("text: X-COUNT is rewritten too", 3, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;COUNT=10;X-COUNT=4");
        Lines("text: a lowercase until is replaced", 0, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;until=20270101");
        Lines("text: UNTIL with a dotted capital I", 0, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;UNTİL=20270101");
        Lines("text: until with a dotless i", 0, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;untıl=20270101");
        Lines("text: COUNT with a dotted capital I nearby", 3, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAİLY;COUNT=10");
        Lines("text: two rules", 3, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=10", "RRULE:FREQ=WEEKLY;BYDAY=FR;COUNT=4");
        Lines("text: an EXRULE keeps its COUNT", 3, "2026-11-06T09:00:00+01:00", Daily10, "EXRULE:FREQ=WEEKLY;BYDAY=SA;COUNT=2");
        Lines("text: no rule", 0, "2026-11-06T09:00:00+01:00", "RDATE;TZID=Europe/Warsaw:20261110T090000");
        Lines("text: no lines", 0, "2026-11-06T09:00:00+01:00");
        Lines("text: a trailing semicolon", 0, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;");
        Lines("time: fractions of a second are dropped from UNTIL", 0, "2026-11-06T09:00:00.5+01:00", "RRULE:FREQ=DAILY");

        // Calls that throw.
        Add("error: a rule with both COUNT and UNTIL can't be expanded", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00",
            "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;COUNT=10;UNTIL=20261201");
        Lines("error: COUNT in Arabic-Indic digits", 3, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;COUNT=١٠");
        Lines("error: COUNT past the largest int", 3, "2026-11-06T09:00:00+01:00", "RRULE:FREQ=DAILY;COUNT=99999999999");

        // The occurrence's instant counts, whatever offset or zone it's written with.
        Add("time: the occurrence written in UTC", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-06T08:00:00Z", Daily10);
        Add("time: the occurrence half a second after its slot", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-06T09:00:00.5+01:00", Daily10);
        AddIn(null, "zone: no time zone", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-06T09:00:00+01:00", Daily10);
        AddIn("Mars/Olympus", "zone: an unknown time zone", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00", "2026-11-06T09:00:00+01:00", Daily10);

        // .NET's first date: C# throws where a day or second before it is needed.
        LinesIn(null, "range: an all-day occurrence on .NET's first day", 0, "0001-01-01", "RRULE:FREQ=DAILY;COUNT=5");
        LinesIn(null, "range: an occurrence at .NET's first second", 0, "0001-01-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5");
        LinesIn(null, "range: an occurrence half a second after .NET's first second", 0, "0001-01-01T00:00:00.5Z", "RRULE:FREQ=DAILY;COUNT=5");
        LinesIn(null, "range: an occurrence a second after .NET's first second", 0, "0001-01-01T00:00:01Z", "RRULE:FREQ=DAILY;COUNT=5");
        AddIn(null, "range: a series on .NET's first day, counted", "0001-01-01T10:00:00Z", "0001-01-01T11:00:00Z", "0001-01-05T10:00:00Z", "RRULE:FREQ=DAILY");
        AddIn(null, "range: a series on .NET's second day, counted", "0001-01-02T10:00:00Z", "0001-01-02T11:00:00Z", "0001-01-05T10:00:00Z", "RRULE:FREQ=DAILY");
        AddIn(null, "range: an all-day series on .NET's first day, counted", "0001-01-01", "0001-01-02", "0001-01-05", "RRULE:FREQ=DAILY");
        AddIn(null, "range: an all-day series on .NET's second day, counted", "0001-01-02", "0001-01-03", "0001-01-05", "RRULE:FREQ=DAILY");
        AddIn(null, "range: an all-day series on .NET's third day, counted", "0001-01-03", "0001-01-04", "0001-01-05", "RRULE:FREQ=DAILY");
        AddIn(null, "range: an all-day series on .NET's fourth day, counted", "0001-01-04", "0001-01-05", "0001-01-06", "RRULE:FREQ=DAILY");
        AddIn(null, "range: an all-day occurrence on .NET's first day, before its series", "0001-01-05", "0001-01-06", "0001-01-01",
              "RRULE:FREQ=DAILY", "RDATE;VALUE=DATE:00010101");
        AddIn(null, "range: an event without recurrence on .NET's first day, counted", "0001-01-01T10:00:00Z", "0001-01-01T11:00:00Z",
              "0001-01-05T10:00:00Z");
        AddIn(null, "range: an all-day event without recurrence on .NET's first day, counted", "0001-01-01", "0001-01-02", "0001-01-05");
        AddIn(null, "range: an all-day event without recurrence on .NET's second day, counted", "0001-01-02", "0001-01-03", "0001-01-05");
        return cases;
    }

    private static EditingSplitCase EditingSplitOne(EditingSplitCase input)
    {
        var occurrence = Time(input.OccurrenceStart, input.TimeZone);
        var result = input with
        {
            Offsets = EditingOffsets(input.TimeZone, input.Start is null ? null : Time(input.Start, input.TimeZone).DateTime, occurrence.DateTime),
        };
        int count;
        if (input.Start is { } start)
        {
            var series = new CalendarEvent
            {
                Key = new EventKey("google:corpus", "primary", input.Name),
                Summary = input.Name,
                Start = Time(start, input.TimeZone),
                End = Time(input.End!, input.TimeZone),
                Recurrence = input.Recurrence,
            };
            try
            {
                count = SeriesSplit.OccurrencesBefore(series, occurrence);
            }
            catch (Exception ex)
            {
                return result with { Error = $"OccurrencesBefore: {ex.GetType().Name}" };
            }

            result = result with { OccurrencesBefore = count };
        }
        else
        {
            count = input.Given!.Value;
        }

        try
        {
            result = result with { ContinueAfter = SeriesSplit.ContinueAfter(input.Recurrence, count) };
        }
        catch (Exception ex)
        {
            return result with { Error = $"ContinueAfter: {ex.GetType().Name}" };
        }

        try
        {
            return result with { EndBefore = SeriesSplit.EndBefore(input.Recurrence, occurrence) };
        }
        catch (Exception ex)
        {
            return result with { Error = $"EndBefore: {ex.GetType().Name}" };
        }
    }

    // ---- SeriesShift -----------------------------------------------------------------------------------------

    private static List<EditingShiftCase> EditingShift()
    {
        var cases = new List<EditingShiftCase>();
        void Add(string name, string seriesStart, string seriesEnd, string? seriesZone, string occurrence, string newStart, string newEnd,
                 string? newZone)
        {
            var input = new EditingShiftCase(name, seriesStart, seriesEnd, seriesZone, occurrence, newStart, newEnd, newZone);
            var series = new CalendarEvent
            {
                Key = new EventKey("google:corpus", "primary", name),
                Summary = name,
                Start = Time(seriesStart, seriesZone),
                End = Time(seriesEnd, seriesZone),
                Recurrence = ["RRULE:FREQ=WEEKLY"],
            };
            var (occurrenceTime, start, end) = (Time(occurrence, seriesZone), Time(newStart, newZone), Time(newEnd, newZone));
            string? zone = start.TimeZone ?? series.Start.TimeZone;
            try
            {
                var moved = SeriesShift.Move(series, occurrenceTime, start, end);
                cases.Add(input with
                {
                    Start = moved.Start.ToString(),
                    End = moved.End.ToString(),
                    Offsets = EditingOffsetsUsed(zone, z => EditingInstants(z, series.Start.DateTime, occurrenceTime.DateTime, start.DateTime)
                        .Concat(EditingOffsetOf(moved.Start))),
                });
            }
            catch (Exception ex)
            {
                cases.Add(input with
                {
                    Error = ex.GetType().Name,
                    Offsets = EditingOffsets(zone, series.Start.DateTime, occurrenceTime.DateTime, start.DateTime),
                });
            }
        }

        const string Monday9 = "2026-11-02T09:00:00+01:00", Monday930 = "2026-11-02T09:30:00+01:00", Monday16 = "2026-11-16T09:00:00+01:00";

        // The C# tests' own cases (SeriesShiftTests).
        Add("test: moving an occurrence later moves the series by the same local time", "2026-10-19T09:00:00+02:00", "2026-10-19T09:30:00+02:00",
            Warsaw, Monday16, "2026-11-16T11:30:00+01:00", "2026-11-16T12:15:00+01:00", Warsaw);
        Add("test: moving an occurrence to another day moves the series start by days", Monday9, Monday930, Warsaw, Monday16,
            "2026-11-17T09:00:00+01:00", "2026-11-17T09:30:00+01:00", Warsaw);
        Add("test: all-day series moves by days", "2026-11-02", "2026-11-03", null, "2026-11-16", "2026-11-18", "2026-11-20", null);

        Add("day: a day earlier", Monday9, Monday930, Warsaw, Monday16, "2026-11-15T09:00:00+01:00", "2026-11-15T09:30:00+01:00", Warsaw);
        Add("day: a week later", Monday9, Monday930, Warsaw, Monday16, "2026-11-23T09:00:00+01:00", "2026-11-23T09:30:00+01:00", Warsaw);
        Add("day: across a month end", "2027-01-31T09:00:00+01:00", "2027-01-31T09:30:00+01:00", Warsaw, "2027-03-31T09:00:00+02:00",
            "2027-04-01T09:00:00+02:00", "2027-04-01T09:30:00+02:00", Warsaw);
        Add("all-day: an end on the start day still lasts a day", "2026-11-02", "2026-11-03", null, "2026-11-16", "2026-11-18", "2026-11-18", null);
        Add("all-day: three days", "2026-11-02", "2026-11-03", null, "2026-11-16", "2026-11-18", "2026-11-21", null);

        // The series' first day at the new time of day can fall on a clock change.
        Add("dst: the first day's new time is skipped in spring", "2026-03-29T09:00:00+02:00", "2026-03-29T09:30:00+02:00", Warsaw,
            "2026-04-12T09:00:00+02:00", "2026-04-12T02:30:00+02:00", "2026-04-12T03:00:00+02:00", Warsaw);
        Add("dst: the first day's new time happens twice in autumn", "2026-10-25T09:00:00+01:00", "2026-10-25T09:30:00+01:00", Warsaw,
            "2026-11-08T09:00:00+01:00", "2026-11-08T02:30:00+01:00", "2026-11-08T03:00:00+01:00", Warsaw);
        Add("dst: Lord Howe skips half an hour", "2026-10-04T09:00:00+11:00", "2026-10-04T10:00:00+11:00", "Australia/Lord_Howe",
            "2026-10-11T09:00:00+11:00", "2026-10-11T02:15:00+11:00", "2026-10-11T03:15:00+11:00", "Australia/Lord_Howe");
        Add("dst: an overnight first day across the autumn change", "2026-10-24T23:00:00+02:00", "2026-10-25T02:00:00+01:00", Warsaw,
            "2026-11-07T23:00:00+01:00", "2026-11-07T22:00:00+01:00", "2026-11-08T03:00:00+01:00", Warsaw);

        // Which zone the days and times are read in.
        Add("zone: a new start in another zone than the series", Monday9, Monday930, Warsaw, Monday16,
            "2026-11-16T09:00:00-05:00", "2026-11-16T10:00:00-05:00", NewYork);
        Add("zone: no zone anywhere", Monday9, Monday930, null, Monday16, "2026-11-16T11:30:00+01:00", "2026-11-16T12:15:00+01:00", null);
        Add("zone: no zone, a new start in another offset", Monday9, Monday930, null, Monday16, "2026-11-16T10:30:00Z", "2026-11-16T11:15:00Z", null);
        Add("zone: an unknown zone keeps its name", Monday9, Monday930, "Mars/Olympus", Monday16, "2026-11-16T10:30:00Z", "2026-11-16T11:15:00Z",
            "Mars/Olympus");
        Add("zone: a new start written in UTC", Monday9, Monday930, Warsaw, Monday16, "2026-11-16T10:30:00Z", "2026-11-16T11:15:00Z", Warsaw);
        Add("kind: a timed series moved to all day", Monday9, Monday930, Warsaw, Monday16, "2026-11-17", "2026-11-18", null);
        Add("kind: an all-day series moved to a time", "2026-11-02", "2026-11-03", null, "2026-11-16", "2026-11-17T09:00:00+01:00",
            "2026-11-17T10:00:00+01:00", Warsaw);
        Add("time: an occurrence near midnight moved past it", "2026-11-02T23:30:00+01:00", "2026-11-02T23:45:00+01:00", Warsaw,
            "2026-11-16T23:30:00+01:00", "2026-11-17T00:30:00+01:00", "2026-11-17T01:00:00+01:00", Warsaw);
        Add("error: an all-day start with a timed end", Monday9, Monday930, Warsaw, Monday16, "2026-11-17", "2026-11-17T10:00:00+01:00", null);
        Add("error: a timed start with an all-day end", Monday9, Monday930, Warsaw, Monday16, "2026-11-17T09:00:00+01:00", "2026-11-18", Warsaw);

        // Zone data: Windows' rules (C#) against IANA's (Rust).
        // The ends of .NET's dates (an RDATE can put an occurrence before the series' start): C# throws past them.
        Add("range: an all-day move past 9999-12-31", "9999-12-30", "9999-12-31", null, "9999-12-01", "9999-12-02", "9999-12-03", null);
        Add("range: an all-day move before the year 1", "0001-01-03", "0001-01-04", null, "0001-01-10", "0001-01-05", "0001-01-06", null);
        Add("range: a timed move before the year 1", "0001-01-03T10:00:00Z", "0001-01-03T11:00:00Z", null, "0001-01-10T10:00:00Z",
            "0001-01-05T10:00:00Z", "0001-01-05T11:00:00Z", null);
        Add("range: a timed move to a start before the year 1 in UTC", "0001-01-02T00:30:00+01:00", "0001-01-02T01:00:00+01:00", null,
            "0001-01-09T00:30:00+01:00", "0001-01-08T00:30:00+01:00", "0001-01-08T01:00:00+01:00", null);
        Add("range: a start whose local day is before .NET's first", "0001-01-01T03:00:00Z", "0001-01-01T03:30:00Z", "Etc/GMT+5",
            "0001-01-08T03:00:00Z", "0001-01-08T04:00:00Z", "0001-01-08T04:30:00Z", "Etc/GMT+5");
        Add("range: a timed move whose end is before the year 1", "0001-01-01T10:00:00Z", "0001-01-01T11:00:00Z", null, "0001-01-08T10:00:00Z",
            "0001-01-08T10:00:00Z", "0001-01-07T10:00:00Z", null);
        Add("range: a timed move whose end's wall-clock time is before the year 1", "0001-01-02T10:00:00-05:00", "0001-01-02T11:00:00-05:00", null,
            "0001-01-09T10:00:00-05:00", "0001-01-09T10:00:00-05:00", "0001-01-07T23:00:00-05:00", null);
        Add("jiff range: a timed move past jiff's last instant", "9999-12-30T10:00:00Z", "9999-12-30T11:00:00Z", null, "9999-12-01T10:00:00Z",
            "9999-12-02T10:00:00Z", "9999-12-02T11:00:00Z", null);

        Add("jiff range: a move in New York past jiff's last instant", "9999-12-30T15:00:00Z", "9999-12-30T16:00:00Z", NewYork,
            "9999-12-01T15:00:00Z", "9999-12-02T04:30:00Z", "9999-12-02T05:00:00Z", NewYork);
        Add("zone data: Volgograd's first day, the night its clocks went back", "2020-12-27T10:00:00+03:00", "2020-12-27T11:00:00+03:00",
            "Europe/Volgograd", "2021-01-03T10:00:00+03:00", "2021-01-03T01:30:00+03:00", "2021-01-03T02:30:00+03:00", "Europe/Volgograd");
        Add("zone data: Troll, a zone .NET doesn't know, skips two hours", "2026-03-29T10:00:00+02:00", "2026-03-29T11:00:00+02:00",
            "Antarctica/Troll", "2026-04-05T10:00:00+02:00", "2026-04-05T01:30:00+02:00", "2026-04-05T02:00:00+02:00", "Antarctica/Troll");
        Add("zone data: a series that started in Warsaw in summer 1975", "1975-06-02T09:00:00+01:00", "1975-06-02T09:30:00+01:00", Warsaw,
            Monday16, "2026-11-16T10:00:00+01:00", "2026-11-16T10:30:00+01:00", Warsaw);
        return cases;
    }

    // ---- EventEdit and EventTarget ---------------------------------------------------------------------------

    private static List<EditingEditCase> EditingEdits()
    {
        var day = EventTime.AllDay(new DateOnly(2026, 11, 6));
        var edits = new (string Set, EventEdit Edit)[]
        {
            ("Summary", new() { Summary = "Planning" }),
            ("Location", new() { Location = "Room 1" }),
            ("Description", new() { Description = "Notes" }),
            ("Start", new() { Start = day }),
            ("End", new() { End = day }),
            ("Recurrence", new() { Recurrence = [] }),
            ("Guests", new() { Guests = [] }),
            ("GuestsCanModify", new() { GuestsCanModify = false }),
            ("GuestsCanInviteOthers", new() { GuestsCanInviteOthers = false }),
            ("GuestsCanSeeOtherGuests", new() { GuestsCanSeeOtherGuests = false }),
            ("Meet", new() { Meet = false }),
            ("Reminders", new() { Reminders = ReminderSettings.Default }),
            ("ColorId", new() { ColorId = string.Empty }),
            ("IsBusy", new() { IsBusy = false }),
            ("Visibility", new() { Visibility = EventVisibility.Default }),
            ("Kind", new() { Kind = EventKind.Default }),
            ("Workspace", new() { Workspace = new WorkspaceDetails() }),
        };
        var cases = new List<EditingEditCase> { new("nothing set", null, new EventEdit().IsEmpty, new EventEdit().AffectsGuests) };
        cases.AddRange(edits.Select(e => new EditingEditCase($"only {e.Set}", e.Set, e.Edit.IsEmpty, e.Edit.AffectsGuests)));
        return cases;
    }

    private static List<EditingTargetCase> EditingTargets()
    {
        var cases = new List<EditingTargetCase>();
        void Add(string name, bool hasRecurrence, string? recurringEventId)
        {
            var start = Time("2026-11-06T10:00:00+01:00", Warsaw);
            var target = new EventTarget(
                new CalendarEvent
                {
                    Key = new EventKey("google:corpus", "team@example.com", "event1"),
                    Start = start,
                    End = Time("2026-11-06T11:00:00+01:00", Warsaw),
                    Recurrence = hasRecurrence ? ["RRULE:FREQ=WEEKLY"] : [],
                    RecurringEventId = recurringEventId,
                    OriginalStart = recurringEventId is null ? null : start,
                },
                recurringEventId is null ? null : start, start, Time("2026-11-06T11:00:00+01:00", Warsaw));
            cases.Add(new EditingTargetCase(name, hasRecurrence, recurringEventId, target.CalendarId, target.IsRepeating, target.SeriesId));
        }

        Add("a one-off event", false, null);
        Add("a series", true, null);
        Add("a changed occurrence", false, "series1");
        Add("a series that also names a series", true, "series1");
        return cases;
    }

    // ---- Helpers ---------------------------------------------------------------------------------------------

    private static EditingRule EditingRuleOf(RecurrenceRule rule) => new(
        rule.Frequency.ToString(), rule.Interval, rule.Days.Select(d => d.ToString()).ToList(), rule.WeekOfMonth, rule.Count,
        rule.Until is { } until ? Text(until) : null);

    /// <summary>The instant an UNTIL with a time of day stands for, read as UTC as RecurrenceRule reads it.</summary>
    private static DateTimeOffset? EditingUntilInstant(string line) =>
        Regex.Match(line, @"UNTIL=(\d{8}T\d{6})Z?(;|$)", RegexOptions.IgnoreCase) is { Success: true } match
        && DateTime.TryParseExact(match.Groups[1].Value.ToUpperInvariant(), "yyyyMMdd'T'HHmmss", CultureInfo.InvariantCulture,
                                  DateTimeStyles.AdjustToUniversal | DateTimeStyles.AssumeUniversal, out var utc)
            ? new DateTimeOffset(DateTime.SpecifyKind(utc, DateTimeKind.Utc))
            : null;

    /// <summary>A timed result's instant, with the offset .NET wrote it in.</summary>
    /// <summary>A timed result's wall-clock time, with the offset .NET placed it at.</summary>
    private static IEnumerable<(string When, TimeSpan Offset)> EditingOffsetOf(EventTime time)
    {
        if (time.DateTime is { } moment)
        {
            yield return (EditingLocalText(moment.DateTime), moment.Offset);
        }
    }

    /// <summary>Instants read in the zone, with the offset .NET gave each.</summary>
    private static IEnumerable<(string When, TimeSpan Offset)> EditingInstants(TimeZoneInfo zone, params DateTimeOffset?[] instants) =>
        instants.OfType<DateTimeOffset>()
            .Select(i => (i.UtcDateTime.ToString("yyyy-MM-dd'T'HH:mm:ss'Z'", CultureInfo.InvariantCulture), zone.GetUtcOffset(i)));

    private static string EditingLocalText(DateTime local) => local.ToString("yyyy-MM-dd'T'HH:mm:ss", CultureInfo.InvariantCulture);

    private static List<string>? EditingOffsets(string? zoneId, params DateTimeOffset?[] instants) =>
        EditingOffsetsUsed(zoneId, zone => EditingInstants(zone, instants));

    /// <summary>
    /// "Europe/Warsaw 2026-11-06T09:00:00Z +01:00" for an instant, "Europe/Warsaw 2026-11-06T10:00:00 +01:00" for a
    /// wall-clock time, "Mars/Olympus unknown" for a zone .NET doesn't know; null without a zone.
    /// </summary>
    private static List<string>? EditingOffsetsUsed(string? zoneId, Func<TimeZoneInfo, IEnumerable<(string When, TimeSpan Offset)>> used)
    {
        TimeZoneInfo zone;
        try
        {
            zone = TimeZoneInfo.FindSystemTimeZoneById(zoneId ?? string.Empty);
        }
        catch (TimeZoneNotFoundException)
        {
            return zoneId is null ? null : [$"{zoneId} unknown"];
        }

        var list = used(zone)
            .Select(u => string.Join(' ', zoneId, u.When,
                                     (u.Offset < TimeSpan.Zero ? "-" : "+") + u.Offset.Duration().ToString("hh\\:mm", CultureInfo.InvariantCulture)))
            .Distinct()
            .ToList();
        return list.Count > 0 ? list : null;
    }
}

// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using Dayflower.Core.Model;
using Dayflower.Core.Recurrence;

/// <summary>Golden files for repeating events: RecurrenceExpander.Expand and OccurrenceResolver.Resolve.</summary>
internal static partial class Corpus
{
    private static void RecordRecurrence(string folder)
    {
        Write(folder, "recurrence", Recurrence());
        Write(folder, "resolve", Resolve());
    }

    private sealed record Occurrence(string Start, string End);

    /// <summary>
    /// One series expanded over one range. Times are written as <see cref="EventTime.ToString"/> writes them: a date
    /// for all-day times, otherwise the moment with its offset and, when known, " [time zone]". The end is in
    /// <c>EndTimeZone</c> when that's given, otherwise in the start's zone.
    /// </summary>
    private sealed record RecurrenceCase(
        string Name,
        string Start,
        string End,
        string? TimeZone,
        IReadOnlyList<string> Recurrence,
        string From,
        string To,
        string? EndTimeZone = null,
        IReadOnlyList<Occurrence>? Occurrences = null,
        int? Count = null,
        Occurrence? First = null,
        Occurrence? Last = null,
        string? Error = null);

    private const string Warsaw = "Europe/Warsaw";
    private const string NewYork = "America/New_York";

    private static List<RecurrenceCase> Recurrence()
    {
        var cases = new List<RecurrenceCase>();
        void Add(string name, string start, string end, string? zone, string from, string to, params string[] recurrence) =>
            cases.Add(Expand(name, start, end, zone, null, from, to, recurrence));
        void AddWithEndZone(string name, string start, string end, string? zone, string endZone, string from, string to, params string[] recurrence) =>
            cases.Add(Expand(name, start, end, zone, endZone, from, to, recurrence));

        // The C# tests' own cases (RecurrenceExpanderTests), then the risks of docs/RUST-PORT.md, risk 1.
        Add("test: weekly meeting keeps its local time across the October clock change", "2026-10-19T09:00:00+02:00", "2026-10-19T09:30:00+02:00", "Europe/Warsaw", "2026-10-19T00:00:00Z", "2026-11-02T00:00:00Z", "RRULE:FREQ=WEEKLY;BYDAY=MO,WE");
        Add("test: excluded dates are skipped", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5", "EXDATE;TZID=Europe/Warsaw:20261108T090000");
        Add("test: until in UTC ends the series", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261116T225959Z");
        Add("test: yearly all-day event repeats on its date", "2020-03-15", "2020-03-16", null, "2026-01-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=YEARLY");
        Add("test: last Friday of the month", "2026-10-30T14:00:00+01:00", "2026-10-30T15:00:00+01:00", "Europe/Warsaw", "2026-10-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=MONTHLY;BYDAY=-1FR");
        Add("test: occurrence that started before the range but is still going is included", "2026-11-01T23:00:00Z", "2026-11-02T01:00:00Z", "UTC", "2026-11-05T00:00:00Z", "2026-11-06T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("test: infinite series is limited to the range", "2020-01-01T08:00:00+01:00", "2020-01-01T08:15:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-11-08T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("test: event without recurrence has no occurrences", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z");
        Add("dst: start time that doesn't exist on the spring change", "2026-03-26T02:30:00+01:00", "2026-03-26T03:00:00+01:00", "Europe/Warsaw", "2026-03-25T00:00:00Z", "2026-04-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5");
        Add("dst: start time that happens twice on the autumn change", "2026-10-22T02:30:00+02:00", "2026-10-22T03:00:00+02:00", "Europe/Warsaw", "2026-10-20T00:00:00Z", "2026-10-31T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5");
        Add("dst: New York weekly across the March change", "2026-03-02T09:00:00-05:00", "2026-03-02T10:00:00-05:00", "America/New_York", "2026-03-01T00:00:00Z", "2026-03-20T00:00:00Z", "RRULE:FREQ=WEEKLY;COUNT=3");
        Add("dst: New York weekly across the November change", "2026-10-26T18:00:00-04:00", "2026-10-26T19:00:00-04:00", "America/New_York", "2026-10-25T00:00:00Z", "2026-11-15T00:00:00Z", "RRULE:FREQ=WEEKLY;COUNT=3");
        Add("dst: overnight event in Warsaw across the October change", "2026-10-23T23:00:00+02:00", "2026-10-24T01:00:00+02:00", "Europe/Warsaw", "2026-10-22T00:00:00Z", "2026-10-28T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=4");
        Add("dst: New York every third day until a UTC moment", "2026-02-27T08:00:00-05:00", "2026-02-27T08:30:00-05:00", "America/New_York", "2026-02-25T00:00:00Z", "2026-03-31T00:00:00Z", "RRULE:FREQ=DAILY;INTERVAL=3;UNTIL=20260315T130000Z");
        Add("zone: Kolkata, half-hour offset, every other day", "2026-11-01T09:30:00+05:30", "2026-11-01T10:00:00+05:30", "Asia/Kolkata", "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=DAILY;INTERVAL=2;COUNT=4");
        Add("zone: Tokyo on the 31st skips shorter months", "2026-01-31T10:00:00+09:00", "2026-01-31T11:00:00+09:00", "Asia/Tokyo", "2026-01-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31;COUNT=6");
        Add("zone: unknown time zone name", "2026-11-02T10:00:00+01:00", "2026-11-02T11:00:00+01:00", "Mars/Olympus", "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=3");
        Add("zone: no time zone", "2026-11-02T10:00:00+01:00", "2026-11-02T11:00:00+01:00", null, "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=3");
        Add("until: local time without Z", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261116T150000");
        Add("until: a date on a timed series", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261116");
        Add("until: one second before the last start", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261116T135959Z");
        Add("until: a zoneless time that is after the last start in UTC but before it in local time", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261116T143000");
        Add("until: local time on a series without a time zone", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", null, "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261116T140000");
        Add("until: local time with an unknown time zone", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Mars/Olympus", "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=20261116T140000");
        // jiff's instants end at 22:00 UTC on 30 December 9999; an UNTIL after that on the same day still reads in C#.
        Add("until: the last second of 30 December 9999 in UTC, past jiff's last moment", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=99991230T235959Z");
        Add("until: local time late on 30 December 9999, past jiff's last moment", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=99991230T235959");
        Add("until: 30 December 9999 on an all-day series", "2026-11-03", "2026-11-04", null, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=99991230");
        // C# shows nothing for a series whose UNTIL is dated 31 December 9999, in any zone; the Rust port shows it, as
        // the same series ending on 30 December (decided 2026-12-08). Some calendar files may write it for no end.
        Add("until: the last second of 9999 in UTC", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=99991231T235959Z");
        Add("until: the last second of 9999 as local time", "2026-11-02T15:00:00+01:00", "2026-11-02T16:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=99991231T235959");
        Add("until: the last day of 9999 on an all-day series", "2026-11-03", "2026-11-04", null, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;UNTIL=99991231");
        Add("until: a UTC time late in 9999, before jiff's last moment", "9999-12-20T10:00:00Z", "9999-12-20T11:00:00Z", "UTC", "9999-12-19T00:00:00Z", "9999-12-30T00:00:00Z", "RRULE:FREQ=DAILY;UNTIL=99991228T100000Z");
        Add("until: a UTC moment on an all-day series", "2026-11-03", "2026-11-04", null, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;BYDAY=TU,TH;UNTIL=20261124T000000Z");
        Add("all-day: Tuesdays and Thursdays until a date", "2026-11-03", "2026-11-04", null, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;BYDAY=TU,TH;UNTIL=20261124");
        Add("all-day: three-day event that started before the range", "2026-11-06", "2026-11-09", null, "2026-11-08T00:00:00Z", "2026-11-30T00:00:00Z", "RRULE:FREQ=WEEKLY;COUNT=4");
        Add("all-day: leap day", "2024-02-29", "2024-03-01", null, "2025-01-01T00:00:00Z", "2033-01-01T00:00:00Z", "RRULE:FREQ=YEARLY");
        Add("all-day: second Tuesday of the month", "2026-11-10", "2026-11-11", null, "2026-11-01T00:00:00Z", "2027-06-01T00:00:00Z", "RRULE:FREQ=MONTHLY;BYDAY=2TU;COUNT=4");
        Add("all-day: a day that ends 10 hours into the range still counts", "2026-11-05", "2026-11-06", null, "2026-11-06T10:00:00Z", "2026-11-07T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=1");
        Add("all-day: a day that ends 15 hours before the range doesn't", "2026-11-05", "2026-11-06", null, "2026-11-06T15:00:00Z", "2026-11-07T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=1");
        Add("exdate: written in UTC", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5", "EXDATE:20261108T080000Z");
        Add("exdate: several in one line", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5", "EXDATE;TZID=Europe/Warsaw:20261107T090000,20261109T090000");
        Add("exdate: all-day", "2026-11-06", "2026-11-07", null, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5", "EXDATE;VALUE=DATE:20261108");
        Add("exdate: local time without a zone on a series with one", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5", "EXDATE:20261108T090000");
        Add("exdate: local time on a series without a zone", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00", null, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=DAILY;COUNT=5", "EXDATE:20261108T080000");
        Add("rdate: local time without a zone on a series with one", "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;COUNT=3", "RDATE:20261105T090000");
        Add("rdate: an extra timed occurrence", "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;COUNT=3", "RDATE;TZID=Europe/Warsaw:20261105T090000");
        Add("rdate: an extra all-day occurrence", "2026-11-02", "2026-11-03", null, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;COUNT=3", "RDATE;VALUE=DATE:20261111");
        Add("rule: last weekday of the month", "2026-11-30T09:00:00+01:00", "2026-11-30T09:30:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2027-04-01T00:00:00Z", "RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=4");
        Add("rule: every other week on Sunday and Monday, weeks starting on Sunday", "2026-11-01T10:00:00+01:00", "2026-11-01T11:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO;WKST=SU;COUNT=6");
        Add("rule: fourth Thursday of November", "2026-11-26T12:00:00-05:00", "2026-11-26T15:00:00-05:00", "America/New_York", "2026-01-01T00:00:00Z", "2030-01-01T00:00:00Z", "RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=4TH;COUNT=3");
        Add("rule: last day of the month", "2026-10-31T17:00:00+01:00", "2026-10-31T17:30:00+01:00", "Europe/Warsaw", "2026-10-01T00:00:00Z", "2027-03-01T00:00:00Z", "RRULE:FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=5");
        Add("rule: start on a day the rule doesn't pick", "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "RRULE:FREQ=WEEKLY;BYDAY=TU;COUNT=3");
        Add("rule: spaces around the line", "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z", "  RRULE:FREQ=DAILY;COUNT=2  ");
        Add("rule: can't be read", "2026-11-02T10:00:00+01:00", "2026-11-02T10:30:00+01:00", "Europe/Warsaw", "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=SOMETIMES");
        Add("range: occurrence ending exactly where the range starts", "2026-11-02T10:00:00Z", "2026-11-02T11:00:00Z", "UTC", "2026-11-03T11:00:00Z", "2026-11-04T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: zero-length occurrence exactly where the range starts", "2026-11-02T10:00:00Z", "2026-11-02T10:00:00Z", "UTC", "2026-11-03T10:00:00Z", "2026-11-04T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: occurrence starting exactly where the range ends", "2026-11-02T10:00:00Z", "2026-11-02T11:00:00Z", "UTC", "2026-11-03T00:00:00Z", "2026-11-03T10:00:00Z", "RRULE:FREQ=DAILY");
        Add("limit: hourly for a year stops at 5,000 occurrences", "2026-01-01T00:00:00Z", "2026-01-01T00:30:00Z", "UTC", "2026-01-01T00:00:00Z", "2027-01-01T00:00:00Z", "RRULE:FREQ=HOURLY");
        Add("limit: a rule running past the last representable date", "9999-12-25T10:00:00Z", "9999-12-25T11:00:00Z", "UTC", "9999-12-20T00:00:00Z", "9999-12-31T23:00:00Z", "RRULE:FREQ=DAILY");
        // jiff's instants end at 22:00 UTC on 30 December 9999; both of these are still before that.
        Add("limit: a zero-length occurrence at jiff's last moment, in a range running past it",
            "9999-12-29T22:00:00Z", "9999-12-29T22:00:00Z", "UTC", "9999-12-29T00:00:00Z", "9999-12-31T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("limit: daily in Kolkata into 31 December 9999 on its clock, before jiff's last moment",
            "9999-12-28T01:00:00+05:30", "9999-12-28T02:00:00+05:30", "Asia/Kolkata", "9999-12-27T00:00:00Z", "9999-12-30T21:00:00Z", "RRULE:FREQ=DAILY");
        // Windows' zone data still has British Columbia falling back on 1 November 2026; IANA's (2026b on) doesn't.
        Add("zone data: daily in Vancouver across 1 November 2026",
            "2026-10-29T09:00:00-07:00", "2026-10-29T09:30:00-07:00", "America/Vancouver", "2026-10-28T00:00:00Z", "2026-11-04T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=6");
        // Ical.Net is given the search range cut to whole seconds (RecurrenceExpander.cs, CalDateTime).
        Add("range: an end half a second after an occurrence starts",
            "2026-11-02T09:00:00Z", "2026-11-02T10:00:00Z", "UTC", "2026-11-01T00:00:00Z", "2026-11-04T09:00:00.5Z",
            "RRULE:FREQ=DAILY");
        Add("range: a start half a second after an occurrence ends",
            "2026-11-02T09:00:00Z", "2026-11-02T10:00:00Z", "UTC", "2026-11-03T10:00:00.5Z", "2026-11-06T00:00:00Z",
            "RRULE:FREQ=DAILY");
        Add("range: a series starting at a fraction of a second",
            "2026-11-02T09:00:00.25Z", "2026-11-02T10:00:00.75Z", "UTC", "2026-11-01T00:00:00Z", "2026-11-05T00:00:00Z",
            "RRULE:FREQ=DAILY");
        // Where the search range runs past .NET's first or last date, the C# expander throws (RecurrenceExpander.cs).
        Add("range: an all-day search starting before the year 1",
            "0001-01-01", "0001-01-02", null, "0001-01-02T00:00:00Z", "0001-01-10T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: an all-day search ending after 9999-12-31",
            "9999-12-20", "9999-12-21", null, "9999-12-25T00:00:00Z", "9999-12-30T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: an all-day search ending on 9999-12-31",
            "9999-12-20", "9999-12-21", null, "9999-12-25T00:00:00Z", "9999-12-29T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: a timed search starting before the year 1",
            "0001-01-01T10:00:00Z", "0001-01-02T10:00:00Z", "UTC", "0001-01-01T12:00:00Z", "0001-01-05T00:00:00Z", "RRULE:FREQ=DAILY");
        // Ical.Net takes the event's length off the search start once more, and throws before the year 1 too.
        Add("range: a timed search starting at the year 1",
            "0001-01-01T10:00:00Z", "0001-01-02T10:00:00Z", "UTC", "0001-01-02T12:00:00Z", "0001-01-05T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: a day-long event, searched from where two lengths back is the year 1",
            "0001-01-03T10:00:00Z", "0001-01-04T10:00:00Z", "UTC", "0001-01-03T00:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: a day-long event, searched from a second later than that",
            "0001-01-03T10:00:00Z", "0001-01-04T10:00:00Z", "UTC", "0001-01-02T23:59:59Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: an hour-long event, searched from where two lengths back is the year 1",
            "0001-01-01T10:00:00Z", "0001-01-01T11:00:00Z", "UTC", "0001-01-01T02:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: an hour-long event, searched from a second later than that",
            "0001-01-01T10:00:00Z", "0001-01-01T11:00:00Z", "UTC", "0001-01-01T01:59:59Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        // A series that starts before the year 1 on its own clock (22:30 on 31 December of the year 0 at -05:00): C#
        // clamps its start to .NET's first moment; the Rust port gives the real occurrences (decided 2026-12-08),
        // checked against the same series 400 years later.
        Add("range: a series that starts before the year 1 on its own clock, its look back there before the year 1",
            "0001-01-01T04:30:00Z", "0001-01-01T06:30:00Z", "Etc/GMT+5", "0001-01-01T08:30:00Z", "0001-03-01T00:00:00Z", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31");
        Add("range: a series that starts before the year 1 on its own clock, 400 years later",
            "0401-01-01T04:30:00Z", "0401-01-01T06:30:00Z", "Etc/GMT+5", "0401-01-01T08:30:00Z", "0401-03-01T00:00:00Z", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31");
        Add("range: a zero-length event searched from the year 1",
            "0001-01-01T10:00:00Z", "0001-01-01T10:00:00Z", "UTC", "0001-01-01T00:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: an all-day event, searched from where the search start less its length is the year 1",
            "0001-01-05", "0001-01-06", null, "0001-01-04T00:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: an all-day event, searched from a day later than that",
            "0001-01-05", "0001-01-06", null, "0001-01-03T00:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: a three-day event, searched from where the search start less its length is the year 1",
            "0001-01-05", "0001-01-08", null, "0001-01-08T00:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: a three-day event, searched from two days later than that",
            "0001-01-05", "0001-01-08", null, "0001-01-06T00:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        // Ical.Net takes the length off once more only for a rule, and reads it as local time in the series' zone.
        Add("range: a daily series in a zone 12 hours behind UTC, searched near the year 1",
            "0001-01-02T09:59:59Z", "0001-01-02T10:59:59Z", "Etc/GMT+12", "0001-01-01T09:59:59Z", "0001-01-05T09:59:59Z", "RRULE:FREQ=DAILY");
        Add("range: a daily series in a zone 5 hours behind UTC, searched near the year 1",
            "0001-01-02T04:00:00-01:00", "0001-01-02T05:00:00-01:00", "Etc/GMT+5", "0001-01-01T05:00:00Z", "0001-01-07T05:00:00Z", "RRULE:FREQ=DAILY");
        Add("range: an all-day series with only an added date, searched near the year 1",
            "0001-01-07", "0001-01-09", null, "0001-01-05T10:00:00Z", "0001-01-12T00:00:00Z", "RDATE;VALUE=DATE:00010103");
        Add("range: a timed series with only an excluded date, searched near the year 1",
            "0001-01-03T10:00:00-01:00", "0001-01-04T16:00:00-01:00", null, "0001-01-02T11:00:00Z", "0001-01-06T00:00:00Z", "EXDATE:00010104T100000Z");
        Add("range: a zero-day all-day event searched near the year 1",
            "0001-01-05", "0001-01-05", null, "0001-01-03T00:00:00Z", "0001-01-15T00:00:00Z", "RRULE:FREQ=DAILY");
        // A series that ends before it starts: Ical.Net throws building each occurrence's period, whatever the range.
        Add("length: a weekly series ending an hour before it starts",
            "2026-11-02T10:00:00+01:00", "2026-11-02T09:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=WEEKLY");
        Add("length: a weekly series ending a second before it starts",
            "2026-11-02T10:00:00+01:00", "2026-11-02T09:59:59+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=WEEKLY");
        Add("length: a weekly series ending half a second before it starts, a second in whole seconds",
            "2026-11-02T10:00:00+01:00", "2026-11-02T09:59:59.5+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=WEEKLY");
        Add("length: a weekly series ending exactly when it starts",
            "2026-11-02T10:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=WEEKLY");
        Add("length: an all-day series ending the day before it starts",
            "2026-11-02", "2026-11-01", null, "2026-11-01T00:00:00Z", "2026-11-20T00:00:00Z", "RRULE:FREQ=WEEKLY");
        Add("length: a series ending before it starts, with only an added date",
            "2026-11-02T10:00:00+01:00", "2026-11-02T09:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z", "RDATE:20261105T090000Z");
        Add("length: a series ending before it starts, searched before its first occurrence",
            "2026-11-02T10:00:00+01:00", "2026-11-02T09:00:00+01:00", Warsaw, "2026-10-01T00:00:00Z", "2026-10-05T00:00:00Z", "RRULE:FREQ=WEEKLY");
        Add("length: a series ending before it starts, in an empty range",
            "2026-11-02T10:00:00+01:00", "2026-11-02T09:00:00+01:00", Warsaw, "2026-11-10T00:00:00Z", "2026-11-10T00:00:00Z", "RRULE:FREQ=WEEKLY");
        Add("limit: an empty range", "2026-11-02T10:00:00Z", "2026-11-02T11:00:00Z", "UTC", "2026-11-05T00:00:00Z", "2026-11-05T00:00:00Z", "RRULE:FREQ=DAILY");

        // Occurrences across a clock change: how long an occurrence lasts when the clocks move during it.
        Add("dst: occurrence that runs across the autumn change",
            "2026-10-23T01:30:00+02:00", "2026-10-23T03:30:00+02:00", Warsaw, "2026-10-22T00:00:00Z", "2026-10-28T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=4");
        Add("dst: occurrence that runs across the spring change",
            "2026-03-27T01:30:00+01:00", "2026-03-27T03:30:00+01:00", Warsaw, "2026-03-26T00:00:00Z", "2026-04-01T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=4");
        Add("dst: the first occurrence runs across the autumn change",
            "2026-10-25T01:30:00+02:00", "2026-10-25T03:30:00+01:00", Warsaw, "2026-10-24T00:00:00Z", "2026-10-29T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=3");
        AddWithEndZone("zone: the end is in another zone, whose clocks change on another day",
            "2026-10-19T15:00:00+02:00", "2026-10-19T10:00:00-04:00", Warsaw, NewYork, "2026-10-18T00:00:00Z", "2026-11-15T00:00:00Z",
            "RRULE:FREQ=WEEKLY;COUNT=4");

        // Zoneless end dates in the hours a clock change skips or repeats.
        Add("until: a zoneless time in the skipped spring hour",
            "2026-03-27T03:15:00+01:00", "2026-03-27T03:45:00+01:00", Warsaw, "2026-03-26T00:00:00Z", "2026-04-02T00:00:00Z",
            "RRULE:FREQ=DAILY;UNTIL=20260329T023000");
        Add("until: a zoneless time in the repeated autumn hour",
            "2026-10-23T02:45:00+02:00", "2026-10-23T03:15:00+02:00", Warsaw, "2026-10-22T00:00:00Z", "2026-10-29T00:00:00Z",
            "RRULE:FREQ=DAILY;UNTIL=20261025T024000");

        // Lines and zone names as other calendars write them.
        Add("rule: a lowercase line",
            "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z",
            "rrule:freq=daily;count=2");
        Add("zone: an old alias of a zone name",
            "2026-11-02T09:00:00-05:00", "2026-11-02T10:00:00-05:00", "US/Eastern", "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=2");

        // Where expanding by the wall clock and expanding in the zone part ways.
        Add("dst: hourly in Warsaw across the spring change",
            "2026-03-29T00:00:00+01:00", "2026-03-29T00:30:00+01:00", Warsaw, "2026-03-28T00:00:00Z", "2026-03-30T00:00:00Z",
            "RRULE:FREQ=HOURLY;COUNT=5");
        Add("dst: hourly in Warsaw across the autumn change",
            "2026-10-25T00:00:00+02:00", "2026-10-25T00:30:00+02:00", Warsaw, "2026-10-24T00:00:00Z", "2026-10-26T00:00:00Z",
            "RRULE:FREQ=HOURLY;COUNT=5");
        Add("dst: every two hours in Warsaw across the spring change",
            "2026-03-29T00:00:00+01:00", "2026-03-29T00:30:00+01:00", Warsaw, "2026-03-28T00:00:00Z", "2026-03-30T00:00:00Z",
            "RRULE:FREQ=HOURLY;INTERVAL=2;COUNT=4");
        Add("dst: every two hours in Warsaw across the autumn change",
            "2026-10-25T00:00:00+02:00", "2026-10-25T00:30:00+02:00", Warsaw, "2026-10-24T00:00:00Z", "2026-10-26T00:00:00Z",
            "RRULE:FREQ=HOURLY;INTERVAL=2;COUNT=4");
        Add("sub-daily: hourly at chosen hours in Warsaw",
            "2026-11-02T09:00:00+01:00", "2026-11-02T09:30:00+01:00", Warsaw, "2026-11-02T00:00:00Z", "2026-11-04T00:00:00Z",
            "RRULE:FREQ=HOURLY;BYHOUR=9,10,11;COUNT=6");
        Add("sub-daily: hourly at chosen hours in Warsaw across the autumn change",
            "2026-10-24T01:00:00+02:00", "2026-10-24T01:30:00+02:00", Warsaw, "2026-10-23T00:00:00Z", "2026-10-27T00:00:00Z",
            "RRULE:FREQ=HOURLY;BYHOUR=1,2,3;COUNT=9");
        Add("sub-daily: hourly on Mondays from local midnight in Warsaw",
            "2026-11-02T00:00:00+01:00", "2026-11-02T00:30:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z",
            "RRULE:FREQ=HOURLY;BYDAY=MO;COUNT=3");
        Add("rule: an exception rule (EXRULE)",
            "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-16T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=10", "EXRULE:FREQ=WEEKLY;BYDAY=SA,SU");
        Add("rule: a line that isn't a rule or a date, beside a rule",
            "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-11-16T00:00:00Z",
            "RRULE:FREQ=WEEKLY;COUNT=3", "X-SOMETHING:value");
        Add("rule: both COUNT and UNTIL",
            "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=3;UNTIL=20261110T000000Z");
        Add("exdate: a value that can't be read",
            "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z",
            "RRULE:FREQ=WEEKLY;COUNT=3", "EXDATE:not-a-date");
        Add("exdate: an unknown time zone",
            "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z",
            "RRULE:FREQ=WEEKLY;COUNT=3", "EXDATE;TZID=Mars/Olympus_Mons:20261109T090000");
        Add("rdate: added dates and no rule",
            "2026-11-02T09:00:00+01:00", "2026-11-02T10:00:00+01:00", Warsaw, "2026-11-01T00:00:00Z", "2026-12-01T00:00:00Z",
            "RDATE;TZID=Europe/Warsaw:20261105T090000,20261112T090000");
        Add("sub-daily: hourly at chosen hours in Warsaw across the spring change",
            "2026-03-28T01:00:00+01:00", "2026-03-28T01:30:00+01:00", Warsaw, "2026-03-27T00:00:00Z", "2026-03-31T00:00:00Z",
            "RRULE:FREQ=HOURLY;BYHOUR=1,2,3;COUNT=8");
        Add("exdate: a UTC time on the first pass of the repeated autumn hour",
            "2026-10-23T02:30:00+02:00", "2026-10-23T03:00:00+02:00", Warsaw, "2026-10-22T00:00:00Z", "2026-10-29T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=5", "EXDATE:20261025T003000Z");
        Add("exdate: a UTC time on the second pass of the repeated autumn hour",
            "2026-10-23T02:30:00+02:00", "2026-10-23T03:00:00+02:00", Warsaw, "2026-10-22T00:00:00Z", "2026-10-29T00:00:00Z",
            "RRULE:FREQ=DAILY;COUNT=5", "EXDATE:20261025T013000Z");
        Add("until: a UTC time between the two passes of the repeated autumn hour",
            "2026-10-23T02:30:00+02:00", "2026-10-23T03:00:00+02:00", Warsaw, "2026-10-22T00:00:00Z", "2026-10-29T00:00:00Z",
            "RRULE:FREQ=DAILY;UNTIL=20261025T010000Z");

        // Rules that could run away.
        Add("limit: every minute since years before the range",
            "2020-01-01T00:00:00Z", "2020-01-01T00:00:30Z", "UTC", "2026-11-02T00:00:00Z", "2026-11-02T02:00:00Z",
            "RRULE:FREQ=MINUTELY");
        Add("limit: a rule that never matches",
            "2026-02-01T09:00:00+01:00", "2026-02-01T10:00:00+01:00", Warsaw, "2026-01-01T00:00:00Z", "2030-01-01T00:00:00Z",
            "RRULE:FREQ=YEARLY;BYMONTH=2;BYMONTHDAY=30");

        return cases;
    }

    private static RecurrenceCase Expand(
        string name, string start, string end, string? zone, string? endZone, string from, string to, string[] recurrence)
    {
        var series = new CalendarEvent
        {
            Key = new EventKey("google:corpus", "primary", name),
            Summary = name,
            Start = Time(start, zone),
            End = Time(end, endZone ?? zone),
            Recurrence = recurrence,
        };
        var input = new RecurrenceCase(name, start, end, zone, recurrence, from, to, endZone);
        try
        {
            var found = RecurrenceExpander.Expand(series, At(from), At(to))
                .Select(o => new Occurrence(o.Start.ToString(), o.End.ToString()))
                .ToList();
            return found.Count <= MaxListed
                ? input with { Occurrences = found }
                : input with { Count = found.Count, First = found[0], Last = found[^1] };
        }
        catch (Exception ex)
        {
            return input with { Error = ex.GetType().Name };
        }
    }

    // ---- OccurrenceResolver.Resolve -------------------------------------------------------------------------

    /// <summary>A cached event: a series (with recurrence), a changed or cancelled occurrence, or a one-off event.</summary>
    private sealed record ResolveEvent(
        string Id,
        string Start,
        string End,
        string? TimeZone = Warsaw,
        IReadOnlyList<string>? Recurrence = null,
        string? Status = null,
        string? RecurringEventId = null,
        string? OriginalStart = null);

    private sealed record ResolvedOccurrence(string Id, string Start, string End, string? OriginalStart);

    private sealed record ResolveCase(
        string Name,
        IReadOnlyList<ResolveEvent> Events,
        string From,
        string To,
        IReadOnlyList<ResolvedOccurrence>? Occurrences = null,
        IReadOnlyList<string>? Skipped = null);

    private static List<ResolveCase> Resolve()
    {
        var daily = new ResolveEvent("daily", "2026-11-02T09:00:00+01:00", "2026-11-02T09:15:00+01:00",
                                     Recurrence: ["RRULE:FREQ=DAILY;COUNT=5"]);
        ResolveEvent Changed(string id, string originalStart, string start, string end, string? status = null) =>
            new(id, start, end, Status: status, RecurringEventId: "daily", OriginalStart: originalStart);

        var cases = new List<ResolveCase>();
        void Add(string name, string from, string to, params ResolveEvent[] events) =>
            cases.Add(ResolveOne(name, events, from, to));

        // The C# tests' own cases (OccurrenceResolverTests).
        Add("test: moved occurrence replaces the scheduled one", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            daily, Changed("daily_20261104", "2026-11-04T09:00:00+01:00", "2026-11-04T11:00:00+01:00", "2026-11-04T11:30:00+01:00"));
        Add("test: a series whose rule can't be read is skipped and reported", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            daily, new ResolveEvent("broken", "2026-11-02T10:00:00+01:00", "2026-11-02T10:30:00+01:00", Recurrence: ["RRULE:FREQ=SOMETIMES"]));
        Add("length: a series ending before it starts is skipped and reported", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            daily, new ResolveEvent("backwards", "2026-11-02T10:00:00+01:00", "2026-11-02T09:00:00+01:00", Recurrence: ["RRULE:FREQ=WEEKLY"]));
        Add("test: cancelled occurrence disappears", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            daily, Changed("daily_20261103", "2026-11-03T09:00:00+01:00", "2026-11-03T09:00:00+01:00", "2026-11-03T09:15:00+01:00", "Cancelled"));
        Add("test: occurrence moved out of the range shows in neither place", "2026-11-02T00:00:00Z", "2026-11-03T00:00:00Z",
            daily, Changed("daily_20261102", "2026-11-02T09:00:00+01:00", "2026-11-20T09:00:00+01:00", "2026-11-20T09:15:00+01:00"));
        Add("test: one-off events are filtered to the range and cancelled ones dropped", "2026-11-02T00:00:00Z", "2026-11-09T00:00:00Z",
            new ResolveEvent("inside", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00"),
            new ResolveEvent("outside", "2026-11-16T09:00:00+01:00", "2026-11-16T10:00:00+01:00"),
            new ResolveEvent("cancelled", "2026-11-06T12:00:00+01:00", "2026-11-06T13:00:00+01:00", Status: "Cancelled"));
        Add("test: results are in start order", "2026-11-02T00:00:00Z", "2026-11-03T00:00:00Z",
            new ResolveEvent("late", "2026-11-02T18:00:00+01:00", "2026-11-02T19:00:00+01:00"),
            daily,
            new ResolveEvent("early", "2026-11-02T07:00:00+01:00", "2026-11-02T08:00:00+01:00"));

        // More ways series and their changes combine.
        Add("an all-day occurrence moved to another day", "2026-11-01T00:00:00Z", "2026-11-10T00:00:00Z",
            new ResolveEvent("trip", "2026-11-02", "2026-11-03", TimeZone: null, Recurrence: ["RRULE:FREQ=DAILY;COUNT=3"]),
            new ResolveEvent("trip_20261103", "2026-11-05", "2026-11-06", TimeZone: null, RecurringEventId: "trip", OriginalStart: "2026-11-03"));
        Add("two changes to one occurrence: the first listed wins", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            daily,
            Changed("daily_20261104_a", "2026-11-04T09:00:00+01:00", "2026-11-04T11:00:00+01:00", "2026-11-04T11:30:00+01:00"),
            Changed("daily_20261104_b", "2026-11-04T09:00:00+01:00", "2026-11-04T15:00:00+01:00", "2026-11-04T15:30:00+01:00"));
        Add("a cancelled series shows nothing, not even its changed occurrences' originals", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            daily with { Status = "Cancelled" },
            Changed("daily_20261104", "2026-11-04T09:00:00+01:00", "2026-11-04T11:00:00+01:00", "2026-11-04T11:30:00+01:00"));
        Add("a change listed before its series still applies", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            Changed("daily_20261105", "2026-11-05T09:00:00+01:00", "2026-11-05T12:00:00+01:00", "2026-11-05T12:30:00+01:00"),
            daily);
        Add("a change whose original start is written with another offset still matches", "2026-11-02T00:00:00Z", "2026-11-07T00:00:00Z",
            daily, Changed("daily_20261106", "2026-11-06T08:00:00Z", "2026-11-06T13:00:00+01:00", "2026-11-06T13:15:00+01:00"));

        return cases;
    }

    private static ResolveCase ResolveOne(string name, ResolveEvent[] events, string from, string to)
    {
        var built = events.Select(e => new CalendarEvent
        {
            Key = new EventKey("google:corpus", "primary", e.Id),
            Summary = e.Id,
            Status = e.Status is null ? EventStatus.Confirmed : Enum.Parse<EventStatus>(e.Status),
            Start = Time(e.Start, e.TimeZone),
            End = Time(e.End, e.TimeZone),
            Recurrence = e.Recurrence ?? [],
            RecurringEventId = e.RecurringEventId,
            OriginalStart = e.OriginalStart is null ? null : Time(e.OriginalStart, e.TimeZone),
        }).ToList();
        var skipped = new List<string>();
        var result = OccurrenceResolver.Resolve(built, At(from), At(to), (e, _) => skipped.Add(e.Key.EventId));
        return new ResolveCase(
            name, events, from, to,
            result.Select(o => new ResolvedOccurrence(o.Event.Key.EventId, o.Start.ToString(), o.End.ToString(), o.OriginalStart?.ToString())).ToList(),
            skipped);
    }
}

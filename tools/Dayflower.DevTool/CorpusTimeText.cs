// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using Dayflower.Core.Display;

/// <summary>
/// Golden file for the times and dates the views, reminders and invitations write (TimeText in the app), in every
/// display language and calendar of date-names.json.
/// </summary>
internal static partial class Corpus
{
    /// <summary>
    /// One call of TimeText, named by <c>Call</c>, made with the names of <c>Names</c> and the regional short date and
    /// time patterns, with what it wrote or the exception it threw. Times are wall-clock times.
    /// </summary>
    private sealed record TimeTextCase(
        string Call, string Names, string ShortDatePattern, string ShortTimePattern, string? Day = null,
        string? Today = null, string? Start = null, string? End = null, bool? IsAllDay = null, int? Hour = null,
        string? Text = null, string? Error = null);

    private static void RecordTimeText(string folder)
    {
        var cases = new List<TimeTextCase>();
        var today = new DateOnly(2026, 6, 15);
        (string Date, string Time) Patterns(string culture) =>
            (CultureInfo.GetCultureInfo(culture).DateTimeFormat.ShortDatePattern, CultureInfo.GetCultureInfo(culture).DateTimeFormat.ShortTimePattern);
        var american = Patterns("en-US");
        var british = Patterns("en-GB");

        void Add(TimeTextCase input, Func<TimeTextCopy, string> call)
        {
            var text = new TimeTextCopy(
                NamesCulture(input.Names), input.ShortTimePattern, input.ShortDatePattern, input.Today is { } t ? Day(t) : today);
            try
            {
                cases.Add(input with { Text = call(text) });
            }
            catch (ArgumentException e)
            {
                cases.Add(input with { Error = e.GetType().Name });
            }
        }

        // Times and hours in both clocks, from regional formats with and without 'H', and one with a weekday first.
        var regional = new[] { "en-US", "en-GB", "de-DE", "sv-SE", "ja-JP" }.Select(Patterns).Append(("ddd M/d/yyyy", "h:mm tt")).ToList();
        foreach (var (date, time) in regional)
        {
            foreach (string at in new[] { "00:00", "00:30", "09:05", "11:59", "12:00", "12:30", "13:00", "23:59" })
            {
                Add(new TimeTextCase("Time", "en-US", date, time, Start: at), t => t.Time(Clock(at)));
            }

            for (int hour = 0; hour <= 23; hour++)
            {
                Add(new TimeTextCase("Hour", "en-US", date, time, Hour: hour), t => t.Hour(hour));
            }

            Add(new TimeTextCase("TimeRange", "en-US", date, time, Start: "09:00", End: "10:30"), t => t.TimeRange(Clock("09:00"), Clock("10:30")));
            Add(new TimeTextCase("TimeRange", "en-US", date, time, Start: "23:30", End: "00:15"), t => t.TimeRange(Clock("23:30"), Clock("00:15")));
        }

        Add(new TimeTextCase("Hour", "en-US", british.Date, british.Time, Hour: 24), t => t.Hour(24));

        // Day names and dates in every display language and calendar, in both orders of day and month, at the edges of
        // its calendar; today is in 2026, so the 2027 days show their year.
        string[] days = ["2026-11-06", "2027-01-01", "2026-05-05", "2026-02-28", "2027-03-01"];
        string[] names = ["en-US", "de-DE", "ru-RU", "ja-JP", "th-TH", "ar-SA", "fa-IR", .. OtherCalendars];
        foreach (string n in names)
        {
            foreach (string day in days.Concat(CalendarEdges[NamesCulture(n).DateTimeFormat.Calendar.GetType().Name]))
            {
                Add(new TimeTextCase("DayName", n, british.Date, british.Time, Day: day), t => t.DayName(Day(day)));
                foreach (var (date, time) in new[] { british, american })
                {
                    Add(new TimeTextCase("LongDate", n, date, time, Day: day, Today: Text(today)), t => t.LongDate(Day(day)));
                    Add(new TimeTextCase("ShortDate", n, date, time, Day: day), t => t.ShortDate(Day(day)));
                }
            }
        }

        // With only Reiwa, days and months before it are written as usual, and a year can't be: today in 2018.
        const string reiwaToday = "2018-06-15";
        foreach (string day in new[] { "2018-01-01", "2019-04-30", "2019-05-01" })
        {
            foreach (var (date, time) in new[] { british, american })
            {
                Add(new TimeTextCase("LongDate", ReiwaOnly, date, time, Day: day, Today: reiwaToday), t => t.LongDate(Day(day)));
                Add(new TimeTextCase("ShortDate", ReiwaOnly, date, time, Day: day), t => t.ShortDate(Day(day)));
            }

            Add(new TimeTextCase("DayName", ReiwaOnly, british.Date, british.Time, Day: day), t => t.DayName(Day(day)));
        }

        var reiwaSpan = new LocalSpan(Moment("2018-01-01T10:00"), Moment("2018-01-01T11:00"), false);
        Add(new TimeTextCase("When", ReiwaOnly, british.Date, british.Time, Today: reiwaToday, Start: "2018-01-01T10:00", End: "2018-01-01T11:00", IsAllDay: false), t => t.When(reiwaSpan));

        // When an item happens: timed in one day and across days, all day for one day and for several, a moment, a new
        // year's eve; in a few languages and calendars.
        (string Start, string End, bool AllDay)[] spans =
        [
            ("2026-11-06T10:00", "2026-11-06T11:30", false), ("2026-11-06T22:00", "2026-11-07T01:00", false),
            ("2026-11-06T00:00", "2026-11-07T00:00", true), ("2026-11-06T00:00", "2026-11-09T00:00", true),
            ("2027-01-01T09:00", "2027-01-01T09:00", false), ("2026-12-31T23:00", "2027-01-01T01:00", false),
            ("2026-12-31T00:00", "2027-01-02T00:00", true),
        ];
        foreach (string n in new[] { "en-US", "ru-RU", "ja-JP/JapaneseCalendar", "he-IL/HebrewCalendar", "ar-SA/HijriCalendar+1" })
        {
            foreach (var (start, end, allDay) in spans)
            {
                var span = new LocalSpan(Moment(start), Moment(end), allDay);
                foreach (var (date, time) in new[] { british, american })
                {
                    Add(new TimeTextCase("When", n, date, time, Today: Text(today), Start: start, End: end, IsAllDay: allDay), t => t.When(span));
                }
            }
        }

        Write(folder, "display-time-text", cases);
    }

    private static DateTime Clock(string time) => DateTime.ParseExact("2026-11-06T" + time, "yyyy-MM-dd'T'HH:mm", CultureInfo.InvariantCulture);

    private static DateTime Moment(string value) => DateTime.ParseExact(value, "yyyy-MM-dd'T'HH:mm", CultureInfo.InvariantCulture);

    /// <summary>
    /// A copy of src/Dayflower.App/Views/TimeText.cs, which the dev tool can't reference. What it reads from the PC
    /// (the display language, the regional patterns and <c>DateTime.Today</c>) are parameters here, and When takes the
    /// item's span; the rest is the same code.
    /// </summary>
    private sealed class TimeTextCopy(CultureInfo names, string shortTimePattern, string shortDatePattern, DateOnly today)
    {
        private readonly CultureInfo _names = names;
        private readonly bool _uses24Hour = shortTimePattern.Contains('H', StringComparison.Ordinal);
        private readonly bool _dayBeforeMonth = DayFirst(shortDatePattern);

        public string Time(DateTime t) => _uses24Hour
            ? t.ToString("HH:mm", CultureInfo.InvariantCulture)
            : t.ToString(t.Minute == 0 ? "h tt" : "h:mm tt", CultureInfo.InvariantCulture);

        public string Hour(int hour) => _uses24Hour
            ? $"{hour:00}:00"
            : new DateTime(2000, 1, 1, hour, 0, 0).ToString("h tt", CultureInfo.InvariantCulture);

        public string TimeRange(DateTime start, DateTime end) => $"{Time(start)} – {Time(end)}";

        public string DayName(DateOnly day) => day.ToString("ddd", _names);

        public string LongDate(DateOnly day)
        {
            string format = _dayBeforeMonth ? "dddd, d MMMM" : "dddd, MMMM d";
            if (day.Year != today.Year)
            {
                format += _dayBeforeMonth ? " yyyy" : ", yyyy";
            }

            return day.ToString(format, _names);
        }

        public string ShortDate(DateOnly day) => day.ToString(_dayBeforeMonth ? "d MMM" : "MMM d", _names);

        public string When(LocalSpan span)
        {
            if (span.IsAllDay)
            {
                return span.FirstDay == span.LastDay
                    ? $"{LongDate(span.FirstDay)} · All day"
                    : $"{ShortDate(span.FirstDay)} – {ShortDate(span.LastDay)} · All day";
            }

            return span.FirstDay == span.LastDay
                ? $"{LongDate(span.FirstDay)} · {TimeRange(span.Start, span.End)}"
                : $"{ShortDate(span.FirstDay)}, {Time(span.Start)} – {ShortDate(span.LastDay)}, {Time(span.End)}";
        }

        private static bool DayFirst(string pattern)
        {
            int d = pattern.IndexOf('d'), m = pattern.IndexOf('M');
            return d >= 0 && m >= 0 && d < m;
        }
    }
}

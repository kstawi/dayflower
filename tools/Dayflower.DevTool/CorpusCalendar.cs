// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using System.Reflection;
using System.Text;
using Dayflower.Core.Calendar;

/// <summary>
/// Golden files for the calendar views: the dates each view covers (CalendarPeriod) and the heading above it
/// (PeriodTitleFormatter), with the culture data the headings were made from.
/// </summary>
/// <remarks>
/// Month and day names come from this machine's culture data (ICU, through .NET), so date-names.json and titles.json
/// can differ when recorded on another version of Windows. The Rust tests read the names from date-names.json, so the
/// two files always agree with each other.
/// </remarks>
internal static partial class Corpus
{
    private sealed record PeriodCase(
        string Kind, string Anchor, string FirstDayOfWeek, string Start, string End, string GridStart, string GridEnd,
        string NextAnchor, string PreviousAnchor);

    /// <summary>
    /// The names a culture's DateTimeFormatInfo has, as .NET lists them: month lists of 13, the last empty in a
    /// calendar of 12 months, and the internal list of a leap year's month names (Hebrew's differ).
    /// </summary>
    private sealed record DateNamesCase(
        string Culture, string Calendar, string[] DayNames, string[] AbbreviatedDayNames, string[] MonthNames,
        string[] MonthGenitiveNames, string[] AbbreviatedMonthNames, string[] AbbreviatedMonthGenitiveNames,
        string[] LeapYearMonthNames);

    private sealed record TitleCase(
        string Names, string Regional, string ShortDatePattern, string Kind, string Anchor, string? Title, string? Error);

    /// <summary>
    /// A calendar some display languages default to, as .NET computes it: its range, and enough to rebuild every date in
    /// it. Thai years are Gregorian ones plus <see cref="YearOffset"/>; Persian years have months of 31 days (1 to 6),
    /// 30 (7 to 11) and 29 or 30 (12, 30 in <see cref="LeapYears"/>, a '1' or '0' per year from
    /// <see cref="FirstYear"/>); each Umm al-Qura year is listed as its first Gregorian day and its 12 month lengths.
    /// </summary>
    private sealed record CalendarTableCase(
        string Calendar, string MinSupported, string MaxSupported, int FirstYear, string FirstDay, int? YearOffset,
        string? LeapYears, IReadOnlyList<string>? Years);

    private static readonly CalendarViewKind[] Kinds =
        [CalendarViewKind.Day, CalendarViewKind.Week, CalendarViewKind.Month, CalendarViewKind.Agenda];

    private static void RecordPeriods(string folder)
    {
        // A Friday, month ends of 31, 30 and 29 days, a leap day, new year's eve, a Monday and a Sunday 1st.
        string[] anchors = ["2026-11-06", "2027-01-31", "2026-04-30", "2028-02-29", "2026-12-31", "2027-03-01", "2026-11-01"];
        DayOfWeek[] firstDays = [DayOfWeek.Monday, DayOfWeek.Sunday, DayOfWeek.Saturday];
        var cases = new List<PeriodCase>();
        foreach (string anchor in anchors)
        {
            foreach (var kind in Kinds)
            {
                foreach (var firstDay in firstDays)
                {
                    var period = new CalendarPeriod(kind, Day(anchor), firstDay);
                    cases.Add(new PeriodCase(
                        kind.ToString(), anchor, firstDay.ToString(), Text(period.Start), Text(period.End),
                        Text(period.GridStart), Text(period.GridEnd), Text(period.Next().Anchor), Text(period.Previous().Anchor)));
                }
            }
        }

        Write(folder, "periods", cases);
    }

    private static void RecordTitles(string folder)
    {
        // Display languages: the app's own, the owner's, one with month names that change after a day number, one
        // with other letters, and the three calendars other than the Gregorian one that .NET cultures default to.
        string[] names = ["en-US", "pl-PL", "de-DE", "ru-RU", "ja-JP", "th-TH", "ar-SA", "fa-IR"];
        Write(folder, "date-names", names.Select(n => DateNames(CultureInfo.GetCultureInfo(n))).ToList());

        var regional = new List<(string Label, CultureInfo Culture)>
        {
            ("en-US", CultureInfo.GetCultureInfo("en-US")),
            ("en-GB", CultureInfo.GetCultureInfo("en-GB")),
            ("pl-PL", CultureInfo.GetCultureInfo("pl-PL")),
            ("sv-SE", CultureInfo.GetCultureInfo("sv-SE")),
            // A user's own short date format, as Windows' regional settings allow.
            ("pl-PL with yyyy-MM-dd", WithShortDate("pl-PL", "yyyy-MM-dd")),
            ("en-US with ddd M/d/yyyy", WithShortDate("en-US", "ddd M/d/yyyy")),
        };
        var polish = regional.Single(r => r.Label == "pl-PL");
        var american = regional.Single(r => r.Label == "en-US");

        var cases = new List<TitleCase>();
        void Add(string namesCulture, (string Label, CultureInfo Culture) region, CalendarViewKind kind, string anchor)
        {
            var formatter = new PeriodTitleFormatter(CultureInfo.GetCultureInfo(namesCulture), region.Culture);
            string? title = null, error = null;
            try
            {
                title = formatter.Format(new CalendarPeriod(kind, Day(anchor), DayOfWeek.Monday));
            }
            catch (ArgumentOutOfRangeException e)
            {
                error = e.GetType().Name;
            }

            cases.Add(new TitleCase(
                namesCulture, region.Label, region.Culture.DateTimeFormat.ShortDatePattern, kind.ToString(), anchor, title, error));
        }

        // The C# tests' own cases.
        Add("en-US", polish, CalendarViewKind.Day, "2026-11-06");
        Add("en-US", american, CalendarViewKind.Day, "2026-11-06");
        Add("en-US", polish, CalendarViewKind.Month, "2026-11-20");
        Add("en-US", polish, CalendarViewKind.Week, "2026-11-06");
        Add("en-US", polish, CalendarViewKind.Week, "2026-10-28");
        Add("en-US", polish, CalendarViewKind.Week, "2026-12-30");

        // Every display language: each kind of heading, in both orders of day and month.
        foreach (string n in names)
        {
            Add(n, polish, CalendarViewKind.Day, "2026-11-06");
            Add(n, american, CalendarViewKind.Day, "2026-11-06");
            Add(n, polish, CalendarViewKind.Month, "2026-11-06");
            Add(n, polish, CalendarViewKind.Week, "2026-11-04"); // within November
            Add(n, polish, CalendarViewKind.Week, "2026-10-28"); // October into November
            Add(n, polish, CalendarViewKind.Week, "2026-12-30"); // 2026 into 2027
            Add(n, polish, CalendarViewKind.Agenda, "2026-11-20"); // November into December
        }

        // Every month, where the names change form: a day heading, a month heading and a week that starts in it.
        foreach (string n in new[] { "pl-PL", "ru-RU" })
        {
            for (int month = 1; month <= 12; month++)
            {
                var first = new DateOnly(2027, month, 1);
                Add(n, polish, CalendarViewKind.Day, Text(first));
                Add(n, american, CalendarViewKind.Day, Text(first));
                Add(n, polish, CalendarViewKind.Month, Text(first));
                Add(n, polish, CalendarViewKind.Week, Text(first.AddMonths(1).AddDays(-1)));
            }
        }

        // The edges of the other calendars: a Persian year that ends on the 30th of its last month and the next one,
        // and the first and last days each calendar can write, with the days just outside.
        foreach (string anchor in new[] { "2025-03-19", "2025-03-20", "2025-03-21", "0622-03-22", "0622-03-21" })
        {
            Add("fa-IR", polish, CalendarViewKind.Day, anchor);
        }

        Add("fa-IR", polish, CalendarViewKind.Month, "2025-03-20");
        Add("fa-IR", polish, CalendarViewKind.Week, "2025-03-19");
        Add("fa-IR", polish, CalendarViewKind.Agenda, "2025-03-10");
        foreach (string anchor in new[] { "1900-04-30", "1900-04-29", "2077-11-16", "2077-11-17" })
        {
            Add("ar-SA", polish, CalendarViewKind.Day, anchor);
        }

        Add("ar-SA", polish, CalendarViewKind.Week, "2077-11-10");
        Add("ar-SA", polish, CalendarViewKind.Week, "2077-11-16");
        Add("th-TH", polish, CalendarViewKind.Day, "0001-01-01");
        Add("th-TH", polish, CalendarViewKind.Week, "9999-12-20");

        // Every regional format: which comes first, day or month.
        foreach (var region in regional)
        {
            Add("en-US", region, CalendarViewKind.Day, "2026-11-06");
        }

        Write(folder, "titles", cases);
    }

    private static void RecordCalendars(string folder)
    {
        Write(folder, "calendars", new[]
        {
            Table(new ThaiBuddhistCalendar()),
            Table(new PersianCalendar()),
            Table(new UmAlQuraCalendar()),
        });
    }

    private static CalendarTableCase Table(Calendar calendar)
    {
        var (min, max) = (calendar.MinSupportedDateTime, calendar.MaxSupportedDateTime);
        int firstYear = calendar.GetYear(min), lastYear = calendar.GetYear(max);
        string first = Text(DateOnly.FromDateTime(calendar.ToDateTime(firstYear, 1, 1, 0, 0, 0, 0)));
        string Range(DateTime d) => d.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
        string Name = calendar.GetType().Name;

        if (calendar is ThaiBuddhistCalendar)
        {
            // Check what the table claims: every 1 January is the 1st day of the 1st month, the year shifted by 543.
            for (int year = 1; year <= 9999; year++)
            {
                var day = new DateTime(year, 1, 1);
                if (calendar.GetYear(day) != year + 543 || calendar.GetMonth(day) != 1 || calendar.GetDayOfMonth(day) != 1)
                {
                    throw new InvalidOperationException($"Thai year of {day:yyyy-MM-dd} isn't the Gregorian one plus 543.");
                }
            }

            return new CalendarTableCase(Name, Range(min), Range(max), firstYear, first, 543, null, null);
        }

        if (calendar is PersianCalendar)
        {
            var leap = new StringBuilder();
            var expectedStart = calendar.ToDateTime(firstYear, 1, 1, 0, 0, 0, 0);
            for (int year = firstYear; year <= lastYear; year++)
            {
                // Check what the table claims: each year starts the day after the previous one's last month ends.
                var start = calendar.ToDateTime(year, 1, 1, 0, 0, 0, 0);
                if (start != expectedStart)
                {
                    throw new InvalidOperationException($"Persian year {year} starts on {start:yyyy-MM-dd}, not {expectedStart:yyyy-MM-dd}.");
                }

                if (year < lastYear)
                {
                    expectedStart = start.AddDays(calendar.IsLeapYear(year) ? 366 : 365);
                }

                // The range ends part way through a month of the last year, which .NET reports as a short month.
                for (int month = 1; month <= 12 && (year < lastYear || month < calendar.GetMonth(max)); month++)
                {
                    int days = calendar.GetDaysInMonth(year, month);
                    int expected = month <= 6 ? 31 : month <= 11 ? 30 : calendar.IsLeapYear(year) ? 30 : 29;
                    if (days != expected)
                    {
                        throw new InvalidOperationException($"Persian month {year}-{month} has {days} days, not {expected}.");
                    }
                }

                leap.Append(calendar.IsLeapYear(year) ? '1' : '0');
            }

            return new CalendarTableCase(Name, Range(min), Range(max), firstYear, first, null, leap.ToString(), null);
        }

        var years = new List<string>();
        for (int year = firstYear; year <= lastYear; year++)
        {
            string start = Text(DateOnly.FromDateTime(calendar.ToDateTime(year, 1, 1, 0, 0, 0, 0)));
            var lengths = Enumerable.Range(1, 12).Select(m => calendar.GetDaysInMonth(year, m));
            years.Add($"{start} {string.Join(' ', lengths)}");
        }

        return new CalendarTableCase(Name, Range(min), Range(max), firstYear, first, null, null, years);
    }

    private static DateNamesCase DateNames(CultureInfo culture)
    {
        var format = culture.DateTimeFormat;
        return new DateNamesCase(
            culture.Name, format.Calendar.GetType().Name, format.DayNames, format.AbbreviatedDayNames, format.MonthNames,
            format.MonthGenitiveNames, format.AbbreviatedMonthNames, format.AbbreviatedMonthGenitiveNames,
            LeapYearMonthNames(format));
    }

    /// <summary>.NET's internal list of month names in a leap year, which only the Hebrew calendar has its own of.</summary>
    private static string[] LeapYearMonthNames(DateTimeFormatInfo format)
    {
        var names = (string[])typeof(DateTimeFormatInfo)
            .GetMethod("InternalGetLeapYearMonthNames", BindingFlags.NonPublic | BindingFlags.Instance)!
            .Invoke(format, null)!;
        return names.Length == 13 ? names : throw new InvalidOperationException($"{names.Length} leap year month names.");
    }

    private static CultureInfo WithShortDate(string name, string pattern)
    {
        var culture = (CultureInfo)CultureInfo.GetCultureInfo(name).Clone();
        culture.DateTimeFormat.ShortDatePattern = pattern;
        return culture;
    }

    private static DateOnly Day(string text) => DateOnly.ParseExact(text, "yyyy-MM-dd", CultureInfo.InvariantCulture);

    private static string Text(DateOnly day) => day.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
}

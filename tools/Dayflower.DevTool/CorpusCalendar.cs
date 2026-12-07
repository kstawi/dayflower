// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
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

    private sealed record DateNamesCase(
        string Culture, string Calendar, string[] DayNames, string[] MonthNames, string[] MonthGenitiveNames,
        string[] AbbreviatedMonthNames, string[] AbbreviatedMonthGenitiveNames);

    private sealed record TitleCase(string Names, string Regional, string ShortDatePattern, string Kind, string Anchor, string Title);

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
        // with other letters, and three whose default calendar may not be the Gregorian one.
        string[] names = ["en-US", "pl-PL", "de-DE", "ru-RU", "ja-JP", "th-TH", "ar-SA"];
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
            string title = formatter.Format(new CalendarPeriod(kind, Day(anchor), DayOfWeek.Monday));
            cases.Add(new TitleCase(namesCulture, region.Label, region.Culture.DateTimeFormat.ShortDatePattern, kind.ToString(), anchor, title));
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

        // Every regional format: which comes first, day or month.
        foreach (var region in regional)
        {
            Add("en-US", region, CalendarViewKind.Day, "2026-11-06");
        }

        Write(folder, "titles", cases);
    }

    private static DateNamesCase DateNames(CultureInfo culture)
    {
        var format = culture.DateTimeFormat;
        return new DateNamesCase(
            culture.Name, format.Calendar.GetType().Name, format.DayNames, format.MonthNames[..12],
            format.MonthGenitiveNames[..12], format.AbbreviatedMonthNames[..12], format.AbbreviatedMonthGenitiveNames[..12]);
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

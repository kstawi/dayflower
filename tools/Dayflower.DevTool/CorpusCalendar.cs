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
        string[] LeapYearMonthNames, IReadOnlyList<string>? EraStarts = null, int? HijriAdjustment = null);

    private sealed record TitleCase(
        string Names, string Regional, string ShortDatePattern, string Kind, string Anchor, string? Title, string? Error);

    /// <summary>
    /// A calendar a display language can write dates in, as .NET computes it: its range, and enough to rebuild every
    /// date in it. Thai, Taiwan and Korean years are Gregorian ones plus <see cref="YearOffset"/>; a Japanese year is
    /// the Gregorian one plus the offset of the latest of <see cref="YearOffsets"/> ("1912-07-30 -1911"), as .NET gave
    /// it on every day, and <see cref="EraStarts"/> are the eras' first days; Persian years have months of 31 days (1 to 6), 30 (7 to 11) and 29
    /// or 30 (12, 30 in <see cref="LeapYears"/>, a '1' or '0' per year from <see cref="FirstYear"/>), and Hijri years
    /// (without an adjustment) months of 30 and 29 days in turn, the 12th 30 in a leap year; each Umm al-Qura and
    /// Hebrew year is listed as its first Gregorian day and its month lengths, 12, or 13 in a Hebrew leap year.
    /// </summary>
    private sealed record CalendarTableCase(
        string Calendar, string MinSupported, string MaxSupported, int FirstYear, string FirstDay, int? YearOffset,
        string? LeapYears, IReadOnlyList<string>? Years, IReadOnlyList<string>? EraStarts = null,
        IReadOnlyList<string>? YearOffsets = null);

    /// <summary>A date written with a .NET pattern in a display language and calendar (date-formats.json).</summary>
    private sealed record DateFormatCase(string Names, string Pattern, string Day, string? Text = null, string? Error = null);

    /// <summary>
    /// The calendars a user can pick in Windows' regional settings that the app then writes dates in (decided
    /// 2026-12-11), each set on a culture that offers it, as "culture/calendar", a Hijri one with its adjustment.
    /// Every Hijri calendar here has its adjustment set: left alone, .NET reads the recording PC's own.
    /// </summary>
    private static readonly string[] OtherCalendars =
    [
        "ja-JP/JapaneseCalendar", "zh-TW/TaiwanCalendar", "ko-KR/KoreanCalendar", "ar-SA/HijriCalendar-2",
        "ar-SA/HijriCalendar-1", "ar-SA/HijriCalendar+0", "ar-SA/HijriCalendar+1", "ar-SA/HijriCalendar+2",
        "he-IL/HebrewCalendar", "en-IL/HebrewCalendar",
    ];

    private static readonly Lazy<List<string>> JapaneseEras = new(() => FindJapaneseEraStarts(new JapaneseCalendar()));

    /// <summary>
    /// The Japanese calendar given only Reiwa, as an era list that doesn't reach back to the calendar's first day: .NET
    /// then writes days and months before Reiwa but not years.
    /// </summary>
    private const string ReiwaOnly = "ja-JP/JapaneseCalendar(Reiwa only)";

    /// <summary>
    /// The day, month and year letters no app pattern uses alone, and other orders, so that the date writer stays .NET's
    /// for any pattern of them.
    /// </summary>
    private static readonly string[] DateFormatPatterns =
        ["dd MM yy", "d M y yyy yyyyy", "dd.MM.yyyy", "dd.MM", "d M", "MMMM d", "yyyy MMMM d", "dddd d MMMM", "MMM dd, yy"];

    /// <summary>Days at the edges of each calendar, by .NET's class name, for the date writer's golden cases.</summary>
    private static readonly Dictionary<string, string[]> CalendarEdges = new()
    {
        ["GregorianCalendar"] = ["0001-01-01", "9999-12-31"],
        ["ThaiBuddhistCalendar"] = ["0001-01-01", "9999-12-31"],
        ["PersianCalendar"] = ["0622-03-21", "0622-03-22", "9999-12-31"],
        ["UmAlQuraCalendar"] = ["1900-04-29", "1900-04-30", "2077-11-16", "2077-11-17"],
        ["JapaneseCalendar"] = ["1868-09-07", "1868-09-08", "2018-01-01", "2019-04-30", "2019-05-01", "9999-12-31"],
        ["TaiwanCalendar"] = ["1911-12-31", "1912-01-01", "1920-06-01", "9999-12-31"],
        ["KoreanCalendar"] = ["0001-01-01", "9999-12-31"],
        ["HijriCalendar"] = ["0622-07-17", "0622-07-18", "0622-07-19", "0622-07-20", "9999-12-31"],
        ["HebrewCalendar"] =
        [
            "1582-12-31", "1583-01-01", "2239-09-29", "2239-09-30", "2024-02-20", "2024-03-20", "2025-03-20", "2026-09-12",
        ],
    };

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
        Write(folder, "date-names", names.Concat(OtherCalendars).Append(ReiwaOnly).Select(DateNames).ToList());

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
        var british = regional.Single(r => r.Label == "en-GB");

        var cases = new List<TitleCase>();
        void Add(string namesCulture, (string Label, CultureInfo Culture) region, CalendarViewKind kind, string anchor)
        {
            var formatter = new PeriodTitleFormatter(NamesCulture(namesCulture), region.Culture);
            string? title = null, error = null;
            try
            {
                title = formatter.Format(new CalendarPeriod(kind, Day(anchor), DayOfWeek.Monday));
            }
            catch (ArgumentException e)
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

        // The calendars a user can pick: each kind of heading in both orders of day and month.
        foreach (string n in OtherCalendars)
        {
            Add(n, british, CalendarViewKind.Day, "2026-11-06");
            Add(n, american, CalendarViewKind.Day, "2026-11-06");
            Add(n, british, CalendarViewKind.Month, "2026-11-06");
            Add(n, british, CalendarViewKind.Week, "2026-11-04"); // within November
            Add(n, british, CalendarViewKind.Week, "2026-10-28"); // October into November
            Add(n, british, CalendarViewKind.Week, "2026-12-30"); // 2026 into 2027
            Add(n, british, CalendarViewKind.Agenda, "2026-11-20"); // November into December
        }

        // Japanese: the first day .NET writes and the day before, each era's first day and the day before, and the last
        // day a heading can show (a day view of 31 December 9999 would end past .NET's dates).
        const string japanese = "ja-JP/JapaneseCalendar";
        string[] japaneseDays =
        [
            "1868-09-07", "1868-09-08", "1912-07-29", "1912-07-30", "1926-12-24", "1926-12-25", "1989-01-07",
            "1989-01-08", "2019-04-30", "2019-05-01", "9999-12-30",
        ];
        foreach (string anchor in japaneseDays)
        {
            Add(japanese, british, CalendarViewKind.Day, anchor);
        }

        Add(japanese, american, CalendarViewKind.Day, "2019-05-01");
        Add(japanese, british, CalendarViewKind.Week, "2019-04-30"); // Heisei into Reiwa
        Add(japanese, british, CalendarViewKind.Week, "1868-09-10"); // starts the day before the first
        Add(japanese, british, CalendarViewKind.Agenda, "1868-08-20");
        Add(japanese, british, CalendarViewKind.Week, "9999-12-20");

        // With only Reiwa, a heading before it can't write its year.
        Add(ReiwaOnly, british, CalendarViewKind.Day, "2018-01-01");
        Add(ReiwaOnly, british, CalendarViewKind.Month, "2018-01-15");
        Add(ReiwaOnly, british, CalendarViewKind.Week, "2019-04-30");
        Add(ReiwaOnly, british, CalendarViewKind.Day, "2019-05-01");

        // Taiwan: its first day and the day before, years with one, two and three digits, the last day a heading shows.
        const string taiwan = "zh-TW/TaiwanCalendar";
        foreach (string anchor in new[] { "1911-12-31", "1912-01-01", "1920-06-01", "2011-01-01", "9999-12-30" })
        {
            Add(taiwan, british, CalendarViewKind.Day, anchor);
        }

        Add(taiwan, british, CalendarViewKind.Agenda, "1911-12-20");
        Add(taiwan, british, CalendarViewKind.Month, "1912-01-15");

        // Korean: the first day there is and the last a heading shows.
        const string korean = "ko-KR/KoreanCalendar";
        Add(korean, british, CalendarViewKind.Day, "0001-01-01");
        Add(korean, british, CalendarViewKind.Day, "9999-12-30");
        Add(korean, british, CalendarViewKind.Agenda, "0001-01-10");

        // Hijri, with each adjustment: the first days, where an adjustment backwards gives year 0 or throws, a new
        // year, and the last days a heading shows.
        foreach (string n in OtherCalendars.Where(n => n.Contains("Hijri", StringComparison.Ordinal)))
        {
            string[] hijriDays =
            [
                "0622-07-17", "0622-07-18", "0622-07-19", "0622-07-20", "0622-07-21", "2026-06-15", "2026-06-16",
                "2026-06-17", "9999-12-29", "9999-12-30",
            ];
            foreach (string anchor in hijriDays)
            {
                Add(n, british, CalendarViewKind.Day, anchor);
            }

            Add(n, british, CalendarViewKind.Week, "2026-06-29");
            Add(n, british, CalendarViewKind.Month, "0622-07-20");
            Add(n, british, CalendarViewKind.Week, "9999-12-20");
        }

        // Hebrew: its first and last days and the days outside, a new year, the months of a leap year (Adar I and
        // Adar II) and of a common one (Adar), and ranges across them, where the abbreviated names show.
        foreach (string n in new[] { "he-IL/HebrewCalendar", "en-IL/HebrewCalendar" })
        {
            string[] hebrewDays =
            [
                "1582-12-31", "1583-01-01", "2239-09-29", "2239-09-30", "2026-09-11", "2026-09-12", "2024-02-09",
                "2024-02-10", "2024-03-10", "2024-03-11", "2024-04-08", "2024-04-09", "2025-02-28", "2025-03-01",
                "2025-03-29", "2025-03-30",
            ];
            foreach (string anchor in hebrewDays)
            {
                Add(n, british, CalendarViewKind.Day, anchor);
            }

            Add(n, american, CalendarViewKind.Day, "2024-03-11");
            Add(n, british, CalendarViewKind.Week, "2025-02-26"); // Shevat into Adar, common year
            Add(n, british, CalendarViewKind.Week, "2024-02-28"); // within Adar I, leap year
            Add(n, british, CalendarViewKind.Agenda, "2024-03-20"); // Adar II into Nisan
            Add(n, british, CalendarViewKind.Agenda, "2025-03-10"); // Adar into Nisan
            Add(n, british, CalendarViewKind.Agenda, "2024-08-20"); // 5784 into 5785
            Add(n, british, CalendarViewKind.Month, "1583-01-15");
            Add(n, british, CalendarViewKind.Week, "2239-09-28"); // past the last day
        }

        // Every Hebrew year .NET writes, in Hebrew letters, and every day of a month of 30.
        const string hebrew = "he-IL/HebrewCalendar";
        Add(hebrew, british, CalendarViewKind.Month, "1583-01-01");
        for (int year = 1583; year <= 2238; year++)
        {
            Add(hebrew, british, CalendarViewKind.Month, Text(new DateOnly(year, 11, 1)));
        }

        for (int day = 0; day < 30; day++)
        {
            Add(hebrew, british, CalendarViewKind.Day, Text(new DateOnly(2026, 9, 12).AddDays(day)));
        }

        Write(folder, "titles", cases);
    }

    private static void RecordDateFormats(string folder)
    {
        // Every pattern in a few display languages and every calendar of date-names.json, at the calendar's edges.
        var cases = new List<DateFormatCase>();
        string[] labels = ["en-US", "de-DE", "ru-RU", "ja-JP", "th-TH", "ar-SA", "fa-IR", .. OtherCalendars, ReiwaOnly];
        foreach (string label in labels)
        {
            var culture = NamesCulture(label);
            var days = new[] { "2026-11-06", "2027-01-01", "2026-05-05" }.Concat(CalendarEdges[culture.DateTimeFormat.Calendar.GetType().Name]);
            foreach (string pattern in DateFormatPatterns)
            {
                foreach (string day in days)
                {
                    try
                    {
                        cases.Add(new DateFormatCase(label, pattern, day, Text: Day(day).ToString(pattern, culture)));
                    }
                    catch (ArgumentException e)
                    {
                        cases.Add(new DateFormatCase(label, pattern, day, Error: e.GetType().Name));
                    }
                }
            }
        }

        Write(folder, "date-formats", cases);
    }

    private static void RecordCalendars(string folder)
    {
        Write(folder, "calendars", new[]
        {
            Table(new ThaiBuddhistCalendar()),
            Table(new PersianCalendar()),
            Table(new UmAlQuraCalendar()),
            Table(new JapaneseCalendar()),
            Table(new TaiwanCalendar()),
            Table(new KoreanCalendar()),
            Table(Hijri(0)),
            Table(new HebrewCalendar()),
        });
    }

    private static CalendarTableCase Table(Calendar calendar)
    {
        var (min, max) = (calendar.MinSupportedDateTime, calendar.MaxSupportedDateTime);
        string Range(DateTime d) => d.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
        string Name = calendar.GetType().Name;

        if (calendar is ThaiBuddhistCalendar or TaiwanCalendar or KoreanCalendar)
        {
            // Check what the table claims: every 1 January is the 1st day of the 1st month, the year shifted.
            int offset = calendar.GetYear(min) - min.Year;
            for (int year = min.Year; year <= 9999; year++)
            {
                var day = new DateTime(year, 1, 1);
                if (calendar.GetYear(day) != year + offset || calendar.GetMonth(day) != 1 || calendar.GetDayOfMonth(day) != 1)
                {
                    throw new InvalidOperationException($"{Name} year of {day:yyyy-MM-dd} isn't the Gregorian one plus {offset}.");
                }
            }

            return new CalendarTableCase(Name, Range(min), Range(max), calendar.GetYear(min), Range(min), offset, null, null);
        }

        if (calendar is JapaneseCalendar)
        {
            // .NET's year on every day, kept as the days where its offset from the Gregorian year changes; and check
            // that months and days are the Gregorian ones.
            var offsets = new List<string>();
            int? offset = null;
            for (var day = min; ; day = day.AddDays(1))
            {
                if (calendar.GetYear(day) - day.Year != offset)
                {
                    offset = calendar.GetYear(day) - day.Year;
                    offsets.Add($"{Range(day)} {offset}");
                }

                if (calendar.GetMonth(day) != day.Month || calendar.GetDayOfMonth(day) != day.Day)
                {
                    throw new InvalidOperationException($"Japanese month or day of {day:yyyy-MM-dd} isn't the Gregorian one.");
                }

                if (day.Date == max.Date)
                {
                    break;
                }
            }

            return new CalendarTableCase(
                Name, Range(min), Range(max), 1, Range(min), null, null, null, JapaneseEras.Value, offsets);
        }

        if (calendar is HebrewCalendar)
        {
            // The first year starts before the range, where .NET can't write its first day.
            int firstYear = calendar.GetYear(min), lastYear = calendar.GetYear(max);
            var yearStart = calendar.ToDateTime(firstYear + 1, 1, 1, 0, 0, 0, 0).AddDays(-calendar.GetDaysInYear(firstYear));
            var rows = new List<string>();
            for (int year = firstYear; year <= lastYear; year++)
            {
                // Check what the table claims: each year starts the day after the previous one ends, with 13 months in
                // a leap year.
                if (year > firstYear && calendar.ToDateTime(year, 1, 1, 0, 0, 0, 0) != yearStart)
                {
                    throw new InvalidOperationException($"Hebrew year {year} doesn't start on {yearStart:yyyy-MM-dd}.");
                }

                var lengths = Enumerable.Range(1, calendar.GetMonthsInYear(year)).Select(m => calendar.GetDaysInMonth(year, m)).ToList();
                if (lengths.Count != (calendar.IsLeapYear(year) ? 13 : 12) || lengths.Sum() != calendar.GetDaysInYear(year))
                {
                    throw new InvalidOperationException($"Hebrew year {year}'s months don't add up.");
                }

                rows.Add($"{Range(yearStart)} {string.Join(' ', lengths)}");

                // And every day of the year in the range is the one the row gives.
                var day = yearStart;
                for (int month = 1; month <= lengths.Count; month++)
                {
                    for (int dayOfMonth = 1; dayOfMonth <= lengths[month - 1]; dayOfMonth++, day = day.AddDays(1))
                    {
                        if (day >= min && day <= max && (calendar.GetYear(day) != year || calendar.GetMonth(day) != month
                            || calendar.GetDayOfMonth(day) != dayOfMonth))
                        {
                            throw new InvalidOperationException($"Hebrew date of {day:yyyy-MM-dd} isn't {year}-{month}-{dayOfMonth}.");
                        }
                    }
                }

                yearStart = yearStart.AddDays(lengths.Sum());
            }

            if (yearStart != max.Date.AddDays(1))
            {
                throw new InvalidOperationException($"The last Hebrew year doesn't end on {max:yyyy-MM-dd}.");
            }

            return new CalendarTableCase(Name, Range(min), Range(max), firstYear, rows[0][..10], null, null, rows);
        }

        if (calendar is PersianCalendar or HijriCalendar)
        {
            // Persian months of 31 days, then 30, the last 29 or 30; Hijri months of 30 and 29 in turn, the last 30 in a
            // leap year.
            int Length(int year, int month) => calendar is PersianCalendar
                ? month <= 6 ? 31 : month <= 11 ? 30 : calendar.IsLeapYear(year) ? 30 : 29
                : month % 2 == 1 || (month == 12 && calendar.IsLeapYear(year)) ? 30 : 29;

            int firstYear = calendar.GetYear(min), lastYear = calendar.GetYear(max);
            string first = Text(DateOnly.FromDateTime(calendar.ToDateTime(firstYear, 1, 1, 0, 0, 0, 0)));
            var leap = new StringBuilder();
            var expectedStart = calendar.ToDateTime(firstYear, 1, 1, 0, 0, 0, 0);
            for (int year = firstYear; year <= lastYear; year++)
            {
                // Check what the table claims: each year starts the day after the previous one's last month ends.
                var start = calendar.ToDateTime(year, 1, 1, 0, 0, 0, 0);
                if (start != expectedStart)
                {
                    throw new InvalidOperationException($"{Name} year {year} starts on {start:yyyy-MM-dd}, not {expectedStart:yyyy-MM-dd}.");
                }

                if (year < lastYear)
                {
                    expectedStart = start.AddDays(calendar.GetDaysInYear(year));
                }

                // The range ends part way through a month of the last year, which .NET reports as a short month or
                // refuses.
                for (int month = 1; month <= 12 && (year < lastYear || month < calendar.GetMonth(max)); month++)
                {
                    int days = calendar.GetDaysInMonth(year, month);
                    int expected = Length(year, month);
                    if (days != expected)
                    {
                        throw new InvalidOperationException($"{Name} month {year}-{month} has {days} days, not {expected}.");
                    }
                }

                // And every day of the year in the range is the one the table gives, as .NET reads it.
                var day = start;
                bool last = false;
                for (int month = 1; month <= 12 && !last; month++)
                {
                    for (int dayOfMonth = 1; dayOfMonth <= Length(year, month) && !last; dayOfMonth++)
                    {
                        if (calendar.GetYear(day) != year || calendar.GetMonth(day) != month || calendar.GetDayOfMonth(day) != dayOfMonth)
                        {
                            throw new InvalidOperationException($"{Name} date of {day:yyyy-MM-dd} isn't {year}-{month}-{dayOfMonth}.");
                        }

                        last = day.Date == max.Date;
                        day = last ? day : day.AddDays(1);
                    }
                }

                leap.Append(calendar.IsLeapYear(year) ? '1' : '0');
            }

            if (calendar is HijriCalendar)
            {
                CheckHijriAdjustments(min, max);
            }

            return new CalendarTableCase(Name, Range(min), Range(max), firstYear, first, null, leap.ToString(), null);
        }

        {
            int firstYear = calendar.GetYear(min), lastYear = calendar.GetYear(max);
            string first = Text(DateOnly.FromDateTime(calendar.ToDateTime(firstYear, 1, 1, 0, 0, 0, 0)));
            var years = new List<string>();
            for (int year = firstYear; year <= lastYear; year++)
            {
                string start = Text(DateOnly.FromDateTime(calendar.ToDateTime(year, 1, 1, 0, 0, 0, 0)));
                var lengths = Enumerable.Range(1, 12).Select(m => calendar.GetDaysInMonth(year, m));
                years.Add($"{start} {string.Join(' ', lengths)}");
            }

            return new CalendarTableCase(Name, Range(min), Range(max), firstYear, first, null, null, years);
        }
    }

    /// <summary>
    /// Checks, on every day of the Hijri calendar's range, that an adjustment of n days gives the date n days later
    /// without one, wherever both can be written. The first days, where it doesn't, are cases in titles.json.
    /// </summary>
    private static void CheckHijriAdjustments(DateTime min, DateTime max)
    {
        var plain = Hijri(0);
        foreach (int adjustment in new[] { -2, -1, 1, 2 })
        {
            var adjusted = Hijri(adjustment);
            for (var day = min; day.Date <= max.Date.AddDays(-2); day = day.AddDays(1))
            {
                var shifted = day.AddDays(adjustment);
                if (shifted < min)
                {
                    continue;
                }

                if (adjusted.GetYear(day) != plain.GetYear(shifted) || adjusted.GetMonth(day) != plain.GetMonth(shifted)
                    || adjusted.GetDayOfMonth(day) != plain.GetDayOfMonth(shifted))
                {
                    throw new InvalidOperationException($"Hijri {adjustment:+0;-0} on {day:yyyy-MM-dd} isn't {shifted:yyyy-MM-dd} without it.");
                }
            }
        }
    }

    /// <summary>
    /// The first day of each era of a .NET Japanese calendar, found day by day (.NET keeps its list to itself); days
    /// before every era have none.
    /// </summary>
    private static List<string> FindJapaneseEraStarts(JapaneseCalendar calendar)
    {
        var starts = new List<string>();
        int era = 0;
        for (var day = calendar.MinSupportedDateTime; ; day = day.AddDays(1))
        {
            int current;
            try
            {
                current = calendar.GetEra(day);
            }
            catch (ArgumentOutOfRangeException)
            {
                current = 0;
            }

            if (current != era)
            {
                era = current;
                starts.Add(Text(DateOnly.FromDateTime(day)));
            }

            if (day.Date == calendar.MaxSupportedDateTime.Date)
            {
                return starts;
            }
        }
    }

    /// <summary>The culture a names label stands for: a culture's name, or one with another calendar (<see cref="OtherCalendars"/>).</summary>
    private static CultureInfo NamesCulture(string label)
    {
        if (label.Split('/') is not [string name, string calendar])
        {
            return CultureInfo.GetCultureInfo(label);
        }

        var culture = (CultureInfo)CultureInfo.GetCultureInfo(name).Clone();
        culture.DateTimeFormat.Calendar = calendar switch
        {
            "JapaneseCalendar" => new JapaneseCalendar(),
            "JapaneseCalendar(Reiwa only)" => ReiwaOnlyJapanese(),
            "TaiwanCalendar" => new TaiwanCalendar(),
            "KoreanCalendar" => new KoreanCalendar(),
            "HebrewCalendar" => new HebrewCalendar(),
            _ when calendar.StartsWith("HijriCalendar", StringComparison.Ordinal) =>
                Hijri(int.Parse(calendar["HijriCalendar".Length..], CultureInfo.InvariantCulture)),
            _ => throw new ArgumentException($"{calendar} isn't a calendar the golden files use."),
        };
        return culture;
    }

    private static bool s_reiwaOnlyChecked;

    /// <summary>
    /// .NET's Japanese calendar built while its era list (internal, <c>s_japaneseEraInfo</c>) holds only the latest era,
    /// as a reader that missed the older ones would give; the list is put back at once.
    /// </summary>
    private static JapaneseCalendar ReiwaOnlyJapanese()
    {
        _ = new JapaneseCalendar();
        var field = typeof(JapaneseCalendar).GetField("s_japaneseEraInfo", BindingFlags.NonPublic | BindingFlags.Static)!;
        var all = (Array)field.GetValue(null)!;
        var latest = Array.CreateInstance(all.GetType().GetElementType()!, 1);
        latest.SetValue(all.GetValue(0), 0);
        field.SetValue(null, latest);
        JapaneseCalendar calendar;
        try
        {
            calendar = new JapaneseCalendar();
        }
        finally
        {
            field.SetValue(null, all);
        }

        // Check the swap took, once (finding the eras walks every day): the calendar knows only the latest era.
        if (!s_reiwaOnlyChecked)
        {
            var starts = FindJapaneseEraStarts(calendar);
            if (starts.Count != 1 || starts[0] != JapaneseEras.Value[^1])
            {
                throw new InvalidOperationException($"The Reiwa-only calendar has the eras {string.Join(", ", starts)}.");
            }

            s_reiwaOnlyChecked = true;
        }

        return calendar;
    }

    /// <summary>.NET's arithmetic Hijri calendar with <paramref name="adjustment"/>, never the recording PC's own.</summary>
    private static HijriCalendar Hijri(int adjustment) => new() { HijriAdjustment = adjustment };

    private static DateNamesCase DateNames(string label)
    {
        var format = NamesCulture(label).DateTimeFormat;
        return new DateNamesCase(
            label, format.Calendar.GetType().Name, format.DayNames, format.AbbreviatedDayNames, format.MonthNames,
            format.MonthGenitiveNames, format.AbbreviatedMonthNames, format.AbbreviatedMonthGenitiveNames,
            LeapYearMonthNames(format),
            format.Calendar is JapaneseCalendar japanese
                ? label == ReiwaOnly ? FindJapaneseEraStarts(japanese) : JapaneseEras.Value
                : null,
            (format.Calendar as HijriCalendar)?.HijriAdjustment);
    }

    /// <summary>.NET's internal list of month names in a leap year, which only the Hebrew calendar has its own of.</summary>
    private static string[] LeapYearMonthNames(DateTimeFormatInfo format)
    {
        var names = (string[])typeof(DateTimeFormatInfo)
            .GetMethod("InternalGetLeapYearMonthNames", BindingFlags.NonPublic | BindingFlags.Instance)!
            .Invoke(format, null)!;
        if (names.Length != 13)
        {
            throw new InvalidOperationException($"{names.Length} leap year month names.");
        }

        // Check the list is the one .NET writes with: the 13 months of a Hebrew leap year (5784) in full.
        if (format.Calendar is HebrewCalendar hebrew)
        {
            var written = Enumerable.Range(1, 13).Select(m => hebrew.ToDateTime(5784, m, 1, 0, 0, 0, 0).ToString("MMMM", format));
            if (!written.SequenceEqual(names))
            {
                throw new InvalidOperationException("The leap year month names aren't the ones .NET writes.");
            }
        }

        return names;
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

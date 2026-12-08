// Dayflower - https://github.com/kstawi/dayflower
// Copyright (C) 2026 kstawi
// Licensed under the GNU General Public License v3.0; see the LICENSE file.

using System.Globalization;
using Dayflower.Core.Display;
using Dayflower.Core.Model;
using Dayflower.Core.Search;

/// <summary>
/// Golden files for search (Dayflower.Core.Search): folding text and splitting queries (EventSearchIndex.Fold and
/// Words), finding and ranking events (EventSearchIndex.Find), and the world clock's city search (Cities.Find), which
/// folds text the same way.
/// </summary>
/// <remarks>
/// Code points are written in hex. A find case lists in <c>Offsets</c> the UTC offset .NET's zone data (Windows') gave
/// the start and end of each occurrence it worked out for a repeating event, in the event's zone, "zone instant
/// offset"; the Rust port takes zone rules from IANA's data instead (decided by the project owner on 2026-12-07), so
/// its test lets a case differ only where jiff gives one of those another offset. Cities.Find sorts names with the
/// current culture: each city case names the culture it ran under, and the cultures' orders come from this machine's
/// ICU data, so they can change with a Windows update.
/// </remarks>
internal static partial class Corpus
{
    /// <summary>
    /// EventSearchIndex.Fold and Words of <c>Text</c>, or <c>Error</c>, the exception both threw. A sweep has
    /// <c>Rows</c> instead, "XXXX: YYYY ZZZZ" for a code point and what it folds to (nothing after the colon when it
    /// folds to nothing) or "XXXX: throws", or <c>CodePoints</c>, runs as "XXXX-YYYY".
    /// </summary>
    private sealed record SearchTextCase(
        string Name, string? Text = null, string? Folded = null, IReadOnlyList<string>? Words = null,
        string? Error = null, IReadOnlyList<string>? Rows = null, string? CodePoints = null);

    /// <summary>A guest or organiser: display name and email.</summary>
    private sealed record SearchPerson(string? Name, string? Email);

    /// <summary>
    /// A cached event, on account "google:1" and calendar "primary" unless given; times as <c>Time</c> reads them,
    /// "2026-11-06" for a whole day.
    /// </summary>
    private sealed record SearchEvent(
        string Id, string Start, string End, string? Summary = null, string? TimeZone = Warsaw,
        IReadOnlyList<string>? Recurrence = null, string? Status = null, string? RecurringEventId = null,
        string? OriginalStart = null, string? Account = null, string? Calendar = null, string? Location = null,
        string? Description = null, IReadOnlyList<SearchPerson>? Guests = null, SearchPerson? Organizer = null);

    /// <summary>
    /// An EventSearchIndex over <c>Events</c>, then Find(<c>Query</c>, <c>Now</c>, <c>Limit</c>), with Find's default
    /// limit where <c>Limit</c> is missing. <c>Count</c> is the index's; each result is "account/calendar/id | start |
    /// end | original start" ("-" for none). <c>Error</c> is "new: " or "find: " and the exception .NET threw.
    /// </summary>
    private sealed record SearchFindCase(
        string Name, string Now, string Query, int? Limit, IReadOnlyList<SearchEvent> Events, int? Count = null,
        IReadOnlyList<string>? Results = null, string? Error = null, IReadOnlyList<string>? Offsets = null);

    /// <summary>
    /// Cities.Find(<c>Query</c>, <c>Limit</c>) under <c>Culture</c> ("invariant" or a culture name), with Find's
    /// default limit where <c>Limit</c> is missing; or, with no query, every city name in the culture's order.
    /// </summary>
    private sealed record SearchCityCase(
        string Name, string Culture, string? Query = null, int? Limit = null, IReadOnlyList<string>? Names = null,
        string? Error = null);

    private static void RecordSearch(string folder)
    {
        Write(folder, "search-text", SearchTextCases());
        Write(folder, "search-find", SearchFindCases());
        Write(folder, "search-cities", SearchCityCases());
    }

    // ---- Fold and Words -----------------------------------------------------------------------------------------

    private static List<SearchTextCase> SearchTextCases()
    {
        var cases = new List<SearchTextCase>();
        void Add(string name, string text)
        {
            try
            {
                cases.Add(new SearchTextCase(name, text, EventSearchIndex.Fold(text), EventSearchIndex.Words(text)));
            }
            catch (ArgumentException e)
            {
                cases.Add(new SearchTextCase(name, text, Error: e.GetType().Name));
            }
        }

        // Every code point on its own, and next to two kept combining marks with low and high combining classes
        // (U+1D167, class 1; U+1D185, class 230), which move past any other kept character with a combining class.
        string low = char.ConvertFromUtf32(0x1D167), high = char.ConvertFromUtf32(0x1D185);
        var sweep = new List<string>();
        var beforeLow = new List<string>();
        var afterHigh = new List<string>();
        var splits = new List<int>();
        var marks = new List<int>();
        for (int codePoint = 0; codePoint <= 0x10FFFF; codePoint++)
        {
            if (codePoint is >= 0xD800 and <= 0xDFFF)
            {
                continue;
            }

            if (codePoint <= 0xFFFF && CharUnicodeInfo.GetUnicodeCategory((char)codePoint) == UnicodeCategory.NonSpacingMark)
            {
                marks.Add(codePoint);
            }

            string c = char.ConvertFromUtf32(codePoint);
            string? folded = SearchFoldOrNull(c);
            if (folded != c)
            {
                sweep.Add($"{codePoint:X4}: {(folded is null ? "throws" : SearchHex(folded))}");
            }

            if (folded is null)
            {
                continue;
            }

            string withLow = EventSearchIndex.Fold(c + low);
            if (withLow != folded + low)
            {
                beforeLow.Add($"{codePoint:X4}: {SearchHex(withLow)}");
            }

            string withHigh = EventSearchIndex.Fold(high + c);
            if (withHigh != high + folded)
            {
                afterHigh.Add($"{codePoint:X4}: {SearchHex(withHigh)}");
            }

            if (EventSearchIndex.Words($"x{c}y").Count == 2)
            {
                splits.Add(codePoint);
            }
        }

        cases.Add(new SearchTextCase("sweep: every code point Fold changes", Rows: sweep));
        cases.Add(new SearchTextCase("sweep: each code point followed by U+1D167, where Fold moves them", Rows: beforeLow));
        cases.Add(new SearchTextCase("sweep: U+1D185 followed by each code point, where Fold moves them", Rows: afterHigh));
        cases.Add(new SearchTextCase("sweep: the code points Words splits at", CodePoints: Runs(splits)));
        // What Fold drops after FormD; FormD decomposes some of these first, so the sweeps alone don't show them all.
        cases.Add(new SearchTextCase("dotnet: non-spacing marks below U+FFFF", CodePoints: Runs(marks)));

        // Scripts and letters, folded as a query or an event's text would be.
        Add("empty", "");
        Add("ASCII", "Team Sync 2026, room 4B");
        Add("Polish", "Zażółć gęślą jaźń ŁÓDŹ");
        Add("German sharp s, small and capital", "Straße STRASSE " + SearchChars(0x1E9E));
        Add("Turkish dotted and dotless i", "İstanbul ı I i İ");
        Add("Vietnamese stacked accents", "Tiếng Việt Phở");
        Add("Greek accents and final sigma", "Άλφα ΐ ΣΟΦΟΣ σοφός");
        Add("Greek iota subscript", SearchChars(0x1FB3, 0x20, 0x1FBC, 0x20, 0x1F80));
        Add("Cyrillic short i and yo lose their marks", "Йошкар-Ола ЁЛКА ёлка");
        Add("eth and d with stroke", "Ðakovo Đakovo ð đ");
        Add("letters with a stroke, ligatures and digraphs", "Øresund Æble Œuvre ﬁ ĳ ǆ");
        Add("Latin-1 letters", "ÀÉÎÕÜÇÑÿ");
        Add("fullwidth letters", "Ｔｅａｍ");
        Add("Ohm, Kelvin and Angstrom signs", SearchChars(0x2126, 0x212A, 0x212B));
        Add("Hangul syllables become their letters", "회의 각 가");
        Add("Hangul compatibility letters stay", SearchChars(0x3131, 0x314F));
        Add("kana voicing marks", "ガギグ が か");
        Add("Devanagari", "नमस्ते बैठक");
        Add("Hebrew vowel points", SearchChars(0x05E9, 0x05B8, 0x05C1, 0x05DC, 0x05D5, 0x05B9, 0x05DD));
        Add("Arabic vowel marks", SearchChars(0x0645, 0x064E, 0x0631, 0x0652, 0x062D, 0x064E, 0x0628, 0x064B, 0x0627));
        Add("Thai", "ประชุม");
        Add("emoji with a variation selector, joiner, skin tone and flag",
            SearchChars(0x2764, 0xFE0F, 0x20, 0x1F468, 0x200D, 0x1F4BB, 0x20, 0x1F44D, 0x1F3FD, 0x20, 0x1F1F5, 0x1F1F1));
        Add("a combining mark past U+FFFF is kept (Kaithi nukta)", SearchChars(0x1109A, 0x20, 0x11099, 0x110BA));
        Add("a capital past U+FFFF keeps its case (Deseret)", SearchChars(0x10400, 0x10428));
        Add("a musical symbol that decomposes", SearchChars(0x1D15F, 0x1D1BB));
        Add("CJK compatibility ideographs", SearchChars(0x2F800, 0xF900));
        Add("Unicode 16 and 17 compositions .NET's normaliser doesn't know",
            SearchChars(0x113C5, 0x20, 0x16D68, 0x20, 0x105C9, 0x20, 0x16121));
        Add("a Unicode 16 mark .NET's normaliser doesn't know, between kept marks",
            "a" + SearchChars(0x1D185, 0x10D69, 0x1D167));
        Add("a Unicode 17 mark between marks that are dropped", "a" + SearchChars(0x0301, 0x1ACF, 0x0316));
        Add("kept marks put in order", "a" + SearchChars(0x1D185, 0x1D17B, 0x1D167));
        Add("a BMP mark with a combining class is kept and put in order", "x" + SearchChars(0x302E, 0x1D167, 0xA953));
        Add("dropped marks put in order", "a" + SearchChars(0x0301, 0x0316, 0x0345));
        Add("a combining mark first", SearchChars(0x0301) + "e");
        Add("composed and decomposed forms", "é e" + SearchChars(0x0301));
        Add("U+FFFE inside text", "a" + SearchChars(0xFFFE) + "b");
        Add("U+FFFF is kept", "a" + SearchChars(0xFFFF));
        Add("noncharacters other than U+FFFE are kept", SearchChars(0xFDD0, 0x1FFFE, 0x10FFFF));
        Add("control characters", "a\0b\u0007c");

        // Splitting queries.
        Add("tab, no-break space, ideographic space and line separator between words",
            "one\ttwo" + SearchChars(0xA0) + "three" + SearchChars(0x3000) + "four" + SearchChars(0x2028) + "five");
        Add("white space around and between", "  lots   of \r\n space  ");
        Add("only white space", " \t" + SearchChars(0x3000));
        Add("words that are the same once folded", "Łódź lodz LODZ łódź");
        Add("the first of each word is kept, in order", "zeta alpha zeta beta alpha");
        Add("a zero-width space doesn't split", "one" + SearchChars(0x200B) + "two");
        Add("a Mongolian vowel separator doesn't split", "one" + SearchChars(0x180E) + "two");
        Add("next line splits", "one" + SearchChars(0x85) + "two");
        Add("en quad splits as en space", "one" + SearchChars(0x2000) + "two");
        Add("punctuation stays in words", "anna.nowak@example.com (Q4) - review!");

        return cases;
    }

    private static string? SearchFoldOrNull(string text)
    {
        try
        {
            return EventSearchIndex.Fold(text);
        }
        catch (ArgumentException)
        {
            return null;
        }
    }

    private static string SearchHex(string text) =>
        string.Join(" ", text.EnumerateRunes().Select(r => r.Value.ToString("X4", CultureInfo.InvariantCulture)));

    private static string SearchChars(params int[] codePoints) => string.Concat(codePoints.Select(char.ConvertFromUtf32));

    // ---- Find ---------------------------------------------------------------------------------------------------

    private static List<SearchFindCase> SearchFindCases()
    {
        const string now = "2026-11-06T12:00:00+01:00";
        var cases = new List<SearchFindCase>();
        void Add(string name, string query, params SearchEvent[] events) => cases.Add(SearchFindOne(name, now, query, null, events));
        void AddLimited(string name, string query, int limit, params SearchEvent[] events) =>
            cases.Add(SearchFindOne(name, now, query, limit, events));
        void AddAt(string name, string at, string query, params SearchEvent[] events) => cases.Add(SearchFindOne(name, at, query, null, events));

        SearchEvent Named(string id, string summary, string start, string end, params string[] recurrence) =>
            new(id, start, end, summary, Recurrence: recurrence.Length == 0 ? null : recurrence);

        // As the C# tests' Override: a changed occurrence of a series in Warsaw, titled after it.
        SearchEvent Changed(SearchEvent series, string id, string originalStart, string start, string end, string? status = null) =>
            new(id, start, end, series.Summary + " (changed)", series.TimeZone, Status: status, RecurringEventId: series.Id,
                OriginalStart: originalStart, Account: series.Account, Calendar: series.Calendar);

        // The C# tests' own cases (EventSearchTests), one query each.
        SearchEvent[] polish =
        [
            Named("a", "Święta w Polsce", "2026-12-24T10:00:00+01:00", "2026-12-24T11:00:00+01:00"),
            Named("b", "Łódź office visit", "2026-11-20T10:00:00+01:00", "2026-11-20T11:00:00+01:00"),
            Named("c", "Polish lessons", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00"),
        ];
        Add("test: every word must match ignoring case and accents (swieta polsce)", "swieta polsce", polish);
        Add("test: every word must match ignoring case and accents (LODZ)", "LODZ", polish);
        Add("test: every word must match ignoring case and accents (swieta lessons)", "swieta lessons", polish);
        Add("test: every word must match ignoring case and accents (spaces)", "   ", polish);

        var sync = Named("a", "Sync", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00") with
        {
            Location = "Room Orion",
            Description = "<p>Agenda: <b>budget</b></p>",
            Guests = [new SearchPerson("Anna Nowak", "anna.nowak@example.com")],
        };
        foreach (string query in new[] { "orion", "budget", "nowak", "anna.nowak@example", "agenda budget orion zebra" })
        {
            Add($"test: location, description and guests are searched ({query})", query, sync);
        }

        Add("test: upcoming results come first, soonest first, then past ones, latest first", "review",
            Named("old", "Review", "2026-10-01T10:00:00+02:00", "2026-10-01T11:00:00+02:00"),
            Named("later", "Review", "2026-12-01T10:00:00+01:00", "2026-12-01T11:00:00+01:00"),
            Named("recent", "Review", "2026-11-02T10:00:00+01:00", "2026-11-02T11:00:00+01:00"),
            Named("soon", "Review", "2026-11-09T10:00:00+01:00", "2026-11-09T11:00:00+01:00"),
            Named("now", "Review", "2026-11-06T11:30:00+01:00", "2026-11-06T12:30:00+01:00"));

        var weekly = Named("weekly", "Standup", "2026-10-01T09:00:00+02:00", "2026-10-01T09:15:00+02:00", "RRULE:FREQ=WEEKLY");
        var moved = Changed(weekly, "weekly_x", "2026-11-12T09:00:00+01:00", "2026-11-12T14:00:00+01:00", "2026-11-12T14:15:00+01:00");
        Add("test: a repeating event shows once at its next occurrence", "standup", weekly);
        Add("test: a repeating event shows once at its next occurrence (moved)", "standup", weekly, moved);
        Add("test: a repeating event shows once at its next occurrence (changed)", "changed", weekly, moved);

        Add("test: a repeating event that ended shows its last occurrence", "course",
            Named("ended", "Course", "2026-09-01T18:00:00+02:00", "2026-09-01T19:00:00+02:00", "RRULE:FREQ=WEEKLY;COUNT=4"));
        Add("test: cancelled events are not found", "offsite",
            Named("x", "Offsite", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00") with { Status = "Cancelled" });

        // The searchable text: title, location, description as plain text, guests and organiser.
        const string start = "2026-11-10T10:00:00+01:00", end = "2026-11-10T11:00:00+01:00";
        Add("text: no title, found by its location", "orion", new SearchEvent("a", start, end, Location: "Room Orion"));
        Add("text: a guest with no name, found by email", "ola@example.com",
            new SearchEvent("a", start, end, "Plan", Guests: [new SearchPerson(null, "ola@example.com")]));
        Add("text: a guest with no email, found by name", "kowalska",
            new SearchEvent("a", start, end, "Plan", Guests: [new SearchPerson("Ola Kowalska", null)]));
        Add("text: the organiser's name and email", "boss@example person",
            new SearchEvent("a", start, end, "Plan", Organizer: new SearchPerson("Boss Person", "boss@example.com")));
        Add("text: no organiser", "boss", new SearchEvent("a", start, end, "Plan"));
        Add("text: entities and tags in the description", "café budget tom &",
            new SearchEvent("a", start, end, "Plan", Description: "Tom &amp; Jerry<br>caf&eacute; <b>bud</b>get"));
        Add("text: a link's address in the description", "zoom.us/j/123",
            new SearchEvent("a", start, end, "Plan", Description: "<a href=\"https://zoom.us/j/123\">Join</a>"));
        Add("text: a word doesn't run from the title into the location", "budget",
            new SearchEvent("a", start, end, "Bud", Location: "get"));
        Add("text: a word doesn't run from a guest's name into their email", "annanowak",
            new SearchEvent("a", start, end, "Plan", Guests: [new SearchPerson("Anna", "nowak@example.com")]));
        Add("text: words match inside words, in any order, repeated", "view arter udg arter",
            new SearchEvent("a", start, end, "Quarterly budget review"));

        // Folding the query and the text alike.
        Add("fold: strasse finds Straße", "strasse", new SearchEvent("a", start, end, "Straßenfest"));
        Add("fold: ß in the query", "ß", new SearchEvent("a", start, end, "Boss meeting"));
        Add("fold: capital I finds İ", "ISTANBUL", new SearchEvent("a", start, end, "İstanbul trip"));
        Add("fold: a Hangul syllable finds longer ones", "가", new SearchEvent("a", start, end, "각"));
        Add("fold: kana without voicing marks find them", "か", new SearchEvent("a", start, end, "が"));
        Add("fold: Cyrillic й is found as и", "иошкар", new SearchEvent("a", start, end, "Йошкар-Ола"));
        Add("fold: Ð isn't found as d", "dakovo", new SearchEvent("a", start, end, "Ðakovo"));
        Add("fold: a query split by tab and no-break space", "team\treview" + SearchChars(0xA0) + "budget",
            new SearchEvent("a", start, end, "Team budget review"));
        Add("fold: an empty query", "", new SearchEvent("a", start, end, "Plan"));

        // Where .NET's normaliser throws.
        Add("error: U+FFFE in the query", "plan" + SearchChars(0xFFFE), new SearchEvent("a", start, end, "Plan"));
        Add("error: U+FFFE in a title", "plan", new SearchEvent("a", start, end, "Plan" + SearchChars(0xFFFE)));
        Add("error: &#xFFFE; in a description", "plan",
            new SearchEvent("a", start, end, "Plan", Description: "Notes &#xFFFE; here"),
            new SearchEvent("b", start, end, "Other plan"));
        Add("error: U+FFFE in a cancelled event isn't read", "plan",
            new SearchEvent("a", start, end, "Plan" + SearchChars(0xFFFE), Status: "Cancelled"),
            new SearchEvent("b", start, end, "Other plan"));

        // Ranking: upcoming by start, then past by start, latest first; ties keep the order given.
        Add("rank: equal starts keep their order, upcoming", "review",
            Named("b", "Review", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00"),
            Named("a", "Review", "2026-11-10T10:00:00+01:00", "2026-11-10T10:30:00+01:00"),
            Named("c", "Review", "2026-11-10T09:00:00Z", "2026-11-10T12:00:00Z"));
        Add("rank: equal starts keep their order, past", "review",
            Named("b", "Review", "2026-11-02T10:00:00+01:00", "2026-11-02T11:00:00+01:00"),
            Named("a", "Review", "2026-11-02T10:00:00+01:00", "2026-11-02T10:30:00+01:00"),
            Named("c", "Review", "2026-11-02T09:00:00Z", "2026-11-02T12:00:00Z"));
        Add("rank: an event ending now is past, one starting now upcoming", "review",
            Named("ending", "Review", "2026-11-06T11:00:00+01:00", now),
            Named("starting", "Review", now, "2026-11-06T13:00:00+01:00"),
            Named("earlier", "Review", "2026-11-06T09:00:00+01:00", "2026-11-06T10:00:00+01:00"));
        Add("rank: yesterday's all-day event counts as upcoming", "review",
            Named("later", "Review", "2026-11-06T15:00:00+01:00", "2026-11-06T16:00:00+01:00"),
            new SearchEvent("yesterday", "2026-11-05", "2026-11-06", "Review", null),
            new SearchEvent("two days ago", "2026-11-04", "2026-11-05", "Review", null),
            new SearchEvent("today", "2026-11-06", "2026-11-07", "Review", null),
            Named("this morning", "Review", "2026-11-06T08:00:00+01:00", "2026-11-06T09:00:00+01:00"));
        SearchEvent[] four =
        [
            Named("past 1", "Review", "2026-11-02T10:00:00+01:00", "2026-11-02T11:00:00+01:00"),
            Named("soon 1", "Review", "2026-11-09T10:00:00+01:00", "2026-11-09T11:00:00+01:00"),
            Named("past 2", "Review", "2026-11-03T10:00:00+01:00", "2026-11-03T11:00:00+01:00"),
            Named("soon 2", "Review", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00"),
        ];
        AddLimited("limit: none", "review", 0, four);
        AddLimited("limit: one", "review", 1, four);
        AddLimited("limit: across upcoming and past", "review", 3, four);
        Add("limit: the default stops at 200", "review",
            Enumerable.Range(0, 201).Select(i => Named($"r{i:000}", "Review", "2026-11-09T10:00:00+01:00", "2026-11-09T11:00:00+01:00")).ToArray());

        // Repeating events: the next occurrence within 60 days, then 730; else the last within 60 days back, then 730.
        Add("series: an occurrence under way is the next one", "standup",
            Named("weekly", "Standup", "2026-10-02T11:30:00+02:00", "2026-10-02T12:30:00+02:00", "RRULE:FREQ=WEEKLY"));
        Add("series: yearly, next in about 200 days", "anniversary",
            Named("yearly", "Anniversary", "2025-05-25T18:00:00+02:00", "2025-05-25T20:00:00+02:00", "RRULE:FREQ=YEARLY"));
        Add("series: every 3 years, next too far ahead, shows its last", "tri",
            Named("tri", "Tri", "2026-01-10T10:00:00+01:00", "2026-01-10T11:00:00+01:00", "RRULE:FREQ=YEARLY;INTERVAL=3"));
        Add("series: every 10 years, none within two years either side, isn't shown", "decade",
            Named("decade", "Decade", "2020-01-10T10:00:00+01:00", "2020-01-10T11:00:00+01:00", "RRULE:FREQ=YEARLY;INTERVAL=10"),
            Named("one-off", "Decade party", "2026-11-10T10:00:00+01:00", "2026-11-10T11:00:00+01:00"));
        Add("series: ended within 60 days", "course",
            Named("ended", "Course", "2026-09-25T18:00:00+02:00", "2026-09-25T19:00:00+02:00", "RRULE:FREQ=WEEKLY;COUNT=4"));
        Add("series: ended 60 to 730 days ago", "course",
            Named("ended", "Course", "2025-06-02T18:00:00+02:00", "2025-06-02T19:00:00+02:00", "RRULE:FREQ=WEEKLY;COUNT=3"));
        Add("series: ended more than 730 days ago, isn't shown", "course",
            Named("ended", "Course", "2023-06-05T18:00:00+02:00", "2023-06-05T19:00:00+02:00", "RRULE:FREQ=WEEKLY;COUNT=3"));
        Add("series: the next occurrence cancelled", "standup",
            weekly, Changed(weekly, "weekly_c", "2026-11-12T09:00:00+01:00", "2026-11-12T09:00:00+01:00", "2026-11-12T09:15:00+01:00", "Cancelled"));
        Add("series: the next occurrence moved after the one after it", "standup",
            weekly, Changed(weekly, "weekly_m", "2026-11-12T09:00:00+01:00", "2026-11-20T09:00:00+01:00", "2026-11-20T09:15:00+01:00"));
        Add("series: a change on another calendar, moved before the next occurrence, is listed on its own", "standup",
            weekly, Changed(weekly, "weekly_t", "2026-11-12T09:00:00+01:00", "2026-11-07T09:00:00+01:00", "2026-11-07T09:15:00+01:00") with { Calendar = "team" });
        Add("series: a change on another account, moved before the next occurrence, is listed on its own", "standup",
            weekly, Changed(weekly, "weekly_a", "2026-11-12T09:00:00+01:00", "2026-11-07T09:00:00+01:00", "2026-11-07T09:15:00+01:00") with { Account = "google:2" });
        Add("series: the next occurrence moved into the past", "standup",
            weekly, Changed(weekly, "weekly_p", "2026-11-12T09:00:00+01:00", "2026-11-05T09:00:00+01:00", "2026-11-05T09:15:00+01:00"));
        Add("series: a changed occurrence on another calendar is listed on its own", "standup",
            weekly, Changed(weekly, "weekly_t", "2026-11-12T09:00:00+01:00", "2026-11-12T14:00:00+01:00", "2026-11-12T14:15:00+01:00") with { Calendar = "team" });
        Add("series: a changed occurrence of a cancelled series is listed on its own", "standup",
            weekly with { Status = "Cancelled" }, moved);
        Add("series: a cancelled changed occurrence isn't listed", "changed",
            weekly, Changed(weekly, "weekly_c", "2026-11-12T09:00:00+01:00", "2026-11-12T09:00:00+01:00", "2026-11-12T09:15:00+01:00", "Cancelled"));
        var broken = Named("broken", "Broken", "2026-10-01T10:00:00+02:00", "2026-10-01T11:00:00+02:00", "RRULE:FREQ=SOMETIMES");
        Add("series: a rule that can't be read shows its next changed occurrence", "broken",
            broken, Changed(broken, "broken_1", "2026-11-12T10:00:00+01:00", "2026-11-12T12:00:00+01:00", "2026-11-12T13:00:00+01:00"));
        Add("series: a rule that can't be read, with no changes, isn't shown", "broken", broken);
        Add("series: all-day, weekly", "trip",
            new SearchEvent("trip", "2026-10-05", "2026-10-06", "Trip", null, ["RRULE:FREQ=WEEKLY"]));
        Add("series: all-day, the occurrence today", "trip",
            new SearchEvent("trip", "2026-10-09", "2026-10-10", "Trip", null, ["RRULE:FREQ=WEEKLY"]));
        Add("series: in New York", "call",
            new SearchEvent("ny", "2026-10-05T09:00:00-04:00", "2026-10-05T09:30:00-04:00", "Call", "America/New_York", ["RRULE:FREQ=WEEKLY"]));
        Add("series: two series and one-off events, ranked together", "review",
            Named("weekly", "Review", "2026-10-01T09:00:00+02:00", "2026-10-01T09:15:00+02:00", "RRULE:FREQ=WEEKLY"),
            Named("ended", "Review", "2026-09-01T18:00:00+02:00", "2026-09-01T19:00:00+02:00", "RRULE:FREQ=WEEKLY;COUNT=4"),
            Named("soon", "Review", "2026-11-09T10:00:00+01:00", "2026-11-09T11:00:00+01:00"),
            Named("recent", "Review", "2026-11-02T10:00:00+01:00", "2026-11-02T11:00:00+01:00"));
        Add("series: one event on two accounts shows twice", "review",
            Named("a", "Review", "2026-11-09T10:00:00+01:00", "2026-11-09T11:00:00+01:00"),
            Named("a", "Review", "2026-11-09T10:00:00+01:00", "2026-11-09T11:00:00+01:00") with { Account = "google:2" });

        // Zone data: Windows' has British Columbia back on standard time on 1 November 2026, IANA's doesn't.
        Add("zone data: a weekly series in Vancouver against an event in Warsaw", "sync",
            new SearchEvent("vancouver", "2026-10-02T09:00:00-07:00", "2026-10-02T09:30:00-07:00", "Sync", "America/Vancouver", ["RRULE:FREQ=WEEKLY"]),
            Named("warsaw", "Sync", "2026-11-06T17:30:00+01:00", "2026-11-06T18:00:00+01:00"));

        // The windows around now meet the ends of .NET's dates, and jiff's, which end late on 30 December 9999. In UTC,
        // so that old zone rules play no part.
        SearchEvent Utc(string id, string start, string end, params string[] recurrence) =>
            Named(id, "Review", start, end, recurrence) with { TimeZone = null };
        AddAt("range: near the end of 9999, events that don't repeat", "9999-12-30T12:00:00+00:00", "review",
            Utc("earlier", "9999-12-30T10:00:00+00:00", "9999-12-30T11:00:00+00:00"),
            Utc("later", "9999-12-30T20:00:00+00:00", "9999-12-30T21:00:00+00:00"));
        AddAt("range: a weekly series, 60 days ahead runs past 9999", "9999-12-01T00:00:00+00:00", "review",
            Utc("weekly", "9999-10-04T10:00:00+00:00", "9999-10-04T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));
        AddAt("range: a weekly series 60 days before the end of 9999", "9999-10-15T00:00:00+00:00", "review",
            Utc("weekly", "9999-10-04T10:00:00+00:00", "9999-10-04T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));
        AddAt("range: a weekly series, 60 days ahead ends between jiff's end and .NET's", "9999-11-01T12:00:00+00:00", "review",
            Utc("weekly", "9999-10-04T10:00:00+00:00", "9999-10-04T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));
        AddAt("range: a yearly series on 31 December 9999, which Ical.Net loses, so 730 days ahead runs past 9999", "9999-11-01T12:00:00+00:00", "review",
            Utc("yearly", "9990-12-31T10:00:00+00:00", "9990-12-31T11:00:00+00:00", "RRULE:FREQ=YEARLY"));
        AddAt("range: a yearly series needs 730 days ahead in 9999", "9999-06-01T00:00:00+00:00", "review",
            Utc("yearly", "9990-01-10T10:00:00+00:00", "9990-01-10T11:00:00+00:00", "RRULE:FREQ=YEARLY"));
        AddAt("range: an ended series, 60 days back runs before the year 1", "0001-03-01T00:00:00+00:00", "review",
            Utc("ended", "0001-01-05T10:00:00+00:00", "0001-01-05T11:00:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=2"));
        AddAt("range: an ended series found 60 days back in the year 2", "0002-06-01T00:00:00+00:00", "review",
            Utc("ended", "0002-05-01T10:00:00+00:00", "0002-05-01T11:00:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=2"));
        AddAt("range: an ended series, 730 days back runs before the year 1", "0002-06-01T00:00:00+00:00", "review",
            Utc("ended", "0001-06-01T10:00:00+00:00", "0001-06-01T11:00:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=1"));
        AddAt("range: a weekly series from the first day of the year 1", "0001-01-03T00:00:00+00:00", "review",
            Utc("weekly", "0001-01-01T10:00:00+00:00", "0001-01-01T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));
        AddAt("range: an event in the year 1", "0001-01-02T00:00:00+00:00", "review",
            Utc("first", "0001-01-01T10:00:00+00:00", "0001-01-01T11:00:00+00:00"));

        // An occurrence past jiff's last moment, which C# finds and Rust can't hold.
        AddAt("range: every 60 days, the next occurrence on 31 December 9999", "9999-11-01T12:00:00+00:00", "review",
            Utc("d60", "9999-11-01T00:00:00+00:00", "9999-11-01T01:00:00+00:00", "RRULE:FREQ=DAILY;INTERVAL=60"));
        AddAt("range: monthly on the 31st, the next occurrence on 31 December 9999", "9999-11-01T12:00:00+00:00", "review",
            Utc("m31", "9999-10-31T10:00:00+00:00", "9999-10-31T11:00:00+00:00", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31"));
        AddAt("range: every 730 days, the next occurrence on 31 December 9999, found 730 days ahead", "9997-12-31T12:00:00+00:00", "review",
            Utc("d730", "9997-12-31T00:00:00+00:00", "9997-12-31T01:00:00+00:00", "RRULE:FREQ=DAILY;INTERVAL=730"));

        // Ical.Net loses a yearly occurrence in 9999 within 60 days, so C# looks 730 days ahead and throws.
        AddAt("range: a yearly series in 9999, which Ical.Net loses", "9999-05-16T19:00:00+00:00", "review",
            Utc("yearly", "9998-06-29T15:00:00+00:00", "9998-06-29T15:30:00+00:00", "RRULE:FREQ=YEARLY"));

        // C#'s resolver works on now's clock at -05:00, which runs before the year 1 when it looks back, so it skips the
        // series looking ahead (the same moment in UTC finds 27 December of the year 2), and looking 60 days back throws.
        AddAt("range: now on New Year's Day of the year 1 at -05:00, a series that starts in the year 2", "0001-01-01T00:30:00-05:00", "review",
            Utc("e40", "0002-12-27T23:30:00+00:00", "0002-12-28T00:30:00+00:00", "RRULE:FREQ=DAILY;INTERVAL=40"));

        // An all-day event on .NET's first day starts 14 hours before it, so C# throws when sorting reaches it.
        SearchEvent[] firstDay =
        [
            new SearchEvent("year1", "0001-01-01", "0001-01-02", "Review", null),
            Named("soon", "Review", "2026-11-09T10:00:00+01:00", "2026-11-09T11:00:00+01:00"),
        ];
        Add("range: an all-day event on 1 January of the year 1", "review", firstDay);
        AddLimited("range: an all-day event on 1 January of the year 1, limit 2", "review", 2, firstDay);
        AddLimited("range: an all-day event on 1 January of the year 1, limit 1", "review", 1, firstDay);
        AddLimited("range: an all-day event on 1 January of the year 1, limit 0", "review", 0, firstDay);

        // In a zone ahead of UTC the clock reaches 31 December 9999 while the moment is still before jiff's last one.
        AddAt("range: a series in Kolkata whose next occurrence is on 31 December 9999 on its clock", "9999-11-01T21:00:00+00:00", "review",
            new SearchEvent("e1", "9999-11-02T01:00:00+05:30", "9999-11-02T02:00:00+05:30", "Review", "Asia/Kolkata", ["RRULE:FREQ=DAILY;INTERVAL=59"]));

        // Ical.Net loses occurrences of other rules in 9999 too.
        AddAt("range: a weekly series on 25 December 9999, which Ical.Net loses", "9999-10-31T17:15:00+00:00", "review",
            Utc("e0", "9999-12-25T07:45:00+00:00", "9999-12-25T08:45:00+00:00", "RRULE:FREQ=WEEKLY"));

        AddAt("range: a weekly series in Kolkata on 25 December 9999, which Ical.Net loses", "9999-10-31T17:15:00+00:00", "review",
            new SearchEvent("e0", "9999-12-25T13:15:00+05:30", "9999-12-25T14:15:00+05:30", "Review", "Asia/Kolkata", ["RRULE:FREQ=WEEKLY"]));
        // Searching an all-day series 60 days ahead of 31 October 9999 runs past 31 December 9999 once widened for the
        // day's zones: C#'s resolver skips the series with an error, and Rust's refuses the same search, so both throw
        // looking 730 days ahead.
        AddAt("range: an all-day weekly series from 20 December 9999, which neither side can search", "9999-10-31T12:00:00+00:00", "review",
            new SearchEvent("e0", "9999-12-20", "9999-12-21", "Review", null, ["RRULE:FREQ=WEEKLY"]));

        // A cancelled all-day event on .NET's first day is never read, so only the year 9999 makes C# throw here.
        AddAt("range: a cancelled all-day event on 1 January of the year 1, and a weekly series near the end of 9999", "9999-12-01T00:00:00+00:00", "review",
            new SearchEvent("year1", "0001-01-01", "0001-01-02", "Review", null, Status: "Cancelled"),
            Utc("weekly", "9999-10-04T10:00:00+00:00", "9999-10-04T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));

        // C#'s resolver takes the series' length off its window's start on now's clock, so 60 days back from 1 a.m. on
        // 2 March of the year 1 at -05:00 skips the series, and 730 days back throws.
        AddAt("range: now in March of the year 1 at -05:00, a weekly series that ended", "0001-03-02T01:00:00-05:00", "review",
            Utc("e1", "0001-01-01T10:00:00+00:00", "0001-01-01T12:00:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=2"));

        // The same look back, ahead of now, skips the series without throwing; its change is found on its own.
        var daily = Utc("e1", "0001-01-01T06:00:00+00:00", "0001-01-01T07:00:00+00:00", "RRULE:FREQ=DAILY");
        AddAt("range: now on New Year's Day of the year 1 at -05:00, a daily series and a change", "0001-01-01T00:30:00-05:00", "review",
            daily, Changed(daily, "e1_0", "0001-01-03T06:00:00+00:00", "0001-01-03T08:00:00+00:00", "0001-01-03T09:00:00+00:00"));

        // A series that starts on 31 December of the year 0 on its own clock (-05:00).
        AddAt("range: a daily series that starts before the year 1 on its own clock", "0001-01-05T00:00:00+00:00", "review",
            new SearchEvent("s", "0001-01-01T03:00:00+00:00", "0001-01-01T04:00:00+00:00", "Review", "Etc/GMT+5", ["RRULE:FREQ=DAILY"]));

        // A result past jiff's last moment that limit 1 leaves out; the same search without the limit shows it.
        SearchEvent[] hidden =
        [
            Utc("e0", "9998-06-25T00:30:00+00:00", "9998-06-25T01:00:00+00:00", "RRULE:FREQ=MONTHLY;BYMONTHDAY=31"),
            Utc("e1", "9999-01-16T18:00:00+00:00", "9999-01-19T18:00:00+00:00", "RRULE:FREQ=DAILY;INTERVAL=60"),
            Utc("e1_0", "9999-01-15T20:00:00+00:00", "9999-01-15T21:00:00+00:00") with
            {
                RecurringEventId = "e1",
                OriginalStart = "9999-01-16T18:00:00+00:00",
            },
        ];
        cases.Add(SearchFindOne("range: monthly on the 31st past jiff's end, limit 1 shows only another series", "9999-11-01T10:30:00+00:00", "review", 1, hidden));
        AddAt("range: monthly on the 31st past jiff's end, with another series", "9999-11-01T10:30:00+00:00", "review", hidden);

        // DateTimeOffset checks the time on now's own clock as well as in UTC, so an offset reaches the ends sooner.
        AddAt("range: now 5 hours ahead of UTC, 60 days ahead runs past 9999 on its clock", "9999-11-02T01:00:00+05:00", "review",
            Utc("weekly", "9999-10-04T10:00:00+00:00", "9999-10-04T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));
        AddAt("range: the same moment in UTC, 60 days ahead stays in 9999", "9999-11-01T20:00:00+00:00", "review",
            Utc("weekly", "9999-10-04T10:00:00+00:00", "9999-10-04T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));
        AddAt("range: now 5 hours behind UTC, 60 days back runs before the year 1 on its clock", "0001-03-01T22:00:00-05:00", "review",
            Utc("ended", "0001-01-05T10:00:00+00:00", "0001-01-05T11:00:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=2"));
        AddAt("range: the same moment in UTC, 60 days back stays in the year 1", "0001-03-02T03:00:00+00:00", "review",
            Utc("ended", "0001-01-05T10:00:00+00:00", "0001-01-05T11:00:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=2"));
        AddAt("range: now 5 hours behind UTC, 60 days ahead runs past 9999 in UTC", "9999-11-01T22:00:00-05:00", "review",
            Utc("weekly", "9999-10-04T10:00:00+00:00", "9999-10-04T11:00:00+00:00", "RRULE:FREQ=WEEKLY"));
        // With a changed occurrence, which a search from before the year 1 would still find without the series.
        var endedInYear1 = Utc("ended", "0001-01-05T10:00:00+00:00", "0001-01-05T11:00:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=2");
        AddAt("range: now 5 hours ahead of UTC, 60 days back runs before the year 1 in UTC", "0001-03-02T02:00:00+05:00", "review",
            endedInYear1,
            Changed(endedInYear1, "ended_1", "0001-01-12T10:00:00+00:00", "0001-01-20T10:00:00+00:00", "0001-01-20T11:00:00+00:00"));

        // More shapes of occurrences Ical.Net loses in 9999 (the review's fuzz cases).
        AddAt("range: a yearly occurrence under way on 31 October 9999, which Ical.Net loses", "9999-10-31T05:45:00+00:00", "review",
            new SearchEvent("e0", "9999-05-08", "9999-05-10", "Review", null),
            Utc("e1", "9998-08-21T05:45:00+00:00", "9998-11-29T05:45:00+00:00", "RRULE:FREQ=YEARLY"));
        AddAt("range: a yearly series Ical.Net loses in 9999, beside events that don't repeat", "9999-10-31T10:00:00+00:00", "review",
            new SearchEvent("e0", "9997-12-20", "9997-12-22", "Review", null),
            Utc("e1", "9997-11-12T22:30:00+00:00", "9997-11-15T22:30:00+00:00", "RRULE:FREQ=YEARLY"),
            new SearchEvent("e2", "9998-11-04", "9998-11-05", "Review", null),
            new SearchEvent("e3", "9999-10-01", "9999-10-02", "Review", null),
            new SearchEvent("e1_0", "9997-11-09T22:30:00+00:00", "9997-11-09T23:30:00+00:00", "Other", null,
                RecurringEventId: "e1", OriginalStart: "9997-11-12T22:30:00+00:00"),
            new SearchEvent("e1_1", "9997-11-12T00:30:00+00:00", "9997-11-12T01:30:00+00:00", "Other", null,
                RecurringEventId: "e1", OriginalStart: "9997-11-14T22:30:00+00:00"));
        AddAt("range: an all-day yearly series Ical.Net loses in 9999, beside events in other zones", "9999-10-31T05:15:00+14:00", "review",
            new SearchEvent("e0", "9998-02-02T22:15:00+05:30", "9998-02-05T22:15:00+05:30", "Review", "Asia/Kolkata",
                ["RRULE:FREQ=MONTHLY;BYMONTHDAY=31"], Status: "Cancelled"),
            new SearchEvent("e1", "9997-10-10", "9997-11-19", "Review", null, ["RRULE:FREQ=YEARLY"]),
            new SearchEvent("e2", "9998-10-22T09:15:00-05:00", "9998-10-25T09:15:00-05:00", "Review", "America/New_York"),
            new SearchEvent("e3", "9998-12-02", "9998-12-03", "Review", null),
            new SearchEvent("e0_0", "9998-01-30T22:15:00+05:30", "9998-01-30T23:15:00+05:30", "Other", "Asia/Kolkata",
                RecurringEventId: "e0", OriginalStart: "9998-02-02T22:15:00+05:30"));
        AddAt("range: a single weekly occurrence on 28 December 9999, found 730 days ahead", "9997-12-29T18:30:00-12:00", "review",
            new SearchEvent("e0", "9998-05-17T19:30:00-05:00", "9998-05-17T20:30:00-05:00", "Review", "Etc/GMT+5"),
            Utc("e1", "9999-12-28T19:30:00+00:00", "9999-12-28T20:30:00+00:00", "RRULE:FREQ=WEEKLY;COUNT=1"),
            new SearchEvent("e2", "9999-09-12T17:00:00+05:00", "9999-11-21T17:00:00+05:00", "Other review", "Etc/GMT-5", ["RRULE:FREQ=DAILY;INTERVAL=731"]),
            new SearchEvent("e3", "9997-08-20T18:00:00+14:00", "9997-08-20T18:00:00+14:00", "Other review", "Etc/GMT-14"),
            new SearchEvent("e2_0", "9999-09-15T17:00:00+05:00", "9999-09-15T18:00:00+05:00", "Review", "Etc/GMT-5",
                RecurringEventId: "e2", OriginalStart: "9999-09-15T17:00:00+05:00"),
            new SearchEvent("e2_1", "9999-12-11T17:00:00+05:00", "9999-12-11T18:00:00+05:00", "Other", "Etc/GMT-5",
                RecurringEventId: "e2", OriginalStart: "9999-09-12T17:00:00+05:00"));
        cases.Add(SearchFindOne("range: limit 0, with a yearly series Ical.Net loses in 9999", "9999-01-31T08:00:00+05:30", "review", 0,
        [
            new SearchEvent("e0", "9998-02-24T08:30:00-03:00", "9998-02-24T08:30:00-03:00", "Review", "Etc/GMT+3", ["RRULE:FREQ=YEARLY"]),
            new SearchEvent("e1", "9997-05-14", "9997-05-15", "Review", null),
            new SearchEvent("e0_1", "9998-02-23T10:30:00-03:00", "9998-02-23T11:30:00-03:00", "Review", "Etc/GMT+3",
                RecurringEventId: "e0", OriginalStart: "9998-02-24T08:30:00-03:00"),
        ]));

        // Twins: for each case decided at the ends of .NET's dates, a case whose C# answer, mapped back, is what Rust
        // gives (checked in corpus_search.rs): the same moment in UTC for a clock behind UTC; the case 400 years later
        // (one Gregorian cycle, the same weekdays) for a time read before the year 1; the case 400 years earlier for an
        // occurrence Ical.Net loses in 9999; and the series ending just before its occurrence past jiff's last moment.
        (string Case, string How)[] twins =
        [
            ("range: now on New Year's Day of the year 1 at -05:00, a series that starts in the year 2", "utc"),
            ("range: now in March of the year 1 at -05:00, a weekly series that ended", "utc"),
            ("range: now on New Year's Day of the year 1 at -05:00, a daily series and a change", "utc"),
            ("range: now 5 hours behind UTC, 60 days back runs before the year 1 on its clock", "utc"),
            ("range: an all-day event on 1 January of the year 1", "later"),
            ("range: an all-day event on 1 January of the year 1, limit 2", "later"),
            ("range: a daily series that starts before the year 1 on its own clock", "later"),
            ("range: a yearly series in 9999, which Ical.Net loses", "earlier"),
            ("range: a weekly series on 25 December 9999, which Ical.Net loses", "earlier"),
            ("range: a weekly series in Kolkata on 25 December 9999, which Ical.Net loses", "earlier"),
            ("range: a yearly occurrence under way on 31 October 9999, which Ical.Net loses", "earlier"),
            ("range: a yearly series Ical.Net loses in 9999, beside events that don't repeat", "earlier"),
            ("range: an all-day yearly series Ical.Net loses in 9999, beside events in other zones", "earlier"),
            ("range: a single weekly occurrence on 28 December 9999, found 730 days ahead", "earlier"),
            ("range: limit 0, with a yearly series Ical.Net loses in 9999", "earlier"),
            ("range: every 60 days, the next occurrence on 31 December 9999", "until d60"),
            ("range: monthly on the 31st, the next occurrence on 31 December 9999", "until m31"),
            ("range: every 730 days, the next occurrence on 31 December 9999, found 730 days ahead", "until d730"),
            ("range: monthly on the 31st past jiff's end, limit 1 shows only another series", "until e0"),
            ("range: monthly on the 31st past jiff's end, with another series", "until e0"),
        ];
        foreach (var (name, how) in twins)
        {
            cases.Add(SearchTwin(cases.Single(c => c.Name == name), how));
        }

        return cases;
    }

    /// <summary>The twin of a decided case, named "twin: " and its name (see <c>SearchFindCases</c>).</summary>
    private static SearchFindCase SearchTwin(SearchFindCase decided, string how)
    {
        string now = decided.Now;
        var events = decided.Events.ToList();
        if (how == "utc")
        {
            now = SearchTimeText(At(now).ToUniversalTime());
        }
        else if (how is "later" or "earlier")
        {
            int years = how == "later" ? 400 : -400;
            now = SearchShift(now, years);
            events = events.Select(e => e with
            {
                Start = SearchShift(e.Start, years),
                End = SearchShift(e.End, years),
                OriginalStart = e.OriginalStart is null ? null : SearchShift(e.OriginalStart, years),
                Recurrence = e.Recurrence?.Select(line => line.Contains("UNTIL", StringComparison.Ordinal)
                    ? throw new InvalidOperationException($"{decided.Name}: an UNTIL would need moving too")
                    : line).ToList(),
            }).ToList();
        }
        else
        {
            // The series named after "until " ends at the last second of 30 December 9999, past jiff's last moment.
            string id = how["until ".Length..];
            events = events.Select(e => e.Id != id ? e : e with
            {
                Recurrence = e.Recurrence!.Select(line => line.StartsWith("RRULE:", StringComparison.Ordinal)
                    ? line + ";UNTIL=99991230T235959Z"
                    : line).ToList(),
            }).ToList();
        }

        return SearchFindOne("twin: " + decided.Name, now, decided.Query, decided.Limit, events.ToArray());
    }

    /// <summary>A time as the cases write it, moved by whole years.</summary>
    private static string SearchShift(string time, int years) => time.Length == 10
        ? DateOnly.ParseExact(time, "yyyy-MM-dd", CultureInfo.InvariantCulture).AddYears(years).ToString("yyyy-MM-dd", CultureInfo.InvariantCulture)
        : SearchTimeText(At(time).AddYears(years));

    private static string SearchTimeText(DateTimeOffset time) =>
        time.ToString("yyyy-MM-dd'T'HH:mm:sszzz", CultureInfo.InvariantCulture);

    private static SearchFindCase SearchFindOne(string name, string now, string query, int? limit, SearchEvent[] events)
    {
        var input = new SearchFindCase(name, now, query, limit, events);
        EventSearchIndex index;
        try
        {
            index = new EventSearchIndex(events.Select(SearchBuild).ToList());
        }
        catch (ArgumentException e)
        {
            return input with { Error = "new: " + e.GetType().Name };
        }

        try
        {
            var found = limit is { } l ? index.Find(query, At(now), l) : index.Find(query, At(now));
            var offsets = found
                .Where(o => o.Event.IsSeries)
                .SelectMany(o => new[] { o.Start, o.End })
                .Where(t => t.TimeZone is not null && t.DateTime is not null)
                .Select(t => InstantOffset(t.TimeZone!, Zone(t.TimeZone!), t.DateTime!.Value))
                .Distinct()
                .ToList();
            return input with
            {
                Count = index.Count,
                Results = found.Select(o =>
                    $"{o.Event.Key.AccountId}/{o.Event.Key.CalendarId}/{o.Event.Key.EventId} | {o.Start} | {o.End} | {o.OriginalStart?.ToString() ?? "-"}").ToList(),
                Offsets = offsets.Count == 0 ? null : offsets,
            };
        }
        catch (ArgumentException e)
        {
            return input with { Count = index.Count, Error = "find: " + e.GetType().Name };
        }
    }

    private static CalendarEvent SearchBuild(SearchEvent e) => new()
    {
        Key = new EventKey(e.Account ?? "google:1", e.Calendar ?? "primary", e.Id),
        Summary = e.Summary,
        Location = e.Location,
        Description = e.Description,
        Status = e.Status is null ? EventStatus.Confirmed : Enum.Parse<EventStatus>(e.Status),
        Start = Time(e.Start, e.TimeZone),
        End = Time(e.End, e.TimeZone),
        Recurrence = e.Recurrence ?? [],
        RecurringEventId = e.RecurringEventId,
        OriginalStart = e.OriginalStart is null ? null : Time(e.OriginalStart, e.TimeZone),
        Attendees = (e.Guests ?? [])
            .Select(g => new Attendee(g.Email, g.Name, AttendeeResponse.NeedsAction, false, false, false, false, null)).ToList(),
        Organizer = e.Organizer is null ? null : new EventPerson(e.Organizer.Email, e.Organizer.Name, false),
    };

    // ---- Cities.Find --------------------------------------------------------------------------------------------

    private static List<SearchCityCase> SearchCityCases()
    {
        // Cultures that order the city names as the invariant culture does (en-US, de-DE) and some that don't.
        string[] cultures = ["", "en-US", "de-DE", "pl-PL", "cs-CZ", "lt-LT", "hr-HR", "et-EE"];
        string[] queries = ["l", "lo", "c", "ch", "k", "s", "a", "b", "z", "united", "poland"];
        var cases = new List<SearchCityCase>();
        foreach (string name in cultures)
        {
            var culture = CultureInfo.GetCultureInfo(name);
            string label = name.Length == 0 ? "invariant" : name;
            var order = Cities.All.Select(c => c.Name).OrderBy(n => n, StringComparer.Create(culture, false)).ToList();
            cases.Add(new SearchCityCase($"order: {label}", label, Names: order));
            foreach (string query in queries)
            {
                cases.Add(SearchCityOne($"{label}: {query}", culture, query, null));
            }
        }

        var invariant = CultureInfo.InvariantCulture;
        cases.Add(SearchCityOne("limit: none", invariant, "united", 0));
        cases.Add(SearchCityOne("limit: one", invariant, "united", 1));
        cases.Add(SearchCityOne("words split by tab and no-break space", invariant, "united\tkingdom" + SearchChars(0xA0) + "london", null));
        cases.Add(SearchCityOne("a repeated word", invariant, "new new york", null));
        cases.Add(SearchCityOne("the start of a later word of the name", invariant, "francisco", null));
        cases.Add(SearchCityOne("the start of a later word of the country", invariant, "kingdom", null));
        cases.Add(SearchCityOne("not the middle of a word", invariant, "ork", null));
        cases.Add(SearchCityOne("one word from the name, one from the country", invariant, "york states", null));
        cases.Add(SearchCityOne("a letter with a stroke", invariant, "ł", null));
        cases.Add(SearchCityOne("capitals with accents", invariant, "ŁÓDŹ", null));
        cases.Add(SearchCityOne("the first word decides which come first", invariant, "u", null));
        cases.Add(SearchCityOne("U+FFFE in the query", invariant, "lon" + SearchChars(0xFFFE), null));
        return cases;
    }

    private static SearchCityCase SearchCityOne(string name, CultureInfo culture, string query, int? limit)
    {
        var label = culture.Name.Length == 0 ? "invariant" : culture.Name;
        var input = new SearchCityCase(name, label, query, limit);
        var saved = CultureInfo.CurrentCulture;
        CultureInfo.CurrentCulture = culture;
        try
        {
            var found = limit is { } l ? Cities.Find(query, l) : Cities.Find(query);
            return input with { Names = found.Select(c => c.Name).ToList() };
        }
        catch (ArgumentException e)
        {
            return input with { Error = e.GetType().Name };
        }
        finally
        {
            CultureInfo.CurrentCulture = saved;
        }
    }
}
